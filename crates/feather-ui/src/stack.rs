use std::ops::Range;

use anyhow::Result;

use crate::rect::Rect;
use crate::widget::{LayoutContext, Widget, WidgetBase, WidgetId};

/// What goes over the end of a line by less than this (UI units) fits: a rounding error.
const FITS: f32 = 0.01;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Row,
    Column,
    WrappingRow,
}

/// A layout of any number of widgets in order: next to each other (`row`), under each other
/// (`column`), or next to each other and on in the next line (`wrapping_row`).
///
/// ```ignore
/// let bar = Stack::row().gap(8.0).with(back).with_weight(title, 1.0).with(menu);
/// let cards = Stack::wrapping_row().gap(12.0);
/// ```
///
/// **Along the stack** each widget gets its preferred size with its margin. Those with a weight
/// share what the others leave instead, in proportion to their weights; their preferred size
/// doesn't count then. **Across** it each has the whole stack (in a wrapping row, the line, which is
/// as high as its highest widget), and is placed there by its own alignment.
///
/// Widgets that take no space (`Visibility::Gone`), or are no longer in the hud, are skipped, with
/// their gap. With too little space the widgets keep their size and go past the end, where
/// `set_clips` cuts them; those with a weight get nothing.
///
/// Its preferred size is worked out from the widgets it holds, so `with_size` has no effect on it.
/// It is the size at which each has its own, also those with a weight. A wrapping row prefers to be
/// one line; how high it is at another width, it tells in `Widget::height_at`.
pub struct Stack {
    base: WidgetBase,
    kind: Kind,
    /// Between widgets, and between the lines of a wrapping row (`None`: the same).
    gap: f32,
    line_gap: Option<f32>,
    /// The widgets with their weights; zero: the preferred size.
    held: Vec<(WidgetId, f32)>,
}

/// A widget to place: its outer size along the stack, and its weight.
#[derive(Clone, Copy, Debug)]
struct Item {
    id: WidgetId,
    size: f32,
    weight: f32,
}

impl Stack {
    /// Widgets next to each other, from the left.
    pub fn row() -> Self {
        Self::new(Kind::Row)
    }

    /// Widgets under each other, from the top.
    pub fn column() -> Self {
        Self::new(Kind::Column)
    }

    /// Widgets next to each other, as many as fit, then on in the next line, from the top. A widget
    /// wider than the line has one of its own, and goes past its end.
    ///
    /// Each line is a row of its own: widgets with a weight count with their preferred width when it
    /// is filled, then share what the others leave in it.
    pub fn wrapping_row() -> Self {
        Self::new(Kind::WrappingRow)
    }

    fn new(kind: Kind) -> Self {
        Self {
            base: WidgetBase::new(),
            kind,
            gap: 0.0,
            line_gap: None,
            held: Vec::new(),
        }
    }

    /// The space between two widgets (default 0), besides their margins; also between the lines of
    /// a wrapping row, unless `line_gap` says otherwise.
    pub fn gap(mut self, gap: f32) -> Self {
        self.set_gap(gap);
        self
    }

    pub fn set_gap(&mut self, gap: f32) {
        self.gap = gap;
    }

    /// The space between the lines of a wrapping row.
    pub fn line_gap(mut self, gap: f32) -> Self {
        self.set_line_gap(gap);
        self
    }

    pub fn set_line_gap(&mut self, gap: f32) {
        self.line_gap = Some(gap);
    }

    /// `add`, for building stacks.
    pub fn with(mut self, widget: impl Into<WidgetId>) -> Self {
        self.add(widget);
        self
    }

    /// Adds a widget that shares the space left (see `set_weight`), for building stacks.
    pub fn with_weight(mut self, widget: impl Into<WidgetId>, weight: f32) -> Self {
        self.held.push((widget.into(), valid_weight(weight)));
        self
    }

    /// Adds a widget at the end.
    pub fn add(&mut self, widget: impl Into<WidgetId>) {
        self.held.push((widget.into(), 0.0));
    }

    /// Adds a widget before the one at `index`; at the end, if there is none.
    pub fn insert(&mut self, index: usize, widget: impl Into<WidgetId>) {
        let index = index.min(self.held.len());
        self.held.insert(index, (widget.into(), 0.0));
    }

    /// Takes a widget out. It stays in the hud, out of the tree. Returns whether it was there.
    pub fn remove(&mut self, widget: impl Into<WidgetId>) -> bool {
        let index = self.index_of(widget);
        index.map(|index| self.held.remove(index)).is_some()
    }

    /// Takes all widgets out.
    pub fn clear(&mut self) {
        self.held.clear();
    }

    /// Moves a widget so that it is at `index` afterwards, or at the end if that is beyond it. It
    /// keeps its weight. Returns whether it was there.
    pub fn move_to(&mut self, widget: impl Into<WidgetId>, index: usize) -> bool {
        let Some(from) = self.index_of(widget) else {
            return false;
        };
        let held = self.held.remove(from);
        self.held.insert(index.min(self.held.len()), held);
        true
    }

    /// Lets a widget share the space the others leave, by its weight: with 2 it gets twice as much
    /// as with 1. With 0 it has its preferred size. Returns whether it was there.
    pub fn set_weight(&mut self, widget: impl Into<WidgetId>, weight: f32) -> bool {
        let Some(index) = self.index_of(widget) else {
            return false;
        };
        self.held[index].1 = valid_weight(weight);
        true
    }

    /// Where a widget is, counting those that take no space.
    pub fn index_of(&self, widget: impl Into<WidgetId>) -> Option<usize> {
        let widget = widget.into();
        // From the end: what was just added is found at once.
        self.held.iter().rposition(|(id, _)| *id == widget)
    }

    pub fn len(&self) -> usize {
        self.held.len()
    }

    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    /// The widgets that take space, with what `size` says of each.
    fn items(&self, cx: &LayoutContext, size: impl Fn(&dyn Widget, WidgetId) -> f32) -> Vec<Item> {
        let item = |&(id, weight): &(WidgetId, f32)| {
            let widget = cx.widget(id).filter(|w| w.takes_space())?;
            let size = size(widget, id);
            Some(Item { id, size, weight })
        };
        self.held.iter().filter_map(item).collect()
    }

    fn items_by_width(&self, cx: &LayoutContext) -> Vec<Item> {
        self.items(cx, |w, _| w.base().outer_width())
    }

    fn items_by_height(&self, cx: &LayoutContext, width: f32) -> Vec<Item> {
        self.items(cx, |_, id| cx.outer_height_at(id, width))
    }

    /// The lines of a row in `width`: all in one, unless it wraps.
    fn lines(&self, items: &[Item], width: f32) -> Vec<Range<usize>> {
        if self.kind != Kind::WrappingRow {
            return std::iter::once(0..items.len()).collect();
        }
        let mut lines = Vec::new();
        let (mut start, mut used) = (0, 0.0);
        for (i, item) in items.iter().enumerate() {
            let with_item = used + self.gap + item.size;
            if i == start {
                used = item.size;
            } else if with_item <= width + FITS {
                used = with_item;
            } else {
                lines.push(start..i);
                (start, used) = (i, item.size);
            }
        }
        if start < items.len() {
            lines.push(start..items.len());
        }
        lines
    }

    fn between_lines(&self) -> f32 {
        self.line_gap.unwrap_or(self.gap)
    }
}

fn valid_weight(weight: f32) -> f32 {
    if weight.is_finite() {
        weight.max(0.0)
    } else {
        0.0
    }
}

/// The size along the stack at which every item has at least its own.
fn needed(items: &[Item], gap: f32) -> f32 {
    let weights: f32 = items.iter().map(|i| i.weight).sum();
    let (mut fixed, mut share) = (0.0, 0f32);
    for item in items {
        if item.weight > 0.0 {
            share = share.max(item.size / item.weight);
        } else {
            fixed += item.size;
        }
    }
    fixed + weights * share + gap * items.len().saturating_sub(1) as f32
}

/// Where each item begins and ends in `start..end`. Each edge is worked out from everything before
/// it, not added to the edge before, and is the same number for both neighbours: they meet, and the
/// last item with a weight ends where the space does.
fn spans(items: &[Item], gap: f32, start: f32, end: f32) -> Vec<(f32, f32)> {
    let (start, end, gap) = (start as f64, end as f64, gap as f64);
    let weights: f64 = items.iter().map(|i| i.weight as f64).sum();
    let fixed: f64 = items
        .iter()
        .filter(|i| i.weight == 0.0)
        .map(|i| i.size as f64)
        .sum();
    let gaps = gap * items.len().saturating_sub(1) as f64;
    let left = (end - start - fixed - gaps).max(0.0);

    let (mut fixed, mut weight) = (0.0, 0.0);
    let edge = |fixed: f64, weight: f64| {
        let shared = if weight > 0.0 {
            left * (weight / weights)
        } else {
            0.0
        };
        (start + fixed + shared) as f32
    };
    let mut spans = Vec::with_capacity(items.len());
    for item in items {
        let from = edge(fixed, weight);
        if item.weight > 0.0 {
            weight += item.weight as f64;
        } else {
            fixed += item.size as f64;
        }
        spans.push((from, edge(fixed, weight)));
        fixed += gap;
    }
    spans
}

/// The height of a line whose items are at `spans`.
fn line_height(items: &[Item], spans: &[(f32, f32)], cx: &LayoutContext) -> f32 {
    items
        .iter()
        .zip(spans)
        .map(|(item, (left, right))| cx.outer_height_at(item.id, right - left))
        .fold(0.0, f32::max)
}

impl Widget for Stack {
    fn base(&self) -> &WidgetBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut WidgetBase {
        &mut self.base
    }

    fn children(&self) -> Vec<WidgetId> {
        self.held.iter().map(|(id, _)| *id).collect()
    }

    fn measure(&mut self, cx: &mut LayoutContext) -> Result<()> {
        let items = self.items_by_width(cx);
        let width = match self.kind {
            Kind::Column => items.iter().map(|i| i.size).fold(0.0, f32::max),
            Kind::Row | Kind::WrappingRow => needed(&items, self.gap),
        };
        let height = self.height_at(width, cx);
        self.base.set_size(width, height);
        Ok(())
    }

    fn height_at(&self, width: f32, cx: &LayoutContext) -> f32 {
        if self.kind == Kind::Column {
            return needed(&self.items_by_height(cx, width), self.gap);
        }
        let items = self.items_by_width(cx);
        let lines = self.lines(&items, width);
        let gaps = self.between_lines() * lines.len().saturating_sub(1) as f32;
        let height = |line: Range<usize>| {
            let items = &items[line];
            line_height(items, &spans(items, self.gap, 0.0, width), cx)
        };
        lines.into_iter().map(height).sum::<f32>() + gaps
    }

    fn arrange(&mut self, cx: &mut LayoutContext) -> Result<Vec<(WidgetId, Rect)>> {
        let rect = self.base.rect();
        if self.kind == Kind::Column {
            let items = self.items_by_height(cx, rect.width());
            let spans = spans(&items, self.gap, rect.top, rect.bottom);
            let place = |(top, bottom)| Rect::new(rect.left, top, rect.right, bottom);
            let places = spans.into_iter().map(place);
            return Ok(items.iter().map(|i| i.id).zip(places).collect());
        }
        let items = self.items_by_width(cx);
        let mut places = Vec::with_capacity(items.len());
        let mut top = rect.top;
        for line in self.lines(&items, rect.width()) {
            let items = &items[line];
            let spans = spans(items, self.gap, rect.left, rect.right);
            let bottom = match self.kind {
                Kind::WrappingRow => top + line_height(items, &spans, cx),
                _ => rect.bottom,
            };
            for (item, (left, right)) in items.iter().zip(spans) {
                places.push((item.id, Rect::new(left, top, right, bottom)));
            }
            top = bottom + self.between_lines();
        }
        Ok(places)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(sizes: &[(f32, f32)]) -> Vec<Item> {
        let item = |(i, &(size, weight)): (usize, &(f32, f32))| Item {
            id: WidgetId::<Stack>::new(i, 0).untyped(),
            size,
            weight,
        };
        sizes.iter().enumerate().map(item).collect()
    }

    #[test]
    fn shared_edges_are_the_same_number_at_any_size() {
        let items = items(&[(0.0, 1.0), (7.3, 0.0), (0.0, 0.7), (0.0, 3.1), (0.0, 1.0)]);
        for i in 0..5000 {
            let (start, end) = (i as f32 * 0.137, i as f32 * 0.137 + i as f32 * 0.731);
            let spans = spans(&items, 0.0, start, end);
            assert_eq!(spans[0].0, start);
            for pair in spans.windows(2) {
                assert_eq!(pair[0].1, pair[1].0);
                assert!(pair[0].0 <= pair[0].1);
            }
            if end - start > 7.3 {
                assert_eq!(spans[4].1, end);
            }
        }
    }

    #[test]
    fn needed_is_enough_for_every_share() {
        // The second asks for 30 a unit of weight, so the first gets 60.
        let items = items(&[(10.0, 2.0), (30.0, 1.0), (5.0, 0.0)]);
        let needed = needed(&items, 4.0);
        assert_eq!(needed, 103.0);
        let spans = spans(&items, 4.0, 0.0, needed);
        assert_eq!(spans, [(0.0, 60.0), (64.0, 94.0), (98.0, 103.0)]);
    }
}
