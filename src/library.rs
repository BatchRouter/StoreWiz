//! The package library: reading `index.json`, checking it, joining several
//! libraries, searching and choosing the download for this computer.
//!
//! An index comes from the network, so every value is checked here. A bad entry
//! is left out. A bad file is refused as a whole.

use std::collections::{HashMap, HashSet};
use std::net::Ipv6Addr;

use semver::Version;
use serde::Deserialize;

use crate::settings::STANDARD_LIBRARY;

/// The only index format this version reads.
pub const FORMAT: u64 = 1;
pub const MAX_INDEX: u64 = 4 * 1024 * 1024;
pub const MAX_ICON: u64 = 64 * 1024;
pub const MAX_PACKAGE: u64 = 4 * 1024 * 1024 * 1024;
const MAX_APPS: usize = 5000;
const MAX_URL: usize = 2048;

/// The fixed categories, in the order they are listed.
pub const CATEGORIES: [(&str, &str); 8] = [
    ("files", "Files"),
    ("system", "System"),
    ("developer", "Developer"),
    ("work", "Work"),
    ("internet", "Internet"),
    ("media", "Media"),
    ("games", "Games"),
    ("other", "Other"),
];

pub const TARGETS: [(&str, &str); 7] = [
    ("windows-x64", "Windows (x64)"),
    ("windows-arm64", "Windows (ARM64)"),
    ("linux-x64", "Linux (x64)"),
    ("linux-arm64", "Linux (ARM64)"),
    ("macos-x64", "macOS (Intel)"),
    ("macos-arm64", "macOS (Apple silicon)"),
    ("any", "any computer"),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Package {
    pub targets: Vec<String>,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Icon {
    /// Where to download it from.
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub description: String,
    pub publisher: String,
    pub homepage: String,
    pub source: String,
    pub stars: Option<u64>,
    pub license: String,
    pub categories: Vec<String>,
    pub version: Version,
    pub released: String,
    pub packages: Vec<Package>,
    pub icon: Option<Icon>,
    /// The name of the library this entry came from, and its address.
    pub library: String,
    pub from: String,
}

impl App {
    /// The package to download on `target`, if the app has one.
    pub fn package(&self, target: &str) -> Option<&Package> {
        let has = |wanted: &str| {
            self.packages
                .iter()
                .find(|package| package.targets.iter().any(|t| t == wanted))
        };
        has(target).or_else(|| has("any"))
    }

    /// The computers this app has builds for, in words.
    pub fn computers(&self) -> String {
        TARGETS
            .iter()
            .filter(|(key, _)| {
                self.packages
                    .iter()
                    .any(|package| package.targets.iter().any(|t| t == key))
            })
            .map(|(_, name)| *name)
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Whether this entry is newer than the installed version.
    pub fn newer_than(&self, installed: &str) -> bool {
        Version::parse(installed)
            .is_ok_and(|installed| self.version.cmp_precedence(&installed).is_gt())
    }
}

#[derive(Clone, Debug)]
pub struct Library {
    pub name: String,
    pub apps: Vec<App>,
    /// Entries that were left out because they did not pass the checks.
    pub skipped: usize,
    /// Entries that were left out because only the standard library may have them.
    pub reserved: usize,
}

#[derive(Debug, PartialEq)]
pub enum Problem {
    TooLarge,
    NotALibrary,
    NewerFormat,
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::TooLarge => "This library is too large to read.",
            Self::NotALibrary => "This address is not a StoreWiz library. Check the address.",
            Self::NewerFormat => "This library needs a newer StoreWiz.",
        })
    }
}

/// What this computer is called in an index.
pub fn current_target() -> String {
    let os = std::env::consts::OS;
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    };
    format!("{os}-{arch}")
}

#[derive(Deserialize)]
struct RawIndex {
    name: String,
    apps: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
struct RawApp {
    id: String,
    name: String,
    summary: String,
    description: String,
    publisher: String,
    homepage: String,
    source: String,
    #[serde(default)]
    stars: serde_json::Value,
    license: String,
    categories: Vec<String>,
    version: String,
    released: String,
    packages: Vec<RawPackage>,
    #[serde(default)]
    icon: Option<RawIcon>,
}

#[derive(Deserialize)]
struct RawPackage {
    targets: Vec<String>,
    url: String,
    size: u64,
    sha256: String,
}

#[derive(Deserialize)]
struct RawIcon {
    path: String,
    sha256: String,
    size: u64,
}

/// Reads an index that was fetched from `from`. `local` also allows
/// `http://127.0.0.1` addresses, for tests.
pub fn parse(bytes: &[u8], from: &str, local: bool) -> Result<Library, Problem> {
    if bytes.len() as u64 > MAX_INDEX {
        return Err(Problem::TooLarge);
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| Problem::NotALibrary)?;
    match value.get("format").and_then(serde_json::Value::as_u64) {
        Some(FORMAT) => {}
        Some(_) => return Err(Problem::NewerFormat),
        None => return Err(Problem::NotALibrary),
    }
    let raw: RawIndex = serde_json::from_value(value).map_err(|_| Problem::NotALibrary)?;
    if !line(&raw.name, 60) {
        return Err(Problem::NotALibrary);
    }
    if raw.apps.len() > MAX_APPS {
        return Err(Problem::TooLarge);
    }
    let mut seen = HashSet::new();
    let mut reserved = 0;
    let total = raw.apps.len();
    let apps: Vec<App> = raw
        .apps
        .into_iter()
        .filter_map(|value| serde_json::from_value::<RawApp>(value).ok())
        .filter_map(|app| check(app, &raw.name, from, local))
        .filter(|app| {
            let fine = may_list(from, &app.id);
            reserved += usize::from(!fine);
            fine
        })
        .filter(|app| seen.insert(app.id.clone()))
        .collect();
    Ok(Library {
        skipped: total - apps.len() - reserved,
        reserved,
        name: raw.name,
        apps,
    })
}

/// Only the standard library lists BatchRouter's own apps, so that no other one
/// can pass for them. A plain http address gets here only in tests, where the
/// standard library is tried out before it is published.
fn may_list(from: &str, id: &str) -> bool {
    from == STANDARD_LIBRARY || from.starts_with("http://") || !id.starts_with("com.batchrouter.")
}

fn check(raw: RawApp, library: &str, from: &str, local: bool) -> Option<App> {
    let version = Version::parse(&raw.version).ok()?;
    let ok = valid_id(&raw.id)
        && raw.version.len() <= 100
        && line(&raw.name, 60)
        && line(&raw.summary, 90)
        && line(&raw.description, 1000)
        && line(&raw.publisher, 60)
        && line(&raw.license, 100)
        && line(&raw.released, 10)
        && web_address(&raw.homepage, false)
        && web_address(&raw.source, false)
        && (1..=8).contains(&raw.categories.len())
        && (1..=8).contains(&raw.packages.len());
    if !ok {
        return None;
    }
    let mut targets = HashSet::new();
    for package in &raw.packages {
        let fine = web_address(&package.url, local)
            && hex64(&package.sha256)
            && (1..=MAX_PACKAGE).contains(&package.size)
            && !package.targets.is_empty()
            && package.targets.iter().all(|target| {
                TARGETS.iter().any(|(key, _)| key == target) && targets.insert(target.clone())
            });
        if !fine {
            return None;
        }
    }
    let mut categories: Vec<String> = raw
        .categories
        .into_iter()
        .map(|category| {
            if CATEGORIES.iter().any(|(key, _)| *key == category) {
                category
            } else {
                "other".to_owned()
            }
        })
        .collect();
    categories.sort();
    categories.dedup();
    let icon = raw.icon.and_then(|icon| {
        let name = icon.path.strip_prefix("icons/")?;
        let plain = !name.starts_with('.')
            && name.ends_with(".png")
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b".-".contains(&b));
        if !plain || !hex64(&icon.sha256) || !(1..=MAX_ICON).contains(&icon.size) {
            return None;
        }
        let folder = &from[..from.rfind('/')? + 1];
        Some(Icon {
            url: format!("{folder}{}", icon.path),
            sha256: icon.sha256,
            size: icon.size,
        })
    });
    Some(App {
        id: raw.id,
        name: raw.name,
        summary: raw.summary,
        description: raw.description,
        publisher: raw.publisher,
        homepage: raw.homepage,
        source: raw.source,
        stars: raw.stars.as_u64(),
        license: raw.license,
        categories,
        version,
        released: raw.released,
        packages: raw
            .packages
            .into_iter()
            .map(|p| Package {
                targets: p.targets,
                url: p.url,
                size: p.size,
                sha256: p.sha256,
            })
            .collect(),
        icon,
        library: library.to_owned(),
        from: from.to_owned(),
    })
}

/// ExeWiz's rule for application ids.
pub fn valid_id(id: &str) -> bool {
    let reserved = |part: &str| {
        matches!(part, "con" | "prn" | "aux" | "nul")
            || (part.len() == 4
                && (part.starts_with("com") || part.starts_with("lpt"))
                && part.ends_with(|c: char| c.is_ascii_digit()))
    };
    !id.is_empty()
        && id.len() <= 100
        && !reserved(id.split('.').next().unwrap_or(""))
        && id.split('.').all(|part| {
            part.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
                && part
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        })
}

/// A character that can hide or reorder text.
pub fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}

/// One line of plain text with at most `max` characters.
fn line(text: &str, max: usize) -> bool {
    !text.trim().is_empty() && text.chars().count() <= max && !text.chars().any(hidden)
}

pub(crate) fn hex64(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// An https address without a login or fragment. `local` also allows
/// `http://127.0.0.1`.
pub fn web_address(url: &str, local: bool) -> bool {
    let rest = url.strip_prefix("https://").or_else(|| {
        url.strip_prefix("http://")
            .filter(|rest| local && is_loopback(rest))
    });
    let Some(rest) = rest else { return false };
    url.len() <= MAX_URL
        && plain_host(rest.split(['/', '?']).next().unwrap_or(""))
        && !url.contains(['#', '\\', '"', ' '])
        && !url.chars().any(hidden)
}

/// A host in plain ASCII with an optional port. Letters of other alphabets can
/// look the same, so such a name has to be written in its `xn--` form.
fn plain_host(host: &str) -> bool {
    let (right, port) = if let Some(rest) = host.strip_prefix('[') {
        let Some((address, port)) = rest.split_once(']') else {
            return false;
        };
        (address.parse::<Ipv6Addr>().is_ok(), port)
    } else {
        let (name, port) = host.split_at(host.find(':').unwrap_or(host.len()));
        let right = name.starts_with(|c: char| c.is_ascii_alphanumeric())
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b));
        (right, port)
    };
    let port = port.is_empty()
        || port.strip_prefix(':').is_some_and(|port| {
            port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().is_ok()
        });
    right && port
}

fn is_loopback(rest: &str) -> bool {
    let host = rest.split(['/', '?']).next().unwrap_or("");
    host == "127.0.0.1"
        || host
            .strip_prefix("127.0.0.1:")
            .is_some_and(|port| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()))
}

/// All apps of several libraries. When two offer the same id, the one that
/// `wins` counts, or else the earlier one. `None` leaves an entry out.
pub fn join<'a>(
    libraries: impl IntoIterator<Item = &'a Library>,
    wins: impl Fn(&App) -> Option<bool>,
) -> Vec<App> {
    let mut found: HashMap<&str, &App> = HashMap::new();
    for app in libraries.into_iter().flat_map(|library| &library.apps) {
        let Some(wins) = wins(app) else { continue };
        if wins || !found.contains_key(app.id.as_str()) {
            found.insert(&app.id, app);
        }
    }
    let mut apps: Vec<App> = found.into_values().cloned().collect();
    // Rank only after resolving library precedence and installed origins.
    apps.sort_by_cached_key(|app| {
        (
            std::cmp::Reverse(app.stars),
            app.name.to_lowercase(),
            app.id.clone(),
        )
    });
    apps
}

/// How well `app` matches, lower is better. `None` when a word is missing.
pub fn rank(app: &App, query: &str) -> Option<u8> {
    let query = query.trim().to_lowercase();
    let name = app.name.to_lowercase();
    let summary = app.summary.to_lowercase();
    let all = format!(
        "{name} {summary} {} {} {} {}",
        app.description.to_lowercase(),
        app.publisher.to_lowercase(),
        app.id,
        app.categories.join(" ")
    );
    if !query.split_whitespace().all(|word| all.contains(word)) {
        return None;
    }
    Some(if name.starts_with(&query) {
        0
    } else if name.contains(&query) {
        1
    } else if summary.contains(&query) {
        2
    } else {
        3
    })
}

#[cfg(test)]
pub(crate) mod tests;
