//! Tests of the text field, and of the text input the hud runs for it.

use feather::featherapp::PointerKind;
use feather::text::TextBuilder;
use feather::textinput::{ActionKey, TextInput, TextState};
use winit::keyboard::KeyCode;

use crate::focus::Told;
use crate::tests::{fixture, Fixture};
use crate::*;

/// A field 100 units wide and a button, under each other. The font has an A, 8 wide; the fixture's
/// other characters are 4, and `?` has no image: a quarter of the height, 4.
fn field_and_button() -> (Fixture, WidgetId<TextField>, WidgetId<Button>) {
    let mut f = fixture();
    let field = TextField::new(TextBuilder::new(f.font).height(16.0), f.text)
        .material(f.normal)
        .material_for(TextFieldLook::Focused, f.hover)
        .material_for(TextFieldLook::Disabled, f.pressed)
        .cursor_material(f.normal)
        .selection_material(f.normal)
        .hint(f.label("AA"))
        .padding(10.0, 5.0)
        .action(ActionKey::Search)
        .with_width(100.0)
        .with_align(Align::Start, Align::Start);
    let field = f.hud.add(field).unwrap();
    let button = f.button().with_size(100.0, 50.0);
    let button = button.with_align(Align::Start, Align::Start);
    let button = f.hud.add(button).unwrap();
    let root = Stack::column().with(field).with(button);
    let root = f.hud.add(root).unwrap();
    f.hud.set_root(Some(root.into()));
    f.hud.update().unwrap();
    (f, field, button)
}

fn state(text: &str, start: usize, end: usize) -> TextState {
    TextState {
        text: text.into(),
        selection: start..end,
        composing: None,
    }
}

impl Fixture {
    /// A key with the text it makes, as the engine passes them on.
    fn types(&mut self, key: KeyCode, text: &str) -> bool {
        let taken = self.hud.key_pressed(key).unwrap();
        self.hud.text_input(&TextInput::Typed(text)).unwrap();
        self.hud.key_released(key).unwrap();
        taken
    }

    fn tap_key(&mut self, key: KeyCode) -> bool {
        let taken = self.hud.key_pressed(key).unwrap();
        self.hud.key_released(key).unwrap();
        taken
    }

    fn told(&mut self) -> Vec<Told> {
        std::mem::take(&mut self.hud.focus.told)
    }

    fn state(&self, field: WidgetId<TextField>) -> TextState {
        self.hud.get(field).unwrap().state().clone()
    }

    fn cursor(&self, field: WidgetId<TextField>) -> f32 {
        self.hud.get(field).unwrap().cursor_rect().left
    }
}

#[test]
fn typing_and_editing() {
    use KeyCode::*;
    let (mut f, field, _) = field_and_button();
    f.hud.set_focus(field).unwrap();
    assert!(f.types(KeyZ, "z"));
    assert!(f.types(KeyA, "ą"));
    assert!(f.types(Space, " "));
    assert!(f.types(Digit1, "1"));
    assert_eq!(f.state(field), state("zą 1", 5, 5));
    let changed = UiEvent::TextChanged {
        widget: field.into(),
    };
    assert_eq!(f.hud.take_events(), [changed]);

    f.hud.key_pressed(ArrowLeft).unwrap();
    f.hud.key_repeated(ArrowLeft).unwrap();
    f.hud.key_repeated(ArrowLeft).unwrap();
    f.hud.key_released(ArrowLeft).unwrap();
    assert_eq!(f.state(field), state("zą 1", 1, 1));
    // Only the cursor moved.
    assert!(f.hud.take_events().is_empty());
    f.tap_key(ArrowRight);
    assert_eq!(f.state(field), state("zą 1", 3, 3));
    f.tap_key(Backspace);
    assert_eq!(f.state(field), state("z 1", 1, 1));
    f.tap_key(Delete);
    assert_eq!(f.state(field), state("z1", 1, 1));
    f.tap_key(Home);
    assert!(f.tap_key(Backspace));
    assert!(f.tap_key(ArrowLeft));
    assert_eq!(f.state(field), state("z1", 0, 0));
    f.tap_key(End);
    assert!(f.tap_key(Delete));
    assert!(f.tap_key(ArrowRight));
    assert_eq!(f.state(field), state("z1", 2, 2));
    f.hud.key_pressed(Backspace).unwrap();
    f.hud.key_repeated(Backspace).unwrap();
    f.hud.key_repeated(Backspace).unwrap();
    assert_eq!(f.state(field), state("", 0, 0));
}

#[test]
fn it_takes_the_keys_that_type_or_edit_and_no_others() {
    use KeyCode::*;
    let (mut f, field, _) = field_and_button();
    f.hud.set_focus(field).unwrap();
    for key in [
        KeyA,
        Digit0,
        Numpad5,
        NumpadAdd,
        Space,
        Comma,
        IntlBackslash,
        Enter,
        Backspace,
        Home,
    ] {
        assert!(f.tap_key(key), "{key:?}");
    }
    for key in [F1, F12, ArrowUp, ArrowDown, PageUp, MediaPlayPause] {
        assert!(!f.tap_key(key), "{key:?}");
    }
    let with = |f: &mut Fixture, modifiers: &[KeyCode], key| {
        for &m in modifiers {
            assert!(!f.hud.key_pressed(m).unwrap());
        }
        let taken = f.tap_key(key);
        for &m in modifiers {
            f.hud.key_released(m).unwrap();
        }
        taken
    };
    assert!(with(&mut f, &[ShiftLeft], KeyA));
    assert!(!with(&mut f, &[ControlLeft], KeyS));
    assert!(!with(&mut f, &[ControlLeft, ShiftLeft], KeyS));
    assert!(!with(&mut f, &[AltLeft], KeyF));
    assert!(!with(&mut f, &[ControlLeft, AltLeft], KeyF));
    // AltGr, also with the Ctrl Windows adds to it.
    assert!(with(&mut f, &[AltRight], KeyA));
    assert!(with(&mut f, &[ControlLeft, AltRight], KeyA));
    // And if the release of that one doesn't come.
    f.hud.key_pressed(ControlLeft).unwrap();
    f.hud.key_pressed(AltRight).unwrap();
    f.hud.key_released(AltRight).unwrap();
    assert!(f.tap_key(KeyA));

    // Ctrl + Space types a space on Windows, but is the app's.
    f.hud.key_pressed(ControlLeft).unwrap();
    assert!(!f.types(Space, " "));
    assert_eq!(f.state(field), state("", 0, 0));
}

#[test]
fn enter_and_the_action_key_confirm() {
    let (mut f, field, _) = field_and_button();
    f.hud.set_focus(field).unwrap();
    let confirmed = UiEvent::Confirmed {
        widget: field.into(),
    };
    f.hud.key_pressed(KeyCode::Enter).unwrap();
    f.hud.key_repeated(KeyCode::Enter).unwrap();
    f.hud.key_released(KeyCode::Enter).unwrap();
    assert_eq!(f.hud.take_events(), [confirmed]);
    assert!(f.hud.text_input(&TextInput::Action).unwrap());
    assert_eq!(f.hud.take_events(), [confirmed]);
    assert_eq!(f.hud.focus(), Some(field.into()));
}

#[test]
fn the_focus_switches_text_input() {
    let (mut f, field, button) = field_and_button();
    let other = TextField::new(TextBuilder::new(f.font).height(16.0), f.text).with_text("AA");
    let other = f.hud.add(other).unwrap();
    let root = Stack::column().with(field).with(button).with(other);
    let root = f.hud.add(root).unwrap();
    f.hud.set_root(Some(root.into()));
    assert!(!f.hud.text_input(&TextInput::Typed("a")).unwrap());

    f.hud.set_focus(field).unwrap();
    let start = Told::Start(state("", 0, 0), ActionKey::Search);
    assert_eq!(f.told(), [start]);
    f.types(KeyCode::KeyA, "a");
    assert_eq!(f.told(), [Told::Set(state("a", 1, 1))]);
    // What the on-screen keyboard did itself it isn't told.
    let edited = state("abc", 1, 2);
    f.hud.text_input(&TextInput::Edited(&edited)).unwrap();
    f.hud.update().unwrap();
    assert_eq!(f.told(), []);
    f.tap_key(KeyCode::Home);
    assert_eq!(f.told(), [Told::Set(state("abc", 0, 0))]);
    // From field to field it stays on.
    f.hud.set_focus(other).unwrap();
    assert_eq!(f.told(), [Told::Start(state("AA", 2, 2), ActionKey::Done)]);
    f.hud.set_focus(button).unwrap();
    assert_eq!(f.told(), [Told::Stop]);
    f.hud.clear_focus().unwrap();
    assert_eq!(f.told(), []);

    f.hud.set_focus(field).unwrap();
    f.told();
    f.hud.set_field_enabled(field, false).unwrap();
    assert_eq!(f.told(), [Told::Stop]);
    f.hud.set_field_enabled(field, true).unwrap();
    f.hud.set_focus(field).unwrap();
    f.told();
    f.hud.remove(field).unwrap();
    assert_eq!(f.told(), [Told::Stop]);
}

#[test]
fn the_apps_text_wins_over_old_edits() {
    let (mut f, field, _) = field_and_button();
    f.hud.set_focus(field).unwrap();
    f.types(KeyCode::KeyA, "a");
    f.told();
    f.hud.take_events();
    f.hud.get_mut(field).unwrap().clear();
    // The on-screen keyboard didn't know yet.
    let old = state("ab", 2, 2);
    assert!(!f.hud.text_input(&TextInput::Edited(&old)).unwrap());
    assert_eq!(f.state(field), state("", 0, 0));
    assert_eq!(f.told(), [Told::Set(state("", 0, 0))]);
    assert!(f.hud.text_input(&TextInput::Edited(&old)).unwrap());
    assert_eq!(f.state(field), old);

    f.hud.take_events();
    f.hud.set_field_text(field, "AAA");
    assert_eq!(f.told(), [Told::Set(state("AAA", 3, 3))]);
    f.hud.update().unwrap();
    f.hud.set_field_text(field, "AAA");
    assert!(!f.hud.needs_frame());
    assert!(f.hud.take_events().is_empty());
}

#[test]
fn a_shortcut_that_focuses_the_field_types_nothing() {
    let (mut f, field, button) = field_and_button();
    // The app's.
    assert!(!f.hud.key_pressed(KeyCode::Slash).unwrap());
    f.hud.set_focus(field).unwrap();
    f.hud.text_input(&TextInput::Typed("/")).unwrap();
    f.hud.key_repeated(KeyCode::Slash).unwrap();
    f.hud.text_input(&TextInput::Typed("/")).unwrap();
    assert_eq!(f.state(field).text, "");
    // The next key before that one is let go.
    f.hud.key_pressed(KeyCode::KeyA).unwrap();
    f.hud.text_input(&TextInput::Typed("a")).unwrap();
    f.hud.key_released(KeyCode::Slash).unwrap();
    f.hud.key_released(KeyCode::KeyA).unwrap();
    assert_eq!(f.state(field).text, "a");
    // A button's, by Space.
    f.hud.set_focus(button).unwrap();
    assert!(f.hud.key_pressed(KeyCode::Space).unwrap());
    f.hud.set_focus(field).unwrap();
    f.hud.text_input(&TextInput::Typed(" ")).unwrap();
    f.hud.key_released(KeyCode::Space).unwrap();
    assert_eq!(f.state(field).text, "a");
    // Text without a key, as from the emoji panel.
    f.hud.text_input(&TextInput::Typed("😀")).unwrap();
    assert_eq!(f.state(field).text, "a😀");
}

#[test]
fn a_selection_is_kept_and_replaced() {
    let (mut f, field, _) = field_and_button();
    f.hud.set_focus(field).unwrap();
    let selected = state("one two", 4, 7);
    let select = |f: &mut Fixture| {
        f.hud.text_input(&TextInput::Edited(&selected)).unwrap();
        f.hud.update().unwrap();
        assert_eq!(f.state(field), selected);
    };
    select(&mut f);
    f.types(KeyCode::KeyX, "x");
    assert_eq!(f.state(field), state("one x", 5, 5));
    for (key, expected) in [
        (KeyCode::Backspace, state("one ", 4, 4)),
        (KeyCode::Delete, state("one ", 4, 4)),
        (KeyCode::ArrowLeft, state("one two", 4, 4)),
        (KeyCode::ArrowRight, state("one two", 7, 7)),
    ] {
        select(&mut f);
        f.tap_key(key);
        assert_eq!(f.state(field), expected, "{key:?}");
    }
    f.hud.get_mut(field).unwrap().select_all();
    f.types(KeyCode::KeyX, "x");
    assert_eq!(f.state(field), state("x", 1, 1));
}

#[test]
fn a_click_places_the_cursor() {
    let (mut f, field, button) = field_and_button();
    f.hud.set_field_text(field, "AAAA");
    f.hud.update().unwrap();
    // By mouse at once, when the button goes down.
    f.hud.mouse_down(10.0 + 17.0, 10.0).unwrap();
    assert_eq!(f.hud.focus(), Some(field.into()));
    assert_eq!(f.state(field).selection, 2..2);
    f.hud.mouse_up(10.0 + 17.0, 10.0).unwrap();
    f.click(95.0, 10.0);
    assert_eq!(f.state(field).selection, 4..4);
    // Each tells the keyboard to show itself again, if the user has hidden it.
    let starts = f.told().into_iter();
    assert_eq!(starts.filter(|t| matches!(t, Told::Start(..))).count(), 2);

    let rect = f.rect(button);
    f.click(rect.left + 5.0, rect.top + 5.0);
    assert_eq!(f.hud.focus(), None);
    f.click(20.0, 10.0);
    assert!(!f.click(700.0, 500.0));
    assert_eq!(f.hud.focus(), None);
    // Disabled it takes the press, but no focus.
    f.hud.set_field_enabled(field, false).unwrap();
    assert!(f.click(20.0, 10.0));
    assert_eq!(f.hud.focus(), None);
}

#[test]
fn a_finger_dragging_over_it_scrolls() {
    let (mut f, field, _) = field_and_button();
    let high = f.hud.add(Spacer::new().with_size(10.0, 2000.0)).unwrap();
    let column = Stack::column().with(field).with(high);
    let column = f.hud.add(column).unwrap();
    let area = f.hud.add(ScrollArea::vertical(column)).unwrap();
    f.hud.set_root(Some(area.into()));
    f.hud.set_pointer_kind(PointerKind::Touch);
    f.hud.update().unwrap();

    assert!(f.hud.mouse_down(20.0, 20.0).unwrap());
    assert_eq!(f.hud.focus(), None);
    f.hud.mouse_move(20.0, 5.0).unwrap();
    f.hud.mouse_move(20.0, 0.0).unwrap();
    f.hud.mouse_up(20.0, 0.0).unwrap();
    assert!(f.hud.get(area).unwrap().scroll().position().1 > 0.0);
    assert_eq!((f.hud.focus(), f.told()), (None, vec![]));
    f.hud
        .get_mut(area)
        .unwrap()
        .scroll_mut()
        .set_position(0.0, 0.0);

    // A tap does when the finger lifts; one that becomes a pinch doesn't.
    f.hud.mouse_down(20.0, 20.0).unwrap();
    f.hud.mouse_cancel().unwrap();
    assert_eq!(f.hud.focus(), None);
    f.click(20.0, 20.0);
    assert_eq!(f.hud.focus(), Some(field.into()));
    // Scrolling elsewhere leaves the focus; a tap there takes it.
    f.hud.mouse_down(20.0, 300.0).unwrap();
    f.hud.mouse_move(20.0, 250.0).unwrap();
    f.hud.mouse_up(20.0, 250.0).unwrap();
    assert_eq!(f.hud.focus(), Some(field.into()));
    f.hud.advance(0.0).unwrap();
    f.click(20.0, 300.0);
    assert_eq!(f.hud.focus(), None);
}

#[test]
fn a_long_text_moves_sideways_with_the_cursor() {
    let (mut f, field, _) = field_and_button();
    f.hud.set_field_text(field, &"A".repeat(20));
    f.hud.update().unwrap();
    // 160 units in 80. Without the focus its beginning is shown.
    f.hud.set_focus(field).unwrap();
    f.hud.update().unwrap();
    assert_eq!(f.cursor(field), 90.0);
    for _ in 0..3 {
        f.tap_key(KeyCode::ArrowLeft);
    }
    f.hud.update().unwrap();
    assert_eq!(f.cursor(field), 66.0);
    f.tap_key(KeyCode::Home);
    f.hud.update().unwrap();
    assert_eq!(f.cursor(field), 10.0);
    // Deleting at the end leaves no gap there.
    f.tap_key(KeyCode::End);
    for _ in 0..8 {
        f.tap_key(KeyCode::Backspace);
    }
    f.hud.update().unwrap();
    assert_eq!(f.cursor(field), 90.0);
    f.hud.clear_focus().unwrap();
    f.hud.update().unwrap();
    f.click(10.0, 10.0);
    assert_eq!(f.state(field).selection, 0..0);
}

#[test]
fn looks_hint_and_size() {
    let (mut f, field, _) = field_and_button();
    // Nodes under the field: the text, the hint, the background and three marks.
    let material = |f: &Fixture| {
        let scene = f.hud.scene();
        let node = f.hud.node(field).unwrap();
        let children = scene.get_node(node).unwrap().get_children().to_vec();
        let of = |k: usize| scene.get_node(children[k]).unwrap();
        (
            of(2).get_material().unwrap(),
            of(1).is_visible(),
            of(5).is_visible(),
        )
    };
    assert_eq!(f.rect(field), Rect::from_size(0.0, 0.0, 100.0, 26.0));
    assert_eq!(material(&f), (f.normal, true, false));
    f.hud.set_focus(field).unwrap();
    f.types(KeyCode::KeyA, "a\u{301}");
    f.hud.update().unwrap();
    assert_eq!(material(&f), (f.hover, false, true));
    f.hud.set_field_enabled(field, false).unwrap();
    f.hud.update().unwrap();
    assert_eq!(material(&f), (f.pressed, false, false));
    f.hud.set_field_text(field, "");
    f.hud.update().unwrap();
    assert!(material(&f).1);
    assert!(!f.hud.needs_frame());
}
