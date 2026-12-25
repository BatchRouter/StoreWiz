//! Downloads. The computer's own `curl` does the transfer, so the system's
//! certificate store and proxy settings apply. It is told to use HTTPS only,
//! also after redirects, and this module counts and limits what arrives.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::library::web_address;

#[derive(Debug, PartialEq)]
pub enum Failure {
    Cancelled,
    Message(String),
}

impl From<&str> for Failure {
    fn from(message: &str) -> Self {
        Self::Message(message.to_owned())
    }
}

/// How long a small file, such as a library or an icon, may take in all.
const SMALL_FILE: Duration = Duration::from_secs(120);

const TOO_LARGE: &str = "The download is larger than it should be, so it was stopped.";
const NO_CURL: &str = "The curl program is missing. Install curl and try again.";
const NO_SAVE: &str = "Could not save the download. Check the free space on this disk.";

/// Where `curl` is. System folders come first, so a file next to the app or in
/// the current folder is never picked up.
fn curl() -> Option<PathBuf> {
    if cfg!(windows) {
        let root = std::env::var_os("SystemRoot")?;
        let path = PathBuf::from(root).join("System32").join("curl.exe");
        return path.is_file().then_some(path);
    }
    let found = std::env::var_os("PATH").into_iter().flat_map(|paths| {
        std::env::split_paths(&paths)
            .filter(|folder| folder.is_absolute())
            .collect::<Vec<_>>()
    });
    std::iter::once(PathBuf::from("/usr/bin"))
        .chain(found)
        .map(|folder| folder.join("curl"))
        .find(|path| path.is_file())
}

/// A command that never opens a console window on Windows.
pub fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command
}

fn start(url: &str, local: bool, time: Option<Duration>) -> Result<Child, Failure> {
    if !web_address(url, local) {
        return Err("Only https addresses can be used.".into());
    }
    let mut command = command(curl().ok_or(NO_CURL)?);
    // `-q` has to be first: it keeps a person's curl settings file out.
    command.args(["-q", "--silent", "--fail", "--location", "--globoff"]);
    // Progress and Cancel need every piece at once.
    command.arg("--no-buffer");
    command.args(["--max-redirs", "5", "--connect-timeout", "20"]);
    command.args(["--speed-limit", "1", "--speed-time", "60"]);
    command.args([
        "--user-agent",
        concat!("StoreWiz/", env!("CARGO_PKG_VERSION")),
    ]);
    if let Some(time) = time {
        command.args(["--max-time", &time.as_secs().to_string()]);
    }
    if url.starts_with("https://") {
        command.args(["--proto", "=https"]);
    } else {
        command.args(["--proto", "=http", "--noproxy", "127.0.0.1"]);
    }
    command.args(["--proto-redir", "=https", "--url", url]);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| NO_CURL.into())
}

fn reason(code: Option<i32>) -> &'static str {
    match code {
        Some(5..=7) => "No connection. Check your network and try again.",
        Some(22) => "The server does not have this file. Try Refresh.",
        Some(28) => "The server stopped answering. Try again.",
        Some(35 | 51 | 58 | 60) => "The secure connection failed. Check the date and time.",
        Some(1 | 47) => "The server redirected to an address that is not allowed.",
        _ => "The download failed. Try again.",
    }
}

/// Downloads `url` into `out`, at most `limit` bytes. Returns the length and
/// the SHA-256 in hex. `progress` is told the length so far. After `time` the
/// download is stopped.
pub fn download(
    url: &str,
    local: bool,
    limit: u64,
    time: Option<Duration>,
    out: &mut dyn Write,
    cancel: &AtomicBool,
    progress: &dyn Fn(u64),
) -> Result<(u64, String), Failure> {
    let mut child = start(url, local, time)?;
    let mut pipe = child.stdout.take().ok_or(NO_CURL)?;
    // Reading in its own thread lets Cancel work while the server is silent.
    let (send, receive) = mpsc::sync_channel::<Vec<u8>>(4);
    let reader = std::thread::spawn(move || {
        let mut buffer = vec![0; 64 * 1024];
        while let Ok(read @ 1..) = pipe.read(&mut buffer) {
            if send.send(buffer[..read].to_vec()).is_err() {
                break;
            }
        }
    });
    let mut hash = Sha256::new();
    let mut length = 0u64;
    let outcome = loop {
        if cancel.load(Ordering::Relaxed) {
            break Err(Failure::Cancelled);
        }
        match receive.recv_timeout(Duration::from_millis(100)) {
            Ok(chunk) => {
                length += chunk.len() as u64;
                if length > limit {
                    break Err(TOO_LARGE.into());
                }
                hash.update(&chunk);
                if out.write_all(&chunk).is_err() {
                    break Err(NO_SAVE.into());
                }
                progress(length);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break Ok(()),
        }
    };
    if outcome.is_err() {
        let _ = child.kill();
    }
    drop(receive);
    let status = child.wait();
    let _ = reader.join();
    outcome?;
    let status = status.map_err(|_| "The download failed. Try again.")?;
    if !status.success() {
        return Err(reason(status.code()).into());
    }
    out.flush().map_err(|_| NO_SAVE)?;
    Ok((length, hex(&hash.finalize())))
}

/// Downloads a small file into memory.
pub fn fetch(url: &str, local: bool, limit: u64, cancel: &AtomicBool) -> Result<Vec<u8>, Failure> {
    let mut bytes = Vec::new();
    download(
        url,
        local,
        limit,
        Some(SMALL_FILE),
        &mut bytes,
        cancel,
        &|_| {},
    )?;
    Ok(bytes)
}

pub fn sha256(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
pub(crate) mod tests;
