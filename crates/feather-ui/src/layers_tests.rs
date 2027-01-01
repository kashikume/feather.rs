//! Tests of popups and dialogs: where they are, who gets the input, when they close, and the focus.

use feather::featherapp::PointerKind;
use feather::math::Vec4;
use feather::text::TextBuilder;
use feather::textinput::TextInput;
use winit::keyboard::KeyCode;

use crate::tests::{fixture, Fixture};
use crate::*;

/// Where a test's root has a button, and where nothing is.
const ON_ROOT: (f32, f32) = (10.0, 10.0);
const NOWHERE: (f32, f32) = (700.0, 20.0);

/// A fixture with a button of 100 × 50 at a place of the root.
struct Rooted {
    f: Fixture,
    button: WidgetId<Button>,
}

fn rooted(left: f32, top: f32) -> Rooted {
    let mut f = fixture();
    let button = f.button().with_size(100.0, 50.0);
    let button = f
        .hud
        .add(button.with_align(Align::Start, Align::Start))
        .unwrap();
    let before = f.hud.add(Spacer::new().with_size(left, 0.0)).unwrap();
    let above = f.hud.add(Spacer::new().with_size(0.0, top)).unwrap();
    let row = Stack::row().with(before).with(button);
    let row = f.hud.add(row).unwrap();
    let root = f.hud.add(Stack::column().with(above).with(row)).unwrap();
    f.hud.set_root(Some(root.into()));
    f.hud.update().unwrap();
    Rooted { f, button }
}

impl Fixture {
    /// A column of buttons, 100 × 50 each, in no tree.
    fn content(&mut self, count: usize) -> (WidgetId, Vec<WidgetId<Button>>) {
        let button = |f: &mut Self| {
            let button = f.button().with_size(100.0, 50.0);
            f.hud.add(button).unwrap()
        };
        let buttons: Vec<_> = (0..count).map(|_| button(self)).collect();
        let column = buttons.iter().fold(Stack::column(), |c, &b| c.with(b));
        (self.hud.add(column).unwrap().into(), buttons)
    }

    fn popup(
        &mut self,
        count: usize,
        place: PopupPlace,
    ) -> (LayerId, WidgetId, Vec<WidgetId<Button>>) {
        let (content, buttons) = self.content(count);
        let layer = self.hud.open_popup(content, place).unwrap();
        self.hud.update().unwrap();
        (layer, content, buttons)
    }

    fn dialog(&mut self, count: usize) -> (LayerId, WidgetId, Vec<WidgetId<Button>>) {
        let (content, buttons) = self.content(count);
        let layer = self.hud.open_dialog(content, Some(self.normal)).unwrap();
        self.hud.update().unwrap();
        (layer, content, buttons)
    }

    fn key(&mut self, key: KeyCode) -> bool {
        let taken = self.hud.key_pressed(key).unwrap();
        assert_eq!(self.hud.key_released(key).unwrap(), taken, "{key:?}");
        taken
    }

    fn middle(&self, id: impl Into<WidgetId>) -> (f32, f32) {
        let r = self.rect(id);
        ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0)
    }

    fn click_on(&mut self, id: impl Into<WidgetId>) -> bool {
        let (x, y) = self.middle(id);
        self.click(x, y)
    }

    fn depth(&self, node: usize) -> f32 {
        let node = self.hud.scene().get_node(node).unwrap();
        let at: Vec4 = node.get_transform().w;
        at.z
    }
}

fn clicked(widget: impl Into<WidgetId>) -> UiEvent {
    let widget = widget.into();
    UiEvent::Clicked { widget }
}

fn closed(layer: LayerId, by: ClosedBy) -> UiEvent {
    UiEvent::LayerClosed { layer, by }
}

#[test]
fn a_popup_is_beside_its_widget_or_on_the_other_side() {
    use PopupPlace::*;
    // The button's place, then the popup's (100 × 100) for below, above, right, left.
    let cases = [
        (
            (300.0, 300.0),
            [
                (300.0, 350.0),
                (300.0, 200.0),
                (400.0, 300.0),
                (200.0, 300.0),
            ],
        ),
        (
            (0.0, 0.0),
            [(0.0, 50.0), (0.0, 50.0), (100.0, 0.0), (100.0, 0.0)],
        ),
        (
            (700.0, 550.0),
            [
                (700.0, 450.0),
                (700.0, 450.0),
                (600.0, 500.0),
                (600.0, 500.0),
            ],
        ),
    ];
    for ((left, top), expected) in cases {
        let Rooted { mut f, button } = rooted(left, top);
        let id = button.untyped();
        for (place, at) in [Below(id), Above(id), RightOf(id), LeftOf(id)]
            .into_iter()
            .zip(expected)
        {
            let (layer, content, _) = f.popup(2, place);
            assert_eq!(
                f.rect(content),
                Rect::from_size(at.0, at.1, 100.0, 100.0),
                "{place:?}"
            );
            f.hud.close_layer(layer).unwrap();
        }
    }
}

#[test]
fn a_popup_at_a_point_stays_inside() {
    let mut f = fixture();
    let cases = [
        ((200.0, 200.0), (200.0, 200.0)),
        ((790.0, 590.0), (690.0, 490.0)),
        // No room on either side: along until it is inside.
        ((-20.0, 900.0), (0.0, 500.0)),
    ];
    for ((x, y), at) in cases {
        let (layer, content, _) = f.popup(2, PopupPlace::At(x, y));
        assert_eq!(f.rect(content), Rect::from_size(at.0, at.1, 100.0, 100.0));
        f.hud.close_layer(layer).unwrap();
    }
    // In the units of the UI, and in the area the app gives.
    f.hud.set_scale(2.0);
    f.hud
        .set_layer_area(Some(Rect::new(20.0, 0.0, 400.0, 200.0)));
    let (_, content, _) = f.popup(2, PopupPlace::At(0.0, 150.0));
    assert_eq!(f.rect(content), Rect::from_size(20.0, 50.0, 100.0, 100.0));
    f.hud.set_layer_area(None);
    f.hud.update().unwrap();
    assert_eq!(f.rect(content), Rect::from_size(0.0, 150.0, 100.0, 100.0));
}

#[test]
fn a_popup_larger_than_the_window_scrolls() {
    let mut f = fixture();
    let (list, buttons) = f.content(20);
    let list = f
        .hud
        .add(ScrollArea::vertical(list).with_size(120.0, 1000.0))
        .unwrap();
    let place = PopupPlace::At(100.0, 100.0);
    f.hud.open_popup(list, place).unwrap();
    f.hud.update().unwrap();
    assert_eq!(f.rect(list), Rect::new(100.0, 0.0, 220.0, 600.0));
    assert_eq!(
        f.hud.get(list).unwrap().scroll().max_position(),
        (0.0, 400.0)
    );
    assert!(f.hud.mouse_wheel(0.0, -2.0, 150.0, 300.0).unwrap());
    assert_eq!(f.hud.get(list).unwrap().scroll().position().1, 120.0);
    // Tab shows what it goes to.
    f.hud.set_focus(buttons[19]).unwrap();
    assert_eq!(f.hud.get(list).unwrap().scroll().position().1, 400.0);
    // What doesn't scroll is cut.
    let (layer, content, buttons) = f.popup(20, place);
    assert_eq!(f.rect(content).height(), 600.0);
    let base = f.hud.widget(buttons[19]).unwrap().base();
    assert_eq!(base.clip(), Some(Rect::new(100.0, 0.0, 200.0, 600.0)));
    f.hud.close_layer(layer).unwrap();
}

#[test]
fn a_click_outside_a_popup_closes_it_and_does_nothing_else() {
    for kind in [PointerKind::Mouse, PointerKind::Touch] {
        for at in [ON_ROOT, NOWHERE] {
            let Rooted { mut f, button } = rooted(0.0, 0.0);
            f.hud.set_pointer_kind(kind);
            let (layer, _, buttons) = f.popup(2, PopupPlace::Below(button.into()));
            // Inside it works as anywhere.
            assert!(f.click_on(buttons[1]));
            assert_eq!(f.hud.take_events(), [clicked(buttons[1])]);
            assert!(f.hud.is_layer_open(layer));
            assert!(f.click(at.0, at.1));
            assert_eq!(f.hud.take_events(), [closed(layer, ClosedBy::User)]);
            assert!(!f.hud.is_layer_open(layer));
            assert!(!f.node_visible(buttons[1]));
            // The next one is for what is there.
            assert_eq!(f.click(at.0, at.1), at == ON_ROOT);
        }
    }
}

#[test]
fn nothing_behind_a_layer_is_lit_or_scrolled() {
    for dialog in [false, true] {
        let mut f = fixture();
        let (list, buttons) = f.content(20);
        let area = f.hud.add(ScrollArea::vertical(list)).unwrap();
        f.hud.set_root(Some(area.into()));
        assert!(!f.hud.mouse_move(10.0, 10.0).unwrap());
        assert_eq!(f.material_of(buttons[0]), Some(f.hover));
        let (layer, content, inside) = if dialog {
            f.dialog(1)
        } else {
            f.popup(1, PopupPlace::At(300.0, 0.0))
        };
        assert_eq!(f.material_of(buttons[0]), Some(f.normal));
        assert!(f.hud.mouse_move(20.0, 20.0).unwrap());
        assert_eq!(f.material_of(buttons[0]), Some(f.normal));
        assert!(f.hud.mouse_wheel(0.0, -1.0, 20.0, 20.0).unwrap());
        let (x, y) = f.middle(content);
        // Nor where the layer is above it.
        assert!(f.hud.mouse_wheel(0.0, -1.0, x, y).unwrap());
        assert_eq!(f.hud.get(area).unwrap().scroll().position().1, 0.0);
        f.hud.mouse_move(x, y).unwrap();
        assert_eq!(f.material_of(inside[0]), Some(f.hover));
        assert_eq!(f.hud.root_at(x, y), Some(content));
        // Lit again at once when it is gone.
        f.hud.mouse_move(20.0, 20.0).unwrap();
        f.hud.close_layer(layer).unwrap();
        f.hud.update().unwrap();
        assert_eq!(f.material_of(buttons[0]), Some(f.hover));
    }
}

#[test]
fn a_click_in_a_popup_closes_those_opened_from_it() {
    let Rooted { mut f, button } = rooted(0.0, 0.0);
    let (first, _, menu) = f.popup(3, PopupPlace::Below(button.into()));
    let (second, _, sub) = f.popup(3, PopupPlace::RightOf(menu[1].into()));
    let (third, _, _) = f.popup(1, PopupPlace::RightOf(sub[2].into()));
    assert_eq!(f.rect(sub[0]).left, 100.0);
    assert_eq!(f.hud.top_layer(), Some(third));
    // The parents are usable: it does what it does there, too.
    assert!(f.click_on(menu[0]));
    let expected = [
        closed(third, ClosedBy::User),
        closed(second, ClosedBy::User),
        clicked(menu[0]),
    ];
    assert_eq!(f.hud.take_events(), expected);
    assert!(f.hud.is_layer_open(first));

    // One opened beside a widget of a lower one takes the place of those above that.
    let (second, _, _) = f.popup(1, PopupPlace::RightOf(menu[1].into()));
    let (other, _, _) = f.popup(1, PopupPlace::RightOf(menu[2].into()));
    assert_eq!(f.hud.take_events(), [closed(second, ClosedBy::App)]);
    // Outside of all: all close.
    f.click(NOWHERE.0, NOWHERE.1);
    let expected = [closed(other, ClosedBy::User), closed(first, ClosedBy::User)];
    assert_eq!(f.hud.take_events(), expected);
    // Esc and back close one after the other.
    let (first, _, menu) = f.popup(3, PopupPlace::Below(button.into()));
    let (second, _, _) = f.popup(1, PopupPlace::RightOf(menu[1].into()));
    assert!(f.key(KeyCode::Escape));
    assert_eq!(f.hud.top_layer(), Some(first));
    assert!(f.hud.close_top().unwrap());
    assert!(!f.hud.close_top().unwrap());
    assert!(!f.key(KeyCode::Escape));
    let expected = [
        closed(second, ClosedBy::User),
        closed(first, ClosedBy::User),
    ];
    assert_eq!(f.hud.take_events(), expected);
}

#[test]
fn where_popups_lie_on_each_other_the_upper_one_is_hit() {
    let mut f = fixture();
    let (_, _, lower) = f.popup(3, PopupPlace::At(100.0, 100.0));
    let (content, _) = f.content(0);
    f.hud.widget(content).unwrap();
    let blank = f.hud.add(Spacer::new().with_size(100.0, 50.0)).unwrap();
    let upper = f
        .hud
        .open_popup(blank, PopupPlace::At(100.0, 100.0))
        .unwrap();
    f.hud.update().unwrap();
    // The upper one has nothing there that takes it, which doesn't matter.
    assert!(f.click(150.0, 125.0));
    f.hud.mouse_move(150.0, 125.0).unwrap();
    assert!(f.hud.take_events().is_empty());
    assert_eq!(f.material_of(lower[0]), Some(f.normal));
    assert!(f.hud.is_layer_open(upper));
    // Beside it the lower one is usable.
    f.hud.mouse_move(150.0, 175.0).unwrap();
    assert_eq!(f.material_of(lower[1]), Some(f.hover));
}

#[test]
fn a_dialog_is_in_the_middle_and_dims_what_is_behind() {
    let Rooted { mut f, button } = rooted(0.0, 0.0);
    f.hud.set_focus_ring(f.pressed, 2.0).unwrap();
    let (_, content, buttons) = f.dialog(2);
    assert_eq!(f.rect(content), Rect::from_size(350.0, 250.0, 100.0, 100.0));
    f.hud.set_focus(buttons[0]).unwrap();
    let node = |f: &Fixture, name: &str| f.hud.scene().find_node(name);
    let dim = node(&f, "UI dim").unwrap();
    let ring = node(&f, "UI focus ring").unwrap();
    let (behind, front) = (f.hud.node(button).unwrap(), f.hud.node(buttons[0]).unwrap());
    let depths = [behind, dim, front, ring].map(|n| f.depth(n));
    assert!(depths.windows(2).all(|d| d[0] + 1.0 < d[1]), "{depths:?}");
    // It covers the window, in the UI's units.
    f.hud.set_window_size(1000, 400);
    f.hud.set_scale(2.0);
    f.hud
        .set_layer_area(Some(Rect::new(0.0, 0.0, 500.0, 120.0)));
    f.hud.update().unwrap();
    assert_eq!(f.rect(content), Rect::from_size(200.0, 10.0, 100.0, 100.0));
    let dimmed = f.hud.scene().get_node(dim).unwrap().get_transform();
    assert_eq!((dimmed.x.x, dimmed.y.y, dimmed.w.y), (500.0, 200.0, -200.0));
    f.hud.close_top().unwrap();
    assert_eq!(node(&f, "UI dim"), None);
}

#[test]
fn a_dialog_takes_all_input() {
    let Rooted { mut f, button } = rooted(0.0, 0.0);
    f.hud.key_pressed(KeyCode::ShiftLeft).unwrap();
    f.hud.key_pressed(KeyCode::KeyS).unwrap();
    let (dialog, _, buttons) = f.dialog(1);
    for (x, y) in [ON_ROOT, NOWHERE] {
        assert!(f.click(x, y));
        assert!(f.hud.mouse_wheel(0.0, 1.0, x, y).unwrap());
    }
    assert!(f.hud.take_events().is_empty());
    assert!(f.hud.is_layer_open(dialog));
    use KeyCode::*;
    for key in [Space, Enter, ArrowLeft, F1, KeyA, ControlLeft] {
        assert!(f.key(key), "{key:?}");
    }
    f.hud.key_pressed(ControlLeft).unwrap();
    assert!(f.key(KeyS));
    f.hud.key_released(ControlLeft).unwrap();
    assert!(f.hud.text_input(&TextInput::Typed("a")).unwrap());
    // Keys the app had before don't repeat, but it hears of their release.
    assert!(f.hud.key_repeated(KeyS).unwrap());
    assert!(!f.hud.key_released(ShiftLeft).unwrap());
    // With a popup above it, too; a click on the dialog is one outside of that.
    let (popup, _, _) = f.popup(1, PopupPlace::Below(buttons[0].into()));
    assert!(f.key(Space));
    assert!(f.click_on(buttons[0]));
    assert_eq!(f.hud.take_events(), [closed(popup, ClosedBy::User)]);
    assert!(f.key(Escape));
    assert_eq!(f.hud.take_events(), [closed(dialog, ClosedBy::User)]);
    assert!(!f.key(Space));
    assert!(f.click_on(button));
}

#[test]
fn keys_a_popup_does_not_use_are_shortcuts() {
    let Rooted { mut f, button } = rooted(0.0, 0.0);
    let (_, _, buttons) = f.popup(2, PopupPlace::Below(button.into()));
    assert!(!f.key(KeyCode::Space));
    assert!(!f.key(KeyCode::F1));
    assert!(f.key(KeyCode::Tab));
    assert_eq!(f.hud.focus(), Some(buttons[0].into()));
    assert!(f.key(KeyCode::Space));
    assert_eq!(f.hud.take_events(), [clicked(buttons[0])]);
}

#[test]
fn the_focus_stays_in_the_top_layer_and_comes_back() {
    let Rooted { mut f, button } = rooted(0.0, 0.0);
    f.hud.set_focus(button).unwrap();
    let (popup, _, menu) = f.popup(2, PopupPlace::Below(button.into()));
    assert_eq!(f.hud.focus(), None);
    for expected in [menu[0], menu[1], menu[0]] {
        f.key(KeyCode::Tab);
        assert_eq!(f.hud.focus(), Some(expected.into()));
    }
    assert!(!f.hud.set_focus(button).unwrap());
    let (dialog, _, buttons) = f.dialog(2);
    assert!(f.hud.set_focus(buttons[1]).unwrap());
    // The popup in the middle goes: the dialog gives the focus back to the root's button.
    f.hud.close_layer(popup).unwrap();
    assert_eq!(f.hud.focus(), Some(buttons[1].into()));
    assert!(f.hud.is_layer_open(dialog));
    f.key(KeyCode::Escape);
    assert_eq!(f.hud.focus(), Some(button.into()));
    // Without a layer Esc takes it away.
    assert!(f.key(KeyCode::Escape));
    assert_eq!(f.hud.focus(), None);

    // Not to one that can't have it any more.
    f.hud.set_focus(button).unwrap();
    f.dialog(1);
    f.hud.set_button_enabled(button, false).unwrap();
    f.hud.close_top().unwrap();
    assert_eq!(f.hud.focus(), None);
}

#[test]
fn a_text_field_has_text_input_only_while_it_is_on_top() {
    use crate::focus::Told;
    let mut f = fixture();
    let field = |f: &mut Fixture| {
        let text = TextBuilder::new(f.font).height(16.0);
        f.hud
            .add(TextField::new(text, f.text).with_size(100.0, 20.0))
            .unwrap()
    };
    let (below, above) = (field(&mut f), field(&mut f));
    f.hud.set_root(Some(below.into()));
    f.hud.set_focus(below).unwrap();
    f.hud.open_dialog(above, None).unwrap();
    f.hud.set_focus(above).unwrap();
    f.hud.key_pressed(KeyCode::KeyA).unwrap();
    f.hud.text_input(&TextInput::Typed("a")).unwrap();
    assert_eq!(f.hud.get(above).unwrap().text(), "a");
    assert_eq!(f.hud.get(below).unwrap().text(), "");
    f.hud.focus.told.clear();
    f.hud.close_top().unwrap();
    // Straight from one to the other, or the on-screen keyboard would go and come.
    assert!(matches!(f.hud.focus.told[..], [Told::Start(..)]));
    assert_eq!(f.hud.focus(), Some(below.into()));
}

#[test]
fn a_held_enter_that_closes_a_dialog_is_no_shortcut() {
    let Rooted { mut f, .. } = rooted(0.0, 0.0);
    let (dialog, _, buttons) = f.dialog(1);
    f.hud.set_focus(buttons[0]).unwrap();
    for key in [KeyCode::Enter, KeyCode::Escape] {
        if !f.hud.is_layer_open(dialog) {
            f.dialog(1);
        }
        assert!(f.hud.key_pressed(key).unwrap());
        f.hud.close_layer(dialog).unwrap();
        assert!(f.hud.key_repeated(key).unwrap());
        assert!(f.hud.key_released(key).unwrap());
    }
    assert!(!f.key(KeyCode::Enter));
}

#[test]
fn the_app_can_refuse_to_close() {
    let Rooted { mut f, button } = rooted(0.0, 0.0);
    let (dialog, _, _) = f.dialog(1);
    f.hud.set_ask_to_close(dialog, true);
    assert!(f.key(KeyCode::Escape));
    assert!(f.hud.close_top().unwrap());
    let asked = |layer| UiEvent::CloseAsked { layer };
    assert_eq!(f.hud.take_events(), [asked(dialog)]);
    f.hud.close_layer(dialog).unwrap();
    f.hud.close_layer(dialog).unwrap();
    assert_eq!(f.hud.take_events(), [closed(dialog, ClosedBy::App)]);

    // In a row of popups, those above the one that asks close.
    let (first, _, menu) = f.popup(3, PopupPlace::Below(button.into()));
    let (second, _, sub) = f.popup(3, PopupPlace::RightOf(menu[1].into()));
    let (third, _, _) = f.popup(1, PopupPlace::RightOf(sub[2].into()));
    f.hud.set_ask_to_close(second, true);
    f.click(NOWHERE.0, NOWHERE.1);
    assert_eq!(
        f.hud.take_events(),
        [closed(third, ClosedBy::User), asked(second)]
    );
    // And a click in its parent does nothing else.
    f.click_on(menu[0]);
    assert_eq!(f.hud.take_events(), [asked(second)]);
    assert!(f.hud.is_layer_open(first));
}

#[test]
fn a_layer_that_opens_or_closes_ends_a_press() {
    for kind in [PointerKind::Mouse, PointerKind::Touch] {
        let Rooted { mut f, button } = rooted(0.0, 0.0);
        f.hud.set_pointer_kind(kind);
        // Opened while a button is pressed, as by a right click or a timer.
        f.hud.mouse_down(10.0, 10.0).unwrap();
        let (first, _, inside) = f.popup(1, PopupPlace::At(0.0, 0.0));
        assert!(f.hud.mouse_move(20.0, 20.0).unwrap());
        assert!(f.hud.mouse_up(10.0, 10.0).unwrap());
        assert!(f.hud.take_events().is_empty());
        assert!(f.hud.is_layer_open(first), "the same click closed it");
        assert_ne!(f.material_of(button), Some(f.pressed));
        // Closed while one in it is.
        f.hud.mouse_down(10.0, 10.0).unwrap();
        f.hud.close_layer(first).unwrap();
        assert!(f.hud.mouse_up(10.0, 10.0).unwrap());
        assert_eq!(f.hud.take_events(), [closed(first, ClosedBy::App)]);
        assert_ne!(f.material_of(inside[0]), Some(f.pressed));
    }
}

#[test]
fn a_layer_that_opens_stops_dragging_and_flinging() {
    for fling in [false, true] {
        let mut f = fixture();
        f.hud.set_pointer_kind(PointerKind::Touch);
        let (list, _) = f.content(50);
        let area = f.hud.add(ScrollArea::vertical(list)).unwrap();
        f.hud.set_root(Some(area.into()));
        f.hud.advance(0.0).unwrap();
        f.hud.mouse_down(300.0, 500.0).unwrap();
        for i in 1..6 {
            f.hud.mouse_move(300.0, 500.0 - 20.0 * i as f32).unwrap();
            f.hud.advance(i as f32 / 60.0).unwrap();
        }
        if fling {
            f.hud.mouse_up(300.0, 400.0).unwrap();
            assert!(f.hud.get(area).unwrap().scroll().is_flinging());
        }
        let position = |f: &Fixture| f.hud.get(area).unwrap().scroll().position().1;
        let before = position(&f);
        assert!(before > 0.0);
        f.dialog(1);
        if !fling {
            f.hud.mouse_move(300.0, 200.0).unwrap();
            assert!(f.hud.mouse_up(300.0, 100.0).unwrap());
        }
        f.hud.advance(0.2).unwrap();
        assert_eq!(position(&f), before);
        assert!(!f.hud.needs_frame());
    }
}

#[test]
fn a_popup_follows_its_widget_and_closes_when_that_is_gone() {
    let mut f = fixture();
    let (list, buttons) = f.content(20);
    let area = f.hud.add(ScrollArea::vertical(list)).unwrap();
    f.hud.set_root(Some(area.into()));
    let scroll = |f: &mut Fixture, y: f32| {
        f.hud
            .get_mut(area)
            .unwrap()
            .scroll_mut()
            .set_position(0.0, y);
        f.hud.update().unwrap();
    };
    let beside = PopupPlace::Below(buttons[2].into());
    let (layer, content, _) = f.popup(1, beside);
    assert_eq!(f.rect(content).top, 150.0);
    scroll(&mut f, 120.0);
    // A part of it is still in view.
    assert_eq!(f.rect(content).top, 30.0);
    // The window gets smaller, or nothing at all when it is minimized.
    f.hud.set_window_size(0, 0);
    f.hud.update().unwrap();
    f.hud.set_window_size(400, 300);
    f.hud.update().unwrap();
    assert!(f
        .hud
        .take_events()
        .iter()
        .all(|e| matches!(e, UiEvent::Scrolled { .. })));
    scroll(&mut f, 150.0);
    assert_eq!(f.hud.take_events(), [closed(layer, ClosedBy::App)]);
    assert!(!f.node_visible(content));

    scroll(&mut f, 0.0);
    for hide in [true, false] {
        let (layer, _, _) = f.popup(1, beside);
        if hide {
            let button = f.hud.get_mut(buttons[2]).unwrap();
            button.base_mut().set_visibility(Visibility::Invisible);
            f.hud.update().unwrap();
            assert_eq!(f.hud.take_events(), [closed(layer, ClosedBy::App)]);
            let button = f.hud.get_mut(buttons[2]).unwrap();
            button.base_mut().set_visibility(Visibility::Visible);
            f.hud.update().unwrap();
        } else {
            f.hud.remove(buttons[2]).unwrap();
            f.hud.update().unwrap();
            assert_eq!(f.hud.take_events(), [closed(layer, ClosedBy::App)]);
        }
    }
    assert!(f.hud.open_popup(content, beside).is_err());
}

#[test]
fn a_dialog_stays_in_the_middle_when_the_window_changes() {
    let mut f = fixture();
    let (_, content, _) = f.dialog(2);
    for (w, h, expected) in [
        (400, 300, Rect::from_size(150.0, 100.0, 100.0, 100.0)),
        (80, 60, Rect::new(0.0, 0.0, 80.0, 60.0)),
    ] {
        f.hud.set_window_size(w, h);
        f.hud.update().unwrap();
        assert_eq!(f.rect(content), expected);
    }
}

#[test]
fn removed_content_closes_its_layer_and_content_is_shown_once() {
    let mut f = fixture();
    let (layer, content, _) = f.dialog(1);
    assert!(f.hud.open_dialog(content, None).is_err());
    f.hud.remove(content).unwrap();
    assert_eq!(f.hud.take_events(), [closed(layer, ClosedBy::App)]);
    assert!(f.hud.open_dialog(content, None).is_err());
    assert!(!f.key(KeyCode::Space));
    // Closed by the app, it can be opened again, as another layer.
    let (first, content, _) = f.dialog(1);
    f.hud.close_layer(first).unwrap();
    let second = f.hud.open_dialog(content, None).unwrap();
    f.hud.update().unwrap();
    assert_ne!(first, second);
    assert!(f.node_visible(content));
}
