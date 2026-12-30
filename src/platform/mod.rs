pub(crate) mod autostart;
pub(crate) mod edit;
pub(crate) mod hotkeys;
pub(crate) mod instance;
pub(crate) mod notify;
pub(crate) mod protocol;
mod registry;

use std::path::Path;

pub(crate) fn open(path: &Path) {
    let _ = std::process::Command::new("explorer").arg(path).spawn();
}

pub(crate) fn show_in_folder(path: &Path) {
    let _ = std::process::Command::new("explorer").arg(format!("/select,{}", path.display())).spawn();
}
