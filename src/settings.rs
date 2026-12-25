//! Where StoreWiz keeps things, and the list of libraries.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub const STANDARD_LIBRARY: &str = "https://batchrouter.github.io/StoreWiz/library/index.json";
const MAX_LIBRARIES: usize = 32;
const MAX_FILE: u64 = 1024 * 1024;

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

fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    std::fs::metadata(path)
        .ok()
        .filter(|meta| meta.len() <= MAX_FILE)?;
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn write(path: &Path, value: &impl Serialize) -> std::io::Result<()> {
    std::fs::create_dir_all(path.parent().unwrap_or(path))?;
    let temporary = path.with_extension("json.new");
    std::fs::write(&temporary, serde_json::to_vec_pretty(value)?)?;
    std::fs::rename(temporary, path)
}

/// The saved libraries in the order they count. Without a readable file, the
/// standard library.
pub fn load(config: &Path, local: bool) -> Vec<String> {
    let Some(file) = read::<File>(&config.join("libraries.json")) else {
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
    let file = File {
        libraries: libraries.to_vec(),
    };
    write(&config.join("libraries.json"), &file)
        .map_err(|_| "Could not save the libraries. Check the free space on this disk.".into())
}

/// The library that an installed app came from. It says nothing about another
/// version of the app, because StoreWiz did not install that one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Origin {
    pub library: String,
    pub version: String,
}

/// By the id of the app.
pub type Origins = BTreeMap<String, Origin>;

pub fn origins(config: &Path) -> Origins {
    read(&config.join("origins.json")).unwrap_or_default()
}

/// Notes where an app came from, or forgets it. When this cannot be saved, the
/// next update of the app asks first.
pub fn note_origin(config: &Path, id: &str, origin: Option<Origin>) -> Origins {
    // Another window can have added something.
    let mut all = origins(config);
    match origin {
        Some(origin) => all.insert(id.to_owned(), origin),
        None => all.remove(id),
    };
    let _ = write(&config.join("origins.json"), &all);
    all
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

    #[test]
    fn where_apps_came_from_is_kept_and_forgotten() {
        let folder = tempfile::tempdir().unwrap();
        let config = folder.path().join("new");
        let origin = |version: &str| Origin {
            library: STANDARD_LIBRARY.into(),
            version: version.into(),
        };
        assert!(origins(&config).is_empty());
        note_origin(&config, "org.example.a", Some(origin("1.0.0")));
        note_origin(&config, "org.example.b", Some(origin("1.0.0")));
        note_origin(&config, "org.example.a", Some(origin("2.0.0")));
        let all = note_origin(&config, "org.example.b", None);
        assert_eq!(all, [("org.example.a".into(), origin("2.0.0"))].into());
        assert_eq!(origins(&config), all);
        std::fs::write(config.join("origins.json"), "{broken").unwrap();
        assert!(origins(&config).is_empty());
    }
}
