//! The portable kit goes to `~/.local/lib/exewiz`, the place ExeWiz's own
//! install script uses, with commands, a menu entry and the file type.

use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::{NO_ROOM, call, swap};

pub fn own(home: &Path) -> Vec<PathBuf> {
    vec![folder(home)]
}

pub(super) fn folder(home: &Path) -> PathBuf {
    home.join(".local/lib/exewiz")
}

pub fn place(kit: &Path, _scratch: &Path, home: &Path) -> Result<(), String> {
    program(kit, home)?;
    // Its own folder means that ExeWiz is being tried out, not installed.
    if std::env::var_os("EXEWIZ_HOME").is_none() {
        let data = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|data| data.is_absolute())
            .unwrap_or_else(|| home.join(".local/share"));
        // ExeWiz works without these. They let a double-click open packages,
        // and let the installed apps have menu entries.
        let _ = desktop(&data, &folder(home));
    }
    Ok(())
}

/// The program's folder and its commands.
pub(super) fn program(kit: &Path, home: &Path) -> Result<(), String> {
    let place = folder(home);
    let new = place.with_file_name(format!(".exewiz-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&new);
    std::fs::create_dir_all(&new).map_err(|_| NO_ROOM)?;
    let outcome = unpack(kit, &new).and_then(|()| {
        swap(&new, &place)
            .map_err(|_| "Could not put ExeWiz in place. Close it, then try again.".to_owned())
    });
    let _ = std::fs::remove_dir_all(&new);
    outcome?;
    link(home, "ewiz", &place.join("ewiz"));
    link(home, "exewiz", &place.join("ExeWiz"));
    Ok(())
}

fn unpack(kit: &Path, new: &Path) -> Result<(), String> {
    let mut tar = Command::new("tar");
    tar.arg("-xzf").arg(kit).arg("-C").arg(new);
    call(
        tar.arg("--no-same-owner"),
        "Could not unpack ExeWiz. Check the free space on this disk.",
    )?;
    // An old system can lack something the program needs.
    call(
        Command::new(new.join("ewiz")).arg("--version"),
        "This ExeWiz does not run on this computer. Your system may be too old for it.",
    )
}

/// A command in `~/.local/bin`. A file that is not our link stays.
fn link(home: &Path, name: &str, program: &Path) {
    let link = home.join(".local/bin").join(name);
    if let Some(folder) = link.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let gone = !link.exists();
    let ours = std::fs::read_link(&link).is_ok_and(|to| gone || to == program);
    if ours {
        let _ = std::fs::remove_file(&link);
    }
    let _ = std::os::unix::fs::symlink(program, &link);
}

/// What ExeWiz does itself when it is asked to open packages: a copy of the
/// program that menu entries start, with the same file names, and an icon.
pub(super) fn desktop(data: &Path, place: &Path) -> std::io::Result<()> {
    let launcher = data.join("ExeWiz/launcher/ExeWiz");
    let mut private = std::fs::DirBuilder::new();
    private.recursive(true).mode(0o700);
    private.create(data.join("ExeWiz"))?;
    std::fs::create_dir_all(data.join("ExeWiz/launcher"))?;
    // A program that runs cannot be written to, but it can be replaced.
    let new = launcher.with_extension("new");
    std::fs::copy(place.join("ExeWiz"), &new)?;
    std::fs::rename(&new, &launcher)?;
    let program = quoted(&launcher);
    let write = |path: PathBuf, text: String| {
        std::fs::create_dir_all(path.parent().unwrap_or(data))?;
        std::fs::write(path, text)
    };
    let icons = data.join("icons/hicolor/scalable/apps");
    std::fs::create_dir_all(&icons)?;
    std::fs::copy(
        place.join("site/assets/exewiz.svg"),
        icons.join("com.batchrouter.ExeWiz.svg"),
    )?;
    let entry = |more: &str| {
        format!("[Desktop Entry]\nType=Application\nName=ExeWiz\nTerminal=false\n{more}\n")
    };
    write(
        data.join("applications/com.batchrouter.ExeWiz.Launcher.desktop"),
        entry(&format!(
            "Comment=Run .ewz apps and make packages\nExec={program}\n\
             Icon=com.batchrouter.ExeWiz\nCategories=Utility;"
        )),
    )?;
    write(
        data.join("applications/com.batchrouter.ExeWiz.desktop"),
        entry(&format!(
            "Exec={program} %f\nIcon=com.batchrouter.ExeWiz\nNoDisplay=true\n\
             MimeType=application/x-exewiz;"
        )),
    )?;
    write(
        data.join("mime/packages/com.batchrouter.ExeWiz.xml"),
        MIME.to_owned(),
    )?;
    for (program, folder) in [
        ("update-mime-database", "mime"),
        ("update-desktop-database", "applications"),
    ] {
        let _ = call(Command::new(program).arg(data.join(folder)), "");
    }
    Ok(())
}

/// A path as one `Exec` argument. The value is read twice, so each special
/// character is escaped twice.
pub(super) fn quoted(path: &Path) -> String {
    let mut text = String::from("\"");
    for character in path.to_string_lossy().chars() {
        match character {
            '%' => text.push_str("%%"),
            '\\' => text.push_str(r"\\\\"),
            '"' | '$' | '`' => {
                text.push_str(r"\\");
                text.push(character);
            }
            _ => text.push(character),
        }
    }
    text.push('"');
    text
}

const MIME: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
  <mime-type type="application/x-exewiz">
    <comment>ExeWiz package</comment>
    <glob pattern="*.ewz" weight="80"/>
    <glob pattern="*.ewiz" weight="80"/>
  </mime-type>
</mime-info>
"#;
