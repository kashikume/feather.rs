//! Keys and text on Android: what physical keyboards and the on-screen one do, passed on by the
//! activity.
//!
//! winit 0.30 drops what the on-screen keyboard enters, and loses both characters when a dead key
//! doesn't combine with the next. GameActivity's own text input has faults too (Enter acts twice,
//! texts are cut), so the activity has a small view with an input connection of its own
//! (`TextInputView.kt`), and passes on every key before winit sees it.
//!
//! All of it comes through one queue, in the order it happened: with winit's beside it, a letter and
//! a Backspace typed quickly could change places. The functions called by the activity queue and wake
//! the engine's loop, which makes the calls; `send` is the other way.
//!
//! Only the JNI part uses Android's types: the rest is built and tested on every platform.

use std::ops::Range;
use std::sync::Mutex;

use winit::keyboard::KeyCode;

use crate::textinput::{FromKeyboard, KeyboardInput, TextState};

/// `KeyEvent.META_*`.
const META_ALT_LEFT: i32 = 0x10;
const META_ALT_RIGHT: i32 = 0x20;
const META_ALT: i32 = 0x02;
const META_CTRL: i32 = 0x1000;
const META_META: i32 = 0x1_0000;

/// A key of a physical keyboard, or one the on-screen keyboard sent as a key.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AndroidKey {
    pub key: KeyCode,
    pub pressed: bool,
    pub repeat: bool,
    /// What it types; may have control characters.
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Event {
    Key(AndroidKey),
    Keyboard(FromKeyboard),
}

static QUEUE: Mutex<Vec<Event>> = Mutex::new(Vec::new());
/// How much of the window's bottom the on-screen keyboard covers, in pixels.
static KEYBOARD_AREA: Mutex<u32> = Mutex::new(0);

fn queue(event: Event) {
    QUEUE.lock().unwrap().push(event);
    crate::app::wake_loop();
}

/// The events queued since the last call, oldest first.
pub(crate) fn take_events() -> Vec<Event> {
    std::mem::take(&mut *QUEUE.lock().unwrap())
}

/// Takes a `KeyEvent` from the activity: `getKeyCode()`, whether its action is `ACTION_DOWN`, whether
/// it is a repeat, `getMetaState()`, and the characters it types as code points, 0 for none (two when
/// a dead key didn't combine). Can be called from any thread.
///
/// Returns whether the engine takes the key; the activity must not pass it on then, or winit
/// tells of it again. Volume, media keys, back and unknown ones are left to Android.
pub fn key_event(code: i32, pressed: bool, repeat: bool, meta: i32, characters: [i32; 2]) -> bool {
    let Some(key) = key_code(code) else {
        return false;
    };
    queue(Event::Key(AndroidKey {
        key,
        pressed,
        repeat,
        text: key_text(pressed, meta, characters),
    }));
    true
}

/// The characters a key types with these modifiers: none with Ctrl, Meta, or Alt without AltGr.
fn key_text(pressed: bool, meta: i32, characters: [i32; 2]) -> String {
    let alt_gr = meta & META_ALT_RIGHT != 0;
    let alt = meta & (META_ALT | META_ALT_LEFT) != 0 && !alt_gr;
    if !pressed || alt || meta & (META_CTRL | META_META) != 0 {
        return String::new();
    }
    let character = |c: i32| u32::try_from(c).ok().filter(|&c| c != 0);
    let characters = characters.into_iter().filter_map(character);
    characters.filter_map(char::from_u32).collect()
}

/// The on-screen keyboard's action key. `serial` is the number of the last text the engine gave the
/// view, also in the functions below. Can be called from any thread.
pub fn action(serial: i32) {
    queue_keyboard(serial, KeyboardInput::Action);
}

/// The user hid the on-screen keyboard.
pub fn closed(serial: i32) {
    queue_keyboard(serial, KeyboardInput::Closed);
}

/// The on-screen keyboard's height over the window's bottom edge changed, in pixels; 0 when it is
/// hidden or floats.
pub fn set_keyboard_area(height: i32) {
    let height = height.max(0) as u32;
    let before = std::mem::replace(&mut *KEYBOARD_AREA.lock().unwrap(), height);
    if before != height {
        crate::app::wake_loop();
    }
}

pub(crate) fn keyboard_area() -> u32 {
    *KEYBOARD_AREA.lock().unwrap()
}

fn queue_keyboard(serial: i32, what: KeyboardInput) {
    queue(Event::Keyboard(FromKeyboard { serial, what }));
}

/// An Android text in UTF-16 with its positions (negative: none) as the app gets it.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn state_from_utf16(units: &[u16], selection: [i32; 2], composing: [i32; 2]) -> TextState {
    // Byte positions of every unit, and of the end. A lone half of a pair becomes U+FFFD; a position
    // inside a pair goes before it.
    let mut text = String::with_capacity(units.len());
    let mut bytes = Vec::with_capacity(units.len() + 1);
    for c in char::decode_utf16(units.iter().copied()) {
        let c = c.unwrap_or(char::REPLACEMENT_CHARACTER);
        bytes.extend(std::iter::repeat_n(text.len(), c.len_utf16()));
        text.push(c);
    }
    bytes.push(text.len());
    let range = |[a, b]: [i32; 2]| -> Option<Range<usize>> {
        let (a, b) = (usize::try_from(a).ok()?, usize::try_from(b).ok()?);
        let at = |unit: usize| bytes[unit.min(bytes.len() - 1)];
        Some(at(a.min(b))..at(a.max(b)))
    };
    TextState {
        selection: range(selection).unwrap_or(text.len()..text.len()),
        composing: range(composing).filter(|r| !r.is_empty()),
        text,
    }
}

/// A byte range of `text` in UTF-16 units, as Android counts.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn to_utf16(text: &str, range: &Range<usize>) -> [i32; 2] {
    [range.start, range.end].map(|at| text[..at].encode_utf16().count() as i32)
}

/// The key of an Android key code (`KeyEvent.KEYCODE_*`), the same as winit has for it, and
/// Caps Lock. Not in it: back, volume, media and power keys, which Android handles.
fn key_code(code: i32) -> Option<KeyCode> {
    use KeyCode::*;
    const DIGITS: [KeyCode; 10] = [
        Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
    ];
    const LETTERS: [KeyCode; 26] = [
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO,
        KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
    ];
    const FUNCTIONS: [KeyCode; 12] = [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12];
    const NUMPAD: [KeyCode; 10] = [
        Numpad0, Numpad1, Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7, Numpad8, Numpad9,
    ];
    Some(match code {
        7..=16 => DIGITS[code as usize - 7],
        19 => ArrowUp,
        20 => ArrowDown,
        21 => ArrowLeft,
        22 => ArrowRight,
        29..=54 => LETTERS[code as usize - 29],
        55 => Comma,
        56 => Period,
        57 => AltLeft,
        58 => AltRight,
        59 => ShiftLeft,
        60 => ShiftRight,
        61 => Tab,
        62 => Space,
        66 => Enter,
        67 => Backspace,
        68 => Backquote,
        69 => Minus,
        // Plus and equals, usually the same key.
        70 | 81 => Equal,
        71 => BracketLeft,
        72 => BracketRight,
        73 => Backslash,
        74 => Semicolon,
        75 => Quote,
        76 => Slash,
        92 => PageUp,
        93 => PageDown,
        111 => Escape,
        112 => Delete,
        113 => ControlLeft,
        114 => ControlRight,
        115 => CapsLock,
        116 => ScrollLock,
        117 => SuperLeft,
        118 => SuperRight,
        120 => PrintScreen,
        121 => Pause,
        122 => Home,
        123 => End,
        124 => Insert,
        131..=142 => FUNCTIONS[code as usize - 131],
        143 => NumLock,
        144..=153 => NUMPAD[code as usize - 144],
        154 => NumpadDivide,
        155 => NumpadMultiply,
        156 => NumpadSubtract,
        157 => NumpadAdd,
        158 => NumpadDecimal,
        159 => NumpadComma,
        160 => NumpadEnter,
        161 => NumpadEqual,
        277 => Cut,
        278 => Copy,
        279 => Paste,
        _ => return None,
    })
}

#[cfg(target_os = "android")]
pub use jni_part::edited;
#[cfg(target_os = "android")]
pub(crate) use jni_part::{send, set_app};

#[cfg(target_os = "android")]
mod jni_part {
    use std::ffi::c_void;
    use std::sync::OnceLock;

    use jni::errors::Error as JniError;
    use jni::objects::{JCharArray, JObject, JValue};
    use jni::{jni_sig, jni_str, Env, EnvUnowned, JavaVM, Outcome};

    use super::{queue_keyboard, state_from_utf16, to_utf16};
    use crate::textinput::{ActionKey, KeyboardInput, TextState, ToKeyboard};
    use crate::AndroidApp;

    /// The activity; there is one event loop in a process, and so one of these.
    static APP: OnceLock<AndroidApp> = OnceLock::new();

    pub(crate) fn set_app(app: AndroidApp) {
        let _ = APP.set(app);
    }

    /// The on-screen keyboard changed the text: all of it as a `CharArray`, with the selection and
    /// the composing region in its units (-1 for none).
    ///
    /// # Safety
    ///
    /// `env` and `text` must be what the activity's native method was called with.
    pub unsafe fn edited(
        env: *mut c_void,
        serial: i32,
        text: *mut c_void,
        selection: [i32; 2],
        composing: [i32; 2],
    ) {
        let mut env = EnvUnowned::from_raw(env as *mut jni::sys::JNIEnv);
        let outcome = env.with_env(|env| -> Result<_, JniError> {
            let text = JCharArray::from_raw(env, text as jni::sys::jcharArray);
            let mut units = vec![0; text.len(env)?];
            text.get_region(env, 0, &mut units)?;
            Ok(units)
        });
        match outcome.into_outcome() {
            Outcome::Ok(units) => {
                let state = state_from_utf16(&units, selection, composing);
                queue_keyboard(serial, KeyboardInput::Edited(state));
            }
            Outcome::Err(e) => log::error!("Reading the edited text failed: {e}"),
            Outcome::Panic(_) => log::error!("Reading the edited text panicked"),
        }
    }

    /// Calls the activity's method for `message`, on Android's main thread, in the order of the calls.
    pub(crate) fn send(message: ToKeyboard) {
        let Some(app) = APP.get() else {
            return;
        };
        let activity_app = app.clone();
        app.run_on_java_main_thread(Box::new(move || {
            // SAFETY: the process's Java VM.
            let vm = unsafe { JavaVM::from_raw(activity_app.vm_as_ptr().cast()) };
            let result = vm.attach_current_thread(|env| {
                // SAFETY: a global reference, good as long as `activity_app`, which outlives this.
                let activity = unsafe {
                    JObject::from_raw(env, activity_app.activity_as_ptr() as jni::sys::jobject)
                };
                match call(env, &activity, &message) {
                    // Nothing may be thrown into the main thread's loop.
                    Err(JniError::JavaException) => {
                        env.exception_catch()?;
                        Err(JniError::JavaException)
                    }
                    result => result,
                }
            });
            if let Err(e) = result {
                log::error!(
                    "The activity's text input failed: {e}. Has it `startTextInput`, `setTextInput` \
                     and `stopTextInput` (doc/android.md, *Text input*)?"
                );
            }
        }));
    }

    fn call(env: &mut Env, activity: &JObject, message: &ToKeyboard) -> Result<(), JniError> {
        let (serial, state, action) = match message {
            ToKeyboard::Start {
                serial,
                state,
                action,
            } => (*serial, state, Some(*action)),
            ToKeyboard::Set { serial, state } => (*serial, state, None),
            ToKeyboard::Stop => {
                env.call_method(activity, jni_str!("stopTextInput"), jni_sig!("()V"), &[])?;
                return Ok(());
            }
        };
        let TextState {
            text, selection, ..
        } = state;
        let [start, end] = to_utf16(text, selection);
        let text = env.new_string(text)?;
        let mut arguments = vec![
            JValue::Int(serial),
            JValue::Object(&text),
            JValue::Int(start),
            JValue::Int(end),
        ];
        let Some(action) = action else {
            let signature = jni_sig!("(ILjava/lang/String;II)V");
            env.call_method(activity, jni_str!("setTextInput"), signature, &arguments)?;
            return Ok(());
        };
        // `EditorInfo.IME_ACTION_*`.
        arguments.push(JValue::Int(match action {
            ActionKey::Search => 3,
            ActionKey::Next => 5,
            ActionKey::Done => 6,
        }));
        let signature = jni_sig!("(ILjava/lang/String;III)V");
        env.call_method(activity, jni_str!("startTextInput"), signature, &arguments)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn positions_are_bytes_between_characters() {
        // z a ż 😀 b: units 0 1 2 3-4 5, bytes 0 1 2 4 8.
        let text = units("zaż😀b");
        let state = |selection, composing| state_from_utf16(&text, selection, composing);
        let s = state([3, 5], [0, 3]);
        assert_eq!(s.text, "zaż😀b");
        assert_eq!((s.selection, s.composing), (4..8, Some(0..4)));
        // Backwards; nothing composed, told in two ways.
        let s = state([5, 3], [-1, -1]);
        assert_eq!((s.selection, s.composing), (4..8, None));
        assert_eq!(state([6, 6], [2, 2]).composing, None);
        // Inside the pair, past the end, and no selection.
        assert_eq!(state([4, 4], [-1, -1]).selection, 4..4);
        assert_eq!(state([6, 99], [-1, -1]).selection, 9..9);
        assert_eq!(state([-1, -1], [-1, -1]).selection, 9..9);
        assert_eq!(
            state_from_utf16(&[], [0, 0], [-1, -1]),
            TextState::default()
        );
    }

    #[test]
    fn half_a_pair_is_replaced_and_still_counted() {
        let s = state_from_utf16(&[0x61, 0xD83D, 0x62], [2, 3], [-1, -1]);
        assert_eq!((s.text.as_str(), s.selection), ("a\u{FFFD}b", 4..5));
    }

    #[test]
    fn positions_go_back_as_units() {
        let text = "zaż😀b";
        assert_eq!(to_utf16(text, &(4..8)), [3, 5]);
        assert_eq!(to_utf16(text, &(9..9)), [6, 6]);
        for (selection, expected) in [(0..4, [0, 3]), (8..9, [5, 6])] {
            assert_eq!(to_utf16(text, &selection), expected);
            let back = state_from_utf16(&units(text), expected, [-1, -1]);
            assert_eq!(back.selection, selection);
        }
    }

    #[test]
    fn modifiers_decide_whether_a_key_types() {
        let a = ['ą' as i32, 0];
        assert_eq!(key_text(true, 0, a), "ą");
        assert_eq!(key_text(true, META_ALT | META_ALT_RIGHT, a), "ą");
        assert_eq!(key_text(true, META_ALT | META_ALT_LEFT, a), "");
        assert_eq!(key_text(true, META_CTRL, a), "");
        assert_eq!(key_text(true, META_META, a), "");
        assert_eq!(key_text(false, 0, a), "");
        assert_eq!(key_text(true, 0, [0, 0]), "");
        // A dead key that didn't combine; an emoji.
        assert_eq!(key_text(true, 0, ['´' as i32, 'x' as i32]), "´x");
        assert_eq!(key_text(true, 0, [0x1F600, 0]), "😀");
        assert_eq!(key_text(true, 0, [-5, 0xD83D]), "");
    }

    #[test]
    fn the_keys_an_app_handles_are_known() {
        for (code, key) in [
            (7, KeyCode::Digit0),
            (16, KeyCode::Digit9),
            (29, KeyCode::KeyA),
            (54, KeyCode::KeyZ),
            (66, KeyCode::Enter),
            (67, KeyCode::Backspace),
            (112, KeyCode::Delete),
            (131, KeyCode::F1),
            (142, KeyCode::F12),
            (144, KeyCode::Numpad0),
            (153, KeyCode::Numpad9),
        ] {
            assert_eq!(key_code(code), Some(key));
        }
        // Home (the button), back, volume, power, play/pause, mute.
        for code in [3, 4, 24, 25, 26, 85, 164, 0, -1] {
            assert_eq!(key_code(code), None);
        }
    }

    // One test, as the queue is shared.
    #[test]
    fn everything_comes_in_order() {
        take_events();
        assert!(key_event(29, true, false, 0, ['a' as i32, 0]));
        action(7);
        assert!(!key_event(24, true, false, 0, [0, 0]));
        assert!(key_event(67, true, true, 0, [0, 0]));
        closed(8);
        let key = |key, repeat, text: &str| {
            Event::Key(AndroidKey {
                key,
                pressed: true,
                repeat,
                text: text.into(),
            })
        };
        let keyboard = |serial, what| Event::Keyboard(FromKeyboard { serial, what });
        assert_eq!(
            take_events(),
            [
                key(KeyCode::KeyA, false, "a"),
                keyboard(7, KeyboardInput::Action),
                key(KeyCode::Backspace, true, ""),
                keyboard(8, KeyboardInput::Closed),
            ]
        );
        assert!(take_events().is_empty());
    }
}
