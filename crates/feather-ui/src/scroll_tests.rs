//! Tests of the scrolling areas in a hud, with a time the tests give.

use std::ops::Range;

use feather::featherapp::PointerKind;
use feather::text::{TextBuilder, TextMethod};

use crate::tests::{fixture, Fixture};
use crate::*;

/// A finger, or a mouse, on a hud that gets a frame after every move.
struct Hand {
    time: f32,
    rate: f32,
}

impl Hand {
    fn at_rate(rate: f32) -> Self {
        Self { time: 1.0, rate }
    }

    fn frame(&mut self, f: &mut Fixture) {
        self.time += 1.0 / self.rate;
        f.hud.advance(self.time).unwrap();
    }

    fn wait(&mut self, f: &mut Fixture, seconds: f32) {
        for _ in 0..(seconds * self.rate).round() as usize {
            self.frame(f);
        }
    }

    fn down(&mut self, f: &mut Fixture, x: f32, y: f32) -> bool {
        f.hud.mouse_move(x, y).unwrap();
        f.hud.mouse_down(x, y).unwrap()
    }

    /// Moves evenly from one place to another.
    fn drag(&mut self, f: &mut Fixture, from: (f32, f32), to: (f32, f32), seconds: f32) {
        let steps = (seconds * self.rate).round();
        for step in 1..=steps as usize {
            let part = step as f32 / steps;
            let at = |a: f32, b: f32| a + (b - a) * part;
            f.hud
                .mouse_move(at(from.0, to.0), at(from.1, to.1))
                .unwrap();
            self.frame(f);
        }
    }

    fn up(&mut self, f: &mut Fixture, x: f32, y: f32) -> bool {
        f.hud.mouse_up(x, y).unwrap()
    }
}

/// Places widgets where it is told, in its own units.
struct Board {
    base: WidgetBase,
    parts: Vec<(WidgetId, Rect)>,
    /// Whether it was last told that the pointer is somewhere.
    told: bool,
}

impl Board {
    fn new(width: f32, height: f32, parts: Vec<(WidgetId, Rect)>) -> Self {
        let base = WidgetBase::new();
        let told = false;
        Self { base, parts, told }.with_size(width, height)
    }
}

impl Widget for Board {
    fn base(&self) -> &WidgetBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut WidgetBase {
        &mut self.base
    }

    fn children(&self) -> Vec<WidgetId> {
        self.parts.iter().map(|p| p.0).collect()
    }

    fn mouse_move(&mut self, x: f32, _y: f32, _cx: &mut EventContext) -> anyhow::Result<()> {
        self.told = x.is_finite();
        Ok(())
    }

    fn arrange(&mut self, _cx: &mut LayoutContext) -> anyhow::Result<Vec<(WidgetId, Rect)>> {
        let rect = self.base.rect();
        let place = |&(id, r): &(WidgetId, Rect)| {
            let (left, top) = (rect.left + r.left, rect.top + r.top);
            (id, Rect::from_size(left, top, r.width(), r.height()))
        };
        Ok(self.parts.iter().map(place).collect())
    }
}

fn bar() -> Scrollbar {
    Scrollbar::vertical().with_size(20.0, 20.0)
}

/// Ten buttons, each 100 high, in an area 200 × 300 at the window's top left corner, by finger.
fn area_fixture() -> (Fixture, WidgetId<ScrollArea>, Vec<WidgetId<Button>>) {
    let mut f = fixture();
    f.hud.set_pointer_kind(PointerKind::Touch);
    let buttons: Vec<_> = (0..10).map(|_| f.hud.add(f.button()).unwrap()).collect();
    let place = |(i, &id): (usize, &WidgetId<Button>)| {
        let rect = Rect::from_size(0.0, i as f32 * 100.0, 150.0, 100.0);
        (id.untyped(), rect)
    };
    let parts = buttons.iter().enumerate().map(place).collect();
    let board = f.hud.add(Board::new(150.0, 1000.0, parts)).unwrap();
    let area = ScrollArea::vertical(board)
        .vertical_bar(bar())
        .drag_distance(10.0)
        .wheel_step(50.0)
        .with_size(200.0, 300.0)
        .with_align(Align::Start, Align::Start);
    let area = f.hud.add(area).unwrap();
    f.hud.set_root(Some(area.into()));
    f.hud.advance(1.0).unwrap();
    (f, area, buttons)
}

fn y(f: &Fixture, area: WidgetId<ScrollArea>) -> f32 {
    f.hud.get(area).unwrap().scroll().position().1
}

fn lit(f: &Fixture, buttons: &[WidgetId<Button>]) -> usize {
    let lit = |b: &&WidgetId<Button>| {
        let button = f.hud.get(**b).unwrap();
        button.is_hovered() || button.is_pressed()
    };
    buttons.iter().filter(lit).count()
}

#[test]
fn the_content_is_cut_to_the_view_beside_the_scrollbar() {
    let (mut f, area, buttons) = area_fixture();
    let scroll = f.hud.get(area).unwrap().scroll();
    assert_eq!(scroll.view(), Rect::new(0.0, 0.0, 180.0, 300.0));
    assert_eq!(scroll.max_position(), (0.0, 700.0));
    f.hud
        .get_mut(area)
        .unwrap()
        .scroll_mut()
        .set_position(0.0, 130.0);
    f.hud.advance(1.1).unwrap();
    assert_eq!(f.rect(buttons[2]).top, 70.0);
    // Set by the app: not reported.
    assert!(f.hud.take_events().is_empty());
    assert!(f.click(10.0, 10.0));
    assert_eq!(f.clicked(), [buttons[1]]);
    // Out of range, also before a layout: the end.
    f.hud
        .get_mut(area)
        .unwrap()
        .scroll_mut()
        .set_position(0.0, 1e6);
    f.hud.update().unwrap();
    assert_eq!(y(&f, area), 700.0);
}

#[test]
fn a_press_that_stays_is_a_click_and_one_that_moves_scrolls() {
    let (mut f, area, buttons) = area_fixture();
    let mut hand = Hand::at_rate(60.0);
    // Moved, but not further than the distance.
    assert!(hand.down(&mut f, 50.0, 250.0));
    hand.drag(&mut f, (50.0, 250.0), (50.0, 241.0), 0.1);
    assert!(f.hud.get(buttons[2]).unwrap().is_pressed());
    hand.up(&mut f, 50.0, 241.0);
    assert_eq!(f.clicked(), [buttons[2]]);
    assert_eq!(y(&f, area), 0.0);

    // Further: no click, and no jump by the distance.
    hand.down(&mut f, 50.0, 250.0);
    hand.drag(&mut f, (50.0, 250.0), (50.0, 239.0), 0.05);
    assert!(!f.hud.get(buttons[2]).unwrap().is_pressed());
    assert!((y(&f, area) - 1.0).abs() < 1e-3);
    hand.drag(&mut f, (50.0, 239.0), (50.0, 139.0), 0.2);
    assert!((y(&f, area) - 101.0).abs() < 1e-3);
    // It goes on outside the area.
    hand.drag(&mut f, (50.0, 139.0), (500.0, -61.0), 0.2);
    assert!((y(&f, area) - 301.0).abs() < 1e-3);
    // Stood still before it let go: no fling. And back over the button it began on: no click.
    hand.drag(&mut f, (500.0, -61.0), (50.0, 250.0), 0.2);
    hand.wait(&mut f, 0.2);
    let before = y(&f, area);
    assert!(hand.up(&mut f, 50.0, 250.0));
    hand.wait(&mut f, 0.5);
    assert_eq!(y(&f, area), before);
    assert!(f.clicked().is_empty());
    assert_eq!(lit(&f, &buttons), 0);
}

#[test]
fn a_release_far_away_without_a_move_before_it_is_no_click() {
    let (mut f, area, _) = area_fixture();
    let mut hand = Hand::at_rate(60.0);
    hand.down(&mut f, 50.0, 250.0);
    hand.up(&mut f, 50.0, 220.0);
    assert!(f.clicked().is_empty());
    assert_eq!(y(&f, area), 20.0);
}

fn board(f: &Fixture, area: WidgetId<ScrollArea>) -> WidgetId<Board> {
    let content = f.hud.get(area).unwrap().content().unwrap();
    WidgetId::new(content.index(), content.serial())
}

#[test]
fn nothing_is_under_a_finger_that_scrolls() {
    let (mut f, area, _) = area_fixture();
    let board = board(&f, area);
    let mut hand = Hand::at_rate(60.0);
    hand.down(&mut f, 170.0, 250.0);
    assert!(f.hud.get(board).unwrap().told);
    hand.drag(&mut f, (170.0, 250.0), (170.0, 200.0), 0.1);
    assert!(!f.hud.get(board).unwrap().told);
}

#[test]
fn a_finger_that_stops_before_it_lets_go_does_not_fling() {
    let (mut f, area, _) = area_fixture();
    let mut hand = Hand::at_rate(60.0);
    hand.down(&mut f, 50.0, 250.0);
    hand.drag(&mut f, (50.0, 250.0), (50.0, 150.0), 0.1);
    hand.wait(&mut f, 0.05);
    hand.up(&mut f, 50.0, 150.0);
    assert!(!f.hud.get(area).unwrap().scroll().is_flinging());
}

#[test]
fn a_finger_between_the_buttons_scrolls_too() {
    let (mut f, area, _) = area_fixture();
    let mut hand = Hand::at_rate(60.0);
    // Right of the buttons, in the view.
    assert!(hand.down(&mut f, 170.0, 250.0));
    hand.drag(&mut f, (170.0, 250.0), (170.0, 140.0), 0.2);
    assert!((y(&f, area) - 100.0).abs() < 1e-3);
    hand.up(&mut f, 170.0, 140.0);
    // Outside the area, nothing takes it.
    assert!(!hand.down(&mut f, 400.0, 250.0));
}

/// Flings the area and returns its position at every twelfth of a second afterwards.
fn fling(rate: f32) -> Vec<f32> {
    let (mut f, area, _) = area_fixture();
    let mut hand = Hand::at_rate(rate);
    hand.down(&mut f, 50.0, 250.0);
    hand.drag(&mut f, (50.0, 250.0), (50.0, 150.0), 0.1);
    hand.up(&mut f, 50.0, 150.0);
    assert!(f.hud.get(area).unwrap().scroll().is_flinging());
    let mut positions = vec![y(&f, area)];
    for _ in 0..30 {
        hand.wait(&mut f, 1.0 / 12.0);
        positions.push(y(&f, area));
    }
    assert!(!f.hud.get(area).unwrap().scroll().is_flinging());
    positions
}

#[test]
fn a_fling_slows_down_and_is_the_same_at_60_and_120_frames() {
    let (at_60, at_120) = (fling(60.0), fling(120.0));
    for (a, b) in at_60.iter().zip(&at_120) {
        assert!((a - b).abs() < 0.5, "{at_60:?}\n{at_120:?}");
    }
    let steps: Vec<f32> = at_60.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(steps.windows(2).all(|w| w[1] <= w[0] + 1e-3), "{steps:?}");
    // At 1000 units a second, for 0.4 seconds, less what is left at the speed it ends at.
    let way = at_60.last().unwrap() - at_60[0];
    assert!((way - 392.0).abs() < 1.0, "{way}");

    // Also when there is no frame until long after.
    let (mut f, area, _) = area_fixture();
    let mut hand = Hand::at_rate(60.0);
    hand.down(&mut f, 50.0, 250.0);
    hand.drag(&mut f, (50.0, 250.0), (50.0, 150.0), 0.1);
    hand.up(&mut f, 50.0, 150.0);
    f.hud.advance(hand.time + 60.0).unwrap();
    assert!((y(&f, area) - at_60.last().unwrap()).abs() < 0.1);
}

#[test]
fn a_fling_begins_as_fast_as_the_finger_was() {
    let (mut f, area, _) = area_fixture();
    let mut hand = Hand::at_rate(60.0);
    hand.down(&mut f, 50.0, 250.0);
    hand.drag(&mut f, (50.0, 250.0), (50.0, 150.0), 0.1);
    let before = y(&f, area);
    // It went on for a part of a frame before it let go.
    hand.up(&mut f, 50.0, 142.0);
    hand.frame(&mut f);
    let step = y(&f, area) - before;
    assert!((step - 16.67).abs() < 0.5, "{step}");
}

#[test]
fn a_fling_begins_as_fast_after_a_rest() {
    // A short flick: its speed is measured from the press on.
    let way = |rest: f32| {
        let (mut f, area, _) = area_fixture();
        let mut hand = Hand::at_rate(60.0);
        hand.frame(&mut f);
        // No frame for so long, then the press and the next frame a refresh later.
        hand.time += rest;
        hand.down(&mut f, 50.0, 250.0);
        hand.drag(&mut f, (50.0, 250.0), (50.0, 190.0), 0.06);
        hand.up(&mut f, 50.0, 190.0);
        let before = y(&f, area);
        hand.frame(&mut f);
        y(&f, area) - before
    };
    let (without, with) = (way(0.0), way(10.0));
    assert!(without > 5.0, "{without}");
    assert!((with - without).abs() < 0.1, "{with} instead of {without}");
}

#[test]
fn a_hud_needs_frames_while_it_flings_or_has_changed() {
    let (mut f, area, _) = area_fixture();
    let mut hand = Hand::at_rate(60.0);
    hand.frame(&mut f);
    assert!(!f.hud.needs_frame());
    f.hud.get_mut(area).unwrap();
    assert!(f.hud.needs_frame());
    hand.frame(&mut f);
    assert!(!f.hud.needs_frame());

    hand.down(&mut f, 50.0, 250.0);
    hand.drag(&mut f, (50.0, 250.0), (50.0, 150.0), 0.1);
    hand.up(&mut f, 50.0, 150.0);
    hand.frame(&mut f);
    assert!(f.hud.needs_frame());
    hand.wait(&mut f, 5.0);
    assert!(!f.hud.needs_frame());
}

#[test]
fn a_fling_stops_at_the_end() {
    let (mut f, area, buttons) = area_fixture();
    f.hud
        .get_mut(area)
        .unwrap()
        .scroll_mut()
        .set_position(0.0, 550.0);
    let mut hand = Hand::at_rate(60.0);
    hand.down(&mut f, 50.0, 250.0);
    hand.drag(&mut f, (50.0, 250.0), (50.0, 150.0), 0.1);
    hand.up(&mut f, 50.0, 150.0);
    hand.wait(&mut f, 0.3);
    assert_eq!(y(&f, area), 700.0);
    // It doesn't move any more, so the next touch is a click.
    assert!(!f.hud.get(area).unwrap().scroll().is_flinging());
    f.hud.take_events();
    f.click(50.0, 250.0);
    assert_eq!(f.clicked(), [buttons[9]]);
}

#[test]
fn a_touch_that_stops_a_fling_is_no_click() {
    let (mut f, area, buttons) = area_fixture();
    let mut hand = Hand::at_rate(60.0);
    hand.down(&mut f, 50.0, 250.0);
    hand.drag(&mut f, (50.0, 250.0), (50.0, 150.0), 0.1);
    hand.up(&mut f, 50.0, 150.0);
    hand.wait(&mut f, 0.1);
    let stopped = y(&f, area);
    assert!(hand.down(&mut f, 50.0, 250.0));
    assert_eq!(lit(&f, &buttons), 0);
    hand.wait(&mut f, 0.2);
    assert_eq!(y(&f, area), stopped);
    assert!(hand.up(&mut f, 50.0, 250.0));
    assert!(f.clicked().is_empty());
    assert_eq!(lit(&f, &buttons), 0);
    // The next one is.
    f.click(50.0, 250.0);
    assert_eq!(f.clicked().len(), 1);

    // A touch that stops it can drag on at once.
    hand.down(&mut f, 50.0, 250.0);
    hand.drag(&mut f, (50.0, 250.0), (50.0, 150.0), 0.1);
    hand.up(&mut f, 50.0, 150.0);
    hand.frame(&mut f);
    hand.down(&mut f, 50.0, 100.0);
    let stopped = y(&f, area);
    hand.drag(&mut f, (50.0, 100.0), (50.0, 105.0), 0.1);
    assert!((stopped - y(&f, area) - 5.0).abs() < 1e-3);
}

#[test]
fn a_cancelled_press_ends_scrolling_without_a_fling_or_a_click() {
    let (mut f, area, buttons) = area_fixture();
    let mut hand = Hand::at_rate(60.0);
    hand.down(&mut f, 50.0, 250.0);
    hand.drag(&mut f, (50.0, 250.0), (50.0, 150.0), 0.1);
    assert!(f.hud.mouse_cancel().unwrap());
    f.hud.mouse_left().unwrap();
    let stopped = y(&f, area);
    hand.wait(&mut f, 0.5);
    assert_eq!(y(&f, area), stopped);
    // Also before it scrolled.
    hand.down(&mut f, 50.0, 250.0);
    assert!(f.hud.mouse_cancel().unwrap());
    f.hud.mouse_left().unwrap();
    assert!(f.clicked().is_empty());
    assert_eq!(lit(&f, &buttons), 0);
}

#[test]
fn a_mouse_drags_only_when_the_app_wants_it() {
    let (mut f, area, buttons) = area_fixture();
    f.hud.set_pointer_kind(PointerKind::Mouse);
    let mut hand = Hand::at_rate(60.0);
    hand.down(&mut f, 50.0, 250.0);
    hand.drag(&mut f, (50.0, 250.0), (50.0, 210.0), 0.1);
    assert!(f.hud.get(buttons[2]).unwrap().is_pressed());
    hand.up(&mut f, 50.0, 210.0);
    assert_eq!(f.clicked(), [buttons[2]]);
    assert_eq!(y(&f, area), 0.0);
    // Beside the buttons the press is the app's.
    assert!(!hand.down(&mut f, 170.0, 250.0));

    let scroll = f.hud.get_mut(area).unwrap().scroll_mut();
    scroll.set_drag(DragScroll::Always);
    hand.down(&mut f, 50.0, 250.0);
    hand.drag(&mut f, (50.0, 250.0), (50.0, 140.0), 0.1);
    assert!((y(&f, area) - 100.0).abs() < 1e-3);
    f.hud.mouse_cancel().unwrap();

    f.hud.set_pointer_kind(PointerKind::Touch);
    let scroll = f.hud.get_mut(area).unwrap().scroll_mut();
    scroll.set_drag(DragScroll::Never);
    hand.down(&mut f, 50.0, 250.0);
    hand.drag(&mut f, (50.0, 250.0), (50.0, 140.0), 0.1);
    assert!((y(&f, area) - 100.0).abs() < 1e-3);
}

#[test]
fn the_wheel_scrolls_and_hover_follows() {
    let (mut f, area, buttons) = area_fixture();
    f.hud.set_pointer_kind(PointerKind::Mouse);
    f.hud.mouse_move(50.0, 20.0).unwrap();
    assert!(f.hud.get(buttons[0]).unwrap().is_hovered());
    assert!(f.hud.mouse_wheel(0.0, -2.0, 50.0, 20.0).unwrap());
    f.hud.advance(1.1).unwrap();
    assert_eq!(y(&f, area), 100.0);
    assert!(f.hud.get(buttons[1]).unwrap().is_hovered());
    assert_eq!(lit(&f, &buttons), 1);
    let (widget, x) = (area.untyped(), 0.0);
    let moved = UiEvent::Scrolled {
        widget,
        x,
        y: 100.0,
    };
    assert_eq!(f.hud.take_events(), [moved]);
    // At the end it still takes the wheel, and nothing is reported. Outside it doesn't.
    f.hud.mouse_wheel(0.0, -100.0, 50.0, 20.0).unwrap();
    f.hud.take_events();
    assert!(f.hud.mouse_wheel(0.0, -1.0, 50.0, 20.0).unwrap());
    assert_eq!(y(&f, area), 700.0);
    assert!(f.hud.take_events().is_empty());
    assert!(!f.hud.mouse_wheel(0.0, 1.0, 400.0, 20.0).unwrap());
}

#[test]
fn the_scrollbar_shows_and_moves_the_position_and_hides() {
    let (mut f, area, _) = area_fixture();
    let bar = |f: &Fixture| {
        let bar = f.hud.get(area).unwrap().scroll().vertical_bar().unwrap();
        (bar.value(), bar.max(), bar.page(), bar.base().rect())
    };
    let place = Rect::new(180.0, 0.0, 200.0, 300.0);
    assert_eq!(bar(&f), (0.0, 700.0, 300.0, place));
    // The knob is 90 high: half of the 210 free. By finger it is the knob's from the first move.
    let mut hand = Hand::at_rate(60.0);
    hand.down(&mut f, 190.0, 10.0);
    hand.drag(&mut f, (190.0, 10.0), (190.0, 115.0), 0.1);
    assert!((y(&f, area) - 350.0).abs() < 1e-3);
    hand.up(&mut f, 190.0, 115.0);
    hand.wait(&mut f, 0.3);
    assert!((y(&f, area) - 350.0).abs() < 1e-3);
    assert!(matches!(
        f.hud.take_events()[..],
        [UiEvent::Scrolled { .. }]
    ));
    // A click on the track: a page.
    f.click(190.0, 290.0);
    assert!((y(&f, area) - 650.0).abs() < 1e-3);

    // Everything fits: no bar, the view has its place, and a finger scrolls nothing.
    f.hud
        .get_mut(area)
        .unwrap()
        .base_mut()
        .set_size(200.0, 600.0);
    let board = board(&f, area);
    f.hud
        .get_mut(board)
        .unwrap()
        .base_mut()
        .set_size(150.0, 600.0);
    f.hud.update().unwrap();
    let scroll = f.hud.get(area).unwrap().scroll();
    assert_eq!(scroll.view(), Rect::new(0.0, 0.0, 200.0, 600.0));
    assert!(!scroll.can_scroll());
    assert_eq!(scroll.position(), (0.0, 0.0));
    assert!(!hand.down(&mut f, 190.0, 10.0));
}

#[test]
fn an_area_scrolls_both_ways() {
    let mut f = fixture();
    f.hud.set_pointer_kind(PointerKind::Touch);
    let board = f.hud.add(Board::new(500.0, 400.0, Vec::new())).unwrap();
    let area = ScrollArea::both(board)
        .vertical_bar(bar())
        .horizontal_bar(Scrollbar::horizontal().with_size(20.0, 20.0))
        .drag_distance(10.0)
        .wheel_step(50.0)
        .with_size(200.0, 100.0)
        .with_align(Align::Start, Align::Start);
    let area = f.hud.add(area).unwrap();
    f.hud.set_root(Some(area.into()));
    f.hud.advance(1.0).unwrap();
    let at = |f: &Fixture| f.hud.get(area).unwrap().scroll().position();
    let max = f.hud.get(area).unwrap().scroll().max_position();
    assert_eq!(max, (320.0, 320.0));
    let mut hand = Hand::at_rate(60.0);
    // 50 units, 40 after the distance, in the same direction.
    hand.down(&mut f, 100.0, 70.0);
    hand.drag(&mut f, (100.0, 70.0), (70.0, 30.0), 0.1);
    let (x, y) = at(&f);
    assert!(
        (x - 24.0).abs() < 1e-3 && (y - 32.0).abs() < 1e-3,
        "{x} {y}"
    );
    f.hud.mouse_cancel().unwrap();
    // The wheel: down; over the bar at the bottom, or turned sideways, to the right.
    f.hud
        .get_mut(area)
        .unwrap()
        .scroll_mut()
        .set_position(0.0, 0.0);
    f.hud.mouse_wheel(0.0, -1.0, 50.0, 50.0).unwrap();
    assert_eq!(at(&f), (0.0, 50.0));
    f.hud.mouse_wheel(0.0, -1.0, 50.0, 90.0).unwrap();
    f.hud.mouse_wheel(1.0, 0.0, 50.0, 50.0).unwrap();
    assert_eq!(at(&f), (100.0, 50.0));
}

/// An area going across (400 of content in 200) in one going down (1000 in 300), by finger.
fn nested_fixture(both: bool) -> (Fixture, WidgetId<ScrollArea>, WidgetId<ScrollArea>) {
    let mut f = fixture();
    f.hud.set_pointer_kind(PointerKind::Touch);
    let size = if both { (200.0, 400.0) } else { (400.0, 100.0) };
    let inner = f.hud.add(Board::new(size.0, size.1, Vec::new())).unwrap();
    let inner = if both {
        ScrollArea::vertical(inner)
    } else {
        ScrollArea::horizontal(inner)
    };
    let inner = f.hud.add(inner.drag_distance(10.0)).unwrap();
    let parts = vec![(inner.untyped(), Rect::from_size(0.0, 0.0, 200.0, 100.0))];
    let board = f.hud.add(Board::new(200.0, 1000.0, parts)).unwrap();
    let outer = ScrollArea::vertical(board)
        .drag_distance(10.0)
        .with_size(200.0, 300.0)
        .with_align(Align::Start, Align::Start);
    let outer = f.hud.add(outer).unwrap();
    f.hud.set_root(Some(outer.into()));
    f.hud.advance(1.0).unwrap();
    (f, outer, inner)
}

fn x(f: &Fixture, area: WidgetId<ScrollArea>) -> f32 {
    f.hud.get(area).unwrap().scroll().position().0
}

#[test]
fn of_nested_areas_the_direction_decides() {
    let (mut f, outer, inner) = nested_fixture(false);
    let mut hand = Hand::at_rate(60.0);
    hand.down(&mut f, 150.0, 80.0);
    hand.drag(&mut f, (150.0, 80.0), (90.0, 79.0), 0.1);
    assert!((x(&f, inner) - 50.0).abs() < 0.1);
    assert_eq!(y(&f, outer), 0.0);
    f.hud.mouse_cancel().unwrap();
    hand.down(&mut f, 150.0, 80.0);
    hand.drag(&mut f, (150.0, 80.0), (149.0, 60.0), 0.1);
    assert!((y(&f, outer) - 10.0).abs() < 0.1);
    assert!((x(&f, inner) - 50.0).abs() < 0.1);
    f.hud.mouse_cancel().unwrap();
    // The wheel turns down: the outer one; sideways: the inner one.
    let (before_x, before_y) = (x(&f, inner), y(&f, outer));
    f.hud.mouse_wheel(0.0, -1.0, 50.0, 50.0).unwrap();
    assert_eq!((x(&f, inner), y(&f, outer)), (before_x, before_y + 60.0));
    f.hud.mouse_wheel(1.0, 0.0, 50.0, 20.0).unwrap();
    assert_eq!(x(&f, inner), before_x + 60.0);
}

#[test]
fn a_nested_area_at_its_end_leaves_it_to_the_outer_one() {
    let (mut f, outer, inner) = nested_fixture(true);
    let mut hand = Hand::at_rate(60.0);
    f.hud.mouse_wheel(0.0, -1.0, 50.0, 50.0).unwrap();
    assert_eq!((y(&f, inner), y(&f, outer)), (60.0, 0.0));
    f.hud.mouse_wheel(0.0, -100.0, 50.0, 50.0).unwrap();
    assert_eq!((y(&f, inner), y(&f, outer)), (300.0, 0.0));
    f.hud.mouse_wheel(0.0, -1.0, 50.0, 50.0).unwrap();
    assert_eq!((y(&f, inner), y(&f, outer)), (300.0, 60.0));
    // By finger: on down it is the outer one, back up the inner one.
    hand.down(&mut f, 50.0, 30.0);
    hand.drag(&mut f, (50.0, 30.0), (50.0, 0.0), 0.1);
    f.hud.mouse_cancel().unwrap();
    assert_eq!((y(&f, inner), y(&f, outer)), (300.0, 80.0));
    hand.down(&mut f, 50.0, 10.0);
    hand.drag(&mut f, (50.0, 10.0), (50.0, 40.0), 0.1);
    assert_eq!((y(&f, inner), y(&f, outer)), (280.0, 80.0));
}

#[test]
fn a_scrollbar_in_an_area_keeps_its_press() {
    let (mut f, area, _) = area_fixture();
    let mut slider = bar();
    slider.set_range(0.0, 100.0);
    let slider = f.hud.add(slider).unwrap();
    f.hud
        .get_mut(area)
        .unwrap()
        .set_content(Some(slider.into()));
    f.hud
        .get_mut(slider)
        .unwrap()
        .base_mut()
        .set_size(20.0, 600.0);
    f.hud.update().unwrap();
    let mut hand = Hand::at_rate(60.0);
    hand.down(&mut f, 50.0, 5.0);
    hand.drag(&mut f, (50.0, 5.0), (50.0, 205.0), 0.1);
    assert!(f.hud.get(slider).unwrap().value() > 10.0);
    assert_eq!(y(&f, area), 0.0);
}

#[test]
fn a_widget_that_is_gone_loses_the_press() {
    let (mut f, _, buttons) = area_fixture();
    f.hud.set_pointer_kind(PointerKind::Mouse);
    let mut hand = Hand::at_rate(60.0);
    hand.down(&mut f, 50.0, 50.0);
    let base = f.hud.get_mut(buttons[0]).unwrap().base_mut();
    base.set_visibility(Visibility::Gone);
    hand.frame(&mut f);
    assert_eq!(lit(&f, &buttons), 0);
    let base = f.hud.get_mut(buttons[0]).unwrap().base_mut();
    base.set_visibility(Visibility::Visible);
    assert!(hand.up(&mut f, 50.0, 50.0));
    assert!(f.clicked().is_empty());
}

/// A grid in a window 800 × 600 units, its cards (a button in a layout) at least 190 × 90 with 10
/// around: four in a row, a row every 100. The app writes down which item each widget shows.
struct Cards {
    f: Fixture,
    grid: WidgetId<ScrollGrid>,
    hand: Hand,
    /// Each card's widget, its button and its item.
    cards: Vec<(WidgetId, WidgetId<Button>, usize)>,
    /// The items widgets were asked for since it was last looked at.
    asked: Vec<usize>,
}

impl Cards {
    fn new(count: usize) -> Self {
        let mut f = fixture();
        f.hud.set_pointer_kind(PointerKind::Touch);
        let grid = ScrollGrid::new(count, 185.0, 90.0)
            .gap(10.0)
            .padding(10.0)
            .drag_distance(10.0);
        let grid = f.hud.add(grid).unwrap();
        f.hud.set_root(Some(grid.into()));
        let mut cards = Self {
            f,
            grid,
            hand: Hand::at_rate(60.0),
            cards: Vec::new(),
            asked: Vec::new(),
        };
        cards.frame();
        cards
    }

    fn fill(&mut self) {
        let (button, label) = (self.f.button(), self.f.label("A"));
        let mut button = Some(button.label(label));
        let (font, text) = (self.f.font, self.f.text);
        let (cards, asked) = (&mut self.cards, &mut self.asked);
        let make = |hud: &mut Hud, item: usize, widget: Option<WidgetId>| {
            asked.push(item);
            if let Some(widget) = widget {
                let card = cards.iter_mut().find(|c| c.0 == widget).unwrap();
                let button = hud.get(card.1).unwrap();
                assert!(!button.is_hovered() && !button.is_pressed());
                card.2 = item;
                return Ok(widget);
            }
            let button = button.take().unwrap_or_else(|| {
                let builder = TextBuilder::new(font).height(16.0);
                let label = Label::new(builder.method(TextMethod::OneMesh), text, "A");
                Button::new().label(label)
            });
            let button = hud.add(button)?;
            let layout = LayoutNswe::new().with(Slot::Center, button);
            let layout = hud.add(layout)?.untyped();
            cards.push((layout, button, item));
            Ok(layout)
        };
        self.f.hud.fill(self.grid, make).unwrap();
    }

    fn frame(&mut self) {
        self.hand.frame(&mut self.f);
        self.fill();
    }

    fn grid(&mut self) -> &mut ScrollGrid {
        self.f.hud.get_mut(self.grid).unwrap()
    }

    fn y(&self) -> f32 {
        let grid = self.f.hud.get(self.grid).unwrap();
        grid.scroll().position().1
    }

    fn scroll_to(&mut self, y: f32) {
        self.grid().scroll_mut().set_position(0.0, y);
        self.frame();
    }

    /// Where an item is, by what the app wrote down; it has to be shown by one widget only.
    fn top_of(&self, item: usize) -> Option<f32> {
        let grid = self.f.hud.get(self.grid).unwrap();
        let widget = grid.widget_of(item)?;
        let card = self.cards.iter().find(|c| c.0 == widget).unwrap();
        assert_eq!(card.2, item);
        self.f.node_visible(widget).then(|| self.f.rect(widget).top)
    }

    /// The items shown, from the first to the last.
    fn shown(&self) -> Range<usize> {
        let grid = self.f.hud.get(self.grid).unwrap();
        let shown = |c: &&(WidgetId, WidgetId<Button>, usize)| self.f.node_visible(c.0);
        let items = self.cards.iter().filter(shown);
        let mut items: Vec<_> = items.map(|c| grid.item_of(c.0).unwrap()).collect();
        items.sort();
        let range = items[0]..items[items.len() - 1] + 1;
        assert_eq!(items, range.clone().collect::<Vec<_>>());
        range
    }

    fn clicked_items(&mut self) -> Vec<Option<usize>> {
        let clicked = self.f.clicked();
        let item = |w| self.f.hud.item_of(self.grid, w);
        clicked.into_iter().map(item).collect()
    }

    fn lit(&self) -> usize {
        let buttons: Vec<_> = self.cards.iter().map(|c| c.1).collect();
        lit(&self.f, &buttons)
    }
}

#[test]
fn only_items_in_view_have_widgets() {
    let mut c = Cards::new(1000);
    // Six rows, and one below.
    assert_eq!(c.grid().columns(), 4);
    assert_eq!(c.grid().items_in_view(), 0..24);
    assert_eq!(c.shown(), 0..28);
    assert_eq!(c.cards.len(), 28);
    assert_eq!(c.top_of(5), Some(110.0));
    // Half way down: the same widgets and a row more, as rows are cut at both ends.
    c.scroll_to(10_050.0);
    assert_eq!(c.grid().items_in_view(), 400..428);
    assert_eq!(c.shown(), 396..432);
    assert_eq!(c.cards.len(), 36);
    for y in 0..200 {
        c.scroll_to(y as f32 * 123.4);
    }
    assert_eq!(c.cards.len(), 36);
    // The end: 250 rows and the padding.
    c.scroll_to(1e9);
    assert_eq!(c.y(), 250.0 * 100.0 + 10.0 - 600.0);
    assert_eq!(c.shown().end, 1000);
    // At rest nothing is asked for, and the app's closure isn't called.
    c.asked.clear();
    c.frame();
    assert!(c.asked.is_empty());

    let mut empty = Cards::new(0);
    assert!(empty.cards.is_empty());
    empty.grid().set_count(3);
    empty.frame();
    assert_eq!(empty.shown(), 0..3);
}

#[test]
fn the_number_in_a_row_changes_with_the_width_and_the_top_stays() {
    let mut c = Cards::new(1000);
    c.scroll_to(5_030.0);
    // Row 50, 20 below its top: item 200.
    assert_eq!(c.top_of(200), Some(-20.0));
    for (width, columns) in [(610, 3), (410, 2), (100, 1), (610, 3), (1200, 6), (800, 4)] {
        c.f.hud.set_window_size(width, 600);
        c.frame();
        assert_eq!(c.grid().columns(), columns);
        assert!((c.top_of(200).unwrap() + 20.0).abs() < 0.01, "{width}");
    }
    assert!((c.y() - 5_030.0).abs() < 0.01);
    // At the end, a larger window shows what is above.
    c.scroll_to(1e9);
    c.f.hud.set_window_size(800, 900);
    c.frame();
    assert_eq!(c.y(), 250.0 * 100.0 + 10.0 - 900.0);
    // And a narrower one keeps what is at the top: 300 units of it are below the end no more.
    c.scroll_to(1e9);
    let top = c.grid().items_in_view().start;
    let before = c.top_of(top);
    c.f.hud.set_window_size(610, 900);
    c.frame();
    assert!((c.top_of(top).unwrap() - before.unwrap()).abs() < 0.01);
}

#[test]
fn items_that_come_and_go_leave_the_top_where_it_is() {
    let mut c = Cards::new(1000);
    c.scroll_to(5_030.0);
    c.asked.clear();
    let widget = c.f.hud.get(c.grid).unwrap().widget_of(200);
    // A row's worth above: item 200 is 204 now, with the same widget in the same place.
    c.grid().insert_items(0, 4);
    for card in &mut c.cards {
        card.2 += 4;
    }
    c.frame();
    assert_eq!(c.top_of(204), Some(-20.0));
    assert_eq!(c.f.hud.get(c.grid).unwrap().widget_of(204), widget);
    assert!(c.asked.is_empty(), "{:?}", c.asked);
    c.grid().remove_items(10..14);
    for card in &mut c.cards {
        card.2 -= 4;
    }
    c.frame();
    assert_eq!(c.top_of(200), Some(-20.0));
    assert!(c.asked.is_empty());
    // One by one: once they fill a row, the view goes down by one.
    for _ in 0..4 {
        c.grid().insert_items(0, 1);
        for card in &mut c.cards {
            card.2 += 1;
        }
        c.frame();
    }
    assert_eq!(c.top_of(204), Some(-20.0));
    // Below: nothing moves. In view: only those after it, and the new one gets a widget.
    let y = c.y();
    c.grid().insert_items(900, 7);
    c.frame();
    assert_eq!(c.y(), y);
    c.asked.clear();
    c.grid().insert_items(210, 1);
    for card in c.cards.iter_mut().filter(|c| c.2 >= 210) {
        card.2 += 1;
    }
    c.frame();
    assert_eq!(c.asked, [210]);
    assert_eq!(c.y(), y);

    // So few that the view is at the end, and none at all.
    c.grid().set_count(40);
    c.frame();
    assert_eq!(c.y(), 10.0 * 100.0 + 10.0 - 600.0);
    // Items added below leave that view alone too.
    c.grid().set_count(1000);
    c.frame();
    assert_eq!(c.y(), 410.0);
    c.grid().set_count(0);
    c.frame();
    assert_eq!(c.y(), 0.0);
    assert!(c.cards.iter().all(|card| !c.f.node_visible(card.0)));
}

#[test]
fn an_item_is_scrolled_into_view_just_so_far() {
    let mut c = Cards::new(1000);
    c.grid().show_item(10);
    c.frame();
    assert_eq!(c.y(), 0.0);
    // Below: its bottom at the view's.
    c.grid().show_item(402);
    c.frame();
    assert_eq!(c.top_of(402), Some(510.0));
    assert!(c.f.hud.take_events().is_empty());
    // Above: its top at the view's.
    c.grid().show_item(41);
    c.frame();
    assert_eq!(c.top_of(41), Some(0.0));
    c.grid().show_item(5000);
    c.frame();
    assert_eq!(c.top_of(41), Some(0.0));
}

#[test]
fn nothing_passes_from_an_item_to_the_next_one_with_its_widget() {
    let mut c = Cards::new(1000);
    // A click is still about its item, though the item left the view before the app heard of it.
    c.f.click(50.0, 50.0);
    c.scroll_to(5_030.0);
    assert_eq!(c.clicked_items(), [Some(0)]);

    // Pressed, then scrolled away: no click, whatever is there now. (By mouse: a finger would have
    // scrolled.) The same when the items are others.
    c.f.hud.set_pointer_kind(PointerKind::Mouse);
    for others in [false, true] {
        c.hand.down(&mut c.f, 50.0, 50.0);
        assert_eq!(c.lit(), 1);
        if others {
            c.grid().reset(900);
            c.frame();
        } else {
            c.scroll_to(9_030.0);
        }
        assert_eq!(c.lit(), 0);
        assert!(c.hand.up(&mut c.f, 50.0, 50.0));
        assert!(c.clicked_items().is_empty());
    }

    // Lit, and the pointer gone while it was out of view: dark when used again. (`fill` checks that
    // for every widget offered.)
    c.f.hud.mouse_move(50.0, 50.0).unwrap();
    assert_eq!(c.lit(), 1);
    c.scroll_to(0.0);
    assert_eq!(c.lit(), 1);
    c.f.hud.mouse_left().unwrap();
    for y in 0..50 {
        c.scroll_to(y as f32 * 321.0);
        assert_eq!(c.lit(), 0);
    }
}

#[test]
fn a_grid_is_dragged_and_flung_as_an_area() {
    let mut c = Cards::new(1000);
    c.hand.down(&mut c.f, 50.0, 500.0);
    for step in 1..=12 {
        c.f.hud
            .mouse_move(50.0, 500.0 - step as f32 * 30.0)
            .unwrap();
        c.frame();
    }
    c.hand.up(&mut c.f, 50.0, 140.0);
    assert!((c.y() - 350.0).abs() < 0.01);
    while c.grid().scroll().is_flinging() {
        c.frame();
        let in_view = c.grid().items_in_view();
        let shown = c.shown();
        assert!(shown.start <= in_view.start && shown.end >= in_view.end);
    }
    assert!(c.y() > 900.0);
    assert!(c.clicked_items().is_empty());
}

#[test]
fn an_item_that_changed_is_asked_for_again() {
    let mut c = Cards::new(1000);
    let widget = c.grid().widget_of(3);
    c.asked.clear();
    // `fill` offers the item's own widget, which `make` finds by it.
    c.grid().refresh_item(3);
    c.grid().refresh_item(700);
    c.frame();
    assert_eq!(c.asked, [3]);
    assert_eq!(c.grid().widget_of(3), widget);
}

#[test]
fn texts_that_did_not_change_are_not_built_again() {
    let mut c = Cards::new(1000);
    let button = c.cards[6].1;
    let text = |c: &Cards| {
        let button = c.f.hud.get(button).unwrap();
        button.get_label().unwrap().text_node().unwrap()
    };
    // Building the text would give its node a mesh again.
    let node = text(&c);
    let scene = c.f.hud.scene_mut();
    assert!(scene.get_node(node).unwrap().get_mesh().is_some());
    scene.get_node_mut(node).unwrap().remove_mesh();
    for y in 0..100 {
        c.scroll_to(y as f32 * 1.5);
    }
    let node = text(&c);
    let scene = c.f.hud.scene();
    assert!(scene.get_node(node).unwrap().get_mesh().is_none());
}
