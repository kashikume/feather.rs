//! Typing text, with a physical keyboard or Android's on-screen one
//! (`FeatherApp::on_text_input`).
//!
//! An app switches text input on with `start` and off with `stop`; until then it gets only keys.
//! It keeps the text itself: this is the input alone, without a cursor that is drawn, a selection
//! by mouse or a clipboard.
//!
//! After changing its text or selection for whatever reason, also because of `TextInput::Typed` or a
//! key, the app calls `set`, so that the on-screen keyboard knows what it edits.
//!
//! Nothing here uses a platform's types, so it is built and tested on every platform. What is
//! Android's alone is in `androidtext.rs`.

use std::ops::Range;
use std::sync::Mutex;

use crate::app::wake_loop;

/// A text being edited.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextState {
    pub text: String,
    /// What is selected, in bytes of `text`; empty where the cursor is when nothing is.
    pub selection: Range<usize>,
    /// The word the on-screen keyboard is still working on, in bytes of `text`, usually shown
    /// underlined. Comes from the keyboard; `start` and `set` don't look at it.
    pub composing: Option<Range<usize>>,
}

impl TextState {
    /// `text` with the cursor at its end.
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            selection: text.len()..text.len(),
            text,
            composing: None,
        }
    }

    /// Puts `text` in place of the selection, with the cursor after it: what `TextInput::Typed` asks
    /// for.
    pub fn insert(&mut self, text: &str) {
        let Range { start, end } = self.valid_selection();
        self.text.replace_range(start..end, text);
        self.selection = start + text.len()..start + text.len();
        self.composing = None;
    }

    /// The selection, moved back to character boundaries of the text where it isn't at any.
    fn valid_selection(&self) -> Range<usize> {
        let a = floor_boundary(&self.text, self.selection.start);
        let b = floor_boundary(&self.text, self.selection.end);
        a.min(b)..a.max(b)
    }

    /// This state as the engine takes it from the app: its selection valid, nothing composed.
    fn from_app(mut self) -> Self {
        self.selection = self.valid_selection();
        self.composing = None;
        self
    }
}

/// The last character boundary of `text` at or before byte `at`.
fn floor_boundary(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// What the user typed (`FeatherApp::on_text_input`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextInput<'a> {
    /// Characters to insert at the cursor, in place of the selection (`TextState::insert`). Usually
    /// one, but a dead key that doesn't combine with the next one gives two. Never control
    /// characters: Enter, Backspace and the like are keys (`FeatherApp::on_key_pressed`).
    Typed(&'a str),
    /// The on-screen keyboard changed the text: this is all of it, to be taken over as it is. It may
    /// have replaced words entered long before.
    Edited(&'a TextState),
    /// The on-screen keyboard's action key (`ActionKey`). Enter on a physical keyboard is a key.
    Action,
    /// The user hid the on-screen keyboard, e.g. with back. Text input stays on, as a physical
    /// keyboard may go on typing; call `stop` if the app is done, or `start` to show it again.
    Closed,
}

/// What the action key of Android's on-screen keyboard says; its effect is the app's
/// (`TextInput::Action`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ActionKey {
    #[default]
    Done,
    Search,
    /// To the next field.
    Next,
}

/// What the app asked for since the loop last looked, oldest first.
static REQUESTS: Mutex<Vec<Request>> = Mutex::new(Vec::new());

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Request {
    Start(TextState, ActionKey),
    Set(TextState),
    Stop,
}

/// Switches text input on, for a text that is now `state`: from here on what the user types comes to
/// `FeatherApp::on_text_input`. On Android it also shows the on-screen keyboard, unless there is a
/// physical one and the user's settings say otherwise.
///
/// Keys still come, before the text they make: the app handles Backspace, Delete, Enter and the
/// arrows, and has to ignore shortcuts that are letters, digits or Space.
///
/// Called again, it goes over to another text, and shows an on-screen keyboard the user has hidden.
///
/// Can be called from any thread and any callback; it wakes a resting app.
pub fn start(state: TextState, action: ActionKey) {
    request(Request::Start(state, action));
}

/// Tells that the app changed the text or the selection: after `TextInput::Typed`, a key, a clear
/// button, a click that moved the cursor. What the on-screen keyboard was still composing ends, and
/// what it did with the old text isn't told any more.
///
/// It may be called after every event: a text and selection the keyboard has already change nothing.
/// Ignored while text input is off. From any thread and any callback.
pub fn set(state: TextState) {
    request(Request::Set(state));
}

/// Switches text input off, and hides the on-screen keyboard. From any thread and any callback.
pub fn stop() {
    request(Request::Stop);
}

fn request(request: Request) {
    REQUESTS.lock().unwrap().push(request);
    wake_loop();
}

pub(crate) fn take_requests() -> Vec<Request> {
    std::mem::take(&mut *REQUESTS.lock().unwrap())
}

/// What the on-screen keyboard has to be told. `serial` comes back with what it does
/// (`FromKeyboard`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ToKeyboard {
    Start {
        serial: i32,
        state: TextState,
        action: ActionKey,
    },
    Set {
        serial: i32,
        state: TextState,
    },
    Stop,
}

/// What the on-screen keyboard did, and the `serial` of the last text it had got before.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FromKeyboard {
    pub serial: i32,
    pub what: KeyboardInput,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) enum KeyboardInput {
    Edited(TextState),
    Action,
    Closed,
}

/// The state of text input in the loop.
///
/// The on-screen keyboard works on a copy of the text, on another thread. Every text the app gives it
/// has a number, and what it did to an older one is left out: it would bring the old text back.
#[derive(Debug, Default)]
pub(crate) struct TextSession {
    on: bool,
    /// The number of the last text given to the keyboard, and of the last `start`'s.
    serial: i32,
    started: i32,
    /// The text the keyboard has, as far as known here.
    known: TextState,
    /// The app was told of typed characters and hasn't called `set` since.
    typed: bool,
}

impl TextSession {
    pub fn is_on(&self) -> bool {
        self.on
    }

    /// Takes what the app asked for; returns what to tell the keyboard.
    pub fn request(&mut self, request: Request) -> Option<ToKeyboard> {
        match request {
            Request::Start(state, action) => {
                self.on = true;
                let (serial, state) = self.give(state.from_app());
                self.started = serial;
                Some(ToKeyboard::Start {
                    serial,
                    state,
                    action,
                })
            }
            Request::Set(state) => {
                self.typed = false;
                let state = state.from_app();
                let same = state.text == self.known.text && state.selection == self.known.selection;
                if !self.on || same {
                    return None;
                }
                let (serial, state) = self.give(state);
                Some(ToKeyboard::Set { serial, state })
            }
            Request::Stop => {
                self.typed = false;
                std::mem::take(&mut self.on).then_some(ToKeyboard::Stop)
            }
        }
    }

    fn give(&mut self, state: TextState) -> (i32, TextState) {
        self.typed = false;
        self.serial = self.serial.wrapping_add(1);
        self.known = state.clone();
        (self.serial, state)
    }

    /// The app is about to be told of typed characters.
    pub fn typed(&mut self) {
        self.typed = true;
    }

    /// Whether the app is to be told of `input`; takes the text over if so.
    pub fn accept(&mut self, input: &FromKeyboard) -> bool {
        // An action belongs to a text that is new since too, but not to the field before.
        if !self.on || input.serial.wrapping_sub(self.started) < 0 {
            return false;
        }
        let KeyboardInput::Edited(state) = &input.what else {
            return true;
        };
        if input.serial != self.serial {
            log::debug!("The keyboard changed a text that is old by now: left out.");
            return false;
        }
        if *state == self.known {
            return false;
        }
        if std::mem::take(&mut self.typed) {
            log::warn!(
                "The on-screen keyboard changed the text without the characters typed before: the \
                 app has to call textinput::set after TextInput::Typed."
            );
        }
        self.known = state.clone();
        true
    }
}

/// The characters of a key press that are typed text: `text` is what the keyboard layout makes of it
/// with every modifier, Ctrl too.
///
/// Ctrl with a letter gives a control character, as Enter or Backspace do: left out. Alt gives the
/// letter itself and is a shortcut: nothing then. `alt` must not be set for AltGr. A `synthetic` press
/// is one the user made in another window.
pub(crate) fn typed_text(text: Option<&str>, alt: bool, synthetic: bool) -> String {
    if alt || synthetic {
        return String::new();
    }
    let text = text.unwrap_or_default();
    text.chars().filter(|c| !c.is_control()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edited(serial: i32, text: &str) -> FromKeyboard {
        FromKeyboard {
            serial,
            what: KeyboardInput::Edited(TextState::new(text)),
        }
    }

    fn started(text: &str) -> TextSession {
        let mut session = TextSession::default();
        let start = Request::Start(TextState::new(text), ActionKey::Done);
        assert!(session.request(start).is_some());
        session
    }

    #[test]
    fn typed_text_is_characters_only() {
        let typed = |text| typed_text(Some(text), false, false);
        // What winit gives for the Polish layout and US International, seen on Windows.
        for text in ["a", " ", "ą", "Ł", "é", "'x", "😀"] {
            assert_eq!(typed(text), text);
        }
        // Enter, Backspace, Tab, Esc, Ctrl+F, Ctrl+Backspace.
        for text in ["\r", "\u{8}", "\t", "\u{1b}", "\u{6}", "\u{7f}"] {
            assert_eq!(typed(text), "");
        }
        // A dead key, then Enter: the accent is text.
        assert_eq!(typed("'\r"), "'");
        assert_eq!(typed_text(None, false, false), "");
        // Alt+F; a key held while the window got the focus.
        assert_eq!(typed_text(Some("f"), true, false), "");
        assert_eq!(typed_text(Some("f"), false, true), "");
    }

    #[test]
    fn typed_characters_replace_the_selection() {
        let mut state = TextState::new("zażółć");
        assert_eq!(state.selection, 10..10);
        state.insert("😀");
        assert_eq!(
            (state.text.as_str(), state.selection.clone()),
            ("zażółć😀", 14..14)
        );
        state.selection = 2..8;
        state.insert("b");
        assert_eq!(
            (state.text.as_str(), state.selection.clone()),
            ("zabć😀", 3..3)
        );
        // Backwards, past the end and inside a character: no panic.
        state.selection = Range { start: 99, end: 4 };
        state.insert("");
        assert_eq!((state.text.as_str(), state.selection), ("zab", 3..3));
    }

    #[test]
    fn nothing_comes_while_it_is_off() {
        let mut session = TextSession::default();
        assert!(!session.accept(&edited(0, "a")));
        assert_eq!(session.request(Request::Set(TextState::new("a"))), None);
        assert_eq!(session.request(Request::Stop), None);
        let mut session = started("");
        assert!(session.accept(&edited(1, "a")));
        assert_eq!(session.request(Request::Stop), Some(ToKeyboard::Stop));
        assert!(!session.accept(&edited(1, "ab")));
        assert!(!session.is_on());
    }

    #[test]
    fn an_old_text_does_not_come_back() {
        let mut session = started("");
        assert!(session.accept(&edited(1, "hel")));
        // The app clears the text while the keyboard composes.
        let set = session.request(Request::Set(TextState::new("")));
        assert!(matches!(set, Some(ToKeyboard::Set { serial: 2, .. })));
        assert!(!session.accept(&edited(1, "hell")));
        // From here on the keyboard has the new one.
        assert!(session.accept(&edited(2, "w")));
    }

    #[test]
    fn a_text_the_keyboard_has_is_not_given_back() {
        let mut session = started("");
        assert!(session.accept(&FromKeyboard {
            serial: 1,
            what: KeyboardInput::Edited(TextState {
                composing: Some(0..3),
                ..TextState::new("hel")
            }),
        }));
        // With or without what is composed.
        assert_eq!(session.request(Request::Set(TextState::new("hel"))), None);
        // Another selection is a change.
        let moved = TextState {
            selection: 1..1,
            ..TextState::new("hel")
        };
        assert!(session.request(Request::Set(moved)).is_some());
        // What the keyboard only repeats isn't told.
        let mut session = started("ab");
        assert!(!session.accept(&edited(1, "ab")));
    }

    #[test]
    fn an_action_survives_a_new_text_but_not_a_new_start() {
        let action = |serial| FromKeyboard {
            serial,
            what: KeyboardInput::Action,
        };
        let mut session = started("a");
        session.request(Request::Set(TextState::new("b")));
        assert!(session.accept(&action(1)));
        session.request(Request::Start(TextState::new(""), ActionKey::Next));
        assert!(!session.accept(&action(2)));
        assert!(session.accept(&action(3)));
    }

    #[test]
    fn what_the_app_gives_is_made_valid() {
        let mut session = TextSession::default();
        let state = TextState {
            text: "ą".into(),
            selection: 1..9,
            composing: Some(0..1),
        };
        let Some(ToKeyboard::Start { state, .. }) =
            session.request(Request::Start(state, ActionKey::Search))
        else {
            panic!("not started");
        };
        assert_eq!((state.selection, state.composing), (0..2, None));
    }
}
