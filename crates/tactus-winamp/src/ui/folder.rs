use crate::wide::{read, wide};
use std::ffi::c_void;
use std::io::{Error, Result};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows_sys::Win32::UI::Shell::{
    FILEOPENDIALOGOPTIONS, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, SHCreateItemFromParsingName, SIGDN,
    SIGDN_FILESYSPATH,
};
use windows_sys::core::{GUID, HRESULT, PCWSTR, PWSTR};

const IID_FILE_DIALOG: GUID = GUID::from_u128(0x42f85136_db7e_439c_85f1_e4075d135fc8);
const IID_SHELL_ITEM: GUID = GUID::from_u128(0x43826d1e_e718_42ee_bc55_a1e261c37bfe);
const CANCELLED: HRESULT = 0x8007_04C7_u32 as HRESULT;

type Method<T> = unsafe extern "system" fn(*mut c_void, T) -> HRESULT;

#[repr(C)]
struct Unknown {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[repr(C)]
struct FileDialog {
    unknown: Unknown,
    show: Method<HWND>,
    set_file_types_to_unadvise: [usize; 5],
    set_options: Method<FILEOPENDIALOGOPTIONS>,
    get_options: Method<*mut FILEOPENDIALOGOPTIONS>,
    set_default_folder: usize,
    set_folder: Method<*mut c_void>,
    get_folder_to_get_file_name: [usize; 4],
    set_title: Method<PCWSTR>,
    set_labels: [usize; 2],
    get_result: Method<*mut *mut c_void>,
}

#[repr(C)]
struct ShellItem {
    unknown: Unknown,
    bind_to_handler: usize,
    get_parent: usize,
    get_display_name: unsafe extern "system" fn(*mut c_void, SIGDN, *mut PWSTR) -> HRESULT,
}

struct Object<V>(*mut *const V);

impl<V> Object<V> {
    fn raw(&self) -> *mut c_void {
        self.0.cast()
    }

    fn methods(&self) -> &V {
        // SAFETY: the object is live until drop, and its first field points to its vtable, which starts with V.
        unsafe { &**self.0 }
    }
}

impl<V> Drop for Object<V> {
    fn drop(&mut self) {
        // SAFETY: every COM vtable starts with IUnknown, and this releases the one reference the object holds.
        unsafe { ((*(*self.0).cast::<Unknown>()).release)(self.raw()) };
    }
}

fn check(result: HRESULT) -> Result<()> {
    if result < 0 { Err(Error::from_raw_os_error(result)) } else { Ok(()) }
}

fn item(path: &Path) -> Option<Object<ShellItem>> {
    let path = wide(&path.to_string_lossy());
    let mut item = null_mut();
    // SAFETY: `path` is NUL-terminated and outlives the call, and `item` receives an IShellItem on success.
    let result = unsafe { SHCreateItemFromParsingName(path.as_ptr(), null_mut(), &IID_SHELL_ITEM, &raw mut item) };
    (result >= 0 && !item.is_null()).then(|| Object(item.cast()))
}

fn path_of(item: &Object<ShellItem>) -> Result<PathBuf> {
    let mut name = null_mut();
    // SAFETY: `item` is a live IShellItem, and `name` receives a string the shell allocates.
    check(unsafe { (item.methods().get_display_name)(item.raw(), SIGDN_FILESYSPATH, &raw mut name) })?;
    // SAFETY: on success `name` is a NUL-terminated string.
    let path = unsafe { read(name) };
    // SAFETY: the shell allocated `name` with CoTaskMemAlloc, and it isn't used after this.
    unsafe { CoTaskMemFree(name.cast()) };
    Ok(PathBuf::from(path))
}

fn ask(owner: HWND, title: &str, start: &Path) -> Result<Option<PathBuf>> {
    let mut dialog = null_mut();
    // SAFETY: the class and interface ids are static, and `dialog` receives an IFileDialog on success.
    check(unsafe {
        CoCreateInstance(&FileOpenDialog, null_mut(), CLSCTX_INPROC_SERVER, &IID_FILE_DIALOG, &raw mut dialog)
    })?;
    let dialog = Object::<FileDialog>(dialog.cast());
    let methods = dialog.methods();
    let mut options = 0;
    // SAFETY: `dialog` is a live IFileDialog, and `options` is a live integer it fills in.
    check(unsafe { (methods.get_options)(dialog.raw(), &raw mut options) })?;
    // SAFETY: `dialog` is a live IFileDialog.
    check(unsafe { (methods.set_options)(dialog.raw(), options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM) })?;
    let title = wide(title);
    // SAFETY: `dialog` is a live IFileDialog, and `title` is NUL-terminated and outlives the call.
    check(unsafe { (methods.set_title)(dialog.raw(), title.as_ptr()) })?;
    if let Some(folder) = item(start) {
        // SAFETY: `dialog` is a live IFileDialog, and `folder` is a live IShellItem, which the dialog keeps its own reference to.
        check(unsafe { (methods.set_folder)(dialog.raw(), folder.raw()) })?;
    }
    // SAFETY: `dialog` is a live IFileDialog, and user32 validates the owner handle.
    match unsafe { (methods.show)(dialog.raw(), owner) } {
        CANCELLED => return Ok(None),
        result => check(result)?,
    }
    let mut chosen = null_mut();
    // SAFETY: `dialog` is a live IFileDialog, and `chosen` receives an IShellItem on success.
    check(unsafe { (methods.get_result)(dialog.raw(), &raw mut chosen) })?;
    path_of(&Object(chosen.cast())).map(Some)
}

pub fn pick_folder(owner: HWND, title: &str, start: &Path) -> Result<Option<PathBuf>> {
    // SAFETY: a null reserved pointer is required, and a failure only means COM was set up differently on this thread.
    let initialized =
        unsafe { CoInitializeEx(null_mut(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32) } >= 0;
    let chosen = ask(owner, title, start);
    if initialized {
        // SAFETY: balances the successful CoInitializeEx above, after every COM object was released.
        unsafe { CoUninitialize() };
    }
    chosen
}
