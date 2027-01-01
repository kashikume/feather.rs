//! Tests of the keyboard focus: who has it, who gets a key, and where it is seen.

use anyhow::Result;
use feather::featherapp::PointerKind;
use winit::keyboard::KeyCode;

use crate::tests::{fixture, Fixture};
use crate::*;

impl Fixture {
    fn press(&mut self, key: KeyCode) -> bool {
        let taken = self.hud.key_pressed(key).unwrap();
        assert_eq!(self.hud.key_released(key).unwrap(), taken, "{key:?}");
        taken
    }

    fn with(&mut self, modifier: KeyCode, key: KeyCode) -> bool {
        assert!(!self.hud.key_pressed(modifier).unwrap());
        let taken = self.press(key);
        assert!(!self.hud.key_released(modifier).unwrap());
        taken
    }

    /// A column of `count` buttons, 100 × 50 each, as the root.
    fn column(&mut self, count: usize) -> Vec<WidgetId<Button>> {
        let mut column = Stack::column();
        let mut buttons = Vec::new();
        for _ in 0..count {
            let button = self.button().with_size(100.0, 50.0);
            let button = button.with_align(Align::Start, Align::Start);
            buttons.push(self.hud.add(button).unwrap());
            column.add(buttons[buttons.len() - 1]);
        }
        let column = self.hud.add(column).unwrap();
        self.hud.set_root(Some(column.into()));
        buttons
    }

    /// Gives the grid's items widgets, each with a button inside.
    fn fill(&mut self, grid: WidgetId<ScrollGrid>) {
        let (normal, hover) = (self.normal, self.hover);
        self.hud
            .fill(grid, |hud, _, used| {
                if let Some(used) = used {
                    return Ok(used);
                }
                let button = hud.add(Button::new().material(normal).hover_material(hover))?;
                Ok(hud.add(Stack::column().with_weight(button, 1.0))?.into())
            })
            .unwrap();
    }

    /// The button inside of `item`, which has to have a widget.
    fn inside(&self, grid: WidgetId<ScrollGrid>, item: usize) -> WidgetId {
        let widget = self.hud.get(grid).unwrap().widget_of(item).unwrap();
        self.hud.widget(widget).unwrap().children()[0]
    }

    /// Where the frame is, if it is seen.
    fn ring(&self) -> Option<(f32, f32)> {
        let scene = self.hud.scene();
        let node = scene
            .get_node(scene.find_node("UI focus ring").unwrap())
            .unwrap();
        let at = node.get_transform().w;
        node.is_visible().then_some((at.x, -at.y))
    }
}

fn clicked(widget: impl Into<WidgetId>) -> UiEvent {
    UiEvent::Clicked {
        widget: widget.into(),
    }
}

#[test]
fn tab_goes_round_what_is_shown_and_enabled() {
    let mut f = fixture();
    let b = f.column(5);
    f.hud.set_button_enabled(b[1], false).unwrap();
    let hidden = f.hud.get_mut(b[3]).unwrap();
    hidden.base_mut().set_visibility(Visibility::Invisible);

    assert_eq!(f.hud.focus(), None);
    for expected in [b[0], b[2], b[4], b[0]] {
        assert!(f.press(KeyCode::Tab));
        assert_eq!(f.hud.focus(), Some(expected.into()));
    }
    for expected in [b[4], b[2]] {
        assert!(f.with(KeyCode::ShiftLeft, KeyCode::Tab));
        assert_eq!(f.hud.focus(), Some(expected.into()));
    }
    // Held down it goes on.
    f.hud.key_pressed(KeyCode::Tab).unwrap();
    assert!(f.hud.key_repeated(KeyCode::Tab).unwrap());
    assert_eq!(f.hud.focus(), Some(b[0].into()));
    f.hud.key_released(KeyCode::Tab).unwrap();
    // From nowhere backwards: the last one.
    f.hud.clear_focus().unwrap();
    f.with(KeyCode::ShiftRight, KeyCode::Tab);
    assert_eq!(f.hud.focus(), Some(b[4].into()));
    assert!(!f.with(KeyCode::ControlLeft, KeyCode::Tab));
}

#[test]
fn with_nothing_to_focus_every_key_is_the_apps() {
    let mut f = fixture();
    let b = f.column(1);
    f.hud.set_button_enabled(b[0], false).unwrap();
    for key in [KeyCode::Tab, KeyCode::Escape, KeyCode::Space] {
        assert!(!f.press(key), "{key:?}");
    }
}

#[test]
fn enter_and_space_click_the_focused_button_once() {
    let mut f = fixture();
    let b = f.column(2);
    assert!(!f.press(KeyCode::Space));
    f.hud.set_focus(b[1]).unwrap();
    for key in [KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Space] {
        assert!(f.hud.key_pressed(key).unwrap());
        assert!(f.hud.key_repeated(key).unwrap());
        assert!(f.hud.key_released(key).unwrap());
        assert_eq!(f.hud.take_events(), [clicked(b[1])], "{key:?}");
    }
    for modifier in [KeyCode::ControlLeft, KeyCode::AltLeft, KeyCode::AltRight] {
        assert!(!f.with(modifier, KeyCode::Enter), "{modifier:?}");
    }
    // Shortcuts.
    use KeyCode::*;
    for key in [ArrowUp, ArrowDown, ArrowLeft, ArrowRight, KeyA, F1] {
        assert!(!f.press(key), "{key:?}");
    }
    assert_eq!(f.hud.focus(), Some(b[1].into()));
    assert!(f.hud.take_events().is_empty());

    assert!(f.press(KeyCode::Escape));
    assert_eq!(f.hud.focus(), None);
    assert!(!f.press(KeyCode::Escape));
}

#[test]
fn a_click_on_a_button_leaves_space_to_the_app() {
    for kind in [PointerKind::Mouse, PointerKind::Touch] {
        let mut f = fixture();
        let b = f.column(2);
        f.hud.set_pointer_kind(kind);
        f.hud.update().unwrap();
        f.click(10.0, 10.0);
        assert_eq!(f.hud.focus(), None);
        assert!(!f.press(KeyCode::Space));
        // Nor does one that had the focus keep it, or the other one.
        for &focused in &b {
            f.hud.set_focus(focused).unwrap();
            f.click(10.0, 10.0);
            assert_eq!(f.hud.focus(), None);
        }
        f.hud.set_focus(b[0]).unwrap();
        assert!(!f.click(700.0, 500.0));
        assert_eq!(f.hud.focus(), None);
    }
}

#[test]
fn who_took_the_press_has_the_key_until_it_is_let_go() {
    let mut f = fixture();
    let b = f.column(2);
    f.hud.set_focus(b[0]).unwrap();
    // The button's click takes the focus away: the held key isn't the app's then, nor another's.
    f.hud.key_pressed(KeyCode::Enter).unwrap();
    f.hud.clear_focus().unwrap();
    assert!(f.hud.key_repeated(KeyCode::Enter).unwrap());
    f.hud.set_focus(b[1]).unwrap();
    assert!(f.hud.key_repeated(KeyCode::Enter).unwrap());
    assert!(f.hud.key_released(KeyCode::Enter).unwrap());
    assert_eq!(f.hud.take_events(), [clicked(b[0])]);
    // The other way round.
    f.hud.clear_focus().unwrap();
    assert!(!f.hud.key_pressed(KeyCode::Space).unwrap());
    f.hud.set_focus(b[1]).unwrap();
    assert!(!f.hud.key_repeated(KeyCode::Space).unwrap());
    assert!(!f.hud.key_released(KeyCode::Space).unwrap());
    assert!(f.hud.take_events().is_empty());
}

#[test]
fn what_is_disabled_hidden_or_removed_loses_the_focus() {
    let mut f = fixture();
    let b = f.column(3);
    let root = f.hud.root().unwrap();
    f.hud.set_focus(b[0]).unwrap();
    f.hud.set_button_enabled(b[0], false).unwrap();
    assert_eq!(f.hud.focus(), None);
    f.hud.set_button_enabled(b[0], true).unwrap();
    assert_eq!(f.hud.focus(), None);

    f.hud.set_focus(b[0]).unwrap();
    f.hud.get_mut(b[0]).unwrap().set_enabled(false);
    assert!(!f.press(KeyCode::Space));
    assert!(!f.hud.set_focus(b[0]).unwrap());

    f.hud.set_focus(b[1]).unwrap();
    let hide = |f: &mut Fixture, visibility| {
        let root = WidgetId::<Stack>::new(root.index(), root.serial());
        let root = f.hud.get_mut(root).unwrap();
        root.base_mut().set_visibility(visibility);
        f.hud.update().unwrap();
    };
    // With what it is in.
    hide(&mut f, Visibility::Gone);
    assert_eq!(f.hud.focus(), None);
    hide(&mut f, Visibility::Automatic);
    assert_eq!(f.hud.focus(), None);

    f.hud.set_focus(b[2]).unwrap();
    f.hud.remove(b[2]).unwrap();
    assert_eq!(f.hud.focus(), None);
    assert!(!f.hud.set_focus(b[2]).unwrap());
    // A failed try leaves it where it is.
    f.hud.set_focus(b[1]).unwrap();
    assert!(!f.hud.set_focus(b[2]).unwrap());
    assert_eq!(f.hud.focus(), Some(b[1].into()));
}

#[test]
fn the_focus_is_scrolled_into_view_through_all_areas() {
    let mut f = fixture();
    let b = f.column(20);
    let inner = ScrollArea::vertical(f.hud.root().unwrap()).with_size(300.0, 200.0);
    let inner = f.hud.add(inner).unwrap();
    let spacer = f.hud.add(Spacer::new().with_size(10.0, 500.0)).unwrap();
    let outer = Stack::column().with(spacer).with(inner);
    let outer = f.hud.add(outer).unwrap();
    let outer = f.hud.add(ScrollArea::vertical(outer)).unwrap();
    f.hud.set_root(Some(outer.into()));

    f.hud.set_focus(b[9]).unwrap();
    // The inner one shows it at its bottom, the outer one the inner one's bottom.
    assert_eq!(f.rect(b[9]), Rect::from_size(0.0, 550.0, 100.0, 50.0));
    let position =
        |f: &Fixture, id: WidgetId<ScrollArea>| f.hud.get(id).unwrap().scroll().position().1;
    assert_eq!((position(&f, inner), position(&f, outer)), (300.0, 100.0));
    // The user's scrolling, so the app hears of it.
    let scrolled = f.hud.take_events();
    assert_eq!(scrolled.len(), 2, "{scrolled:?}");

    f.press(KeyCode::Tab);
    assert_eq!(position(&f, inner), 350.0);
    f.hud.take_events();
    // In view already: nothing moves.
    f.with(KeyCode::ShiftLeft, KeyCode::Tab);
    assert_eq!(position(&f, inner), 350.0);
    assert!(f.hud.take_events().is_empty());
}

#[test]
fn arrows_go_through_a_grid_also_where_there_are_no_widgets() {
    use KeyCode::*;
    let mut f = fixture();
    // Three in a row, six rows in view.
    let grid = f.hud.add(ScrollGrid::new(1000, 250.0, 100.0)).unwrap();
    f.hud.set_root(Some(grid.into()));
    f.hud.update().unwrap();
    f.fill(grid);
    let item = |f: &Fixture| f.hud.get(grid).unwrap().focused_item().unwrap();

    assert!(!f.press(ArrowDown));
    assert!(f.press(Tab));
    assert_eq!((f.hud.focus(), item(&f)), (Some(grid.into()), 0));
    for (key, expected) in [
        (ArrowRight, 1),
        (ArrowDown, 4),
        (ArrowLeft, 3),
        (ArrowUp, 0),
        (ArrowUp, 0),
        (ArrowLeft, 0),
    ] {
        assert!(f.press(key));
        assert_eq!(item(&f), expected, "{key:?}");
    }
    // Far beyond what has widgets, without one frame between.
    f.hud.key_pressed(ArrowDown).unwrap();
    for _ in 1..50 {
        assert!(f.hud.key_repeated(ArrowDown).unwrap());
    }
    f.hud.key_released(ArrowDown).unwrap();
    assert_eq!(item(&f), 150);
    assert_eq!(f.hud.get(grid).unwrap().widget_of(150), None);
    assert!(f.hud.get(grid).unwrap().items_in_view().contains(&150));
    f.hud.take_events();
    assert!(f.press(Enter));
    let widget = grid.into();
    let activated = UiEvent::ItemActivated { widget, item: 150 };
    assert_eq!(f.hud.take_events(), [activated]);
    // Space is play / pause there too.
    assert!(!f.press(Space));
    assert!(!f.with(ControlLeft, ArrowLeft));

    // The last row has one item.
    f.hud.get_mut(grid).unwrap().set_focused_item(998);
    f.press(ArrowDown);
    assert_eq!(item(&f), 999);
    for key in [ArrowDown, ArrowRight] {
        assert!(f.press(key));
        assert_eq!(item(&f), 999);
    }
}

#[test]
fn in_a_list_left_and_right_stay_shortcuts() {
    let mut f = fixture();
    let list = f.hud.add(ScrollGrid::rows(10, 50.0)).unwrap();
    f.hud.set_root(Some(list.into()));
    f.hud.set_focus(list).unwrap();
    assert!(f.press(KeyCode::ArrowDown));
    assert!(!f.press(KeyCode::ArrowRight));
    assert!(!f.press(KeyCode::ArrowLeft));
}

#[test]
fn tab_goes_into_the_current_item_and_past_the_grid() {
    let mut f = fixture();
    let grid = f.hud.add(ScrollGrid::rows(100, 100.0)).unwrap();
    let after = f.button().with_size(100.0, 50.0);
    let after = f.hud.add(after).unwrap();
    let root = Stack::column().with_weight(grid, 1.0).with(after);
    let root = f.hud.add(root).unwrap();
    f.hud.set_root(Some(root.into()));
    f.hud.update().unwrap();
    f.fill(grid);

    f.press(KeyCode::Tab);
    f.press(KeyCode::ArrowDown);
    f.press(KeyCode::ArrowDown);
    f.press(KeyCode::Tab);
    assert_eq!(f.hud.focus(), Some(f.inside(grid, 2)));
    f.press(KeyCode::Tab);
    assert_eq!(f.hud.focus(), Some(after.into()));
    f.with(KeyCode::ShiftLeft, KeyCode::Tab);
    assert_eq!(f.hud.focus(), Some(f.inside(grid, 2)));
    // The app gives it to a widget of another item: that item is the current one.
    let inside = f.inside(grid, 4);
    f.hud.set_focus(inside).unwrap();
    f.with(KeyCode::ShiftLeft, KeyCode::Tab);
    assert_eq!(f.hud.focus(), Some(grid.into()));
    assert_eq!(f.hud.get(grid).unwrap().focused_item(), Some(4));

    // Scrolled away, its widget may be used for another item: the focus doesn't go there with it.
    f.hud.set_focus(inside).unwrap();
    f.hud.get_mut(grid).unwrap().show_item(90);
    f.hud.update().unwrap();
    f.fill(grid);
    assert_eq!(f.hud.focus(), None);
}

#[test]
fn the_current_item_follows_changes_of_the_grid() {
    let mut f = fixture();
    let list = f.hud.add(ScrollGrid::rows(20, 50.0)).unwrap();
    f.hud.set_root(Some(list.into()));
    f.hud.set_focus(list).unwrap();
    type Change = fn(&mut ScrollGrid);
    let changes: [(Change, Option<usize>); 7] = [
        (|g| g.set_focused_item(5), Some(5)),
        (|g| g.insert_items(5, 2), Some(7)),
        (|g| g.insert_items(8, 1), Some(7)),
        (|g| g.remove_items(0..3), Some(4)),
        // It goes itself: the one after it; or the last one.
        (|g| g.remove_items(3..6), Some(3)),
        (|g| g.remove_items(2..17), Some(1)),
        (|g| g.reset(30), Some(0)),
    ];
    for (k, (change, expected)) in changes.into_iter().enumerate() {
        change(f.hud.get_mut(list).unwrap());
        f.hud.update().unwrap();
        assert_eq!(f.hud.get(list).unwrap().focused_item(), expected, "{k}");
    }
    assert_eq!(f.hud.focus(), Some(list.into()));
    f.hud.get_mut(list).unwrap().reset(0);
    f.hud.update().unwrap();
    assert_eq!(f.hud.focus(), None);
    assert!(!f.press(KeyCode::Tab));
}

#[test]
fn the_wheel_leaves_the_current_item_and_tab_begins_in_view() {
    let mut f = fixture();
    let list = f.hud.add(ScrollGrid::rows(100, 50.0)).unwrap();
    f.hud.set_root(Some(list.into()));
    f.hud.update().unwrap();
    f.hud.mouse_wheel(0.0, -2.0, 10.0, 10.0).unwrap();
    f.press(KeyCode::Tab);
    // 120 units down, item 2 is cut.
    let item = |f: &Fixture| f.hud.get(list).unwrap().focused_item();
    assert_eq!(item(&f), Some(3));
    f.hud.mouse_wheel(0.0, -20.0, 10.0, 10.0).unwrap();
    f.hud.update().unwrap();
    assert_eq!(item(&f), Some(3));
    f.press(KeyCode::ArrowDown);
    assert!(f.hud.get(list).unwrap().items_in_view().contains(&4));
}

/// A widget of an app's own.
struct Dial {
    base: WidgetBase,
    value: i32,
}

impl Widget for Dial {
    fn base(&self) -> &WidgetBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut WidgetBase {
        &mut self.base
    }

    fn takes_focus(&self) -> bool {
        true
    }

    fn key_pressed(&mut self, input: &KeyInput, _cx: &mut EventContext) -> Result<bool> {
        let up = input.key == KeyCode::ArrowUp;
        self.value += up as i32;
        Ok(up)
    }
}

#[test]
fn the_frame_is_the_same_for_all_widgets_also_an_apps_own() {
    let mut f = fixture();
    let b = f.column(1);
    let dial = Dial {
        base: WidgetBase::new(),
        value: 0,
    };
    let dial = f.hud.add(dial.with_size(40.0, 60.0)).unwrap();
    let grid = f.hud.add(ScrollGrid::rows(100, 100.0)).unwrap();
    let root = Stack::column().with(b[0]).with(dial).with_weight(grid, 1.0);
    let root = f.hud.add(root).unwrap();
    f.hud.set_root(Some(root.into()));
    f.hud.set_focus_ring(f.hover, 2.0).unwrap();
    f.hud.update().unwrap();
    assert_eq!(f.ring(), None);

    for expected in [(0.0, 0.0), (0.0, 50.0), (0.0, 110.0)] {
        f.press(KeyCode::Tab);
        f.hud.update().unwrap();
        assert_eq!(f.ring(), Some(expected));
    }
    f.press(KeyCode::ArrowDown);
    f.hud.update().unwrap();
    assert_eq!(f.ring(), Some((0.0, 210.0)));
    f.press(KeyCode::Escape);
    // A frame has to be drawn without it.
    assert!(f.hud.needs_frame());
    f.hud.update().unwrap();
    assert_eq!(f.ring(), None);

    f.hud.set_focus(dial).unwrap();
    assert!(f.hud.key_pressed(KeyCode::ArrowUp).unwrap());
    assert!(f.hud.key_repeated(KeyCode::ArrowUp).unwrap());
    assert_eq!(f.hud.get(dial).unwrap().value, 2);
    assert!(!f.press(KeyCode::ArrowDown));
}

#[test]
fn tab_reads_a_layout_from_the_top_down() {
    use Slot::*;
    let mut f = fixture();
    let b: Vec<_> = (0..5)
        .map(|_| f.hud.add(f.button().with_size(50.0, 50.0)).unwrap())
        .collect();
    let mut root = LayoutNswe::new();
    for (slot, &button) in [North, West, Center, East, South].into_iter().zip(&b) {
        root.set(slot, Some(button.into()));
    }
    let root = f.hud.add(root).unwrap();
    f.hud.set_root(Some(root.into()));
    for button in b {
        f.press(KeyCode::Tab);
        assert_eq!(f.hud.focus(), Some(button.into()));
    }
}
