//! Finding and calling ExeWiz's `ewiz` program. It keeps the installed apps;
//! StoreWiz only asks it.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};

use serde::Deserialize;

/// What `ewiz list` and `ewiz inspect` say about a package.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Info {
    pub id: String,
    pub name: String,
    pub version: String,
    /// Only an explicit null means unsigned. A missing field is a bad reply.
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub signer: Option<String>,
    pub digest: String,
}

impl Info {
    fn valid(&self) -> bool {
        crate::library::valid_id(&self.id)
            && !self.name.trim().is_empty()
            && !self.name.chars().any(crate::library::hidden)
            && semver::Version::parse(&self.version).is_ok()
            && crate::library::hex64(&self.digest)
            && self.signer.as_deref().is_none_or(crate::library::hex64)
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Installed {
    pub info: Info,
    pub path: PathBuf,
    pub installed: bool,
}

/// A partial result could turn an existing installation into an Install button.
/// Accept extra fields from other ExeWiz releases, but validate every record.
fn parse_list(out: &[u8]) -> Result<Vec<Installed>, String> {
    const ERROR: &str = "ExeWiz's list could not be read. Update ExeWiz.";
    let apps: Vec<Installed> = serde_json::from_slice(out).map_err(|_| ERROR)?;
    let mut ids = HashSet::new();
    let mut paths = HashSet::new();
    for app in &apps {
        if !app.installed
            || !app.info.valid()
            || !app.path.is_absolute()
            || !ids.insert(&app.info.id)
            || !paths.insert(&app.path)
        {
            return Err(ERROR.into());
        }
    }
    Ok(apps)
}

fn unsupported_inventory(code: Option<i32>, stderr: &[u8]) -> bool {
    code == Some(2)
        && String::from_utf8_lossy(stderr)
            .lines()
            .any(|line| line.contains("unexpected argument '--inventory'"))
}

#[derive(Clone, Debug)]
pub struct Ewiz {
    pub program: PathBuf,
    /// Extra environment variables, for tests.
    pub env: Vec<(String, OsString)>,
}

/// The first `ewiz` on the path, then in the places the installers use.
pub fn find() -> Option<Ewiz> {
    let env = |key| std::env::var_os(key).map(PathBuf::from);
    let home = env(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    find_in(
        std::env::var_os("PATH"),
        home.as_deref(),
        env("LOCALAPPDATA").as_deref(),
    )
}

pub fn find_in(
    path: Option<OsString>,
    home: Option<&Path>,
    local_app_data: Option<&Path>,
) -> Option<Ewiz> {
    let name = if cfg!(windows) { "ewiz.exe" } else { "ewiz" };
    let mut places: Vec<PathBuf> = path
        .iter()
        .flat_map(std::env::split_paths)
        .filter(|folder| folder.is_absolute())
        .collect();
    if cfg!(windows) {
        places.extend(local_app_data.map(|data| data.join("Programs").join("ExeWiz")));
    } else {
        places.extend(home.map(|home| home.join(".local/bin")));
        places.extend(home.map(|home| home.join(".local/lib/exewiz")));
        places.extend(["/usr/local/bin", "/usr/bin", "/usr/lib/exewiz"].map(PathBuf::from));
    }
    if cfg!(target_os = "macos") {
        let bundle = "Applications/ExeWiz.app/Contents/MacOS";
        places.push(Path::new("/").join(bundle));
        places.extend(home.map(|home| home.join(bundle)));
    }
    places
        .into_iter()
        .map(|folder| folder.join(name))
        .find(|file| file.is_file())
        .map(|program| Ewiz {
            program,
            env: Vec::new(),
        })
}

impl Ewiz {
    fn run(&self, args: &[&std::ffi::OsStr]) -> Result<Output, String> {
        let mut tries = 0;
        loop {
            let mut command = crate::net::command(&self.program);
            command
                .args(args)
                .envs(self.env.iter().map(|(k, v)| (k, v)))
                .stdin(Stdio::null());
            match command.output() {
                Ok(output) => return Ok(output),
                // The program can be busy for a moment while it is replaced.
                Err(error)
                    if error.kind() == std::io::ErrorKind::ExecutableFileBusy && tries < 20 =>
                {
                    tries += 1;
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                Err(_) => return Err("ExeWiz could not be started. Reinstall ExeWiz.".into()),
            }
        }
    }

    fn ok(&self, args: &[&std::ffi::OsStr]) -> Result<Vec<u8>, String> {
        let output = self.run(args)?;
        if output.status.success() {
            Ok(output.stdout)
        } else {
            Err(explain(&output.stderr))
        }
    }

    pub fn version(&self) -> Option<semver::Version> {
        let out = self.ok(&["--version".as_ref()]).ok()?;
        let out = String::from_utf8_lossy(&out);
        semver::Version::parse(out.split_whitespace().last()?).ok()
    }

    /// Full verification for the CLI and recovery decisions.
    pub fn list(&self) -> Result<Vec<Installed>, String> {
        let output = self.run(&["list".as_ref()])?;
        if !output.status.success() {
            return Err(explain(&output.stderr));
        }
        // Legacy ExeWiz skips damaged files and reports them on stderr,
        // even though the command exits successfully with a partial list.
        if let Some(issue) = String::from_utf8_lossy(&output.stderr)
            .lines()
            .find(|line| {
                line.starts_with("Move this damaged file out of the library")
                    || line.starts_with("Move the unexpected package out of the library")
            })
        {
            return Err(explain(issue.as_bytes()));
        }
        parse_list(&output.stdout)
    }

    /// For display only. Older ExeWiz releases reject the option in clap.
    /// A scan or decoding failure must reach the window so it can offer Retry.
    pub fn inventory(&self) -> Result<Vec<Installed>, String> {
        let output = self.run(&["list".as_ref(), "--inventory".as_ref()])?;
        if output.status.success() {
            parse_list(&output.stdout)
        } else if unsupported_inventory(output.status.code(), &output.stderr) {
            self.list()
        } else {
            Err(explain(&output.stderr))
        }
    }

    pub fn inspect(&self, package: &Path) -> Result<Info, String> {
        let out = self.ok(&["inspect".as_ref(), package.as_ref()])?;
        serde_json::from_slice(&out)
            .ok()
            .filter(Info::valid)
            .ok_or_else(|| "ExeWiz could not describe this package. Update ExeWiz.".into())
    }

    /// `--yes` is right here: the person asked for this install in StoreWiz.
    pub fn install(&self, package: &Path) -> Result<(), String> {
        self.ok(&["install".as_ref(), package.as_ref(), "--yes".as_ref()])
            .map(drop)
    }

    pub fn remove(&self, id: &str) -> Result<(), String> {
        self.ok(&["remove".as_ref(), id.as_ref(), "--yes".as_ref()])
            .map(drop)
    }

    /// Starts an installed app. ExeWiz returns once the app is running.
    pub fn open(&self, installed: &Path) -> Result<(), String> {
        self.ok(&["run".as_ref(), installed.as_ref()]).map(drop)
    }
}

/// Whether ExeWiz refused to put a package over the copy it has.
pub fn refused_replacement(message: &str) -> bool {
    message.contains("cannot replace the installed copy")
}

/// Whether ExeWiz did nothing because another of its operations is running, for
/// example an app that is being opened.
pub fn busy(message: &str) -> bool {
    message.contains("Another ExeWiz operation is in progress")
}

/// The line of ExeWiz's error that says what happened, without hidden
/// characters and not too long.
fn explain(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let line = text
        .lines()
        .find_map(|line| line.strip_prefix("Error: "))
        .or_else(|| text.lines().rev().find(|line| !line.trim().is_empty()))
        .unwrap_or("ExeWiz stopped without saying why.");
    let mut clean: String = line
        .chars()
        .filter(|c| !crate::library::hidden(*c))
        .take(200)
        .collect();
    if !clean.ends_with(['.', '!', '?']) {
        clean.push('.');
    }
    clean
}

#[cfg(all(test, unix))]
pub(crate) mod tests;

#[cfg(test)]
mod inventory_tests;
