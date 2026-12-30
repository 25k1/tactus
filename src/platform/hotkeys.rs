use std::sync::mpsc::{self, Sender};
use std::thread::JoinHandle;
use std::time::Duration;
use tactus_core::hotkey::GlobalAction;
use tactus_core::keys::KeyChord;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_HOTKEY, WM_QUIT, WM_USER,
};

const RELEASE_POLL: Duration = Duration::from_millis(20);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HotkeyEvent {
    Pressed(GlobalAction),
    Released(GlobalAction),
}

fn watch_release(action: GlobalAction, key: u32, events: Sender<HotkeyEvent>) {
    std::thread::spawn(move || {
        // SAFETY: GetAsyncKeyState only reads a virtual-key code.
        while unsafe { GetAsyncKeyState(key as i32) } < 0 {
            std::thread::sleep(RELEASE_POLL);
        }
        let _ = events.send(HotkeyEvent::Released(action));
    });
}

fn flags(action: GlobalAction) -> u32 {
    if action.repeats() { 0 } else { MOD_NOREPEAT }
}

pub(crate) struct Hotkeys {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl Hotkeys {
    pub(crate) fn start(
        bindings: Vec<(GlobalAction, KeyChord)>,
        events: Sender<HotkeyEvent>,
    ) -> (Hotkeys, Vec<GlobalAction>) {
        let (ready, started) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            // SAFETY: MSG is plain C data, for which all zeroes is a valid value.
            let mut message: MSG = unsafe { std::mem::zeroed() };
            // SAFETY: `message` is a live MSG. This call only creates the thread's message queue.
            unsafe { PeekMessageW(&raw mut message, std::ptr::null_mut(), WM_USER, WM_USER, PM_NOREMOVE) };
            let failed: Vec<GlobalAction> = bindings
                .iter()
                .enumerate()
                // SAFETY: a null window registers the hotkey for this thread, and every argument is an integer.
                .filter(|(index, (action, hotkey))| unsafe {
                    RegisterHotKey(
                        std::ptr::null_mut(),
                        *index as i32 + 1,
                        hotkey.modifiers | flags(*action),
                        hotkey.key,
                    ) == 0
                })
                .map(|(_, (action, _))| *action)
                .collect();
            // SAFETY: GetCurrentThreadId takes no arguments.
            let _ = ready.send((unsafe { GetCurrentThreadId() }, failed));
            // SAFETY: `message` is a live MSG that GetMessageW fills in.
            while unsafe { GetMessageW(&raw mut message, std::ptr::null_mut(), 0, 0) } > 0 {
                if message.message == WM_HOTKEY
                    && let Some((action, hotkey)) = bindings.get(message.wParam.wrapping_sub(1))
                {
                    let _ = events.send(HotkeyEvent::Pressed(*action));
                    if *action == GlobalAction::Voice {
                        watch_release(*action, hotkey.key, events.clone());
                    }
                }
            }
            for index in 0..bindings.len() {
                // SAFETY: unregisters ids this thread registered; unknown ids just fail.
                unsafe { UnregisterHotKey(std::ptr::null_mut(), index as i32 + 1) };
            }
        });
        let (thread_id, failed) = started.recv().unwrap_or_default();
        (Hotkeys { thread_id, thread: Some(thread) }, failed)
    }
}

impl Drop for Hotkeys {
    fn drop(&mut self) {
        // SAFETY: PostThreadMessageW validates the thread id and sends only integers.
        unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
