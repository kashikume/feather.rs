//! Menus: what is in them (`Menu`), what they look like (`MenuLook`), and the widgets that show a level
//! of one (`MenuList`) and the titles of a bar (`MenuBar`). How they open and close is in `menus.rs`.

use std::ops::Range;

use anyhow::Result;
use feather::clip::ClipRect;
use feather::math::{Vec2, Vec4};
use feather::scene::Scene;
use feather::text::TextBuilder;
use winit::keyboard::KeyCode;

use crate::button::{cut_label, set_color};
use crate::focus::KeyInput;
use crate::label::Label;
use crate::rect::Rect;
use crate::scroll::Scroll;
use crate::scrollbar::Scrollbar;
use crate::widget::{quad_transform, EventContext, LayoutContext, Widget, WidgetBase, WidgetId};

const BACKGROUND_Z: f32 = -0.05;

/// A row of a menu: a text, and maybe an icon, a check mark and the text of a shortcut.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuRow {
    pub(crate) id: usize,
    pub(crate) text: String,
    icon: String,
    shortcut: String,
    checked: Option<bool>,
    pub(crate) enabled: bool,
}

impl MenuRow {
    /// A row that can be chosen. `id` is the app's, e.g. the number of a command; each row of a menu, and
    /// of its submenus, has another one.
    pub fn new(id: usize, text: impl Into<String>) -> Self {
        Self {
            id,
            text: text.into(),
            icon: String::new(),
            shortcut: String::new(),
            checked: None,
            enabled: true,
        }
    }

    /// The icon before the text: a character of the font of `MenuLook::icons`.
    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = icon.into();
        self
    }

    /// The text at the right that tells the shortcut. Only shown: the key is the app's.
    pub fn shortcut(mut self, shortcut: impl Into<String>) -> Self {
        self.shortcut = shortcut.into();
        self
    }

    /// Whether it has a check mark. A menu keeps room for it if any of its rows says so, also with `false`.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }

    /// Whether it can be chosen, or its submenu opened (default: yes).
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Entry {
    Row(MenuRow, Option<Menu>),
    Separator,
}

impl Entry {
    pub(crate) fn row(&self) -> Option<&MenuRow> {
        match self {
            Entry::Row(row, _) => Some(row),
            Entry::Separator => None,
        }
    }

    pub(crate) fn submenu(&self) -> Option<&Menu> {
        match self {
            Entry::Row(_, submenu) => submenu.as_ref(),
            Entry::Separator => None,
        }
    }

    fn enabled_id(&self) -> Option<usize> {
        self.row().filter(|row| row.enabled).map(|row| row.id)
    }
}

/// What is in a menu: rows, separators and submenus, from the top down. Given to `Hud::add_menu`.
///
/// For a `MenuBar` the rows are the titles, each with its menu as the submenu. The same menu can be opened as a
/// panel (`Hud::open_menu_panel`), where the titles are the first rows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Menu {
    pub(crate) entries: Vec<Entry>,
}

impl Menu {
    pub fn new() -> Self {
        Self::default()
    }

    /// `add`, for building menus.
    pub fn row(mut self, row: MenuRow) -> Self {
        self.add(row);
        self
    }

    /// `add_submenu`, for building menus.
    pub fn submenu(mut self, row: MenuRow, menu: Menu) -> Self {
        self.add_submenu(row, menu);
        self
    }

    /// `add_separator`, for building menus.
    pub fn separator(mut self) -> Self {
        self.add_separator();
        self
    }

    /// Adds a row at the end.
    pub fn add(&mut self, row: MenuRow) {
        self.entries.push(Entry::Row(row, None));
    }

    /// Adds a row that opens `menu`.
    pub fn add_submenu(&mut self, row: MenuRow, menu: Menu) {
        self.entries.push(Entry::Row(row, Some(menu)));
    }

    /// Adds a line between rows.
    pub fn add_separator(&mut self) {
        self.entries.push(Entry::Separator);
    }

    /// Removes all rows.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// The row with an id, here or in a submenu, to change or replace it.
    pub fn row_mut(&mut self, id: usize) -> Option<&mut MenuRow> {
        self.entry_mut(id).map(|(row, _)| row)
    }

    /// The submenu of the row with an id, e.g. to fill it again.
    pub fn submenu_mut(&mut self, id: usize) -> Option<&mut Menu> {
        self.entry_mut(id)?.1.as_mut()
    }

    fn entry_mut(&mut self, id: usize) -> Option<(&mut MenuRow, &mut Option<Menu>)> {
        for entry in &mut self.entries {
            let Entry::Row(row, submenu) = entry else {
                continue;
            };
            if row.id == id {
                return Some((row, submenu));
            }
            if let Some(found) = submenu.as_mut().and_then(|menu| menu.entry_mut(id)) {
                return Some(found);
            }
        }
        None
    }

    /// The row with an id, here or in a submenu.
    pub fn get_row(&self, id: usize) -> Option<&MenuRow> {
        self.entries.iter().find_map(|entry| match entry {
            Entry::Row(row, _) if row.id == id => Some(row),
            entry => entry.submenu()?.get_row(id),
        })
    }

    /// The entry with an id, only here.
    pub(crate) fn entry(&self, id: usize) -> Option<&Entry> {
        let is_it = |e: &&Entry| e.row().is_some_and(|row| row.id == id);
        self.entries.iter().find(is_it)
    }
}

impl MenuRow {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn is_checked(&self) -> bool {
        self.checked == Some(true)
    }

    /// Changes the text. Returns whether it was another one; so for the next ones.
    pub(crate) fn set_text(&mut self, text: &str) -> bool {
        let changed = self.text != text;
        if changed {
            self.text = text.to_string();
        }
        changed
    }

    pub(crate) fn set_icon(&mut self, icon: &str) -> bool {
        let changed = self.icon != icon;
        if changed {
            self.icon = icon.to_string();
        }
        changed
    }

    pub(crate) fn set_enabled(&mut self, enabled: bool) -> bool {
        std::mem::replace(&mut self.enabled, enabled) != enabled
    }

    pub(crate) fn set_checked(&mut self, checked: bool) -> bool {
        self.checked.replace(checked) != Some(checked)
    }
}

/// A sign, as the check mark: a text in a font of its own.
#[derive(Clone)]
struct Sign {
    builder: TextBuilder,
    material: usize,
    text: String,
}

impl Sign {
    fn new(builder: TextBuilder, material: usize, text: impl Into<String>) -> Self {
        Self {
            builder,
            material,
            text: text.into(),
        }
    }
}

/// What menus look like, all given by the app: fonts, sizes and materials. Given to the hud with each menu that is
/// opened, so the same one can have high rows for a finger and low ones for a mouse.
///
/// Sizes are in UI units. What isn't given isn't drawn.
#[derive(Clone)]
pub struct MenuLook {
    font: TextBuilder,
    text: usize,
    icons: Option<(TextBuilder, usize)>,
    check: Option<Sign>,
    open: Option<Sign>,
    back: Option<Sign>,
    background: Option<usize>,
    bar_background: Option<usize>,
    lit: Option<usize>,
    separator: Option<usize>,
    color: Option<Vec4>,
    disabled_color: Option<Vec4>,
    row_height: f32,
    separator_height: f32,
    line: f32,
    pub(crate) padding: [f32; 2],
    gap: f32,
    width: [f32; 2],
    bar: Option<(usize, usize, f32)>,
}

impl MenuLook {
    /// Texts drawn as a `Label`'s are.
    pub fn new(font: TextBuilder, text_material: usize) -> Self {
        Self {
            font: font.wrap(None),
            text: text_material,
            icons: None,
            check: None,
            open: None,
            back: None,
            background: None,
            bar_background: None,
            lit: None,
            separator: None,
            color: None,
            disabled_color: None,
            row_height: 28.0,
            separator_height: 9.0,
            line: 1.0,
            padding: [10.0, 4.0],
            gap: 10.0,
            width: [0.0, f32::INFINITY],
            bar: None,
        }
    }

    /// The font of the rows' icons, and its material.
    pub fn icons(mut self, font: TextBuilder, material: usize) -> Self {
        self.icons = Some((font, material));
        self
    }

    /// The check mark: a text, e.g. a character of a font of icons, with its material.
    pub fn check(mut self, font: TextBuilder, material: usize, mark: impl Into<String>) -> Self {
        self.check = Some(Sign::new(font, material, mark));
        self
    }

    /// The signs at the right of a row that has a submenu, and at the left of the one that goes back.
    pub fn arrows(
        mut self,
        font: TextBuilder,
        material: usize,
        open: impl Into<String>,
        back: impl Into<String>,
    ) -> Self {
        self.open = Some(Sign::new(font.clone(), material, open));
        self.back = Some(Sign::new(font, material, back));
        self
    }

    /// The material behind a bar's titles; else that of `background`.
    pub fn bar_background(mut self, material: usize) -> Self {
        self.bar_background = Some(material);
        self
    }

    /// The material behind the rows, and the titles of a bar.
    pub fn background(mut self, material: usize) -> Self {
        self.background = Some(material);
        self
    }

    /// The material behind the row under the pointer, or the one the keyboard is at.
    pub fn lit_material(mut self, material: usize) -> Self {
        self.lit = Some(material);
        self
    }

    /// The material of separators, how high their row is (default 9) and the line in it (default 1).
    pub fn separator(mut self, material: usize, height: f32, line: f32) -> Self {
        self.separator = Some(material);
        (self.separator_height, self.line) = (height.max(0.0), line);
        self
    }

    /// The colours of the texts: the uniform `color` of their nodes, as `Button::color_for`; else the material's.
    pub fn colors(mut self, enabled: Vec4, disabled: Vec4) -> Self {
        (self.color, self.disabled_color) = (Some(enabled), Some(disabled));
        self
    }

    /// How high a row or a title is (default 28).
    pub fn row_height(mut self, height: f32) -> Self {
        self.row_height = height.max(1.0);
        self
    }

    /// Before and after what is in a row or title, and above and below all rows (default 10 and 4).
    pub fn padding(mut self, horizontal: f32, vertical: f32) -> Self {
        self.padding = [horizontal, vertical];
        self
    }

    /// Between the parts of a row (default 10), twice before the shortcut.
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    /// The least and the greatest width of a menu, which else is as wide as its widest row. What doesn't fit is
    /// cut at the end of the row's text.
    pub fn width(mut self, min: f32, max: f32) -> Self {
        self.width = [min, max.max(min)];
        self
    }

    /// The materials and the width of the scrollbar of a menu longer than its room.
    pub fn scrollbar(mut self, track: usize, knob: usize, width: f32) -> Self {
        self.bar = Some((track, knob, width));
        self
    }

    fn text_color(&self, enabled: bool) -> Option<Vec4> {
        if enabled {
            self.color
        } else {
            self.disabled_color.or(self.color)
        }
    }
}

/// The parts of a row that are texts, in their nodes' order.
const CHECK: usize = 0;
const ICON: usize = 1;
const TEXT: usize = 2;
const SHORTCUT: usize = 3;
const ARROW: usize = 4;

/// The nodes of a row in view, used for one row after another.
#[derive(Default)]
struct Slot {
    labels: [Option<Label>; 5],
    line: Option<usize>,
}

impl Slot {
    /// Shows `sign` as the part `part`, with its left or, with `right`, its right end at `x`, in the middle
    /// of `rect`, and cut to `room`.
    #[allow(clippy::too_many_arguments)]
    fn place(
        &mut self,
        part: usize,
        font: (&TextBuilder, usize),
        text: &str,
        (x, right): (f32, bool),
        room: Rect,
        color: Option<Vec4>,
        cx: &mut LayoutContext,
    ) -> Result<()> {
        if text.is_empty() && self.labels[part].is_none() {
            return Ok(());
        }
        let label = self.labels[part].get_or_insert_with(|| Label::new(font.0.clone(), font.1, ""));
        label.set_text(text);
        let size = label.update_text(cx)?;
        let x = if right { x - size.width } else { x };
        let y = (room.top + room.bottom - size.height) / 2.0;
        label.place_text(cx, x, y)?;
        cut_label(label, x, y, room, cx)?;
        set_color(cx.scene(), Some(label), color);
        if let Some(node) = label.text_node().and_then(|n| cx.scene().get_node_mut(n)) {
            node.set_visible(true);
        }
        Ok(())
    }

    fn hide(&mut self, scene: &mut Scene) {
        let labels = self.labels.iter().flatten().filter_map(|l| l.text_node());
        for node in labels.chain(self.line) {
            set_visible(scene, node, false);
        }
    }

    fn remove(self, scene: &mut Scene) -> Result<()> {
        for label in self.labels.into_iter().flatten() {
            label.remove(scene)?;
        }
        Ok(())
    }
}

fn set_visible(scene: &mut Scene, node: usize, visible: bool) {
    if let Some(node) = scene.get_node_mut(node) {
        node.set_visible(visible);
    }
}

/// Puts a quad over `rect`, made when it is first needed.
fn place_quad(
    quad: &mut Option<usize>,
    material: Option<usize>,
    rect: Option<Rect>,
    z: f32,
    cx: &mut LayoutContext,
) -> Result<()> {
    let Some((material, rect)) = material.zip(rect) else {
        if let Some(node) = *quad {
            set_visible(cx.scene(), node, false);
        }
        return Ok(());
    };
    let node = match *quad {
        Some(node) => node,
        None => *quad.insert(cx.create_quad(Some(material))?),
    };
    set_visible(cx.scene(), node, true);
    cx.set_transform(node, quad_transform(rect, z))
}

/// What the user did in a list that the hud has to carry out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Ask {
    /// Choose a row, or open its submenu.
    Choose(usize),
    /// Go back one level.
    Back,
    /// To the next menu of the bar, or the one before.
    Neighbour { forward: bool },
}

/// What the pointer can be on.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Spot {
    Back,
    Row(usize),
}

/// The widths of the parts of a menu's rows, from their contents.
#[derive(Clone, Copy, Debug, Default)]
struct Columns {
    check: f32,
    icon: f32,
    text: f32,
    shortcut: f32,
    arrow: f32,
}

/// The rows of one level of an open menu, with their background. It draws those in view and scrolls by
/// itself. Made by the hud, which fills it and does what it asks.
pub(crate) struct MenuList {
    base: WidgetBase,
    scroll: Scroll,
    pub(crate) look: MenuLook,
    entries: Vec<Entry>,
    /// In a submenu of a panel: the text of the row that goes back.
    title: Option<String>,
    /// Whether there is a level to go back to.
    pub(crate) deeper: bool,
    /// At a side edge, what is kept free at the left and the right.
    pub(crate) inset: [f32; 2],
    /// Of `entries`; `None` if they changed.
    columns: Option<Columns>,
    /// How wide the parts of a row are, all and those before the text.
    parts: f32,
    before: f32,
    /// Where each entry begins, from the first one's top, and where the last ends.
    tops: Vec<f32>,
    /// To be scrolled to the checked row, in the middle of the view.
    show_checked: bool,
    /// The row that is lit, and the one whose submenu is open.
    pub(crate) current: Option<usize>,
    pub(crate) open_row: Option<usize>,
    /// The keyboard has set `current`: it stays until the pointer moves (`Hud::menu_pointer_moved`).
    pub(crate) by_key: bool,
    /// The row the pointer is on.
    pub(crate) hovered: Option<usize>,
    back_lit: bool,
    pressed: Option<Spot>,
    pub(crate) ask: Option<Ask>,
    /// The nodes: the background, the two that light up, the one the rows are under.
    background: Option<usize>,
    light: Option<usize>,
    back_light: Option<usize>,
    rows_node: Option<usize>,
    slots: Vec<Slot>,
    back: Slot,
}

impl MenuList {
    pub(crate) fn new(look: MenuLook) -> Self {
        let mut scroll = Scroll::new(false, true);
        if let Some((track, knob, width)) = look.bar {
            let bar = Scrollbar::vertical()
                .track_material(track)
                .knob_material(knob)
                .with_size(width, width);
            scroll.set_vertical_bar(Some(bar));
        }
        scroll.set_wheel_step(2.0 * look.row_height);
        scroll.set_reports(false);
        Self {
            base: WidgetBase::new(),
            scroll,
            look,
            entries: Vec::new(),
            title: None,
            deeper: false,
            inset: [0.0; 2],
            columns: None,
            parts: 0.0,
            before: 0.0,
            tops: vec![0.0],
            show_checked: false,
            current: None,
            open_row: None,
            by_key: false,
            hovered: None,
            back_lit: false,
            pressed: None,
            ask: None,
            background: None,
            light: None,
            back_light: None,
            rows_node: None,
            slots: Vec::new(),
            back: Slot::default(),
        }
    }

    /// Shows other rows, or the same ones changed.
    pub(crate) fn set_entries(&mut self, entries: &[Entry], title: Option<&str>) {
        self.entries = entries.to_vec();
        self.title = title.map(str::to_string);
        self.columns = None;
        let mut top = 0.0;
        self.tops = vec![top];
        for entry in &self.entries {
            top += match entry {
                Entry::Row(..) => self.look.row_height,
                Entry::Separator => self.look.separator_height,
            };
            self.tops.push(top);
        }
        let enabled = |id: &usize| self.entries.iter().any(|e| e.enabled_id() == Some(*id));
        self.current = self.current.filter(enabled);
    }

    /// As it is when a level opens: the checked row in the middle, and with the keyboard a row lit.
    pub(crate) fn begin(&mut self, by_key: bool) {
        self.scroll.set_position(0.0, 0.0);
        self.show_checked = true;
        self.by_key = by_key;
        self.current = by_key.then(|| self.first_choice()).flatten();
        (self.open_row, self.hovered, self.pressed) = (None, None, None);
        self.back_lit = false;
    }

    /// As it was before a submenu took its place.
    pub(crate) fn resume(&mut self, position: f32, current: usize, by_key: bool) {
        self.begin(false);
        self.show_checked = false;
        self.scroll.set_position(0.0, position);
        self.by_key = by_key;
        self.current = by_key.then_some(current);
    }

    /// The row the keyboard begins at: the first, or in a list of choices, where every row can be
    /// checked, the checked one. Not at one that is merely switched on among others.
    fn first_choice(&self) -> Option<usize> {
        let mut rows = self.entries.iter().filter_map(|e| e.row());
        let choices = rows.all(|row| row.checked.is_some());
        let checked = self.entries.iter().find(|e| choices && is_checked(e));
        let checked = checked.and_then(|e| e.enabled_id());
        checked.or_else(|| self.entries.iter().find_map(|e| e.enabled_id()))
    }

    fn index_of(&self, id: usize) -> Option<usize> {
        let is_it = |e: &Entry| e.row().is_some_and(|row| row.id == id);
        self.entries.iter().position(is_it)
    }

    fn title_height(&self) -> f32 {
        match self.title {
            Some(_) => self.look.row_height + self.look.padding[1],
            None => 0.0,
        }
    }

    /// How high it is with all its rows.
    pub(crate) fn full_height(&self) -> f32 {
        let rows = self.tops[self.tops.len() - 1];
        self.title_height() + rows + 2.0 * self.look.padding[1]
    }

    /// How wide it is, as of the last `measure`: more when it can't be as high as it likes, for the
    /// scrollbar.
    pub(crate) fn width_for(&self, scrolls: bool) -> f32 {
        let bar = self.look.bar.filter(|_| scrolls).map_or(0.0, |bar| bar.2);
        let [min, max] = self.look.width;
        (self.parts + 2.0 * self.look.padding[0] + bar).clamp(min, max)
    }

    pub(crate) fn scroll_position(&self) -> f32 {
        self.scroll.position().1
    }

    /// Whether a row is enabled and has a submenu.
    pub(crate) fn opens(&self, id: usize) -> bool {
        let entry = self.index_of(id).map(|i| &self.entries[i]);
        entry.is_some_and(|e| e.enabled_id().is_some() && e.submenu().is_some())
    }

    /// The submenu of `row` was closed.
    pub(crate) fn submenu_closed(&mut self, row: usize, by_key: bool) {
        self.open_row = None;
        if by_key {
            (self.by_key, self.hovered) = (true, None);
            self.current = Some(row).filter(|&row| self.is_enabled(row));
        } else if !self.by_key {
            self.current = self.hovered.filter(|&row| self.is_enabled(row));
        }
    }

    /// The row that goes back, in the hud's units.
    fn back_rect(&self) -> Option<Rect> {
        self.title.as_ref()?;
        let rect = self.base.rect();
        let [left, right] = self.inset;
        let top = rect.top + self.look.padding[1];
        let bottom = (top + self.look.row_height).min(rect.bottom);
        Some(Rect::new(rect.left + left, top, rect.right - right, bottom))
    }

    /// The place of an entry, in view or not.
    fn entry_rect(&self, index: usize) -> Rect {
        let view = self.scroll.view();
        let top = view.top + self.look.padding[1] - self.scroll.position().1;
        let (from, to) = (self.tops[index], self.tops[index + 1]);
        Rect::new(view.left, top + from, view.right, top + to)
    }

    /// The place of a row, if a part of it is in view.
    pub(crate) fn row_rect(&self, id: usize) -> Option<Rect> {
        let rect = self.entry_rect(self.index_of(id)?);
        let view = self.scroll.view();
        (rect.bottom > view.top && rect.top < view.bottom).then_some(rect)
    }

    /// The row at a point, also a disabled one.
    pub(crate) fn row_at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.scroll.view().shows(x, y) || self.scroll.is_on_bar(x, y) {
            return None;
        }
        let at = |&i: &usize| self.entry_rect(i).shows(x, y);
        let index = (0..self.entries.len()).find(at)?;
        self.entries[index].row().map(|row| row.id)
    }

    fn spot_at(&self, x: f32, y: f32) -> Option<Spot> {
        if self.back_rect().is_some_and(|rect| rect.shows(x, y)) {
            return Some(Spot::Back);
        }
        self.row_at(x, y).map(Spot::Row)
    }

    fn is_enabled(&self, id: usize) -> bool {
        let index = self.index_of(id);
        index.is_some_and(|i| self.entries[i].enabled_id().is_some())
    }

    /// Lights what the pointer is on.
    fn point_at(&mut self, spot: Option<Spot>) {
        self.back_lit = spot == Some(Spot::Back);
        self.hovered = match spot {
            Some(Spot::Row(id)) => Some(id),
            _ => None,
        };
        self.current = match self.hovered {
            Some(id) => Some(id).filter(|&id| self.is_enabled(id)),
            None => self.open_row,
        };
    }

    /// The next row for the keyboard from the current one, as far as there is one.
    fn step(&self, forward: bool) -> Option<usize> {
        let Some(at) = self.current.and_then(|id| self.index_of(id)) else {
            return if forward {
                self.first_choice()
            } else {
                self.end(true)
            };
        };
        let next = if forward {
            self.entries[at + 1..].iter().find_map(|e| e.enabled_id())
        } else {
            self.entries[..at].iter().rev().find_map(|e| e.enabled_id())
        };
        next.or(self.current)
    }

    fn end(&self, last: bool) -> Option<usize> {
        let mut enabled = self.entries.iter().filter_map(|e| e.enabled_id());
        if last {
            enabled.last()
        } else {
            enabled.next()
        }
    }

    /// Works out how wide the parts of the rows are.
    fn measure_columns(&self, scene: &Scene) -> Result<Columns> {
        let look = &self.look;
        let widest = |font: &TextBuilder, of: &dyn Fn(&MenuRow) -> &str| -> Result<f32> {
            let mut widest = 0.0_f32;
            for text in self.entries.iter().filter_map(|e| e.row()).map(of) {
                if !text.is_empty() {
                    widest = widest.max(font.measure(scene, text)?.width);
                }
            }
            Ok(widest)
        };
        let sign = |sign: &Option<Sign>| -> Result<f32> {
            match sign {
                Some(sign) => Ok(sign.builder.measure(scene, &sign.text)?.width),
                None => Ok(0.0),
            }
        };
        let any = |is: &dyn Fn(&Entry) -> bool| self.entries.iter().any(is);
        let mut columns = Columns {
            text: widest(&look.font, &|row| &row.text)?,
            shortcut: widest(&look.font, &|row| &row.shortcut)?,
            ..Columns::default()
        };
        if any(&|e| e.row().is_some_and(|row| row.checked.is_some())) {
            columns.check = sign(&look.check)?;
        }
        if let Some((font, _)) = &look.icons {
            columns.icon = widest(font, &|row| &row.icon)?;
        }
        if any(&|e| e.submenu().is_some()) {
            columns.arrow = sign(&look.open)?;
        }
        if let Some(title) = &self.title {
            // The title's text begins after its arrow.
            let before = sign(&look.back)? + look.gap;
            let width = before + look.font.measure(scene, title)?.width;
            columns.text = columns.text.max(width - self.before_text(&columns));
        }
        Ok(columns)
    }

    fn before_text(&self, columns: &Columns) -> f32 {
        let column = |width: f32| {
            if width > 0.0 {
                width + self.look.gap
            } else {
                0.0
            }
        };
        column(columns.check) + column(columns.icon)
    }

    fn after_text(&self, columns: &Columns) -> f32 {
        let gap = self.look.gap;
        let column = |width: f32, gap: f32| if width > 0.0 { width + gap } else { 0.0 };
        column(columns.shortcut, 2.0 * gap) + column(columns.arrow, gap)
    }

    /// Shows an entry with the nodes of a slot, in `rect`, which is relative to the widget.
    fn place_entry(
        &self,
        entry: &Entry,
        slot: &mut Slot,
        rect: Rect,
        cx: &mut LayoutContext,
    ) -> Result<()> {
        let look = &self.look;
        let (left, right) = (rect.left + look.padding[0], rect.right - look.padding[0]);
        let Entry::Row(row, submenu) = entry else {
            slot.hide(cx.scene());
            let middle = (rect.top + rect.bottom - look.line) / 2.0;
            let line = Rect::new(left, middle, right, middle + look.line);
            return place_quad(&mut slot.line, look.separator, Some(line), 0.0, cx);
        };
        if let Some(line) = slot.line {
            set_visible(cx.scene(), line, false);
        }
        let columns = self.columns.unwrap_or_default();
        let color = look.text_color(row.enabled);
        let whole = Rect::new(left, rect.top, right, rect.bottom);
        let font = (&look.font, look.text);
        if let Some(check) = &look.check {
            let mark = if row.checked == Some(true) {
                check.text.as_str()
            } else {
                ""
            };
            let font = (&check.builder, check.material);
            slot.place(CHECK, font, mark, (left, false), whole, color, cx)?;
        }
        if let Some((builder, material)) = &look.icons {
            let x = match columns.check {
                0.0 => left,
                check => left + check + look.gap,
            };
            slot.place(
                ICON,
                (builder, *material),
                &row.icon,
                (x, false),
                whole,
                color,
                cx,
            )?;
        }
        if let Some(open) = &look.open {
            let arrow = if submenu.is_some() {
                open.text.as_str()
            } else {
                ""
            };
            let font = (&open.builder, open.material);
            slot.place(ARROW, font, arrow, (right, true), whole, color, cx)?;
        }
        let arrow = match columns.arrow {
            0.0 => 0.0,
            arrow => arrow + look.gap,
        };
        let end = (right - arrow, true);
        slot.place(SHORTCUT, font, &row.shortcut, end, whole, color, cx)?;
        let x = left + self.before;
        let end = (right - self.after_text(&columns)).max(x);
        let room = Rect::new(x, rect.top, end, rect.bottom);
        slot.place(TEXT, font, &row.text, (x, false), room, color, cx)
    }

    /// Takes its texts out of the scene, with their meshes, before it is removed.
    pub(crate) fn clear(&mut self, scene: &mut Scene) -> Result<()> {
        for slot in self.slots.drain(..) {
            slot.remove(scene)?;
        }
        std::mem::take(&mut self.back).remove(scene)
    }
}

fn is_checked(entry: &Entry) -> bool {
    entry.row().is_some_and(|row| row.checked == Some(true))
}

impl Widget for MenuList {
    fn base(&self) -> &WidgetBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut WidgetBase {
        &mut self.base
    }

    fn as_scroll(&self) -> Option<&Scroll> {
        Some(&self.scroll)
    }

    fn as_scroll_mut(&mut self) -> Option<&mut Scroll> {
        Some(&mut self.scroll)
    }

    fn measure(&mut self, cx: &mut LayoutContext) -> Result<()> {
        let columns = match self.columns {
            Some(columns) => columns,
            None => {
                let columns = self.measure_columns(cx.scene())?;
                *self.columns.insert(columns)
            }
        };
        self.before = self.before_text(&columns);
        self.parts = self.before + columns.text + self.after_text(&columns);
        let size = (self.width_for(false), self.full_height());
        self.base.set_size(size.0, size.1);
        Ok(())
    }

    fn arrange(&mut self, cx: &mut LayoutContext) -> Result<Vec<(WidgetId, Rect)>> {
        let rect = self.base.rect();
        let [left, right] = self.inset;
        let title = self.title_height().min(rect.height());
        let rows = Rect::new(
            rect.left + left,
            rect.top + title,
            (rect.right - right).max(rect.left + left),
            rect.bottom,
        );
        let content = self.full_height() - self.title_height();
        self.scroll.fit(rows, |width, _| (width, content));
        if std::mem::take(&mut self.show_checked) {
            if let Some(index) = self.entries.iter().position(is_checked) {
                let middle = (self.tops[index] + self.tops[index + 1]) / 2.0;
                let top = self.look.padding[1] + middle - self.scroll.view().height() / 2.0;
                self.scroll.set_position(0.0, top);
            }
        }
        // Its scrollbar is placed from the widget's corner, and ends where the rows' room does.
        let room = Rect::new(rect.left, rect.top, rows.right, rect.bottom);
        self.scroll.settle(room, cx)?;
        let view = self.scroll.view();
        let local = |r: Rect| {
            let (left, top) = (r.left - rect.left, r.top - rect.top);
            Rect::from_size(left, top, r.width(), r.height())
        };
        let all = Some(local(rect));
        place_quad(
            &mut self.background,
            self.look.background,
            all,
            BACKGROUND_Z,
            cx,
        )?;

        // The row that goes back.
        let back = self.back_rect().map(local);
        let lit = back.filter(|_| self.back_lit);
        place_quad(&mut self.back_light, self.look.lit, lit, 0.0, cx)?;
        let mut slot = std::mem::take(&mut self.back);
        slot.hide(cx.scene());
        if let (Some(back), Some(text)) = (back, &self.title) {
            let look = &self.look;
            let room = Rect::new(
                back.left + look.padding[0],
                back.top,
                back.right - look.padding[0],
                back.bottom,
            );
            let color = look.text_color(true);
            let mut x = room.left;
            if let Some(sign) = &look.back {
                let font = (&sign.builder, sign.material);
                slot.place(ARROW, font, &sign.text, (x, false), room, color, cx)?;
                let arrow = slot.labels[ARROW].as_ref();
                x += arrow.map_or(0.0, |l| l.text_size().width + look.gap);
            }
            let font = (&look.font, look.text);
            slot.place(TEXT, font, text, (x, false), room, color, cx)?;
        }
        self.back = slot;

        // The rows are cut at the view, which the row that goes back is above of.
        let node = match self.rows_node {
            Some(node) => node,
            None => {
                let anchor = cx.anchor();
                *self.rows_node.insert(cx.scene().create_node(None, anchor)?)
            }
        };
        let cut = local(view);
        if let Some(node) = cx.scene().get_node_mut(node) {
            // Only where something is cut, as what has different clips isn't drawn together.
            let clip = self.scroll.can_scroll().then(|| {
                ClipRect::new(
                    Vec2::new(cut.left, -cut.bottom),
                    Vec2::new(cut.right, -cut.top),
                )
            });
            node.set_clip(clip);
        }
        let mut part = LayoutContext {
            scene: &mut *cx.scene,
            anchor: node,
            square: cx.square,
            store: cx.store,
            asked: Default::default(),
        };
        let lit = self.current.and_then(|id| self.row_rect(id)).map(local);
        place_quad(&mut self.light, self.look.lit, lit, 0.0, &mut part)?;
        let seen: Range<usize> = {
            let place = |i: usize| self.entry_rect(i);
            let count = self.entries.len();
            let first = (0..count).find(|&i| place(i).bottom > view.top);
            let first = first.unwrap_or(count);
            let end = (first..count).find(|&i| place(i).top >= view.bottom);
            first..end.unwrap_or(count)
        };
        let mut slots = std::mem::take(&mut self.slots);
        while slots.len() < seen.len() {
            slots.push(Slot::default());
        }
        // A row keeps its slot while it is in view.
        let count = slots.len();
        for (i, slot) in slots.iter_mut().enumerate() {
            let first = seen.start + (i + count - seen.start % count) % count;
            if first < seen.end {
                let rect = local(self.entry_rect(first));
                self.place_entry(&self.entries[first], slot, rect, &mut part)?;
            } else {
                slot.hide(part.scene());
            }
        }
        self.slots = slots;
        Ok(Vec::new())
    }

    fn mouse_move(&mut self, x: f32, y: f32, cx: &mut EventContext) -> Result<()> {
        self.scroll.mouse_move(x, y, cx)?;
        let before = (self.current, self.back_lit);
        if x.is_finite() && y.is_finite() {
            if self.by_key {
                return Ok(());
            }
            self.point_at(self.spot_at(x, y));
        } else if !self.by_key {
            self.point_at(None);
        } else {
            self.hovered = None;
        }
        if before != (self.current, self.back_lit) {
            cx.request_layout();
        }
        Ok(())
    }

    fn mouse_down(&mut self, x: f32, y: f32, cx: &mut EventContext) -> Result<bool> {
        if !self.scroll.mouse_down(x, y, cx)? {
            self.by_key = false;
            self.pressed = self.spot_at(x, y);
            self.point_at(self.pressed);
            // By finger this isn't hovering.
            self.hovered = None;
            cx.request_layout();
        }
        Ok(true)
    }

    fn mouse_drag(&mut self, x: f32, y: f32, cx: &mut EventContext) -> Result<()> {
        self.scroll.mouse_drag(x, y, cx)?;
        if self.pressed.is_some() {
            let spot = self.spot_at(x, y).filter(|&s| Some(s) == self.pressed);
            self.point_at(spot);
            self.hovered = None;
            cx.request_layout();
        }
        Ok(())
    }

    fn mouse_up(&mut self, x: f32, y: f32, cx: &mut EventContext) -> Result<()> {
        self.scroll.mouse_up(x, y, cx)?;
        let pressed = self.pressed.take();
        if pressed.is_some() && pressed == self.spot_at(x, y) && cx.is_over(x, y) {
            self.ask = match pressed {
                Some(Spot::Row(row)) => Some(Ask::Choose(row)),
                _ => Some(Ask::Back),
            };
        }
        Ok(())
    }

    fn mouse_cancel(&mut self, cx: &mut EventContext) -> Result<()> {
        self.scroll.mouse_cancel(cx)?;
        self.pressed = None;
        self.point_at(None);
        cx.request_layout();
        Ok(())
    }

    fn takes_focus(&self) -> bool {
        true
    }

    /// The lit row shows it.
    fn draws_focus(&self) -> bool {
        true
    }

    fn focus_rect(&self) -> Rect {
        let current = self.current.filter(|_| self.by_key);
        let row = current.and_then(|id| self.index_of(id));
        let Some(index) = row else {
            return self.base.rect();
        };
        let (mut rect, padding) = (self.entry_rect(index), self.look.padding[1]);
        if index == 0 {
            rect.top -= padding;
        }
        if index + 1 == self.entries.len() {
            rect.bottom += padding;
        }
        rect
    }

    fn key_pressed(&mut self, input: &KeyInput, cx: &mut EventContext) -> Result<bool> {
        if input.has_modifier() {
            return Ok(false);
        }
        let choose = self.current.map(Ask::Choose);
        let ask = match input.key {
            KeyCode::ArrowUp | KeyCode::ArrowDown | KeyCode::Home | KeyCode::End => {
                self.current = match input.key {
                    KeyCode::ArrowUp => self.step(false),
                    KeyCode::ArrowDown => self.step(true),
                    KeyCode::Home => self.end(false),
                    _ => self.end(true),
                };
                self.by_key = true;
                self.hovered = None;
                self.back_lit = false;
                cx.request_layout();
                return Ok(true);
            }
            KeyCode::Enter | KeyCode::NumpadEnter => choose,
            KeyCode::ArrowRight if self.current.is_some_and(|id| self.opens(id)) => choose,
            KeyCode::ArrowRight => Some(Ask::Neighbour { forward: true }),
            KeyCode::ArrowLeft if self.deeper => Some(Ask::Back),
            KeyCode::ArrowLeft => Some(Ask::Neighbour { forward: false }),
            _ => return Ok(false),
        };
        // Held down they don't go through the menus.
        if !input.repeat {
            self.ask = ask;
        }
        Ok(true)
    }
}

/// The titles of menus in a row, each opening its menu below it: a widget for the top of an app's layout,
/// made with `Hud::add_menu_bar`.
///
/// A click opens a title's menu; then the pointer opens the others by going over them, and a click on the
/// open title closes it. A title without a submenu is chosen as a row is. Left and Right go from menu to menu while one is
/// open; `Hud::open_bar_menu` opens the first.
pub struct MenuBar {
    base: WidgetBase,
    pub(crate) look: MenuLook,
    titles: Vec<MenuRow>,
    /// Which of them have a menu.
    opens: Vec<bool>,
    labels: Vec<Label>,
    /// Texts to take out of the scene at the next layout.
    old: Vec<Label>,
    /// Where each title begins, from the bar's left edge, and where the last ends.
    lefts: Vec<f32>,
    hovered: Option<usize>,
    pressed: Option<usize>,
    /// The title whose menu is open.
    pub(crate) open: Option<usize>,
    pub(crate) clicked: Option<usize>,
    background: Option<usize>,
    light: Option<usize>,
    open_light: Option<usize>,
}

impl MenuBar {
    pub(crate) fn new(look: MenuLook) -> Self {
        Self {
            base: WidgetBase::new(),
            look,
            titles: Vec::new(),
            opens: Vec::new(),
            labels: Vec::new(),
            old: Vec::new(),
            lefts: vec![0.0],
            hovered: None,
            pressed: None,
            open: None,
            clicked: None,
            background: None,
            light: None,
            open_light: None,
        }
    }

    pub(crate) fn set_entries(&mut self, entries: &[Entry]) {
        let titles = entries.iter().filter(|e| e.row().is_some());
        self.opens = titles.clone().map(|e| e.submenu().is_some()).collect();
        self.titles = titles.filter_map(|e| e.row().cloned()).collect();
        while self.labels.len() > self.titles.len() {
            self.old.extend(self.labels.pop());
        }
        for (i, title) in self.titles.iter().enumerate() {
            match self.labels.get_mut(i) {
                Some(label) => label.set_text(&title.text),
                None => {
                    let label = Label::new(self.look.font.clone(), self.look.text, &title.text);
                    self.labels.push(label);
                }
            }
        }
    }

    /// The place of a title, in the hud's units.
    pub(crate) fn title_rect(&self, id: usize) -> Option<Rect> {
        let index = self.titles.iter().position(|t| t.id == id)?;
        self.rect_of(index)
    }

    fn rect_of(&self, index: usize) -> Option<Rect> {
        let rect = self.base.rect();
        let (from, to) = (self.lefts.get(index)?, self.lefts.get(index + 1)?);
        let (left, right) = (rect.left + from, (rect.left + to).min(rect.right));
        (left < right).then_some(Rect::new(left, rect.top, right, rect.bottom))
    }

    /// The enabled title at a point.
    pub(crate) fn title_at(&self, x: f32, y: f32) -> Option<usize> {
        let at = |&i: &usize| self.rect_of(i).is_some_and(|rect| rect.shows(x, y));
        let index = (0..self.titles.len()).find(at)?;
        let title = &self.titles[index];
        (title.enabled && self.base.shown() && self.base.shows(x, y)).then_some(title.id)
    }

    /// The title before or after the open one that can be opened, going round at the ends; without an open one the first.
    pub(crate) fn neighbour(&self, forward: bool) -> Option<usize> {
        let count = self.titles.len();
        let open = self.titles.iter().position(|t| Some(t.id) == self.open);
        let steps = 0..count;
        let index = |step: usize| match (open, forward) {
            (None, _) => step,
            (Some(at), true) => (at + 1 + step) % count,
            (Some(at), false) => (at + 2 * count - 1 - step) % count,
        };
        let mut titles = steps.map(index);
        let found = titles.find(|&i| self.titles[i].enabled && self.opens[i]);
        found.map(|i| self.titles[i].id)
    }

    fn light(&mut self, hovered: Option<usize>, cx: &mut EventContext) {
        if self.hovered != hovered {
            self.hovered = hovered;
            cx.request_layout();
        }
    }
}

impl Widget for MenuBar {
    fn base(&self) -> &WidgetBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut WidgetBase {
        &mut self.base
    }

    fn measure(&mut self, cx: &mut LayoutContext) -> Result<()> {
        for label in self.old.drain(..) {
            label.remove(cx.scene())?;
        }
        let mut left = 0.0;
        self.lefts = vec![left];
        for label in &mut self.labels {
            left += label.update_text(cx)?.width + 2.0 * self.look.padding[0];
            self.lefts.push(left);
        }
        self.base.set_measured_size(left, self.look.row_height);
        Ok(())
    }

    fn arrange(&mut self, cx: &mut LayoutContext) -> Result<Vec<(WidgetId, Rect)>> {
        let rect = self.base.rect();
        let local = |r: Rect| {
            let (left, top) = (r.left - rect.left, r.top - rect.top);
            Rect::from_size(left, top, r.width(), r.height())
        };
        let all = Some(local(rect));
        let material = self.look.bar_background.or(self.look.background);
        place_quad(&mut self.background, material, all, BACKGROUND_Z, cx)?;
        let open = self.open.and_then(|id| self.title_rect(id)).map(local);
        place_quad(&mut self.open_light, self.look.lit, open, 0.0, cx)?;
        let hovered = self.hovered.filter(|_| self.open.is_none());
        let hovered = hovered.and_then(|id| self.title_rect(id)).map(local);
        place_quad(&mut self.light, self.look.lit, hovered, 0.0, cx)?;
        for (i, label) in self.labels.iter().enumerate() {
            let (x, y) = (
                self.lefts[i] + self.look.padding[0],
                (rect.height() - label.text_size().height) / 2.0,
            );
            label.place_text(cx, x, y)?;
            cut_label(label, x, y, local(rect), cx)?;
            let color = self.look.text_color(self.titles[i].enabled);
            set_color(cx.scene(), Some(label), color);
        }
        Ok(Vec::new())
    }

    fn mouse_move(&mut self, x: f32, y: f32, cx: &mut EventContext) -> Result<()> {
        let title = self.title_at(x, y);
        self.light(title, cx);
        Ok(())
    }

    fn mouse_down(&mut self, x: f32, y: f32, cx: &mut EventContext) -> Result<bool> {
        self.pressed = self.title_at(x, y);
        self.light(self.pressed, cx);
        Ok(true)
    }

    fn mouse_drag(&mut self, x: f32, y: f32, cx: &mut EventContext) -> Result<()> {
        let title = self.title_at(x, y).filter(|&t| Some(t) == self.pressed);
        self.light(title, cx);
        Ok(())
    }

    fn mouse_up(&mut self, x: f32, y: f32, cx: &mut EventContext) -> Result<()> {
        let title = self.title_at(x, y);
        self.clicked = self.pressed.take().filter(|&t| Some(t) == title);
        self.light(title, cx);
        Ok(())
    }

    fn mouse_cancel(&mut self, cx: &mut EventContext) -> Result<()> {
        self.pressed = None;
        self.light(None, cx);
        Ok(())
    }
}
