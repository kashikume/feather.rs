# Plan: text input

Status: **implemented on 2027-01-01, with the three proposals at the end**. Checked on Windows and, with injected taps and
keys, on the Galaxy S25. The plan below is as it was written before that: read in the sources of winit `39c4009`, android-activity
0.6.1, GameActivity 4.4.0 (its Java part disassembled) and Android (API 37.2), or assumed.
What is there now is described in the README (*Text input*) and [../android.md](../android.md#text-input).

## Checked

On Windows, debug build:

- **Step 1**, a small winit program and injected keys: as assumed below. Emoji are lost indeed: two key presses without
  text, also with input methods allowed. So the message hook puts the two halves together (`altenter.rs`), and input
  methods stay off.
- **Demo 37**, by key messages sent to its window on a desktop of its own, so not by a real keyboard: ą Ł ć ę ń ó ś ź ż; on US International
  é, 'x, ' before Enter, á; nothing typed with Ctrl+F and Alt+F; B and Backspace repeating; the arrow and `H` left to the
  demo while it types, and no text after Esc; a key held when the window loses the focus is let go, and types again only once it is pressed
  anew; start, clear, replace and select all. At rest it takes no processor time (0 ms in 5 s), and
  `FEATHER_CHECK_REST` finds nothing.
- All the workspace's tests pass.

On the Galaxy S25 (Android 17, Samsung's keyboard in Polish, landscape), demo 37, taps and keys injected through `adb`:

- **The assumptions hold**: the keyboard shows, with the search key, without an editor over the whole screen; the window keeps its
  size; back hides the keyboard, and the app stays.
- **The on-screen keyboard**: letters, ą from a held a, Backspace, also held (it then deletes faster and faster), an emoji and
  deleting it, the search key, typing over a selection; clear and replace, after which no old text comes back.
- **Keys**: letters, Shift, arrows, Backspace, repeats, Enter, Esc; á from a dead key, and 'x where it doesn't combine; nothing typed
  with Ctrl+F. Letters from the on-screen keyboard go in at the right place after them. Arrows still switch the demos.
- The background, the notifications, the other landscape side: the keyboard is there again afterwards. Stop and start
  within a third of a second. No processor time at rest with the keyboard open (5 s).

Found there and fixed: after the background the keyboard stayed away and the app was told `Closed`, as GameActivity's surface
had taken the focus; and a dead key pressed with the left Alt left an accent for the next letter.

## Left

- **The phone, by hand**: suggestions, autocorrection, swiping and replacing a word while it is composed. Samsung's keyboard
  composed nothing in the check (`composing` was always none), probably as its predictive text is off. Also a real keyboard, a
  floating on-screen one, and another keyboard app.
- **Windows**: an emoji arriving in the app: only the putting together of its halves is tested, as messages sent to a
  window can't imitate one; the emoji panel (Win+.); a real keyboard.
- guitarprompter.rs, in its own repository.

Goal: **an app lets the user type text, on Windows and Android, with a physical or an on-screen keyboard**,
Polish letters included. guitarprompter.rs needs it for the library's search and for song information
(`doc/todo/engine-requests.md` there, number 5).

This is the input layer only. The text field (cursor, selection, clipboard, drawing) and keyboard focus in
`feather-ui` come later and are built on it: [keyboard-focus-plan.md](keyboard-focus-plan.md).

## What C++ does

Nothing to port. `LibraryView::onKeyDown` (`src/gp/library/gp.library-LibraryView.cpp`) adds the key code itself to
the search: only `A` to `Z`, digits and Space, with Backspace taking the last one and Esc clearing it. No layout, no
Polish letters, no cursor. On Android nothing shows the keyboard.

## What the reading found

The engine passes on physical keys only and drops repeats. Beyond that:

**Windows**

- `KeyEvent::text` follows the layout and dead keys, but ignores Ctrl; `text_with_all_modifiers()` has control
  characters for Ctrl+letter, and those are easy to leave out.
- **Alt+F still gives "f"** in both (it comes as `WM_SYSCHAR`). `ModifiersChanged` tells them apart: on layouts with
  AltGr, winit leaves Ctrl and Alt out while AltGr is down.
- When the window gets the focus, winit makes up presses of the keys that are down (`is_synthetic`), **with text**.
  They must not type.
- **Emoji from the Windows panel (Win+.) may get lost.** If each half of the surrogate pair comes as a key press of its
  own, winit drops both, as neither is valid text. Assumed; step 1 tries it.
- Alt and digits on the number pad (Alt+0261) don't work: winit drops characters that belong to no key press.

**Android, physical keyboard, through winit**

- **A dead key with a letter it doesn't combine with loses both characters.** Windows gives both.

**Android, GameActivity's own text input** (`InputConnection`, offered physical keys while it is active)

- Enter sends the action **twice**, when pressed and when let go.
- A dead key is put into the text as a bare accent, and the letter after it uncombined.
- Single-line text is cut to 5000 characters without a word, and the cut text comes back as the new one.
- The arrows, Home, End, Backspace and Delete change its text too, so an app that also handles them does it twice.
- `android-activity` reads the text without holding the lock its buffer is written under, so it can read a mixture.
  Its positions are Android's UTF-16 units, unconverted, next to a UTF-8 text.
- Nothing says whether an edit was made before or after the app replaced the text, so old text can come back.

## The API

```rust
// FeatherApp, each doing nothing by default:

/// A key held down repeats. `on_key_pressed` still comes once per press.
fn on_key_repeated(&mut self, _key: KeyCode) -> Result<()>;
/// The user typed something. Only between `textinput::start` and `stop`.
fn on_text_input(&mut self, _input: &TextInput) -> Result<()>;
/// The on-screen keyboard covers this many pixels at the bottom of the window; 0 for none, and for a
/// floating one.
fn on_keyboard_area_changed(&mut self, _height: u32) -> Result<()>;

// Module `textinput`:

pub enum TextInput<'a> {
    /// Characters to insert at the cursor, in place of the selection. Never control characters.
    Typed(&'a str),
    /// The on-screen keyboard changed the text: this is all of it.
    Edited(&'a TextState),
    /// The on-screen keyboard's action key.
    Action,
    /// The user hid the on-screen keyboard. Text input stays on.
    Closed,
}

/// Positions are bytes in `text`, always between characters.
pub struct TextState {
    pub text: String,
    pub selection: Range<usize>,            // empty: the cursor
    pub composing: Option<Range<usize>>,
}

pub enum ActionKey { Done, Search, Next }

// From any thread and any callback; they wake a resting app, as `app::request_frame` does.
pub fn start(state: TextState, action: ActionKey);
pub fn set(state: TextState);
pub fn stop();
```

Rules for the app, to be documented:

- **After changing the text itself, for whatever reason, it calls `set`**: also after `Typed`, Backspace or a click
  that moves the cursor. On Android the keyboard has to know the text for its suggestions; on Windows `set` does
  nothing. A `set` with what the keyboard has already is ignored, so calling it after every event is fine and
  doesn't interrupt a word being composed.
- **Keys still come, before their text.** Backspace, Delete, arrows, Home, End, Enter and Esc are handled in
  `on_key_pressed` and `on_key_repeated`; shortcuts that are letters or Space have to be ignored meanwhile.
- Enter on a physical keyboard is a key, not `Action`.
- After `Closed`, a physical keyboard still types. `start` again shows the on-screen keyboard again (a tap on the
  field); an app that is done calls `stop`.

`start`, `set` and `stop` only leave a note for the loop, so no callback is called from inside another.

## Windows

In the loop, while text input is on, for presses and repeats that aren't synthetic:

- take `text_with_all_modifiers()`, leave out control characters (Ctrl+letter, Enter, Backspace, Tab, Esc), and pass
  on what is left, whatever the physical key: some input has none;
- nothing while Alt is down by `ModifiersChanged`, which AltGr isn't.

That decision is a function of its own without winit's types, tested on every platform.

Input methods (Chinese, Japanese) stay switched off, as winit has it today; the documentation says so. Only if
step 1 finds that the emoji panel needs it is `set_ime_allowed` turned on with text input, and `Ime::Commit` passed on
as `Typed`.

## Android

### An input connection of our own

Proposed: a small invisible view in the activity that has the focus while the user types, with its own
`BaseInputConnection`. GameActivity's text input is left alone and never switched on. This is how SDL does it.

| | GameActivity's, with `stateChanged` and `onEditorAction` overridden | Our own |
|---|---|---|
| The faults above | keys have to be kept away from it; the 5000 characters stay | none of them |
| Old text coming back | needs a number with each state; setting one goes through a method of ours anyway | the same number |
| Showing the keyboard | only from native code, in an order we don't control | with the rest, on Android's main thread |
| Kotlin to copy | less | one more file, about 150 lines (estimated) |
| Risk | faults in code we can't change | we have to get Android's rules right ourselves |

Android's class does most of the work on a text buffer it is given (composing, deleting, committing). Ours reports after
each batch of edits, tells the keyboard the selection, and gives it the text it starts with.

### One queue, in order

Everything the user does reaches the engine through one queue in a new `androidtext.rs`, as the mouse does in
`androidmouse.rs`. With two queues (winit's and ours), a quick letter and Backspace could change places.

- **Keys**: the activity overrides `dispatchKeyEvent` and offers every key to the engine: code, pressed or let go,
  repeat, and its characters. The engine takes those it knows by a table from Android's codes to `KeyCode` (winit's
  isn't public). The rest (volume, back, media) goes to `super` as today. This holds also while text input is off, so there
  is one way for keys and no moment of switching. An app whose activity isn't updated gets its keys from winit as
  before.
- **Characters** come from `KeyEvent.getUnicodeChar` and, for dead keys, `getDeadChar`; two that don't combine are both
  given, as on Windows. None with Ctrl, Meta, or Alt without AltGr.
- **Edits**: the whole text as UTF-16 with its positions, converted in Rust by a tested function.
- **Action** and **Closed**.

### A key arrives once

Android offers a physical key to the on-screen keyboard first. Either that takes it and commits text through the
connection (`Edited`), or the activity gets it (`on_key_pressed`, `Typed`). The activity's key never changes the
connection's text; the app does, with `set`.

Keys the on-screen keyboard *sends* (some send Backspace that way) come through the connection's `sendKeyEvent`.
Backspace, Delete and characters change its text there and arrive as `Edited`, Enter as `Action`, others as keys.

### No old text comes back

Each `set` has a number, and each edit carries the number of the last `set` the connection had seen. The engine drops
edits made before its latest one. Then Android restarts the input, which ends the word being composed.

What remains: a physical key and an edit by the on-screen keyboard within the same frame or two. The edit is then
dropped.

### The keyboard itself

- **Settings**: a single line of text, with suggestions; the action key; `IME_FLAG_NO_FULLSCREEN`, so that landscape doesn't
  bring up an editor over the whole screen.
- **With a physical keyboard** we ask for it all the same, and the system decides by the user's setting
  (`onEvaluateInputViewShown`).
- **`Closed`**: the insets say the keyboard has gone though nobody called `stop`, and the app isn't in the background.
- **Its area**: from the same `onApplyWindowInsets` as the safe area, type `ime`, passed on separately. The window
  should keep its size, as it is drawn edge to edge; if the phone shows otherwise, `SOFT_INPUT_ADJUST_NOTHING`.
- **Back**: Android hides the keyboard first, before the activity's callback. To be seen on the phone, as our callback
  ends the app.
- **Background and back**: text input stays on with its text; the keyboard is shown again if it was before.

### From Rust to the activity

The engine calls the activity's methods (`startTextInput`, `setTextInput`, `stopTextInput`) on Android's main thread,
with `AndroidApp::run_on_java_main_thread` and the `jni` crate, as feather-files does for its dialogs. `jni` 0.22 is in
the build already; for `feather` it is a new dependency, on Android only. If the methods are missing, the log says what to
copy, and physical keys go on working.

## In each app

Only Android apps change, and only those that want text:

- a new file `TextInputView.kt`, the same in every app but for its package;
- `MainActivity.kt`: `dispatchKeyEvent`, the three methods, the keyboard's insets, the native methods;
- `android.rs`: a function for each native method, one line each.

The manifest: nothing, as far as read. The tutorial's app stays without it, with a pointer.

## Steps

1. **Try what is assumed**, in throwaway code: the emoji panel and a dead key on Windows; on the phone the view with its
   connection, the order of `start` and showing, back, landscape, and whether the window keeps its size. This may
   change the plan.
2. **The API, key repeat and Windows**, with unit tests: Ctrl, Alt, AltGr, control characters, repeats, synthetic
   presses.
3. **`androidtext.rs`**, tested on Windows: the queue, the numbers, the key table, positions with Polish letters, an
   emoji, and half a surrogate pair.
4. **The activity**: `TextInputView.kt`, keys, insets.
5. **Demo 37**: a line of text with cursor, selection and composing region, above the keyboard; buttons to start, stop, clear
   and replace; the latest events. It rests. The test app's own keys (arrows, H) leave the demo alone while it types.
6. **Checks**, below.
7. **Docs**: README, `android.md` with what to copy, a pointer in the tutorial. Then guitarprompter.rs, in its own
   repository.

## Checks

- **Windows**, Polish (Programmers) and a layout with dead keys (US International): ą ę ł ó and capitals; a dead key with
  a letter that combines and one that doesn't; an emoji; Ctrl+F, Alt+F; holding a letter and Backspace; Alt+Tab with a key
  held, then back.
- **The phone, by hand** (injected keys test neither suggestions nor composing), so it needs the user: suggestions,
  autocorrection, swiping, deleting a word, an emoji, the action key; clearing and replacing while a word is composed;
  back; the background; the other landscape side; a floating keyboard.
- **A physical keyboard on the phone**, if there is one: the Windows cases, and that no key is lost or doubled.
- Existing demos take keys as before, on both systems. All the workspace's tests pass.

## To decide

1. **Android: our own input connection**, or GameActivity's with its limits? Proposed: our own.
2. **Keys on Android through the activity always**, also in apps that don't type? Proposed: yes, once the activity has the
   new code. Only while typing would leave today's way untouched, but have two ways, and a switch between them.
3. **The app sends its text back after `Typed`** (`set`)? Proposed: yes. Otherwise the engine would have to edit
   the text itself, which is the text field's work.
