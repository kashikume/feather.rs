//! Menus in the hud: how they open, close and follow their description. What is in them and how
//! they are drawn is in `menu.rs`.

use std::any::Any;
use std::collections::HashMap;

use anyhow::{bail, Result};
use feather::featherapp::PointerKind;

use crate::hud::Hud;
use crate::layers::{ClosedBy, Kind, LayerId, PopupPlace, FITS};
use crate::menu::{Ask, Menu, MenuBar, MenuList, MenuLook, MenuRow};
use crate::rect::Rect;
use crate::widget::{UiEvent, Widget, WidgetId};

/// How long the pointer is on a row before its submenu opens, and that of another one closes, in
/// seconds: on its way to a submenu it may cross the rows between.
const HOVER_TIME: f64 = 0.25;

/// A handle to a menu in a hud (`Hud::add_menu`). None is ever used again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MenuId(u32);

/// The edge of the window a menu's panel is at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuSide {
    Left,
    Right,
}

/// Where a level of a menu is.
#[derive(Clone, Copy, Debug)]
pub(crate) enum MenuPlace {
    /// Where the app wants it.
    Popup(PopupPlace),
    /// Beside a row of the level before.
    Row(WidgetId<MenuList>, usize),
    /// Under a title of a bar.
    Title(WidgetId<MenuBar>, usize),
    Panel(MenuSide),
}

/// A level of the open menu. A panel has one, whose rows are replaced.
struct Level {
    list: WidgetId<MenuList>,
    layer: LayerId,
}

/// The menu that is open.
struct Open {
    menu: MenuId,
    look: MenuLook,
    /// The bar it was opened from, and its title there.
    bar: Option<(WidgetId<MenuBar>, usize)>,
    /// The rows whose submenus are open, one after the other.
    path: Vec<usize>,
    /// For a panel: how far each level before was scrolled.
    panel: Option<Vec<f32>>,
    levels: Vec<Level>,
}

impl Open {
    fn first_row(&self) -> Option<usize> {
        self.bar.map(|bar| bar.1)
    }
}

/// A row the pointer is on that is to open its submenu, or to close another one's.
struct Pending {
    level: usize,
    row: usize,
    /// The time of the first frame since.
    since: Option<f64>,
}

/// The hud's menus.
#[derive(Default)]
pub(crate) struct Menus {
    added: u32,
    menus: HashMap<MenuId, Menu>,
    bars: Vec<(WidgetId<MenuBar>, MenuId)>,
    open: Option<Open>,
    pending: Option<Pending>,
    /// What is shown isn't what the menus say any more.
    changed: bool,
    /// A key is being handled: what opens or closes has a row lit for the keyboard.
    pub(crate) by_key: bool,
}

/// The submenu that `path` leads to, if each row on it is enabled, and the last of these rows.
fn follow(menu: &Menu, path: impl Iterator<Item = usize>) -> Option<(&Menu, Option<&MenuRow>)> {
    let mut at = (menu, None);
    for id in path {
        let entry = at.0.entry(id)?;
        let row = entry.row().filter(|row| row.enabled)?;
        at = (entry.submenu()?, Some(row));
    }
    Some(at)
}

/// Menus, each from one description (`Menu`): as a popup, as a panel at a side edge, or in a `MenuBar`. One is
/// open at a time.
///
/// Choosing a row closes the menu, then `UiEvent::MenuChosen` tells its id. Up, Down, Home and End go through
/// the rows that can be chosen, Enter chooses one. Right and Enter open a submenu; Left, Esc and
/// `Hud::close_top` go back one level. Other keys are still the app's shortcuts.
impl Hud {
    /// Keeps a menu, to be opened as often as wanted.
    pub fn add_menu(&mut self, menu: Menu) -> MenuId {
        let id = MenuId(self.menus.added);
        self.menus.added += 1;
        self.menus.menus.insert(id, menu);
        id
    }

    /// Removes a menu, and closes it if it is open. Bars that show it are left without titles.
    pub fn remove_menu(&mut self, menu: MenuId) {
        if self.menus.menus.remove(&menu).is_some() {
            self.menu_changed();
        }
    }

    pub fn menu(&self, menu: MenuId) -> Option<&Menu> {
        self.menus.menus.get(&menu)
    }

    /// A menu, to change it, also while it is open. For what an app sets in every frame, use
    /// `set_menu_enabled` and the like, which do nothing when nothing changes.
    pub fn menu_mut(&mut self, menu: MenuId) -> Option<&mut Menu> {
        self.menu_changed();
        self.menus.menus.get_mut(&menu)
    }

    /// Enables or disables the row with an id, in the menu or any submenu.
    pub fn set_menu_enabled(&mut self, menu: MenuId, row: usize, enabled: bool) {
        self.change_row(menu, row, |row| row.set_enabled(enabled));
    }

    /// Sets or takes away the check mark of a row.
    pub fn set_menu_checked(&mut self, menu: MenuId, row: usize, checked: bool) {
        self.change_row(menu, row, |row| row.set_checked(checked));
    }

    /// Changes the text of a row.
    pub fn set_menu_text(&mut self, menu: MenuId, row: usize, text: &str) {
        self.change_row(menu, row, |row| row.set_text(text));
    }

    /// Changes the icon of a row, e.g. from the sign for play to that for pause.
    pub fn set_menu_icon(&mut self, menu: MenuId, row: usize, icon: &str) {
        self.change_row(menu, row, |row| row.set_icon(icon));
    }

    fn change_row(&mut self, menu: MenuId, row: usize, f: impl FnOnce(&mut MenuRow) -> bool) {
        let menu = self.menus.menus.get_mut(&menu);
        if menu.and_then(|menu| menu.row_mut(row)).is_some_and(f) {
            self.menu_changed();
        }
    }

    fn menu_changed(&mut self) {
        self.menus.changed = true;
        self.dirty = true;
    }

    /// Opens a menu as a popup, at a point or beside a widget as `open_popup` does. Its submenus open beside
    /// their rows, once the pointer is on one for a moment, or at a click.
    ///
    /// Where there isn't room for all rows it scrolls. It opens with the checked row in view, if there is one.
    ///
    /// `UiEvent::LayerClosed` tells when it closes, also before `MenuChosen`; not for submenus.
    pub fn open_menu(
        &mut self,
        menu: MenuId,
        look: &MenuLook,
        place: PopupPlace,
    ) -> Result<LayerId> {
        self.close_menu()?;
        if let Some(beside) = place.widget() {
            self.close_above(beside)?;
        }
        self.start_menu(menu, look.clone(), MenuPlace::Popup(place), false)
    }

    /// Opens a menu as a panel at the left or right edge of the window, as high as the area of
    /// `set_layer_area`. Where that leaves room at the edge, the panel is there too, but not its rows.
    ///
    /// A submenu takes the place of the rows, under a row with its name that goes back.
    pub fn open_menu_panel(
        &mut self,
        menu: MenuId,
        look: &MenuLook,
        side: MenuSide,
    ) -> Result<LayerId> {
        self.close_menu()?;
        self.start_menu(menu, look.clone(), MenuPlace::Panel(side), false)
    }

    /// Adds a menu bar: a widget for the app's layout, with a title for each row of `menu`. The submenu of each
    /// opens below it, looking as the bar does. `LayerClosed` isn't reported for these.
    pub fn add_menu_bar(&mut self, menu: MenuId, look: &MenuLook) -> Result<WidgetId<MenuBar>> {
        if !self.menus.menus.contains_key(&menu) {
            bail!("the menu bar's menu {menu:?} isn't in the hud");
        }
        let bar = self.add(MenuBar::new(look.clone()))?;
        self.menus.bars.push((bar, menu));
        self.menu_changed();
        Ok(bar)
    }

    /// Opens the first menu of a bar that can be, for the keyboard: what an app calls for Alt or F10. Returns
    /// whether there was one.
    pub fn open_bar_menu(&mut self, bar: WidgetId<MenuBar>) -> Result<bool> {
        self.close_menu()?;
        self.update()?;
        let first = self.get(bar).filter(|b| b.base().shown());
        match first.and_then(|b| b.neighbour(true)) {
            Some(title) => self.open_title(bar, title, true),
            None => Ok(false),
        }
    }

    /// Closes the open menu with its submenus. Returns whether there was one.
    pub fn close_menu(&mut self) -> Result<bool> {
        self.close_menu_by(ClosedBy::App)
    }

    /// The menu that is open.
    pub fn open_menu_id(&self) -> Option<MenuId> {
        self.menus.open.as_ref().map(|open| open.menu)
    }

    fn close_menu_by(&mut self, by: ClosedBy) -> Result<bool> {
        let layer = self.menus.open.as_ref().map(|open| open.levels[0].layer);
        match layer.and_then(|layer| self.layers.iter().position(|l| l.id == layer)) {
            Some(at) => {
                self.close_at(at, by)?;
                Ok(true)
            }
            None => Ok(false),
        }
    }

    /// Opens the first level.
    fn start_menu(
        &mut self,
        menu: MenuId,
        look: MenuLook,
        place: MenuPlace,
        by_key: bool,
    ) -> Result<LayerId> {
        let bar = match place {
            MenuPlace::Title(bar, title) => Some((bar, title)),
            _ => None,
        };
        let found = self.menus.menus.get(&menu);
        let Some((level, _)) = found.and_then(|m| follow(m, bar.iter().map(|bar| bar.1))) else {
            bail!("there is no menu {menu:?} in the hud to open");
        };
        let mut list = MenuList::new(look.clone());
        list.set_entries(&level.entries, None);
        list.begin(by_key);
        let list = self.add(list)?;
        let layer = self.open(list.untyped(), Kind::Menu(place))?;
        self.menus.open = Some(Open {
            menu,
            look,
            bar,
            path: Vec::new(),
            panel: matches!(place, MenuPlace::Panel(_)).then(Vec::new),
            levels: vec![Level { list, layer }],
        });
        if let Some((bar, title)) = bar {
            self.silence(layer);
            if let Some(bar) = self.get_mut(bar) {
                bar.open = Some(title);
            }
        }
        self.set_focus(list)?;
        Ok(layer)
    }

    /// The app doesn't hear of this layer.
    fn silence(&mut self, layer: LayerId) {
        if let Some(layer) = self.layers.iter_mut().find(|l| l.id == layer) {
            layer.quiet = true;
        }
    }

    /// Opens the menu of a title, in place of another one. Returns whether it has one.
    fn open_title(&mut self, bar: WidgetId<MenuBar>, title: usize, by_key: bool) -> Result<bool> {
        let menu = self.menus.bars.iter().find(|b| b.0 == bar).map(|b| b.1);
        let described = menu.and_then(|menu| self.menus.menus.get(&menu));
        let (Some(menu), true) = (
            menu,
            described.is_some_and(|m| follow(m, [title].into_iter()).is_some()),
        ) else {
            return Ok(false);
        };
        let Some(look) = self.get(bar).map(|bar| bar.look.clone()) else {
            return Ok(false);
        };
        self.close_menu()?;
        self.close_above(bar.untyped())?;
        self.start_menu(menu, look, MenuPlace::Title(bar, title), by_key)?;
        Ok(true)
    }

    /// Opens the submenu of a row of a level, in place of another one there.
    fn open_submenu(&mut self, level: usize, row: usize, by_key: bool) -> Result<()> {
        let Some(open) = &self.menus.open else {
            return Ok(());
        };
        let path = &open.path[..level.min(open.path.len())];
        let path: Vec<usize> = path.iter().copied().chain([row]).collect();
        let found = self.menus.menus.get(&open.menu);
        let found = found.and_then(|m| follow(m, open.first_row().into_iter().chain(path.clone())));
        let Some((submenu, Some(title))) = found else {
            return Ok(());
        };
        let (entries, title) = (submenu.entries.clone(), title.text.clone());
        if open.panel.is_some() {
            let list = open.levels[0].list;
            let Some(shown) = self.get_mut(list) else {
                return Ok(());
            };
            let position = shown.scroll_position();
            shown.set_entries(&entries, Some(&title));
            shown.begin(by_key);
            shown.deeper = true;
            if let Some(open) = &mut self.menus.open {
                open.path = path;
                open.panel.as_mut().unwrap().push(position);
            }
            return self.update();
        }

        let (parent, look) = (open.levels[level].list, open.look.clone());
        if self.get(parent).is_some_and(|l| l.open_row == Some(row)) {
            let next = open.levels[level + 1].list;
            if by_key {
                self.get_mut(next).unwrap().begin(true);
                self.set_focus(next)?;
            }
            return Ok(());
        }
        self.close_levels(level + 1)?;
        let mut list = MenuList::new(look);
        list.set_entries(&entries, None);
        list.begin(by_key);
        list.deeper = true;
        let list = self.add(list)?;
        if let Some(parent) = self.get_mut(parent) {
            parent.open_row = Some(row);
            parent.current = Some(row);
        }
        let layer = self.open(list.untyped(), Kind::Menu(MenuPlace::Row(parent, row)))?;
        self.silence(layer);
        if let Some(open) = &mut self.menus.open {
            open.path = path;
            open.levels.push(Level { list, layer });
        }
        self.set_focus(list)?;
        Ok(())
    }

    /// Closes the popups of the levels from `first` on.
    fn close_levels(&mut self, first: usize) -> Result<()> {
        let open = self.menus.open.as_ref();
        match open.and_then(|open| open.levels.get(first)) {
            Some(level) => self.close_layer(level.layer),
            None => Ok(()),
        }
    }

    /// Goes back one level in a panel that is on top. Returns whether there was one.
    pub(crate) fn panel_back(&mut self) -> Result<bool> {
        let (by_key, top) = (self.menus.by_key, self.top_layer());
        let Some(open) = &mut self.menus.open else {
            return Ok(false);
        };
        let Some(positions) = open.panel.as_mut() else {
            return Ok(false);
        };
        let Level { list, layer } = open.levels[0];
        if top != Some(layer) {
            return Ok(false);
        }
        let (Some(row), Some(position)) = (open.path.pop(), positions.pop()) else {
            return Ok(false);
        };
        let found = self.menus.menus.get(&open.menu);
        let found = found.and_then(|m| follow(m, open.path.iter().copied()));
        let Some((menu, title)) = found else {
            // That is gone too.
            self.menu_changed();
            return Ok(true);
        };
        let entries = menu.entries.clone();
        let title = title.map(|row| row.text.clone());
        if let Some(list) = self.get_mut(list) {
            list.set_entries(&entries, title.as_deref());
            list.resume(position, row, by_key);
            list.deeper = title.is_some();
        }
        self.update()?;
        Ok(true)
    }

    /// After a key or a click: does what the list or the bar that got it asks for.
    pub(crate) fn answer_menu(&mut self, widget: WidgetId) -> Result<()> {
        let by_key = self.menus.by_key;
        let Some(asking) = self.store.get_mut(widget) else {
            return Ok(());
        };
        let asking: &mut dyn Any = asking;
        if let Some(bar) = asking.downcast_mut::<MenuBar>() {
            let Some(title) = bar.clicked.take() else {
                return Ok(());
            };
            let bars = self.menus.bars.iter();
            let Some((bar, menu)) = bars.copied().find(|b| b.0 == widget) else {
                return Ok(());
            };
            if !self.open_title(bar, title, by_key)? {
                self.report(UiEvent::MenuChosen { menu, row: title });
            }
            return Ok(());
        }
        let ask = asking.downcast_mut::<MenuList>().and_then(|l| l.ask.take());
        let (Some(ask), Some(open)) = (ask, &self.menus.open) else {
            return Ok(());
        };
        let Some(level) = open.levels.iter().position(|l| l.list == widget) else {
            return Ok(());
        };
        match ask {
            Ask::Choose(row) => {
                let menu = open.menu;
                let depth = if open.panel.is_some() {
                    open.path.len()
                } else {
                    level
                };
                let path = open.first_row().into_iter();
                let path = path.chain(open.path[..depth].iter().copied());
                let found = self.menus.menus.get(&menu).and_then(|m| follow(m, path));
                let entry = found.and_then(|(m, _)| m.entry(row));
                let Some(entry) = entry.filter(|e| e.row().is_some_and(|row| row.enabled)) else {
                    return Ok(());
                };
                if entry.submenu().is_some() {
                    return self.open_submenu(depth, row, by_key);
                }
                self.close_menu_by(ClosedBy::User)?;
                self.update()?;
                self.report(UiEvent::MenuChosen { menu, row });
            }
            Ask::Back if open.panel.is_some() => {
                self.panel_back()?;
            }
            Ask::Back => self.close_levels(level)?,
            Ask::Neighbour { forward } => {
                let Some((bar, title)) = open.bar else {
                    return Ok(());
                };
                let next = self.get(bar).and_then(|b| b.neighbour(forward));
                if let Some(next) = next.filter(|&next| next != title) {
                    self.open_title(bar, next, by_key)?;
                }
            }
        }
        Ok(())
    }

    /// Layers were closed: forgets the levels that were in them.
    pub(crate) fn menu_layers_closed(&mut self, closed: &[LayerId]) -> Result<()> {
        let by_key = self.menus.by_key;
        let Some(open) = &mut self.menus.open else {
            return Ok(());
        };
        let first = open.levels.iter().position(|l| closed.contains(&l.layer));
        let Some(first) = first else {
            return Ok(());
        };
        self.menus.pending = None;
        let gone = open.levels.split_off(first);
        match first.checked_sub(1) {
            Some(before) => {
                let row = open.path[before];
                open.path.truncate(before);
                let list = open.levels[before].list;
                if let Some(list) = self.get_mut(list) {
                    list.submenu_closed(row, by_key);
                }
            }
            None => {
                let bar = open.bar;
                self.menus.open = None;
                if let Some(bar) = bar.and_then(|(bar, _)| self.get_mut(bar)) {
                    bar.open = None;
                }
            }
        }
        for level in gone {
            self.with_event(level.list.untyped(), |w, cx| {
                let w: &mut dyn Any = w;
                match w.downcast_mut::<MenuList>() {
                    Some(list) => list.clear(cx.scene()),
                    None => Ok(()),
                }
            })?;
            self.remove(level.list)?;
        }
        Ok(())
    }

    /// Before a layout: shows what the menus say now, and closes what is gone.
    pub(crate) fn refresh_menus(&mut self) -> Result<()> {
        if !std::mem::take(&mut self.menus.changed) {
            return Ok(());
        }
        let mut bars = std::mem::take(&mut self.menus.bars);
        bars.retain(|&(bar, menu)| {
            let entries = self.menus.menus.get(&menu).map(|m| m.entries.clone());
            let bar = self.get_mut(bar);
            bar.map(|bar| bar.set_entries(&entries.unwrap_or_default()))
                .is_some()
        });
        self.menus.bars = bars;

        let Some(open) = &self.menus.open else {
            return Ok(());
        };
        let described = self.menus.menus.get(&open.menu);
        let depths = if open.panel.is_some() {
            open.path.len()..open.path.len() + 1
        } else {
            0..open.levels.len()
        };
        let mut shown = Vec::new();
        let mut lost = None;
        for depth in depths {
            let path = open.first_row().into_iter();
            let path = path.chain(open.path[..depth].iter().copied());
            let Some((menu, title)) = described.and_then(|m| follow(m, path)) else {
                lost = Some(depth);
                break;
            };
            let title = title.filter(|_| open.panel.is_some());
            let list = match open.panel {
                Some(_) => open.levels[0].list,
                None => open.levels[depth].list,
            };
            shown.push((list, menu.entries.clone(), title.map(|t| t.text.clone())));
        }
        let panel = open.panel.is_some();
        for (list, entries, title) in shown {
            if let Some(list) = self.get_mut(list) {
                list.set_entries(&entries, title.as_deref());
            }
        }
        match lost {
            None => Ok(()),
            Some(0) => self.close_menu().map(|_| ()),
            // Goes back as far as there is something, by way of `update`.
            Some(_) if panel => match self.panel_up()? {
                true => Ok(()),
                false => self.close_menu().map(|_| ()),
            },
            Some(level) => self.close_levels(level),
        }
    }

    /// As `panel_back`, wherever the panel is, without a layout. Returns whether a level is left.
    fn panel_up(&mut self) -> Result<bool> {
        let Some(open) = &mut self.menus.open else {
            return Ok(false);
        };
        let list = open.levels[0].list;
        while let Some(row) = open.path.pop() {
            let position = open.panel.as_mut().and_then(|p| p.pop()).unwrap_or(0.0);
            let found = self.menus.menus.get(&open.menu);
            let found = found.and_then(|m| follow(m, open.path.iter().copied()));
            let Some((menu, title)) = found else {
                continue;
            };
            let entries = menu.entries.clone();
            let title = title.map(|row| row.text.clone());
            if let Some(list) = self.get_mut(list) {
                list.set_entries(&entries, title.as_deref());
                list.resume(position, row, false);
                list.deeper = title.is_some();
            }
            return Ok(true);
        }
        Ok(false)
    }

    /// Whether a widget is a level of a menu or a bar: a click on it leaves the focus where it is.
    pub(crate) fn is_menu(&self, widget: WidgetId) -> bool {
        self.store.get(widget).is_some_and(|w| {
            let w: &dyn Any = w;
            w.is::<MenuList>() || w.is::<MenuBar>()
        })
    }

    /// The pointer moved to `(x, y)` (UI units): the level there is no longer the keyboard's.
    pub(crate) fn menu_pointer_moved(&mut self, x: f32, y: f32) {
        let level = self.root_at(x, y).and_then(|id| self.store.get_mut(id));
        let level = level.map(|w| w as &mut dyn Any);
        if let Some(list) = level.and_then(|w| w.downcast_mut::<MenuList>()) {
            list.by_key = false;
        }
    }

    /// The pointer was told to all widgets: finds the row whose submenu is to open, or to close, in a
    /// moment.
    pub(crate) fn watch_menu_pointer(&mut self) {
        let found = self.row_waited_for();
        let pending = &self.menus.pending;
        let same = pending.as_ref().map(|p| (p.level, p.row)) == found;
        if !same {
            self.menus.pending = found.map(|(level, row)| Pending {
                level,
                row,
                since: None,
            });
        }
    }

    fn row_waited_for(&self) -> Option<(usize, usize)> {
        let open = self.menus.open.as_ref()?;
        if self.pointer_kind() != PointerKind::Mouse || open.panel.is_some() {
            return None;
        }
        let lists = open.levels.iter().enumerate();
        let mut lists = lists.filter_map(|(i, level)| Some((i, self.get(level.list)?)));
        let (level, list) = lists.find(|(_, list)| list.hovered.is_some())?;
        let row = list.hovered?;
        let waits = list.open_row != Some(row) && (list.open_row.is_some() || list.opens(row));
        waits.then_some((level, row))
    }

    pub(crate) fn forget_menu_pointer(&mut self) {
        self.menus.pending = None;
    }

    /// Whether a row waits for its time.
    pub(crate) fn menu_waits(&self) -> bool {
        self.menus.pending.is_some()
    }

    /// A frame at `time`: opens or closes a submenu once the pointer was on a row long enough.
    pub(crate) fn advance_menu(&mut self, time: f64) -> Result<()> {
        let Some(pending) = &mut self.menus.pending else {
            return Ok(());
        };
        let since = *pending.since.get_or_insert(time);
        if time < since {
            pending.since = Some(time);
        }
        if time - since < HOVER_TIME {
            return Ok(());
        }
        let (level, row) = (pending.level, pending.row);
        self.menus.pending = None;
        let open = self.menus.open.as_ref();
        let list = open.and_then(|open| self.get(open.levels.get(level)?.list));
        if list.is_some_and(|list| list.opens(row)) {
            self.open_submenu(level, row, false)
        } else {
            self.close_levels(level + 1)
        }
    }

    /// The title at `(x, y)` (UI units) of the bar whose menu is open, if that doesn't cover it.
    fn open_bar_at(&self, x: f32, y: f32) -> Option<(WidgetId<MenuBar>, usize, usize)> {
        let open = self.menus.open.as_ref()?;
        let (bar, title) = open.bar?;
        // Not behind a dialog the app opened since.
        let top = open.levels.last()?.layer;
        let covered = open.levels.iter().any(|level| {
            let list = self.get(level.list);
            list.is_some_and(|l| l.base().shown() && l.base().rect().contains(x, y))
        });
        if covered || self.top_layer() != Some(top) {
            return None;
        }
        let at = self.get(bar)?.title_at(x, y)?;
        Some((bar, title, at))
    }

    /// The mouse moved to `(x, y)` (UI units): over another title it opens that one's menu.
    pub(crate) fn hover_bar(&mut self, x: f32, y: f32) -> Result<()> {
        if self.pointer_kind() != PointerKind::Mouse {
            return Ok(());
        }
        if let Some((bar, open, at)) = self.open_bar_at(x, y) {
            if open != at {
                self.open_title(bar, at, false)?;
                self.update()?;
            }
        }
        Ok(())
    }

    /// A press at `(x, y)` (UI units) on the bar whose menu is open. Returns whether that is all it does;
    /// `None` if it isn't on a title.
    pub(crate) fn press_bar(&mut self, x: f32, y: f32) -> Result<Option<bool>> {
        let Some((bar, open, at)) = self.open_bar_at(x, y) else {
            return Ok(None);
        };
        if open == at {
            self.close_menu_by(ClosedBy::User)?;
            return Ok(Some(true));
        }
        if self.open_title(bar, at, false)? {
            return Ok(Some(true));
        }
        // A title that is chosen: by this click.
        self.close_menu_by(ClosedBy::User)?;
        self.update()?;
        Ok(Some(false))
    }

    /// Whether `(x, y)`, on the level `content`, is on the row whose submenu is open: a press there leaves
    /// it open.
    pub(crate) fn is_on_open_row(&self, content: WidgetId, x: f32, y: f32) -> bool {
        let list = self.menu_list(content);
        list.is_some_and(|l| l.open_row.is_some() && l.open_row == l.row_at(x, y))
    }

    fn menu_list(&self, id: WidgetId) -> Option<&MenuList> {
        let widget: &dyn Any = self.store.get(id)?;
        widget.downcast_ref()
    }

    /// Where a level of a menu goes in `area`, a part of `window`. `None` if what it belongs to is gone.
    pub(crate) fn place_menu(
        &mut self,
        place: MenuPlace,
        content: WidgetId,
        area: Rect,
        window: Rect,
    ) -> Option<Rect> {
        let list = self.menu_list(content)?;
        let full = list.full_height();
        let (beside, place) = match place {
            MenuPlace::Panel(side) => {
                let height = area.height().max(0.0);
                let width = list.width_for(full > height + FITS).min(area.width());
                let (rect, inset) = match side {
                    MenuSide::Left => {
                        let free = area.left - window.left;
                        let rect = Rect::from_size(window.left, area.top, free + width, height);
                        (rect, [free, 0.0])
                    }
                    MenuSide::Right => {
                        let free = window.right - area.right;
                        let left = area.right - width;
                        (
                            Rect::from_size(left, area.top, width + free, height),
                            [0.0, free],
                        )
                    }
                };
                let widget: &mut dyn Any = self.store.get_mut(content)?;
                widget.downcast_mut::<MenuList>()?.inset = inset;
                return Some(rect);
            }
            MenuPlace::Popup(PopupPlace::At(x, y)) => (Rect::new(x, y, x, y), PopupPlace::At(x, y)),
            MenuPlace::Popup(place) => (self.seen_part(place.widget()?)?, place),
            MenuPlace::Title(bar, title) => {
                self.seen_part(bar.untyped())?;
                let rect = self.get(bar)?.title_rect(title)?;
                (rect, PopupPlace::Below(bar.untyped()))
            }
            MenuPlace::Row(parent, row) => {
                self.seen_part(parent.untyped())?;
                let mut rect = self.get(parent)?.row_rect(row)?;
                // So its first row is beside this one.
                rect.top -= list.look.padding[1];
                (rect, PopupPlace::RightOf(parent.untyped()))
            }
        };
        // Above and below it scrolls rather than covers what it belongs to.
        let mut room = area;
        let (above, below) = (beside.top - area.top, area.bottom - beside.bottom);
        let goes_below = match place {
            PopupPlace::Below(_) => Some(full <= below + FITS || (full > above && below >= above)),
            PopupPlace::Above(_) => Some(full > above + FITS && (full <= below || below > above)),
            _ => None,
        };
        match goes_below {
            Some(true) => room.top = room.top.max(beside.bottom),
            Some(false) => room.bottom = room.bottom.min(beside.top),
            None => {}
        }
        let height = full.min(room.height()).max(0.0);
        let width = list.width_for(full > height + FITS);
        let size = (width.min(area.width()).max(0.0), height);
        Some(place.place(beside, size, room))
    }
}
