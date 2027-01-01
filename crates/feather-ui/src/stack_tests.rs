//! Tests of stacks in a hud of 800 × 600 units (no GPU needed).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use anyhow::Result;

use crate::tests::{fixture, Fixture};
use crate::*;

/// A widget of a size.
fn space(f: &mut Fixture, width: f32, height: f32) -> WidgetId<Spacer> {
    f.hud.add(Spacer::new().with_size(width, height)).unwrap()
}

impl Fixture {
    /// Lays `widget` out over the whole window.
    fn show<T: Widget>(&mut self, widget: T) -> WidgetId<T> {
        let id = self.hud.add(widget).unwrap();
        self.hud.set_root(Some(id.into()));
        self.hud.update().unwrap();
        id
    }

    /// Lays `widget` out in the top left corner, `width` wide and as high as it likes.
    fn show_at<T: Widget>(&mut self, widget: T, width: u32) -> WidgetId<T> {
        self.hud.set_window_size(width, 600);
        self.show(widget.with_align(Align::Fill, Align::Start))
    }

    fn resize(&mut self, width: u32, height: u32) {
        self.hud.set_window_size(width, height);
        self.hud.update().unwrap();
    }

    fn change<T: Widget>(&mut self, id: WidgetId<T>, change: impl FnOnce(&mut T)) {
        change(self.hud.get_mut(id).unwrap());
        self.hud.update().unwrap();
    }

    fn set_visibility(&mut self, id: WidgetId<Spacer>, visibility: Visibility) {
        self.change(id, |w| w.base_mut().set_visibility(visibility));
    }

    /// Left and right edges.
    fn across(&self, id: impl Into<WidgetId>) -> (f32, f32) {
        let rect = self.rect(id);
        (rect.left, rect.right)
    }

    /// Top and bottom edges.
    fn down(&self, id: impl Into<WidgetId>) -> (f32, f32) {
        let rect = self.rect(id);
        (rect.top, rect.bottom)
    }

    fn preferred(&self, id: impl Into<WidgetId>) -> (f32, f32) {
        let base = self.hud.widget(id).unwrap().base();
        (base.width(), base.height())
    }
}

#[test]
fn a_row_has_sizes_margins_gaps_and_alignment() {
    let mut f = fixture();
    let a = space(&mut f, 100.0, 50.0);
    let b = Spacer::new().with_size(60.0, 40.0).with_margin(5.0);
    let b = f.hud.add(b.with_align(Align::Fill, Align::Center)).unwrap();
    let c = Spacer::new().with_size(20.0, 30.0);
    let c = f.hud.add(c.with_align(Align::End, Align::End)).unwrap();
    let row = f.show(Stack::row().gap(10.0).with(a).with(b).with(c));

    // `a` fills the height.
    assert_eq!(f.rect(a), Rect::new(0.0, 0.0, 100.0, 600.0));
    assert_eq!(f.rect(b), Rect::new(115.0, 280.0, 175.0, 320.0));
    assert_eq!(f.rect(c), Rect::new(190.0, 570.0, 210.0, 600.0));
    assert_eq!(f.preferred(row), (210.0, 50.0));
}

#[test]
fn a_column_has_sizes_margins_gaps_and_alignment() {
    let mut f = fixture();
    let a = space(&mut f, 100.0, 50.0);
    let b = Spacer::new().with_size(60.0, 40.0).with_margin(5.0);
    let b = f.hud.add(b.with_align(Align::Center, Align::Fill)).unwrap();
    let c = Spacer::new().with_size(20.0, 30.0);
    let c = f.hud.add(c.with_align(Align::End, Align::Start)).unwrap();
    let column = f.show(Stack::column().gap(10.0).with(a).with(b).with(c));

    assert_eq!(f.rect(a), Rect::new(0.0, 0.0, 800.0, 50.0));
    assert_eq!(f.rect(b), Rect::new(370.0, 65.0, 430.0, 105.0));
    assert_eq!(f.rect(c), Rect::new(780.0, 120.0, 800.0, 150.0));
    assert_eq!(f.preferred(column), (100.0, 150.0));
}

#[test]
fn an_empty_stack_takes_nothing() {
    let mut f = fixture();
    for stack in [Stack::row(), Stack::column(), Stack::wrapping_row()] {
        let stack = f.hud.add(stack.gap(10.0)).unwrap();
        let after = space(&mut f, 5.0, 5.0);
        f.show(Stack::column().with(stack).with(after));
        assert_eq!(f.preferred(stack), (0.0, 0.0));
        assert_eq!(f.down(after), (0.0, 5.0));
    }
}

#[test]
fn weights_share_what_is_left() {
    let mut f = fixture();
    let a = space(&mut f, 300.0, 10.0);
    let fixed = space(&mut f, 180.0, 10.0);
    let b = Spacer::new().with_size(40.0, 10.0);
    let b = f.hud.add(b.with_align(Align::End, Align::Fill)).unwrap();
    let row = Stack::row().gap(10.0).with_weight(a, 1.0).with(fixed);
    let row = f.show(row.with_weight(b, 2.0));
    // 800 - 180 - 20 = 600, whatever the preferred widths; `b` is at the end of its share.
    assert_eq!(f.across(a), (0.0, 200.0));
    assert_eq!(f.across(fixed), (210.0, 390.0));
    assert_eq!(f.across(b), (760.0, 800.0));

    f.change(row, |r| assert!(r.set_weight(b, 0.0)));
    assert_eq!(f.across(a), (0.0, 560.0));
    assert_eq!(f.across(b), (760.0, 800.0));
    f.change(row, |r| assert!(r.set_weight(a, f32::NAN)));
    assert_eq!(f.across(a), (0.0, 300.0));
    f.change(row, |r| assert!(!r.set_weight(row, 1.0)));

    // Down a column.
    let (top, bottom) = (space(&mut f, 1.0, 1.0), space(&mut f, 1.0, 100.0));
    f.show(Stack::column().with_weight(top, 1.0).with(bottom));
    assert_eq!(f.down(top), (0.0, 500.0));
    assert_eq!(f.down(bottom), (500.0, 600.0));
}

#[test]
fn neighbours_with_weights_meet_at_every_width() {
    let mut f = fixture();
    let parts: Vec<_> = (0..7).map(|_| space(&mut f, 1.0, 1.0)).collect();
    let mut row = Stack::row();
    for (i, &part) in parts.iter().enumerate() {
        row = row.with_weight(part, 1.0 + 0.3 * i as f32);
    }
    f.hud.set_scale(1.7);
    f.show(row);
    for width in 1..1000 {
        f.resize(width, 600);
        assert_eq!(f.rect(parts[0]).left, 0.0);
        for pair in parts.windows(2) {
            assert_eq!(f.rect(pair[0]).right, f.rect(pair[1]).left);
        }
        assert_eq!(f.rect(parts[6]).right, f.hud.size().0);
    }
}

#[test]
fn gone_takes_neither_space_nor_gap_and_invisible_both() {
    let mut f = fixture();
    let [a, b, c] = [(); 3].map(|_| space(&mut f, 50.0, 20.0));
    for stack in [Stack::row(), Stack::column(), Stack::wrapping_row()] {
        let stack = f.show(stack.gap(10.0).with(a).with(b).with(c));
        let start = |f: &Fixture| f.rect(c).left + f.rect(c).top;
        let (all, two) = (start(&f), start(&f) / 2.0);
        let preferred = f.preferred(stack);

        f.set_visibility(b, Visibility::Invisible);
        assert_eq!(start(&f), all);
        assert_eq!(f.preferred(stack), preferred);
        assert!(!f.node_visible(b) && f.node_visible(c));

        f.set_visibility(b, Visibility::Gone);
        assert_eq!(start(&f), two);
        assert!(f.preferred(stack) != preferred);

        // The first one: no gap at the start.
        f.set_visibility(a, Visibility::Gone);
        assert_eq!(start(&f), 0.0);

        f.set_visibility(a, Visibility::Automatic);
        f.set_visibility(b, Visibility::Automatic);
        assert_eq!(start(&f), all);
    }

    // One that is gone has no share.
    f.show(Stack::row().with_weight(a, 1.0).with_weight(b, 3.0));
    assert_eq!(f.across(a), (0.0, 200.0));
    f.set_visibility(b, Visibility::Gone);
    assert_eq!(f.across(a), (0.0, 800.0));
}

#[test]
fn with_too_little_space_sizes_stay_and_shares_are_zero() {
    let mut f = fixture();
    let [a, b] = [(); 2].map(|_| f.hud.add(f.button().with_size(500.0, 400.0)).unwrap());
    let share = space(&mut f, 70.0, 70.0);
    let row = Stack::row().gap(10.0).with(a).with_weight(share, 1.0);
    let row = f.show(row.with(b).with_clips(true));
    assert_eq!(f.across(a), (0.0, 500.0));
    assert_eq!(f.across(share), (510.0, 510.0));
    assert_eq!(f.across(b), (520.0, 1020.0));

    // The stack half as wide as the window: `b` is cut away there.
    let end = space(&mut f, 400.0, 0.0);
    let root = LayoutNswe::new().with(Slot::East, end);
    f.show(root.with(Slot::Center, row));
    assert!(f.click(390.0, 10.0));
    assert!(!f.click(410.0, 10.0));
    assert!(!f.click(600.0, 10.0));
    assert_eq!(f.clicked(), [a]);

    let column = Stack::column().with(a).with_weight(share, 1.0).with(b);
    f.show(column);
    assert_eq!(f.down(share), (400.0, 400.0));
    assert_eq!(f.down(b), (400.0, 800.0));
}

#[test]
fn a_wrapping_row_goes_on_in_the_next_line() {
    let mut f = fixture();
    let cards: Vec<_> = (0..5).map(|_| space(&mut f, 100.0, 40.0)).collect();
    let mut row = Stack::wrapping_row().gap(10.0);
    for &card in &cards {
        row.add(card);
    }
    let row = f.show_at(row, 1000);
    let corners = |f: &Fixture| -> Vec<(f32, f32)> {
        let corner = |&c: &WidgetId<Spacer>| (f.rect(c).left, f.rect(c).top);
        cards.iter().map(corner).collect()
    };
    let line = [0.0, 110.0, 220.0, 330.0, 440.0];
    // Width of the window, widgets in a line, height.
    let cases = [
        (1000, 5, 40.0),
        (540, 5, 40.0),
        (539, 4, 90.0),
        (430, 4, 90.0),
        (429, 3, 90.0),
        (320, 3, 90.0),
        (210, 2, 140.0),
        (209, 1, 240.0),
        (100, 1, 240.0),
        (30, 1, 240.0),
    ];
    for (width, in_line, height) in cases {
        f.resize(width, 600);
        let expected: Vec<_> = (0..5)
            .map(|i| (line[i % in_line], (i / in_line) as f32 * 50.0))
            .collect();
        assert_eq!(corners(&f), expected, "{width}");
        assert_eq!(f.rect(row).height(), height, "{width}");
    }
    // It prefers one line.
    assert_eq!(f.preferred(row), (540.0, 40.0));

    f.change(row, |r| r.set_line_gap(3.0));
    f.resize(210, 600);
    assert_eq!(f.down(cards[4]), (86.0, 126.0));
}

#[test]
fn a_line_is_as_high_as_its_highest_and_aligns_the_others() {
    let mut f = fixture();
    let a = space(&mut f, 100.0, 40.0);
    let b = Spacer::new().with_size(100.0, 20.0);
    let b = f.hud.add(b.with_align(Align::Fill, Align::End)).unwrap();
    let wide = space(&mut f, 300.0, 30.0);
    let c = space(&mut f, 50.0, 10.0);
    let row = Stack::wrapping_row().with(a).with(b).with(wide).with(c);
    let row = f.show_at(row, 220);
    assert_eq!(f.rect(b), Rect::new(100.0, 20.0, 200.0, 40.0));
    // Wider than the line: alone, as wide as it is.
    assert_eq!(f.rect(wide), Rect::new(0.0, 40.0, 300.0, 70.0));
    assert_eq!(f.rect(c), Rect::new(0.0, 70.0, 50.0, 80.0));
    assert_eq!(f.rect(row), Rect::new(0.0, 0.0, 220.0, 80.0));
}

#[test]
fn weights_in_a_wrapping_row_share_their_line() {
    let mut f = fixture();
    let cards: Vec<_> = (0..3).map(|_| space(&mut f, 100.0, 10.0)).collect();
    let mut row = Stack::wrapping_row().gap(10.0);
    for &card in &cards {
        row = row.with_weight(card, 1.0);
    }
    f.show_at(row, 250);
    assert_eq!(f.across(cards[0]), (0.0, 120.0));
    assert_eq!(f.across(cards[1]), (130.0, 250.0));
    assert_eq!(f.rect(cards[2]), Rect::new(0.0, 20.0, 250.0, 30.0));
}

#[test]
fn rounding_does_not_break_a_line() {
    // Sizes that aren't exact, at places that aren't: the space for a line of them is enough.
    let mut f = fixture();
    let before = space(&mut f, 33.3, 1.0);
    let mut row = Stack::wrapping_row().gap(0.1);
    for i in 0..40 {
        row.add(space(&mut f, 1.1 + i as f32 * 0.37, 10.0));
    }
    let row = f.hud.add(row).unwrap();
    f.show(Stack::row().with(before).with(row));
    assert_eq!(f.preferred(row).1, 10.0);
    let last = *f.hud.widget(row).unwrap().children().last().unwrap();
    assert_eq!(f.rect(last).top, 0.0);
}

/// Three cards of 100 × 40 that wrap.
fn cards(f: &mut Fixture) -> (WidgetId<Stack>, [WidgetId<Spacer>; 3]) {
    let cards = [(); 3].map(|_| space(f, 100.0, 40.0));
    let [a, b, c] = cards;
    let row = Stack::wrapping_row().with(a).with(b).with(c);
    (f.hud.add(row).unwrap(), cards)
}

#[test]
fn what_is_under_a_wrapping_row_moves_with_its_height() {
    let mut f = fixture();
    let (row, _) = cards(&mut f);
    let below = space(&mut f, 10.0, 10.0);
    let column = f.hud.add(Stack::column().with(row).with(below)).unwrap();
    // In a column in a row, with a share of the width.
    let side = space(&mut f, 50.0, 10.0);
    f.show(Stack::row().with(side).with_weight(column, 1.0));
    let heights = [(350, 40.0), (349, 80.0), (249, 120.0)];
    for (width, height) in heights {
        f.resize(width, 600);
        assert_eq!(f.down(row), (0.0, height));
        assert_eq!(f.down(below), (height, height + 10.0));
    }

    // In a layout's north and south, between its sides; not while they are gone.
    let foot = cards(&mut f).0;
    let center = space(&mut f, 1.0, 1.0);
    let root = LayoutNswe::new()
        .with(Slot::West, side)
        .with(Slot::North, row)
        .with(Slot::South, foot)
        .with(Slot::Center, center);
    f.show(root);
    for (width, height) in heights {
        f.resize(width, 600);
        assert_eq!(f.down(center), (height, 600.0 - height));
    }
    f.set_visibility(side, Visibility::Gone);
    assert_eq!(f.down(center), (80.0, 520.0));
}

#[test]
fn margins_and_alignment_count_for_the_height_at_a_width() {
    let mut f = fixture();
    let (row, parts) = cards(&mut f);
    let below = space(&mut f, 10.0, 10.0);
    f.change(row, |r| {
        r.base_mut().set_margin(10.0);
        r.base_mut().set_align(Align::Center, Align::Fill);
    });
    f.show(Stack::column().with(row).with(below));
    f.resize(400, 600);
    assert_eq!(f.rect(row), Rect::new(50.0, 10.0, 350.0, 50.0));
    f.resize(319, 600);
    assert_eq!(f.rect(row), Rect::new(10.0, 10.0, 309.0, 90.0));
    assert_eq!(f.rect(parts[2]), Rect::new(10.0, 50.0, 110.0, 90.0));
    assert_eq!(f.rect(below).top, 100.0);
}

#[test]
fn a_scrolling_area_is_as_long_as_its_content_at_its_width() {
    let mut f = fixture();
    let (row, parts) = cards(&mut f);
    let bar = Scrollbar::vertical().with_size(20.0, 20.0);
    let area = f.show(ScrollArea::vertical(row).vertical_bar(bar));
    f.hud.set_window_size(310, 75);
    f.hud.update().unwrap();
    let max = |f: &Fixture| f.hud.get(area).unwrap().scroll().max_position();
    // One line; the scrollbar isn't needed.
    assert_eq!(max(&f), (0.0, 0.0));
    assert_eq!(f.rect(row), Rect::new(0.0, 0.0, 310.0, 75.0));
    // Two lines: the scrollbar takes space, which leaves two in a line.
    f.resize(299, 75);
    assert_eq!(max(&f), (0.0, 5.0));
    assert_eq!(f.rect(row), Rect::new(0.0, 0.0, 279.0, 80.0));
    // Two fit next to each other without the scrollbar, one with it.
    f.resize(210, 75);
    assert_eq!(max(&f), (0.0, 45.0));
    f.change(area, |a| a.scroll_mut().set_position(0.0, 1000.0));
    assert_eq!(f.down(parts[2]), (35.0, 75.0));

    // One that goes across keeps it one line.
    let area = f.show(ScrollArea::horizontal(row));
    assert_eq!(
        f.hud.get(area).unwrap().scroll().max_position(),
        (90.0, 0.0)
    );
}

/// A widget of an app that knows nothing of heights at a width, and one that passes it on.
struct Frame {
    base: WidgetBase,
    content: WidgetId,
    passes_on: bool,
}

impl Widget for Frame {
    fn base(&self) -> &WidgetBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut WidgetBase {
        &mut self.base
    }

    fn children(&self) -> Vec<WidgetId> {
        vec![self.content]
    }

    fn measure(&mut self, cx: &mut LayoutContext) -> Result<()> {
        let content = cx.widget(self.content).unwrap().base();
        let (width, height) = (content.outer_width(), content.outer_height());
        self.base.set_size(width, height);
        Ok(())
    }

    fn height_at(&self, width: f32, cx: &LayoutContext) -> f32 {
        if self.passes_on {
            cx.outer_height_at(self.content, width)
        } else {
            self.base.height()
        }
    }

    fn arrange(&mut self, _cx: &mut LayoutContext) -> Result<Vec<(WidgetId, Rect)>> {
        Ok(vec![(self.content, self.base.rect())])
    }
}

#[test]
fn an_apps_own_widget_can_pass_the_question_on() {
    let mut f = fixture();
    let (row, _) = cards(&mut f);
    let frame = f.hud.add(Frame {
        base: WidgetBase::new(),
        content: row.into(),
        passes_on: false,
    });
    let frame = frame.unwrap();
    f.show(Stack::column().with(frame));
    f.resize(250, 600);
    assert_eq!(f.down(frame), (0.0, 40.0));
    f.change(frame, |w| w.passes_on = true);
    assert_eq!(f.down(frame), (0.0, 80.0));
    // Also without a layout around it that asks.
    f.show_at(Spacer::new(), 250);
    f.change(frame, |w| w.base.set_align(Align::Fill, Align::End));
    f.hud.set_root(Some(frame.into()));
    f.hud.update().unwrap();
    assert_eq!(f.down(frame), (520.0, 600.0));
}

#[test]
fn a_stack_in_itself_does_not_hang() {
    let mut f = fixture();
    let inner = f.hud.add(Stack::column()).unwrap();
    let outer = f.hud.add(Stack::column().with(inner)).unwrap();
    f.hud.get_mut(inner).unwrap().add(outer);
    let area = ScrollArea::vertical(outer);
    f.show(area);
    f.show(LayoutNswe::new().with(Slot::North, inner));
}

#[test]
fn widgets_are_added_inserted_moved_and_removed() {
    let mut f = fixture();
    let [a, b, c, d] = [(); 4].map(|_| space(&mut f, 100.0, 10.0));
    let row = f.show(Stack::row().with(a));
    let order = |f: &Fixture| {
        let mut all: Vec<_> = [a, b, c, d]
            .into_iter()
            .filter(|&w| f.node_visible(w))
            .collect();
        all.sort_by(|x, y| f.rect(*x).left.total_cmp(&f.rect(*y).left));
        for (i, &w) in all.iter().enumerate() {
            assert_eq!(f.rect(w).left, i as f32 * 100.0);
        }
        all
    };
    f.change(row, |r| r.add(c));
    assert_eq!(order(&f), [a, c]);
    f.change(row, |r| r.insert(1, b));
    f.change(row, |r| r.insert(99, d));
    assert_eq!(order(&f), [a, b, c, d]);
    f.change(row, |r| assert!(r.move_to(a, 2)));
    assert_eq!(order(&f), [b, c, a, d]);
    f.change(row, |r| assert!(r.move_to(d, 0)));
    assert_eq!(order(&f), [d, b, c, a]);
    f.change(row, |r| assert!(r.move_to(d, 99)));
    assert_eq!(order(&f), [b, c, a, d]);
    f.change(row, |r| {
        assert!(r.remove(c));
        assert!(!r.remove(c) && !r.move_to(c, 0));
        assert_eq!((r.len(), r.index_of(d), r.index_of(c)), (3, Some(2), None));
    });
    assert_eq!(order(&f), [b, a, d]);
    // It is still in the hud, for another place.
    f.change(row, |r| r.insert(0, c));
    assert_eq!(order(&f), [c, b, a, d]);
    // A widget takes its weight along.
    f.change(row, |r| assert!(r.set_weight(b, 1.0) && r.move_to(b, 3)));
    assert_eq!(f.across(b), (300.0, 800.0));
    f.change(row, |r| r.clear());
    assert!(f.hud.get(row).unwrap().is_empty());
    assert!(order(&f).is_empty());
}

#[test]
fn a_widget_removed_from_the_hud_is_skipped() {
    let mut f = fixture();
    let [a, b, c] = [(); 3].map(|_| space(&mut f, 100.0, 10.0));
    for stack in [Stack::row(), Stack::wrapping_row()] {
        let gone = space(&mut f, 100.0, 10.0);
        let stack = stack.gap(10.0).with(a).with_weight(gone, 1.0).with(c);
        let stack = f.show(stack);
        f.hud.remove(gone).unwrap();
        f.hud.update().unwrap();
        assert_eq!(f.across(c), (110.0, 210.0));
        assert_eq!(f.preferred(stack), (210.0, 10.0));

        // The next one added takes its place in the hud, but not in the stack.
        let other = space(&mut f, 100.0, 10.0);
        assert!(f.hud.get(gone).is_none());
        f.hud.update().unwrap();
        assert!(!f.node_visible(other));
        assert_eq!(f.across(c), (110.0, 210.0));
        f.hud.remove(gone).unwrap();
        assert!(f.hud.get(other).is_some());
        f.change(stack, |s| assert!(s.remove(gone)));
    }
    assert!(f.hud.get(b).is_some());
}

#[test]
fn clicks_reach_the_right_widget() {
    let mut f = fixture();
    let buttons: Vec<_> = (0..6)
        .map(|_| f.hud.add(f.button().with_size(100.0, 50.0)).unwrap())
        .collect();
    let mut wrap = Stack::wrapping_row().gap(10.0);
    for &button in &buttons[..4] {
        wrap.add(button);
    }
    let wrap = f.hud.add(wrap).unwrap();
    let row = Stack::row().with_weight(buttons[4], 1.0);
    let row = f.hud.add(row.with_weight(buttons[5], 1.0)).unwrap();
    let column = f.show(Stack::column().gap(10.0).with(wrap).with(row));
    f.resize(220, 600);

    // Two lines of two, then the row.
    let places = [(50.0, 25.0), (160.0, 25.0), (50.0, 85.0), (160.0, 85.0)];
    let places = places.into_iter().chain([(50.0, 145.0), (160.0, 145.0)]);
    for (i, (x, y)) in places.enumerate() {
        assert!(f.click(x, y));
        assert_eq!(f.clicked(), [buttons[i]]);
    }
    // In the gaps there is nothing.
    assert!(!f.click(105.0, 25.0) && !f.click(50.0, 55.0) && !f.click(50.0, 115.0));

    f.change(column, |c| assert!(c.move_to(row, 0)));
    f.change(wrap, |w| assert!(w.move_to(buttons[3], 0)));
    for (x, y, i) in [(50.0, 25.0, 4), (50.0, 85.0, 3), (160.0, 145.0, 2)] {
        assert!(f.click(x, y));
        assert_eq!(f.clicked(), [buttons[i]]);
    }
}

/// A widget that counts how often it is asked for anything in a layout.
struct Counting {
    base: WidgetBase,
    calls: Arc<AtomicUsize>,
}

impl Widget for Counting {
    fn base(&self) -> &WidgetBase {
        self.calls.fetch_add(1, Ordering::Relaxed);
        &self.base
    }

    fn base_mut(&mut self) -> &mut WidgetBase {
        &mut self.base
    }
}

#[test]
fn the_work_grows_with_the_number_of_widgets_not_its_square() {
    for kind in [Stack::row, Stack::column, Stack::wrapping_row] {
        let calls = [100, 1000].map(|count| {
            let mut f = fixture();
            let calls = Arc::new(AtomicUsize::new(0));
            let mut stack = kind();
            for _ in 0..count {
                let widget = Counting {
                    base: WidgetBase::new(),
                    calls: calls.clone(),
                };
                stack.add(f.hud.add(widget).unwrap());
            }
            let stack = f.hud.add(stack).unwrap();
            f.show(ScrollArea::vertical(stack));
            calls.swap(0, Ordering::Relaxed);
            f.resize(500, 500);
            calls.load(Ordering::Relaxed)
        });
        assert_eq!(calls[1], 10 * calls[0]);
    }
}
