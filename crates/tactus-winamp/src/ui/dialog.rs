use super::controls;
use std::cell::{Cell, RefCell};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const OK: u16 = IDOK as u16;
pub const CANCEL: u16 = IDCANCEL as u16;

const WM_WAKE: u32 = WM_APP + 1;
const DWLP_USER: i32 = (2 * size_of::<isize>()) as i32;
const MARGIN: i32 = 10;
const LABEL_HEIGHT: i32 = 18;
const ROW: i32 = 24;
const BUTTON_WIDTH: i32 = 120;
const READING: u16 = 100;
const READING_WIDTH: i32 = 520;
const READING_HEIGHT: i32 = 300;

pub trait Page {
    fn build(&mut self, layout: &mut Layout) -> HWND;

    fn command(&mut self, _dialog: HWND, _id: u16) {}

    fn accept(&mut self, _dialog: HWND) -> bool {
        true
    }

    fn update(&mut self, _dialog: HWND) {}
}

pub struct Layout {
    dialog: HWND,
    width: i32,
    y: i32,
}

impl Layout {
    pub fn dialog(&self) -> HWND {
        self.dialog
    }

    pub fn field(&mut self, label: &str, height: i32, create: impl FnOnce(HWND) -> HWND) -> HWND {
        controls::place(controls::label(self.dialog, label), MARGIN, self.y, self.width, LABEL_HEIGHT);
        let control = create(self.dialog);
        controls::place(control, MARGIN, self.y + LABEL_HEIGHT, self.width, height);
        self.y += LABEL_HEIGHT + height + MARGIN;
        control
    }

    pub fn line(&mut self, label: &str, create: impl FnOnce(HWND) -> HWND) -> HWND {
        self.field(label, ROW, create)
    }

    /// A line of explanation, two lines high so longer translations still fit.
    pub fn note(&mut self, text: &str) {
        let height = LABEL_HEIGHT * 2;
        controls::place(controls::label(self.dialog, text), MARGIN, self.y, self.width, height);
        self.y += height + MARGIN;
    }

    pub fn buttons(&mut self, buttons: &[(u16, &str)]) -> Vec<HWND> {
        let count = buttons.len() as i32;
        let mut x = MARGIN + self.width - count * BUTTON_WIDTH - (count - 1) * MARGIN;
        let created = buttons
            .iter()
            .map(|(id, label)| {
                let button = controls::button(self.dialog, *id, label);
                controls::place(button, x, self.y, BUTTON_WIDTH, ROW);
                x += BUTTON_WIDTH + MARGIN;
                button
            })
            .collect();
        self.y += ROW + MARGIN;
        created
    }

    fn fit(&self, owner: HWND) {
        let size = |value| value * controls::dpi(self.dialog) / 96;
        let mut frame = RECT { left: 0, top: 0, right: size(self.width + MARGIN * 2), bottom: size(self.y) };
        // SAFETY: user32 validates the handle.
        let style = unsafe { GetWindowLongW(self.dialog, GWL_STYLE) } as u32;
        // SAFETY: `frame` is a live RECT.
        unsafe { AdjustWindowRectEx(&raw mut frame, style, 0, 0) };
        let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
        let anchor = if owner.is_null() { self.dialog } else { owner };
        let mut area = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        // SAFETY: `area` is a live RECT, and user32 validates the handle.
        unsafe { GetWindowRect(anchor, &raw mut area) };
        // SAFETY: MONITORINFO is plain C data, for which all zeroes is a valid value.
        let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..unsafe { std::mem::zeroed() } };
        // SAFETY: `monitor` is live and its cbSize is set; MONITOR_DEFAULTTONEAREST always returns a monitor.
        unsafe { GetMonitorInfoW(MonitorFromWindow(anchor, MONITOR_DEFAULTTONEAREST), &raw mut monitor) };
        let work = monitor.rcWork;
        let centered = |start: i32, end: i32, size: i32, low: i32, high: i32| {
            (start + (end - start - size) / 2).min(high - size).max(low)
        };
        let x = centered(area.left, area.right, width, work.left, work.right);
        let y = centered(area.top, area.bottom, height, work.top, work.bottom);
        // SAFETY: user32 validates the handle, and a null insert-after is allowed with SWP_NOZORDER.
        unsafe { SetWindowPos(self.dialog, null_mut(), x, y, width, height, SWP_NOZORDER) };
    }
}

struct Session<'a> {
    page: RefCell<&'a mut dyn Page>,
    owner: HWND,
    width: i32,
    woken: Cell<bool>,
}

pub fn show(owner: HWND, title: &str, width: i32, page: &mut dyn Page) -> bool {
    let session = Session { page: RefCell::new(page), owner, width, woken: Cell::new(false) };
    let template = template(title);
    // SAFETY: the template is a 4-byte-aligned DLGTEMPLATE that outlives the modal call, and `session` outlives it too, since DialogBoxIndirectParamW returns only after the dialog closes.
    let result = unsafe {
        DialogBoxIndirectParamW(
            GetModuleHandleW(null_mut()),
            template.as_ptr().cast(),
            owner,
            Some(procedure),
            &raw const session as LPARAM,
        )
    };
    result == isize::from(OK as i16)
}

struct Reading<'a> {
    label: &'a str,
    text: &'a str,
    close: &'a str,
}

impl Page for Reading<'_> {
    fn build(&mut self, layout: &mut Layout) -> HWND {
        let field = layout.field(self.label, READING_HEIGHT, |parent| controls::read_only(parent, READING));
        controls::set_text(field, &self.text.replace("\r\n", "\n").replace('\n', "\r\n"));
        layout.buttons(&[(CANCEL, self.close)]);
        field
    }
}

/// Shows text to read in a read-only box that starts focused, with a button to close it.
pub fn read(owner: HWND, title: &str, label: &str, text: &str, close: &str) {
    show(owner, title, READING_WIDTH, &mut Reading { label, text, close });
}

pub fn wake(dialog: isize) {
    // SAFETY: PostMessageW validates the handle and sends only integers.
    unsafe { PostMessageW(dialog as HWND, WM_WAKE, 0, 0) };
}

pub fn close(dialog: HWND, id: u16) {
    // SAFETY: user32 validates the handle.
    unsafe { EndDialog(dialog, isize::from(id as i16)) };
}

fn template(title: &str) -> Vec<u32> {
    let style = DS_MODALFRAME as u32 | WS_POPUP | WS_CAPTION | WS_SYSMENU;
    let mut units: Vec<u16> = Vec::new();
    units.extend([style as u16, (style >> 16) as u16, 0, 0]);
    units.extend([0, 0, 0, 100, 60]);
    units.extend([0, 0]);
    units.extend(title.encode_utf16().chain(std::iter::once(0)));
    let mut aligned = vec![0u32; units.len().div_ceil(2)];
    for (index, unit) in units.iter().enumerate() {
        let word = &mut aligned[index / 2];
        *word |= u32::from(*unit) << (16 * (index % 2));
    }
    aligned
}

unsafe fn session<'a>(dialog: HWND) -> Option<&'a Session<'a>> {
    // SAFETY: reading the user slot of a dialog has no preconditions; the slot holds 0 or the pointer stored at WM_INITDIALOG.
    let pointer = unsafe { GetWindowLongPtrW(dialog, DWLP_USER) } as *const Session<'a>;
    // SAFETY: the pointer is the `Session` owned by `show`, which outlives the modal dialog loop.
    unsafe { pointer.as_ref() }
}

unsafe extern "system" fn procedure(dialog: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> isize {
    match message {
        WM_INITDIALOG => {
            // SAFETY: lparam is the `Session` pointer that `show` passed to DialogBoxIndirectParamW.
            unsafe { SetWindowLongPtrW(dialog, DWLP_USER, lparam as _) };
            // SAFETY: the user slot was just set to the session pointer.
            let Some(session) = (unsafe { session(dialog) }) else {
                return 1;
            };
            let Ok(mut page) = session.page.try_borrow_mut() else {
                return 1;
            };
            let mut layout = Layout { dialog, width: session.width, y: MARGIN };
            let focus = page.build(&mut layout);
            layout.fit(session.owner);
            controls::focus(focus);
            0
        }
        WM_WAKE => {
            // SAFETY: every dialog created by `show` stores its session at WM_INITDIALOG.
            if let Some(session) = unsafe { session(dialog) } {
                match session.page.try_borrow_mut() {
                    Ok(mut page) => page.update(dialog),
                    Err(_) => session.woken.set(true),
                }
            }
            1
        }
        WM_COMMAND => {
            let id = (wparam & 0xffff) as u16;
            // SAFETY: every dialog created by `show` stores its session at WM_INITDIALOG.
            let Some(session) = (unsafe { session(dialog) }) else {
                return 0;
            };
            let Ok(mut page) = session.page.try_borrow_mut() else {
                return 1;
            };
            match id {
                OK if page.accept(dialog) => close(dialog, OK),
                OK => {}
                CANCEL => close(dialog, CANCEL),
                id => page.command(dialog, id),
            }
            drop(page);
            if session.woken.take() {
                wake(dialog as isize);
            }
            1
        }
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_an_aligned_template_without_controls() {
        let words = template("Ab");
        let units: Vec<u16> = words.iter().flat_map(|word| [*word as u16, (*word >> 16) as u16]).collect();
        let style = u32::from(units[0]) | (u32::from(units[1]) << 16);
        assert_eq!(style & WS_CAPTION, WS_CAPTION);
        assert_eq!(units[4], 0);
        assert_eq!(&units[9..11], &[0, 0]);
        assert_eq!(&units[11..14], &[u16::from(b'A'), u16::from(b'b'), 0]);
    }
}
