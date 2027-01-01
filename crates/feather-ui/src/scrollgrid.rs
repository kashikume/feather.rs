use std::ops::Range;

use anyhow::Result;
use winit::keyboard::KeyCode;

use crate::focus::KeyInput;
use crate::rect::Rect;
use crate::scroll::{scrolling_builder, scrolling_widget, DragScroll, Scroll};
use crate::scrollbar::Scrollbar;
use crate::widget::{EventContext, LayoutContext, UiEvent, Widget, WidgetBase, WidgetId};

/// How many rows above and below the view have widgets too: an input that scrolls comes before
/// the frame that fills the rows it brought into view.
const ROWS_AROUND: usize = 1;

/// A widget of the grid and the item it shows.
#[derive(Clone, Copy, Debug)]
struct Slot {
    widget: WidgetId,
    /// `None`: it showed an item that is gone. An item out of view keeps its widget until another
    /// item needs it.
    item: Option<usize>,
    /// The item changed: the app has to set the widget up again.
    stale: bool,
}

/// Which item is at the top of the view, and how far the view's top is below the item's.
#[derive(Clone, Copy, Debug, Default)]
struct Anchor {
    item: usize,
    offset: f32,
    /// The position this was taken from, or last turned into.
    position: f32,
    /// The content ended before the item could be at the top: it is further down in the view.
    short: bool,
}

/// The items and the space around them.
#[derive(Clone, Copy, Debug)]
struct Items {
    count: usize,
    width: f32,
    height: f32,
    gap: f32,
    padding: f32,
}

impl Items {
    fn row_height(&self) -> f32 {
        self.height + self.gap
    }

    /// How they stand in a view `width` wide.
    fn grid_in(&self, width: f32) -> Grid {
        let width = (width - 2.0 * self.padding).max(0.0);
        let columns = ((width + self.gap) / (self.width + self.gap)).floor();
        let columns = (columns as usize).max(1);
        let gaps = (columns - 1) as f32 * self.gap;
        Grid {
            columns,
            cell_width: (width - gaps) / columns as f32,
        }
    }

    fn content_height(&self, grid: Grid) -> f32 {
        let rows = self.count.div_ceil(grid.columns);
        let gaps = rows.saturating_sub(1) as f32 * self.gap;
        2.0 * self.padding + rows as f32 * self.height + gaps
    }

    /// An item's place in the content.
    fn rect(&self, item: usize, grid: Grid) -> Rect {
        let (row, column) = (item / grid.columns, item % grid.columns);
        Rect::from_size(
            self.padding + column as f32 * (grid.cell_width + self.gap),
            self.padding + row as f32 * self.row_height(),
            grid.cell_width,
            self.height,
        )
    }
}

/// How the items stand, for one width of the view.
#[derive(Clone, Copy, Debug)]
struct Grid {
    columns: usize,
    cell_width: f32,
}

/// A long list of items of one size, one or several in a row, moved up and down by finger, wheel
/// and scrollbar. Only the items in view, and a row above and below, have widgets, so it costs the
/// same with a hundred items as with thousands.
///
/// The grid knows how many items there are and how large one is. The app makes the widgets, when
/// asked: every frame, after `Hud::advance`, it calls `Hud::fill`, which asks for each item that
/// came into view and offers the widget of one that left it.
///
/// As many items stand in a row as have room at the width they were given, but at least one. They
/// share the row's width, so a widget aligned with `Align::Fill` gets wider than that, and one with
/// `Align::Center` keeps its size.
///
/// When the width or the number of items changes, the item at the top of the view stays there, as
/// far as there is content below it. So tell the grid *where* items came and went (`insert_items`,
/// `remove_items`).
///
/// With the keyboard the grid is one stop of Tab. While it has the focus the arrows go from item to
/// item (`focused_item`), also to those out of view, and Enter reports the item
/// (`UiEvent::ItemActivated`). Left and Right only where several items stand in a row. Tab then goes to
/// the widgets inside that item, and after them past the grid.
pub struct ScrollGrid {
    base: WidgetBase,
    scroll: Scroll,
    items: Items,
    slots: Vec<Slot>,
    /// As of the last layout.
    grid: Option<Grid>,
    anchor: Anchor,
    /// The items that should have widgets, as of the last layout.
    wanted: Range<usize>,
    /// Whether they all have one that is up to date.
    filled: bool,
    show_item: Option<usize>,
    /// The item the keyboard works on, once there was one, and whether the grid has the focus.
    current: Option<usize>,
    focused: bool,
}

impl ScrollGrid {
    /// `count` items, as many in a row as fit when each is at least `item_width` wide.
    pub fn new(count: usize, item_width: f32, item_height: f32) -> Self {
        Self {
            base: WidgetBase::new(),
            scroll: Scroll::new(false, true),
            items: Items {
                count,
                width: item_width.max(1.0),
                height: item_height.max(1.0),
                gap: 0.0,
                padding: 0.0,
            },
            slots: Vec::new(),
            grid: None,
            anchor: Anchor::default(),
            wanted: 0..0,
            filled: true,
            show_item: None,
            current: None,
            focused: false,
        }
    }

    /// `count` items under each other, each as wide as the view.
    pub fn rows(count: usize, item_height: f32) -> Self {
        Self::new(count, f32::INFINITY, item_height)
    }

    /// Space between the items, across and down.
    pub fn gap(mut self, gap: f32) -> Self {
        self.items.gap = gap.max(0.0);
        self
    }

    /// Space between the items and the edges of the content.
    pub fn padding(mut self, padding: f32) -> Self {
        self.items.padding = padding.max(0.0);
        self
    }

    scrolling_builder!();

    /// How many items there are.
    pub fn count(&self) -> usize {
        self.items.count
    }

    /// Changes the number of items by adding or removing some at the end.
    pub fn set_count(&mut self, count: usize) {
        if count > self.items.count {
            self.insert_items(self.items.count, count - self.items.count);
        } else {
            self.remove_items(count..self.items.count);
        }
    }

    /// `count` items came in before item `at` (or at the end). The others keep their widgets, and
    /// the view stays where it was among them.
    pub fn insert_items(&mut self, at: usize, count: usize) {
        self.before_change();
        let at = at.min(self.items.count);
        // Into an empty grid, or after everything: nothing in view moves.
        if at < self.items.count && at <= self.anchor.item {
            self.anchor.item += count;
        }
        self.current = self.current.map(|i| if i >= at { i + count } else { i });
        self.items.count += count;
        for slot in &mut self.slots {
            slot.item = slot.item.map(|i| if i >= at { i + count } else { i });
        }
        self.filled = false;
    }

    /// The items in `range` are gone. The others keep their widgets, and the view stays where it
    /// was among them.
    pub fn remove_items(&mut self, range: Range<usize>) {
        self.before_change();
        let range = range.start.min(self.items.count)..range.end.min(self.items.count);
        if range.is_empty() {
            return;
        }
        // Where item `i` is then; of those removed, the one after them.
        let moved = |i: usize| i - (i.clamp(range.start, range.end) - range.start);
        self.anchor.item = moved(self.anchor.item);
        self.items.count -= range.len();
        // The last one, if none came after them.
        let last = self.items.count.checked_sub(1);
        self.current = self.current.and_then(|i| Some(moved(i).min(last?)));
        for slot in &mut self.slots {
            slot.item = slot.item.filter(|i| !range.contains(i)).map(moved);
        }
        self.filled = false;
    }

    /// The items are others now, `count` of them (another search, another order): every widget is
    /// set up again. The position stays, as far as it is in range. What the user was doing with an
    /// item, e.g. pressing its button, ends.
    pub fn reset(&mut self, count: usize) {
        self.before_change();
        self.items.count = count;
        self.current = None;
        for slot in &mut self.slots {
            slot.item = None;
        }
        self.filled = false;
    }

    /// Item `item` looks different now: if it has a widget, `Hud::fill` asks to set it up again.
    pub fn refresh_item(&mut self, item: usize) {
        for slot in &mut self.slots {
            if slot.item == Some(item) {
                slot.stale = true;
                self.filled = false;
            }
        }
    }

    /// Scrolls at the next layout just so far that the item is wholly in view. Not reported as an
    /// event.
    pub fn show_item(&mut self, item: usize) {
        self.scroll.stop();
        self.show_item = Some(item);
    }

    /// The item the arrows go on from and Enter reports: the last one they went to, else the first
    /// in view. `None` if there are no items.
    pub fn focused_item(&self) -> Option<usize> {
        let last = self.items.count.checked_sub(1)?;
        Some(
            self.current
                .unwrap_or_else(|| self.first_in_view())
                .min(last),
        )
    }

    /// Makes `item` the one the keyboard works on. It gives the grid no focus (`Hud::set_focus`), and
    /// doesn't scroll (`show_item`).
    pub fn set_focused_item(&mut self, item: usize) {
        self.current = (item < self.items.count).then_some(item);
    }

    /// The first item wholly in view, or else the first one in view.
    fn first_in_view(&self) -> usize {
        let view = self.items_in_view();
        let (Some(grid), position) = (self.grid, self.scroll.position().1) else {
            return 0;
        };
        let cut = self.items.rect(view.start, grid).top < position - 1.0;
        let next = view.start + grid.columns;
        if cut && next < view.end {
            next
        } else {
            view.start
        }
    }

    /// The items at least partly in view, as of the last layout.
    pub fn items_in_view(&self) -> Range<usize> {
        self.items_near(0)
    }

    /// How many items stand in a row, as of the last layout.
    pub fn columns(&self) -> usize {
        self.grid.map_or(1, |g| g.columns)
    }

    /// The widgets the app gave the grid, also those waiting for another item.
    pub fn widgets(&self) -> impl Iterator<Item = WidgetId> + '_ {
        self.slots.iter().map(|s| s.widget)
    }

    /// The widget showing `item`, if it has one.
    pub fn widget_of(&self, item: usize) -> Option<WidgetId> {
        let slot = self.slots.iter().find(|s| s.item == Some(item))?;
        Some(slot.widget)
    }

    /// The item that `widget`, one the app gave the grid, shows. `Hud::item_of` also finds it for a
    /// widget inside of it, such as a button.
    pub fn item_of(&self, widget: WidgetId) -> Option<usize> {
        self.slots.iter().find(|s| s.widget == widget)?.item
    }

    /// The items in the rows in view and `around` more above and below.
    fn items_near(&self, around: usize) -> Range<usize> {
        let Some(grid) = self.grid else {
            return 0..0;
        };
        let items = &self.items;
        let top = self.scroll.position().1 - items.padding;
        let bottom = top + self.scroll.view().height();
        // A row's gap is below it, and isn't the item.
        let first = ((top + items.gap) / items.row_height()).floor().max(0.0) as usize;
        let end = (bottom / items.row_height()).ceil().max(0.0) as usize;
        let item = |row: usize| (row * grid.columns).min(items.count);
        item(first.saturating_sub(around))..item(end + around)
    }

    /// Whether the view was moved since the anchor was taken.
    fn was_moved(&self) -> bool {
        self.scroll.position().1 != self.anchor.position
    }

    /// Takes the first item in the row at the view's top as the one to keep there.
    ///
    /// Only when the view was moved: else the old one stays, though another may be first in its
    /// row by now. So making the window narrower and wider again leads back to the same place, and
    /// items coming in one by one above the view move it down a row once they fill one.
    fn take_anchor(&mut self) {
        let Some(grid) = self.grid else {
            return;
        };
        let position = self.scroll.position().1;
        let top = position - self.items.padding;
        let row = (top / self.items.row_height()).floor().max(0.0) as usize;
        self.anchor = Anchor {
            item: (row * grid.columns).min(self.items.count.saturating_sub(1)),
            offset: top - row as f32 * self.items.row_height(),
            position,
            short: false,
        };
    }

    /// Items are about to come or go: what is at the view's top now has to stay there.
    fn before_change(&mut self) {
        if self.was_moved() || self.anchor.short {
            self.take_anchor();
        }
    }

    /// The items `Hud::fill` has to ask the app for, each with its widget if that only has to be
    /// set up again. `None` at once when nothing changed since it asked for all.
    pub(crate) fn missing(&self) -> Option<Vec<(usize, Option<WidgetId>)>> {
        if self.filled {
            return None;
        }
        let missing = |item: usize| match self.slots.iter().find(|s| s.item == Some(item)) {
            Some(slot) if slot.stale => Some((item, Some(slot.widget))),
            Some(_) => None,
            None => Some((item, None)),
        };
        Some(self.wanted.clone().filter_map(missing).collect())
    }

    /// The widgets no item in view needs.
    pub(crate) fn spare(&self) -> Vec<WidgetId> {
        let spare = |s: &&Slot| s.item.is_none_or(|i| !self.wanted.contains(&i));
        self.slots.iter().filter(spare).map(|s| s.widget).collect()
    }

    /// `widget` is about to be set up for another item.
    pub(crate) fn release(&mut self, widget: WidgetId) {
        for slot in &mut self.slots {
            if slot.widget == widget {
                slot.item = None;
            }
        }
    }

    /// `widget` shows `item` now, in the place of `old` if it isn't that.
    pub(crate) fn bind(&mut self, item: usize, old: Option<WidgetId>, widget: WidgetId) {
        let old = old.unwrap_or(widget);
        self.slots.retain(|s| s.widget != old && s.widget != widget);
        self.slots.push(Slot {
            widget,
            item: Some(item),
            stale: false,
        });
    }

    pub(crate) fn set_filled(&mut self) {
        self.filled = true;
    }
}

impl Widget for ScrollGrid {
    scrolling_widget!();

    fn takes_focus(&self) -> bool {
        self.items.count > 0
    }

    /// The item's, whether it has a widget or not.
    fn focus_rect(&self) -> Rect {
        let (Some(grid), Some(item)) = (self.grid, self.focused_item()) else {
            return self.base.rect();
        };
        let (rect, view) = (self.items.rect(item, grid), self.scroll.view());
        let top = view.top + rect.top - self.scroll.position().1;
        Rect::from_size(view.left + rect.left, top, rect.width(), rect.height())
    }

    fn focus_changed(&mut self, focused: bool, _cx: &mut EventContext) -> Result<()> {
        self.focused = focused;
        if focused {
            self.current = self.focused_item();
        }
        Ok(())
    }

    fn key_pressed(&mut self, input: &KeyInput, cx: &mut EventContext) -> Result<bool> {
        let Some(item) = self.focused_item().filter(|_| !input.has_modifier()) else {
            return Ok(false);
        };
        let (columns, count) = (self.columns(), self.items.count);
        let last_row = (count - 1) / columns;
        let to = match input.key {
            KeyCode::Enter | KeyCode::NumpadEnter => {
                if !input.repeat {
                    let widget = cx.id();
                    cx.emit(UiEvent::ItemActivated { widget, item });
                }
                return Ok(true);
            }
            KeyCode::ArrowUp => item.checked_sub(columns).unwrap_or(item),
            // The last row may be shorter.
            KeyCode::ArrowDown if item / columns < last_row => (item + columns).min(count - 1),
            KeyCode::ArrowDown => item,
            KeyCode::ArrowLeft if columns > 1 => item.saturating_sub(1),
            KeyCode::ArrowRight if columns > 1 => (item + 1).min(count - 1),
            _ => return Ok(false),
        };
        self.current = Some(to);
        cx.request_layout();
        Ok(true)
    }

    /// Also widgets out of view, which don't get a place and so aren't shown.
    fn children(&self) -> Vec<WidgetId> {
        self.widgets().collect()
    }

    fn arrange(&mut self, cx: &mut LayoutContext) -> Result<Vec<(WidgetId, Rect)>> {
        let moved = self.was_moved();
        if moved {
            self.take_anchor();
        }
        let (rect, items) = (self.base.rect(), self.items);
        self.scroll.fit(rect, |width, _| {
            (width, items.content_height(items.grid_in(width)))
        });
        let view = self.scroll.view();
        let grid = items.grid_in(view.width());
        // Before the first layout there is nothing to keep: the position is the app's.
        let first_time = self.grid.replace(grid).is_none();
        if !first_time {
            let top = items.rect(self.anchor.item, grid).top;
            self.scroll.keep_at(top + self.anchor.offset);
        }
        let show = self.show_item.take().filter(|&i| i < items.count);
        if let Some(item) = show {
            self.scroll.show(items.rect(item, grid));
        }
        let kept = self.scroll.position().1;
        self.scroll.settle(rect, cx)?;
        let position = self.scroll.position().1;
        let short = position != kept;
        if first_time || show.is_some() || (short && moved) {
            self.take_anchor();
        } else {
            self.anchor.position = position;
            self.anchor.short = short;
        }

        if self.focused {
            // After a reset: it is to stay when the grid is scrolled.
            self.current = self.focused_item();
        }
        let wanted = self.items_near(ROWS_AROUND);
        if wanted != self.wanted {
            self.wanted = wanted;
            self.filled = false;
        }
        let place = |slot: &Slot| {
            let item = slot.item.filter(|i| self.wanted.contains(i))?;
            let rect = items.rect(item, grid);
            let (left, top) = (view.left + rect.left, view.top + rect.top - position);
            let space = Rect::from_size(left, top, rect.width(), rect.height());
            Some((slot.widget, space))
        };
        Ok(self.slots.iter().filter_map(place).collect())
    }
}
