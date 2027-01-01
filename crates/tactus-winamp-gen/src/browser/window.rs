use super::Browser;
use super::form::{ABOUT, FILTER_TEXT, LIST, PLACES_LIST, SEARCH, SECTION, SETTINGS};
use crate::session::{self, Session};
use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Mutex, Once};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tactus_api::sync::Guard;
use tactus_winamp::guard;
use tactus_winamp::text::text;
use tactus_winamp::ui::controls;
use tactus_winamp::wide::wide;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::COLOR_BTNFACE;
use windows_sys::Win32::UI::Controls::{
    ICC_LISTVIEW_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx, LVIS_SELECTED, LVN_GETDISPINFOW, LVN_ITEMCHANGED,
    LVN_KEYDOWN, LVN_ODFINDITEMW, NM_DBLCLK, NMHDR, NMLISTVIEW, NMLVDISPINFOW, NMLVFINDITEMW, NMLVKEYDOWN,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, GetKeyState, IsWindowEnabled, VK_BACK, VK_CONTROL, VK_F5, VK_F7, VK_LEFT, VK_RIGHT, VK_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "TactusYandexBrowser";
const WM_INBOX: u32 = WM_APP + 1;
const WM_PICK_PLAYLIST: u32 = WM_APP + 2;
const PLACE_TIMER: usize = 1;
const PLACE_DELAY: u32 = 400;
const WIDTH: i32 = 860;
const HEIGHT: i32 = 620;

type Update = Box<dyn FnOnce(&mut Browser) + Send>;

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static INBOX: Mutex<Vec<Update>> = Mutex::new(Vec::new());
static CLASS_REGISTERED: Once = Once::new();
static THREAD: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);
const CLOSE_WAIT: Duration = Duration::from_secs(2);

thread_local! {
    static BROWSER: RefCell<Option<Browser>> = const { RefCell::new(None) };
    static FOCUSED: Cell<HWND> = const { Cell::new(null_mut()) };
}

fn window() -> HWND {
    WINDOW.load(Ordering::Acquire) as HWND
}

pub(super) fn is_open() -> bool {
    !window().is_null()
}

pub(crate) fn show() {
    let window = window();
    if window.is_null() {
        *THREAD.guard() = std::thread::Builder::new().name("yandex-browser".into()).spawn(run).ok();
        return;
    }
    // SAFETY: user32 validates the window handle, and neither call takes pointers.
    unsafe {
        ShowWindow(window, SW_RESTORE);
        SetForegroundWindow(window);
    }
}

pub(crate) fn close() {
    let window = window();
    if !window.is_null() {
        // SAFETY: PostMessageW validates the handle and sends only integers.
        unsafe { PostMessageW(window, WM_CLOSE, 0, 0) };
    }
    let Some(thread) = THREAD.guard().take() else {
        return;
    };
    let until = Instant::now() + CLOSE_WAIT;
    while !thread.is_finished() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    if thread.is_finished() {
        let _ = thread.join();
    }
}

pub(crate) fn deliver(update: impl FnOnce(&mut Browser) + Send + 'static) {
    let window = window();
    if window.is_null() {
        return;
    }
    INBOX.guard().push(Box::new(update));
    // SAFETY: PostMessageW validates the handle and sends only integers.
    unsafe { PostMessageW(window, WM_INBOX, 0, 0) };
}

pub(super) fn click(window: HWND, control: HWND) {
    // SAFETY: user32 validates the handle.
    let id = unsafe { GetDlgCtrlID(control) };
    if let Ok(id) = usize::try_from(id) {
        // SAFETY: PostMessageW validates the handle, and the control handle is sent only as an integer.
        unsafe { PostMessageW(window, WM_COMMAND, id, control as isize) };
    }
}

/// Asks for a playlist once the current borrow of the browser has ended, since the menu is modal.
pub(super) fn ask_for_playlist(window: HWND) {
    // SAFETY: PostMessageW validates the handle and sends only integers.
    unsafe { PostMessageW(window, WM_PICK_PLAYLIST, 0, 0) };
}

pub(super) fn cancel_place_timer(window: HWND) {
    // SAFETY: user32 validates the handle, and a timer that isn't running is ignored.
    unsafe { KillTimer(window, PLACE_TIMER) };
}

fn with_browser<T>(action: impl FnOnce(&mut Browser) -> T) -> Option<T> {
    BROWSER.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(action))
}

fn register(session: &Session) {
    CLASS_REGISTERED.call_once(|| {
        let controls =
            INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_LISTVIEW_CLASSES };
        // SAFETY: `controls` is a live struct whose dwSize matches its type.
        unsafe { InitCommonControlsEx(&raw const controls) };
        let name = wide(CLASS);
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(procedure),
            hInstance: session.instance(),
            // SAFETY: a null instance with a system cursor id is the documented way to load a stock cursor.
            hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
            hbrBackground: (COLOR_BTNFACE + 1) as usize as _,
            lpszClassName: name.as_ptr(),
            // SAFETY: WNDCLASSEXW is plain C data, for which all zeroes is a valid value.
            ..unsafe { std::mem::zeroed() }
        };
        // SAFETY: `class` is fully set up, and the name buffer is leaked below, so it outlives the class.
        unsafe { RegisterClassExW(&raw const class) };
        std::mem::forget(name);
    });
}

fn create(session: &Session) -> HWND {
    let (class, title) = (wide(CLASS), wide(&text("winamp-title")));
    // SAFETY: the class and title buffers are NUL-terminated and outlive the call; the other pointers may be null.
    unsafe {
        CreateWindowExW(
            WS_EX_CONTROLPARENT | WS_EX_APPWINDOW,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            controls::system_scale(WIDTH),
            controls::system_scale(HEIGHT),
            null_mut(),
            null_mut(),
            session.instance(),
            null(),
        )
    }
}

fn run() {
    let Some(session) = session::get() else {
        return;
    };
    register(session);
    INBOX.guard().clear();
    let window = create(session);
    if window.is_null() {
        return;
    }
    WINDOW.store(window as isize, Ordering::Release);
    BROWSER.with(|cell| *cell.borrow_mut() = Some(Browser::new(window, session)));
    with_browser(Browser::start);
    // SAFETY: `window` was just created on this thread, and neither call takes pointers.
    unsafe {
        ShowWindow(window, SW_SHOW);
        SetForegroundWindow(window);
    }
    pump(window);
    with_browser(Browser::save);
    WINDOW.store(0, Ordering::Release);
    FOCUSED.set(null_mut());
    BROWSER.with(|cell| cell.borrow_mut().take());
    INBOX.guard().clear();
}

fn pump(window: HWND) {
    // SAFETY: MSG is plain C data, for which all zeroes is a valid value.
    let mut message: MSG = unsafe { std::mem::zeroed() };
    // SAFETY: `message` is a live MSG that GetMessageW fills in.
    while unsafe { GetMessageW(&raw mut message, null_mut(), 0, 0) } > 0 {
        // SAFETY: `message` holds the message GetMessageW just returned.
        if shortcut(&message) || unsafe { IsDialogMessageW(window, &raw const message) } != 0 {
            continue;
        }
        // SAFETY: `message` holds the message GetMessageW just returned.
        unsafe {
            TranslateMessage(&raw const message);
            DispatchMessageW(&raw const message);
        }
    }
}

fn remember_focus(window: HWND) {
    // SAFETY: GetFocus takes no arguments.
    let focused = unsafe { GetFocus() };
    // SAFETY: user32 validates both handles.
    if !focused.is_null() && unsafe { IsChild(window, focused) } != 0 {
        FOCUSED.set(focused);
    }
}

fn focusable(window: HWND, control: HWND) -> bool {
    !control.is_null()
        // SAFETY: user32 validates both handles.
        && unsafe { IsChild(window, control) } != 0
        // SAFETY: user32 validates the handle.
        && unsafe { IsWindowVisible(control) } != 0
        // SAFETY: user32 validates the handle.
        && unsafe { IsWindowEnabled(control) } != 0
}

fn restore_focus(window: HWND) {
    // SAFETY: GetFocus takes no arguments.
    let target = [FOCUSED.get(), unsafe { GetFocus() }]
        .into_iter()
        .find(|control| focusable(window, *control))
        // SAFETY: user32 validates the handle, and a null start control is allowed.
        .unwrap_or_else(|| unsafe { GetNextDlgTabItem(window, null_mut(), 0) });
    if !target.is_null() {
        controls::focus(target);
    }
}

fn pressed(key: u16) -> bool {
    // SAFETY: GetKeyState only reads a virtual-key code.
    (unsafe { GetKeyState(i32::from(key)) }) < 0
}

fn shortcut(message: &MSG) -> bool {
    let key = message.wParam as u16;
    match message.message {
        WM_KEYDOWN if key == u16::from(b'F') && pressed(VK_CONTROL) => with_browser(Browser::focus_search),
        WM_KEYDOWN if key == u16::from(b'E') && pressed(VK_CONTROL) && pressed(VK_SHIFT) => {
            with_browser(Browser::focus_filter)
        }
        WM_KEYDOWN if key == VK_F7 => {
            recent_places();
            Some(())
        }
        WM_KEYDOWN if key == VK_F5 => with_browser(Browser::refresh),
        WM_SYSKEYDOWN if key == VK_LEFT => with_browser(Browser::back),
        WM_SYSKEYDOWN if key == VK_RIGHT => with_browser(Browser::forward),
        _ => None,
    }
    .is_some()
}

unsafe extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    guard("browser", 0, || match message {
        WM_ACTIVATE if wparam >> 16 == 0 => {
            if wparam & 0xffff == WA_INACTIVE as usize {
                remember_focus(window);
            } else {
                restore_focus(window);
            }
            0
        }
        WM_SETFOCUS => {
            restore_focus(window);
            0
        }
        WM_SIZE => {
            with_browser(|browser| browser.form.layout());
            0
        }
        WM_COMMAND => {
            command(window, (wparam & 0xffff) as u16, (wparam >> 16) as u32);
            0
        }
        WM_NOTIFY => notify(lparam as *mut NMHDR),
        WM_CONTEXTMENU => {
            context_menu(wparam as HWND, lparam);
            0
        }
        WM_TIMER if wparam == PLACE_TIMER => {
            cancel_place_timer(window);
            with_browser(Browser::open_selected_place);
            0
        }
        WM_INBOX => {
            let updates = std::mem::take(&mut *INBOX.guard());
            for update in updates {
                with_browser(update);
            }
            0
        }
        WM_PICK_PLAYLIST => {
            pick_playlist();
            0
        }
        WM_CLOSE => {
            // SAFETY: `window` is the window this procedure is running for, on its own thread.
            unsafe { DestroyWindow(window) };
            0
        }
        WM_DESTROY => {
            // SAFETY: PostQuitMessage only takes an exit code.
            unsafe { PostQuitMessage(0) };
            0
        }
        // SAFETY: forwards the arguments user32 passed to this window procedure, unchanged.
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    })
}

fn command(window: HWND, id: u16, code: u32) {
    match (id, code) {
        (1, _) => {
            with_browser(Browser::enter);
        }
        // SAFETY: `window` is the window this procedure is running for, on its own thread.
        (2, _) => unsafe {
            DestroyWindow(window);
        },
        (PLACES_LIST, CBN_SELCHANGE) => {
            with_browser(Browser::place_highlighted);
            // SAFETY: user32 validates the handle, and no timer callback is used, so WM_TIMER is posted instead.
            unsafe { SetTimer(window, PLACE_TIMER, PLACE_DELAY, None) };
        }
        (SECTION, CBN_SELCHANGE) => {
            with_browser(Browser::section_changed);
        }
        (FILTER_TEXT, EN_CHANGE) => {
            with_browser(Browser::filter_changed);
        }
        (SETTINGS, BN_CLICKED) => crate::settings::show(window),
        (ABOUT, BN_CLICKED) => show_about(),
        (_, BN_CLICKED) if id >= SEARCH => {
            with_browser(|browser| browser.button(id));
        }
        _ => {}
    }
}

fn notify(header: *mut NMHDR) -> LRESULT {
    // SAFETY: `notify` is only called for WM_NOTIFY, whose lparam points to an NMHDR that lives until the procedure returns.
    let code = unsafe { &*header };
    if code.idFrom != usize::from(LIST) {
        return 0;
    }
    match code.code {
        // SAFETY: the list view sends LVN_GETDISPINFOW with an NMLVDISPINFOW that starts with this header.
        LVN_GETDISPINFOW => controls::display_info(unsafe { &mut *header.cast::<NMLVDISPINFOW>() }),
        // SAFETY: the list view sends LVN_ODFINDITEMW with an NMLVFINDITEMW that starts with this header.
        LVN_ODFINDITEMW => return controls::find_row(unsafe { &*header.cast::<NMLVFINDITEMW>() }),
        LVN_ITEMCHANGED => {
            // SAFETY: the list view sends LVN_ITEMCHANGED with an NMLISTVIEW that starts with this header.
            let change = unsafe { &*header.cast::<NMLISTVIEW>() };
            if change.uNewState & LVIS_SELECTED != 0 {
                with_browser(|browser| browser.item_changed(change.iItem.max(0) as usize));
            }
        }
        NM_DBLCLK => {
            with_browser(Browser::activate);
        }
        // SAFETY: the list view sends LVN_KEYDOWN with an NMLVKEYDOWN that starts with this header.
        LVN_KEYDOWN if unsafe { &*header.cast::<NMLVKEYDOWN>() }.wVKey == VK_BACK => {
            with_browser(Browser::back);
        }
        _ => {}
    }
    0
}

fn show_about() {
    let Some(Some((owner, title, description))) = with_browser(|browser| browser.about()) else {
        return;
    };
    tactus_winamp::ui::dialog::read(
        owner,
        &title,
        &text("winamp-about-page-label"),
        &description,
        &text("dialog-close"),
    );
}

fn recent_places() {
    let Some(Some((owner, items, point))) = with_browser(|browser| browser.recent_menu()) else {
        return;
    };
    if let Some(id) = controls::popup(owner, &items, point) {
        with_browser(|browser| browser.open_recent(id));
    }
}

fn pick_playlist() {
    let Some(Some((owner, items, point))) = with_browser(|browser| browser.playlist_menu()) else {
        return;
    };
    let chosen = controls::popup(owner, &items, point);
    with_browser(|browser| browser.add_to_playlist(chosen));
}

fn context_menu(control: HWND, position: LPARAM) {
    let Some(Some((owner, items, point))) = with_browser(|browser| browser.menu(control, position)) else {
        return;
    };
    if let Some(id) = controls::popup(owner, &items, point) {
        with_browser(|browser| browser.button(id));
    }
}
