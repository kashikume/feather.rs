use anyhow::{anyhow, Result};
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use feather::assetsprovider::AssetsProvider;
use feather::featherapp::{
    Click, Display, FeatherApp, FramePacing, FrameStats, NextFrame, PointerKind, RenderSettings,
    SceneTextureTarget, Zoom,
};
use feather::scene::Scene;
use feather::storageprovider::{read_json, write_json, StorageProvider};
use feather::textinput::TextInput;
use feather_files::Dialogs;

use super::demo_000_viking_room::VikingRoomDemo;
use super::demo_001_cuboid::CuboidDemo;
use super::demo_002_atlas::AtlasDemo;
use super::demo_003_waving_atlas::WavingAtlasDemo;
use super::demo_004_lit_cuboid::LitCuboidDemo;
use super::demo_005_globe::GlobeDemo;
use super::demo_006_vases::VasesDemo;
use super::demo_007_walker::WalkerDemo;
use super::demo_008_spider::SpiderDemo;
use super::demo_009_text::TextDemo;
use super::demo_010_crawl::CrawlDemo;
use super::demo_011_overlay::OverlayDemo;
use super::demo_012_simple_shadow::SimpleShadowDemo;
use super::demo_013_shadows::ShadowsDemo;
use super::demo_014_city::CityDemo;
use super::demo_015_city::CityAssetsDemo;
use super::demo_016_bouncing_balls::BouncingBallsShadowDemo;
use super::demo_017_vases::VasesShadowDemo;
use super::demo_018_walker::WalkerShadowDemo;
use super::demo_019_spider::SpiderShadowDemo;
use super::demo_020_animation::AnimationDemo;
use super::demo_021_scrolling::ScrollingDemo;
use super::demo_022_tennis_ball::TennisBallDemo;
use super::demo_023_drive_in::DriveInDemo;
use super::demo_024_drive_in_spider::DriveInSpiderDemo;
use super::demo_025_zoom::ZoomDemo;
use super::demo_026_city_benchmark::CityBenchmarkDemo;
use super::demo_027_instancing::InstancingDemo;
use super::demo_028_mirror::MirrorDemo;
use super::demo_029_picking::PickingDemo;
use super::demo_030_sound::SoundDemo;
use super::demo_031_ribbons::RibbonsDemo;
use super::demo_032_files::FilesDemo;
use super::demo_033_cards::CardsDemo;
use super::demo_034_stacks::StacksDemo;
use super::demo_035_buttons::ButtonsDemo;
use super::demo_036_display::DisplayDemo;
use super::demo_037_text_input::TextInputDemo;
use super::demo_038_skybox::SkyboxDemo;
use super::demo_039_popups::PopupsDemo;
use super::demo_040_menus::MenusDemo;
use super::demo_041_close::CloseDemo;
use super::testapp_hud::{HudAction, TestHud};

/// One demo of the test app: a scene, seen through its active camera, and its animation. A
/// demo may have more scenes, each with its own cameras, drawn one over the other
/// (`scene_count`).
pub trait Demo {
    /// The (first) scene.
    fn scene(&mut self) -> &mut Scene;
    /// How many scenes the demo draws: scene 0 first, every next one over the previous ones.
    fn scene_count(&self) -> usize {
        1
    }
    /// Scene `index` (`0..scene_count()`).
    fn scene_at(&mut self, _index: usize) -> &mut Scene {
        self.scene()
    }
    /// How many scenes the demo draws into textures of its scenes (see
    /// `FeatherApp::get_num_texture_scenes`); none by default.
    fn texture_scene_count(&self) -> usize {
        0
    }
    /// Texture scene `index` (`0..texture_scene_count()`) and the scene texture it is drawn
    /// into.
    fn texture_scene_at(&mut self, _index: usize) -> (&mut Scene, SceneTextureTarget) {
        unreachable!("the demo has no texture scenes")
    }
    /// Called every frame; `time` is in seconds since the demo started.
    fn update(&mut self, time: f32) -> Result<()>;

    /// What the demo shows now, for demos that switch between views (e.g. the camera's name):
    /// the HUD shows it after the demo's number and name.
    fn caption(&self) -> Option<&str> {
        None
    }

    /// The size of the window's drawing area in pixels: when the demo starts (once the window
    /// exists) and whenever it changes.
    fn on_resized(&mut self, _width: u32, _height: u32) -> Result<()> {
        Ok(())
    }

    /// The screen's scale factor and safe area (`FeatherApp::on_display_changed`): when the demo
    /// starts, before `on_resized`, and when they change.
    fn on_display_changed(&mut self, _display: &Display) -> Result<()> {
        Ok(())
    }

    /// What moves the pointer (`FeatherApp::on_pointer_kind`): when the demo starts, and when it
    /// changes.
    fn on_pointer_kind(&mut self, _kind: PointerKind) -> Result<()> {
        Ok(())
    }

    /// The mouse, when the app's HUD doesn't take it (see `FeatherApp::on_mouse_moved` and
    /// the others for the arguments).
    fn on_mouse_moved(&mut self, _x: f32, _y: f32) -> Result<()> {
        Ok(())
    }
    fn on_mouse_left(&mut self) -> Result<()> {
        Ok(())
    }
    fn on_mouse_button(
        &mut self,
        _button: MouseButton,
        _pressed: bool,
        _x: f32,
        _y: f32,
    ) -> Result<()> {
        Ok(())
    }
    /// A click whose press the app's HUD didn't take (`FeatherApp::on_click`).
    fn on_click(&mut self, _click: Click) -> Result<()> {
        Ok(())
    }
    fn on_mouse_wheel(&mut self, _delta_x: f32, _delta_y: f32, _x: f32, _y: f32) -> Result<()> {
        Ok(())
    }
    fn on_mouse_cancelled(&mut self) -> Result<()> {
        Ok(())
    }
    /// Zooming (`FeatherApp::on_zoom`), always passed to the demo.
    fn on_zoom(&mut self, _zoom: Zoom) -> Result<()> {
        Ok(())
    }
    /// A key the app doesn't use itself (the arrows switch demos).
    fn on_key_pressed(&mut self, _key: KeyCode) -> Result<()> {
        Ok(())
    }
    /// A key passed to `on_key_pressed` let go (`FeatherApp::on_key_released`).
    fn on_key_released(&mut self, _key: KeyCode) -> Result<()> {
        Ok(())
    }
    /// A key passed to `on_key_pressed` held down (`FeatherApp::on_key_repeated`).
    fn on_key_repeated(&mut self, _key: KeyCode) -> Result<()> {
        Ok(())
    }
    /// Whether the demo wants the app's own keys too, as the user types.
    fn wants_keys(&self) -> bool {
        false
    }
    /// What the user types (`FeatherApp::on_text_input`), and what the on-screen keyboard covers:
    /// when the demo starts, and when it changes.
    fn on_text_input(&mut self, _input: &TextInput) -> Result<()> {
        Ok(())
    }
    fn on_keyboard_area_changed(&mut self, _height: u32) -> Result<()> {
        Ok(())
    }
    /// The user closes the window: whether it may close (`FeatherApp::on_close_requested`).
    fn on_close_requested(&mut self) -> Result<bool> {
        Ok(true)
    }
    /// The app goes to the background (`FeatherApp::on_suspended`), and is back.
    fn on_suspended(&mut self) -> Result<()> {
        Ok(())
    }
    fn on_resumed(&mut self) -> Result<()> {
        Ok(())
    }
    /// The moment the next update is for (`FeatherApp::on_frame_moment`).
    fn on_frame_moment(&mut self, _moment: Instant) {}
    /// What the engine drew in the last frame (`FeatherApp::on_frame_stats`).
    fn on_frame_stats(&mut self, _stats: &FrameStats) {}
    /// Whether the engine draws nodes of instanced shaders together (`FeatherApp::instancing`).
    fn instancing(&self) -> bool {
        true
    }
    /// How often frames are drawn (`FeatherApp::frame_pacing`).
    fn frame_pacing(&self) -> FramePacing {
        FramePacing::default()
    }
    /// When the demo needs the next frame (`FeatherApp::next_frame`).
    fn next_frame(&self) -> NextFrame {
        NextFrame::Now
    }

    /// The demo's settings, kept by the app between runs and given back to the demo when it
    /// is created again (`DemoContext::settings`); `None` for demos without settings.
    fn settings(&self) -> Option<serde_json::Value> {
        None
    }
    /// What the demo asks the app to do, since the last call (after every update and input
    /// event).
    fn take_actions(&mut self) -> Vec<DemoAction> {
        Vec::new()
    }
}

/// What a demo asks the app to do (`Demo::take_actions`).
#[derive(Clone, Debug, PartialEq)]
pub enum DemoAction {
    /// Create the demo again, with the settings it gives now (`Demo::settings`).
    Recreate,
    /// Write `json` to the app's storage as `name` (e.g. a report).
    WriteJson {
        name: String,
        json: serde_json::Value,
    },
    /// Use at most `samples` per pixel for MSAA from the next start of the app on
    /// (`RenderSettings::max_msaa_samples`; the engine reads it once, at start).
    SetMsaa(u32),
}

/// What a demo is created with.
pub struct DemoContext<'a> {
    pub assets: &'a dyn AssetsProvider,
    /// The demo's settings, as it gave them last (`Demo::settings`), if any.
    pub settings: Option<&'a serde_json::Value>,
    /// The most MSAA samples per pixel the engine was started with, and the most it will be
    /// started with next time (`DemoAction::SetMsaa`).
    pub msaa: u32,
    pub next_msaa: u32,
    /// The app's file dialogs.
    pub dialogs: Rc<RefCell<Dialogs>>,
}

impl<'a> DemoContext<'a> {
    /// A context with only the assets, for tests: no settings, the default MSAA.
    #[cfg(test)]
    pub fn new(assets: &'a dyn AssetsProvider) -> Self {
        let msaa = RenderSettings::default().max_msaa_samples;
        Self {
            assets,
            settings: None,
            msaa,
            next_msaa: msaa,
            dialogs: Rc::new(RefCell::new(Dialogs::new())),
        }
    }
}

/// An entry of the demo list.
pub struct DemoInfo {
    pub name: &'static str,
    pub create: fn(&DemoContext) -> Result<Box<dyn Demo>>,
}

/// All demos, by number.
pub const DEMOS: &[DemoInfo] = &[
    DemoInfo {
        name: "Viking room",
        create: |cx| Ok(Box::new(VikingRoomDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Cuboid",
        create: |cx| Ok(Box::new(CuboidDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Atlas",
        create: |cx| Ok(Box::new(AtlasDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Waving atlas",
        create: |cx| Ok(Box::new(WavingAtlasDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Lit cuboid",
        create: |cx| Ok(Box::new(LitCuboidDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Globe",
        create: |cx| Ok(Box::new(GlobeDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Vases",
        create: |cx| Ok(Box::new(VasesDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Walker",
        create: |cx| Ok(Box::new(WalkerDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Spider",
        create: |cx| Ok(Box::new(SpiderDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Text",
        create: |cx| Ok(Box::new(TextDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Crawl",
        create: |cx| Ok(Box::new(CrawlDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Overlay",
        create: |cx| Ok(Box::new(OverlayDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Simple shadow",
        create: |cx| Ok(Box::new(SimpleShadowDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Shadows",
        create: |cx| Ok(Box::new(ShadowsDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "City",
        create: |cx| Ok(Box::new(CityDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "City (assets)",
        create: |cx| Ok(Box::new(CityAssetsDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Bouncing balls (shadows)",
        create: |cx| Ok(Box::new(BouncingBallsShadowDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Vases (shadows)",
        create: |cx| Ok(Box::new(VasesShadowDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Walker (shadows)",
        create: |cx| Ok(Box::new(WalkerShadowDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Spider (shadows)",
        create: |cx| Ok(Box::new(SpiderShadowDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Animation",
        create: |cx| Ok(Box::new(AnimationDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Scrolling",
        create: |cx| Ok(Box::new(ScrollingDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Tennis ball",
        create: |cx| Ok(Box::new(TennisBallDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Drive-in",
        create: |cx| Ok(Box::new(DriveInDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Drive-in (spider)",
        create: |cx| Ok(Box::new(DriveInSpiderDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Zoom",
        create: |cx| Ok(Box::new(ZoomDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "City benchmark",
        create: |cx| Ok(Box::new(CityBenchmarkDemo::new(cx)?)),
    },
    DemoInfo {
        name: "Instancing",
        create: |cx| Ok(Box::new(InstancingDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Mirror",
        create: |cx| Ok(Box::new(MirrorDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Picking",
        create: |cx| Ok(Box::new(PickingDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Sound",
        create: |cx| Ok(Box::new(SoundDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Ribbons",
        create: |cx| Ok(Box::new(RibbonsDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Files",
        create: |cx| Ok(Box::new(FilesDemo::new(cx)?)),
    },
    DemoInfo {
        name: "Cards",
        create: |cx| Ok(Box::new(CardsDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Stacks",
        create: |cx| Ok(Box::new(StacksDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Buttons",
        create: |cx| Ok(Box::new(ButtonsDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Display",
        create: |cx| Ok(Box::new(DisplayDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Text input",
        create: |cx| Ok(Box::new(TextInputDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Skybox",
        create: |cx| Ok(Box::new(SkyboxDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Popups",
        create: |cx| Ok(Box::new(PopupsDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Menus",
        create: |cx| Ok(Box::new(MenusDemo::new(cx.assets)?)),
    },
    DemoInfo {
        name: "Closing the window",
        create: |cx| Ok(Box::new(CloseDemo::new(cx.assets, cx.settings)?)),
    },
];

/// The development app: shows one demo at a time. The left and right arrow keys, and the
/// buttons on the left and right edges of the window, switch to the previous and next demo,
/// wrapping around. Over every demo, a HUD (`TestHud`) shows the demo's number and name, the
/// frame rate and those buttons. The mouse goes to the HUD first, and to the demo when the HUD
/// doesn't take it. `H` hides the HUD (and shows it again).
/// What the test app keeps between runs, in `STATE_FILE`.
#[derive(Serialize, Deserialize, Default, Debug, PartialEq, Clone)]
#[serde(default)]
struct TestAppState {
    /// The demo shown last.
    demo: Option<usize>,
    /// The demos' settings (`Demo::settings`), by demo number.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    demo_settings: BTreeMap<usize, serde_json::Value>,
    /// The most MSAA samples per pixel (`RenderSettings::max_msaa_samples`); the default when
    /// not given.
    #[serde(skip_serializing_if = "Option::is_none")]
    max_msaa_samples: Option<u32>,
}

/// The test app's state file in its storage.
const STATE_FILE: &str = "state.json";

pub struct TestApp {
    assets: Box<dyn AssetsProvider>,
    /// Where `TestAppState` is kept.
    storage: Box<dyn StorageProvider>,
    /// The file dialogs, for the demos.
    dialogs: Rc<RefCell<Dialogs>>,
    demo_index: usize,
    demo: Box<dyn Demo>,
    hud: TestHud,
    /// `H` hides the HUD (its texts and buttons), e.g. for screenshots; the mouse then goes to
    /// the demo alone.
    hud_hidden: bool,
    /// Whether the HUD took the last press: its click isn't the demo's.
    hud_press: bool,
    /// The size of the window's drawing area, once known (`on_resized`).
    window: Option<(u32, u32)>,
    /// The screen's scale factor and safe area, once known (`on_display_changed`).
    display: Option<Display>,
    /// What the on-screen keyboard covers (`on_keyboard_area_changed`).
    keyboard_area: u32,
    /// What moves the pointer (`on_pointer_kind`).
    pointer_kind: PointerKind,
    /// App time (as passed to `on_update`) when the current demo started; `None` until its
    /// first update.
    demo_start: Option<f32>,
    /// The title the HUD shows: the demo's label and caption.
    title: String,
    /// What is kept in `STATE_FILE` but the demo shown (`demo_index`).
    state: TestAppState,
    /// The most MSAA samples per pixel the engine is started with (`render_settings`).
    msaa: u32,
}

impl FeatherApp for TestApp {
    fn on_create(&mut self) -> Result<()> {
        log::trace!("on_create called");
        Ok(())
    }

    fn on_render(&mut self) -> Result<()> {
        log::trace!("on_render called");
        Ok(())
    }

    fn on_frame_moment(&mut self, moment: Instant) {
        self.demo.on_frame_moment(moment);
    }

    fn on_update(&mut self, time: f32) -> Result<()> {
        log::trace!("on_update called with time: {}", time);
        let start = *self.demo_start.get_or_insert(time);
        self.demo.update(time - start)?;
        self.handle_demo_actions()?;
        self.update_title();
        if self.is_still() {
            self.hud.update_still()
        } else {
            self.hud.update(time)
        }
    }

    fn storage(&self) -> Option<&dyn StorageProvider> {
        Some(self.storage.as_ref())
    }

    fn render_settings(&self) -> RenderSettings {
        RenderSettings {
            max_msaa_samples: self.msaa,
            ..RenderSettings::default()
        }
    }

    fn on_destroy(&mut self) {
        log::trace!("on_destroy called");
        self.save_state();
    }

    fn on_close_requested(&mut self) -> Result<bool> {
        self.demo.on_close_requested()
    }

    /// Android may end the process in the background without `on_destroy`.
    fn on_suspended(&mut self) -> Result<()> {
        self.save_state();
        self.demo.on_suspended()
    }

    fn on_resumed(&mut self) -> Result<()> {
        self.demo.on_resumed()
    }

    /// The demo's scenes, then the HUD (unless hidden).
    fn get_num_scenes_to_render(&self) -> usize {
        self.demo.scene_count() + usize::from(!self.hud_hidden)
    }

    fn get_scene_to_render(&mut self, scene_index: usize) -> &mut Scene {
        if scene_index < self.demo.scene_count() {
            self.demo.scene_at(scene_index)
        } else {
            self.hud.scene()
        }
    }

    fn get_num_texture_scenes(&self) -> usize {
        self.demo.texture_scene_count()
    }

    fn get_texture_scene(&mut self, index: usize) -> (&mut Scene, SceneTextureTarget) {
        self.demo.texture_scene_at(index)
    }

    fn on_key_pressed(&mut self, key: KeyCode) -> Result<()> {
        match key {
            key if self.demo.wants_keys() => self.demo.on_key_pressed(key),
            KeyCode::ArrowRight => self.show_next_demo(),
            KeyCode::ArrowLeft => self.show_previous_demo(),
            KeyCode::KeyH => {
                self.hud_hidden = !self.hud_hidden;
                if self.hud_hidden {
                    self.hud.mouse_cancel()?;
                }
                Ok(())
            }
            _ => {
                self.demo.on_key_pressed(key)?;
                self.handle_demo_actions()?;
                self.update_title();
                Ok(())
            }
        }
    }

    fn on_key_repeated(&mut self, key: KeyCode) -> Result<()> {
        if self.demo.wants_keys() || !is_app_key(key) {
            self.demo.on_key_repeated(key)?;
        }
        Ok(())
    }

    fn on_text_input(&mut self, input: &TextInput) -> Result<()> {
        self.demo.on_text_input(input)
    }

    fn on_keyboard_area_changed(&mut self, height: u32) -> Result<()> {
        self.keyboard_area = height;
        self.demo.on_keyboard_area_changed(height)
    }

    fn on_key_released(&mut self, key: KeyCode) -> Result<()> {
        // The app's own keys aren't the demo's.
        if !self.demo.wants_keys() && is_app_key(key) {
            return Ok(());
        }
        self.demo.on_key_released(key)?;
        self.handle_demo_actions()?;
        self.update_title();
        Ok(())
    }

    fn on_resized(&mut self, width: u32, height: u32) -> Result<()> {
        self.window = Some((width, height));
        self.hud.set_window_size(width, height);
        self.demo.on_resized(width, height)
    }

    fn on_display_changed(&mut self, display: &Display) -> Result<()> {
        log::info!("{display:?}");
        self.display = Some(*display);
        self.demo.on_display_changed(display)
    }

    fn on_mouse_moved(&mut self, x: f32, y: f32) -> Result<()> {
        if !self.hud_hidden && self.hud.mouse_move(x, y)? {
            return Ok(());
        }
        self.demo.on_mouse_moved(x, y)
    }

    fn on_mouse_left(&mut self) -> Result<()> {
        self.hud.mouse_left()?;
        self.demo.on_mouse_left()
    }

    fn on_pointer_kind(&mut self, kind: PointerKind) -> Result<()> {
        log::info!("Pointer: {kind:?}");
        self.pointer_kind = kind;
        self.demo.on_pointer_kind(kind)
    }

    /// The left button goes to the HUD first; the others, and what the HUD doesn't take, to
    /// the demo. Then the HUD's buttons switch demos.
    fn on_mouse_button(
        &mut self,
        button: MouseButton,
        pressed: bool,
        x: f32,
        y: f32,
    ) -> Result<()> {
        log::debug!("Mouse button {button:?} pressed: {pressed}, at ({x}, {y})");
        let taken = button == MouseButton::Left
            && !self.hud_hidden
            && self.hud.mouse_button(pressed, x, y)?;
        if pressed {
            self.hud_press = taken;
        }
        if !taken {
            self.demo.on_mouse_button(button, pressed, x, y)?;
            self.handle_demo_actions()?;
            self.update_title();
        }
        for action in self.hud.take_actions() {
            match action {
                HudAction::PreviousDemo => self.show_previous_demo()?,
                HudAction::NextDemo => self.show_next_demo()?,
            }
        }
        Ok(())
    }

    /// A click on the HUD isn't the demo's.
    fn on_click(&mut self, click: Click) -> Result<()> {
        log::debug!("{click:?}");
        if !self.hud_press {
            self.demo.on_click(click)?;
            self.handle_demo_actions()?;
            self.update_title();
        }
        Ok(())
    }

    fn on_mouse_wheel(&mut self, delta_x: f32, delta_y: f32, x: f32, y: f32) -> Result<()> {
        if !self.hud_hidden && self.hud.mouse_wheel(delta_x, delta_y, x, y)? {
            return Ok(());
        }
        self.demo.on_mouse_wheel(delta_x, delta_y, x, y)
    }

    /// The HUD loses the press, if it had it; the demo hears it either way.
    fn on_mouse_cancelled(&mut self) -> Result<()> {
        self.hud.mouse_cancel()?;
        self.demo.on_mouse_cancelled()
    }

    fn on_zoom(&mut self, zoom: Zoom) -> Result<()> {
        self.demo.on_zoom(zoom)?;
        self.update_title();
        Ok(())
    }

    fn window_title(&self) -> Option<String> {
        Some(demo_window_title(self.demo_index))
    }

    fn instancing(&self) -> bool {
        self.demo.instancing()
    }

    fn frame_pacing(&self) -> FramePacing {
        self.demo.frame_pacing()
    }

    fn next_frame(&self) -> NextFrame {
        if !self.hud_hidden && self.hud.needs_frame() {
            NextFrame::Now
        } else {
            self.demo.next_frame()
        }
    }

    fn on_frame_stats(&mut self, stats: &FrameStats) {
        // The HUD is the last scene drawn (`get_scene_to_render`); show the demo's.
        self.hud.set_frame_stats(stats, 1);
        self.demo.on_frame_stats(stats);
    }
}

/// Whether the app does something with the key itself (`TestApp::on_key_pressed`).
fn is_app_key(key: KeyCode) -> bool {
    matches!(
        key,
        KeyCode::ArrowRight | KeyCode::ArrowLeft | KeyCode::KeyH
    )
}

/// The window title for demo `index`: the app name, then the demo's number and name.
pub fn demo_window_title(index: usize) -> String {
    format!("Feather development app - {}", demo_label(index))
}

/// Demo `index`'s number and name, e.g. "20 Animation".
pub fn demo_label(index: usize) -> String {
    format!("{index} {}", DEMOS[index].name)
}

impl TestApp {
    /// Creates the app with its `assets`, keeping its state in `storage` and
    /// asking for files with `dialogs`. It shows demo
    /// `demo_index` (see `DEMOS`) when given, else the demo shown last time, else demo 0.
    pub fn new(
        assets: Box<dyn AssetsProvider>,
        storage: Box<dyn StorageProvider>,
        dialogs: Dialogs,
        demo_index: Option<usize>,
    ) -> Result<Self> {
        if let Some(dir) = storage.get_base_dir() {
            log::info!("The app's storage: {}", dir.display());
        }
        let state = stored_state(&*storage);
        let demo_index = demo_index.unwrap_or_else(|| stored_demo(&state));
        let msaa = state
            .max_msaa_samples
            .unwrap_or(RenderSettings::default().max_msaa_samples);
        let dialogs = Rc::new(RefCell::new(dialogs));
        let demo = create_demo(&*assets, demo_index, &state, msaa, &dialogs)?;
        let hud = TestHud::new(&*assets)?;
        let mut app = Self {
            assets,
            storage,
            dialogs,
            demo_index,
            demo,
            hud,
            hud_hidden: false,
            hud_press: false,
            window: None,
            display: None,
            keyboard_area: 0,
            pointer_kind: PointerKind::INITIAL,
            demo_start: None,
            title: String::new(),
            state,
            msaa,
        };
        app.update_title();
        Ok(app)
    }

    /// Whether nothing moves in the demo by itself, so that the engine rests.
    fn is_still(&mut self) -> bool {
        self.demo.next_frame() != NextFrame::Now
            && (0..self.demo.scene_count())
                .all(|index| self.demo.scene_at(index).animation_count() == 0)
    }

    /// Shows the demo's label and caption in the HUD, when they changed.
    fn update_title(&mut self) {
        let label = demo_label(self.demo_index);
        let title = match self.demo.caption() {
            Some(caption) => format!("{label} - {caption}"),
            None => label,
        };
        if title != self.title {
            self.hud.set_title(&title);
            self.title = title;
        }
    }

    /// Replaces the current demo with demo `index`. If it can't be created, the current demo
    /// stays and the error is returned.
    fn show_demo(&mut self, index: usize) -> Result<()> {
        self.keep_demo_settings();
        let mut demo = create_demo(
            &*self.assets,
            index,
            &self.state,
            self.msaa,
            &self.dialogs,
        )?;
        if let Some(display) = &self.display {
            demo.on_display_changed(display)?;
        }
        if let Some((width, height)) = self.window {
            demo.on_resized(width, height)?;
        }
        if self.keyboard_area > 0 {
            demo.on_keyboard_area_changed(self.keyboard_area)?;
        }
        demo.on_pointer_kind(self.pointer_kind)?;
        self.demo = demo;
        self.demo_index = index;
        self.demo_start = None;
        self.update_title();
        // Saved at once, so that it is kept even if the process is killed.
        self.save_state();
        Ok(())
    }

    /// Writes `TestAppState` to the storage; a failure is logged.
    fn save_state(&mut self) {
        self.keep_demo_settings();
        self.state.demo = Some(self.demo_index);
        if let Err(e) = write_json(&*self.storage, STATE_FILE, &self.state) {
            log::error!("Saving the app's state failed: {e:#}");
        }
    }

    /// Takes the current demo's settings into `state`.
    fn keep_demo_settings(&mut self) {
        if let Some(settings) = self.demo.settings() {
            self.state.demo_settings.insert(self.demo_index, settings);
        }
    }

    /// Does what the demo asks (`Demo::take_actions`).
    fn handle_demo_actions(&mut self) -> Result<()> {
        for action in self.demo.take_actions() {
            match action {
                DemoAction::Recreate => self.show_demo(self.demo_index)?,
                DemoAction::WriteJson { name, json } => {
                    match write_json(&*self.storage, &name, &json) {
                        Ok(()) => match self.storage.get_base_dir() {
                            Some(dir) => {
                                let path =
                                    dir.join(name.replace('/', std::path::MAIN_SEPARATOR_STR));
                                log::info!("Written {}", path.display())
                            }
                            None => log::info!("Written {name}"),
                        },
                        Err(e) => log::error!("Writing {name} failed: {e:#}"),
                    }
                }
                DemoAction::SetMsaa(samples) => {
                    self.state.max_msaa_samples = Some(samples);
                    self.save_state();
                }
            }
        }
        Ok(())
    }

    /// Shows the next demo; after the last comes the first.
    fn show_next_demo(&mut self) -> Result<()> {
        self.show_demo((self.demo_index + 1) % DEMOS.len())
    }

    /// Shows the previous demo; before the first comes the last.
    fn show_previous_demo(&mut self) -> Result<()> {
        self.show_demo((self.demo_index + DEMOS.len() - 1) % DEMOS.len())
    }
}

/// The stored `TestAppState`; the default when there is none or it can't be read.
fn stored_state(storage: &dyn StorageProvider) -> TestAppState {
    match read_json::<TestAppState>(storage, STATE_FILE) {
        Ok(state) => state.unwrap_or_default(),
        Err(e) => {
            log::warn!("Ignoring the stored state: {e:#}");
            TestAppState::default()
        }
    }
}

/// The demo shown last, from the stored `TestAppState`; 0 when there is none, or that demo no
/// longer exists.
fn stored_demo(state: &TestAppState) -> usize {
    match state.demo {
        Some(demo) if demo < DEMOS.len() => demo,
        Some(demo) => {
            log::warn!("Ignoring the stored demo {demo}: there is no such demo");
            0
        }
        None => 0,
    }
}

/// Creates demo `index` with its settings from `state`, the engine started with `msaa`.
fn create_demo(
    assets: &dyn AssetsProvider,
    index: usize,
    state: &TestAppState,
    msaa: u32,
    dialogs: &Rc<RefCell<Dialogs>>,
) -> Result<Box<dyn Demo>> {
    let info = DEMOS
        .get(index)
        .ok_or_else(|| anyhow!("there is no demo {index}"))?;
    log::info!("Demo {index}: {}", info.name);
    let context = DemoContext {
        assets,
        settings: state.demo_settings.get(&index),
        msaa,
        next_msaa: state.max_msaa_samples.unwrap_or(msaa),
        dialogs: dialogs.clone(),
    };
    (info.create)(&context)
        .map_err(|e| e.context(format!("Cannot create demo {index} ({})", info.name)))
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::path::Path;

    use anyhow::Context;
    use cgmath::SquareMatrix;
    use feather::math::Mat4;
    use feather::object::Object;

    use super::*;
    use feather::atlas::ColorSpace;
    use feather::featherapp::SceneStats;
    use feather::mesh::Mesh;
    use feather::storageprovider::MemoryStorageProvider;

    use super::super::demo_015_city::{CityAssetsDemo, CityOptions};
    use super::super::random::Random;
    use feather::node::Node;
    use feather::scene::Culling;
    use feather::uniform::UniformValue;

    /// The assets the app gets at runtime: `resources/` plus the shaders, atlases and meshes
    /// built by `build.rs`.
    /// The app with the source assets and empty storage in memory.
    fn test_app(demo_index: Option<usize>) -> Result<TestApp> {
        TestApp::new(
            Box::new(SourceAssets),
            Box::new(MemoryStorageProvider::default()),
            Dialogs::new(),
            demo_index,
        )
    }

    struct SourceAssets;

    impl AssetsProvider for SourceAssets {
        fn get_asset(&self, name: &str) -> Result<Vec<u8>> {
            let dirs = [
                concat!(env!("CARGO_MANIFEST_DIR"), "/resources"),
                concat!(env!("OUT_DIR"), "/shaders"),
                concat!(env!("OUT_DIR"), "/atlases"),
                concat!(env!("OUT_DIR"), "/meshes"),
            ];
            let path = dirs
                .iter()
                .map(|dir| Path::new(dir).join(name))
                .find(|path| path.is_file())
                .with_context(|| format!("asset {name} not found"))?;
            std::fs::read(&path).with_context(|| format!("asset {name}"))
        }
    }

    fn demo(index: usize) -> Box<dyn Demo> {
        (DEMOS[index].create)(&DemoContext::new(&SourceAssets)).unwrap()
    }

    #[test]
    fn demos_that_stand_still_rest() {
        for index in [2, 21, 29, 33, 34, 35, 36, 38, 39, 40, 41] {
            let mut app = test_app(Some(index)).unwrap();
            app.on_resized(1280, 720).unwrap();
            // Long enough for the HUD's frame rate to be shown, if it were counted.
            let stats = FrameStats {
                scenes: vec![SceneStats::default(); 2],
                ..FrameStats::default()
            };
            for frame in 0..100 {
                app.on_update(frame as f32 / 60.0).unwrap();
                app.on_frame_stats(&stats);
                if frame > 3 {
                    assert_eq!(app.next_frame(), NextFrame::WhenNeeded, "demo {index}");
                }
            }
            assert_eq!(app.hud.get_frame_rate_text(), "at rest");
        }
    }

    #[test]
    fn a_demo_with_animations_is_not_still() {
        let mut app = test_app(Some(20)).unwrap();
        app.on_resized(1280, 720).unwrap();
        for frame in 0..60 {
            app.on_update(frame as f32 / 60.0).unwrap();
        }
        assert!(app.hud.get_frame_rate_text().ends_with(" fps"));
    }

    #[test]
    fn every_demo_loads() {
        for index in 0..DEMOS.len() {
            demo(index);
        }
    }

    #[test]
    fn every_scene_has_a_camera() {
        for index in 0..DEMOS.len() {
            let mut demo = demo(index);
            for scene in 0..demo.scene_count() {
                assert!(
                    demo.scene_at(scene).active_camera().is_some(),
                    "demo {index}, scene {scene}"
                );
            }
        }
        let mut hud = TestHud::new(&SourceAssets).unwrap();
        assert!(hud.scene().active_camera().is_some());
    }

    #[test]
    fn window_title_names_the_demo() {
        assert_eq!(
            demo_window_title(0),
            "Feather development app - 0 Viking room"
        );
        assert_eq!(demo_window_title(6), "Feather development app - 6 Vases");
        assert_eq!(
            demo_window_title(16),
            "Feather development app - 16 Bouncing balls (shadows)"
        );
    }

    #[test]
    fn viking_room_scene_loads() {
        let mut demo = demo(0);
        let scene = demo.scene();

        let room = scene.get_node(scene.find_node("Room").unwrap()).unwrap();
        assert!(room.get_mesh().is_some());
        assert!(room.get_material().is_some());
        let parent = scene.get_node(room.get_parent().unwrap()).unwrap();
        assert_eq!(parent.get_name(), Some("Scene root".to_string()));
    }

    #[test]
    fn cuboid_demo_scene_loads() {
        let mut demo = demo(1);
        let scene = demo.scene();

        // `Rotation` (spun by the demo) holds `Cube`, which has the mesh and the scale.
        let rotation = scene.find_node("Rotation").unwrap();
        let cube = scene.get_node(scene.find_node("Cube").unwrap()).unwrap();
        assert_eq!(cube.get_parent(), Some(rotation));
        assert!(cube.get_mesh().is_some());
        assert!(cube.get_material().is_some());
        assert_ne!(cube.get_transform(), Mat4::identity());
    }

    #[test]
    fn lit_cuboid_demo_inherits_the_light_from_the_root() {
        let mut demo = demo(4);
        demo.update(1.0).unwrap();
        let scene = demo.scene();
        scene.update_nodes();

        let root = scene
            .get_node(scene.find_node("Scene root").unwrap())
            .unwrap();
        let light = feather::uniform::UniformValue::Vec3(feather::math::Vec3::new(1.0, -0.5, 2.0));
        assert_eq!(root.uniforms().get("light"), Some(&light));

        let cube = scene.get_node(scene.find_node("Cube").unwrap()).unwrap();
        assert!(cube.uniforms().get("light").is_none());
        assert_eq!(cube.dynamic_uniforms().get("light"), Some(&light));
        assert!(cube.get_mesh().is_some());
        let material = scene.get_material(cube.get_material().unwrap()).unwrap();
        assert!(material.get_texture().is_some());
    }

    #[test]
    fn tennis_ball_demo_has_a_colour_texture_and_a_normal_map() {
        let mut demo = demo(22);
        let scene = demo.scene();

        let ball = scene.get_node(scene.find_node("Ball").unwrap()).unwrap();
        let mesh = scene.get_mesh(ball.get_mesh().unwrap()).unwrap();
        assert_eq!(mesh.gen_num_vertexes(), 129 * 65);
        let material = scene.get_material(ball.get_material().unwrap()).unwrap();
        let felt = scene.find_atlas("Felt").unwrap();
        let normals = scene.find_atlas("Felt normals").unwrap();
        assert_eq!(material.get_texture_at(0).unwrap().get_atlas(), felt);
        assert_eq!(material.get_texture_at(1).unwrap().get_atlas(), normals);
        assert_eq!(material.get_texture_at(2), None);
        for (atlas, color_space) in [(felt, ColorSpace::Srgb), (normals, ColorSpace::Linear)] {
            let atlas = scene.get_atlas(atlas).unwrap();
            assert_eq!((atlas.get_width(), atlas.get_height()), (2048, 1024));
            assert_eq!(atlas.get_color_space(), color_space);
        }
        let shader = scene.get_shader(material.get_shader()).unwrap();
        let samplers: Vec<_> = shader
            .get_texture_samplers()
            .iter()
            .map(|t| t.sampler.as_str())
            .collect();
        assert_eq!(samplers, ["colorMap", "normalMap"]);

        // The normal map is mostly flat felt: pointing out of the surface (blue), x and y
        // around the middle.
        let pixels = scene.get_atlas(normals).unwrap().get_pixels();
        let (mut sum, mut count) = ([0u64; 3], 0u64);
        for pixel in pixels.chunks_exact(4).step_by(97) {
            for k in 0..3 {
                sum[k] += pixel[k] as u64;
            }
            count += 1;
        }
        let mean = sum.map(|s| s / count);
        assert!(mean[2] > 230, "normals don't point outwards: {mean:?}");
        assert!(
            (118..138).contains(&mean[0]) && (118..138).contains(&mean[1]),
            "{mean:?}"
        );

        let transforms = |demo: &mut Box<dyn Demo>| {
            let scene = demo.scene();
            let node = |name| scene.get_node(scene.find_node(name).unwrap()).unwrap();
            [node("Tilt").get_transform(), node("Ball").get_transform()]
        };
        demo.update(1.0).unwrap();
        let first = transforms(&mut demo);
        demo.update(2.0).unwrap();
        let second = transforms(&mut demo);
        assert_ne!(first[0], second[0], "the axis doesn't sway");
        assert_ne!(first[1], second[1], "the ball doesn't spin");
    }

    #[test]
    fn drive_in_demo_draws_the_movie_into_its_screen() {
        let mut demo = demo(23);
        assert_eq!(demo.scene_count(), 1);
        assert_eq!(demo.texture_scene_count(), 1);

        let drive_in = demo.scene();
        let drive_in_id = drive_in.get_id();
        let screen = drive_in.find_atlas("Screen").unwrap();
        let atlas = drive_in.get_atlas(screen).unwrap();
        assert_eq!((atlas.get_width(), atlas.get_height()), (1280, 544));
        assert!(atlas.get_scene_texture().unwrap().msaa);
        // The screen shows the texture; the cars' second texture is the screen too (its light).
        fn node<'a>(scene: &'a Scene, name: &str) -> &'a feather::node::Node {
            scene.get_node(scene.find_node(name).unwrap()).unwrap()
        }
        fn material<'a>(scene: &'a Scene, name: &str) -> &'a feather::material::Material {
            let node = node(scene, name);
            scene.get_material(node.get_material().unwrap()).unwrap()
        }
        assert_eq!(
            material(drive_in, "Screen")
                .get_texture()
                .unwrap()
                .get_atlas(),
            screen
        );
        let car = material(drive_in, "Sedan");
        assert_eq!(car.get_texture_at(1).unwrap().get_atlas(), screen);
        assert_eq!(
            car.get_texture_at(0).unwrap().get_atlas(),
            drive_in.find_atlas("City").unwrap()
        );

        let (movie, target) = demo.texture_scene_at(0);
        assert_eq!(
            target,
            SceneTextureTarget {
                scene: drive_in_id,
                atlas: screen
            }
        );
        assert_ne!(movie.get_id(), drive_in_id);
        assert!(movie.find_node("Room").is_some());

        // The room turns and the camera sways.
        let room =
            |demo: &mut Box<dyn Demo>| node(demo.texture_scene_at(0).0, "Room").get_transform();
        let eye =
            |demo: &mut Box<dyn Demo>| demo.scene().active_camera().unwrap().get_eye_position();
        demo.update(1.0).unwrap();
        let (room1, eye1) = (room(&mut demo), eye(&mut demo));
        demo.update(3.0).unwrap();
        assert_ne!(room(&mut demo), room1, "the room doesn't turn");
        assert_ne!(eye(&mut demo), eye1, "the camera doesn't sway");
    }

    #[test]
    fn ribbons_demo_replaces_the_pennant_and_leaves_no_meshes() {
        let mut demo = RibbonsDemo::new(&SourceAssets).unwrap();
        demo.update(0.0).unwrap();
        let scene = demo.scene();
        for name in ["Straight", "Bend", "Vibrato", "Tremolo", "Slide"] {
            let node = scene.get_node(scene.find_node(name).unwrap()).unwrap();
            assert!(node.get_mesh().is_some(), "{name}");
        }
        let pennant = scene.find_node("Pennant").unwrap();
        let shape = |demo: &mut RibbonsDemo| {
            let scene = demo.scene();
            let mesh = scene.get_node(pennant).unwrap().get_mesh().unwrap();
            scene.get_mesh(mesh).unwrap().get_vertices().to_vec()
        };
        let (count, before) = (scene.meshes.len(), shape(&mut demo));
        for frame in 1..=10 {
            demo.update(frame as f32 * 0.1).unwrap();
        }
        assert_ne!(shape(&mut demo), before, "the pennant doesn't wave");
        assert_eq!(demo.scene().meshes.len(), count);
    }

    /// Where `point` is in an image of 1000 by 800 pixels, drawn by the scene's camera.
    fn pixel(scene: &mut Scene, point: feather::math::Vec3) -> (f32, f32) {
        let camera = scene.active_camera_mut().unwrap();
        camera.set_screen_dimention(1000, 800);
        let p = camera.get_projection() * camera.get_view() * point.extend(1.0);
        ((p.x / p.w + 1.0) * 500.0, (p.y / p.w + 1.0) * 400.0)
    }

    #[test]
    fn sound_demo_plays_slows_down_and_moves() {
        use feather_audio::Frame;
        let mut demo = SoundDemo::new(&SourceAssets).unwrap();
        demo.on_resized(1024, 768).unwrap();
        let heard = |demo: &mut SoundDemo| {
            let mut out: Vec<Frame> = vec![[0.0; 2]; 24000];
            demo.parts().0.render(&mut out);
            out.iter().any(|f| f[0].abs() > 0.05)
        };
        assert!(heard(&mut demo));
        for key in [KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit2] {
            demo.on_key_pressed(key).unwrap();
        }
        assert!(heard(&mut demo));
        assert_eq!(demo.parts().0.stats().voices, 4);
        assert_eq!(demo.parts().0.stats().clipped, 0);

        // The buttons: the first of the second row, below the waveform.
        let click = |demo: &mut SoundDemo, x: f32, y: f32| {
            demo.on_mouse_button(MouseButton::Left, true, x, y).unwrap();
            demo.on_mouse_button(MouseButton::Left, false, x, y)
                .unwrap();
        };
        for _ in 0..12 {
            click(&mut demo, 120.0, 310.0);
        }
        assert_eq!(demo.parts().2.get(), 0.2);
        assert_eq!(demo.caption(), Some("speed 20 %, low pass off"));
        demo.on_key_pressed(KeyCode::KeyL).unwrap();
        demo.on_key_pressed(KeyCode::Equal).unwrap();
        assert_eq!(demo.caption(), Some("speed 30 %, low pass on"));

        // The middle of the waveform is the middle of the phrase. What was mixed just now is
        // only about to be heard, so the position may be a little before it.
        click(&mut demo, 512.0, 100.0);
        assert!(heard(&mut demo));
        let (_, phrase, _) = demo.parts();
        let middle = phrase.sound().duration() / 2.0;
        let position = phrase.position();
        assert!((middle - 0.05..middle + 0.25).contains(&position), "{position}");

        demo.on_key_pressed(KeyCode::Space).unwrap();
        heard(&mut demo);
        demo.update(0.0).unwrap();
        assert!(demo.parts().1.is_paused());
    }

    /// Without dialogs: what the settings of an earlier run make it do.
    #[test]
    fn files_demo_opens_what_was_chosen_before() {
        use feather_files::{UserFile, UserFolder};
        let dir = std::env::temp_dir().join(format!("feather-demo-32-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Rock")).unwrap();
        std::fs::write(dir.join("saved.txt"), [b'x'; 5000]).unwrap();
        std::fs::write(dir.join("Rock").join("żółw 東.gpd"), b"song").unwrap();
        let settings = serde_json::json!({
            "opened": UserFile::from_path(dir.join("none.gpd")).unwrap(),
            "saved": UserFile::from_path(dir.join("saved.txt")).unwrap(),
            "folder": UserFolder::from_path(&dir).unwrap(),
        });
        let mut context = DemoContext::new(&SourceAssets);
        context.settings = Some(&settings);
        let mut demo = FilesDemo::new(&context).unwrap();
        assert_eq!(demo.settings(), Some(settings.clone()));
        demo.on_resized(1024, 768).unwrap();
        let mut time = 0.0;
        let mut wait_for = |demo: &mut FilesDemo, texts: &[&str]| {
            let start = Instant::now();
            loop {
                time += 1.0;
                demo.update(time).unwrap();
                let shown = demo.text();
                if texts.iter().all(|text| shown.contains(text)) {
                    break;
                }
                assert!(start.elapsed().as_secs() < 20, "{shown}");
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        let listed = "2 files in 2 folders, 5004 bytes";
        wait_for(&mut demo, &["MISSING: none.gpd", "5000 bytes in", listed]);

        // Shorter contents, then longer ones.
        demo.on_key_pressed(KeyCode::Digit6).unwrap();
        wait_for(&mut demo, &["Written, \"saved.txt\", 41 bytes"]);
        assert_eq!(std::fs::read(dir.join("saved.txt")).unwrap().len(), 41);
        demo.on_key_pressed(KeyCode::Digit6).unwrap();
        wait_for(&mut demo, &["Written, \"saved.txt\", 2200 bytes"]);
        demo.on_key_pressed(KeyCode::Digit7).unwrap();
        wait_for(&mut demo, &["Made \"Feather_ new.txt\"", "3 files in 2 folders"]);
        demo.on_key_pressed(KeyCode::Digit8).unwrap();
        wait_for(&mut demo, &["Opened: nothing yet", "Folder: none yet"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn picking_demo_finds_what_is_clicked() {
        use feather::math::Vec3;
        let mut demo = demo(29);
        demo.scene().update_nodes();
        fn click(demo: &mut Box<dyn Demo>, (x, y): (f32, f32)) -> String {
            demo.on_mouse_button(MouseButton::Left, true, x, y).unwrap();
            demo.on_mouse_button(MouseButton::Left, false, x, y)
                .unwrap();
            demo.caption().unwrap().to_string()
        }
        fn place(demo: &mut Box<dyn Demo>, name: &str, local: Vec3) -> (f32, f32) {
            let scene = demo.scene();
            let node = scene.get_node(scene.find_node(name).unwrap()).unwrap();
            let point = node.get_global_transform().unwrap() * local.extend(1.0);
            pixel(scene, point.truncate())
        }
        let color = |demo: &mut Box<dyn Demo>, name: &str| {
            let scene = demo.scene();
            let node = scene.get_node(scene.find_node(name).unwrap()).unwrap();
            node.uniforms().get("color").cloned()
        };
        let marked = |demo: &mut Box<dyn Demo>| {
            let scene = demo.scene();
            let marker = scene.find_node("Marker").unwrap();
            scene.get_node(marker).unwrap().is_visible()
        };

        let own = color(&mut demo, "Turned box");
        for _ in 0..2 {
            let at = place(&mut demo, "Turned box", Vec3::new(0.0, 0.0, 0.0));
            assert!(click(&mut demo, at).starts_with("Turned box, "));
            assert_ne!(color(&mut demo, "Turned box"), own);
            assert!(marked(&mut demo));
            // Between two of the grille's bars.
            let at = place(&mut demo, "Grille", Vec3::new(0.17, 0.0, 1.0));
            assert!(click(&mut demo, at).starts_with("Grille, "));
            assert_eq!(color(&mut demo, "Turned box"), own);
            // The floor isn't pickable.
            let at = place(&mut demo, "Floor", Vec3::new(3.8, -3.8, 0.0));
            assert_eq!(click(&mut demo, at), "click something");
            assert!(!marked(&mut demo));
            // The same again in the flat view.
            demo.on_key_pressed(KeyCode::KeyO).unwrap();
        }

        // A drag turns the camera and is no click.
        let eye =
            |demo: &mut Box<dyn Demo>| demo.scene().active_camera().unwrap().get_eye_position();
        let before = eye(&mut demo);
        let (x, y) = place(&mut demo, "Turned box", Vec3::new(0.0, 0.0, 0.0));
        demo.on_mouse_button(MouseButton::Left, true, x - 50.0, y)
            .unwrap();
        demo.on_mouse_moved(x, y).unwrap();
        demo.on_mouse_button(MouseButton::Left, false, x, y)
            .unwrap();
        assert_ne!(eye(&mut demo), before);
        assert_eq!(demo.caption(), Some("click something"));
    }

    /// How long a click takes in demo 26's city at Heavy:
    /// `cargo test --release -p testapp --lib -- --ignored --nocapture picking_in_the_city`.
    #[test]
    #[ignore = "a measurement"]
    fn picking_in_the_city() {
        let settings = serde_json::json!({ "level": "heavy" });
        let mut context = DemoContext::new(&SourceAssets);
        context.settings = Some(&settings);
        let mut demo = (DEMOS[26].create)(&context).unwrap();
        demo.update(1.0).unwrap();
        let scene = demo.scene();
        scene.update_nodes();
        let handles: Vec<usize> = scene.cameras.iter().map(|c| c.get_handle()).collect();
        for handle in handles {
            scene.set_active_camera(handle).unwrap();
            let camera = scene.active_camera_mut().unwrap();
            camera.set_screen_dimention(1600, 900);
            let name = camera.get_name().unwrap_or_default();
            let (mut times, mut hits) = (Vec::new(), 0);
            // A debug build is some 50 times slower.
            let (across, down) = if cfg!(debug_assertions) { (5, 3) } else { (16, 9) };
            for i in 0..across * down {
                let x = ((i % across) as f32 + 0.5) * 1600.0 / across as f32;
                let y = ((i / across) as f32 + 0.5) * 900.0 / down as f32;
                let start = Instant::now();
                hits += scene.pick(x, y).is_some() as i32;
                times.push(start.elapsed().as_secs_f32() * 1000.0);
            }
            times.sort_by(f32::total_cmp);
            println!(
                "{name}: {} picks, {hits} hits, median {:.2} ms, 90% under {:.2}, longest {:.2}",
                times.len(),
                times[times.len() / 2],
                times[times.len() * 9 / 10],
                times[times.len() - 1]
            );
        }
    }

    #[test]
    fn mirror_demo_reflects_the_scene_while_the_glass_is_seen() {
        let mut demo = demo(28);
        // Only the window's scene: the engine draws the mirror.
        assert_eq!((demo.scene_count(), demo.texture_scene_count()), (1, 0));
        let scene = demo.scene();
        let glass = scene.find_node("Glass").unwrap();
        let mirror = scene.mirrors().find(|m| m.get_node() == glass).unwrap().clone();
        assert_eq!(scene.mirrors().count(), 2);
        assert_eq!(Some(mirror.get_atlas()), scene.find_atlas("Reflection"));
        let glass = scene.get_node(mirror.get_node()).unwrap();
        let material = scene.get_material(glass.get_material().unwrap()).unwrap();
        assert_eq!(
            material.get_texture().unwrap().get_atlas(),
            mirror.get_atlas()
        );

        // The glass is as big as its shader is told, and the texture has its proportions.
        let atlas = scene.get_atlas(mirror.get_atlas()).unwrap();
        let half = scene
            .get_mesh(glass.get_mesh().unwrap())
            .unwrap()
            .get_bounds()
            .unwrap()
            .half_extents();
        assert_eq!((half.x * 2.0, half.y * 2.0), (2.4, 2.0));
        let aspect = atlas.get_width() as f32 / atlas.get_height() as f32;
        assert!((aspect - half.x / half.y).abs() < 1e-3);

        // Seen from the front, and for a moment on each side of the round not. The far mirror,
        // behind the camera, is seen in it: drawn before it.
        let far = scene.find_node("Far glass").unwrap();
        let far = scene.mirrors().find(|m| m.get_node() == far).unwrap().clone();
        let (mut seen, mut both) = (0, 0);
        for second in 0..40 {
            demo.update(second as f32).unwrap();
            let scene = demo.scene();
            scene.update_nodes();
            seen += scene.mirror_view(&mirror).unwrap().is_some() as i32;
            let (order, problems) = scene.seen_mirrors(&[&mirror, &far]);
            assert!(problems.is_empty());
            let order: Vec<usize> = order.iter().map(|s| s.0).collect();
            both += (order == [far.get_handle(), mirror.get_handle()]) as i32;
        }
        assert!((30..40).contains(&seen), "seen {seen} seconds of 40");
        assert!(both > 10, "the far mirror in the near one {both} seconds of 40");
    }

    #[test]
    fn drive_in_spider_demo_shows_the_spider_on_a_waving_canvas() {
        let mut demo = demo(24);
        assert_eq!(demo.texture_scene_count(), 1);
        let drive_in = demo.scene();
        let drive_in_id = drive_in.get_id();
        let screen = drive_in.find_atlas("Screen").unwrap();
        let canvas = drive_in.find_node("Canvas").unwrap();
        // The shader moves the canvas's vertices: it is never culled.
        assert!(!drive_in.get_node(canvas).unwrap().is_culled());

        // The movie is demo 19's scene: the spider, casting shadows from its shadow light.
        let (movie, target) = demo.texture_scene_at(0);
        assert_eq!(
            target,
            SceneTextureTarget {
                scene: drive_in_id,
                atlas: screen
            }
        );
        assert!(movie.get_shadow_light().is_some());
        let spider = movie.find_node("Spider").unwrap();
        let start = movie.get_node(spider).unwrap().get_transform();

        // The spider walks, and the canvas gets the time.
        demo.update(2.0).unwrap();
        let movie = demo.texture_scene_at(0).0;
        assert_ne!(movie.get_node(spider).unwrap().get_transform(), start);
        let time = demo
            .scene()
            .get_node(canvas)
            .unwrap()
            .uniforms()
            .get("time")
            .cloned();
        assert_eq!(time, Some(feather::uniform::UniformValue::Float(2.0)));
    }

    #[test]
    fn globe_demo_moves_and_spins_the_globe() {
        let mut demo = demo(5);
        let scene = demo.scene();

        let globe = scene.get_node(scene.find_node("Globe").unwrap()).unwrap();
        let mesh = scene.get_mesh(globe.get_mesh().unwrap()).unwrap();
        assert_eq!(mesh.gen_num_vertexes(), 97 * 49);
        let material = scene.get_material(globe.get_material().unwrap()).unwrap();
        let world_map = scene.find_atlas("World map").unwrap();
        assert_eq!(material.get_texture().unwrap().get_atlas(), world_map);
        let atlas = scene.get_atlas(world_map).unwrap();
        assert_eq!((atlas.get_width(), atlas.get_height()), (2048, 1024));

        let transforms = |demo: &mut Box<dyn Demo>| {
            let scene = demo.scene();
            let node = |name| scene.get_node(scene.find_node(name).unwrap()).unwrap();
            [
                node("Orbit").get_transform(),
                node("Globe").get_transform(),
                node("Moon orbit").get_transform(),
            ]
        };
        demo.update(1.0).unwrap();
        let first = transforms(&mut demo);
        demo.update(2.0).unwrap();
        let second = transforms(&mut demo);
        assert_ne!(first[0], second[0], "the globe doesn't move");
        assert_ne!(first[1], second[1], "the globe doesn't spin");
        assert_ne!(first[2], second[2], "the moon doesn't go around the globe");

        let scene = demo.scene();
        scene.update_nodes();
        let globe = scene.get_node(scene.find_node("Globe").unwrap()).unwrap();
        assert!(globe.dynamic_uniforms().get("light").is_some());
        assert!(globe.dynamic_uniforms().get("lightIntensity").is_some());

        // The moon follows the globe's path and stays at the same distance from it.
        let moon = scene.get_node(scene.find_node("Moon").unwrap()).unwrap();
        assert_eq!(
            moon.dynamic_uniforms().get("light"),
            globe.dynamic_uniforms().get("light")
        );
        let centre = |node: &feather::node::Node| {
            let m = node.get_global_transform().unwrap();
            feather::math::Vec3::new(m.w.x, m.w.y, m.w.z)
        };
        use cgmath::InnerSpace;
        let distance = (centre(moon) - centre(globe)).magnitude();
        assert!((distance - 2.1).abs() < 1e-4, "{distance}");
        let moon_material = scene.get_material(moon.get_material().unwrap()).unwrap();
        assert_eq!(
            moon_material.get_texture().unwrap().get_atlas(),
            scene.find_atlas("Moon map").unwrap()
        );
    }

    #[test]
    fn vases_have_three_shapes_own_colours_and_some_are_transparent() {
        let mut demo = demo(6);
        let scene = demo.scene();

        let vases = scene.get_node(scene.find_node("Vases").unwrap()).unwrap();
        assert_eq!(vases.get_children().len(), 12);
        let (mut meshes, mut colours, mut scales) = (Vec::new(), Vec::new(), Vec::new());
        let mut transparent = 0;
        for &vase in vases.get_children() {
            let vase = scene.get_node(vase).unwrap();
            meshes.push(vase.get_mesh().unwrap().to_string());
            colours.push(format!("{:?}", vase.uniforms().get("color").unwrap()));
            scales.push(format!(
                "{:.3}",
                vase.get_transform().x.x.hypot(vase.get_transform().x.y)
            ));
            let material = scene.get_material(vase.get_material().unwrap()).unwrap();
            let glass = material.get_name() == Some("Glass".to_string());
            assert_eq!(vase.is_transparent(), glass, "{:?}", vase.get_name());
            transparent += vase.is_transparent() as usize;
        }
        for list in [&mut meshes, &mut colours, &mut scales] {
            list.sort();
            list.dedup();
        }
        assert_eq!(meshes.len(), 3, "not 3 shapes");
        assert_eq!(colours.len(), 12, "colours are not all different");
        assert!(scales.len() >= 6, "too few sizes: {scales:?}");
        assert!(
            (3..=9).contains(&transparent),
            "{transparent} transparent vases"
        );

        // Each shape is a closed vase of height 1 standing on z = 0.
        for name in ["Classic", "Bottle", "Urn"] {
            let mesh = scene.get_mesh(scene.find_mesh(name).unwrap()).unwrap();
            assert!(mesh.gen_num_indexes() > 1000, "{name}");
        }

        // The scene turns.
        let turntable = scene.find_node("Turntable").unwrap();
        demo.update(2.0).unwrap();
        let turned = demo.scene().get_node(turntable).unwrap().get_transform();
        assert_ne!(
            turned,
            <feather::math::Mat4 as cgmath::SquareMatrix>::identity()
        );
    }

    /// World position of the origin of node `name`, after `update_nodes`.
    fn node_position(scene: &mut Scene, name: &str) -> feather::math::Vec3 {
        scene.update_nodes();
        let node = scene.get_node(scene.find_node(name).unwrap()).unwrap();
        let m = node.get_global_transform().unwrap();
        feather::math::Vec3::new(m.w.x, m.w.y, m.w.z)
    }

    #[test]
    fn walker_is_textured_from_one_atlas_and_walks() {
        use cgmath::InnerSpace;

        let mut demo = demo(7);
        let scene = demo.scene();

        // Every body part has a texture from the `Walker` atlas.
        let atlas = scene.find_atlas("Walker").unwrap();
        let names = scene.get_atlas(atlas).unwrap().get_texture_names();
        for texture in ["face", "floor", "pants", "shadow", "shirt", "shoes", "skin"] {
            assert!(names.contains(&texture), "{texture} missing from {names:?}");
        }
        assert!(scene
            .materials
            .iter()
            .all(|m| m.get_texture().map(|t| t.get_atlas()) == Some(atlas)));

        // Standing on the floor: the feet near z = 0, the head at about 1.75.
        let head = node_position(scene, "Head");
        assert!((1.4..1.9).contains(&head.z), "{head:?}");
        let ankle = node_position(scene, "LeftAnkle");
        assert!((0.0..0.15).contains(&ankle.z), "{ankle:?}");

        // Half a cycle later the legs have swapped: the left foot was in front, now the
        // right one is.
        let forward = |demo: &mut Box<dyn Demo>, time: f32| {
            demo.update(time).unwrap();
            let scene = demo.scene();
            let hips = node_position(scene, "Hips");
            let walker = scene.get_node(scene.find_node("Walker").unwrap()).unwrap();
            let m = walker.get_transform();
            let facing = feather::math::Vec3::new(m.y.x, m.y.y, m.y.z);
            let left = (node_position(scene, "LeftAnkle") - hips).dot(facing);
            let right = (node_position(scene, "RightAnkle") - hips).dot(facing);
            (left, right)
        };
        let (left, right) = forward(&mut demo, 0.0);
        assert!(left > right + 0.2, "left {left}, right {right}");
        let (left, right) = forward(&mut demo, 0.55);
        assert!(right > left + 0.2, "left {left}, right {right}");

        // It moves along the circle, facing where it goes.
        let start = node_position(demo.scene(), "Walker");
        demo.update(1.0).unwrap();
        let later = node_position(demo.scene(), "Walker");
        demo.update(1.01).unwrap();
        let next = node_position(demo.scene(), "Walker");
        assert!((later - start).magnitude() > 0.5);
        let scene = demo.scene();
        let m = scene
            .get_node(scene.find_node("Walker").unwrap())
            .unwrap()
            .get_transform();
        let facing = feather::math::Vec3::new(m.y.x, m.y.y, m.y.z);
        assert!((next - later).normalize().dot(facing) > 0.99);
    }

    #[test]
    fn spider_walks_with_alternating_legs() {
        use cgmath::InnerSpace;

        let mut demo = demo(8);
        {
            let scene = demo.scene();
            for leg in ["L1", "L2", "L3", "L4", "R1", "R2", "R3", "R4"] {
                for bone in ["Hip", "Femur", "Knee", "Ankle"] {
                    assert!(
                        scene.find_node(&format!("{leg}{bone}")).is_some(),
                        "{leg}{bone}"
                    );
                }
            }
            let atlas = scene.find_atlas("Spider").unwrap();
            assert!(scene
                .materials
                .iter()
                .all(|m| m.get_texture().map(|t| t.get_atlas()) == Some(atlas)));
        }

        // The tip of a leg: the end of its tarsus, 0.32 along the ankle bone's +X.
        let tip_height = |scene: &mut Scene, leg: &str| {
            scene.update_nodes();
            let ankle = scene.find_node(&format!("{leg}Ankle")).unwrap();
            let ankle = scene.get_node(ankle).unwrap();
            let tip = ankle.get_global_transform().unwrap()
                * feather::math::Vec4::new(0.32, 0.0, 0.0, 1.0);
            tip.z
        };
        // Through the cycle (1 s), the spider always stands on at least three feet, with
        // feet down on both sides; every leg lifts at some point, and legs that step in
        // different groups (like the two front legs) are not up together.
        let legs = ["L1", "L2", "L3", "L4", "R1", "R2", "R3", "R4"];
        let mut lifted = [false; 8];
        for step in 0..40 {
            demo.update(step as f32 * 0.025).unwrap();
            let scene = demo.scene();
            let tips: Vec<f32> = legs.iter().map(|l| tip_height(scene, l)).collect();
            let down: Vec<&str> = legs
                .iter()
                .zip(&tips)
                .filter(|(_, &z)| z < 0.06)
                .map(|(l, _)| *l)
                .collect();
            assert!(
                down.len() >= 3,
                "step {step}: only {down:?} on the floor: {tips:?}"
            );
            assert!(
                down.iter().any(|l| l.starts_with('L')),
                "step {step}: {tips:?}"
            );
            assert!(
                down.iter().any(|l| l.starts_with('R')),
                "step {step}: {tips:?}"
            );
            assert!(
                !(tips[0] > 0.08 && tips[4] > 0.08),
                "step {step}: both front legs up"
            );
            for (up, &z) in lifted.iter_mut().zip(&tips) {
                *up |= z > 0.08;
            }
            // Feet never go far into the floor.
            assert!(tips.iter().all(|&z| z > -0.05), "step {step}: {tips:?}");
        }
        assert!(
            lifted.iter().all(|&up| up),
            "not every leg lifts: {lifted:?}"
        );

        // It moves along the circle.
        let position = |demo: &mut Box<dyn Demo>| {
            let scene = demo.scene();
            let spider = scene.find_node("Spider").unwrap();
            let m = scene.get_node(spider).unwrap().get_transform();
            feather::math::Vec3::new(m.w.x, m.w.y, m.w.z)
        };
        demo.update(0.0).unwrap();
        let start = position(&mut demo);
        demo.update(1.0).unwrap();
        assert!((position(&mut demo) - start).magnitude() > 0.5);
    }

    /// Checks that `Plates` holds a plate per texture of atlas `Plates`, each with its own
    /// material showing its own texture, drawn with `shader`.
    fn check_plates(scene: &Scene, shader: &str) {
        let atlas_handle = scene.find_atlas("Plates").unwrap();
        let atlas = scene.get_atlas(atlas_handle).unwrap();
        let names = atlas.get_texture_names();
        assert_eq!(names.len(), 16, "{names:?}");

        // Every plate hangs from `Plates`, with its own material showing its own texture.
        let plates = scene.find_node("Plates").unwrap();
        assert_eq!(scene.get_node(plates).unwrap().get_children().len(), 16);
        let mut rects = Vec::new();
        for name in &names {
            let node = scene.get_node(scene.find_node(name).unwrap()).unwrap();
            assert_eq!(node.get_parent(), Some(plates));
            assert!(node.get_mesh().is_some());
            let material = scene.get_material(node.get_material().unwrap()).unwrap();
            let texture = *material.get_texture().unwrap();
            assert_eq!(texture.get_atlas(), atlas_handle);
            assert_eq!(Some(texture), atlas.get_texture(name));
            assert!(texture.get_u_min() < texture.get_u_max());
            assert!(texture.get_v_min() < texture.get_v_max());
            rects.push(format!("{texture:?}"));
        }
        rects.sort();
        rects.dedup();
        assert_eq!(rects.len(), 16);

        let shader = scene
            .get_shader(scene.find_shader(shader).unwrap())
            .unwrap();
        let rect = shader.get_texture_samplers()[0].rect.as_ref().unwrap();
        assert_eq!(rect.umin, "umin");
        assert_eq!(rect.vmax, "vmax");
    }

    #[test]
    fn atlas_demo_has_a_plate_per_atlas_texture() {
        let mut demo = demo(2);
        let scene = demo.scene();
        check_plates(scene, "Textured");

        // Nothing moves.
        let plate = scene.find_node("plate_07").unwrap();
        let before = scene.get_node(plate).unwrap().get_transform();
        demo.update(3.0).unwrap();
        assert_eq!(
            demo.scene().get_node(plate).unwrap().get_transform(),
            before
        );
    }

    #[test]
    fn waving_atlas_demo_has_a_plate_per_atlas_texture() {
        let mut demo = demo(3);
        let scene = demo.scene();
        check_plates(scene, "Waving");
        for name in scene
            .get_atlas(scene.find_atlas("Plates").unwrap())
            .unwrap()
            .get_texture_names()
        {
            let node = scene.get_node(scene.find_node(name).unwrap()).unwrap();
            for uniform in ["phase", "speed", "strength"] {
                assert!(node.uniforms().contains(uniform), "{name}: {uniform}");
            }
        }
    }

    #[test]
    fn waving_atlas_demo_passes_the_time_to_the_plates() {
        let mut demo = demo(3);
        demo.update(2.5).unwrap();
        let scene = demo.scene();
        scene.update_nodes();
        let plate = scene
            .get_node(scene.find_node("plate_07").unwrap())
            .unwrap();
        assert_eq!(
            plate.dynamic_uniforms().get("time"),
            Some(&feather::uniform::UniformValue::Float(2.5))
        );
    }

    #[test]
    fn text_demo_shows_texts_and_updates_the_clock() {
        let mut demo = demo(9);
        let scene = demo.scene();

        // Every character of the font creator's default set is in both fonts.
        for name in ["Regular", "Bold"] {
            let atlas = scene.get_atlas(scene.find_atlas(name).unwrap()).unwrap();
            for c in "Aaż’…".chars() {
                assert!(atlas.has_texture(&(c as u32).to_string()), "{name}: {c}");
            }
        }

        let texts = scene.get_node(scene.find_node("Texts").unwrap()).unwrap();
        assert_eq!(texts.get_children().len(), 8);
        let wave = scene.find_node("Wave").unwrap();
        for &text in texts.get_children().iter().filter(|&&t| t != wave) {
            let node = scene.get_node(text).unwrap();
            assert!(node.is_transparent(), "{:?}", node.get_name());
            assert!(node.get_mesh().is_some(), "{:?}", node.get_name());
        }

        // The wave has a node per letter, sharing one mesh, each in its own colour and moving.
        let letters: Vec<usize> = scene
            .get_node(wave)
            .unwrap()
            .get_children()
            .iter()
            .copied()
            .collect();
        assert_eq!(
            letters.len(),
            "Anodeperletter:eachonemovesonitsown".chars().count()
        );
        assert_eq!(scene.get_node(wave).unwrap().get_mesh(), None);
        let meshes: std::collections::HashSet<_> = letters
            .iter()
            .map(|&l| scene.get_node(l).unwrap().get_mesh().unwrap())
            .collect();
        assert_eq!(meshes.len(), 1);
        let colours: std::collections::HashSet<String> = letters
            .iter()
            .map(|&l| format!("{:?}", scene.get_node(l).unwrap().uniforms().get("color")))
            .collect();
        assert!(colours.len() > 10, "{} colours", colours.len());
        let before = scene.get_node(letters[0]).unwrap().get_transform();
        demo.update(0.3).unwrap();
        assert_ne!(
            demo.scene().get_node(letters[0]).unwrap().get_transform(),
            before
        );
        let scene = demo.scene();
        let floor_text = scene
            .get_node(scene.find_node("Floor text").unwrap())
            .unwrap();
        let floor_mesh = scene.get_mesh(floor_text.get_mesh().unwrap()).unwrap();
        assert!(
            floor_mesh.get_vertices().iter().all(|v| v.pos.y == 0.0),
            "not in the XZ plane"
        );

        // The clock's mesh is replaced when its text changes, and the old one removed.
        let clock = scene.find_node("Clock").unwrap();
        let mesh = |demo: &mut Box<dyn Demo>| demo.scene().get_node(clock).unwrap().get_mesh();
        let meshes = scene.meshes.iter().count();
        let first = mesh(&mut demo);
        demo.update(0.32).unwrap();
        assert_eq!(mesh(&mut demo), first);
        demo.update(1.25).unwrap();
        assert!(mesh(&mut demo).is_some());
        assert_eq!(demo.scene().meshes.iter().count(), meshes);
        let turntable = demo.scene().find_node("Turntable").unwrap();
        let turned = demo.scene().get_node(turntable).unwrap().get_transform();
        demo.update(2.0).unwrap();
        assert_ne!(
            demo.scene().get_node(turntable).unwrap().get_transform(),
            turned
        );
    }

    #[test]
    fn crawl_never_ends_and_cleans_up_after_itself() {
        let mut demo = demo(10);
        let episodes = |scene: &Scene| {
            let crawl = scene.get_node(scene.find_node("Crawl").unwrap()).unwrap();
            let mut names: Vec<String> = crawl
                .get_children()
                .iter()
                .map(|&e| scene.get_node(e).unwrap().get_name().unwrap())
                .collect();
            names.sort();
            names
        };
        assert_eq!(episodes(demo.scene()), ["Episode 1"]);
        let stars = demo.scene().find_node("Stars").unwrap();
        assert!(demo.scene().get_node(stars).unwrap().get_mesh().is_some());

        // Ten minutes, two updates a second (advancing animations and building mesh buffers as
        // the engine would).
        let mut most = (0, 0, 0);
        for step in 1..=1200 {
            let time = step as f32 * 0.5;
            demo.update(time).unwrap();
            let scene = demo.scene();
            scene.advance_animations_to(time);
            scene.build_missing_mesh_buffers().unwrap();
            let counts = (
                scene.nodes.iter().count(),
                scene.meshes.iter().count(),
                scene.buffers.iter().count(),
            );
            most = (
                most.0.max(counts.0),
                most.1.max(counts.1),
                most.2.max(counts.2),
            );
        }
        let names = episodes(demo.scene());
        assert!(!names.contains(&"Episode 1".to_string()), "{names:?}");
        let newest: u32 = names
            .iter()
            .map(|n| n["Episode ".len()..].parse::<u32>().unwrap())
            .max()
            .unwrap();
        assert!(newest > 10, "only {newest} episodes in ten minutes");
        // Old episodes are removed: a few episodes' worth of objects at most.
        assert!(most.0 < 40 && most.1 < 20 && most.2 < 20, "{most:?}");
        // One animation per episode on screen.
        assert_eq!(demo.scene().animation_count(), names.len());
    }

    #[test]
    fn overlay_demo_draws_two_scenes_with_their_own_cameras() {
        let mut demo = demo(11);
        assert_eq!(demo.scene_count(), 2);
        let (room, overlay) = (demo.scene_at(0).get_id(), demo.scene_at(1).get_id());
        assert_ne!(room, overlay);
        assert!(demo.scene_at(0).find_node("Room").is_some());

        // The overlay's flat camera: no perspective, the view is the identity.
        let camera = demo.scene_at(1).active_camera_mut().unwrap();
        camera.set_screen_dimention(1024, 768);
        assert_eq!(camera.get_view(), <Mat4 as SquareMatrix>::identity());

        // The right-hand group follows the window's width.
        demo.update(0.0).unwrap();
        let right = demo.scene_at(1).find_node("Right").unwrap();
        let x = |demo: &mut Box<dyn Demo>| {
            demo.scene_at(1)
                .get_node(right)
                .unwrap()
                .get_transform()
                .w
                .x
        };
        assert_eq!(x(&mut demo), 1024.0 - 20.0);
        demo.scene_at(1)
            .active_camera_mut()
            .unwrap()
            .set_screen_dimention(1536, 768);
        demo.update(0.1).unwrap();
        assert_eq!(x(&mut demo), 1536.0 - 20.0);

        // Scene 0 is demo 0's room, spinning.
        let room_node = demo.scene_at(0).find_node("Room").unwrap();
        let before = demo
            .scene_at(0)
            .get_node(room_node)
            .unwrap()
            .get_transform();
        demo.update(5.0).unwrap();
        assert_ne!(
            demo.scene_at(0)
                .get_node(room_node)
                .unwrap()
                .get_transform(),
            before
        );
    }

    #[test]
    fn overlay_demo_slides_and_fades_its_panels_in() {
        use super::super::demo_011_overlay::{INTRO_DURATION, INTRO_OFFSET, INTRO_RIGHT_DELAY};
        let mut demo = demo(11);
        let overlay = demo.scene_at(1);
        let node = |scene: &Scene, name: &str| scene.find_node(name).unwrap();
        let (left, right) = (node(overlay, "Left"), node(overlay, "Right slide"));
        let (panel, image) = (node(overlay, "Info panel"), node(overlay, "Image"));
        let x = |scene: &Scene, n| scene.get_node(n).unwrap().get_transform().w.x;
        let alpha = |scene: &Scene| match scene.get_node(panel).unwrap().uniforms().get("color") {
            Some(feather::uniform::UniformValue::Vec4(c)) => c.w,
            other => panic!("{other:?}"),
        };
        let opacity = |scene: &Scene| match scene.get_node(image).unwrap().uniforms().get("opacity")
        {
            Some(feather::uniform::UniformValue::Float(o)) => *o,
            other => panic!("{other:?}"),
        };

        // Both sides start hidden, off their places.
        overlay.advance_animations_to(0.0);
        assert_eq!(x(overlay, left), -INTRO_OFFSET);
        assert_eq!(x(overlay, right), INTRO_OFFSET);
        assert_eq!(alpha(overlay), 0.0);
        assert_eq!(opacity(overlay), 0.0);

        // Halfway through the left's intro, eased out: more than half of the way. The right
        // side hasn't started.
        overlay.advance_animations_to(INTRO_DURATION / 2.0);
        let left_x = x(overlay, left);
        assert!(-INTRO_OFFSET / 2.0 < left_x && left_x < 0.0, "{left_x}");
        assert!(alpha(overlay) > 0.72 / 2.0 && alpha(overlay) < 0.72);
        assert_eq!(x(overlay, right), INTRO_OFFSET);

        // At the end, everything is in place and as loaded, and the animations are gone.
        let mut time = INTRO_DURATION / 2.0;
        while time < INTRO_RIGHT_DELAY + INTRO_DURATION + 0.1 {
            time += 1.0 / 60.0;
            overlay.advance_animations_to(time);
        }
        assert_eq!(x(overlay, left), 0.0);
        assert_eq!(x(overlay, right), 0.0);
        assert!((alpha(overlay) - 0.72).abs() < 1e-6);
        assert_eq!(opacity(overlay), 1.0);
        assert_eq!(overlay.animation_count(), 0);
    }

    #[test]
    fn shadows_demo_has_casters_and_a_moving_sun() {
        let mut demo = demo(13);
        let scene = demo.scene();
        scene.build_missing_mesh_buffers().unwrap();
        scene.update_nodes();

        // Everything but the floor casts a shadow; the floor receives them.
        let casters: Vec<String> = scene
            .draw_items(None)
            .iter()
            .filter(|item| item.casts_shadow)
            .map(|item| scene.get_node(item.node).unwrap().get_name().unwrap())
            .collect();
        assert_eq!(casters.len(), 8 + 3 + 2, "{casters:?}");
        assert!(!casters.contains(&"Floor".to_string()));

        // The shader takes the light's matrix and the shadow map from the engine.
        let shader = scene.get_shader(scene.find_shader("Lit").unwrap()).unwrap();
        assert_eq!(
            shader.get_uniform_shadow_matrix_name(),
            Some("lightViewProj")
        );
        assert_eq!(shader.get_shadow_map_sampler_name(), Some("shadowMap"));

        // The sun moves, with the lighting's direction towards it.
        let sun = |demo: &mut Box<dyn Demo>| {
            let scene = demo.scene();
            let light = *scene.get_shadow_light().unwrap();
            let root = scene
                .get_node(scene.find_node("Scene root").unwrap())
                .unwrap();
            (light, root.uniforms().get("light").cloned())
        };
        let (before, toward_before) = sun(&mut demo);
        demo.update(3.0).unwrap();
        let (after, toward_after) = sun(&mut demo);
        assert_ne!(before.view_projection, after.view_projection);
        assert_ne!(toward_before, toward_after);
        assert_eq!(after.map_size, before.map_size);
    }

    #[test]
    fn simple_shadow_demo_has_a_figure_casting_on_a_floor() {
        let mut demo = demo(12);
        let scene = demo.scene();
        scene.build_missing_mesh_buffers().unwrap();
        scene.update_nodes();

        assert!(scene.get_shadow_light().is_some());
        let items = scene.draw_items(None);
        assert_eq!(items.len(), 2);
        let node = |name| scene.get_node(scene.find_node(name).unwrap()).unwrap();
        assert!(node("Human").casts_shadow());
        assert!(!node("Floor").casts_shadow());

        // The figure stands on the floor, about as tall as a person.
        let human = scene.get_mesh(node("Human").get_mesh().unwrap()).unwrap();
        let heights = human.get_vertices().iter().map(|v| v.pos.z);
        let (low, high) = heights.fold((f32::MAX, f32::MIN), |(l, h), z| (l.min(z), h.max(z)));
        assert!(
            low.abs() < 1e-3 && (1.6..1.9).contains(&high),
            "{low}..{high}"
        );

        // Nothing moves.
        let before = node("Human").get_transform();
        demo.update(5.0).unwrap();
        let scene = demo.scene();
        assert_eq!(
            scene
                .get_node(scene.find_node("Human").unwrap())
                .unwrap()
                .get_transform(),
            before
        );
    }

    #[test]
    fn city_demo_is_busy_textured_and_casts_shadows() {
        let mut demo = demo(14);
        let scene = demo.scene();
        scene.build_missing_mesh_buffers().unwrap();
        scene.update_nodes();

        // Every drawn thing but the sky is textured and casts a shadow.
        let sky = scene.find_node("Sky").unwrap();
        let items = scene.draw_items(None);
        assert!(items.len() > 500, "{} draws", items.len());
        for item in items.iter().filter(|i| i.node != sky) {
            let node = scene.get_node(item.node).unwrap();
            assert!(item.casts_shadow, "{:?} casts no shadow", node.get_name());
            let material = scene.get_material(item.material).unwrap();
            assert!(
                material.get_texture().is_some(),
                "{:?} has no texture",
                material.get_name()
            );
        }
        assert!(scene.get_shadow_light().is_some());
        let count = |name: &str| {
            let group = scene.find_node(name).unwrap();
            scene.get_node(group).unwrap().get_children().len()
        };
        assert!(count("Cars") >= 100, "{} cars", count("Cars"));
        assert!(count("People") >= 100, "{} people", count("People"));

        // Over a few seconds, cars and people move, and so does the camera.
        let positions = |demo: &mut Box<dyn Demo>, group: &str| -> Vec<Mat4> {
            let scene = demo.scene();
            let group = scene.get_node(scene.find_node(group).unwrap()).unwrap();
            let mut nodes: Vec<usize> = group.get_children().iter().copied().collect();
            nodes.sort();
            nodes
                .iter()
                .map(|&n| scene.get_node(n).unwrap().get_transform())
                .collect()
        };
        let (cars, people) = (positions(&mut demo, "Cars"), positions(&mut demo, "People"));
        let view = demo.scene().active_camera().unwrap().get_view();
        for step in 1..=60 {
            demo.update(step as f32 * 0.05).unwrap();
        }
        let moved = |before: &[Mat4], after: &[Mat4]| {
            before.iter().zip(after).filter(|(a, b)| a != b).count()
        };
        let cars_after = positions(&mut demo, "Cars");
        assert!(
            moved(&cars, &cars_after) > cars.len() / 2,
            "cars don't move"
        );
        assert_eq!(
            moved(&people, &positions(&mut demo, "People")),
            people.len()
        );
        assert_ne!(demo.scene().active_camera().unwrap().get_view(), view);
        // The frame rate is the test app's HUD, not a scene of the demo.
        assert_eq!(demo.scene_count(), 1);
    }

    #[test]
    fn city_demo_cuts_between_its_cameras() {
        use super::super::demo_014_city::{INTERSECTION_SHOT, STREET_SHOT};
        let mut demo = demo(14);
        let scene = demo.scene();
        let street = scene.find_camera("Street").unwrap();
        let intersection = scene.find_camera("Intersection").unwrap();
        let shadow_centre = |scene: &Scene| scene.get_shadow_light().unwrap().view_projection;

        scene.advance_animations_to(0.0);
        assert_eq!(scene.active_camera_handle(), Some(street));
        let street_shadows = shadow_centre(scene);

        // The cut to the intersection takes the shadows along.
        scene.advance_animations_to(STREET_SHOT + 1.0);
        assert_eq!(scene.active_camera_handle(), Some(intersection));
        assert_ne!(shadow_centre(scene), street_shadows);

        scene.advance_animations_to(STREET_SHOT + INTERSECTION_SHOT + 1.0);
        assert_eq!(scene.active_camera_handle(), Some(street));
    }

    /// The nodes under `node` (itself included) named `name`.
    fn named_below(scene: &Scene, node: usize, name: &str) -> Option<usize> {
        let n = scene.get_node(node)?;
        if n.get_name().as_deref() == Some(name) {
            return Some(node);
        }
        n.get_children()
            .iter()
            .find_map(|&child| named_below(scene, child, name))
    }

    /// Where `point`, in node `node`'s frame, is.
    fn world_point(
        scene: &Scene,
        node: usize,
        point: feather::math::Vec3,
    ) -> feather::math::Vec3 {
        let m = scene.get_node(node).unwrap().get_global_transform().unwrap();
        (m * point.extend(1.0)).truncate()
    }

    #[test]
    fn city_people_walk_on_bones_without_sliding() {
        use super::super::demo_015_city::CURB;
        use cgmath::InnerSpace;
        use feather::math::Vec3;
        use std::collections::HashMap;
        let mut demo = demo(15);
        let people: Vec<usize> = {
            let scene = demo.scene();
            let group = scene.find_node("People").unwrap();
            let mut people: Vec<usize> =
                scene.get_node(group).unwrap().get_children().iter().copied().collect();
            people.sort();
            people
        };
        assert_eq!(people.len(), 125);
        // A root and its 11 parts (bones) each.
        let parts = [
            "Hips", "LeftShoulder", "LeftElbow", "LeftHip", "LeftKnee", "LeftAnkle",
            "RightShoulder", "RightElbow", "RightHip", "RightKnee", "RightAnkle",
        ];
        for &person in &people {
            for part in parts {
                assert!(named_below(demo.scene(), person, part).is_some(), "no {part}");
            }
        }
        // Their soles: always one on the ground, and a point on the ground stays where it is
        // (but as they turn round a corner).
        let soles = [Vec3::new(-0.06, 0.0, -0.051), Vec3::new(0.18, 0.0, -0.051)];
        let mut planted: HashMap<(usize, usize, usize), Vec3> = HashMap::new();
        let mut headings = HashMap::new();
        let (mut worst_slide, mut lowest, mut highest) = (0.0f32, f32::MAX, f32::MIN);
        let knee = named_below(demo.scene(), people[0], "LeftKnee").unwrap();
        let mut knees = Vec::new();
        for step in 1..=240 {
            demo.update(step as f32 / 120.0).unwrap();
            let scene = demo.scene();
            scene.update_nodes();
            knees.push(scene.get_node(knee).unwrap().get_transform());
            for (index, &person) in people.iter().enumerate().take(50) {
                let root = scene.get_node(person).unwrap().get_global_transform().unwrap();
                let heading = root.x.y.atan2(root.x.x);
                let turned = headings
                    .insert(index, heading)
                    .is_some_and(|before: f32| (heading - before).abs() > 1e-4);
                let mut low = f32::MAX;
                for (foot, name) in ["LeftAnkle", "RightAnkle"].into_iter().enumerate() {
                    let ankle = named_below(scene, person, name).unwrap();
                    for (k, &sole) in soles.iter().enumerate() {
                        let p = world_point(scene, ankle, sole);
                        low = low.min(p.z);
                        let key = (index, foot, k);
                        if p.z < CURB + 0.006 && !turned {
                            let start = *planted.entry(key).or_insert(p);
                            worst_slide = worst_slide.max((p - start).truncate().magnitude());
                        } else {
                            planted.remove(&key);
                        }
                    }
                }
                lowest = lowest.min(low - CURB);
                highest = highest.max(low - CURB);
            }
        }
        assert!(worst_slide < 0.03, "a sole slides {worst_slide} m");
        assert!(lowest > -0.01 && highest < 0.01, "soles {lowest}..{highest} m off the ground");
        // The knees bend and straighten.
        assert!(knees.windows(2).filter(|w| w[0] != w[1]).count() > 200);
    }

    #[test]
    fn city_people_stop_at_shop_windows_with_behaviours() {
        let options = CityOptions {
            behaviours: true,
            ..CityOptions::default()
        };
        let mut demo =
            CityAssetsDemo::with_options(&SourceAssets, Random::from_seed(1), options).unwrap();
        let roots = |demo: &mut CityAssetsDemo| -> Vec<Mat4> {
            let scene = demo.scene();
            let group = scene.find_node("People").unwrap();
            let mut children: Vec<usize> =
                scene.get_node(group).unwrap().get_children().iter().copied().collect();
            children.sort();
            children
                .iter()
                .map(|&n| scene.get_node(n).unwrap().get_transform())
                .collect()
        };
        // Over 40 s, most of the window shoppers (60 %) stop, stand still and walk on.
        let mut before = roots(&mut demo);
        let mut stood = vec![false; before.len()];
        let mut walked_after = vec![false; before.len()];
        for step in 1..=400 {
            demo.update(step as f32 * 0.1).unwrap();
            let now = roots(&mut demo);
            for (k, (a, b)) in before.iter().zip(&now).enumerate() {
                if a == b {
                    stood[k] = true;
                } else if stood[k] {
                    walked_after[k] = true;
                }
            }
            before = now;
        }
        let stopped = stood.iter().filter(|&&s| s).count();
        let went_on = walked_after.iter().filter(|&&w| w).count();
        assert!((30..=100).contains(&stopped), "{stopped} stopped");
        assert!(went_on > stopped / 2, "{went_on} of {stopped} walked on");
        // Without the behaviours, nobody stops.
        let mut plain = CityAssetsDemo::with_options(
            &SourceAssets,
            Random::from_seed(1),
            CityOptions::default(),
        )
        .unwrap();
        let mut before = roots(&mut plain);
        for step in 1..=100 {
            plain.update(step as f32 * 0.1).unwrap();
            let now = roots(&mut plain);
            assert!(before.iter().zip(&now).all(|(a, b)| a != b));
            before = now;
        }
    }

    #[test]
    fn city_assets_demo_switches_cameras_on_taps() {
        let mut demo = demo(15);
        demo.on_resized(1000, 800).unwrap();
        demo.update(0.5).unwrap();
        let active = |demo: &mut Box<dyn Demo>| demo.scene().active_camera_handle().unwrap();
        let camera = |demo: &mut Box<dyn Demo>, name: &str| demo.scene().find_camera(name).unwrap();
        assert_eq!(active(&mut demo), camera(&mut demo, "Street"));
        assert_eq!(demo.caption(), Some("Street"));

        // Only the left button's.
        demo.on_click(a_click(MouseButton::Right, 1)).unwrap();
        assert_eq!(demo.caption(), Some("Street"));
        for name in ["Crossroads", "Chase", "Above", "Street", "Crossroads"] {
            demo.on_click(a_click(MouseButton::Left, 1)).unwrap();
            assert_eq!(demo.caption(), Some(name));
            assert_eq!(active(&mut demo), camera(&mut demo, name));
        }

        // The chase camera stays behind its car, in the city, as it drives.
        demo.on_click(a_click(MouseButton::Left, 1)).unwrap();
        assert_eq!(demo.caption(), Some("Chase"));
        let mut time = 0.5;
        while time < 60.0 {
            time += 1.0 / 30.0;
            demo.update(time).unwrap();
            let scene = demo.scene();
            let eye = scene.active_camera().unwrap().get_eye_position();
            assert!(
                eye.x.abs().max(eye.y.abs()) < 125.0 + 20.0,
                "{time}: {eye:?}"
            );
            assert!((eye.z - 4.0).abs() < 1e-3);
        }
    }

    #[test]
    fn city_assets_demo_loads_objs_and_moves() {
        let mut demo = demo(15);
        let scene = demo.scene();
        scene.build_missing_mesh_buffers().unwrap();
        scene.update_nodes();

        let sky = scene.find_node("Sky").unwrap();
        let items = scene.draw_items(None);
        assert!(items.len() > 500, "{} draws", items.len());
        for item in items.iter().filter(|i| i.node != sky) {
            let node = scene.get_node(item.node).unwrap();
            assert!(item.casts_shadow, "{:?} casts no shadow", node.get_name());
            let material = scene.get_material(item.material).unwrap();
            assert!(
                material.get_texture().is_some(),
                "{:?} has no texture",
                material.get_name()
            );
        }
        assert!(scene.get_shadow_light().is_some());
        let count = |name: &str| {
            let group = scene.find_node(name).unwrap();
            scene.get_node(group).unwrap().get_children().len()
        };
        assert!(count("Cars") >= 100, "{} cars", count("Cars"));
        assert!(count("People") >= 100, "{} people", count("People"));

        let positions = |demo: &mut Box<dyn Demo>, group: &str| -> Vec<Mat4> {
            let scene = demo.scene();
            let group = scene.get_node(scene.find_node(group).unwrap()).unwrap();
            let mut nodes: Vec<usize> = group.get_children().iter().copied().collect();
            nodes.sort();
            nodes
                .iter()
                .map(|&n| scene.get_node(n).unwrap().get_transform())
                .collect()
        };
        let cars = positions(&mut demo, "Cars");
        let view = demo.scene().active_camera().unwrap().get_view();
        for step in 1..=60 {
            demo.update(step as f32 * 0.05).unwrap();
        }
        let cars_after = positions(&mut demo, "Cars");
        let moved = cars.iter().zip(&cars_after).filter(|(a, b)| a != b).count();
        assert!(moved > cars.len() / 2, "cars don't move");
        assert_ne!(demo.scene().active_camera().unwrap().get_view(), view);
        assert_eq!(demo.scene_count(), 1);
    }

    /// The city benchmark with `settings` (JSON), as the app would create it.
    fn city_benchmark(settings: serde_json::Value) -> CityBenchmarkDemo {
        let context = DemoContext {
            settings: Some(&settings),
            ..DemoContext::new(&SourceAssets)
        };
        CityBenchmarkDemo::new(&context).unwrap()
    }

    fn children(scene: &Scene, name: &str) -> usize {
        let group = scene.find_node(name).unwrap();
        scene.get_node(group).unwrap().get_children().len()
    }

    /// Only a run is uncapped, and not on a phone.
    #[test]
    fn city_benchmark_is_uncapped_during_a_run() {
        let watched = city_benchmark(serde_json::json!({ "level": "light" }));
        assert_eq!(watched.frame_pacing(), FramePacing::Display);
        let mut run =
            city_benchmark(serde_json::json!({ "level": "light", "start_run": true }));
        assert_eq!(run.frame_pacing(), FramePacing::Uncapped);
        run.on_key_pressed(KeyCode::KeyB).unwrap();
        assert_eq!(run.frame_pacing(), FramePacing::Display);
    }

    #[test]
    fn city_benchmark_free_camera_is_flown_by_the_user() {
        use cgmath::InnerSpace;
        use feather::featherapp::{Zoom, ZoomPhase};
        use feather::math::Point3;
        let mut demo = city_benchmark(serde_json::json!({"level": "light", "extras": false}));
        demo.on_resized(1000, 800).unwrap();
        let eye = |demo: &mut CityBenchmarkDemo| -> Point3 {
            demo.scene().active_camera().unwrap().get_eye_position()
        };
        let forward = |demo: &mut CityBenchmarkDemo| {
            let camera = demo.scene().active_camera().unwrap();
            (camera.get_target_position() - camera.get_eye_position()).normalize()
        };
        let mut time = 0.0;
        let mut run = |demo: &mut CityBenchmarkDemo, seconds: f32| {
            for _ in 0..(seconds * 20.0) as usize {
                time += 0.05;
                demo.update(time).unwrap();
            }
        };
        run(&mut demo, 0.5);
        let settings = demo.settings();
        // `F`: the free camera, where the street camera was.
        let street = eye(&mut demo);
        demo.on_key_pressed(KeyCode::KeyF).unwrap();
        assert_eq!(demo.caption(), Some("Free"));
        assert!((eye(&mut demo) - street).magnitude() < 0.01);
        // Holding `W` a second flies it about 8 m where it looks; `W` doesn't switch the rooms.
        let (start, ahead) = (eye(&mut demo), forward(&mut demo));
        demo.on_key_pressed(KeyCode::KeyW).unwrap();
        run(&mut demo, 1.0);
        demo.on_key_released(KeyCode::KeyW).unwrap();
        let flown = eye(&mut demo) - start;
        assert!((6.5..8.5).contains(&flown.dot(ahead)), "{flown:?}");
        assert_eq!(demo.settings(), settings);
        assert!(demo.take_actions().is_empty());
        // Let go, it stops.
        run(&mut demo, 0.5);
        let stopped = eye(&mut demo);
        run(&mut demo, 0.5);
        assert!((eye(&mut demo) - stopped).magnitude() < 0.01);
        // Dragging turns it, and isn't a tap.
        let before = forward(&mut demo);
        demo.on_mouse_button(MouseButton::Left, true, 400.0, 400.0).unwrap();
        demo.on_mouse_moved(500.0, 400.0).unwrap();
        demo.on_mouse_button(MouseButton::Left, false, 500.0, 400.0).unwrap();
        run(&mut demo, 0.1);
        assert_eq!(demo.caption(), Some("Free"));
        let after = forward(&mut demo);
        // An eighth of the window's shorter side (800 px) to the right: 22.5 degrees right.
        let yaw = |v: feather::math::Vec3| v.y.atan2(v.x).to_degrees();
        let turned = (yaw(after) - yaw(before) + 540.0).rem_euclid(360.0) - 180.0;
        assert!((-23.0..-22.0).contains(&turned), "{turned}");
        // Dragging down looks down.
        let level = forward(&mut demo).z;
        demo.on_mouse_button(MouseButton::Left, true, 400.0, 400.0).unwrap();
        demo.on_mouse_moved(400.0, 500.0).unwrap();
        demo.on_mouse_button(MouseButton::Left, false, 400.0, 500.0).unwrap();
        run(&mut demo, 0.1);
        assert!(forward(&mut demo).z < level - 0.2);
        // The wheel flies it forward.
        let start = eye(&mut demo);
        demo.on_zoom(Zoom::new(ZoomPhase::Changed, 1.25, 0.0, 0.0)).unwrap();
        run(&mut demo, 1.0);
        assert!(((eye(&mut demo) - start).magnitude() - 1.25f32.ln() * 25.0).abs() < 0.2);
        // Never below eye height.
        demo.on_key_pressed(KeyCode::KeyQ).unwrap();
        run(&mut demo, 3.0);
        demo.on_key_released(KeyCode::KeyQ).unwrap();
        assert!((eye(&mut demo).z - 1.6).abs() < 1e-3);
        // `F` again: back to the street camera; then a tap goes through the cameras to it.
        demo.on_key_pressed(KeyCode::KeyF).unwrap();
        assert_eq!(demo.caption(), Some("Street"));
        for name in ["Crossroads", "Chase", "Above", "Free", "Street"] {
            press_and_click(&mut demo, MouseButton::Left, 300.0, 300.0);
            assert_eq!(demo.caption(), Some(name));
        }
        // Outside the free camera, `W` switches the rooms again.
        demo.on_key_pressed(KeyCode::KeyW).unwrap();
        assert_ne!(demo.settings(), settings);
    }

    /// A click, as the engine tells it (`FeatherApp::on_click`).
    fn a_click(button: MouseButton, count: u32) -> Click {
        Click {
            button,
            count,
            x: 500.0,
            y: 400.0,
        }
    }

    /// The calls of a click at `(x, y)`.
    fn press_and_click(demo: &mut dyn Demo, button: MouseButton, x: f32, y: f32) {
        demo.on_mouse_button(button, true, x, y).unwrap();
        demo.on_mouse_button(button, false, x, y).unwrap();
        let count = 1;
        demo.on_click(Click { button, count, x, y }).unwrap();
    }

    #[test]
    fn city_benchmark_opens_its_menu_by_a_right_click() {
        let mut demo = city_benchmark(serde_json::json!({"level": "light", "extras": false}));
        demo.on_resized(1000, 800).unwrap();
        demo.update(0.0).unwrap();
        let settings = demo.settings();
        press_and_click(&mut demo, MouseButton::Right, 5.0, 795.0);
        assert!(demo.is_menu_open());
        assert_eq!(demo.caption(), Some("Street"));
        // A click outside it closes it, and does nothing else; the next one is a click again.
        press_and_click(&mut demo, MouseButton::Left, 5.0, 795.0);
        assert!(!demo.is_menu_open());
        assert_eq!(demo.caption(), Some("Street"));
        press_and_click(&mut demo, MouseButton::Left, 5.0, 795.0);
        assert_eq!(demo.caption(), Some("Crossroads"));
        // Holding the left button opens nothing.
        demo.on_mouse_button(MouseButton::Left, true, 5.0, 795.0).unwrap();
        demo.update(2.0).unwrap();
        assert!(!demo.is_menu_open());
        demo.on_mouse_button(MouseButton::Left, false, 5.0, 795.0).unwrap();
        // A finger held: the left press is cancelled, then the right click comes.
        demo.on_mouse_button(MouseButton::Left, true, 5.0, 795.0).unwrap();
        demo.on_mouse_cancelled().unwrap();
        demo.on_mouse_left().unwrap();
        press_and_click(&mut demo, MouseButton::Right, 5.0, 795.0);
        assert!(demo.is_menu_open());
        assert_eq!(demo.caption(), Some("Crossroads"));
        assert_eq!(demo.settings(), settings);
    }

    #[test]
    fn zoom_demo_zooms_in_on_double_clicks() {
        let mut demo = demo(25);
        demo.on_resized(1000, 800).unwrap();
        let mut time = 0.0;
        let mut zoom = |demo: &mut Box<dyn Demo>| {
            for _ in 0..10 {
                time += 0.1;
                demo.update(time).unwrap();
            }
            demo.caption().unwrap().to_string()
        };
        assert_eq!(zoom(&mut demo), "Zoom 1.0x");
        demo.on_click(a_click(MouseButton::Left, 1)).unwrap();
        demo.on_click(a_click(MouseButton::Right, 1)).unwrap();
        assert_eq!(zoom(&mut demo), "Zoom 1.0x");
        demo.on_click(a_click(MouseButton::Left, 2)).unwrap();
        assert_eq!(zoom(&mut demo), "Zoom 2.0x");
        // Two in a row, the second before the first has eased in; then no further than 16.
        demo.on_click(a_click(MouseButton::Left, 2)).unwrap();
        demo.on_click(a_click(MouseButton::Left, 2)).unwrap();
        assert_eq!(zoom(&mut demo), "Zoom 8.0x");
        for _ in 0..3 {
            demo.on_click(a_click(MouseButton::Left, 2)).unwrap();
        }
        assert_eq!(zoom(&mut demo), "Zoom 16.0x");
    }

    #[test]
    fn a_click_on_the_hud_is_not_the_demos() {
        let mut app = test_app(Some(14)).unwrap();
        app.on_resized(1024, 768).unwrap();
        app.on_update(0.0).unwrap();
        let next = app.hud.buttons().1;
        let (x, y) = button_center(&app, next);
        let left = |x, y| Click {
            button: MouseButton::Left,
            count: 1,
            x,
            y,
        };
        // To demo 15, whose camera a click switches.
        click(&mut app, x, y);
        app.on_click(left(x, y)).unwrap();
        assert_eq!(app.demo_index, 15);
        assert_eq!(app.demo.caption(), Some("Street"));
        click(&mut app, 512.0, 300.0);
        app.on_click(left(512.0, 300.0)).unwrap();
        assert_eq!(app.demo.caption(), Some("Crossroads"));
    }

    #[test]
    fn city_benchmark_starts_as_demo_15_with_extras() {
        let mut demo = city_benchmark(serde_json::json!({}));
        assert_eq!(demo.scene_count(), 2);
        let scene = demo.scene();
        // Medium: demo 15's city.
        assert_eq!(children(scene, "Cars"), 144);
        assert_eq!(children(scene, "People"), 125);
        // The extras: furniture, billboards and shelters per block, a board per shelter; people
        // standing, a group of two or three a block and one to three in each shelter.
        assert_eq!(children(scene, "Boards"), 25);
        let standing = children(scene, "Standing");
        assert!((25 * 3..=25 * 6).contains(&standing), "{standing} standing");
        assert!(children(scene, "Extras") > 25 * 20);
        scene.build_missing_mesh_buffers().unwrap();
        scene.update_nodes();
        let items = scene.draw_items(None);
        // The shelters' glass (the cars' is in `vehicle_glass`, the shops' in `shop_glass`).
        let car_glass = scene.find_material("vehicle_glass").unwrap();
        let shop_glass = scene.find_material("shop_glass").unwrap();
        let glass = items
            .iter()
            .filter(|item| {
                let node = scene.get_node(item.node).unwrap();
                node.is_transparent()
                    && node.uniforms().get("transparency").is_some()
                    && node.get_material() != Some(car_glass)
                    && node.get_material() != Some(shop_glass)
            })
            .count();
        assert_eq!(glass, 25 * 3);
        // The cars have interiors, people inside and glass.
        let (riders, _) = check_interiors(scene);
        assert!(riders >= 144, "{riders}");
        // The buildings have rooms and shops.
        assert!(check_rooms(scene) > 0);
        assert!(scene.get_shadow_light().is_some());
        let settings = demo.settings().unwrap();
        assert_eq!(settings["level"], "medium");
        assert_eq!(settings["interiors"], true);
        assert_eq!(settings["rooms"], true);
        assert_eq!(settings["lods"], true);
        assert_eq!(settings["shadows"], "4096");
        assert_eq!(settings["start_run"], false);

        // Boards count down every second: their meshes change.
        let board_meshes = |demo: &mut CityBenchmarkDemo| -> Vec<Option<usize>> {
            let scene = demo.scene();
            let boards = scene.find_node("Boards").unwrap();
            let mut nodes: Vec<usize> = scene
                .get_node(boards)
                .unwrap()
                .get_children()
                .iter()
                .copied()
                .collect();
            nodes.sort();
            nodes
                .iter()
                .map(|&n| scene.get_node(n).unwrap().get_mesh())
                .collect()
        };
        demo.update(0.0).unwrap();
        let before = board_meshes(&mut demo);
        demo.update(0.5).unwrap();
        demo.update(1.0).unwrap();
        assert_ne!(board_meshes(&mut demo), before);

        // The billboards show pictures: their brightness changes every frame, their picture
        // every 6 to 10 s.
        let pictures = |demo: &mut CityBenchmarkDemo| -> Vec<(f32, f32)> {
            let scene = demo.scene();
            let material = scene.find_material("billboard").unwrap();
            let float = |node: &Node, name: &str| match node.uniforms().get(name) {
                Some(UniformValue::Float(value)) => *value,
                other => panic!("{name}: {other:?}"),
            };
            scene
                .nodes
                .iter()
                .filter(|node| node.get_material() == Some(material))
                .map(|node| (float(node, "slide"), float(node, "brightness")))
                .collect()
        };
        demo.update(2.0).unwrap();
        let before = pictures(&mut demo);
        assert_eq!(before.len(), 25 * 4);
        assert!(before.iter().all(|&(slide, _)| (0.0..12.0).contains(&slide)));
        demo.update(2.1).unwrap();
        let after = pictures(&mut demo);
        assert!(before.iter().zip(&after).filter(|(b, a)| b.1 != a.1).count() > 90);
        // The demo's clock moves on by at most a step a frame.
        for k in 1..=220 {
            demo.update(2.1 + k as f32 * 0.05).unwrap();
        }
        let later = pictures(&mut demo);
        assert!(before.iter().zip(&later).all(|(b, l)| b.0 != l.0));
    }

    /// Demos 15 and 26 load the same people; only 26 uses their levels of detail.
    #[test]
    fn city_benchmark_draws_simpler_people_far_away() {
        for rooms in [true, false] {
            let mut demo = city_benchmark(
                serde_json::json!({ "level": "light", "rooms": rooms, "interiors": rooms }),
            );
            let scene = demo.scene();
            assert_eq!(scene.get_lod_distance_scale(), 1.0);
            for part in ["torso", "upper_arm", "forearm", "thigh", "shin", "foot"] {
                let mesh = |suffix: &str| {
                    let handle = scene.find_mesh(&format!("person_{part}{suffix}_mesh"));
                    scene.get_mesh(handle.unwrap()).unwrap()
                };
                let (base, mid, far) = (mesh(""), mesh("_mid"), mesh("_far"));
                let lods: Vec<usize> = base.get_lods().iter().map(|l| l.mesh).collect();
                assert_eq!(lods, [mid.get_handle(), far.get_handle()], "{part}");
                assert!(base.get_hidden_from().is_some(), "{part}");
                let triangles = |mesh: &Mesh| mesh.get_indices().len();
                assert!(triangles(mid) * 2 < triangles(base), "{part}");
                assert!(triangles(far) * 3 < triangles(mid) * 2, "{part}");
            }
            // D switches them at once.
            demo.on_key_pressed(KeyCode::KeyD).unwrap();
            assert!(demo.take_actions().is_empty());
            assert_eq!(demo.settings().unwrap()["lods"], false);
            assert_eq!(demo.scene().get_lod_distance_scale(), f32::INFINITY);
            demo.on_key_pressed(KeyCode::KeyD).unwrap();
            assert_eq!(demo.scene().get_lod_distance_scale(), 1.0);
        }
    }

    #[test]
    fn city_benchmark_switches_and_keeps_its_settings() {
        let mut demo = city_benchmark(serde_json::json!({ "extras": false }));
        assert!(demo.scene().find_node("Extras").is_none());
        // Shadows and culling change at once, without creating the demo again.
        demo.on_key_pressed(KeyCode::KeyS).unwrap();
        demo.update(0.0).unwrap();
        assert!(demo.scene().get_shadow_light().is_none());
        demo.on_key_pressed(KeyCode::KeyS).unwrap();
        demo.update(0.1).unwrap();
        assert_eq!(demo.scene().get_shadow_light().unwrap().map_size, 1024);
        demo.on_key_pressed(KeyCode::KeyC).unwrap();
        assert!(demo.scene().nodes.iter().all(|node| !node.is_culled()));
        assert!(demo.take_actions().is_empty());
        // The interiors ask for the demo again.
        demo.on_key_pressed(KeyCode::KeyI).unwrap();
        assert_eq!(demo.take_actions(), vec![DemoAction::Recreate]);
        assert_eq!(demo.settings().unwrap()["interiors"], false);
        demo.on_key_pressed(KeyCode::KeyI).unwrap();
        demo.take_actions();
        // So do the rooms.
        demo.on_key_pressed(KeyCode::KeyW).unwrap();
        assert_eq!(demo.take_actions(), vec![DemoAction::Recreate]);
        assert_eq!(demo.settings().unwrap()["rooms"], false);
        demo.on_key_pressed(KeyCode::KeyW).unwrap();
        demo.take_actions();
        // The level asks for the demo again.
        demo.on_key_pressed(KeyCode::KeyL).unwrap();
        assert_eq!(demo.take_actions(), vec![DemoAction::Recreate]);
        let settings = demo.settings().unwrap();
        assert_eq!(settings["level"], "heavy");
        assert_eq!(settings["shadows"], "1024");
        assert_eq!(settings["culling"], false);
        // Settings that don't fit give the defaults.
        let demo = city_benchmark(serde_json::json!({ "level": "huge" }));
        assert_eq!(demo.settings().unwrap()["level"], "medium");
    }

    #[test]
    fn the_app_keeps_demo_settings_and_msaa() {
        let (dir, storage) = temp_storage("demo-settings");
        let mut app = TestApp::new(Box::new(SourceAssets), storage(), Dialogs::new(), Some(26)).unwrap();
        assert_eq!(app.render_settings().max_msaa_samples, 4);
        // X: no extras, the demo created again.
        app.on_key_pressed(KeyCode::KeyX).unwrap();
        assert!(app.demo.scene().find_node("Extras").is_none());
        assert_eq!(app.state.demo_settings[&26]["extras"], false);
        // M: MSAA 1 from the next start.
        app.on_key_pressed(KeyCode::KeyM).unwrap();
        assert_eq!(app.render_settings().max_msaa_samples, 4);
        drop(app);
        let mut app = TestApp::new(Box::new(SourceAssets), storage(), Dialogs::new(), None).unwrap();
        assert_eq!(app.demo_index, 26);
        assert_eq!(app.render_settings().max_msaa_samples, 1);
        assert!(app.demo.scene().find_node("Extras").is_none());
        // Other demos are untouched by the keys the app doesn't use.
        app.on_key_pressed(KeyCode::ArrowLeft).unwrap();
        app.on_key_pressed(KeyCode::KeyX).unwrap();
        assert_eq!(app.demo_index, 25);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_benchmark_run_ignores_the_keys_of_the_settings() {
        let mut demo = city_benchmark(serde_json::json!({ "level": "light", "start_run": true }));
        demo.update(0.0).unwrap();
        let before = demo.settings();
        let keys = [
            KeyCode::KeyL,
            KeyCode::KeyS,
            KeyCode::KeyC,
            KeyCode::KeyX,
            KeyCode::KeyI,
            KeyCode::KeyW,
            KeyCode::KeyD,
            KeyCode::KeyM,
            KeyCode::KeyN,
            KeyCode::KeyF,
        ];
        for key in keys {
            demo.on_key_pressed(key).unwrap();
            demo.on_key_released(key).unwrap();
            assert!(demo.take_actions().is_empty(), "{key:?}");
            assert_eq!(demo.settings(), before, "{key:?}");
        }
        // `B` stops the run; then they work again.
        demo.on_key_pressed(KeyCode::KeyB).unwrap();
        assert!(demo.take_actions().is_empty());
        demo.on_key_pressed(KeyCode::KeyW).unwrap();
        assert_eq!(demo.take_actions(), vec![DemoAction::Recreate]);
        assert_ne!(demo.settings(), before);
    }

    #[test]
    fn a_benchmark_run_writes_a_report() {
        let storage = MemoryStorageProvider::default();
        let mut state = TestAppState {
            demo: Some(26),
            ..TestAppState::default()
        };
        state.demo_settings.insert(
            26,
            serde_json::json!({ "level": "light", "extras": false, "shadows": "off" }),
        );
        write_json(&storage, STATE_FILE, &state).unwrap();
        let storage = std::rc::Rc::new(storage);
        let mut app = TestApp::new(
            Box::new(SourceAssets),
            Box::new(SharedStorage(storage.clone())),
            Dialogs::new(),
            None,
        )
        .unwrap();
        app.on_resized(800, 600).unwrap();
        app.on_key_pressed(KeyCode::KeyB).unwrap();
        let stats = FrameStats {
            scenes: vec![
                SceneStats {
                    draws: 300,
                    nodes: 900,
                    ..SceneStats::default()
                },
                SceneStats::default(),
                SceneStats::default(),
            ],
            texture_scenes: Vec::new(),
            collect_time: 0.002,
            ..FrameStats::default()
        };
        let mut frames = 0;
        while storage.list("bench").unwrap().is_empty() {
            app.on_update(frames as f32 / 60.0).unwrap();
            app.on_frame_stats(&stats);
            frames += 1;
            assert!(frames < 3000, "the run doesn't end");
        }
        // 2 s of warm-up and 4 cameras × 10 s, at 60 frames a second of the demo's clock.
        assert!((frames as i32 - 42 * 60).abs() <= 2, "{frames} frames");
        let name = format!("bench/{}", storage.list("bench").unwrap()[0]);
        assert!(name.ends_with("_light.json"), "{name}");
        let report: serde_json::Value = read_json(&*storage, &name).unwrap().unwrap();
        assert_eq!(report["level"], "light");
        assert!(report["shadow_map"].is_null());
        assert_eq!(report["window"], serde_json::json!([800, 600]));
        assert_eq!(report["views"].as_array().unwrap().len(), 4);
        for view in report["views"].as_array().unwrap() {
            let frames = view["frames"].as_u64().unwrap();
            assert!((599..=601).contains(&frames), "{view}");
            assert_eq!(view["draws"], 300.0);
            assert!(view["frame_ms"]["p95"].as_f64().unwrap() > 0.0);
        }
        assert_eq!(report["total"]["view"], "All");
        assert_eq!(report["nodes"], 900);
        assert!(report["load"]["first_frame"].as_f64().unwrap() > 0.0);
        // Not started again with the app.
        assert_eq!(app.state.demo_settings[&26]["start_run"], false);
    }

    /// Storage the test keeps a handle to while the app owns it.
    struct SharedStorage(std::rc::Rc<MemoryStorageProvider>);

    impl StorageProvider for SharedStorage {
        fn read(&self, name: &str) -> Result<Option<Vec<u8>>> {
            self.0.read(name)
        }
        fn write(&self, name: &str, data: &[u8]) -> Result<()> {
            self.0.write(name, data)
        }
        fn remove(&self, name: &str) -> Result<()> {
            self.0.remove(name)
        }
        fn exists(&self, name: &str) -> Result<bool> {
            self.0.exists(name)
        }
        fn list(&self, dir: &str) -> Result<Vec<String>> {
            self.0.list(dir)
        }
        fn get_base_dir(&self) -> Option<&Path> {
            None
        }
    }

    #[test]
    fn a_tiled_city_has_one_ground_and_longer_lanes() {
        let options = CityOptions {
            tiles: 2,
            cars_per_tile_lane: 1.0,
            people_per_block: 0,
            recreate_cars: false,
            interiors: false,
            rooms: false,
            behaviours: false,
            lods: true,
            free_camera: false,
        };
        let mut demo =
            CityAssetsDemo::with_options(&SourceAssets, Random::from_seed(1), options).unwrap();
        let scene = demo.scene();
        let named = |name: &str| {
            scene
                .nodes
                .iter()
                .filter(|node| node.get_name().as_deref() == Some(name))
                .count()
        };
        assert_eq!(named("Roads"), 1);
        assert_eq!(named("Grass"), 1);
        assert_eq!(named("Intersections"), 1);
        assert_eq!(named("Crosswalks"), 4);
        // The park's lawn, part of a tile's grass, in every tile.
        assert_eq!(named("Park lawn"), 4);
        assert_eq!(named("Tile 1 0"), 1);
        // 11 streets, 4 lanes each, 610 m long: 2 cars a lane.
        assert_eq!(children(scene, "Cars"), 11 * 4 * 2);
        assert_eq!(scene.active_camera().unwrap().get_far(), 1040.0);
        // Cars stay on the city's streets and the lanes' ends.
        for _ in 0..20 {
            for step in 0..30 {
                demo.update(step as f32).unwrap();
            }
        }
        let scene = demo.scene();
        let cars = scene.find_node("Cars").unwrap();
        for &car in scene.get_node(cars).unwrap().get_children() {
            let p = scene.get_node(car).unwrap().get_transform().w;
            assert!(p.x.abs() <= 305.0 && p.y.abs() <= 305.0, "{p:?}");
            let on_street = |c: f32| ((c + 250.0).rem_euclid(50.0) - 25.0).abs() > 20.0;
            assert!(on_street(p.x) || on_street(p.y), "{p:?}");
        }
    }

    /// The cars' nodes, sorted.
    fn car_nodes(scene: &Scene) -> Vec<usize> {
        let cars = scene.find_node("Cars").unwrap();
        let mut nodes: Vec<usize> = scene
            .get_node(cars)
            .unwrap()
            .get_children()
            .iter()
            .copied()
            .collect();
        nodes.sort();
        nodes
    }

    /// Checks every car of a city with interiors; gives how many ride and the glass
    /// configurations seen (by their transparency).
    fn check_interiors(scene: &Scene) -> (usize, Vec<u32>) {
        let interior = scene.find_material("vehicle_interior").unwrap();
        let glass = scene.find_material("vehicle_glass").unwrap();
        let person = scene.find_material("person").unwrap();
        let open: Vec<usize> = [
            "hatchback",
            "sedan",
            "suv",
            "van",
            "delivery",
            "truck",
            "pickup",
            "bus",
        ]
        .iter()
        .map(|name| scene.find_mesh(&format!("{name}_open_mesh")).unwrap())
        .collect();
        let mut riders = 0;
        let mut configurations = Vec::new();
        for car in car_nodes(scene) {
            let node = scene.get_node(car).unwrap();
            assert!(open.contains(&node.get_mesh().unwrap()));
            let parts: Vec<_> = node
                .get_children()
                .iter()
                .map(|&child| scene.get_node(child).unwrap())
                .collect();
            let with = |material: usize| {
                parts
                    .iter()
                    .filter(move |part| part.get_material() == Some(material))
            };
            assert_eq!(with(interior).count(), 1);
            let panes: Vec<_> = with(glass).collect();
            assert!((1..=2).contains(&panes.len()));
            for pane in panes {
                assert!(pane.is_transparent() && !pane.casts_shadow());
                match pane.uniforms().get("transparency") {
                    Some(UniformValue::Float(t)) => {
                        let t = (t * 100.0).round() as u32;
                        if !configurations.contains(&t) {
                            configurations.push(t);
                        }
                    }
                    other => panic!("glass transparency {other:?}"),
                }
            }
            let people = with(person).count();
            assert!(people >= 1, "no driver");
            riders += people;
            assert_eq!(parts.len(), 1 + people + with(glass).count());
        }
        (riders, configurations)
    }

    /// Checks a city with rooms: every tile's facades without panes, its windows drawn by the
    /// window shader, its shops (with their transparent glass) and shopkeepers. Gives the
    /// shopkeepers.
    fn check_rooms(scene: &Scene) -> usize {
        let styles = ["glass", "brick", "concrete", "stone"];
        let named = |name: &str| -> Vec<&Node> {
            scene
                .nodes
                .iter()
                .filter(|node| node.get_name().as_deref() == Some(name))
                .collect()
        };
        let tiles = named("Shops").len();
        assert!(tiles > 0);
        for style in styles {
            let open = scene.find_mesh(&format!("{style}_facade_open_mesh")).unwrap();
            let facades = named(&format!("{style}_facade"));
            assert_eq!(facades.len(), tiles);
            assert!(facades.iter().all(|node| node.get_mesh() == Some(open)));
            let windows = named(&format!("{style} windows"));
            let material = scene.find_material(&format!("{style}_windows")).unwrap();
            assert_eq!(windows.len(), tiles);
            assert!(windows
                .iter()
                .all(|node| node.get_material() == Some(material) && node.casts_shadow()));
        }
        // The panes at a building's corner (the whole part of `u`: 1 the corner on the left,
        // 2 on the right) come in twos, round the corner from each other in the same floor:
        // the window shader's corner rooms.
        for style in styles {
            let mesh = scene.get_mesh(scene.find_mesh(&format!("{style}_windows_mesh")).unwrap()).unwrap();
            let vertices = mesh.get_vertices();
            let panes = |kind: f32| -> Vec<feather::math::Vec3> {
                mesh.get_indices()
                    .chunks(3)
                    .filter(|t| t.iter().all(|&i| vertices[i as usize].tex_coord.x.floor() == kind))
                    .map(|t| t.iter().map(|&i| vertices[i as usize].pos).fold(feather::math::Vec3::new(0.0, 0.0, 0.0), |a, b| a + b) / 3.0)
                    .collect()
            };
            let (left, right) = (panes(1.0), panes(2.0));
            assert!(left.len() > 100, "{style}: {}", left.len());
            assert_eq!(left.len(), right.len(), "{style}");
            for p in left.iter().step_by(7) {
                assert!(
                    right.iter().any(|q| (p.z - q.z).abs() < 1.0 && (p.x - q.x).abs() < 3.0 && (p.y - q.y).abs() < 3.0),
                    "{style}: no window round the corner from {p:?}"
                );
            }
        }
        let glass = named("Shop glass");
        assert_eq!(glass.len(), tiles);
        assert!(glass.iter().all(|node| node.is_transparent()));
        let person = scene.find_material("person").unwrap();
        named("Shops")
            .iter()
            .map(|shops| {
                shops
                    .get_children()
                    .iter()
                    .filter(|&&child| scene.get_node(child).unwrap().get_material() == Some(person))
                    .count()
            })
            .sum()
    }

    #[test]
    fn buildings_with_rooms_have_windows_shops_and_shopkeepers() {
        let options = CityOptions {
            tiles: 2,
            cars_per_tile_lane: 1.0,
            people_per_block: 0,
            rooms: true,
            ..CityOptions::default()
        };
        let mut demo =
            CityAssetsDemo::with_options(&SourceAssets, Random::from_seed(1), options).unwrap();
        let shopkeepers = check_rooms(demo.scene());
        assert_eq!(demo.shopkeepers_count(), shopkeepers);
        // Every tile has the same shops: 10 to 30 a tile.
        assert_eq!(shopkeepers % 4, 0);
        assert!((10..=30).contains(&(shopkeepers / 4)), "{shopkeepers}");
        // The rest of the city is placed the same with rooms or without.
        let options = CityOptions { rooms: false, ..options };
        let mut plain =
            CityAssetsDemo::with_options(&SourceAssets, Random::from_seed(1), options).unwrap();
        assert_eq!(plain.shopkeepers_count(), 0);
        assert!(plain.scene().find_node("Shops").is_none());
        let facade = plain.scene().find_mesh("glass_facade_mesh").unwrap();
        let places = |demo: &mut CityAssetsDemo| -> Vec<[f32; 2]> {
            let scene = demo.scene();
            car_nodes(scene)
                .iter()
                .map(|&car| {
                    let p = scene.get_node(car).unwrap().get_transform().w;
                    [p.x, p.y]
                })
                .collect()
        };
        assert_eq!(places(&mut demo), places(&mut plain));
        let scene = plain.scene();
        assert!(scene
            .nodes
            .iter()
            .filter(|node| node.get_name().as_deref() == Some("glass_facade"))
            .all(|node| node.get_mesh() == Some(facade)));
    }

    #[test]
    fn cars_with_interiors_have_an_interior_glass_and_riders() {
        let options = CityOptions {
            interiors: true,
            people_per_block: 0,
            ..CityOptions::default()
        };
        let mut demo =
            CityAssetsDemo::with_options(&SourceAssets, Random::from_seed(1), options).unwrap();
        let (riders, configurations) = check_interiors(demo.scene());
        assert_eq!(demo.riders_count(), riders);
        assert!(riders > 144, "{riders}");
        // Glass in several configurations: 70, 60, 20 and 35 % see-through.
        assert!(configurations.len() >= 3, "{configurations:?}");
        // Without interiors a car is one node, with demo 15's mesh.
        let mut plain = CityAssetsDemo::with_options(
            &SourceAssets,
            Random::from_seed(1),
            CityOptions::default(),
        )
        .unwrap();
        let scene = plain.scene();
        let sedan = scene.find_mesh("sedan_mesh").unwrap();
        assert!(car_nodes(scene).iter().all(|&car| scene
            .get_node(car)
            .unwrap()
            .get_children()
            .is_empty()));
        assert!(car_nodes(scene)
            .iter()
            .any(|&car| scene.get_node(car).unwrap().get_mesh() == Some(sedan)));
        assert_eq!(plain.riders_count(), 0);
    }

    #[test]
    fn recreated_cars_with_interiors_keep_their_riders_counted() {
        let options = CityOptions {
            interiors: true,
            recreate_cars: true,
            people_per_block: 0,
            ..CityOptions::default()
        };
        let mut demo =
            CityAssetsDemo::with_options(&SourceAssets, Random::from_seed(1), options).unwrap();
        let count = demo.scene().nodes.len();
        for step in 0..=120 {
            demo.update(step as f32 * 0.5).unwrap();
        }
        let (riders, _) = check_interiors(demo.scene());
        assert_eq!(demo.riders_count(), riders);
        // Old cars' parts are removed with them: about as many nodes as before.
        let now = demo.scene().nodes.len() as f32;
        assert!((now / count as f32 - 1.0).abs() < 0.2, "{count} -> {now}");
    }

    #[test]
    fn recreated_cars_get_new_nodes() {
        let options = CityOptions {
            recreate_cars: true,
            people_per_block: 0,
            ..CityOptions::default()
        };
        let mut demo =
            CityAssetsDemo::with_options(&SourceAssets, Random::from_seed(1), options).unwrap();
        let nodes = |demo: &mut CityAssetsDemo| -> Vec<usize> {
            let scene = demo.scene();
            let cars = scene.find_node("Cars").unwrap();
            let mut nodes: Vec<usize> = scene
                .get_node(cars)
                .unwrap()
                .get_children()
                .iter()
                .copied()
                .collect();
            nodes.sort();
            nodes
        };
        // Node handles are reused: mark the first cars' nodes instead.
        let before = nodes(&mut demo);
        for &node in &before {
            let node = demo.scene().get_node_mut(node).unwrap();
            node.uniforms_mut().set("first", 1.0f32);
        }
        let count = demo.scene().nodes.len();
        // A minute: every car comes round at least once.
        for step in 0..=120 {
            demo.update(step as f32 * 0.5).unwrap();
        }
        let after = nodes(&mut demo);
        assert_eq!(after.len(), before.len());
        let scene = demo.scene();
        let new = after
            .iter()
            .filter(|&&n| scene.get_node(n).unwrap().uniforms().get("first").is_none())
            .count();
        assert!(new > before.len() / 2, "{new} cars recreated");
        assert_eq!(demo.scene().nodes.len(), count);
    }

    #[test]
    fn shadow_recreations_cast_real_shadows() {
        // Demos 16-19 have a shadow map: a light, casters, a floor that only receives, and no
        // flat shadow disc. Demos 17-19 are demos 6-8 again.
        for index in 16..=19 {
            let mut demo = demo(index);
            let scene = demo.scene();
            scene.build_missing_mesh_buffers().unwrap();
            scene.update_nodes();
            assert!(scene.get_shadow_light().is_some(), "demo {index}");
            assert!(scene.find_material("Shadow").is_none(), "demo {index}");

            let shader = scene.shaders.iter().next().unwrap();
            assert_eq!(
                shader.get_uniform_shadow_matrix_name(),
                Some("lightViewProj")
            );
            assert_eq!(shader.get_shadow_map_sampler_name(), Some("shadowMap"));

            let floor = scene.find_node("Floor").unwrap();
            let items = scene.draw_items(None);
            assert!(items.iter().any(|item| item.casts_shadow), "demo {index}");
            assert!(items
                .iter()
                .filter(|item| item.node == floor)
                .all(|item| !item.casts_shadow));
            assert!(items
                .iter()
                .filter(|item| item.node != floor)
                .all(|item| item.casts_shadow));
        }

        // The balls bounce, and each one casts.
        let mut balls = demo(16);
        let scene = balls.scene();
        let group = scene.get_node(scene.find_node("Balls").unwrap()).unwrap();
        assert_eq!(group.get_children().len(), 12);
        for &ball in group.get_children() {
            assert!(scene.get_node(ball).unwrap().casts_shadow());
        }
        let first = *group.get_children().iter().next().unwrap();
        let before = scene.get_node(first).unwrap().get_transform();
        balls.update(0.5).unwrap();
        assert_ne!(
            balls.scene().get_node(first).unwrap().get_transform(),
            before
        );

        // The vases still turn, and the glass ones stay see-through while they cast.
        let mut vases = demo(17);
        let scene = vases.scene();
        let group = scene.get_node(scene.find_node("Vases").unwrap()).unwrap();
        assert_eq!(group.get_children().len(), 12);
        let mut glass = 0;
        for &vase in group.get_children() {
            let vase = scene.get_node(vase).unwrap();
            assert!(vase.casts_shadow());
            let material = scene.get_material(vase.get_material().unwrap()).unwrap();
            if material.get_name() == Some("Glass".to_string()) {
                assert!(vase.is_transparent());
                glass += 1;
            }
        }
        assert_eq!(glass, 5);
        let turntable = scene.find_node("Turntable").unwrap();
        vases.update(2.0).unwrap();
        let turned = vases.scene().get_node(turntable).unwrap().get_transform();
        assert_ne!(turned, <Mat4 as cgmath::SquareMatrix>::identity());

        // The walker and the spider move, and nothing of them is a transparent disc.
        for index in [18, 19] {
            let mut demo = demo(index);
            let start = {
                let scene = demo.scene();
                let root = if index == 18 { "Walker" } else { "Spider" };
                scene
                    .get_node(scene.find_node(root).unwrap())
                    .unwrap()
                    .get_transform()
            };
            demo.update(1.0).unwrap();
            let scene = demo.scene();
            let root = if index == 18 { "Walker" } else { "Spider" };
            let later = scene
                .get_node(scene.find_node(root).unwrap())
                .unwrap()
                .get_transform();
            assert_ne!(later, start);
            assert!(scene.nodes.iter().all(|node| !node.is_transparent()));
        }
    }

    #[test]
    fn animation_demo_moves_everything_with_animations() {
        let mut demo = demo(20);
        let scene = demo.scene();
        let lane = scene.find_node("Lane 0").unwrap();
        let x_of = |scene: &Scene, node| scene.get_node(node).unwrap().get_transform().w.x;
        assert!(scene.find_animation("Round").is_some());
        assert!(scene.find_animation("Spin").is_some());

        // The linear lane: at its start, then halfway after half the slide. The camera starts
        // far away.
        scene.advance_animations_to(0.0);
        assert!((x_of(scene, lane) + 3.0).abs() < 1e-4);
        let eye = |scene: &Scene| scene.active_camera().unwrap().get_eye_position();
        assert!((eye(scene).z - 40.0).abs() < 1e-4);
        scene.advance_animations_to(1.0);
        assert!(x_of(scene, lane).abs() < 1e-4);

        // Run long enough for several rounds and fading cubes, in frame-sized steps: the
        // animations keep going, the faders are replaced and only one exists at a time.
        let mut time = 1.0;
        while time < 30.0 {
            time += 1.0 / 30.0;
            scene.advance_animations_to(time);
        }
        let faders: Vec<String> = scene
            .nodes
            .iter()
            .filter_map(|n| n.get_name())
            .filter(|n| n.starts_with("Fader"))
            .collect();
        assert_eq!(faders.len(), 1, "{faders:?}");
        assert_ne!(faders[0], "Fader 0");
        assert!(scene.find_animation("Round").is_some());
        assert!(scene.find_animation("Spin").is_some());
        // One slide per lane, the round timer, the spinner, the fader and the camera's sway.
        assert!(
            scene.animation_count() <= 11 + 4,
            "{}",
            scene.animation_count()
        );
        assert!(scene.find_animation("Sway").is_some());

        // The camera dollied in, and keeps swaying.
        assert!(scene.find_animation("Dolly").is_none());
        assert!((eye(scene).z - 21.0).abs() < 1e-4);
        let x = eye(scene).x;
        scene.advance_animations_to(time + 1.0);
        assert_ne!(eye(scene).x, x);
    }

    #[test]
    fn hud_shows_gpu_times_only_when_there_are_some() {
        use feather::featherapp::GpuTimings;

        let mut hud = TestHud::new(&SourceAssets).unwrap();
        hud.set_window_size(1024, 768);
        let stats = |gpu| FrameStats {
            gpu,
            ..FrameStats::default()
        };
        let gpu = GpuTimings {
            shadows: 0.001,
            textures: 0.0,
            main: 0.004,
        };
        hud.update(0.0).unwrap();
        // A frame without them doesn't count in the mean.
        hud.set_frame_stats(&stats(None), 0);
        hud.set_frame_stats(&stats(Some(gpu)), 0);
        hud.update(0.6).unwrap();
        assert_eq!(
            hud.get_scene_lines(),
            [("GPU ms: 5.0", "shadows 1.0  textures 0.0  main 4.0")]
        );
        hud.set_frame_stats(&stats(None), 0);
        hud.update(1.2).unwrap();
        assert!(hud.get_scene_lines().is_empty());
    }

    #[test]
    fn hud_shows_the_frame_stats() {
        let mut hud = TestHud::new(&SourceAssets).unwrap();
        hud.set_window_size(1024, 768);
        // Two frames collected in 1 and 3 ms: the average is shown with the frame rate, then
        // the latest stats of each scene: two demo scenes, then the HUD's.
        let scene = |draws, nodes| SceneStats {
            draws,
            draw_calls: draws,
            culled: 205,
            shadow_draws: 40,
            shadow_draw_calls: 40,
            triangles: draws * 1000,
            shadow_triangles: 500,
            nodes,
            nodes_updated: 5,
            meshes: 170,
            mesh_buffers: 1,
            atlases: 1,
        };
        let stats = |draws, collect_time| FrameStats {
            scenes: vec![scene(draws, 1000), scene(2, 200), scene(77, 77)],
            texture_scenes: Vec::new(),
            collect_time,
            ..FrameStats::default()
        };
        let panel = hud.panel();
        let height = |hud: &TestHud| hud.hud().widget(panel).unwrap().base().rect().height();
        hud.update(0.0).unwrap();
        let no_scenes = height(&hud);
        hud.set_frame_stats(&stats(100, 0.001), 1);
        hud.update(0.25).unwrap();
        hud.set_frame_stats(&stats(180, 0.003), 1);
        hud.update(0.5).unwrap();
        assert_eq!(hud.get_frame_rate_text(), "4 fps  2.00 ms");
        let counts = |nodes| format!("{nodes} nodes (5 updated)  170 meshes  1 buffers  1 atlases");
        let lines: Vec<(String, String)> = hud
            .get_scene_lines()
            .into_iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect();
        assert_eq!(
            lines,
            [
                (
                    "Scene 0: 180 draws  205 culled  40 shadow".into(),
                    counts(1000)
                ),
                (
                    "Scene 1: 2 draws  205 culled  40 shadow".into(),
                    counts(200)
                ),
                ("HUD: 77 draws  205 culled  40 shadow".into(), counts(77)),
                ("Triangles: 259.0 k".into(), "shadows 1.5 k".into()),
            ]
        );
        // The panel grows by two lines per scene.
        let three_scenes = height(&hud);
        assert!(three_scenes > no_scenes);

        // One scene fewer (another demo): its lines go, and the panel shrinks.
        hud.set_frame_stats(
            &FrameStats {
                scenes: vec![scene(3, 3), scene(77, 77)],
                texture_scenes: Vec::new(),
                collect_time: 0.001,
                ..FrameStats::default()
            },
            1,
        );
        hud.update(1.0).unwrap();
        assert_eq!(
            hud.get_scene_lines(),
            [
                (
                    "Scene 0: 3 draws  205 culled  40 shadow",
                    counts(3).as_str()
                ),
                ("HUD: 77 draws  205 culled  40 shadow", counts(77).as_str()),
                ("Triangles: 80.0 k", "shadows 1.0 k"),
            ]
        );
        assert!(height(&hud) < three_scenes);

        // Texture scenes come first.
        hud.set_frame_stats(
            &FrameStats {
                scenes: vec![scene(3, 3), scene(77, 77)],
                texture_scenes: vec![scene(9, 9)],
                collect_time: 0.001,
                ..FrameStats::default()
            },
            1,
        );
        hud.update(1.5).unwrap();
        assert_eq!(
            hud.get_scene_lines()[0],
            (
                "Texture 0: 9 draws  205 culled  40 shadow",
                counts(9).as_str()
            )
        );
        // Three scenes, and the triangles of all of them.
        assert_eq!(hud.get_scene_lines().len(), 4);
        assert_eq!(
            hud.get_scene_lines()[3],
            ("Triangles: 89.0 k", "shadows 1.5 k")
        );
    }

    #[test]
    fn hud_shows_the_title_and_the_frame_rate() {
        let mut hud = TestHud::new(&SourceAssets).unwrap();
        hud.set_window_size(1024, 768);
        hud.set_title("20 Animation");
        assert_eq!(hud.get_title(), "20 Animation");
        assert_eq!(hud.get_frame_rate_text(), "-- fps");

        // 60 frames a second for one second: the text changes to "60 fps".
        for frame in 0..=60 {
            hud.update(frame as f32 / 60.0).unwrap();
        }
        assert_eq!(hud.get_frame_rate_text(), "60 fps");
        // No frame stats given: no collect time, no scene lines.
        assert!(hud.get_scene_lines().is_empty());

        // The panel grows with a longer title.
        let panel = hud.panel();
        let width = |hud: &TestHud| hud.hud().widget(panel).unwrap().base().rect().width();
        let short = width(&hud);
        hud.set_title("16 A much longer demo name than any of the real ones");
        hud.update(1.1).unwrap();
        assert!(width(&hud) > short);
    }

    #[test]
    fn hud_buttons_sit_halfway_up_the_sides_and_the_panel_in_the_corner() {
        let mut hud = TestHud::new(&SourceAssets).unwrap();
        // Twice the size the HUD is laid out for: everything is twice as big, in the same
        // place.
        hud.set_window_size(2048, 1536);
        hud.set_title("0 Viking room");
        hud.update(0.0).unwrap();
        assert_eq!(hud.hud().size(), (1024.0, 768.0));
        let rect =
            |hud: &TestHud, id: feather_ui::WidgetId| hud.hud().widget(id).unwrap().base().rect();
        let (previous, next) = hud.buttons();
        let (previous, next) = (rect(&hud, previous.into()), rect(&hud, next.into()));
        let panel = rect(&hud, hud.panel().into());

        assert_eq!(previous.left, 12.0);
        assert_eq!(next.right, 1024.0 - 12.0);
        assert_eq!((previous.width(), previous.height()), (48.0, 96.0));
        // Halfway up the space above the panel.
        let middle = (panel.top - 12.0) / 2.0;
        assert_eq!((previous.top + previous.bottom) / 2.0, middle);
        assert_eq!(previous.top, next.top);
        assert_eq!((panel.left, panel.bottom), (12.0, 768.0 - 12.0));
        assert!(panel.width() > 100.0);
    }

    /// Clicks the left button at `(x, y)`, in UI units (the window is 1024 × 768, so pixels).
    fn click(app: &mut TestApp, x: f32, y: f32) {
        app.on_mouse_button(MouseButton::Left, true, x, y).unwrap();
        app.on_mouse_button(MouseButton::Left, false, x, y).unwrap();
    }

    fn button_center(
        app: &TestApp,
        button: feather_ui::WidgetId<feather_ui::Button>,
    ) -> (f32, f32) {
        let rect = app.hud.hud().widget(button).unwrap().base().rect();
        (
            (rect.left + rect.right) / 2.0,
            (rect.top + rect.bottom) / 2.0,
        )
    }

    /// Storage in a fresh directory for one test, shared by the "runs" of the app in it.
    fn temp_storage(test: &str) -> (std::path::PathBuf, impl Fn() -> Box<dyn StorageProvider>) {
        let dir =
            std::env::temp_dir().join(format!("feather-testapp-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let open = {
            let dir = dir.clone();
            move || -> Box<dyn StorageProvider> {
                Box::new(feather::dirstorageprovider::DirStorageProvider::from_path(
                    &dir,
                ))
            }
        };
        (dir, open)
    }

    #[test]
    fn h_hides_the_hud() {
        let mut app = test_app(Some(0)).unwrap();
        let scenes = app.get_num_scenes_to_render();
        app.on_key_pressed(KeyCode::KeyH).unwrap();
        assert_eq!(app.get_num_scenes_to_render(), scenes - 1);
        app.on_key_pressed(KeyCode::KeyH).unwrap();
        assert_eq!(app.get_num_scenes_to_render(), scenes);
    }

    #[test]
    fn the_demo_is_remembered() {
        let (dir, storage) = temp_storage("remembered");
        // First run: demo 0, then 1, 2.
        let mut app = TestApp::new(Box::new(SourceAssets), storage(), Dialogs::new(), None).unwrap();
        assert_eq!(app.demo_index, 0);
        app.on_key_pressed(KeyCode::ArrowRight).unwrap();
        app.on_key_pressed(KeyCode::ArrowRight).unwrap();
        // Killed in the background: no `on_destroy`, the change was saved already.
        drop(app);
        let mut app = TestApp::new(Box::new(SourceAssets), storage(), Dialogs::new(), None).unwrap();
        assert_eq!(app.demo_index, 2);
        // A demo given on the command line wins, and is saved on suspend.
        let mut app2 = TestApp::new(Box::new(SourceAssets), storage(), Dialogs::new(), Some(5)).unwrap();
        assert_eq!(app2.demo_index, 5);
        app2.on_suspended().unwrap();
        let app3 = TestApp::new(Box::new(SourceAssets), storage(), Dialogs::new(), None).unwrap();
        assert_eq!(app3.demo_index, 5);
        // And on destroy.
        app.on_destroy();
        let app4 = TestApp::new(Box::new(SourceAssets), storage(), Dialogs::new(), None).unwrap();
        assert_eq!(app4.demo_index, 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn bad_stored_state_shows_demo_0() {
        let (dir, storage) = temp_storage("bad-state");
        storage().write(STATE_FILE, b"{ broken").unwrap();
        assert_eq!(
            TestApp::new(Box::new(SourceAssets), storage(), Dialogs::new(), None)
                .unwrap()
                .demo_index,
            0
        );
        write_json(
            &*storage(),
            STATE_FILE,
            &TestAppState {
                demo: Some(DEMOS.len()),
                ..TestAppState::default()
            },
        )
        .unwrap();
        assert_eq!(
            TestApp::new(Box::new(SourceAssets), storage(), Dialogs::new(), None)
                .unwrap()
                .demo_index,
            0
        );
        // Unknown fields (a newer app's) are ignored.
        storage()
            .write(STATE_FILE, br#"{ "demo": 3, "zoom": 2.0 }"#)
            .unwrap();
        assert_eq!(
            TestApp::new(Box::new(SourceAssets), storage(), Dialogs::new(), None)
                .unwrap()
                .demo_index,
            3
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn hud_buttons_switch_demos() {
        let mut app = test_app(Some(0)).unwrap();
        app.on_resized(1024, 768).unwrap();
        app.on_update(0.0).unwrap();
        let (previous, next) = app.hud.buttons();
        let (previous, next) = (button_center(&app, previous), button_center(&app, next));

        click(&mut app, next.0, next.1);
        assert_eq!(app.demo_index, 1);
        assert_eq!(app.hud.get_title(), "1 Cuboid");
        assert_eq!(app.window_title().unwrap(), demo_window_title(1));
        click(&mut app, previous.0, previous.1);
        click(&mut app, previous.0, previous.1);
        assert_eq!(app.demo_index, DEMOS.len() - 1);
        click(&mut app, next.0, next.1);
        assert_eq!(app.demo_index, 0);

        // A click in the middle is the demo's, not the HUD's.
        click(&mut app, 512.0, 300.0);
        assert_eq!(app.demo_index, 0);
        // Pressed, then released away from the button: taken back.
        app.on_mouse_button(MouseButton::Left, true, next.0, next.1)
            .unwrap();
        app.on_mouse_moved(512.0, 300.0).unwrap();
        app.on_mouse_button(MouseButton::Left, false, 512.0, 300.0)
            .unwrap();
        assert_eq!(app.demo_index, 0);
        // Other buttons don't click.
        app.on_mouse_button(MouseButton::Right, true, next.0, next.1)
            .unwrap();
        app.on_mouse_button(MouseButton::Right, false, next.0, next.1)
            .unwrap();
        assert_eq!(app.demo_index, 0);
    }

    #[test]
    fn the_hud_is_drawn_after_the_demo_scenes() {
        let mut app = test_app(Some(11)).unwrap();
        // Demo 11 has two scenes; the HUD is the third, with its own camera.
        assert_eq!(app.get_num_scenes_to_render(), 3);
        let hud = app.get_scene_to_render(2).get_id();
        assert_ne!(hud, app.get_scene_to_render(0).get_id());
        assert_ne!(hud, app.get_scene_to_render(1).get_id());
        assert!(app
            .get_scene_to_render(2)
            .find_camera("UI camera")
            .is_some());
        assert_eq!(app.hud.get_title(), "11 Overlay");

        // Switching demos keeps the HUD and changes its title.
        app.on_key_pressed(KeyCode::ArrowRight).unwrap();
        assert_eq!(app.get_num_scenes_to_render(), 2);
        assert_eq!(app.get_scene_to_render(1).get_id(), hud);
        assert_eq!(app.hud.get_title(), "12 Simple shadow");
    }

    #[test]
    fn scrolling_demo_scrolls_its_list_with_scrollbars_and_the_wheel() {
        use super::super::demo_021_scrolling::ScrollingDemo;
        use feather_ui::Widget;
        let mut demo = ScrollingDemo::new(&SourceAssets).unwrap();
        demo.on_resized(1024, 768).unwrap();
        demo.update(0.0).unwrap();
        let (list, area) = demo.parts();

        // The nodes drawn, all cut to the pixels of the list's view but for those outside it.
        let drawn = |demo: &mut ScrollingDemo| -> HashSet<usize> {
            let (width, height) = demo.hud().window_size();
            let scene = demo.scene();
            scene.build_missing_mesh_buffers().unwrap();
            scene.update_nodes();
            let camera = scene.active_camera_mut().unwrap();
            camera.set_screen_dimention(width, height);
            let matrix = camera.get_projection() * camera.get_view();
            let culling = Culling::new(&matrix, None).with_target_size(width, height);
            let items = scene.draw_items(Some(&culling));
            items.iter().map(|i| i.node).collect()
        };
        // Which lines have a letter drawn, by index.
        let shown = |demo: &mut ScrollingDemo| -> Vec<usize> {
            let drawn = drawn(demo);
            let texts = demo.hud().get(list).unwrap().texts();
            (0..texts.len())
                .filter(|&i| texts[i].get_glyph_nodes().iter().any(|n| drawn.contains(n)))
                .collect()
        };

        // 80 lines don't fit, and line 8 is too wide: both scrollbars are needed.
        let hud = demo.hud();
        let scroll = hud.get(area).unwrap().scroll();
        let view = scroll.view();
        let v = scroll.vertical_bar().unwrap();
        assert!(v.can_scroll() && scroll.horizontal_bar().unwrap().can_scroll());
        assert_eq!(v.page(), view.height() as f64);
        let first = shown(&mut demo);
        assert_eq!(first[0], 0);
        assert!(first.len() > 10 && first.len() < 40, "{first:?}");

        // The wheel over the list scrolls three lines down.
        let x = (view.left + view.right) / 2.0;
        let y = (view.top + view.bottom) / 2.0;
        demo.on_mouse_wheel(0.0, -1.0, x, y).unwrap();
        demo.update(0.1).unwrap();
        let position = |demo: &mut ScrollingDemo| demo.hud().get(area).unwrap().scroll().position();
        assert_eq!(position(&mut demo), (0.0, 66.0));
        // The third line is still there, cut: 66 - 10 (the padding) is 2.5 lines.
        assert_eq!(shown(&mut demo)[0], 2);

        // Dragging the vertical knob to the bottom shows the last line.
        let bar = demo.hud().get(area).unwrap().scroll().vertical_bar();
        let (bar, knob) = (bar.unwrap().base().rect(), bar.unwrap().knob_rect());
        let (kx, ky) = ((bar.left + bar.right) / 2.0, bar.top + knob.top + 1.0);
        demo.on_mouse_button(MouseButton::Left, true, kx, ky)
            .unwrap();
        demo.on_mouse_moved(kx, ky + 5000.0).unwrap();
        demo.on_mouse_button(MouseButton::Left, false, kx, ky + 5000.0)
            .unwrap();
        demo.update(0.2).unwrap();
        assert_eq!(*shown(&mut demo).last().unwrap(), 79);

        // Scrolled sideways, line 8's first letters are hidden, its last ones shown.
        let scroll = demo.hud().get_mut(area).unwrap().scroll_mut();
        scroll.set_position(scroll.max_position().0, 0.0);
        demo.update(0.3).unwrap();
        let drawn = drawn(&mut demo);
        let glyphs = demo.hud().get(list).unwrap().texts()[7].get_glyph_nodes();
        assert!(!drawn.contains(&glyphs[0]));
        assert!(drawn.contains(glyphs.last().unwrap()));

        // A very wide window fits every line: the horizontal scrollbar goes.
        demo.on_resized(8000, 768).unwrap();
        let (x, y) = demo.hud().get(area).unwrap().scroll().max_position();
        assert!(x == 0.0 && y > 0.0);
    }

    #[test]
    fn scrolling_demo_marks_lines_with_buttons_cut_at_the_views_edge() {
        use super::super::demo_021_scrolling::ScrollingDemo;
        use feather_ui::Widget;
        let mut demo = ScrollingDemo::new(&SourceAssets).unwrap();
        demo.on_resized(1024, 768).unwrap();
        demo.update(0.0).unwrap();
        let (list, area) = demo.parts();
        let view = demo.hud().get(area).unwrap().scroll().view();
        let button = demo.marks()[1];

        // The second button (line 4) with its middle on the view's upper edge.
        let rect = demo.hud().get(button).unwrap().base().rect();
        let scroll = (rect.top + rect.bottom) / 2.0 - view.top;
        let area = demo.hud().get_mut(area).unwrap();
        area.scroll_mut().set_position(0.0, scroll);
        demo.update(0.1).unwrap();
        let rect = demo.hud().get(button).unwrap().base().rect();
        assert!(rect.top < view.top - 5.0 && rect.bottom > view.top + 5.0);

        let click = |demo: &mut ScrollingDemo, y: f32| {
            let x = rect.left + 5.0;
            demo.on_mouse_moved(x, y).unwrap();
            let lit = demo.hud().get(button).unwrap().is_hovered();
            demo.on_mouse_button(MouseButton::Left, true, x, y).unwrap();
            demo.on_mouse_button(MouseButton::Left, false, x, y)
                .unwrap();
            demo.update(0.2).unwrap();
            (lit, demo.hud().get(list).unwrap().is_marked(3))
        };
        assert_eq!(click(&mut demo, view.top - 4.0), (false, false));
        assert_eq!(click(&mut demo, view.top + 4.0), (true, true));
        assert_eq!(click(&mut demo, view.top - 4.0), (false, true));
        assert_eq!(click(&mut demo, view.top + 4.0), (true, false));
    }

    #[test]
    fn cards_demo_marks_scrolls_and_changes_its_cards() {
        use super::super::demo_033_cards::CardsDemo;
        use feather_ui::{Button, Widget, WidgetId};
        let mut demo = CardsDemo::new(&SourceAssets).unwrap();
        demo.on_pointer_kind(PointerKind::Touch).unwrap();
        demo.on_resized(1600, 768).unwrap();
        demo.update(0.0).unwrap();
        let (grid, small) = demo.parts();
        let columns = demo.hud().get(grid).unwrap().columns();
        assert!(columns >= 3, "{columns}");
        assert_eq!(demo.card(1).0, "2 River Blues");

        fn middle(demo: &mut CardsDemo, button: WidgetId<Button>) -> (f32, f32) {
            let rect = demo.hud().get(button).unwrap().base().rect();
            ((rect.left + rect.right) / 2.0, (rect.top + rect.bottom) / 2.0)
        }
        fn text(demo: &mut CardsDemo, button: WidgetId<Button>) -> String {
            let button = demo.hud().get(button).unwrap();
            button.get_label().unwrap().text().to_string()
        }
        let press = |demo: &mut CardsDemo, pressed: bool, x: f32, y: f32| {
            demo.on_mouse_button(MouseButton::Left, pressed, x, y)
                .unwrap();
        };

        // A tap marks the card.
        let button = demo.card(1).1;
        assert_eq!(text(&mut demo, button), "Mark");
        let (x, y) = middle(&mut demo, button);
        press(&mut demo, true, x, y);
        press(&mut demo, false, x, y);
        demo.update(0.1).unwrap();
        assert_eq!(demo.card(1).1, button);
        assert_eq!(text(&mut demo, button), "Unmark");

        // A finger that moves on scrolls and flings instead. The card's widgets show others then.
        press(&mut demo, true, x, y);
        for step in 1..=10 {
            let step = step as f32;
            demo.on_mouse_moved(x, y - 40.0 * step).unwrap();
            demo.update(0.1 + step / 60.0).unwrap();
        }
        press(&mut demo, false, x, y - 400.0);
        for frame in 20..200 {
            demo.update(frame as f32 / 60.0).unwrap();
        }
        let in_view = demo.hud().get(grid).unwrap().items_in_view();
        assert!(in_view.start > 2 * columns, "{in_view:?}");
        for item in in_view.clone() {
            let (title, button) = demo.card(item);
            assert!(title.starts_with(&format!("{} ", item + 1)), "{title}");
            assert_eq!(text(&mut demo, button), "Mark");
        }

        // The small area goes both ways.
        let view = demo.hud().get(small).unwrap().scroll().view();
        let (x, y) = (view.right - 5.0, view.bottom - 5.0);
        press(&mut demo, true, x, y);
        demo.on_mouse_moved(x - 100.0, y - 100.0).unwrap();
        demo.on_mouse_cancelled().unwrap();
        let (x, y) = demo.hud().get(small).unwrap().scroll().position();
        assert!(x > 80.0 && y > 80.0, "{x} {y}");
    }

    #[test]
    fn stacks_demo_wraps_and_changes_its_cards() {
        use super::super::demo_034_stacks::{Action, StacksDemo};
        use feather_ui::{Rect, Widget, WidgetId};
        let mut demo = StacksDemo::new(&SourceAssets).unwrap();
        fn rect(demo: &mut StacksDemo, id: impl Into<WidgetId>) -> Rect {
            demo.hud().widget(id).unwrap().base().rect()
        }
        fn click(demo: &mut StacksDemo, id: impl Into<WidgetId>) {
            let rect = rect(demo, id);
            let (x, y) = (
                (rect.left + rect.right) / 2.0,
                (rect.top + rect.bottom) / 2.0,
            );
            for pressed in [true, false] {
                demo.on_mouse_button(MouseButton::Left, pressed, x, y)
                    .unwrap();
            }
            demo.update(0.1).unwrap();
        }
        // How many lines the cards are in, and whether they end inside the list.
        fn lines(demo: &mut StacksDemo) -> usize {
            let list = rect(demo, demo.cards());
            let mut tops = Vec::new();
            for (card, _) in demo.shown_cards() {
                let card = rect(demo, card);
                assert!(card.right <= list.right + 0.01 && card.bottom <= list.bottom + 0.01);
                if tops.last() != Some(&card.top) {
                    tops.push(card.top);
                }
            }
            tops.len()
        }

        demo.on_resized(2000, 768).unwrap();
        let wide = lines(&mut demo);
        demo.on_resized(1000, 768).unwrap();
        let narrow = lines(&mut demo);
        assert!(wide < narrow, "{wide} {narrow}");

        // The parts share the row as 1 : 2 : 3, without a gap.
        let [a, b, c] = demo.parts().map(|p| rect(&mut demo, p));
        assert_eq!((a.right, b.right), (b.left, c.left));
        assert!((b.width() - 2.0 * a.width()).abs() < 0.01);
        assert!((c.width() - 3.0 * a.width()).abs() < 0.01);

        // A card's button puts it first.
        let count = demo.shown_cards().len();
        let (card, button) = demo.shown_cards()[1];
        click(&mut demo, button);
        assert_eq!(demo.shown_cards()[0].0, card);

        let button = demo.button(Action::Hide);
        click(&mut demo, button);
        assert!(demo.shown_cards().len() < count);
        assert!(lines(&mut demo) < narrow);
        click(&mut demo, button);
        assert_eq!(demo.shown_cards().len(), count);

        let button = demo.button(Action::Add);
        click(&mut demo, button);
        assert_eq!(demo.shown_cards().len(), count + 1);
        let button = demo.button(Action::Remove);
        click(&mut demo, button);
        click(&mut demo, button);
        assert_eq!(demo.shown_cards().len(), count - 1);
        lines(&mut demo);
    }

    #[test]
    fn buttons_demo_shows_its_commands() {
        use super::super::demo_035_buttons::{ButtonsDemo, Command};
        use feather_ui::{Button, ButtonLook, Widget, WidgetId};
        let mut demo = ButtonsDemo::new(&SourceAssets).unwrap();
        demo.on_resized(1600, 768).unwrap();
        fn click(demo: &mut ButtonsDemo, id: WidgetId<Button>) {
            let rect = demo.hud().get(id).unwrap().base().rect();
            let (x, y) = (
                (rect.left + rect.right) / 2.0,
                (rect.top + rect.bottom) / 2.0,
            );
            for pressed in [true, false] {
                demo.on_mouse_button(MouseButton::Left, pressed, x, y)
                    .unwrap();
            }
            demo.on_mouse_left().unwrap();
            demo.update(0.1).unwrap();
        }
        let looks = |demo: &mut ButtonsDemo, command| -> Vec<ButtonLook> {
            let buttons = demo.buttons(command).into_iter();
            let hud = demo.hud();
            buttons.map(|b| hud.get(b).unwrap().look()).collect()
        };
        use ButtonLook::{Disabled, Normal, On};

        // In the toolbar and in the menu, whichever is clicked.
        for (button, look) in [(0, On), (1, Normal)] {
            let repeat = demo.buttons(Command::Repeat)[button];
            click(&mut demo, repeat);
            assert_eq!(looks(&mut demo, Command::Repeat), [look; 2]);
        }
        assert_eq!(looks(&mut demo, Command::Stop), [Disabled; 2]);
        let play = demo.buttons(Command::Play);
        click(&mut demo, play[1]);
        assert_eq!(looks(&mut demo, Command::Stop), [Normal; 2]);
        for &button in &play {
            let button = demo.hud().get(button).unwrap();
            assert_eq!(button.get_icon().unwrap().text(), "⏸");
        }

        // One enables the other.
        let (enable, count) = (
            demo.buttons(Command::Enable)[0],
            demo.buttons(Command::Count)[0],
        );
        let text = |demo: &mut ButtonsDemo| {
            let button = demo.hud().get(count).unwrap();
            button.get_label().unwrap().text().to_string()
        };
        click(&mut demo, count);
        assert_eq!(text(&mut demo), "Clicks: 0");
        click(&mut demo, enable);
        click(&mut demo, count);
        assert_eq!(text(&mut demo), "Clicks: 1");
        click(&mut demo, enable);
        click(&mut demo, count);
        assert_eq!(text(&mut demo), "Clicks: 1");

        // Another language makes the buttons as wide as their new texts.
        let width = |demo: &mut ButtonsDemo| demo.hud().get(enable).unwrap().base().rect().width();
        let english = width(&mut demo);
        let language = demo.buttons(Command::Language)[0];
        click(&mut demo, language);
        assert_eq!(text(&mut demo), "Kliknięcia: 1");
        assert_ne!(width(&mut demo), english);
    }

    #[test]
    fn display_demo_shows_the_safe_area() {
        use super::super::demo_036_display::DisplayDemo;
        use feather::featherapp::Insets;
        use feather_ui::Rect;
        let mut demo = DisplayDemo::new(&SourceAssets).unwrap();
        // A phone in landscape, its camera at the left.
        let mut display = Display {
            scale_factor: 3.0,
            safe_area: Insets {
                left: 90,
                top: 33,
                right: 34,
                bottom: 35,
            },
            full_screen: true,
        };
        demo.on_display_changed(&display).unwrap();
        demo.on_resized(2340, 1080).unwrap();
        let (lines, safe, targets) = demo.shown();
        assert_eq!(
            lines,
            [
                "Scale factor 3",
                "Left 90  top 33",
                "Right 34  bottom 35",
                "Window 2340 x 1080"
            ]
        );
        assert_eq!(safe, Rect::new(90.0, 33.0, 2306.0, 1045.0));
        assert_eq!(targets[0], Rect::from_size(90.0, 33.0, 144.0, 144.0));
        assert_eq!(targets[2], Rect::from_size(2162.0, 901.0, 144.0, 144.0));

        // The other way up: only the insets change.
        let insets = &mut display.safe_area;
        std::mem::swap(&mut insets.left, &mut insets.right);
        demo.on_display_changed(&display).unwrap();
        let (_, safe, _) = demo.shown();
        assert_eq!(safe, Rect::new(34.0, 33.0, 2250.0, 1045.0));
    }

    #[test]
    fn text_input_demo_edits_its_line() {
        use super::super::demo_037_text_input::TextInputDemo;
        use feather::textinput::TextState;
        use feather_ui::{Rect, Widget};
        fn state(demo: &mut TextInputDemo) -> TextState {
            let (hud, field) = demo.hud();
            hud.get(field).unwrap().state().clone()
        }
        /// The field and its cursor, in UI units.
        fn field(demo: &mut TextInputDemo) -> (Rect, Rect) {
            let (hud, field) = demo.hud();
            let field = hud.get(field).unwrap();
            (field.base().rect(), field.cursor_rect())
        }
        let mut demo = TextInputDemo::new(&SourceAssets).unwrap();
        demo.on_resized(2340, 1080).unwrap();
        let scale = 1080.0 / 768.0;
        // A click in the field starts typing.
        let (rect, _) = field(&mut demo);
        let (x, y) = (rect.right - 1.0, (rect.top + rect.bottom) / 2.0);
        assert!(!demo.wants_keys());
        demo.on_mouse_button(MouseButton::Left, true, x * scale, y * scale).unwrap();
        demo.on_mouse_button(MouseButton::Left, false, x * scale, y * scale).unwrap();
        assert!(demo.wants_keys());

        demo.on_text_input(&TextInput::Typed("ab")).unwrap();
        demo.on_text_input(&TextInput::Typed("ł😀")).unwrap();
        assert_eq!(state(&mut demo), TextState::new("abł😀"));
        demo.on_key_pressed(KeyCode::Backspace).unwrap();
        demo.on_key_repeated(KeyCode::Backspace).unwrap();
        demo.on_key_pressed(KeyCode::ArrowLeft).unwrap();
        demo.on_key_pressed(KeyCode::Delete).unwrap();
        assert_eq!(state(&mut demo), TextState::new("a"));

        // The on-screen keyboard's text; then its area, and a text wider than the field.
        let edited = TextState {
            text: "żó".repeat(200),
            selection: 800..800,
            composing: Some(796..800),
        };
        demo.on_text_input(&TextInput::Edited(&edited)).unwrap();
        assert_eq!(state(&mut demo), edited);
        demo.on_keyboard_area_changed(600).unwrap();
        let (rect, cursor) = field(&mut demo);
        assert!(rect.bottom * scale <= 480.0 && rect.top > 0.0, "{rect:?}");
        assert!(cursor.left > rect.left && cursor.right < rect.right, "{cursor:?}");
        demo.on_keyboard_area_changed(0).unwrap();
        assert!(field(&mut demo).0.bottom * scale > 800.0);

        demo.on_text_input(&TextInput::Action).unwrap();
        assert!(!demo.wants_keys());
        assert_eq!(state(&mut demo).composing, None);
        // By keyboard to the first button, which gives the focus to the field.
        demo.on_key_pressed(KeyCode::Tab).unwrap();
        assert!(!demo.wants_keys());
        demo.on_key_pressed(KeyCode::Enter).unwrap();
        assert!(demo.wants_keys());
    }

    #[test]
    fn cards_are_marked_with_the_keyboard() {
        use super::super::demo_033_cards::CardsDemo;
        let mut demo = CardsDemo::with_cards(&SourceAssets, 1000).unwrap();
        demo.on_resized(1600, 900).unwrap();
        assert!(!demo.wants_keys());
        demo.on_key_pressed(KeyCode::Tab).unwrap();
        assert!(demo.wants_keys());
        demo.on_key_pressed(KeyCode::ArrowDown).unwrap();
        for _ in 0..20 {
            demo.on_key_repeated(KeyCode::ArrowDown).unwrap();
        }
        demo.on_key_pressed(KeyCode::Enter).unwrap();
        demo.update(0.1).unwrap();
        let grid = demo.parts().0;
        let item = demo.hud().get(grid).unwrap().focused_item().unwrap();
        assert!(item > 20);
        let (_, button) = demo.card(item);
        let label = demo.hud().get(button).unwrap().get_label().unwrap();
        assert_eq!(label.text(), "Unmark");
        // On to the card's own button, where the arrows are the app's again.
        demo.on_key_pressed(KeyCode::Tab).unwrap();
        assert_eq!(demo.hud().focus(), Some(button.into()));
        assert!(!demo.wants_keys());
    }

    #[test]
    fn skybox_demo_turns_while_dragged() {
        fn look(demo: &mut Box<dyn Demo>) -> feather::math::Vec3 {
            let camera = demo.scene().active_camera().unwrap();
            camera.get_target_position() - camera.get_eye_position()
        }
        let mut demo = demo(38);
        demo.on_resized(1600, 900).unwrap();
        let scene = demo.scene();
        assert!(scene.get_node(scene.find_node("Sky").unwrap()).unwrap().is_sky());
        let start = look(&mut demo);
        demo.on_mouse_moved(300.0, 300.0).unwrap();
        assert_eq!(look(&mut demo), start);

        // The picture goes with the pointer: dragged to the right, the camera turns left.
        demo.on_mouse_button(MouseButton::Left, true, 300.0, 300.0).unwrap();
        demo.on_mouse_moved(1200.0, 300.0).unwrap();
        assert!(look(&mut demo).x < -0.99, "{:?}", look(&mut demo));
        // Dragged down, it looks up, but never quite straight up.
        demo.on_mouse_moved(1200.0, 9000.0).unwrap();
        assert!((0.99..0.999).contains(&look(&mut demo).z));

        demo.on_mouse_button(MouseButton::Left, false, 1200.0, 9000.0).unwrap();
        let end = look(&mut demo);
        demo.on_mouse_moved(0.0, 0.0).unwrap();
        assert_eq!(look(&mut demo), end);
    }

    #[test]
    fn close_demo_asks_about_unsaved_changes() {
        use feather::textinput::TextInput;
        use KeyCode::{ArrowRight, Enter, Escape, Tab};

        fn press(demo: &mut CloseDemo, key: KeyCode) {
            demo.on_key_pressed(key).unwrap();
            demo.on_key_released(key).unwrap();
        }
        // A demo whose text was saved as "One" and is "OneX" now.
        let changed = || {
            let settings = serde_json::json!({ "text": "One" });
            let mut demo = CloseDemo::new(&SourceAssets, Some(&settings)).unwrap();
            demo.on_resized(1600, 900).unwrap();
            assert!(!demo.is_changed());
            press(&mut demo, Tab);
            demo.on_text_input(&TextInput::Typed("X")).unwrap();
            assert!(demo.is_changed());
            demo
        };
        let saved = |demo: &CloseDemo| demo.settings().unwrap()["text"].clone();

        // Without changes the window closes, as with any other demo.
        let mut demo = CloseDemo::new(&SourceAssets, None).unwrap();
        assert!(demo.on_close_requested().unwrap());
        assert!(!demo.is_asking() && !demo.ends());

        // "Save" has the focus.
        let mut demo = changed();
        assert!(!demo.on_close_requested().unwrap());
        assert!(demo.is_asking() && !demo.ends());
        press(&mut demo, Enter);
        assert!(demo.ends());
        assert_eq!(saved(&demo), "OneX");

        // "Discard" is the next one. Closing again asks again, in the same dialog.
        let mut demo = changed();
        assert!(!demo.on_close_requested().unwrap());
        press(&mut demo, Tab);
        assert!(!demo.on_close_requested().unwrap());
        assert!(demo.is_asking() && !demo.ends());
        press(&mut demo, Enter);
        assert!(demo.ends());
        assert_eq!(saved(&demo), "One");

        // Esc is "Cancel": everything as before, and the next time it asks again.
        let mut demo = changed();
        assert!(!demo.on_close_requested().unwrap());
        // With the dialog open no key is the app's.
        assert!(demo.wants_keys());
        press(&mut demo, ArrowRight);
        press(&mut demo, Escape);
        assert!(!demo.is_asking() && !demo.ends() && demo.is_changed());
        assert!(!demo.on_close_requested().unwrap());
        assert!(demo.is_asking());
    }

    #[test]
    fn menus_demo_shows_one_description_in_three_ways() {
        use super::super::demo_040_menus::MenusDemo;
        use feather_ui::Rect;
        const SCALE: f32 = 900.0 / 768.0;

        fn click(demo: &mut MenusDemo, rect: Rect) {
            let x = (rect.left + rect.right) / 2.0 * SCALE;
            let y = (rect.top + rect.bottom) / 2.0 * SCALE;
            for pressed in [true, false] {
                demo.on_mouse_button(MouseButton::Left, pressed, x, y).unwrap();
            }
            demo.update(0.0).unwrap();
        }
        fn press(demo: &mut MenusDemo, keys: &[KeyCode]) {
            for &key in keys {
                demo.on_key_pressed(key).unwrap();
                demo.on_key_released(key).unwrap();
            }
        }
        use KeyCode::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp, End, Enter, Escape, Space, F10};

        let mut demo = MenusDemo::new(&SourceAssets).unwrap();
        demo.on_resized(1600, 900).unwrap();
        assert!(!demo.wants_keys());
        // The bar: to Playback, its last row, the sections, which begin at the checked one.
        press(&mut demo, &[F10]);
        assert!(demo.wants_keys());
        press(&mut demo, &[ArrowRight, End, ArrowRight, ArrowDown, Enter]);
        assert!(demo.said("Chosen: 43. Bridge"));
        assert!(!demo.wants_keys());
        // That one is checked now.
        press(&mut demo, &[F10, ArrowRight, End, ArrowRight, ArrowUp, Enter]);
        assert!(demo.said("Chosen: 42. Chorus"));

        // A shortcut works while a menu is open, and changes it.
        let (bar, [left, popup, right]) = demo.places();
        assert!(bar.top < left.top && left.right < popup.left && popup.right < right.left);
        click(&mut demo, popup);
        assert!(demo.wants_keys());
        press(&mut demo, &[Space, ArrowDown, Enter]);
        assert!(demo.said("Chosen: Pause"));

        // The check mark is what the engine tells, in all of them.
        for full_screen in [true, false] {
            let display = Display {
                full_screen,
                ..Display::default()
            };
            demo.on_display_changed(&display).unwrap();
            assert_eq!(demo.full_screen_checked(), [Some(full_screen); 2]);
        }

        // The same menu as a panel, one level after the other, and back.
        for button in [left, right] {
            click(&mut demo, button);
            press(&mut demo, &[ArrowDown, ArrowDown, Enter, End, Enter, End]);
            assert!(demo.hud().close_top().unwrap());
            press(&mut demo, &[ArrowLeft]);
            assert!(demo.wants_keys());
            press(&mut demo, &[Escape]);
            assert!(!demo.wants_keys());
            assert!(demo.said("Closed by User"));
        }
        click(&mut demo, left);
        press(&mut demo, &[F10]);
        assert!(demo.said("Closed by App"));

        // The pointer on a row with a submenu: frames until that opens, then none.
        press(&mut demo, &[F10, ArrowRight]);
        assert_eq!(demo.next_frame(), NextFrame::WhenNeeded);
        demo.on_mouse_moved((bar.left + 120.0) * SCALE, 212.0 * SCALE).unwrap();
        let mut frames = 0;
        while demo.next_frame() == NextFrame::Now {
            demo.update(frames as f32 / 60.0).unwrap();
            frames += 1;
            assert!(frames < 100);
        }
        assert!((10..30).contains(&frames), "{frames}");
        demo.on_mouse_wheel(0.0, -1.0, (bar.left + 300.0) * SCALE, 300.0 * SCALE).unwrap();
        press(&mut demo, &[Escape]);
        assert!(demo.wants_keys());
        press(&mut demo, &[Escape]);
        assert!(!demo.wants_keys());
    }

    #[test]
    fn popups_demo_opens_and_closes_its_layers() {
        use super::super::demo_039_popups::PopupsDemo;
        use feather_ui::PopupPlace;
        const SCALE: f32 = 900.0 / 768.0;

        fn click(demo: &mut PopupsDemo, text: &str) {
            let rect = demo.rect_of(text);
            let (x, y) = ((rect.left + rect.right) / 2.0, (rect.top + rect.bottom) / 2.0);
            for pressed in [true, false] {
                let (x, y) = (x * SCALE, y * SCALE);
                demo.on_mouse_button(MouseButton::Left, pressed, x, y).unwrap();
            }
            demo.update(0.0).unwrap();
        }

        let mut demo = PopupsDemo::new(&SourceAssets).unwrap();
        demo.on_resized(1600, 900).unwrap();
        // Each popup is inside, beside its button.
        let edges = demo.edges();
        assert_eq!(edges.len(), 8);
        for &button in &edges {
            let rect = demo.hud().widget(button).unwrap().base().rect();
            let middle = ((rect.left + rect.right) / 2.0, (rect.top + rect.bottom) / 2.0);
            for pressed in [true, false] {
                let (x, y) = (middle.0 * SCALE, middle.1 * SCALE);
                demo.on_mouse_button(MouseButton::Left, pressed, x, y).unwrap();
            }
            demo.update(0.0).unwrap();
            let menu = demo.menu_rect().expect("no menu opened");
            let area = demo.area();
            assert!(menu.left >= area.left && menu.right <= area.right, "{menu:?}");
            assert!(menu.top >= area.top && menu.bottom <= area.bottom, "{menu:?}");
            let apart = menu.left >= rect.right
                || menu.right <= rect.left
                || menu.top >= rect.bottom
                || menu.bottom <= rect.top;
            assert!(apart, "{menu:?} covers {rect:?}");
            // The same again is outside of it.
            let (x, y) = (middle.0 * SCALE, middle.1 * SCALE);
            demo.on_mouse_button(MouseButton::Left, true, x, y).unwrap();
            demo.on_mouse_button(MouseButton::Left, false, x, y).unwrap();
            assert!(demo.menu_rect().is_none());
        }

        // A popup in a popup, and a dialog from there, which closes them.
        click(&mut demo, "Dialog");
        demo.on_key_pressed(KeyCode::Escape).unwrap();
        demo.on_key_released(KeyCode::Escape).unwrap();
        demo.open_menu(PopupPlace::Below(edges[0])).unwrap();
        demo.update(0.0).unwrap();
        click(&mut demo, "Submenu");
        click(&mut demo, "A dialog");
        assert!(demo.hud().is_dialog_open());
        assert!(demo.menu_rect().is_none());
        // The field has the focus; the app's keys are the dialog's.
        assert!(demo.wants_keys());
        demo.on_text_input(&TextInput::Typed("x")).unwrap();
        demo.on_key_pressed(KeyCode::Enter).unwrap();
        assert!(demo.hud().top_layer().is_none());
        assert!(demo.said("Saved \"Autumn Riverx\""));
        demo.on_key_released(KeyCode::Enter).unwrap();
        assert!(!demo.wants_keys());

        // Above an on-screen keyboard.
        click(&mut demo, "Dialog");
        demo.on_keyboard_area_changed(450).unwrap();
        demo.update(0.0).unwrap();
        assert!(demo.rect_of("Save").bottom * SCALE <= 450.0);
        // Esc is "Cancel".
        demo.on_key_pressed(KeyCode::Escape).unwrap();
        assert!(demo.hud().top_layer().is_none());
        assert!(demo.said("Cancelled"));
    }

    #[test]
    fn the_apps_keys_are_the_demos_while_it_is_typing() {
        let mut app = test_app(Some(37)).unwrap();
        app.on_resized(1024, 768).unwrap();
        app.demo.on_mouse_button(MouseButton::Left, true, 500.0, 630.0).unwrap();
        assert!(app.demo.wants_keys(), "the click missed the field");
        app.on_key_pressed(KeyCode::KeyH).unwrap();
        app.on_key_pressed(KeyCode::ArrowLeft).unwrap();
        assert!(!app.hud_hidden);
        assert_eq!(app.demo_index, 37);
        app.on_key_pressed(KeyCode::Escape).unwrap();
        // Held down, the app's keys do nothing more.
        app.on_key_pressed(KeyCode::ArrowLeft).unwrap();
        app.on_key_repeated(KeyCode::ArrowLeft).unwrap();
        assert_eq!(app.demo_index, 36);
    }

    #[test]
    fn a_new_demo_is_told_of_the_display() {
        let mut app = test_app(Some(35)).unwrap();
        let display = Display {
            scale_factor: 1.25,
            ..Display::default()
        };
        app.on_display_changed(&display).unwrap();
        app.on_resized(1280, 720).unwrap();
        app.show_demo(36).unwrap();
        // The demo's HUD is in density-independent pixels.
        let camera = app.demo.scene().active_camera_mut().unwrap();
        camera.set_screen_dimention(1280, 720);
        assert_eq!(camera.get_visible_size(), Some((1024.0, 576.0)));
    }

    /// Not a test: times the CPU's work for a frame of demo 33, at rest and while a finger drags
    /// its cards, without a GPU. Run it in release:
    /// `cargo test --release -p testapp -- --ignored scrolling_benchmark --nocapture`.
    #[test]
    #[ignore]
    fn scrolling_benchmark() {
        use super::super::demo_033_cards::CardsDemo;
        const FRAMES: usize = 1200;
        fn median(times: &mut [f64]) -> (f64, f64) {
            times.sort_by(f64::total_cmp);
            (times[times.len() / 2], times[times.len() * 95 / 100])
        }
        for count in [100, 1000, 100_000] {
            let mut demo = CardsDemo::with_cards(&SourceAssets, count).unwrap();
            demo.on_pointer_kind(PointerKind::Touch).unwrap();
            demo.on_resized(1600, 900).unwrap();
            demo.update(0.0).unwrap();
            demo.scene().build_missing_mesh_buffers().unwrap();
            let (x, mut y, mut way) = (900.0, 450.0, -8.0);
            for scrolling in [false, true] {
                if scrolling {
                    demo.on_mouse_button(MouseButton::Left, true, x, y).unwrap();
                }
                let (mut updates, mut scenes, mut drawn) = (Vec::new(), Vec::new(), 0);
                for frame in 1..=FRAMES {
                    let start = Instant::now();
                    if scrolling {
                        // 8 pixels a frame, back and forth over two thirds of 100 cards.
                        if frame % 200 == 0 {
                            way = -way;
                        }
                        y += way;
                        demo.on_mouse_moved(x, y).unwrap();
                    }
                    let time = frame as f32 / 60.0 + if scrolling { 100.0 } else { 0.0 };
                    demo.update(time).unwrap();
                    updates.push(start.elapsed().as_secs_f64() * 1e6);

                    let start = Instant::now();
                    let scene = demo.scene();
                    scene.update_nodes();
                    let camera = scene.active_camera_mut().unwrap();
                    camera.set_screen_dimention(1600, 900);
                    let matrix = camera.get_projection() * camera.get_view();
                    let culling = Culling::new(&matrix, None).with_target_size(1600, 900);
                    drawn = scene.draw_items(Some(&culling)).len();
                    scenes.push(start.elapsed().as_secs_f64() * 1e6);
                }
                let (update, update_95) = median(&mut updates);
                let (scene, _) = median(&mut scenes);
                let what = if scrolling { "scrolling" } else { "at rest" };
                println!(
                    "{count} cards, {what}: update {update:.1} us (95 %: {update_95:.1}), \
                     the scene's nodes {scene:.1} us, {drawn} drawn"
                );
            }
        }
    }
}
