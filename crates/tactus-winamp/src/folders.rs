use crate::wide::read;
use std::path::PathBuf;
use std::ptr::null_mut;
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::UI::Shell::{FOLDERID_Music, KF_FLAG_DEFAULT, SHGetKnownFolderPath};

const DOWNLOADS: &str = "Yandex Music";

/// The listener's Music folder, wherever Windows has moved it.
fn music() -> Option<PathBuf> {
    let mut path = null_mut();
    // SAFETY: FOLDERID_Music is a static GUID, a null token means the current user, and `path` receives a string the shell allocates.
    let result = unsafe { SHGetKnownFolderPath(&FOLDERID_Music, KF_FLAG_DEFAULT as u32, null_mut(), &raw mut path) };
    // SAFETY: on success `path` is a NUL-terminated string; on failure it is null, which read accepts.
    let folder = (result >= 0).then(|| unsafe { read(path) });
    // SAFETY: the shell allocated `path` with CoTaskMemAlloc, or left it null, and it isn't used after this.
    unsafe { CoTaskMemFree(path.cast()) };
    folder.filter(|folder| !folder.is_empty()).map(PathBuf::from)
}

/// Where downloads go unless the listener picked a folder.
pub fn default_downloads() -> PathBuf {
    let profile = || std::env::var_os("USERPROFILE").map(|profile| PathBuf::from(profile).join("Music"));
    music().or_else(profile).unwrap_or_else(std::env::temp_dir).join(DOWNLOADS)
}

/// The folder downloads go to, for the folder saved in the settings.
pub fn downloads(saved: &str) -> PathBuf {
    match saved.trim() {
        "" => default_downloads(),
        folder => PathBuf::from(folder),
    }
}
