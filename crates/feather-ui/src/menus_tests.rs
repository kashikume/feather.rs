//! Tests of menus: popups, the panel and the bar, by mouse, by finger and by keyboard, and changes while
//! one is open.

use feather::featherapp::PointerKind;
use feather::text::TextBuilder;
use winit::keyboard::KeyCode;

use crate::menu::MenuList;
use crate::tests::{fixture, Fixture};
use crate::*;

const FIRST: usize = 1;
const OFF: usize = 2;
const SUB: usize = 3;
const LAST: usize = 4;
const DEEP: usize = 31;
const DEEP_SUB: usize = 32;
const DEEPEST: usize = 321;
const LONG: usize = 5;
/// The rows of the long submenu are `SONG..SONG + SONGS`.
const SONG: usize = 1000;
const SONGS: usize = 120;
const ROW: f32 = 20.0;
const PAD: f32 = 5.0;

fn row(id: usize) -> MenuRow {
    MenuRow::new(id, "AAAA")
}

/// First, one that is disabled, a separator, one with two levels of submenus, the last, and a long
/// submenu with a checked row.
fn menu() -> Menu {
    let deepest = Menu::new().row(row(DEEPEST));
    let sub = Menu::new()
        .row(row(DEEP))
        .submenu(row(DEEP_SUB), deepest)
        .row(row(33));
    let songs = (0..SONGS).fold(Menu::new(), |m, i| {
        m.row(row(SONG + i).checked(i == SONGS / 2))
    });
    Menu::new()
        .row(row(FIRST))
        .row(row(OFF).enabled(false))
        .separator()
        .submenu(row(SUB), sub)
        .row(row(LAST).shortcut("A A"))
        .submenu(row(LONG), songs)
}

struct Shown {
    f: Fixture,
    menu: MenuId,
    look: MenuLook,
    time: f32,
}

impl Shown {
    fn new() -> Self {
        Self::with(menu())
    }

    fn with(menu: Menu) -> Self {
        let mut f = fixture();
        f.hud.set_pointer_kind(PointerKind::Mouse);
        let menu = f.hud.add_menu(menu);
        let font = TextBuilder::new(f.font).height(16.0);
        let look = MenuLook::new(font.clone(), f.text)
            .check(font.clone(), f.text, "A")
            .arrows(font, f.text, "A", "A")
            .background(f.normal)
            .lit_material(f.hover)
            .separator(f.pressed, 10.0, 1.0)
            .row_height(ROW)
            .padding(10.0, PAD)
            .scrollbar(f.normal, f.pressed, 16.0);
        Self {
            f,
            menu,
            look,
            time: 0.0,
        }
    }

    fn open(&mut self, x: f32, y: f32) -> LayerId {
        let place = PopupPlace::At(x, y);
        self.f.hud.open_menu(self.menu, &self.look, place).unwrap()
    }

    fn panel(&mut self, side: MenuSide) -> LayerId {
        let hud = &mut self.f.hud;
        hud.open_menu_panel(self.menu, &self.look, side).unwrap()
    }

    /// The open levels; for a panel the one it shows.
    fn levels(&mut self) -> Vec<WidgetId<MenuList>> {
        self.f.hud.update().unwrap();
        let hud = &self.f.hud;
        let ids = hud.roots().into_iter();
        let ids = ids.map(|id| WidgetId::<MenuList>::new(id.index(), id.serial()));
        ids.filter(|&id| hud.get(id).is_some()).collect()
    }

    fn top(&mut self) -> &MenuList {
        let top = *self.levels().last().expect("a menu is open");
        self.f.hud.get(top).unwrap()
    }

    fn lit(&mut self) -> Option<usize> {
        self.top().current
    }

    /// The middle of a row, of any level.
    fn at(&mut self, row: usize) -> (f32, f32) {
        let levels = self.levels();
        let hud = &self.f.hud;
        let mut rects = levels.iter().filter_map(|&l| hud.get(l)?.row_rect(row));
        let rect = rects.next().expect("the row is in view");
        (
            (rect.left + rect.right) / 2.0,
            (rect.top + rect.bottom) / 2.0,
        )
    }

    fn click(&mut self, row: usize) {
        let (x, y) = self.at(row);
        assert!(self.f.hud.mouse_down(x, y).unwrap());
        assert!(self.f.hud.mouse_up(x, y).unwrap());
    }

    fn hover(&mut self, row: usize) {
        let (x, y) = self.at(row);
        self.f.hud.mouse_move(x, y).unwrap();
    }

    fn wait(&mut self, seconds: f32) {
        self.f.hud.advance(self.time).unwrap();
        self.time += seconds;
        self.f.hud.advance(self.time).unwrap();
    }

    fn key(&mut self, key: KeyCode) -> bool {
        let taken = self.f.hud.key_pressed(key).unwrap();
        self.f.hud.key_released(key).unwrap();
        taken
    }

    fn keys(&mut self, keys: &[KeyCode]) {
        for &key in keys {
            assert!(self.key(key), "{key:?}");
        }
    }

    fn chosen(&self, row: usize) -> UiEvent {
        let menu = self.menu;
        UiEvent::MenuChosen { menu, row }
    }

    fn events(&mut self) -> Vec<UiEvent> {
        self.f.hud.take_events()
    }

    /// A bar at the top, its titles from a menu, over something else.
    fn bar(&mut self) -> WidgetId<MenuBar> {
        let bar = self.f.hud.add_menu_bar(self.menu, &self.look).unwrap();
        let under = self.f.hud.add(Spacer::new()).unwrap();
        let root = LayoutNswe::new()
            .with(Slot::North, bar)
            .with(Slot::Center, under);
        let root = self.f.hud.add(root).unwrap();
        self.f.hud.set_root(Some(root.into()));
        self.f.hud.update().unwrap();
        bar
    }

    fn title(&self, bar: WidgetId<MenuBar>, id: usize) -> (f32, f32) {
        let rect = self.f.hud.get(bar).unwrap().title_rect(id).unwrap();
        (
            (rect.left + rect.right) / 2.0,
            (rect.top + rect.bottom) / 2.0,
        )
    }

    fn open_title(&self, bar: WidgetId<MenuBar>) -> Option<usize> {
        self.f.hud.get(bar).unwrap().open
    }
}

fn closed(layer: LayerId, by: ClosedBy) -> UiEvent {
    UiEvent::LayerClosed { layer, by }
}

use KeyCode::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp, End, Enter, Escape, Home};

#[test]
fn a_click_on_a_row_closes_the_menu_then_tells() {
    let mut s = Shown::new();
    let layer = s.open(100.0, 100.0);
    s.click(FIRST);
    let chosen = s.chosen(FIRST);
    assert_eq!(s.events(), [closed(layer, ClosedBy::User), chosen]);
    assert!(s.levels().is_empty());
    assert_eq!(s.f.hud.open_menu_id(), None);
    // Its widgets are gone too.
    assert!(s.f.hud.top_layer().is_none());
}

#[test]
fn a_menu_is_as_large_as_its_rows() {
    let mut s = Shown::new();
    s.open(100.0, 50.0);
    let rect = s.top().base().rect();
    // Padding, text, twice the gap, shortcut, gap, arrow.
    let width = 20.0 + 32.0 + 20.0 + 20.0 + 10.0 + 8.0;
    assert_eq!(rect, Rect::from_size(100.0, 50.0, width, 120.0));

    s.look = s.look.clone().width(200.0, 300.0);
    s.open(100.0, 50.0);
    assert_eq!(s.top().base().rect().width(), 200.0);
    s.look = s.look.clone().width(0.0, 60.0);
    s.open(100.0, 50.0);
    assert_eq!(s.top().base().rect().width(), 60.0);
}

#[test]
fn disabled_rows_and_separators_do_nothing() {
    let mut s = Shown::new();
    s.open(100.0, 100.0);
    s.click(OFF);
    let (x, y) = s.at(OFF);
    s.f.click(x, y + ROW / 2.0 + 5.0);
    assert_eq!(s.levels().len(), 1);
    assert_eq!(s.events(), []);
    s.hover(OFF);
    assert_eq!(s.lit(), None);
    s.hover(LAST);
    assert_eq!(s.lit(), Some(LAST));
}

#[test]
fn a_press_taken_back_chooses_nothing() {
    let mut s = Shown::new();
    s.open(100.0, 100.0);
    let (from, to) = (s.at(FIRST), s.at(LAST));
    s.f.hud.mouse_down(from.0, from.1).unwrap();
    s.f.hud.mouse_move(to.0, to.1).unwrap();
    s.f.hud.mouse_up(to.0, to.1).unwrap();
    assert_eq!(s.events(), []);
    assert_eq!(s.levels().len(), 1);
}

#[test]
fn a_submenu_opens_beside_its_row_by_click_and_stays() {
    let mut s = Shown::new();
    s.open(100.0, 100.0);
    s.click(SUB);
    let levels = s.levels();
    assert_eq!(levels.len(), 2);
    let (parent, sub) = (s.f.rect(levels[0]), s.f.rect(levels[1]));
    assert_eq!(sub.left, parent.right);
    // The first row is beside the one that opened it.
    assert_eq!(s.at(DEEP).1, s.at(SUB).1);
    // Another click on it changes nothing; one on another row closes it, and counts.
    s.click(SUB);
    assert_eq!(s.levels(), levels);
    s.click(DEEP_SUB);
    assert_eq!(s.levels().len(), 3);
    s.click(DEEPEST);
    assert_eq!(s.events().last(), Some(&s.chosen(DEEPEST)));

    s.open(100.0, 100.0);
    s.click(SUB);
    s.click(LAST);
    assert_eq!(s.events().last(), Some(&s.chosen(LAST)));
}

#[test]
fn a_submenu_goes_to_the_left_where_there_is_no_room() {
    let mut s = Shown::new();
    s.open(680.0, 100.0);
    s.click(SUB);
    let levels = s.levels();
    assert_eq!(s.f.rect(levels[1]).right, s.f.rect(levels[0]).left);
}

#[test]
fn hovering_opens_a_submenu_after_a_moment() {
    let mut s = Shown::new();
    s.open(100.0, 100.0);
    s.f.hud.update().unwrap();
    assert!(!s.f.hud.needs_frame());
    s.hover(SUB);
    assert!(s.f.hud.needs_frame());
    s.wait(0.1);
    assert_eq!(s.levels().len(), 1);
    s.wait(0.2);
    assert_eq!(s.levels().len(), 2);
    assert!(!s.f.hud.needs_frame());

    // On the way to it another row is crossed: it stays.
    s.hover(LAST);
    s.wait(0.1);
    s.hover(33);
    s.wait(1.0);
    assert_eq!(s.levels().len(), 2);
    // Staying on another row closes it.
    s.hover(FIRST);
    s.wait(0.3);
    assert_eq!(s.levels().len(), 1);
    assert_eq!(s.lit(), Some(FIRST));
    assert!(!s.f.hud.needs_frame());
    // Leaving the window ends the waiting.
    s.hover(SUB);
    s.f.hud.mouse_left().unwrap();
    s.wait(1.0);
    assert_eq!(s.levels().len(), 1);
    assert_eq!(s.events(), []);
}

#[test]
fn a_finger_opens_submenus_by_tap_only() {
    let mut s = Shown::new();
    s.f.hud.set_pointer_kind(PointerKind::Touch);
    s.open(100.0, 100.0);
    s.hover(SUB);
    s.wait(1.0);
    assert_eq!(s.levels().len(), 1);
    s.click(SUB);
    assert_eq!(s.levels().len(), 2);
    s.click(DEEP);
    assert_eq!(s.events().last(), Some(&s.chosen(DEEP)));
}

#[test]
fn the_keyboard_goes_through_the_rows() {
    let mut s = Shown::new();
    s.open(100.0, 100.0);
    assert_eq!(s.lit(), None);
    s.keys(&[ArrowDown]);
    assert_eq!(s.lit(), Some(FIRST));
    s.keys(&[ArrowUp]);
    assert_eq!(s.lit(), Some(FIRST));
    s.keys(&[ArrowDown]);
    assert_eq!(s.lit(), Some(SUB));
    s.keys(&[End]);
    assert_eq!(s.lit(), Some(LONG));
    s.keys(&[ArrowDown, ArrowUp]);
    assert_eq!(s.lit(), Some(LAST));
    s.keys(&[Home]);
    assert_eq!(s.lit(), Some(FIRST));
    // Right has nothing to open and Left no level to go back to, but both are the menu's.
    s.keys(&[ArrowRight, ArrowLeft]);
    assert_eq!(s.levels().len(), 1);
    // Others are shortcuts.
    assert!(!s.key(KeyCode::Space));
    assert!(!s.key(KeyCode::KeyA));
    s.keys(&[Enter]);
    assert_eq!(s.events().last(), Some(&s.chosen(FIRST)));
    assert!(!s.key(Enter));
}

#[test]
fn the_keyboard_begins_at_the_checked_row_of_choices_only() {
    let choices = Menu::new()
        .row(row(1).checked(false))
        .row(row(2).checked(true));
    for (menu, begins) in [(choices.clone(), 2), (choices.row(row(3)), 1)] {
        let mut s = Shown::with(menu);
        s.open(100.0, 100.0);
        s.keys(&[ArrowDown]);
        assert_eq!(s.lit(), Some(begins));
    }
}

#[test]
fn the_keyboard_goes_into_submenus_and_back() {
    let mut s = Shown::new();
    let layer = s.open(100.0, 100.0);
    s.keys(&[ArrowDown, ArrowDown, ArrowRight]);
    assert_eq!((s.levels().len(), s.lit()), (2, Some(DEEP)));
    s.keys(&[ArrowDown, Enter]);
    assert_eq!((s.levels().len(), s.lit()), (3, Some(DEEPEST)));
    s.keys(&[Escape]);
    assert_eq!((s.levels().len(), s.lit()), (2, Some(DEEP_SUB)));
    s.keys(&[ArrowLeft]);
    assert_eq!((s.levels().len(), s.lit()), (1, Some(SUB)));
    s.keys(&[ArrowUp]);
    assert_eq!(s.lit(), Some(FIRST));
    assert_eq!(s.events(), []);
    s.keys(&[Escape]);
    assert_eq!(s.events(), [closed(layer, ClosedBy::User)]);
    assert!(!s.key(Escape));
}

#[test]
fn a_held_enter_chooses_once() {
    let mut s = Shown::new();
    s.open(100.0, 100.0);
    s.keys(&[ArrowDown, ArrowDown]);
    assert!(s.f.hud.key_pressed(Enter).unwrap());
    for _ in 0..3 {
        assert!(s.f.hud.key_repeated(Enter).unwrap());
    }
    assert!(s.f.hud.key_released(Enter).unwrap());
    assert_eq!(s.levels().len(), 2);
    assert_eq!(s.events(), []);
}

#[test]
fn a_pointer_that_stands_still_leaves_the_row_to_the_keys() {
    let mut s = Shown::new();
    s.open(100.0, 100.0);
    s.hover(SUB);
    s.keys(&[ArrowDown]);
    assert_eq!(s.lit(), Some(LAST));
    s.wait(1.0);
    assert_eq!((s.levels().len(), s.lit()), (1, Some(LAST)));
    // The same place once more isn't a move.
    s.hover(SUB);
    assert_eq!(s.lit(), Some(LAST));
    s.hover(FIRST);
    assert_eq!(s.lit(), Some(FIRST));

    // The first move over one opened by key counts.
    let mut s = Shown::with(titles());
    let bar = s.bar();
    s.f.hud.open_bar_menu(bar).unwrap();
    s.hover(11);
    assert_eq!(s.lit(), Some(11));
}

#[test]
fn back_goes_one_level_up() {
    let mut s = Shown::new();
    let layer = s.open(100.0, 100.0);
    s.click(SUB);
    assert!(s.f.hud.close_top().unwrap());
    assert_eq!(s.levels().len(), 1);
    assert!(s.f.hud.close_top().unwrap());
    assert!(!s.f.hud.close_top().unwrap());
    assert_eq!(s.events(), [closed(layer, ClosedBy::User)]);

    let layer = s.panel(MenuSide::Left);
    s.click(SUB);
    s.click(DEEP_SUB);
    for row in [DEEP_SUB, SUB] {
        assert!(s.f.hud.close_top().unwrap());
        s.at(row);
    }
    assert!(s.f.hud.is_layer_open(layer));
    assert!(s.f.hud.close_top().unwrap());
    assert!(!s.f.hud.is_layer_open(layer));
}

#[test]
fn a_click_outside_closes_all_levels() {
    let mut s = Shown::new();
    let layer = s.open(100.0, 100.0);
    s.click(SUB);
    assert!(s.f.click(700.0, 500.0));
    assert!(s.levels().is_empty());
    assert_eq!(s.events(), [closed(layer, ClosedBy::User)]);
}

#[test]
fn the_focus_comes_back_before_the_app_hears() {
    let mut s = Shown::new();
    let button = s.f.button().with_size(100.0, 50.0);
    let button = s.f.hud.add(button).unwrap();
    s.f.hud.set_root(Some(button.into()));
    s.f.hud.set_focus(button).unwrap();
    s.open(100.0, 100.0);
    assert_ne!(s.f.hud.focus(), Some(button.into()));
    s.keys(&[ArrowDown, ArrowDown, ArrowRight, Enter]);
    assert_eq!(s.events().last(), Some(&s.chosen(DEEP)));
    assert_eq!(s.f.hud.focus(), Some(button.into()));
}

#[test]
fn a_long_menu_scrolls_and_opens_at_the_checked_row() {
    let mut s = Shown::new();
    s.f.hud
        .set_layer_area(Some(Rect::new(0.0, 100.0, 800.0, 500.0)));
    s.open(100.0, 150.0);
    s.click(LONG);
    let rect = s.top().base().rect();
    assert_eq!((rect.top, rect.bottom), (100.0, 500.0));
    // In the middle of it.
    assert_eq!(s.at(SONG + SONGS / 2).1, 300.0);
    // Only the rows in view have nodes.
    assert!(s.f.hud.scene().nodes.iter().count() < 300);

    s.keys(&[ArrowDown]);
    assert_eq!(s.lit(), Some(SONG + SONGS / 2));
    s.keys(&[End]);
    let last = SONG + SONGS - 1;
    assert!(s.at(last).1 + ROW / 2.0 <= 500.0 - PAD + 0.01);
    s.keys(&[Home]);
    assert!(s.at(SONG).1 - ROW / 2.0 >= 100.0 + PAD - 0.01);
    let (x, y) = s.at(SONG);
    s.f.hud.mouse_wheel(0.0, -1.0, x, y).unwrap();
    assert_eq!(s.at(SONG + 2).1, y);
    s.click(SONG + 2);
    // The app isn't told that something it doesn't know has scrolled.
    let chosen = s.chosen(SONG + 2);
    let events = s.events();
    assert_eq!(events.len(), 2);
    assert_eq!(events[1], chosen);
}

#[test]
fn a_finger_scrolls_a_long_menu_without_choosing() {
    let mut s = Shown::new();
    s.f.hud.set_pointer_kind(PointerKind::Touch);
    s.panel(MenuSide::Left);
    s.click(LONG);
    let before = s.at(SONG + SONGS / 2).1;
    let (x, y) = s.at(SONG + SONGS / 2);
    s.f.hud.mouse_down(x, y).unwrap();
    assert_eq!(s.lit(), Some(SONG + SONGS / 2));
    s.f.hud.mouse_move(x, y - 50.0).unwrap();
    s.f.hud.mouse_move(x, y - 112.0).unwrap();
    assert_eq!(s.lit(), None);
    s.f.hud.mouse_up(x, y - 112.0).unwrap();
    assert_eq!(s.at(SONG + SONGS / 2).1, before - 100.0);
    assert_eq!(s.events(), []);
}

#[test]
fn a_submenu_closes_when_its_row_is_scrolled_away() {
    let rows = (0..60).fold(Menu::new(), |m, i| m.row(row(100 + i)));
    let rows = Menu::new()
        .submenu(row(SUB), Menu::new().row(row(DEEP)))
        .submenu(row(LONG), rows);
    let mut all = rows;
    for i in 0..60 {
        all.add(row(200 + i));
    }
    let mut s = Shown::with(all);
    s.open(100.0, 0.0);
    s.click(SUB);
    assert_eq!(s.levels().len(), 2);
    let (x, y) = s.at(LONG);
    s.f.hud.mouse_wheel(0.0, -5.0, x, y).unwrap();
    assert_eq!(s.levels().len(), 1);
}

#[test]
fn changes_are_seen_while_it_is_open() {
    let mut s = Shown::new();
    let (menu, _) = (s.menu, s.open(100.0, 100.0));
    s.click(SUB);
    s.keys(&[ArrowDown]);
    s.f.hud.set_menu_enabled(menu, DEEP, false);
    assert_eq!(s.lit(), None);
    s.click(DEEP);
    assert_eq!(s.events(), []);
    s.keys(&[ArrowDown]);
    assert_eq!(s.lit(), Some(DEEP_SUB));

    let width = s.top().base().rect().width();
    s.f.hud.set_menu_text(menu, 33, "AAAAAAAA");
    assert_eq!(s.top().base().rect().width(), width + 32.0);
    // The first mark makes room for all.
    s.f.hud.set_menu_checked(menu, 33, true);
    assert_eq!(s.top().base().rect().width(), width + 32.0 + 18.0);
    s.f.hud.update().unwrap();
    s.f.hud.set_menu_checked(menu, 33, true);
    s.f.hud.set_menu_text(menu, 33, "AAAAAAAA");
    s.f.hud.set_menu_enabled(menu, 33, true);
    assert!(!s.f.hud.needs_frame());

    // What a submenu belongs to goes, or can't be opened any more.
    s.f.hud.set_menu_enabled(menu, SUB, false);
    assert_eq!(s.levels().len(), 1);
    assert_eq!(s.events(), []);
    s.f.hud.menu_mut(menu).unwrap().clear();
    assert_eq!(s.levels().len(), 1);
    s.f.hud.remove_menu(menu);
    assert!(s.levels().is_empty());
    let place = PopupPlace::At(0.0, 0.0);
    assert!(s.f.hud.open_menu(menu, &s.look, place).is_err());
}

#[test]
fn a_panel_is_at_the_edge_as_high_as_the_area() {
    let mut s = Shown::new();
    s.look = s.look.clone().width(200.0, 200.0);
    s.f.hud
        .set_layer_area(Some(Rect::new(30.0, 40.0, 780.0, 560.0)));
    s.panel(MenuSide::Left);
    assert_eq!(s.top().base().rect(), Rect::new(0.0, 40.0, 230.0, 560.0));
    // The rows are clear of what the area leaves free.
    assert_eq!(s.at(FIRST), (130.0, 40.0 + PAD + ROW / 2.0));
    s.panel(MenuSide::Right);
    assert_eq!(s.top().base().rect(), Rect::new(580.0, 40.0, 800.0, 560.0));
    assert_eq!(s.at(FIRST).0, 680.0);
}

#[test]
fn a_panels_submenu_takes_the_place_of_its_rows() {
    let mut s = Shown::new();
    s.f.hud.set_pointer_kind(PointerKind::Touch);
    s.f.hud
        .set_layer_area(Some(Rect::new(0.0, 0.0, 800.0, 80.0)));
    let layer = s.panel(MenuSide::Left);
    s.f.hud.mouse_wheel(0.0, -1.0, 20.0, 20.0).unwrap();
    let place = s.at(SUB);
    s.click(SUB);
    assert_eq!(s.levels().len(), 1);
    // Under the row that goes back.
    assert_eq!(s.at(DEEP).1, PAD + ROW + PAD + ROW / 2.0);
    // That one scrolls the rows, not itself, and is where it was.
    s.f.hud.mouse_wheel(0.0, -1.0, 20.0, 60.0).unwrap();
    s.f.click(20.0, PAD + ROW / 2.0);
    assert_eq!(s.at(SUB), place);
    s.click(SUB);
    s.click(DEEP);
    let chosen = s.chosen(DEEP);
    assert_eq!(s.events(), [closed(layer, ClosedBy::User), chosen]);
}

#[test]
fn a_panel_goes_back_by_key_and_when_a_submenu_goes() {
    let mut s = Shown::new();
    s.panel(MenuSide::Left);
    s.keys(&[ArrowDown, ArrowDown, Enter, ArrowDown, ArrowRight]);
    assert_eq!(s.lit(), Some(DEEPEST));
    s.keys(&[ArrowLeft]);
    assert_eq!(s.lit(), Some(DEEP_SUB));
    s.keys(&[ArrowRight]);
    s.f.hud.set_menu_enabled(s.menu, SUB, false);
    s.at(FIRST);
    assert_eq!(s.levels().len(), 1);
    s.keys(&[Escape]);
    assert!(s.levels().is_empty());
}

/// A menu of titles: two with a menu, one disabled between them, and one that is chosen itself.
fn titles() -> Menu {
    let menu = |id: usize| {
        Menu::new()
            .row(row(id))
            .submenu(row(id + 1), Menu::new().row(row(id + 2)))
    };
    Menu::new()
        .submenu(row(1), menu(10))
        .submenu(row(2).enabled(false), menu(20))
        .submenu(row(3), menu(30))
        .row(row(4))
}

#[test]
fn a_bar_opens_menus_by_click_and_hover() {
    let mut s = Shown::with(titles());
    let bar = s.bar();
    let [one, off, three, four] = [1, 2, 3, 4].map(|id| s.title(bar, id));
    assert!(s.f.click(one.0, one.1));
    assert_eq!(s.open_title(bar), Some(1));
    // Below its title.
    let rect = s.top().base().rect();
    assert_eq!((rect.left, rect.top), (0.0, ROW));
    for (x, y) in [off, four] {
        s.f.hud.mouse_move(x, y).unwrap();
        assert_eq!(s.open_title(bar), Some(1));
    }
    s.f.hud.mouse_move(three.0, three.1).unwrap();
    assert_eq!(s.open_title(bar), Some(3));
    s.at(30);
    assert_eq!(s.levels().len(), 1);
    // A click on the open title closes it, and hovering doesn't open any then.
    assert!(s.f.click(three.0, three.1));
    assert_eq!(s.open_title(bar), None);
    assert!(s.levels().is_empty());
    s.f.hud.mouse_move(one.0, one.1).unwrap();
    assert!(s.levels().is_empty());
    assert_eq!(s.events(), []);

    s.f.click(one.0, one.1);
    s.click(10);
    let chosen = s.chosen(10);
    assert_eq!(s.events(), [chosen]);
    // One without a menu is chosen, also while another one's is open.
    s.f.click(one.0, one.1);
    s.f.click(four.0, four.1);
    assert!(s.levels().is_empty());
    assert_eq!(s.events(), [s.chosen(4)]);
    // Outside.
    s.f.click(one.0, one.1);
    s.f.click(700.0, 500.0);
    assert_eq!(s.open_title(bar), None);
}

#[test]
fn a_finger_goes_from_title_to_title_by_tap() {
    let mut s = Shown::with(titles());
    let bar = s.bar();
    s.f.hud.set_pointer_kind(PointerKind::Touch);
    let [one, three] = [1, 3].map(|id| s.title(bar, id));
    s.f.click(one.0, one.1);
    assert_eq!(s.open_title(bar), Some(1));
    s.f.click(three.0, three.1);
    assert_eq!(s.open_title(bar), Some(3));
    s.f.click(three.0, three.1);
    assert_eq!(s.open_title(bar), None);
}

#[test]
fn the_keyboard_goes_from_menu_to_menu_in_a_bar() {
    let mut s = Shown::with(titles());
    let bar = s.bar();
    assert!(s.f.hud.open_bar_menu(bar).unwrap());
    assert_eq!((s.open_title(bar), s.lit()), (Some(1), Some(10)));
    s.keys(&[ArrowRight]);
    assert_eq!((s.open_title(bar), s.lit()), (Some(3), Some(30)));
    s.keys(&[ArrowRight]);
    assert_eq!(s.open_title(bar), Some(1));
    s.keys(&[ArrowLeft]);
    assert_eq!(s.open_title(bar), Some(3));
    // Into a submenu, where Left goes back and Right on.
    s.keys(&[ArrowDown, ArrowRight]);
    assert_eq!((s.levels().len(), s.lit()), (2, Some(32)));
    s.keys(&[ArrowLeft]);
    assert_eq!((s.levels().len(), s.open_title(bar)), (1, Some(3)));
    s.keys(&[ArrowRight, ArrowRight]);
    assert_eq!((s.levels().len(), s.open_title(bar)), (1, Some(1)));
    s.keys(&[Escape]);
    assert_eq!(s.open_title(bar), None);
    assert_eq!(s.events(), []);
}

#[test]
fn a_bar_shows_changes_and_its_menu_goes_with_the_title() {
    let mut s = Shown::with(titles());
    let bar = s.bar();
    let before = s.title(bar, 3);
    s.f.hud.set_menu_text(s.menu, 1, "AAAAAA");
    s.f.hud.update().unwrap();
    assert_eq!(s.title(bar, 3).0, before.0 + 16.0);
    assert!(s.f.hud.open_bar_menu(bar).unwrap());
    s.f.hud.set_menu_enabled(s.menu, 1, false);
    assert!(s.levels().is_empty());
    assert!(s.f.hud.open_bar_menu(bar).unwrap());
    assert_eq!(s.open_title(bar), Some(3));
    s.f.hud.remove(bar).unwrap();
    assert!(s.levels().is_empty());
}

#[test]
fn a_menu_from_a_dialog_closes_alone() {
    let mut s = Shown::new();
    let button = s.f.button().with_size(100.0, 50.0);
    let button = s.f.hud.add(button).unwrap();
    let dialog = s.f.hud.open_dialog(button, None).unwrap();
    let place = PopupPlace::Below(button.into());
    s.f.hud.open_menu(s.menu, &s.look, place).unwrap();
    s.click(FIRST);
    assert_eq!(s.events().last(), Some(&s.chosen(FIRST)));
    assert!(s.f.hud.is_layer_open(dialog));
    assert!(s.f.hud.is_dialog_open());
}

#[test]
fn a_menu_below_a_widget_scrolls_rather_than_covers_it() {
    let rows = (0..100).fold(Menu::new(), |m, i| m.row(row(i)));
    let mut s = Shown::with(Menu::new().submenu(row(500), rows));
    let bar = s.bar();
    s.f.hud.open_bar_menu(bar).unwrap();
    let rect = s.top().base().rect();
    assert_eq!((rect.top, rect.bottom), (ROW, 600.0));
}

#[test]
fn closed_menus_leave_nothing_in_the_scene() {
    let mut s = Shown::new();
    let counts = |s: &Shown| {
        let scene = s.f.hud.scene();
        (scene.nodes.iter().count(), scene.meshes.iter().count())
    };
    let before = counts(&s);
    for _ in 0..3 {
        s.open(100.0, 100.0);
        s.click(SUB);
        s.f.hud.close_menu().unwrap();
        s.f.hud.update().unwrap();
        assert_eq!(counts(&s), before);
    }
}
