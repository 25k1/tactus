use crate::wide::wide;
use std::ffi::CStr;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};

pub const INPUT_MODULE: &str = "in_yandex.dll";
pub const GENERAL_MODULE: &str = "gen_yandex.dll";
pub const REMEMBER_TRACKS: &CStr = c"tactusRememberTracks";
pub const SHOW_SETTINGS: &CStr = c"tactusShowSettings";

pub type RememberTracks = unsafe extern "C" fn(*const u8, usize);
pub type ShowSettings = unsafe extern "C" fn(isize);

/// # Safety
/// `F` must be the exact function pointer type of the export.
pub unsafe fn function<F: Copy>(module: &str, name: &CStr) -> Option<F> {
    const { assert!(size_of::<F>() == size_of::<usize>()) };
    let name_wide = wide(module);
    // SAFETY: `name_wide` is NUL-terminated and outlives the call.
    let module = unsafe { GetModuleHandleW(name_wide.as_ptr()) };
    if module.is_null() {
        return None;
    }
    // SAFETY: `module` was checked to be non-null, and `name` is a NUL-terminated C string.
    let function = unsafe { GetProcAddress(module, name.as_ptr().cast()) }?;
    // SAFETY: F is pointer-sized (asserted above), and the caller guarantees it is the signature the export really has.
    Some(unsafe { std::mem::transmute_copy(&function) })
}
