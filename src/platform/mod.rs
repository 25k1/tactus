pub(crate) mod autostart;
pub(crate) mod edit;
pub(crate) mod hotkeys;
pub(crate) mod instance;
pub(crate) mod notify;
pub(crate) mod protocol;
mod registry;

use std::path::Path;

pub(crate) fn open(path: &Path) -> std::io::Result<()> {
    std::process::Command::new("explorer").arg(path).spawn().map(drop)
}

pub(crate) fn show_in_folder(path: &Path) -> std::io::Result<()> {
    std::process::Command::new("explorer").arg(format!("/select,{}", path.display())).spawn().map(drop)
}
