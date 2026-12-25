//! ExeWiz's own setup program does the work, for this account only.

use std::path::{Path, PathBuf};

use super::call;

pub fn own(_home: &Path) -> Vec<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|data| PathBuf::from(data).join("Programs").join("ExeWiz"))
        .into_iter()
        .collect()
}

pub fn place(setup: &Path, _scratch: &Path, _home: &Path) -> Result<(), String> {
    call(
        crate::net::command(setup).args([
            "/VERYSILENT",
            "/SUPPRESSMSGBOXES",
            "/NORESTART",
            "/TASKS=associate,addtopath",
        ]),
        "ExeWiz's setup did not finish. Close ExeWiz, then try again.",
    )
}
