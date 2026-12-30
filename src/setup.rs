//! Gets the newest ExeWiz from its releases and sets it up for this account.
//! No administrator rights are needed, and a copy that came another way, such
//! as from a Linux package, is left alone.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use semver::Version;

use crate::exewiz::Ewiz;
use crate::jobs::{Control, Stage};
use crate::net::{self, Failure};

#[cfg_attr(target_os = "linux", path = "setup/linux.rs")]
#[cfg_attr(target_os = "macos", path = "setup/macos.rs")]
#[cfg_attr(windows, path = "setup/windows.rs")]
mod os;

pub const RELEASES: &str = "https://github.com/BatchRouter/ExeWiz/releases";
pub const PAGE: &str = "https://github.com/BatchRouter/ExeWiz/releases/latest";
/// The id its task has in the window.
pub const ID: &str = "exewiz";

const MAX_LIST: u64 = 64 * 1024;
const MAX_FILE: u64 = 256 * 1024 * 1024;
const NO_ROOM: &str = "Could not set up ExeWiz. Check the free space on this disk.";

/// The newest ExeWiz for one kind of computer.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: Version,
    pub file: String,
    pub sha256: String,
}

/// Reads the newest release's list of checksums. Its file names say the version.
pub fn newest(
    releases: &str,
    target: &str,
    local: bool,
    cancel: &AtomicBool,
) -> Result<Release, Failure> {
    let url = format!("{releases}/latest/download/SHA256SUMS");
    let list = net::fetch(&url, local, MAX_LIST, cancel)?;
    find(&String::from_utf8_lossy(&list), target)
        .ok_or_else(|| "Could not identify one stable ExeWiz download for this computer.".into())
}

fn find(list: &str, target: &str) -> Option<Release> {
    let ending = match target.split('-').next()? {
        "windows" => "-setup.exe",
        "macos" => ".dmg",
        _ => ".tar.gz",
    };
    let ending = format!("-{target}{ending}");
    let mut candidates = list.lines().filter_map(|line| {
        let (sha256, file) = line.split_once(char::is_whitespace)?;
        let file = file.trim_start().trim_start_matches('*');
        let version = file.strip_prefix("ExeWiz-")?.strip_suffix(&ending)?;
        let right = sha256.len() == 64 && sha256.bytes().all(|byte| byte.is_ascii_hexdigit());
        let version = Version::parse(version).ok()?;
        (right && version.pre.is_empty()).then_some(Release {
            version,
            file: file.to_owned(),
            sha256: sha256.to_ascii_lowercase(),
        })
    });
    // A stable release has exactly one installer per target. Never choose by line order.
    let release = candidates.next()?;
    candidates.next().is_none().then_some(release)
}

/// Returns false when the installed version is already current.
pub fn run(
    releases: &str,
    cache: &Path,
    local: bool,
    control: &Control,
    installed: Option<&Ewiz>,
) -> Result<bool, Failure> {
    if installed.is_some_and(|ewiz| !replaceable(ewiz)) {
        return Err("Update this copy of ExeWiz with its original installer.".into());
    }
    control.done.store(0, Ordering::Relaxed);
    control.set(Stage::Downloading);
    let release = newest(
        releases,
        &crate::library::current_target(),
        local,
        &control.cancel,
    )?;
    // Both the window and installer use the same release for comparison and download.
    if let Some(ewiz) = installed {
        let here = ewiz
            .version()
            .ok_or("Could not check the installed ExeWiz version.")?;
        if !release.version.cmp_precedence(&here).is_gt() {
            return Ok(false);
        }
    }
    let home = home().ok_or("Could not find your home folder.")?;
    let folder = cache
        .join("downloads")
        .join(format!("exewiz-{}", std::process::id()));
    std::fs::create_dir_all(&folder).map_err(|_| NO_ROOM)?;
    let file = folder.join(&release.file);
    let outcome = fetch(releases, &release, &file, local, control).and_then(|()| {
        control.set(Stage::Installing);
        os::place(&file, &folder, &home).map_err(Failure::Message)
    });
    let _ = std::fs::remove_dir_all(&folder);
    outcome.map(|()| true)
}

fn fetch(
    releases: &str,
    release: &Release,
    file: &Path,
    local: bool,
    control: &Control,
) -> Result<(), Failure> {
    let url = format!("{releases}/download/v{}/{}", release.version, release.file);
    let mut out = std::fs::File::create(file).map_err(|_| NO_ROOM)?;
    let (_, sha256) = net::download(
        &url,
        local,
        MAX_FILE,
        None,
        &mut out,
        &control.cancel,
        &|done| {
            control.done.store(done, Ordering::Relaxed);
        },
    )?;
    control.set(Stage::Checking);
    if sha256 != release.sha256 {
        return Err("ExeWiz did not arrive in one piece, so it was deleted. Try again.".into());
    }
    Ok(())
}

/// Whether this copy is one that `run` can replace.
pub fn replaceable(ewiz: &Ewiz) -> bool {
    let Some(home) = home() else { return false };
    let program = std::fs::canonicalize(&ewiz.program).unwrap_or_else(|_| ewiz.program.clone());
    os::own(&home)
        .iter()
        .map(|folder| std::fs::canonicalize(folder).unwrap_or_else(|_| folder.clone()))
        .any(|folder| program.starts_with(folder))
}

/// For the installers: makes sure that ExeWiz is here and up to date.
pub fn from_command_line(cache: &Path) -> Result<String, String> {
    let message = |failure| match failure {
        Failure::Cancelled => "Stopped.".to_owned(),
        Failure::Message(message) => message,
    };
    let installed = crate::exewiz::find();
    if installed.as_ref().is_some_and(|ewiz| !replaceable(ewiz)) {
        return Ok("ExeWiz is already installed.".to_owned());
    }
    if !run(
        RELEASES,
        cache,
        false,
        &Control::default(),
        installed.as_ref(),
    )
    .map_err(message)?
    {
        return Ok("The newest ExeWiz is already installed.".to_owned());
    }
    let version = crate::exewiz::find()
        .and_then(|ewiz| ewiz.version())
        .ok_or("ExeWiz was installed but does not start.")?;
    Ok(format!("ExeWiz {version} is installed."))
}

fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
}

/// Runs one of the system's own programs to its end.
fn call(command: &mut Command, problem: &str) -> Result<(), String> {
    match command.stdin(std::process::Stdio::null()).output() {
        Ok(output) if output.status.success() => Ok(()),
        _ => Err(problem.to_owned()),
    }
}

/// Puts the folder `new` at `place`. The old one comes back if that fails.
#[cfg(unix)]
fn swap(new: &Path, place: &Path) -> std::io::Result<()> {
    let old = new.with_extension("old");
    let had = place.symlink_metadata().is_ok();
    if had {
        std::fs::rename(place, &old)?;
    }
    if let Err(error) = std::fs::rename(new, place) {
        if had {
            let _ = std::fs::rename(&old, place);
        }
        return Err(error);
    }
    if had {
        let _ = std::fs::remove_dir_all(&old);
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests;

#[cfg(test)]
mod release_tests {
    use super::*;

    #[test]
    fn stable_installer_must_be_unambiguous() {
        let stable = format!("{}  ExeWiz-1.0.0-windows-x64-setup.exe", "f".repeat(64));
        let preview = stable.replace("1.0.0", "1.1.0-rc.3");
        let target = "windows-x64";
        assert_eq!(find(&preview, target), None);
        assert_eq!(find(&format!("{stable}\n{stable}"), target), None);
        let newer = stable.replace("1.0.0", "1.1.0");
        assert_eq!(find(&format!("{stable}\n{newer}"), target), None);
        for list in [
            format!("{preview}\n{stable}"),
            format!("{stable}\n{preview}"),
        ] {
            assert_eq!(find(&list, target).unwrap().version, Version::new(1, 0, 0));
        }
    }
}
