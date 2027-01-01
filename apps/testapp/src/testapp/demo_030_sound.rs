use std::time::Instant;

use anyhow::{anyhow, Result};
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use feather::assetsprovider::AssetsProvider;
use feather::math::Vec4;
use feather::scene::Scene;
use feather::text::{create_text_material, TextBuilder};
use feather_audio::{Audio, AudioSettings, LowPass, Param, PlayOptions, Sound, TimeStretch, Voice};
use feather_ui::widget::quad_transform;
use feather_ui::{
    Align, Button, ButtonLook, EventContext, Hud, Label, LayoutContext, Rect, UiEvent, Widget,
    WidgetBase, WidgetId,
};

use super::testapp::Demo;

/// The UI is laid out as if the window were this many pixels high, like the app's HUD.
const UI_HEIGHT: f32 = 768.0;
/// Room left free for the app's HUD's buttons on the sides.
const SIDE_ROOM: f32 = 84.0;
const MARGIN: f32 = 16.0;
const GAP: f32 = 10.0;
const WAVEFORM_HEIGHT: f32 = 180.0;
const BUTTON_HEIGHT: f32 = 64.0;
const TEXT_HEIGHT: f32 = 22.0;
/// The bars the waveform is drawn with.
const BARS: usize = 240;
const CURSOR_WIDTH: f32 = 3.0;

/// The short sounds: their files (`demo_030_<name>.wav`) and where they are heard, from -1
/// (left) to 1 (right).
const SOUNDS: [(&str, f32); 4] = [
    ("string", -0.6),
    ("bell", 0.6),
    ("drum", 0.0),
    ("shaker", 0.3),
];
const SPEED: (f32, f32) = (0.2, 1.0);
const SPEED_STEP: f32 = 0.1;
/// Where the low pass cuts when it is on, in Hz.
const CUTOFF: f32 = 700.0;
/// How often the mixer's numbers are updated, in seconds.
const STATS_PERIOD: f32 = 0.5;

/// What the demo's buttons do, in the order they are laid out: `COLUMNS` to a row.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    Sound(usize),
    Slower,
    Faster,
    LowPass,
    Pause,
}

const COLUMNS: usize = 4;
const BUTTONS: [(Action, &str); 8] = [
    (Action::Sound(0), "1 String"),
    (Action::Sound(1), "2 Bell"),
    (Action::Sound(2), "3 Drum"),
    (Action::Sound(3), "4 Shaker"),
    (Action::Slower, "- Slower"),
    (Action::Faster, "+ Faster"),
    (Action::LowPass, "L Low pass"),
    (Action::Pause, "Space Pause"),
];

/// Demo 30: sound (`feather_audio`).
///
/// A guitar phrase plays over and over, through two effects: `TimeStretch`, which slows it
/// down without changing its pitch, and `LowPass`. The line over its waveform is where
/// `Voice::position_at` says it is at the frame's moment (`FeatherApp::on_frame_moment`), so it
/// moves evenly: what is seen there should be what is heard. A click on the
/// waveform goes there. The first row of buttons plays short sounds, over the phrase and over
/// each other. Below are the mixer's numbers (`Audio::stats`).
///
/// The sounds are made by `tools/make_sounds.py`.
pub struct SoundDemo {
    hud: Hud,
    waveform: WidgetId<Waveform>,
    buttons: Vec<(WidgetId<Button>, Action)>,
    stats: WidgetId<Label>,
    stats_shown: f32,
    caption: String,

    audio: Audio,
    sounds: Vec<Sound>,
    phrase: Voice,
    speed: Param,
    cutoff: Param,
    /// The moment the frame is drawn for; `None` before the first (and in tests).
    moment: Option<Instant>,
}

impl SoundDemo {
    pub fn new(assets: &dyn AssetsProvider) -> Result<Self> {
        let load = |name: &str| -> Result<Sound> {
            let file = format!("demo_030_{name}.wav");
            Sound::decode(&assets.get_asset(&file)?).map_err(|e| anyhow!("{file}: {e}"))
        };
        let sounds = SOUNDS
            .iter()
            .map(|(name, _)| load(name))
            .collect::<Result<Vec<_>>>()?;
        let phrase = load("phrase")?;

        let mut scene = Scene::load(assets, "demo_030_sound_scene.json")?;
        let find = |what: &str, handle: Option<usize>| {
            handle.ok_or_else(|| anyhow!("the scene has no {what}"))
        };
        let font = find("atlas `Font`", scene.find_atlas("Font"))?;
        let text_shader = find("shader `Text`", scene.find_shader("Text"))?;
        let material = |name: &str| find(&format!("material `{name}`"), scene.find_material(name));
        let waveform = Waveform::new(
            &phrase,
            material("Waveform")?,
            material("Wave")?,
            material("Cursor")?,
        );
        let button = material("Button")?;
        let hover = material("Button hover")?;
        let pressed = material("Button pressed")?;
        let text = create_text_material(&mut scene, Some("Text".into()), text_shader, font)?;
        scene
            .get_material_mut(text)
            .unwrap()
            .uniforms_mut()
            .set("color", Vec4::new(0.82, 0.86, 0.95, 1.0));

        let mut hud = Hud::new(scene)?;
        let builder = TextBuilder::new(font).height(TEXT_HEIGHT);
        let waveform = hud.add(waveform)?;
        let mut buttons = Vec::new();
        for (action, label) in BUTTONS {
            let button = Button::new()
                .material(button)
                .hover_material(hover)
                .pressed_material(pressed)
                .color_for(ButtonLook::On, Vec4::new(1.0, 0.62, 0.16, 1.0))
                .color_for(ButtonLook::Disabled, Vec4::new(0.2, 0.22, 0.29, 1.0))
                .label(Label::new(builder.clone(), text, label));
            buttons.push((hud.add(button)?, action));
        }
        let stats = Label::new(builder, text, "").with_align(Align::Start, Align::Start);
        let stats = hud.add(stats)?;
        let root = hud.add(Page {
            base: WidgetBase::new(),
            waveform: waveform.untyped(),
            buttons: buttons.iter().map(|(id, _)| id.untyped()).collect(),
            stats: stats.untyped(),
        })?;
        hud.set_root(Some(root.into()));
        hud.set_window_size(1024, 768);

        // Tests run without sound.
        let audio = if cfg!(test) {
            Audio::silent(AudioSettings::default())
        } else {
            Audio::new(AudioSettings::default())
        };
        let speed = Param::new(1.0);
        let cutoff = Param::new(f32::INFINITY);
        let options = PlayOptions {
            region: Some(phrase.whole()),
            volume: 0.7,
            effects: vec![
                Box::new(TimeStretch::new(speed.clone())),
                Box::new(LowPass::new(cutoff.clone())),
            ],
            ..Default::default()
        };
        let phrase = audio.play(&phrase, options)?;
        let mut demo = Self {
            hud,
            waveform,
            buttons,
            stats,
            stats_shown: f32::NEG_INFINITY,
            caption: String::new(),
            audio,
            sounds,
            phrase,
            speed,
            cutoff,
            moment: None,
        };
        demo.update_caption();
        demo.hud.update()?;
        Ok(demo)
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Sound(index) => {
                let options = PlayOptions {
                    pan: SOUNDS[index].1,
                    ..Default::default()
                };
                // The voice isn't needed: it plays to its end.
                if let Err(e) = self.audio.play(&self.sounds[index], options) {
                    log::warn!("{e}");
                }
            }
            Action::Slower => self.change_speed(-SPEED_STEP),
            Action::Faster => self.change_speed(SPEED_STEP),
            Action::LowPass => self.cutoff.set(if self.low_pass() {
                f32::INFINITY
            } else {
                CUTOFF
            }),
            Action::Pause => {
                if self.phrase.is_paused() {
                    self.phrase.resume();
                } else {
                    self.phrase.pause();
                }
            }
        }
        self.update_caption();
    }

    fn change_speed(&mut self, by: f32) {
        // Whole tenths, however often it changes.
        let speed = ((self.speed.get() + by) * 10.0).round() / 10.0;
        self.speed.set(speed.clamp(SPEED.0, SPEED.1));
    }

    fn low_pass(&self) -> bool {
        self.cutoff.get().is_finite()
    }

    /// Whether the switches are on, and which way the speed can still go.
    fn show_states(&mut self) -> Result<()> {
        let speed = self.speed.get();
        for &(button, action) in &self.buttons {
            let (on, enabled) = match action {
                Action::Sound(_) => (false, true),
                Action::Slower => (false, speed > SPEED.0),
                Action::Faster => (false, speed < SPEED.1),
                Action::LowPass => (self.low_pass(), true),
                Action::Pause => (self.phrase.is_paused(), true),
            };
            self.hud.set_button_on(button, on)?;
            self.hud.set_button_enabled(button, enabled)?;
        }
        Ok(())
    }

    fn update_caption(&mut self) {
        self.caption = format!(
            "speed {:.0} %, low pass {}{}",
            self.speed.get() * 100.0,
            if self.low_pass() { "on" } else { "off" },
            if self.phrase.is_paused() {
                ", paused"
            } else {
                ""
            },
        );
    }

    /// Does what the buttons and the waveform were clicked for.
    fn handle_events(&mut self) {
        for event in self.hud.take_events() {
            match event {
                UiEvent::Clicked { widget } => {
                    let button = self.buttons.iter().find(|(id, _)| *id == widget);
                    if let Some(&(_, action)) = button {
                        self.act(action);
                    }
                }
                UiEvent::ValueChanged { value, .. } => self.phrase.seek(value),
                UiEvent::Scrolled { .. } => {}
            }
        }
    }

    #[cfg(test)]
    pub fn parts(&mut self) -> (&mut Audio, &Voice, &Param) {
        (&mut self.audio, &self.phrase, &self.speed)
    }
}

impl Demo for SoundDemo {
    fn scene(&mut self) -> &mut Scene {
        self.hud.scene_mut()
    }

    fn on_frame_moment(&mut self, moment: Instant) {
        self.moment = Some(moment);
    }

    fn update(&mut self, time: f32) -> Result<()> {
        self.audio.update();
        if time - self.stats_shown >= STATS_PERIOD {
            self.stats_shown = time;
            let stats = self.audio.stats();
            let text = if stats.output {
                format!(
                    "voices: {}, clipped samples: {}, longest mix: {:.2} ms ({:.0} % of its time), underruns: {}",
                    stats.voices,
                    stats.clipped,
                    stats.longest_mix * 1000.0,
                    stats.load * 100.0,
                    stats.underruns
                )
            } else {
                format!("voices: {}, no sound output", stats.voices)
            };
            self.hud.get_mut(self.stats).unwrap().set_text(text);
        }
        self.show_states()?;
        self.hud.update()?;
        // Moved by itself: laying everything out every frame isn't needed.
        let waveform = self.hud.get(self.waveform).unwrap();
        let position = match self.moment {
            Some(moment) => self.phrase.position_at(moment),
            None => self.phrase.position(),
        };
        let cursor = waveform.cursor_at(position);
        if let Some((node, rect)) = cursor {
            let node = self.hud.scene_mut().get_node_mut(node).unwrap();
            node.set_transform(quad_transform(rect, 0.2));
        }
        Ok(())
    }

    fn caption(&self) -> Option<&str> {
        Some(&self.caption)
    }

    fn on_resized(&mut self, width: u32, height: u32) -> Result<()> {
        self.hud.set_window_size(width, height);
        if height > 0 {
            self.hud.set_scale(height as f32 / UI_HEIGHT);
        }
        self.hud.update()
    }

    fn on_mouse_moved(&mut self, x: f32, y: f32) -> Result<()> {
        self.hud.mouse_move(x, y)?;
        self.handle_events();
        Ok(())
    }

    fn on_mouse_left(&mut self) -> Result<()> {
        self.hud.mouse_left()
    }

    fn on_mouse_button(
        &mut self,
        button: MouseButton,
        pressed: bool,
        x: f32,
        y: f32,
    ) -> Result<()> {
        if button == MouseButton::Left {
            if pressed {
                self.hud.mouse_down(x, y)?;
            } else {
                self.hud.mouse_up(x, y)?;
            }
            self.handle_events();
        }
        Ok(())
    }

    fn on_mouse_cancelled(&mut self) -> Result<()> {
        self.hud.mouse_cancel()?;
        Ok(())
    }

    fn on_key_pressed(&mut self, key: KeyCode) -> Result<()> {
        let action = match key {
            KeyCode::Digit1 | KeyCode::Numpad1 => Action::Sound(0),
            KeyCode::Digit2 | KeyCode::Numpad2 => Action::Sound(1),
            KeyCode::Digit3 | KeyCode::Numpad3 => Action::Sound(2),
            KeyCode::Digit4 | KeyCode::Numpad4 => Action::Sound(3),
            KeyCode::Minus | KeyCode::NumpadSubtract => Action::Slower,
            KeyCode::Equal | KeyCode::NumpadAdd => Action::Faster,
            KeyCode::KeyL => Action::LowPass,
            KeyCode::Space => Action::Pause,
            _ => return Ok(()),
        };
        self.act(action);
        Ok(())
    }

    fn on_suspended(&mut self) -> Result<()> {
        self.audio.suspend();
        Ok(())
    }

    fn on_resumed(&mut self) -> Result<()> {
        self.audio.resume();
        Ok(())
    }
}

/// Lays the demo out: the waveform, the buttons in rows and the mixer's numbers, from the top
/// down.
struct Page {
    base: WidgetBase,
    waveform: WidgetId,
    buttons: Vec<WidgetId>,
    stats: WidgetId,
}

impl Widget for Page {
    fn base(&self) -> &WidgetBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut WidgetBase {
        &mut self.base
    }

    fn children(&self) -> Vec<WidgetId> {
        let mut children = vec![self.waveform, self.stats];
        children.extend(&self.buttons);
        children
    }

    fn arrange(&mut self, _cx: &mut LayoutContext) -> Result<Vec<(WidgetId, Rect)>> {
        let page = self.base.rect();
        let left = page.left + SIDE_ROOM;
        let width = (page.width() - 2.0 * SIDE_ROOM).max(1.0);
        let mut top = page.top + MARGIN;
        let mut row = |height: f32| {
            let rect = Rect::from_size(left, top, width, height);
            top += height + GAP;
            rect
        };
        let mut places = vec![(self.waveform, row(WAVEFORM_HEIGHT))];
        let column = (width + GAP) / COLUMNS as f32;
        for buttons in self.buttons.chunks(COLUMNS) {
            let rect = row(BUTTON_HEIGHT);
            for (i, &button) in buttons.iter().enumerate() {
                let left = rect.left + i as f32 * column;
                let place = Rect::from_size(left, rect.top, column - GAP, rect.height());
                places.push((button, place));
            }
        }
        places.push((self.stats, row(TEXT_HEIGHT)));
        Ok(places)
    }
}

/// A sound's waveform with a line where it is played. A click, or dragging over it, reports
/// the time there in seconds (`UiEvent::ValueChanged`).
struct Waveform {
    base: WidgetBase,
    /// The lowest and the highest sample under each bar.
    peaks: Vec<(f32, f32)>,
    duration: f64,
    background_material: usize,
    bar_material: usize,
    cursor_material: usize,
    /// The background, the bars, and the cursor.
    nodes: Vec<usize>,
}

impl Waveform {
    fn new(sound: &Sound, background: usize, bar: usize, cursor: usize) -> Self {
        let duration = sound.duration();
        let time = |bar: usize| bar as f64 / BARS as f64 * duration;
        Self {
            base: WidgetBase::new(),
            peaks: (0..BARS)
                .map(|i| sound.peaks(time(i)..time(i + 1)))
                .collect(),
            duration,
            background_material: background,
            bar_material: bar,
            cursor_material: cursor,
            nodes: Vec::new(),
        }
    }

    /// The cursor's node, once laid out, and its place at `time` seconds.
    fn cursor_at(&self, time: f64) -> Option<(usize, Rect)> {
        let rect = self.base.rect();
        let x = (time / self.duration).clamp(0.0, 1.0) as f32 * rect.width();
        let place = Rect::from_size(x - CURSOR_WIDTH / 2.0, 0.0, CURSOR_WIDTH, rect.height());
        Some((*self.nodes.last()?, place))
    }

    fn report(&self, x: f32, cx: &mut EventContext) {
        let rect = self.base.rect();
        let part = ((x - rect.left) / rect.width().max(1.0)).clamp(0.0, 1.0);
        cx.emit(UiEvent::ValueChanged {
            widget: cx.id(),
            value: part as f64 * self.duration,
        });
    }
}

impl Widget for Waveform {
    fn base(&self) -> &WidgetBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut WidgetBase {
        &mut self.base
    }

    fn arrange(&mut self, cx: &mut LayoutContext) -> Result<Vec<(WidgetId, Rect)>> {
        if self.nodes.is_empty() {
            self.nodes
                .push(cx.create_quad(Some(self.background_material))?);
            for _ in 0..BARS {
                self.nodes.push(cx.create_quad(Some(self.bar_material))?);
            }
            self.nodes.push(cx.create_quad(Some(self.cursor_material))?);
        }
        let (width, height) = (self.base.rect().width(), self.base.rect().height());
        let background = Rect::from_size(0.0, 0.0, width, height);
        cx.set_transform(self.nodes[0], quad_transform(background, 0.0))?;
        let bar = width / BARS as f32;
        for (i, (low, high)) in self.peaks.iter().enumerate() {
            let y = |sample: f32| height * (0.5 - 0.5 * sample);
            let left = i as f32 * bar;
            let rect = Rect::new(left, y(*high) - 0.5, left + bar * 0.7, y(*low) + 0.5);
            cx.set_transform(self.nodes[i + 1], quad_transform(rect, 0.1))?;
        }
        Ok(Vec::new())
    }

    fn mouse_down(&mut self, x: f32, _y: f32, cx: &mut EventContext) -> Result<bool> {
        self.report(x, cx);
        Ok(true)
    }

    fn mouse_drag(&mut self, x: f32, _y: f32, cx: &mut EventContext) -> Result<()> {
        self.report(x, cx);
        Ok(())
    }
}
