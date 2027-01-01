use std::any::Any;

use anyhow::Result;
use feather::clip::ClipRect;
use feather::math::{Vec2, Vec4};
use feather::scene::Scene;
use feather::text::TextSize;
use feather::uniform::UniformValue;
use winit::keyboard::KeyCode;

use crate::focus::KeyInput;
use crate::hud::Hud;
use crate::label::{Label, TEXT_Z};
use crate::rect::Rect;
use crate::widget::{
    position_transform, quad_transform, Align, EventContext, LayoutContext, UiEvent, Widget,
    WidgetBase, WidgetId,
};

/// Between the background and the text: what is at one depth is drawn in the order of the
/// widgets, so icons among the texts would split the texts' draws.
const ICON_Z: f32 = TEXT_Z / 2.0;

/// The uniform of the text shader that gives the colour.
const COLOR: &str = "color";

/// By how much contents may be larger than their room and count as fitting, in UI units: a button
/// of its preferred size isn't to cut its text because of rounding.
const TOLERANCE: f32 = 0.1;

/// What a button looks like: one of these at a time, from whether it is enabled, on, pressed and
/// under the pointer. Each can have a material for the background (`Button::material_for`) and a
/// colour for the text and the icon (`Button::color_for`). Where none was given for a look, that
/// of another one is used, for each of the three on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ButtonLook {
    Normal,
    /// The pointer is over the button. Else as `Normal`.
    Hover,
    /// Pressed, with the pointer over it. Else as `Normal`.
    Pressed,
    /// Switched on. Else as `Normal`.
    On,
    /// Else as `On`, then `Hover`, then `Normal`.
    OnHover,
    /// Else as `Pressed`, then `On`, then `Normal`.
    OnPressed,
    /// Whether the pointer is over it makes no difference. Else as `Normal`.
    Disabled,
    /// Else as `Disabled`, then `On`, then `Normal`.
    OnDisabled,
}

const LOOKS: usize = ButtonLook::OnDisabled as usize + 1;

impl ButtonLook {
    /// The look itself, then those that stand in for it, the best first.
    fn or_else(self) -> &'static [ButtonLook] {
        use ButtonLook::*;
        match self {
            Normal => &[Normal],
            Hover => &[Hover, Normal],
            Pressed => &[Pressed, Normal],
            On => &[On, Normal],
            OnHover => &[OnHover, On, Hover, Normal],
            OnPressed => &[OnPressed, Pressed, On, Normal],
            Disabled => &[Disabled, Normal],
            OnDisabled => &[OnDisabled, Disabled, On, Normal],
        }
    }

    /// The first one `of` gives, for this look or those that stand in for it.
    fn find<T>(self, of: impl Fn(ButtonLook) -> Option<T>) -> Option<T> {
        self.or_else().iter().find_map(|&look| of(look))
    }
}

/// A button: a rectangle with a text, an icon or both, that looks different while it is under the
/// pointer, pressed, on or disabled (`ButtonLook`).
///
/// Pressing it takes the press; releasing it over the button reports `UiEvent::Clicked`, and
/// releasing it elsewhere doesn't, so a press can be taken back by moving away. A disabled button
/// takes the press too, so that it doesn't go to what is behind, but does nothing. Whether a
/// button is on is up to the app: a click doesn't change it.
///
/// Tab gives an enabled button the focus; Enter and Space then click it. A click doesn't.
///
/// In every frame, set the states through the hud: `Hud::set_button_enabled`,
/// `Hud::set_button_on`, `Hud::set_button_text` and `Hud::set_button_icon` do nothing when nothing
/// changes, and the states never need a layout.
///
/// Its preferred size is that of its contents with the padding, in each direction in which none
/// was set (`Widget::with_size`, `with_width`, `with_height`). Contents that don't fit are cut at
/// the padding, at the end of the text. A button without a text and an icon keeps the size
/// of `WidgetBase::new`.
pub struct Button {
    base: WidgetBase,
    materials: [Option<usize>; LOOKS],
    colors: [Option<Vec4>; LOOKS],
    icon_colors: [Option<Vec4>; LOOKS],
    label: Option<Label>,
    icon: Option<Label>,
    icon_above: bool,
    icon_width: Option<f32>,
    gap: f32,
    padding: [f32; 2],
    content_align: Align,
    background: Option<usize>,
    /// What the background was last given.
    shown: Option<ButtonLook>,
    /// Whether the pointer is over it, known also while it is disabled.
    hover: bool,
    pressed: bool,
    on: bool,
    enabled: bool,
}

impl Default for Button {
    fn default() -> Self {
        Self::new()
    }
}

impl Button {
    pub fn new() -> Self {
        Self {
            base: WidgetBase::new(),
            materials: [None; LOOKS],
            colors: [None; LOOKS],
            icon_colors: [None; LOOKS],
            label: None,
            icon: None,
            icon_above: false,
            icon_width: None,
            gap: 0.0,
            padding: [0.0; 2],
            content_align: Align::Center,
            background: None,
            shown: None,
            hover: false,
            pressed: false,
            on: false,
            enabled: true,
        }
    }

    /// The material of the background.
    pub fn material(self, material: usize) -> Self {
        self.material_for(ButtonLook::Normal, material)
    }

    /// The material while the pointer is over the button.
    pub fn hover_material(self, material: usize) -> Self {
        self.material_for(ButtonLook::Hover, material)
    }

    /// The material while the button is pressed (with the pointer over it).
    pub fn pressed_material(self, material: usize) -> Self {
        self.material_for(ButtonLook::Pressed, material)
    }

    /// The material of the background for `look`. A look without one, also by way of those that
    /// stand in for it, has no background.
    pub fn material_for(mut self, look: ButtonLook, material: usize) -> Self {
        self.materials[look as usize] = Some(material);
        self
    }

    /// The colour of the text for `look`, and of the icon unless it has its own
    /// (`icon_color_for`).
    ///
    /// It is the uniform `color` of the text's node, a `vec4` its shader must have; the label's
    /// material stays the same for all looks. For a look without a colour, also by way of those
    /// that stand in for it, it is the material's. A button that was given no colours leaves the
    /// uniform alone.
    pub fn color_for(mut self, look: ButtonLook, color: Vec4) -> Self {
        self.colors[look as usize] = Some(color);
        self
    }

    /// The colour of the icon for `look`, if it isn't that of the text.
    pub fn icon_color_for(mut self, look: ButtonLook, color: Vec4) -> Self {
        self.icon_colors[look as usize] = Some(color);
        self
    }

    /// The text. Of the label, its own size, alignment and margin don't matter.
    pub fn label(mut self, label: Label) -> Self {
        self.label = Some(label);
        self
    }

    /// The icon: a label too, usually of a font of icons. It is before the text, or above it
    /// (`icon_above`). One with an empty text is like none.
    pub fn icon(mut self, icon: Label) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Puts the icon above the text.
    pub fn icon_above(mut self) -> Self {
        self.icon_above = true;
        self
    }

    /// The width kept for the icon before the text, also when there is no icon: with the same one,
    /// the texts of the rows of a menu start at the same place. The icon is in its middle; a wider
    /// icon takes more.
    pub fn icon_width(mut self, width: f32) -> Self {
        self.icon_width = Some(width);
        self
    }

    /// The space between the icon and the text (default 0).
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    /// The space kept free left and right of the contents, and above and below them (default 0).
    /// The second counts only for the preferred height, as the contents are in the middle.
    pub fn padding(mut self, horizontal: f32, vertical: f32) -> Self {
        self.padding = [horizontal, vertical];
        self
    }

    /// Where the contents are between left and right: `Start`, `Center` (the default) or `End`.
    /// `Fill` is as `Center`.
    pub fn content_align(mut self, align: Align) -> Self {
        self.content_align = align;
        self
    }

    /// `set_on`, for building buttons.
    pub fn on(mut self, on: bool) -> Self {
        self.set_on(on);
        self
    }

    /// `set_enabled`, for building buttons.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.set_enabled(enabled);
        self
    }

    pub fn get_label(&self) -> Option<&Label> {
        self.label.as_ref()
    }

    pub fn get_label_mut(&mut self) -> Option<&mut Label> {
        self.label.as_mut()
    }

    pub fn get_icon(&self) -> Option<&Label> {
        self.icon.as_ref()
    }

    pub fn get_icon_mut(&mut self) -> Option<&mut Label> {
        self.icon.as_mut()
    }

    /// Switches the button on or off, which is only a look; seen after the next layout. Use
    /// `Hud::set_button_on` for a button in a hud, which needs no layout.
    pub fn set_on(&mut self, on: bool) {
        self.on = on;
    }

    pub fn is_on(&self) -> bool {
        self.on
    }

    /// Enables or disables the button; seen after the next layout. Use `Hud::set_button_enabled`
    /// for a button in a hud, which needs no layout. Disabling it while it is pressed ends the
    /// press without a click, also if it is enabled again before the release.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        self.pressed = self.pressed && enabled;
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Whether the pointer is over the button, also if it is disabled.
    pub fn is_hovered(&self) -> bool {
        self.hover
    }

    /// Whether the button is pressed (it may not be clicked: the pointer can be elsewhere).
    pub fn is_pressed(&self) -> bool {
        self.pressed
    }

    /// What the button looks like now.
    pub fn look(&self) -> ButtonLook {
        let pressed = self.pressed && self.hover;
        match (self.enabled, self.on) {
            (false, false) => ButtonLook::Disabled,
            (false, true) => ButtonLook::OnDisabled,
            (true, false) if pressed => ButtonLook::Pressed,
            (true, false) if self.hover => ButtonLook::Hover,
            (true, false) => ButtonLook::Normal,
            (true, true) if pressed => ButtonLook::OnPressed,
            (true, true) if self.hover => ButtonLook::OnHover,
            (true, true) => ButtonLook::On,
        }
    }

    /// The node drawing the background, once the button has been laid out.
    pub fn background_node(&self) -> Option<usize> {
        self.background
    }

    /// Gives the nodes there are the materials and colours of the look.
    fn show_state(&mut self, scene: &mut Scene) -> Result<()> {
        let look = self.look();
        if let Some(node) = self.background.filter(|_| self.shown != Some(look)) {
            let material = look.find(|l| self.materials[l as usize]);
            if let Some(background) = scene.get_node_mut(node) {
                background.set_visible(material.is_some());
            }
            if let Some(material) = material {
                let current = scene.get_node(node).and_then(|n| n.get_material());
                if current != Some(material) {
                    scene.node_set_material(node, material)?;
                }
            }
            self.shown = Some(look);
        }
        let given = |colors: &[Option<Vec4>; LOOKS]| colors.iter().any(Option::is_some);
        let text = |l: ButtonLook| self.colors[l as usize];
        let icon = |l: ButtonLook| self.icon_colors[l as usize].or(text(l));
        if given(&self.colors) {
            set_color(scene, self.label.as_ref(), look.find(text));
        }
        if given(&self.colors) || given(&self.icon_colors) {
            set_color(scene, self.icon.as_ref(), look.find(icon));
        }
        Ok(())
    }

    /// Where the contents are, and their size.
    fn contents(&self) -> Contents {
        let size = |label: &Option<Label>| {
            let label = label.as_ref().filter(|l| !l.text().is_empty());
            label.map(|l| l.text_size())
        };
        let (icon, text) = (size(&self.icon), size(&self.label));
        let gap = |between: bool| if between { self.gap } else { 0.0 };
        if self.icon_above {
            let of = |size: Option<TextSize>| size.unwrap_or_default();
            let gap = gap(icon.is_some() && text.is_some());
            return Contents {
                width: of(icon).width.max(of(text).width),
                height: of(icon).height + gap + of(text).height,
                icon_column: 0.0,
                text_x: 0.0,
            };
        }
        let icon_width = icon.map(|i| i.width);
        let column = match (self.icon_width, icon_width) {
            (Some(kept), icon) => Some(icon.map_or(kept, |icon| icon.max(kept))),
            (None, icon) => icon,
        };
        let text_x = column.map_or(0.0, |column| column + gap(text.is_some()));
        // An empty text too is as high as a line: a button doesn't change its height with it.
        let height = |label: &Option<Label>| label.as_ref().map_or(0.0, |l| l.text_size().height);
        Contents {
            width: text_x + text.map_or(0.0, |t| t.width),
            height: height(&self.icon).max(height(&self.label)),
            icon_column: column.unwrap_or_default(),
            text_x,
        }
    }

    /// The left edge of something `width` wide. What doesn't fit begins where the room does.
    fn align(&self, width: f32) -> f32 {
        let room = self.base.rect().width() - 2.0 * self.padding[0];
        let left = match self.content_align {
            _ if width > room => 0.0,
            Align::Start => 0.0,
            Align::Fill | Align::Center => (room - width) / 2.0,
            Align::End => room - width,
        };
        self.padding[0] + left
    }

    /// Cuts off what of `label`, which is at `(x, y)`, is outside the button's room.
    fn cut(&self, label: &Label, x: f32, y: f32, cx: &mut LayoutContext) -> Result<()> {
        let (rect, padding) = (self.base.rect(), self.padding[0]);
        let room = Rect::new(padding, 0.0, rect.width() - padding, rect.height());
        cut_label(label, x, y, room, cx)
    }
}

/// Cuts off what of `label`, which is at `(x, y)` in a widget, is outside of `room` there.
pub(crate) fn cut_label(
    label: &Label,
    x: f32,
    y: f32,
    room: Rect,
    cx: &mut LayoutContext,
) -> Result<()> {
    let size = label.text_size();
    // Only then, as texts in different clips aren't drawn together.
    let outside = x < room.left - TOLERANCE
        || x + size.width > room.right + TOLERANCE
        || y < room.top - TOLERANCE
        || y + size.height > room.bottom + TOLERANCE;
    let clip = outside.then(|| {
        ClipRect::new(
            Vec2::new(room.left - x, y - room.bottom),
            Vec2::new(room.right - x, y - room.top),
        )
    });
    let Some(node) = label.text_node() else {
        return Ok(());
    };
    if let Some(node) = cx.scene().get_node_mut(node) {
        if node.get_clip() != clip {
            node.set_clip(clip);
        }
    }
    Ok(())
}

/// The size of a button's contents, and where they are in it.
struct Contents {
    width: f32,
    height: f32,
    /// With the icon before the text: the width it is in the middle of, and where the text begins.
    icon_column: f32,
    text_x: f32,
}

/// Gives the text of `label` a colour of its own, or that of its material.
pub(crate) fn set_color(scene: &mut Scene, label: Option<&Label>, color: Option<Vec4>) {
    let node = label.and_then(|l| l.text_node());
    let Some(node) = node.and_then(|n| scene.get_node_mut(n)) else {
        return;
    };
    let color = color.map(UniformValue::from);
    // Asking for uniforms to change them makes the scene work them out again.
    if node.uniforms().get(COLOR) == color.as_ref() {
        return;
    }
    match color {
        Some(color) => {
            node.uniforms_mut().set(COLOR, color);
        }
        None => {
            node.uniforms_mut().remove(COLOR);
        }
    }
}

impl Widget for Button {
    fn base(&self) -> &WidgetBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut WidgetBase {
        &mut self.base
    }

    fn measure(&mut self, cx: &mut LayoutContext) -> Result<()> {
        for label in [&mut self.label, &mut self.icon].into_iter().flatten() {
            label.update_text(cx)?;
        }
        if self.label.is_some() || self.icon.is_some() {
            let contents = self.contents();
            self.base.set_measured_size(
                contents.width + 2.0 * self.padding[0],
                contents.height + 2.0 * self.padding[1],
            );
        }
        Ok(())
    }

    fn arrange(&mut self, cx: &mut LayoutContext) -> Result<Vec<(WidgetId, Rect)>> {
        let rect = self.base.rect();
        let background = match self.background {
            Some(node) => node,
            None => *self.background.insert(cx.create_quad(None)?),
        };
        let local = Rect::from_size(0.0, 0.0, rect.width(), rect.height());
        cx.set_transform(background, quad_transform(local, 0.0))?;
        self.show_state(cx.scene())?;

        let contents = self.contents();
        let left = self.align(contents.width);
        let middle = |height: f32| (rect.height() - height) / 2.0;
        if let Some(label) = &self.label {
            let size = label.text_size();
            let (x, y) = if self.icon_above {
                // Under the icon, if there is one.
                let y = middle(contents.height) + contents.height - size.height;
                (self.align(size.width), y)
            } else {
                (left + contents.text_x, middle(size.height))
            };
            label.place_text(cx, x, y)?;
            self.cut(label, x, y, cx)?;
        }
        if let Some(icon) = &self.icon {
            let size = icon.text_size();
            let (x, y) = if self.icon_above {
                (self.align(size.width), middle(contents.height))
            } else {
                let x = left + (contents.icon_column - size.width) / 2.0;
                (x, middle(size.height))
            };
            if let Some(node) = icon.text_node() {
                cx.set_transform(node, position_transform(x, y, ICON_Z))?;
            }
            self.cut(icon, x, y, cx)?;
        }
        Ok(Vec::new())
    }

    fn mouse_move(&mut self, x: f32, y: f32, cx: &mut EventContext) -> Result<()> {
        self.hover = cx.is_over(x, y);
        self.show_state(cx.scene())
    }

    fn mouse_down(&mut self, _x: f32, _y: f32, cx: &mut EventContext) -> Result<bool> {
        self.pressed = self.enabled;
        self.hover = true;
        self.show_state(cx.scene())?;
        Ok(true)
    }

    fn mouse_drag(&mut self, x: f32, y: f32, cx: &mut EventContext) -> Result<()> {
        self.mouse_move(x, y, cx)
    }

    fn mouse_cancel(&mut self, cx: &mut EventContext) -> Result<()> {
        self.pressed = false;
        self.hover = false;
        self.show_state(cx.scene())
    }

    fn mouse_up(&mut self, x: f32, y: f32, cx: &mut EventContext) -> Result<()> {
        // Not when it was disabled since the press, also if only for a while.
        let pressed = std::mem::take(&mut self.pressed);
        self.hover = cx.is_over(x, y);
        if pressed && self.hover {
            let widget = cx.id();
            cx.emit(UiEvent::Clicked { widget });
        }
        self.show_state(cx.scene())
    }

    fn takes_focus(&self) -> bool {
        self.enabled
    }

    fn key_pressed(&mut self, input: &KeyInput, cx: &mut EventContext) -> Result<bool> {
        let clicks = matches!(
            input.key,
            KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space
        );
        if !clicks || input.has_modifier() {
            return Ok(false);
        }
        if !input.repeat {
            let widget = cx.id();
            cx.emit(UiEvent::Clicked { widget });
        }
        Ok(true)
    }
}

/// What an app sets on its buttons in every frame, e.g. from a table of commands. Setting what is
/// already there costs a comparison; handles of removed buttons are ignored.
impl Hud {
    /// Enables or disables a button (`Button::set_enabled`), at once and without a layout.
    pub fn set_button_enabled(&mut self, button: WidgetId<Button>, enabled: bool) -> Result<()> {
        if self.get(button).is_none_or(|b| b.enabled == enabled) {
            return Ok(());
        }
        self.change_state(button, |b| b.set_enabled(enabled))?;
        self.check_focus()?;
        Ok(())
    }

    /// Switches a button on or off (`Button::set_on`), at once and without a layout.
    pub fn set_button_on(&mut self, button: WidgetId<Button>, on: bool) -> Result<()> {
        if self.get(button).is_none_or(|b| b.on == on) {
            return Ok(());
        }
        self.change_state(button, |b| b.set_on(on))
    }

    /// Changes the text of a button that has a label. Another one than before needs a layout.
    pub fn set_button_text(&mut self, button: WidgetId<Button>, text: &str) {
        let label = self.get(button).and_then(|b| b.get_label());
        if label.is_some_and(|l| l.text() != text) {
            let button = self.get_mut(button);
            button.unwrap().get_label_mut().unwrap().set_text(text);
        }
    }

    /// Changes the icon of a button that has one, e.g. to the sign for pause: the text of its
    /// label, which may be empty for none. Another one than before needs a layout.
    pub fn set_button_icon(&mut self, button: WidgetId<Button>, icon: &str) {
        let label = self.get(button).and_then(|b| b.get_icon());
        if label.is_some_and(|l| l.text() != icon) {
            let button = self.get_mut(button);
            button.unwrap().get_icon_mut().unwrap().set_text(icon);
        }
    }

    fn change_state(
        &mut self,
        button: WidgetId<Button>,
        change: impl FnOnce(&mut Button),
    ) -> Result<()> {
        self.with_event(button.untyped(), |widget, cx| {
            let widget: &mut dyn Any = widget;
            let Some(button) = widget.downcast_mut::<Button>() else {
                return Ok(());
            };
            change(button);
            button.show_state(cx.scene())
        })?;
        Ok(())
    }
}
