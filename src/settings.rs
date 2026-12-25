//! Where StoreWiz keeps things, and the list of libraries.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const STANDARD_LIBRARY: &str = "https://batchrouter.github.io/StoreWiz/library/index.json";
const MAX_LIBRARIES: usize = 32;
const MAX_FILE: u64 = 128 * 1024;

#[derive(Clone, Debug)]
pub struct Folders {
    pub config: PathBuf,
    pub cache: PathBuf,
}

/// The per-user folders of this system.
pub fn folders() -> Result<Folders, String> {
    folders_from(|key| std::env::var_os(key).map(PathBuf::from))
}

/// Without a folder of its own StoreWiz stops. A shared one, such as `/tmp`,
/// can hold files that somebody else prepared.
fn folders_from(env: impl Fn(&str) -> Option<PathBuf>) -> Result<Folders, String> {
    let env = |key| env(key).filter(|path| path.is_absolute());
    let under_home = |rest: &str| env("HOME").map(|home| home.join(rest));
    let (config, cache) = if cfg!(windows) {
        (env("APPDATA"), env("LOCALAPPDATA"))
    } else if cfg!(target_os = "macos") {
        (
            under_home("Library/Application Support"),
            under_home("Library/Caches"),
        )
    } else {
        (
            env("XDG_CONFIG_HOME").or_else(|| under_home(".config")),
            env("XDG_CACHE_HOME").or_else(|| under_home(".cache")),
        )
    };
    let (Some(config), Some(cache)) = (config, cache) else {
        return Err(if cfg!(windows) {
            "StoreWiz cannot find your settings folders. Set APPDATA and LOCALAPPDATA to their full paths."
        } else {
            "StoreWiz cannot find your home folder. Set HOME to its full path."
        }
        .to_owned());
    };
    Ok(Folders {
        config: config.join("StoreWiz"),
        cache: cache.join("StoreWiz"),
    })
}

#[derive(Serialize, Deserialize)]
struct File {
    libraries: Vec<String>,
}

/// The saved libraries in the order they count. Without a readable file, the
/// standard library.
pub fn load(config: &Path, local: bool) -> Vec<String> {
    let path = config.join("libraries.json");
    let saved = std::fs::metadata(&path)
        .ok()
        .filter(|meta| meta.len() <= MAX_FILE)
        .and_then(|_| std::fs::read(&path).ok())
        .and_then(|bytes| serde_json::from_slice::<File>(&bytes).ok());
    let Some(file) = saved else {
        return vec![STANDARD_LIBRARY.to_owned()];
    };
    let mut list: Vec<String> = Vec::new();
    for url in file.libraries {
        if crate::library::web_address(&url, local) && !list.contains(&url) {
            list.push(url);
        }
    }
    list.truncate(MAX_LIBRARIES);
    list
}

pub fn save(config: &Path, libraries: &[String]) -> Result<(), String> {
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(config)?;
        let file = File {
            libraries: libraries.to_vec(),
        };
        let temporary = config.join("libraries.json.new");
        std::fs::write(&temporary, serde_json::to_vec_pretty(&file)?)?;
        std::fs::rename(temporary, config.join("libraries.json"))
    };
    write().map_err(|_| "Could not save the libraries. Check the free space on this disk.".into())
}

/// Adds what a person typed to the end of the list.
pub fn add(list: &mut Vec<String>, typed: &str, local: bool) -> Result<(), String> {
    let url = typed.trim();
    if !crate::library::web_address(url, local) {
        return Err("Enter the https address of a library's index.json.".into());
    }
    if list.iter().any(|known| known == url) {
        return Err("This library is already in the list.".into());
    }
    if list.len() >= MAX_LIBRARIES {
        return Err("Remove a library before adding another one.".into());
    }
    list.push(url.to_owned());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_home_folder_there_is_an_error() {
        assert!(folders_from(|_| None).is_err());
        assert!(folders_from(|_| Some("relative".into())).is_err());
        let own = std::env::temp_dir();
        let found = folders_from(|_| Some(own.clone())).unwrap();
        assert!(found.config.starts_with(&own) && found.cache.starts_with(&own));
    }

    #[test]
    fn saved_libraries_come_back_and_bad_ones_are_dropped() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(load(folder.path(), false), [STANDARD_LIBRARY]);
        let mut list = load(folder.path(), false);
        add(&mut list, "  https://example.org/index.json ", false).unwrap();
        assert!(add(&mut list, "https://example.org/index.json", false).is_err());
        assert!(add(&mut list, "http://example.org/index.json", false).is_err());
        list.push("ftp://x".into());
        save(folder.path(), &list).unwrap();
        assert_eq!(load(folder.path(), false).len(), 2);
        save(folder.path(), &[]).unwrap();
        assert!(load(folder.path(), false).is_empty());
        std::fs::write(folder.path().join("libraries.json"), "{broken").unwrap();
        assert_eq!(load(folder.path(), false), [STANDARD_LIBRARY]);
    }
}
