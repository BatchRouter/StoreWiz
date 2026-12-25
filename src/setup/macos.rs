//! `ExeWiz.app` goes to the Applications folder in the home folder.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::{NO_ROOM, call, swap};

const LSREGISTER: &str = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";

pub fn own(home: &Path) -> Vec<PathBuf> {
    vec![place_in(home)]
}

fn place_in(home: &Path) -> PathBuf {
    home.join("Applications/ExeWiz.app")
}

pub fn place(image: &Path, scratch: &Path, home: &Path) -> Result<(), String> {
    let place = place_in(home);
    // A folder of its own on the same disk, so that the last step is a rename.
    let staging = place.with_file_name(format!(".exewiz-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|_| NO_ROOM)?;
    let outcome = copy(image, &scratch.join("image"), &staging.join("ExeWiz.app")).and_then(|()| {
        swap(&staging.join("ExeWiz.app"), &place)
            .map_err(|_| "Could not put ExeWiz in place. Close it, then try again.".to_owned())
    });
    let _ = std::fs::remove_dir_all(&staging);
    outcome?;
    // Tells Finder that ExeWiz opens packages.
    let _ = call(Command::new(LSREGISTER).arg("-f").arg(&place), "");
    Ok(())
}

fn copy(image: &Path, mount: &Path, new: &Path) -> Result<(), String> {
    const PROBLEM: &str = "Could not open the ExeWiz disk image. Try again.";
    std::fs::create_dir_all(mount).map_err(|_| NO_ROOM)?;
    let attach = |command: &mut Command| {
        call(
            command
                .args(["attach", "-nobrowse", "-readonly", "-quiet", "-mountpoint"])
                .arg(mount)
                .arg(image),
            PROBLEM,
        )
    };
    // macOS sometimes says that the disk system is busy.
    let mut tries = 0;
    while let Err(problem) = attach(&mut Command::new("/usr/bin/hdiutil")) {
        tries += 1;
        if tries == 4 {
            return Err(problem);
        }
        std::thread::sleep(std::time::Duration::from_secs(tries * 2));
    }
    let outcome = call(
        Command::new("/usr/bin/ditto")
            .arg(mount.join("ExeWiz.app"))
            .arg(new),
        NO_ROOM,
    )
    .and_then(|()| {
        call(
            Command::new("/usr/bin/codesign")
                .args(["--verify", "--deep", "--strict"])
                .arg(new),
            "ExeWiz arrived damaged, so it was not installed. Try again.",
        )
    });
    let _ = call(
        Command::new("/usr/bin/hdiutil")
            .args(["detach", "-quiet", "-force"])
            .arg(mount),
        "",
    );
    outcome
}
