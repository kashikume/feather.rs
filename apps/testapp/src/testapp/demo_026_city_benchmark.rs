//! Demo 26: the city benchmark. Demo 15's city with a load to choose, engine features to
//! switch, extra scene parts that load other paths of the engine, and a repeatable run that
//! measures each camera and writes a report. See `doc/archive/done-city-benchmark-plan.md`.
//!
//! Keys: `L` next load level, `S` next shadow setting, `C` culling, `X` extras, `I` the
//! vehicles' interiors, `W` the rooms behind the buildings' windows, `M` MSAA (from the next
//! start), `B` start or stop a run. During a run only `B` works: a setting changed then would
//! spoil the run or, creating the demo again, drop it. On a touch screen a long press opens a menu with the same;
//! a tap switches cameras, as in demo 15.
//!
//! A fifth camera, `Free`, after `Above` (or `F`, and `F` again back), is flown by the user
//! (`free_camera.rs`): while it is active `W` `A` `S` `D` `Q` `E` move it (the settings are then
//! in the menu), dragging turns it, the wheel or a pinch flies it forward and back. The runs
//! don't use it.

mod bench;
mod extras;
mod free_camera;
mod overlay;

use std::collections::VecDeque;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use feather::featherapp::{FramePacing, FrameStats, Zoom, ZoomPhase};
use feather::scene::Scene;

use super::demo_015_city::{CityAssetsDemo, CityOptions, View, PITCH, SHADOW_MAP_SIZE};
use super::random::Random;
use super::testapp::{Demo, DemoAction, DemoContext};
use bench::{LoadTimes, Phase, Report, Run, Sample, ViewResult};
use extras::Extras;
use free_camera::FreeCamera;
use overlay::{MenuItem, Overlay};

/// The seed of the city's random placement: every run builds the same city.
const SEED: u32 = 2024;
/// A press held this long without moving opens the menu.
const LONG_PRESS: f32 = 0.6;
/// How far a press may move and still be a tap or a long press, as a part of the window's
/// shorter side.
const TAP_SLOP: f32 = 0.04;
/// The longest step of the demo's clock outside runs (e.g. after the app was in the
/// background).
const MAX_STEP: f32 = 0.5;
/// MSAA samples the `M` key switches between.
const MSAA_CHOICES: [u32; 2] = [1, 4];

/// How much the city holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Light,
    /// Demo 15's city.
    #[default]
    Medium,
    Heavy,
    Extreme,
}

impl Level {
    const ALL: [Level; 4] = [Level::Light, Level::Medium, Level::Heavy, Level::Extreme];

    fn name(self) -> &'static str {
        match self {
            Level::Light => "Light",
            Level::Medium => "Medium",
            Level::Heavy => "Heavy",
            Level::Extreme => "Extreme",
        }
    }

    fn next(self) -> Level {
        Level::ALL[(self as usize + 1) % Level::ALL.len()]
    }

    /// The city of this level, with what the settings say: its extras, the vehicles' interiors,
    /// the buildings' rooms and the levels of detail.
    fn city(self, settings: &Settings) -> CityOptions {
        let (tiles, cars_per_tile_lane, people_per_block) = match self {
            Level::Light => (1, 3.0, 2),
            Level::Medium => (1, 6.0, 5),
            Level::Heavy => (2, 12.0, 12),
            Level::Extreme => (3, 14.0, 20),
        };
        CityOptions {
            tiles,
            cars_per_tile_lane,
            people_per_block,
            recreate_cars: settings.extras,
            interiors: settings.interiors,
            rooms: settings.rooms,
            behaviours: settings.extras,
            lods: settings.lods,
            free_camera: true,
        }
    }
}

/// The shadow map's size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shadows {
    Off,
    #[serde(rename = "1024")]
    Map1024,
    #[serde(rename = "2048")]
    Map2048,
    /// Demo 15's.
    #[default]
    #[serde(rename = "4096")]
    Map4096,
}

impl Shadows {
    const ALL: [Shadows; 4] = [
        Shadows::Off,
        Shadows::Map1024,
        Shadows::Map2048,
        Shadows::Map4096,
    ];

    fn map_size(self) -> Option<u32> {
        match self {
            Shadows::Off => None,
            Shadows::Map1024 => Some(1024),
            Shadows::Map2048 => Some(2048),
            Shadows::Map4096 => Some(SHADOW_MAP_SIZE),
        }
    }

    fn next(self) -> Shadows {
        Shadows::ALL[(self as usize + 1) % Shadows::ALL.len()]
    }

    fn name(self) -> String {
        match self.map_size() {
            Some(size) => format!("shadows {size}"),
            None => "no shadows".to_string(),
        }
    }
}

/// What the demo keeps between runs of the app (`Demo::settings`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub level: Level,
    pub shadows: Shadows,
    pub culling: bool,
    pub extras: bool,
    /// Vehicles with see-through windows, an interior, drivers and passengers.
    pub interiors: bool,
    /// Rooms behind the buildings' windows, and a few shops along the Street camera's routes.
    pub rooms: bool,
    /// Simpler people far away, and none farther still (levels of detail).
    pub lods: bool,
    /// Start a run as soon as the demo is created again (`B` recreates the demo, so that every
    /// run starts from the same state). Not kept past that.
    pub start_run: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            level: Level::Medium,
            shadows: Shadows::Map4096,
            culling: true,
            extras: true,
            interiors: true,
            rooms: true,
            lods: true,
            start_run: false,
        }
    }
}

impl Settings {
    /// From the stored JSON; the defaults when there is none or it doesn't fit.
    fn from_json(json: Option<&serde_json::Value>) -> Self {
        match json.map(|json| serde_json::from_value::<Settings>(json.clone())) {
            Some(Ok(settings)) => settings,
            Some(Err(e)) => {
                log::warn!("Ignoring the benchmark's stored settings: {e}");
                Self::default()
            }
            None => Self::default(),
        }
    }
}

/// A press of the left button or a finger, while down.
struct Press {
    x: f32,
    y: f32,
    /// The demo's wall clock (`Demo::update`'s time) when it went down.
    time: f32,
}

pub struct CityBenchmarkDemo {
    city: CityAssetsDemo,
    extras: Option<Extras>,
    overlay: Overlay,
    settings: Settings,
    /// MSAA samples in use, and for the next start.
    msaa: u32,
    next_msaa: u32,
    /// Whether the engine draws nodes of instanced shaders together (`FeatherApp::instancing`);
    /// N switches it, for comparing the picture and the timings.
    instancing: bool,
    /// The demo's clock: seconds of animation, advanced by the wall clock (at most `MAX_STEP`
    /// a frame) outside runs, by `bench::STEP` a frame during one.
    clock: f32,
    /// The last `update`'s wall time.
    last_time: Option<f32>,
    run: Option<Run>,
    /// What the last run measured (summary lines), to show.
    results: Vec<String>,
    /// The demo's creation start, until its first frame is done (the second update).
    created: Option<Instant>,
    updates: u32,
    load: LoadTimes,
    /// When the last update started, and what the frame it started will measure.
    frame_start: Option<Instant>,
    pending: Option<(Option<usize>, Sample)>,
    /// Frame times kept for the graph and the status (seconds).
    recent: VecDeque<f32>,
    window: (u32, u32),
    press: Option<Press>,
    /// The free camera, while it is the active one, the camera before it (for `F`), and where
    /// a drag turning it was last.
    free: Option<FreeCamera>,
    before_free: View,
    drag: Option<(f32, f32)>,
    actions: Vec<DemoAction>,
    /// The demo scene's node count, from the last frame's stats.
    nodes: usize,
}

impl CityBenchmarkDemo {
    /// The people standing (the extras'), none without the extras.
    fn standing_count(&self) -> usize {
        self.extras.as_ref().map_or(0, Extras::standing_count)
    }

    pub fn new(context: &DemoContext) -> Result<Self> {
        let created = Instant::now();
        let mut settings = Settings::from_json(context.settings);
        let start_run = std::mem::take(&mut settings.start_run);

        let mut random = Random::from_seed(SEED);
        let (mut city, scene_seconds) = CityAssetsDemo::with_options_timed(
            context.assets,
            &mut random,
            settings.level.city(&settings),
        )?;
        let extras = if settings.extras {
            let blocks = city.blocks();
            let city_node = city.city_node();
            Some(Extras::build(
                city.scene(),
                context.assets,
                blocks,
                city_node,
                &mut random,
            )?)
        } else {
            None
        };
        city.set_shadow_map_size(settings.shadows.map_size());
        if !settings.culling {
            city.set_culled(false);
        }
        let overlay = Overlay::new(context.assets)?;
        let total = created.elapsed().as_secs_f32();
        let mut demo = Self {
            city,
            extras,
            overlay,
            settings,
            msaa: context.msaa,
            next_msaa: context.next_msaa,
            instancing: true,
            clock: 0.0,
            last_time: None,
            run: start_run.then(|| Run::new(View::ALL.len())),
            results: Vec::new(),
            created: Some(created),
            updates: 0,
            load: LoadTimes {
                scene: scene_seconds,
                build: total - scene_seconds,
                first_frame: 0.0,
            },
            frame_start: None,
            pending: None,
            recent: VecDeque::new(),
            window: (0, 0),
            press: None,
            free: None,
            before_free: View::Street,
            drag: None,
            actions: Vec::new(),
            nodes: 0,
        };
        if demo.run.is_some() {
            log::info!("Benchmark run: {}", demo.describe());
            demo.city.show_view(View::ALL[0])?;
        }
        demo.update_overlay();
        Ok(demo)
    }

    /// The load and the switches, in one line.
    fn describe(&self) -> String {
        format!(
            "{}, {}, culling {}, extras {}, interiors {}, rooms {}, LOD {}, MSAA {}",
            self.settings.level.name(),
            self.settings.shadows.name(),
            on_off(self.settings.culling),
            on_off(self.settings.extras),
            on_off(self.settings.interiors),
            on_off(self.settings.rooms),
            on_off(self.settings.lods),
            self.msaa
        )
    }

    /// The free camera's state made or dropped as the city's camera is `Free` or not.
    fn sync_free(&mut self) {
        match (self.city.view() == View::Free, self.free.is_some()) {
            (true, false) => {
                let (eye, target) = self.city.camera_view(View::Free);
                let half = self.city.blocks() as f32 * PITCH / 2.0;
                self.free = Some(FreeCamera::new(eye, target, half));
            }
            (false, true) => self.free = None,
            _ => {}
        }
    }

    /// `F`: to the free camera, or back to the camera before it; not during a run.
    fn toggle_free(&mut self) -> Result<()> {
        if self.run.is_some() {
            return Ok(());
        }
        if self.city.view() == View::Free {
            self.city.show_view(self.before_free)?;
        } else {
            self.before_free = self.city.view();
            self.city.show_view(View::Free)?;
        }
        self.sync_free();
        self.update_overlay();
        Ok(())
    }

    /// Changes the settings: those the city is built with recreate the demo, the others apply
    /// at once.
    fn change(&mut self, change: impl FnOnce(&mut Settings)) {
        let before = self.settings;
        change(&mut self.settings);
        let after = self.settings;
        if after.level != before.level
            || after.extras != before.extras
            || after.interiors != before.interiors
            || after.rooms != before.rooms
            || after.start_run
        {
            self.actions.push(DemoAction::Recreate);
        }
        if after.shadows != before.shadows {
            self.city.set_shadow_map_size(after.shadows.map_size());
        }
        if after.culling != before.culling {
            self.city.set_culled(after.culling);
        }
        if after.lods != before.lods {
            self.city.set_lods(after.lods);
        }
        self.update_overlay();
    }

    fn toggle_msaa(&mut self) {
        let k = MSAA_CHOICES
            .iter()
            .position(|&m| m == self.next_msaa)
            .map_or(0, |k| (k + 1) % MSAA_CHOICES.len());
        self.next_msaa = MSAA_CHOICES[k];
        self.actions.push(DemoAction::SetMsaa(self.next_msaa));
        self.update_overlay();
    }

    /// Starts a run (on a newly created demo, so that every run starts the same), or stops the
    /// one going on.
    fn start_or_stop_run(&mut self) {
        if self.run.take().is_some() {
            log::info!("Benchmark run stopped");
            self.update_overlay();
        } else {
            self.change(|s| s.start_run = true);
        }
    }

    fn on_menu(&mut self, item: MenuItem) {
        match item {
            MenuItem::Load => self.change(|s| s.level = s.level.next()),
            MenuItem::Shadows => self.change(|s| s.shadows = s.shadows.next()),
            MenuItem::Culling => self.change(|s| s.culling = !s.culling),
            MenuItem::Extras => self.change(|s| s.extras = !s.extras),
            MenuItem::Interiors => self.change(|s| s.interiors = !s.interiors),
            MenuItem::Rooms => self.change(|s| s.rooms = !s.rooms),
            MenuItem::Lods => self.change(|s| s.lods = !s.lods),
            MenuItem::Msaa => self.toggle_msaa(),
            MenuItem::Run => {
                self.overlay.set_menu_open(false);
                self.start_or_stop_run();
            }
            MenuItem::Close => self.overlay.set_menu_open(false),
        }
    }

    /// The frame that ended now: into the graph and, during a run, the samples.
    fn end_frame(&mut self, now: Instant) {
        if let Some(start) = self.frame_start {
            let seconds = (now - start).as_secs_f32();
            self.overlay.add_frame(seconds);
            self.recent.push_back(seconds);
            while self.recent.len() > overlay::GRAPH_FRAMES {
                self.recent.pop_front();
            }
            if let Some((Some(view), mut sample)) = self.pending.take() {
                sample.frame = seconds;
                if let Some(run) = &mut self.run {
                    run.record(view, sample);
                }
            }
        }
        self.frame_start = Some(now);
    }

    /// The run's report, logged, shown and written.
    fn finish_run(&mut self) {
        let Some(run) = self.run.take() else {
            return;
        };
        let views: Vec<ViewResult> = View::ALL
            .iter()
            .enumerate()
            .map(|(k, view)| ViewResult::of(view.name(), run.samples(k)))
            .collect();
        let all: Vec<Sample> = (0..View::ALL.len())
            .flat_map(|k| run.samples(k).iter().copied())
            .collect();
        let total = ViewResult::of("All", &all);
        let (os, arch, profile) = Report::platform();
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let report = Report {
            time,
            os,
            arch,
            profile,
            window: self.window,
            level: self.settings.level.name().to_lowercase(),
            shadow_map: self.settings.shadows.map_size(),
            culling: self.settings.culling,
            extras: self.settings.extras,
            interiors: self.settings.interiors,
            rooms: self.settings.rooms,
            lods: self.settings.lods,
            msaa: self.msaa,
            nodes: self.nodes,
            cars: self.city.car_count(),
            people: self.city.people_count(),
            standing: self.standing_count(),
            riders: self.city.riders_count(),
            shopkeepers: self.city.shopkeepers_count(),
            load: self.load,
            views,
            total,
        };
        self.results = report
            .views
            .iter()
            .chain([&report.total])
            .map(ViewResult::summary)
            .collect();
        log::info!("Benchmark run done: {}", self.describe());
        for line in &self.results {
            log::info!("  {line}");
        }
        match serde_json::to_value(&report) {
            Ok(json) => self.actions.push(DemoAction::WriteJson {
                name: format!("bench/{time}_{}.json", report.level),
                json,
            }),
            Err(e) => log::error!("The benchmark report isn't JSON: {e}"),
        }
    }

    /// The status lines and the menu's texts.
    fn update_overlay(&mut self) {
        let s = &self.settings;
        let options = self.city.options();
        let mut lines = vec![
            format!(
                "{}: {}x{} tiles, {} cars, {} people, {} standing, {} riding, {} nodes",
                s.level.name(),
                options.tiles,
                options.tiles,
                self.city.car_count(),
                self.city.people_count(),
                self.standing_count(),
                self.city.riders_count(),
                self.nodes
            ),
            format!(
                "{}, culling {}, extras {}, interiors {}, rooms {}, LOD {}, {}, instancing {}",
                s.shadows.name(),
                on_off(s.culling),
                on_off(s.extras),
                on_off(s.interiors),
                on_off(s.rooms),
                on_off(s.lods),
                self.msaa_text(),
                on_off(self.instancing)
            ),
            format!(
                "Loaded in {:.2} s: scene {:.2}, build {:.2}",
                self.load.first_frame, self.load.scene, self.load.build
            ),
        ];
        if !self.recent.is_empty() {
            let mean = self.recent.iter().sum::<f32>() / self.recent.len() as f32;
            let worst = self.recent.iter().copied().fold(0.0, f32::max);
            lines.push(format!(
                "Last {} frames: {:.1} ms mean, {:.1} ms worst",
                self.recent.len(),
                mean * 1000.0,
                worst * 1000.0
            ));
        }
        match &self.run {
            Some(run) => {
                let phase = match run.phase() {
                    Phase::WarmUp => "warming up".to_string(),
                    Phase::View(k) => format!("measuring {}", View::ALL[k].name()),
                    Phase::Finished => "done".to_string(),
                };
                lines.push(format!(
                    "Run {:.0}%: {phase}, {:.1} s",
                    run.progress() * 100.0,
                    run.time_in_phase()
                ));
            }
            None if !self.results.is_empty() => {
                lines.push("Last run:".to_string());
                lines.extend(self.results.iter().cloned());
            }
            None => {}
        }
        let free = self.city.view() == View::Free;
        lines.push(if cfg!(target_os = "android") {
            match free {
                true => "Drag: look   Pinch: fly   Hold: menu   Tap: next camera".to_string(),
                false => "Hold: menu   Tap: next camera".to_string(),
            }
        } else if free {
            "WASD move  Q/E down/up  Shift fast  Drag: look  Wheel: fly  F back  Hold: menu"
                .to_string()
        } else {
            "L load  S shadows  C culling  X extras  I interiors  W rooms  D detail  M MSAA  N instancing  B run"
                .to_string()
        });
        lines.truncate(overlay::LINES);
        self.overlay.set_lines(&lines);

        let run = if self.run.is_some() {
            "Stop the run"
        } else {
            "Run the benchmark"
        };
        self.overlay.set_menu_texts([
            format!("Load: {}", s.level.name()),
            format!(
                "Shadows: {}",
                s.shadows.map_size().map_or("off".into(), |m| m.to_string())
            ),
            format!("Culling: {}", on_off(s.culling)),
            format!("Extras: {}", on_off(s.extras)),
            format!("Interiors: {}", on_off(s.interiors)),
            format!("Rooms: {}", on_off(s.rooms)),
            format!("Levels of detail: {}", on_off(s.lods)),
            format!("MSAA: {}", self.msaa_samples_text()),
            run.to_string(),
            "Close".to_string(),
        ]);
    }

    fn msaa_text(&self) -> String {
        format!("MSAA {}", self.msaa_samples_text())
    }

    /// The samples in use, and those for the next start when they differ.
    fn msaa_samples_text(&self) -> String {
        if self.next_msaa == self.msaa {
            self.msaa.to_string()
        } else {
            format!("{} ({} next start)", self.msaa, self.next_msaa)
        }
    }
}

fn on_off(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

impl Drop for CityBenchmarkDemo {
    /// Says so when a run ends with the demo (another demo shown, a setting changed in the menu,
    /// the app closed): it leaves no report.
    fn drop(&mut self) {
        if self.run.is_some() {
            log::warn!("Benchmark run dropped before its end: no report");
        }
    }
}

impl Demo for CityBenchmarkDemo {
    fn scene(&mut self) -> &mut Scene {
        self.city.scene()
    }

    /// The city, then the overlay.
    fn scene_count(&self) -> usize {
        2
    }

    fn scene_at(&mut self, index: usize) -> &mut Scene {
        if index == 0 {
            self.city.scene()
        } else {
            self.overlay.scene()
        }
    }

    fn update(&mut self, time: f32) -> Result<()> {
        let now = Instant::now();
        self.end_frame(now);
        self.updates += 1;
        // The first frame is drawn after the first update: done by the second.
        if self.updates == 2 {
            if let Some(created) = self.created.take() {
                self.load.first_frame = (now - created).as_secs_f32();
                log::info!(
                    "Benchmark loaded in {:.2} s (scene {:.2} s, build {:.2} s)",
                    self.load.first_frame,
                    self.load.scene,
                    self.load.build
                );
            }
        }

        let wall_step = (time - self.last_time.unwrap_or(time)).clamp(0.0, MAX_STEP);
        self.last_time = Some(time);

        // A long press opens the menu.
        if let Some(press) = &self.press {
            if time - press.time >= LONG_PRESS && !self.overlay.is_menu_open() {
                self.press = None;
                self.overlay.set_menu_open(true);
            }
        }

        let mut view = None;
        if let Some(run) = &self.run {
            match run.phase() {
                Phase::Finished => self.finish_run(),
                phase => {
                    let shown = match phase {
                        Phase::View(k) => k,
                        _ => 0,
                    };
                    if self.city.view() != View::ALL[shown] {
                        self.city.show_view(View::ALL[shown])?;
                    }
                    if let Phase::View(k) = phase {
                        view = Some(k);
                    }
                    self.clock = run.time();
                }
            }
        } else {
            self.clock += wall_step;
        }

        // A run shows its cameras: not the free one.
        self.sync_free();
        let update_start = Instant::now();
        self.city.update(self.clock)?;
        if let Some(extras) = &mut self.extras {
            extras.update(self.city.scene(), self.clock)?;
        }
        if let Some(free) = &mut self.free {
            free.update(wall_step);
            let (eye, target) = free.view();
            self.city.set_free_view(eye, target);
        }
        let update = update_start.elapsed().as_secs_f32();
        if let Some(run) = &mut self.run {
            run.next_frame();
        }
        self.pending = Some((
            view,
            Sample {
                update,
                ..Sample::default()
            },
        ));

        for item in self.overlay.take_clicks() {
            self.on_menu(item);
        }
        self.update_overlay();
        self.overlay.update()
    }

    fn caption(&self) -> Option<&str> {
        Some(self.city.view().name())
    }

    fn on_resized(&mut self, width: u32, height: u32) -> Result<()> {
        self.window = (width, height);
        self.overlay.set_window_size(width, height);
        self.city.on_resized(width, height)
    }

    fn instancing(&self) -> bool {
        self.instancing
    }

    /// A run on Windows measures what frames cost, not the display's refresh rate. On a phone
    /// it would mostly measure how hot the phone gets.
    fn frame_pacing(&self) -> FramePacing {
        if self.run.is_some() && !cfg!(target_os = "android") {
            FramePacing::Uncapped
        } else {
            FramePacing::Display
        }
    }

    fn on_frame_stats(&mut self, stats: &FrameStats) {
        if let Some(scene) = stats.scenes.first() {
            self.nodes = scene.nodes;
            if let Some((_, sample)) = &mut self.pending {
                sample.collect = stats.collect_time;
                sample.draws = scene.draws;
                sample.draw_calls = scene.draw_calls;
                sample.triangles = scene.triangles;
                sample.culled = scene.culled;
                sample.shadow_draws = scene.shadow_draws;
                sample.shadow_draw_calls = scene.shadow_draw_calls;
                sample.shadow_triangles = scene.shadow_triangles;
                sample.nodes_updated = scene.nodes_updated;
                sample.binds = stats.binds;
                sample.timings = stats.timings;
                sample.gpu = stats.gpu;
            }
        }
    }

    fn on_key_pressed(&mut self, key: KeyCode) -> Result<()> {
        if let Some(free) = &mut self.free {
            if free.key(key, true) {
                return Ok(());
            }
        }
        // The window takes the focus when it opens, so a run can get keys meant for another.
        if self.run.is_some() && key != KeyCode::KeyB {
            return Ok(());
        }
        match key {
            KeyCode::KeyF => self.toggle_free()?,
            KeyCode::KeyL => self.change(|s| s.level = s.level.next()),
            KeyCode::KeyS => self.change(|s| s.shadows = s.shadows.next()),
            KeyCode::KeyC => self.change(|s| s.culling = !s.culling),
            KeyCode::KeyX => self.change(|s| s.extras = !s.extras),
            KeyCode::KeyI => self.change(|s| s.interiors = !s.interiors),
            KeyCode::KeyW => self.change(|s| s.rooms = !s.rooms),
            KeyCode::KeyD => self.change(|s| s.lods = !s.lods),
            KeyCode::KeyM => self.toggle_msaa(),
            KeyCode::KeyB => self.start_or_stop_run(),
            KeyCode::KeyN => {
                self.instancing = !self.instancing;
                self.update_overlay();
            }
            _ => {}
        }
        Ok(())
    }

    fn on_key_released(&mut self, key: KeyCode) -> Result<()> {
        if let Some(free) = &mut self.free {
            free.key(key, false);
        }
        Ok(())
    }

    /// The wheel or a pinch flies the free camera.
    fn on_zoom(&mut self, zoom: Zoom) -> Result<()> {
        if let Some(free) = &mut self.free {
            if zoom.phase == ZoomPhase::Changed {
                free.zoom(zoom.factor);
            }
        }
        Ok(())
    }

    fn on_mouse_moved(&mut self, x: f32, y: f32) -> Result<()> {
        self.overlay.mouse_move(x, y)?;
        if let (Some(free), Some((lx, ly))) = (&mut self.free, self.drag) {
            let side = self.window.0.min(self.window.1).max(1) as f32;
            free.drag(x - lx, y - ly, side);
        }
        if self.drag.is_some() {
            self.drag = Some((x, y));
        }
        let slop = TAP_SLOP * self.window.0.min(self.window.1).max(1) as f32;
        if let Some(press) = &self.press {
            if (x - press.x).hypot(y - press.y) > slop {
                self.press = None;
            }
        }
        Ok(())
    }

    fn on_mouse_left(&mut self) -> Result<()> {
        self.press = None;
        self.drag = None;
        self.overlay.mouse_left()
    }

    /// With the menu open, presses go to it, and one outside it closes it. Otherwise a tap
    /// switches cameras (not during a run) and a long press opens the menu.
    fn on_mouse_button(
        &mut self,
        button: MouseButton,
        pressed: bool,
        x: f32,
        y: f32,
    ) -> Result<()> {
        if button != MouseButton::Left {
            return Ok(());
        }
        if self.overlay.is_menu_open() {
            let taken = self.overlay.mouse_button(pressed, x, y)?;
            if pressed && !taken {
                self.overlay.set_menu_open(false);
            }
            for item in self.overlay.take_clicks() {
                self.on_menu(item);
            }
            return Ok(());
        }
        if pressed {
            self.press = Some(Press {
                x,
                y,
                time: self.last_time.unwrap_or(0.0),
            });
            self.drag = Some((x, y));
        } else {
            self.drag = None;
            if self.press.take().is_some() && self.run.is_none() {
                self.city.next_view()?;
                self.sync_free();
                self.update_overlay();
            }
        }
        Ok(())
    }

    fn on_mouse_cancelled(&mut self) -> Result<()> {
        self.press = None;
        self.drag = None;
        self.overlay.mouse_cancel()?;
        Ok(())
    }

    fn settings(&self) -> Option<serde_json::Value> {
        serde_json::to_value(self.settings).ok()
    }

    fn take_actions(&mut self) -> Vec<DemoAction> {
        std::mem::take(&mut self.actions)
    }
}
