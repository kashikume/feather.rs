//! Tests of a button's states, looks, contents and size in a hud of 800 × 600 units (no GPU
//! needed). An `A` is 8 wide in a text of 16 units and 16 in an icon of 32.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use feather::clip::ClipRect;
use feather::featherapp::PointerKind;
use feather::math::{Vec2, Vec4};
use feather::text::TextBuilder;
use feather::uniform::UniformValue;

use crate::tests::{fixture, Fixture};
use crate::*;

const LOOKS: [ButtonLook; 8] = [
    ButtonLook::Normal,
    ButtonLook::Hover,
    ButtonLook::Pressed,
    ButtonLook::On,
    ButtonLook::OnHover,
    ButtonLook::OnPressed,
    ButtonLook::Disabled,
    ButtonLook::OnDisabled,
];

/// A colour that tells looks apart.
fn color(look: ButtonLook) -> Vec4 {
    Vec4::new(look as usize as f32, 0.0, 0.0, 1.0)
}

/// Widgets in the same place, the first in front, and how often they were laid out.
struct Pile {
    base: WidgetBase,
    parts: Vec<(WidgetId, Rect)>,
    layouts: Arc<AtomicUsize>,
}

impl Widget for Pile {
    fn base(&self) -> &WidgetBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut WidgetBase {
        &mut self.base
    }

    fn children(&self) -> Vec<WidgetId> {
        self.parts.iter().map(|p| p.0).collect()
    }

    fn arrange(&mut self, _cx: &mut LayoutContext) -> anyhow::Result<Vec<(WidgetId, Rect)>> {
        self.layouts.fetch_add(1, Ordering::Relaxed);
        Ok(self.parts.clone())
    }
}

impl Fixture {
    fn icon(&self, text: &str) -> Label {
        Label::new(TextBuilder::new(self.font).height(32.0), self.text, text)
    }

    /// A button over the whole hud, 800 × 600.
    fn full(&mut self, button: Button) -> WidgetId<Button> {
        let id = self.hud.add(button).unwrap();
        self.hud.set_root(Some(id.into()));
        self.hud.update().unwrap();
        id
    }

    /// Shows `button` with `back` behind it, both 100 × 100 in the corner. Returns their handles
    /// and the number of layouts.
    fn pile(
        &mut self,
        button: Button,
        back: Button,
    ) -> (WidgetId<Button>, WidgetId<Button>, Arc<AtomicUsize>) {
        let front = self.hud.add(button).unwrap();
        let back = self.hud.add(back).unwrap();
        let place = Rect::new(0.0, 0.0, 100.0, 100.0);
        let layouts = Arc::new(AtomicUsize::new(0));
        let pile = Pile {
            base: WidgetBase::new(),
            parts: vec![(front.into(), place), (back.into(), place)],
            layouts: layouts.clone(),
        };
        let pile = self.hud.add(pile).unwrap();
        self.hud.set_root(Some(pile.into()));
        self.hud.update().unwrap();
        (front, back, layouts)
    }

    fn look(&self, button: WidgetId<Button>) -> ButtonLook {
        self.hud.get(button).unwrap().look()
    }

    /// Brings `button`, which fills the window, to `look` with the mouse and the two states.
    fn bring_to(&mut self, button: WidgetId<Button>, look: ButtonLook) {
        use ButtonLook::*;
        self.hud.mouse_cancel().unwrap();
        self.hud.mouse_left().unwrap();
        let on = matches!(look, On | OnHover | OnPressed | OnDisabled);
        let enabled = !matches!(look, Disabled | OnDisabled);
        self.hud.set_button_on(button, on).unwrap();
        self.hud.set_button_enabled(button, enabled).unwrap();
        if matches!(look, Hover | OnHover | Pressed | OnPressed) {
            self.hud.mouse_move(50.0, 50.0).unwrap();
        }
        if matches!(look, Pressed | OnPressed) {
            self.hud.mouse_down(50.0, 50.0).unwrap();
        }
        assert_eq!(self.look(button), look);
    }

    /// The colours of the text and of the icon on their nodes.
    fn colors(&self, button: WidgetId<Button>) -> [Option<Vec4>; 2] {
        let button = self.hud.get(button).unwrap();
        [button.get_label(), button.get_icon()].map(|label| {
            let node = label?.text_node().unwrap();
            let node = self.hud.scene().get_node(node).unwrap();
            match node.uniforms().get("color")? {
                UniformValue::Vec4(color) => Some(*color),
                other => panic!("{other:?}"),
            }
        })
    }

    /// The left, top, right and bottom of a label in its button.
    fn place_of(&self, label: Option<&Label>) -> [f32; 4] {
        let label = label.unwrap();
        let node = self.hud.scene().get_node(label.text_node().unwrap());
        let at = node.unwrap().get_transform().w;
        let size = label.text_size();
        [at.x, -at.y, at.x + size.width, -at.y + size.height]
    }

    fn text_at(&self, button: WidgetId<Button>) -> [f32; 4] {
        self.place_of(self.hud.get(button).unwrap().get_label())
    }

    fn icon_at(&self, button: WidgetId<Button>) -> [f32; 4] {
        self.place_of(self.hud.get(button).unwrap().get_icon())
    }

    fn clip_of(&self, label: Option<&Label>) -> Option<ClipRect> {
        let node = label.unwrap().text_node().unwrap();
        self.hud.scene().get_node(node).unwrap().get_clip()
    }

    fn preferred_size(&mut self, button: Button) -> (f32, f32) {
        let button = self.full(button);
        let base = self.hud.get(button).unwrap().base();
        (base.width(), base.height())
    }
}

#[test]
fn every_look_has_its_material_and_colors() {
    let mut f = fixture();
    let shader = f.hud.scene().get_material(f.normal).unwrap().get_shader();
    let materials = LOOKS.map(|_| f.hud.scene_mut().create_material(None, shader).unwrap());
    let mut button = Button::new().label(f.label("A")).icon(f.icon("A"));
    for (look, material) in LOOKS.into_iter().zip(materials) {
        button = button.material_for(look, material);
        button = button.color_for(look, color(look));
        button = button.icon_color_for(look, color(look) * 2.0);
    }
    let button = f.full(button);
    for (look, material) in LOOKS.into_iter().zip(materials) {
        f.bring_to(button, look);
        assert_eq!(f.material_of(button), Some(material), "{look:?}");
        let expected = [Some(color(look)), Some(color(look) * 2.0)];
        assert_eq!(f.colors(button), expected, "{look:?}");
    }
}

#[test]
fn a_look_not_given_falls_back_to_one_that_is() {
    use ButtonLook::*;
    // What is given, and what each look then has, in the order of `LOOKS`.
    let cases: [(&[ButtonLook], [ButtonLook; 8]); 6] = [
        (&[Normal], [Normal; 8]),
        (
            &[Normal, Hover, Pressed],
            [
                Normal, Hover, Pressed, Normal, Hover, Pressed, Normal, Normal,
            ],
        ),
        (
            &[Normal, Hover, Pressed, On],
            [Normal, Hover, Pressed, On, On, Pressed, Normal, On],
        ),
        (
            &[Normal, On, Disabled],
            [Normal, Normal, Normal, On, On, On, Disabled, Disabled],
        ),
        (
            &[Normal, Hover, On, OnHover, OnPressed, Disabled, OnDisabled],
            [
                Normal, Hover, Normal, On, OnHover, OnPressed, Disabled, OnDisabled,
            ],
        ),
        (
            &[Normal, Hover],
            [Normal, Hover, Normal, Normal, Hover, Normal, Normal, Normal],
        ),
    ];
    for (given, expected) in cases {
        let mut f = fixture();
        let shader = f.hud.scene().get_material(f.normal).unwrap().get_shader();
        let materials = LOOKS.map(|_| f.hud.scene_mut().create_material(None, shader).unwrap());
        let mut button = Button::new().label(f.label("A"));
        for &look in given {
            button = button.material_for(look, materials[look as usize]);
            button = button.color_for(look, color(look));
        }
        let button = f.full(button);
        for (look, expected) in LOOKS.into_iter().zip(expected) {
            f.bring_to(button, look);
            let what = format!("{look:?} of {given:?}");
            let material = materials[expected as usize];
            assert_eq!(f.material_of(button), Some(material), "{what}");
            assert_eq!(f.colors(button)[0], Some(color(expected)), "{what}");
        }
    }
}

#[test]
fn background_text_and_icon_fall_back_on_their_own() {
    use ButtonLook::*;
    let mut f = fixture();
    let button = f.button().label(f.label("A")).icon(f.icon("A"));
    let button = button
        .color_for(On, color(On))
        .color_for(Disabled, color(Disabled))
        .icon_color_for(On, color(OnHover));
    let button = f.full(button);
    // The text has the material's colour unless it is on.
    assert_eq!(f.colors(button), [None, None]);
    f.bring_to(button, OnHover);
    assert_eq!(f.material_of(button), Some(f.hover));
    assert_eq!(f.colors(button), [Some(color(On)), Some(color(OnHover))]);
    // The text's colour for disabled is better for the icon than its own for on.
    f.bring_to(button, OnDisabled);
    assert_eq!(f.material_of(button), Some(f.normal));
    assert_eq!(f.colors(button), [Some(color(Disabled)); 2]);
    f.bring_to(button, Normal);
    assert_eq!(f.colors(button), [None, None]);
    // All with the one material.
    let label = f.hud.get(button).unwrap().get_label().unwrap();
    let node = f.hud.scene().get_node(label.text_node().unwrap()).unwrap();
    assert_eq!(node.get_material(), Some(f.text));
}

#[test]
fn without_colors_an_apps_own_color_stays() {
    let mut f = fixture();
    let button = f.button().label(f.label("A"));
    let button = f.full(button);
    let label = f.hud.get(button).unwrap().get_label().unwrap();
    let node = label.text_node().unwrap();
    let node = f.hud.scene_mut().get_node_mut(node).unwrap();
    node.uniforms_mut().set("color", color(ButtonLook::On));
    for look in LOOKS {
        f.bring_to(button, look);
        f.hud.get_mut(button);
        f.hud.update().unwrap();
        assert_eq!(f.colors(button)[0], Some(color(ButtonLook::On)));
    }
}

#[test]
fn a_background_only_for_some_looks_goes_with_them() {
    let mut f = fixture();
    let button = Button::new()
        .hover_material(f.hover)
        .material_for(ButtonLook::On, f.pressed);
    let button = f.full(button);
    let shown = |f: &Fixture| {
        let node = f.hud.get(button).unwrap().background_node().unwrap();
        f.hud.scene().get_node(node).unwrap().is_visible()
    };
    assert!(!shown(&f));
    f.bring_to(button, ButtonLook::Hover);
    assert!(shown(&f) && f.material_of(button) == Some(f.hover));
    f.bring_to(button, ButtonLook::On);
    assert!(shown(&f) && f.material_of(button) == Some(f.pressed));
    f.bring_to(button, ButtonLook::Normal);
    assert!(!shown(&f));
}

#[test]
fn a_disabled_button_takes_the_press_and_is_not_clicked() {
    let mut f = fixture();
    let (front, back, _) = f.pile(f.button().enabled(false), f.button());
    f.hud.mouse_move(50.0, 50.0).unwrap();
    assert!(f.click(50.0, 50.0));
    assert!(f.clicked().is_empty());
    let back = f.hud.get(back).unwrap();
    assert!(!back.is_pressed());
    assert_eq!(f.look(front), ButtonLook::Disabled);
    assert!(!f.hud.get(front).unwrap().is_pressed());
    assert_eq!(f.material_of(front), Some(f.normal));
    // Enabled again, it is clicked; still not what is behind.
    f.hud.set_button_enabled(front, true).unwrap();
    f.click(50.0, 50.0);
    assert_eq!(f.clicked(), [front.untyped()]);
}

#[test]
fn disabling_a_pressed_button_ends_the_press_without_a_click() {
    for enabled_again in [false, true] {
        let mut f = fixture();
        let (front, _, _) = f.pile(f.button(), f.button());
        f.hud.mouse_down(50.0, 50.0).unwrap();
        assert_eq!(f.look(front), ButtonLook::Pressed);
        f.hud.set_button_enabled(front, false).unwrap();
        assert_eq!(f.look(front), ButtonLook::Disabled);
        assert!(!f.hud.get(front).unwrap().is_pressed());
        if enabled_again {
            f.hud.set_button_enabled(front, true).unwrap();
            // Under the pointer, but the press is over.
            assert_eq!(f.look(front), ButtonLook::Hover);
        }
        // The release is still the hud's, not the app's.
        f.hud.mouse_move(51.0, 50.0).unwrap();
        assert!(f.hud.has_capture());
        assert!(f.hud.mouse_up(51.0, 50.0).unwrap());
        assert!(f.clicked().is_empty());
        // The next one counts.
        f.hud.set_button_enabled(front, true).unwrap();
        f.click(50.0, 50.0);
        assert_eq!(f.clicked(), [front.untyped()]);
    }
    // The same through `get_mut`, which shows it after the next layout.
    let mut f = fixture();
    let (front, _, _) = f.pile(f.button(), f.button());
    f.hud.mouse_down(50.0, 50.0).unwrap();
    f.hud.get_mut(front).unwrap().set_enabled(false);
    f.hud.update().unwrap();
    assert_eq!(f.material_of(front), Some(f.normal));
    f.hud.mouse_up(50.0, 50.0).unwrap();
    assert!(f.clicked().is_empty());
}

#[test]
fn a_press_begun_while_disabled_is_no_click() {
    let mut f = fixture();
    let (front, _, _) = f.pile(f.button().enabled(false), f.button());
    f.hud.mouse_down(50.0, 50.0).unwrap();
    f.hud.set_button_enabled(front, true).unwrap();
    f.hud.mouse_up(50.0, 50.0).unwrap();
    assert!(f.clicked().is_empty());
}

#[test]
fn a_button_enabled_under_a_still_pointer_lights_up_at_once() {
    let mut f = fixture();
    let (front, _, layouts) = f.pile(f.button().enabled(false), f.button());
    f.hud.mouse_move(50.0, 50.0).unwrap();
    assert_eq!(f.material_of(front), Some(f.normal));
    f.hud.set_button_enabled(front, true).unwrap();
    assert_eq!(f.material_of(front), Some(f.hover));
    f.hud.set_button_enabled(front, false).unwrap();
    assert_eq!(f.material_of(front), Some(f.normal));
    // The pointer went away meanwhile.
    f.hud.mouse_move(500.0, 500.0).unwrap();
    f.hud.set_button_enabled(front, true).unwrap();
    assert_eq!(f.material_of(front), Some(f.normal));
    assert_eq!(layouts.load(Ordering::Relaxed), 1);
}

#[test]
fn a_click_does_not_switch_a_button() {
    let mut f = fixture();
    let (front, _, _) = f.pile(f.button(), f.button());
    for on in [false, true] {
        f.hud.set_button_on(front, on).unwrap();
        f.click(50.0, 50.0);
        assert_eq!(f.clicked(), [front.untyped()]);
        assert_eq!(f.hud.get(front).unwrap().is_on(), on);
    }
}

#[test]
fn states_need_no_layout_and_the_same_again_does_nothing() {
    let mut f = fixture();
    let button = f.button().label(f.label("A")).icon(f.icon("A"));
    let button = button.color_for(ButtonLook::On, color(ButtonLook::On));
    let (front, _, layouts) = f.pile(button, f.button());
    let meshes = f.hud.scene().meshes.iter().count();
    let layouts = || layouts.load(Ordering::Relaxed);
    assert_eq!(layouts(), 1);
    for frame in 0..100 {
        let on = frame % 10 == 0;
        f.hud.set_button_on(front, on).unwrap();
        f.hud.set_button_enabled(front, frame % 7 != 0).unwrap();
        f.hud.set_button_text(front, "A");
        f.hud.set_button_icon(front, "A");
        f.hud.update().unwrap();
        assert_eq!(f.colors(front)[0].is_some(), on);
    }
    assert_eq!(layouts(), 1);
    assert_eq!(f.hud.scene().meshes.iter().count(), meshes);
    f.hud.set_button_text(front, "AA");
    f.hud.update().unwrap();
    assert_eq!(layouts(), 2);
    assert_eq!(f.hud.get(front).unwrap().get_label().unwrap().text(), "AA");
    f.hud.set_button_icon(front, "");
    f.hud.update().unwrap();
    assert_eq!(layouts(), 3);
    // Nothing to set it on.
    let (_, plain, _) = f.pile(f.button(), f.button());
    f.hud.set_button_text(plain, "A");
    f.hud.remove(plain).unwrap();
    f.hud.set_button_on(plain, true).unwrap();
}

#[test]
fn states_set_before_the_first_layout_are_shown() {
    let mut f = fixture();
    let button = f.button().label(f.label("A"));
    let button = button
        .material_for(ButtonLook::OnDisabled, f.pressed)
        .color_for(ButtonLook::OnDisabled, color(ButtonLook::OnDisabled));
    let button = f.hud.add(button.on(true)).unwrap();
    f.hud.set_button_enabled(button, false).unwrap();
    f.hud.set_root(Some(button.into()));
    f.hud.update().unwrap();
    assert_eq!(f.material_of(button), Some(f.pressed));
    let expected = Some(color(ButtonLook::OnDisabled));
    assert_eq!(f.colors(button)[0], expected);
}

#[test]
fn contents_are_placed_left_in_the_middle_and_right() {
    // The button is 800 × 600, its room from 10 to 790. Left edges of the contents, which are
    // `width` wide.
    for (align, left) in [
        (Align::Start, (|_| 10.0) as fn(f32) -> f32),
        (Align::Center, |width| (800.0 - width) / 2.0),
        (Align::Fill, |width| (800.0 - width) / 2.0),
        (Align::End, |width| 790.0 - width),
    ] {
        let mut f = fixture();
        let plain = |f: &Fixture| f.button().padding(10.0, 5.0).gap(6.0).content_align(align);
        let (text, icon) = (|f: &Fixture| f.label("AAA"), |f: &Fixture| f.icon("A"));
        // The text alone, 24 × 16.
        let button = f.full(plain(&f).label(text(&f)));
        let x = left(24.0);
        assert_eq!(f.text_at(button), [x, 292.0, x + 24.0, 308.0], "{align:?}");
        // The icon alone, 16 × 32.
        let button = f.full(plain(&f).icon(icon(&f)));
        let x = left(16.0);
        assert_eq!(f.icon_at(button), [x, 284.0, x + 16.0, 316.0], "{align:?}");
        // Both: 16 + 6 + 24.
        let button = f.full(plain(&f).label(text(&f)).icon(icon(&f)));
        let x = left(46.0);
        assert_eq!(f.icon_at(button), [x, 284.0, x + 16.0, 316.0], "{align:?}");
        let text_x = x + 22.0;
        let expected = [text_x, 292.0, text_x + 24.0, 308.0];
        assert_eq!(f.text_at(button), expected, "{align:?}");
        // The icon above: 32 + 6 + 16 high.
        let button = f.full(plain(&f).label(text(&f)).icon(icon(&f)).icon_above());
        let x = left(16.0);
        assert_eq!(f.icon_at(button), [x, 273.0, x + 16.0, 305.0], "{align:?}");
        let x = left(24.0);
        assert_eq!(f.text_at(button), [x, 311.0, x + 24.0, 327.0], "{align:?}");
        // An icon without a text is none: no gap for it.
        for above in [false, true] {
            let mut button = plain(&f).label(text(&f)).icon(f.icon(""));
            if above {
                button = button.icon_above();
            }
            let button = f.full(button);
            let x = left(24.0);
            assert_eq!(f.text_at(button), [x, 292.0, x + 24.0, 308.0], "{align:?}");
        }
    }
}

#[test]
fn rows_with_and_without_icons_have_their_texts_at_one_place() {
    let mut f = fixture();
    let row = |f: &Fixture| {
        let row = f.button().label(f.label("AA")).content_align(Align::Start);
        row.padding(10.0, 0.0).gap(6.0).icon_width(30.0)
    };
    let rows = [
        row(&f),
        row(&f).icon(f.icon("")),
        row(&f).icon(f.icon("A")),
        // 8 wide.
        row(&f).icon(f.label("A")),
    ];
    let rows = rows.map(|row| f.full(row));
    for row in rows {
        assert_eq!(f.text_at(row)[0], 46.0);
    }
    // In the middle of the 30.
    assert_eq!(f.icon_at(rows[2])[0], 17.0);
    assert_eq!(f.icon_at(rows[3])[0], 21.0);
    // A wider icon moves its text rather than covering it.
    let wide = row(&f).icon(f.icon("AAA"));
    let wide = f.full(wide);
    assert_eq!(f.icon_at(wide)[0], 10.0);
    assert_eq!(f.text_at(wide)[0], 10.0 + 48.0 + 6.0);
}

#[test]
fn the_preferred_size_is_that_of_the_contents() {
    let mut f = fixture();
    let text = |f: &Fixture| Button::new().label(f.label("AAA"));
    let both = |f: &Fixture| text(f).icon(f.icon("A")).gap(6.0).padding(10.0, 5.0);
    let cases = [
        (text(&f), (24.0, 16.0)),
        (text(&f).padding(10.0, 5.0), (44.0, 26.0)),
        (Button::new().icon(f.icon("A")).gap(6.0), (16.0, 32.0)),
        (both(&f), (66.0, 42.0)),
        (both(&f).icon_above(), (44.0, 64.0)),
        (both(&f).icon_width(30.0), (80.0, 42.0)),
        // A size that was set, for each direction on its own.
        (both(&f).with_size(5.0, 7.0), (5.0, 7.0)),
        (both(&f).with_width(0.0), (0.0, 42.0)),
        (both(&f).with_height(100.0), (66.0, 100.0)),
        // Without contents it is as before.
        (Button::new().padding(10.0, 5.0), (16.0, 16.0)),
    ];
    for (i, (button, size)) in cases.into_iter().enumerate() {
        assert_eq!(f.preferred_size(button), size, "case {i}");
    }
}

#[test]
fn buttons_in_a_stack_fit_their_texts_also_new_ones() {
    let mut f = fixture();
    let button = |f: &Fixture, text: &str| f.button().label(f.label(text)).padding(10.0, 5.0);
    let first = f.hud.add(button(&f, "A")).unwrap();
    let second = f.hud.add(button(&f, "AA")).unwrap();
    let row = Stack::row().gap(4.0).with(first).with(second);
    let row = f.hud.add(row).unwrap();
    f.hud.set_root(Some(row.into()));
    f.hud.update().unwrap();
    assert_eq!((f.rect(first).left, f.rect(first).right), (0.0, 28.0));
    assert_eq!((f.rect(second).left, f.rect(second).right), (32.0, 68.0));
    for (text, width) in [("AAAAA", 60.0), ("A", 28.0)] {
        f.hud.set_button_text(first, text);
        f.hud.update().unwrap();
        assert_eq!(f.rect(first).right, width);
        assert_eq!(f.rect(second).left, width + 4.0);
        // It fits, so nothing is cut and the texts can be drawn together.
        let label = f.hud.get(first).unwrap().get_label();
        assert_eq!(f.clip_of(label), None);
    }
}

#[test]
fn contents_that_do_not_fit_are_cut_at_the_padding() {
    for align in [Align::Start, Align::Center, Align::End] {
        let mut f = fixture();
        let button = f.button().label(f.label(&"A".repeat(10))).icon(f.icon("A"));
        let button = button.padding(10.0, 0.0).content_align(align);
        // Room for 60; the contents take 16 + 80.
        let button = button.with_size(80.0, 40.0);
        let button = f.full(button.with_align(Align::Start, Align::Start));
        assert_eq!(f.icon_at(button)[0], 10.0, "{align:?}");
        assert_eq!(f.text_at(button)[0], 26.0, "{align:?}");
        let shown = f.hud.get(button).unwrap();
        assert_eq!(f.clip_of(shown.get_icon()), None);
        // In the text's own units, Y up from its top, which is 12 below the button's.
        let clip = ClipRect::new(Vec2::new(-16.0, -28.0), Vec2::new(44.0, 12.0));
        assert_eq!(f.clip_of(shown.get_label()), Some(clip), "{align:?}");
        // A short one isn't cut any more.
        f.hud.set_button_text(button, "A");
        f.hud.update().unwrap();
        let label = f.hud.get(button).unwrap().get_label();
        assert_eq!(f.clip_of(label), None);
    }
}

#[test]
fn a_finger_scrolls_from_a_disabled_button() {
    let mut f = fixture();
    f.hud.set_pointer_kind(PointerKind::Touch);
    let button = f.button().with_size(100.0, 1000.0).enabled(false);
    let button = f.hud.add(button).unwrap();
    let area = f.hud.add(ScrollArea::vertical(button)).unwrap();
    f.hud.set_root(Some(area.into()));
    f.hud.update().unwrap();
    assert!(f.hud.mouse_down(50.0, 300.0).unwrap());
    f.hud.mouse_move(50.0, 200.0).unwrap();
    f.hud.update().unwrap();
    let position = f.hud.get(area).unwrap().scroll().position();
    assert!(position.1 > 80.0, "{position:?}");
    f.hud.mouse_up(50.0, 200.0).unwrap();
    assert!(f.clicked().is_empty());
}

#[test]
fn a_press_cancelled_by_a_right_click_leaves_the_states_right() {
    // What the engine sends when a finger held still is lifted.
    for (on, enabled, look) in [
        (false, true, ButtonLook::Normal),
        (true, true, ButtonLook::On),
        (true, false, ButtonLook::OnDisabled),
    ] {
        let mut f = fixture();
        let button = f.button().on(on).enabled(enabled);
        let (front, _, _) = f.pile(button, f.button());
        f.hud.mouse_move(50.0, 50.0).unwrap();
        f.hud.mouse_down(50.0, 50.0).unwrap();
        f.hud.mouse_cancel().unwrap();
        assert!(!f.hud.get(front).unwrap().is_pressed());
        f.hud.mouse_left().unwrap();
        // The right click, which an app may answer by changing the button.
        f.hud.mouse_move(50.0, 50.0).unwrap();
        f.hud.set_button_on(front, !on).unwrap();
        f.hud.set_button_on(front, on).unwrap();
        f.hud.mouse_left().unwrap();
        assert_eq!(f.look(front), look);
        assert!(f.clicked().is_empty());
        let material = f.material_of(front);
        assert_eq!(material, Some(f.normal));
    }
}

#[test]
fn icons_are_drawn_before_texts() {
    let mut f = fixture();
    let button = f.button().label(f.label("A")).icon(f.icon("A"));
    let button = f.full(button);
    let button = f.hud.get(button).unwrap();
    let z = |label: Option<&Label>| {
        let node = label.unwrap().text_node().unwrap();
        f.hud.scene().get_node(node).unwrap().get_transform().w.z
    };
    let (icon, text) = (z(button.get_icon()), z(button.get_label()));
    assert!(0.0 < icon && icon < text);
}
