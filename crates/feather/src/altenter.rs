//! What the engine has to see of the thread's messages on Windows before anybody else does.
//!
//! **Alt+Enter** is taken before DXGI sees it, for the engine's own full screen (`App::run`).
//!
//! Some Vulkan drivers (Adreno) present through DXGI, which watches the thread's messages and on
//! Alt+Enter takes the screen exclusively by itself. Destroying such a swapchain, as every resize
//! does, makes DXGI raise an exception (0x87A) that ends the program. Making the swapchain with
//! `VK_FULL_SCREEN_EXCLUSIVE_DISALLOWED_EXT` doesn't stop it (tried on an Adreno X1-85).
//!
//! So a hook on the thread's messages turns the key press into nothing. DXGI sees it through a
//! hook too, made with the swapchain, and the newest hook is called first: ours is made again
//! after every swapchain (`hook`).
//!
//! **Characters that are two UTF-16 units**, as emoji, come from the system as two key presses, each
//! with half of one (`SendInput` with `KEYEVENTF_UNICODE`). winit drops both, as neither is a text. So
//! the hook puts them together, for the event of the second (`take_pair`).

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, SetWindowsHookExW, UnhookWindowsHookEx, HC_ACTION, HHOOK, MSG, PM_REMOVE,
    WH_GETMESSAGE, WM_CHAR, WM_NULL, WM_SYSKEYDOWN,
};

use super::app::wake_loop;

/// The virtual key code of both Enter keys (`VK_RETURN`).
const ENTER: WPARAM = 0x0D;

/// Set by an Alt+Enter, until `take_pressed`.
static PRESSED: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// This thread's hook.
    static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) };
    /// The characters this thread has read in halves.
    static PAIR: Cell<Pair> = const { Cell::new(Pair { high: None, whole: None }) };
}

/// A character coming in two halves (`WM_CHAR`).
#[derive(Clone, Copy, Default)]
struct Pair {
    high: Option<u16>,
    whole: Option<char>,
}

impl Pair {
    fn unit(&mut self, unit: u16) {
        let high = self.high.take();
        self.whole = None;
        match (high, unit) {
            (_, 0xD800..=0xDBFF) => self.high = Some(unit),
            (Some(high), 0xDC00..=0xDFFF) => {
                self.whole = char::decode_utf16([high, unit]).next().and_then(Result::ok);
            }
            _ => {}
        }
    }
}

/// A hook, removed when dropped.
struct Hook(HHOOK);

impl Drop for Hook {
    fn drop(&mut self) {
        unsafe { UnhookWindowsHookEx(self.0) };
    }
}

/// Takes Alt+Enter out of this thread's messages from now on, before the hooks made so far see
/// it. Replaces the hook of an earlier call.
pub fn hook() {
    let hook = unsafe {
        SetWindowsHookExW(
            WH_GETMESSAGE,
            Some(on_message),
            std::ptr::null_mut(),
            GetCurrentThreadId(),
        )
    };
    if hook.is_null() {
        let e = std::io::Error::last_os_error();
        log::warn!("Cannot watch for Alt+Enter: {e}");
        return;
    }
    HOOK.set(Some(Hook(hook)));
}

/// Leaves this thread's messages alone again.
pub fn unhook() {
    HOOK.set(None);
}

/// Whether Alt+Enter was pressed since the last call. The loop is woken for it (`wake_loop`).
pub fn take_pressed() -> bool {
    PRESSED.swap(false, Ordering::SeqCst)
}

/// The character whose second half has come since the last call. For the key press it came with,
/// unless winit gives that a text of its own.
pub fn take_pair() -> Option<char> {
    let mut pair = PAIR.get();
    let whole = pair.whole.take();
    PAIR.set(pair);
    whole
}

/// Called with every message the thread reads, before it is dispatched.
unsafe extern "system" fn on_message(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let message = &mut *(lparam as *mut MSG);
        // Enter pressed with Alt down is a "system" key press.
        if message.message == WM_SYSKEYDOWN && message.wParam == ENTER {
            // A message only looked at is read again later: counted then. Nor is a key being
            // held (bit 30: it was down before) another press.
            let held = message.lParam & (1 << 30) != 0;
            if wparam == PM_REMOVE as WPARAM && !held {
                PRESSED.store(true, Ordering::SeqCst);
                wake_loop();
            }
            message.message = WM_NULL;
        }
        if message.message == WM_CHAR && wparam == PM_REMOVE as WPARAM {
            let mut pair = PAIR.get();
            pair.unit(message.wParam as u16);
            PAIR.set(pair);
        }
    }
    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        PeekMessageW, PostThreadMessageW, PM_NOREMOVE, WM_KEYDOWN, WM_SYSKEYUP,
    };

    const ALT: LPARAM = 1 << 29;
    const WAS_DOWN: LPARAM = 1 << 30;

    /// Posts a message to this thread and reads it, first only looking at it. Returns what was
    /// read.
    fn pass(message: u32, key: WPARAM, flags: LPARAM) -> u32 {
        unsafe {
            let mut read: MSG = std::mem::zeroed();
            let window = std::ptr::null_mut();
            // Makes the thread's message queue.
            PeekMessageW(&mut read, window, 0, 0, PM_NOREMOVE);
            let thread = GetCurrentThreadId();
            assert_ne!(PostThreadMessageW(thread, message, key, flags), 0);
            assert_ne!(PeekMessageW(&mut read, window, 0, 0, PM_NOREMOVE), 0);
            assert!(!PRESSED.load(Ordering::SeqCst));
            assert_ne!(PeekMessageW(&mut read, window, 0, 0, PM_REMOVE), 0);
            read.message
        }
    }

    // One test, as `PRESSED` is shared.
    #[test]
    fn only_alt_enter_is_taken() {
        // Hooked again, as with a new swapchain: still one press.
        hook();
        hook();
        assert_eq!(pass(WM_SYSKEYDOWN, ENTER, ALT), WM_NULL);
        assert!(take_pressed());
        assert!(!take_pressed());
        // Held: taken, but not another press.
        assert_eq!(pass(WM_SYSKEYDOWN, ENTER, ALT | WAS_DOWN), WM_NULL);
        assert!(!take_pressed());
        // Enter alone, Alt+F4 and the release go through.
        assert_eq!(pass(WM_KEYDOWN, ENTER, 0), WM_KEYDOWN);
        assert_eq!(pass(WM_SYSKEYDOWN, 0x73, ALT), WM_SYSKEYDOWN);
        assert_eq!(pass(WM_SYSKEYUP, ENTER, ALT), WM_SYSKEYUP);
        assert!(!take_pressed());
        unhook();
        assert_eq!(pass(WM_SYSKEYDOWN, ENTER, ALT), WM_SYSKEYDOWN);
        assert!(!take_pressed());

        // Characters in two halves.
        let units: Vec<u16> = "ą😀".encode_utf16().collect();
        hook();
        for (unit, whole) in units.iter().zip([None, None, Some('😀')]) {
            assert_eq!(pass(WM_CHAR, *unit as WPARAM, 0), WM_CHAR);
            assert_eq!(take_pair(), whole);
        }
        assert_eq!(take_pair(), None);
        // A second half alone, and a first one with something else after it.
        for unit in [units[2], units[1], units[0], units[2]] {
            pass(WM_CHAR, unit as WPARAM, 0);
            assert_eq!(take_pair(), None);
        }
        unhook();
    }
}
