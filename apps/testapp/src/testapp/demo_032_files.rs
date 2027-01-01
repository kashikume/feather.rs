use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use feather::math::Vec4;
use feather::scene::Scene;
use feather::text::{create_text_material, TextBuilder};
use feather_audio::{Audio, AudioSettings, PlayOptions, Sound, Voice};
use feather_files::{Answer, DialogId, Dialogs, FileError, FileFilter, UserFile, UserFolder};
use feather_ui::widget::quad_transform;
use feather_ui::{
    Align, Button, ButtonLook, Hud, Label, LayoutContext, Rect, UiEvent, Widget, WidgetBase,
    WidgetId,
};

use super::testapp::{Demo, DemoContext};

/// The UI is laid out as if the window were this many pixels high, like the app's HUD.
const UI_HEIGHT: f32 = 768.0;
/// Room left free for the app's HUD's buttons on the sides.
const SIDE_ROOM: f32 = 84.0;
const MARGIN: f32 = 16.0;
const GAP: f32 = 10.0;
const TRACK_HEIGHT: f32 = 24.0;
const MARKER_WIDTH: f32 = 24.0;
/// How long the marker takes from one end of the track to the other, in seconds.
const MARKER_TIME: f32 = 3.0;
const BUTTON_HEIGHT: f32 = 64.0;
const TEXT_HEIGHT: f32 = 22.0;
/// How often the frames' numbers are updated, in seconds.
const STATS_PERIOD: f32 = 0.5;

/// The most files of a folder that are shown.
const FILES_SHOWN: usize = 8;
/// The most characters of a file that are shown, and of a name.
const CONTENTS_SHOWN: usize = 60;
const NAME_SHOWN: usize = 40;

/// What the demo's buttons do, in the order they are laid out: `COLUMNS` to a row.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    Open,
    Save,
    Folder,
    Sound,
    Again,
    Write,
    NewFile,
    Forget,
}

const COLUMNS: usize = 4;
const BUTTONS: [(Action, &str); 8] = [
    (Action::Open, "1 Open a file"),
    (Action::Save, "2 Save a file"),
    (Action::Folder, "3 Choose a folder"),
    (Action::Sound, "4 Sound"),
    (Action::Again, "5 Read all again"),
    (Action::Write, "6 Write the saved"),
    (Action::NewFile, "7 New in the folder"),
    (Action::Forget, "8 Forget all"),
];

/// What was chosen last, kept in the app's settings.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Choices {
    opened: Option<UserFile>,
    /// The only file the demo writes to, besides those it makes in the folder.
    saved: Option<UserFile>,
    folder: Option<UserFolder>,
}

/// The parts of the text, each about one choice.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Opened,
    Saved,
    Folder,
}

/// Demo 32: files the user chooses (`feather_files`).
///
/// The first row of buttons opens the system's dialogs. What is chosen is read, written and
/// listed on worker threads and shown below, and kept in the app's settings: after a restart
/// the demo opens it all again, without asking. The second row works on what was chosen.
/// Saving writes to the file at once; "Write" replaces its contents, by turns with longer and
/// shorter ones, and reads them back.
///
/// The marker at the top moves evenly and a phrase can be played, also while a dialog is open;
/// the last line has the longest time between two frames since the last dialog was asked for.
pub struct FilesDemo {
    hud: Hud,
    track: WidgetId<Track>,
    buttons: Vec<(WidgetId<Button>, Action)>,
    text: WidgetId<Label>,
    caption: String,

    dialogs: Rc<RefCell<Dialogs>>,
    /// The question asked last, and by which button.
    question: Option<(DialogId, Action)>,
    choices: Choices,
    /// What is shown about each part.
    parts: [String; 3],
    /// What the worker threads have done.
    results: Receiver<(Part, String)>,
    done: Sender<(Part, String)>,

    audio: Audio,
    phrase: Voice,
    frame: Option<Instant>,
    longest_frame: Duration,
    stats: String,
    stats_shown: f32,
}

impl FilesDemo {
    pub fn new(cx: &DemoContext) -> Result<Self> {
        let mut scene = Scene::load(cx.assets, "demo_032_files_scene.json")?;
        let find = |what: &str, handle: Option<usize>| {
            handle.ok_or_else(|| anyhow!("the scene has no {what}"))
        };
        let font = find("atlas `Font`", scene.find_atlas("Font"))?;
        let text_shader = find("shader `Text`", scene.find_shader("Text"))?;
        let material = |name: &str| find(&format!("material `{name}`"), scene.find_material(name));
        let track = Track {
            base: WidgetBase::new(),
            materials: [material("Track")?, material("Marker")?],
            nodes: Vec::new(),
        };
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
        let track = hud.add(track)?;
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
        let text = Label::new(builder, text, "").with_align(Align::Start, Align::Start);
        let text = hud.add(text)?;
        let root = hud.add(Page {
            base: WidgetBase::new(),
            track: track.untyped(),
            buttons: buttons.iter().map(|(id, _)| id.untyped()).collect(),
            text: text.untyped(),
        })?;
        hud.set_root(Some(root.into()));
        hud.set_window_size(1024, 768);

        let audio = if cfg!(test) {
            Audio::silent(AudioSettings::default())
        } else {
            Audio::new(AudioSettings::default())
        };
        let phrase = Sound::decode(&cx.assets.get_asset("demo_030_phrase.wav")?)
            .map_err(|e| anyhow!("demo_030_phrase.wav: {e}"))?;
        let options = PlayOptions {
            region: Some(phrase.whole()),
            volume: 0.5,
            ..Default::default()
        };
        let phrase = audio.play(&phrase, options)?;
        phrase.pause();

        let choices = match cx.settings {
            Some(settings) => serde_json::from_value(settings.clone()).unwrap_or_else(|e| {
                log::warn!("Ignoring the files chosen before: {e}");
                Choices::default()
            }),
            None => Choices::default(),
        };
        let (done, results) = channel();
        let mut demo = Self {
            hud,
            track,
            buttons,
            text,
            caption: "nothing asked yet".into(),
            dialogs: cx.dialogs.clone(),
            question: None,
            choices,
            parts: Default::default(),
            results,
            done,
            audio,
            phrase,
            frame: None,
            longest_frame: Duration::ZERO,
            stats: String::new(),
            stats_shown: f32::NEG_INFINITY,
        };
        demo.read_all();
        demo.show_text();
        demo.hud.update()?;
        Ok(demo)
    }

    fn act(&mut self, action: Action) {
        let mut dialogs = self.dialogs.borrow_mut();
        let question = match action {
            Action::Open => Some(dialogs.open_file(&filters())),
            Action::Save => Some(dialogs.save_file("Feather: a test", &filters()[2])),
            Action::Folder => Some(dialogs.choose_folder()),
            _ => None,
        };
        drop(dialogs);
        if let Some(id) = question {
            self.question = Some((id, action));
            self.longest_frame = Duration::ZERO;
            self.caption = "asking".into();
        }
        match action {
            Action::Open | Action::Save | Action::Folder => {}
            Action::Sound => {
                if self.phrase.is_paused() {
                    self.phrase.resume();
                } else {
                    self.phrase.pause();
                }
            }
            Action::Again => self.read_all(),
            Action::Write => self.write_saved(),
            Action::NewFile => {
                if let Some(folder) = self.choices.folder.clone() {
                    self.work(Part::Folder, move || {
                        let file = folder.create_file("Feather: new.txt")?;
                        file.write(b"Made by the feather test app.")?;
                        Ok(format!(
                            "Made \"{}\". {}",
                            short(file.name()),
                            list_folder(&folder)?
                        ))
                    });
                }
            }
            Action::Forget => self.forget(),
        }
        self.show_text();
    }

    /// Does `job` on a worker thread: files can take seconds. What it returns is shown as
    /// `part`.
    fn work(
        &mut self,
        part: Part,
        job: impl FnOnce() -> std::result::Result<String, FileError> + Send + 'static,
    ) {
        self.parts[part as usize] = "...".into();
        let done = self.done.clone();
        std::thread::spawn(move || {
            let text = match job() {
                Ok(text) => text,
                Err(FileError::Gone(e)) => format!("MISSING: {e}"),
                Err(FileError::NoAccess(e)) => format!("NO ACCESS, choose it again: {e}"),
                Err(FileError::Other(e)) => format!("ERROR: {e}"),
            };
            log::info!("{part:?}: {text}");
            // Nobody listens any more when another demo is shown.
            let _ = done.send((part, text));
        });
    }

    fn read_all(&mut self) {
        if let Some(file) = self.choices.opened.clone() {
            self.work(Part::Opened, move || read_file(&file));
        }
        if let Some(file) = self.choices.saved.clone() {
            self.work(Part::Saved, move || read_file(&file));
        }
        if let Some(folder) = self.choices.folder.clone() {
            self.work(Part::Folder, move || list_folder(&folder));
        }
    }

    /// Replaces the contents of the file chosen to save to: long ones with short ones and the
    /// other way round.
    fn write_saved(&mut self) {
        let Some(file) = self.choices.saved.clone() else {
            return;
        };
        self.work(Part::Saved, move || {
            let long = file.read()?.len() < 1000;
            let text = if long {
                "Written by the feather test app, at length. ".repeat(50)
            } else {
                "Written by the feather test app, briefly.".to_string()
            };
            file.write(text.as_bytes())?;
            let same = file.read()? == text.as_bytes();
            Ok(format!(
                "{}, {}",
                if same { "Written" } else { "WRITTEN WRONG" },
                read_file(&file)?
            ))
        });
    }

    fn forget(&mut self) {
        let choices = std::mem::take(&mut self.choices);
        self.parts = Default::default();
        std::thread::spawn(move || {
            let files = [choices.opened, choices.saved];
            let files = files.iter().flatten().map(UserFile::give_up_access);
            let folder = choices.folder.iter().map(UserFolder::give_up_access);
            for e in files.chain(folder).filter_map(|given| given.err()) {
                log::warn!("Giving up the access failed: {e}");
            }
        });
    }

    /// Takes the answers of the dialogs, and what the worker threads have done.
    fn take_results(&mut self) {
        let mut changed = false;
        loop {
            // Not kept borrowed while the answer is dealt with.
            let answer = self.dialogs.borrow_mut().take_answer();
            let Some((id, answer)) = answer else {
                break;
            };
            let stats = self.audio.stats();
            log::info!(
                "{id:?}: {answer:?}. Longest time between frames since asking {:.1} ms, \
                 {} voices, {} underruns",
                self.longest_frame.as_secs_f64() * 1000.0,
                stats.voices,
                stats.underruns
            );
            self.answered(id, answer);
            changed = true;
        }
        while let Ok((part, text)) = self.results.try_recv() {
            self.parts[part as usize] = text;
            changed = true;
        }
        if changed {
            self.show_text();
        }
    }

    fn answered(&mut self, id: DialogId, answer: Answer) {
        let asked = self.question.filter(|(question, _)| *question == id);
        self.caption = match (answer, asked) {
            // Asked before the demo was left and shown again.
            (_, None) => return,
            (Answer::File(file), Some((_, Action::Save))) => {
                let caption = format!("saving \"{}\"", short(file.name()));
                self.choices.saved = Some(file);
                self.write_saved();
                caption
            }
            (Answer::File(file), _) => {
                let caption = format!("opened \"{}\"", short(file.name()));
                self.choices.opened = Some(file.clone());
                self.work(Part::Opened, move || read_file(&file));
                caption
            }
            (Answer::Folder(folder), _) => {
                let caption = format!("chose \"{}\"", short(folder.name()));
                self.choices.folder = Some(folder.clone());
                self.work(Part::Folder, move || list_folder(&folder));
                caption
            }
            (Answer::WrongKind { name }, _) => format!("\"{}\" is of another kind", short(&name)),
            (Answer::Cancelled, _) => "cancelled".into(),
            (Answer::Failed(e), _) => format!("failed: {e}"),
        };
    }

    /// Whether the sound plays, and which buttons have a file or folder to work with.
    fn show_states(&mut self) -> Result<()> {
        let chosen = &self.choices;
        for &(button, action) in &self.buttons {
            let enabled = match action {
                Action::Again | Action::Forget => *chosen != Choices::default(),
                Action::Write => chosen.saved.is_some(),
                Action::NewFile => chosen.folder.is_some(),
                Action::Open | Action::Save | Action::Folder | Action::Sound => true,
            };
            let on = action == Action::Sound && !self.phrase.is_paused();
            self.hud.set_button_enabled(button, enabled)?;
            self.hud.set_button_on(button, on)?;
        }
        Ok(())
    }

    fn show_text(&mut self) {
        let part = |part: Part, nothing: &str| {
            let text = &self.parts[part as usize];
            if text.is_empty() {
                nothing.to_string()
            } else {
                text.clone()
            }
        };
        let text = format!(
            "Opened: {}\nSaved: {}\nFolder: {}\n{}",
            part(Part::Opened, "nothing yet"),
            part(Part::Saved, "nothing yet"),
            part(Part::Folder, "none yet"),
            self.stats,
        );
        self.hud.get_mut(self.text).unwrap().set_text(text);
    }

    #[cfg(test)]
    pub fn text(&self) -> &str {
        self.hud.get(self.text).unwrap().text()
    }

    /// Does what the buttons were clicked for.
    fn handle_events(&mut self) {
        for event in self.hud.take_events() {
            if let UiEvent::Clicked { widget } = event {
                let button = self.buttons.iter().find(|(id, _)| *id == widget);
                if let Some(&(_, action)) = button {
                    self.act(action);
                }
            }
        }
    }
}

/// What can be opened. Saving uses the last.
fn filters() -> [FileFilter; 3] {
    [
        FileFilter::new("Songs", &["gpd"]),
        FileFilter::new("Tabs", &["gp3", "gp4", "gp5", "gpx", "gp"]),
        FileFilter::new("Texts", &["txt"]),
    ]
}

fn short(name: &str) -> String {
    match name.char_indices().nth(NAME_SHOWN) {
        Some((end, _)) => format!("{}...", &name[..end]),
        None => name.to_string(),
    }
}

/// The file's name, size and beginning.
fn read_file(file: &UserFile) -> std::result::Result<String, FileError> {
    let start = Instant::now();
    let data = file.read()?;
    let time = start.elapsed();
    let beginning: String = String::from_utf8_lossy(&data[..data.len().min(4 * CONTENTS_SHOWN)])
        .chars()
        .take(CONTENTS_SHOWN)
        .map(|c| if c.is_ascii_graphic() { c } else { ' ' })
        .collect();
    Ok(format!(
        "\"{}\", {} bytes in {:.1} ms\n    {}",
        short(file.name()),
        data.len(),
        time.as_secs_f64() * 1000.0,
        beginning
    ))
}

/// How much is in the folder and those in it, and its first files.
fn list_folder(folder: &UserFolder) -> std::result::Result<String, FileError> {
    let start = Instant::now();
    let mut waiting = vec![folder.clone()];
    let (mut folders, mut files, mut size, mut complete) = (0, 0, 0, true);
    let mut first = Vec::new();
    while let Some(folder) = waiting.pop() {
        let listing = folder.list()?;
        folders += 1;
        complete &= listing.complete;
        for listed in &listing.files {
            files += 1;
            size += listed.size.unwrap_or(0);
            if first.len() < FILES_SHOWN {
                let age = listed.modified.and_then(|m| m.elapsed().ok());
                first.push(format!(
                    "    {} / {}, {} bytes, changed {} days ago",
                    short(folder.name()),
                    short(listed.file.name()),
                    listed.size.map_or("?".into(), |size| size.to_string()),
                    age.map_or("?".into(), |age| (age.as_secs() / 86400).to_string()),
                ));
            }
        }
        waiting.extend(listing.folders.into_iter().rev().map(|f| f.folder));
    }
    Ok(format!(
        "\"{}\", {files} files in {folders} folders, {size} bytes, listed in {:.1} ms{}\n{}",
        short(folder.name()),
        start.elapsed().as_secs_f64() * 1000.0,
        if complete { "" } else { ", NOT ALL" },
        first.join("\n")
    ))
}

impl Demo for FilesDemo {
    fn scene(&mut self) -> &mut Scene {
        self.hud.scene_mut()
    }

    fn update(&mut self, time: f32) -> Result<()> {
        self.audio.update();
        self.take_results();
        let now = Instant::now();
        if let Some(frame) = self.frame.replace(now) {
            self.longest_frame = self.longest_frame.max(now - frame);
        }
        if time - self.stats_shown >= STATS_PERIOD {
            self.stats_shown = time;
            self.stats = format!(
                "Longest time between frames since asking: {:.1} ms{}",
                self.longest_frame.as_secs_f64() * 1000.0,
                if self.dialogs.borrow().is_open() {
                    ", a dialog is open"
                } else {
                    ""
                }
            );
            self.show_text();
        }
        self.show_states()?;
        self.hud.update()?;
        // There and back.
        let way = (time / MARKER_TIME) % 2.0;
        let place = if way > 1.0 { 2.0 - way } else { way };
        if let Some((node, rect)) = self.hud.get(self.track).unwrap().marker_at(place) {
            let node = self.hud.scene_mut().get_node_mut(node).unwrap();
            node.set_transform(quad_transform(rect, 0.2));
        }
        Ok(())
    }

    fn caption(&self) -> Option<&str> {
        Some(&self.caption)
    }

    fn settings(&self) -> Option<serde_json::Value> {
        serde_json::to_value(&self.choices).ok()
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
        const KEYS: [KeyCode; 8] = [
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Digit3,
            KeyCode::Digit4,
            KeyCode::Digit5,
            KeyCode::Digit6,
            KeyCode::Digit7,
            KeyCode::Digit8,
        ];
        if let Some(index) = KEYS.iter().position(|&k| k == key) {
            self.act(BUTTONS[index].0);
        }
        Ok(())
    }

    fn on_suspended(&mut self) -> Result<()> {
        self.audio.suspend();
        Ok(())
    }

    fn on_resumed(&mut self) -> Result<()> {
        self.audio.resume();
        // The time in the background isn't one between frames.
        self.frame = None;
        Ok(())
    }
}

/// Lays the demo out: the marker's track, the buttons in rows and the text, from the top down.
struct Page {
    base: WidgetBase,
    track: WidgetId,
    buttons: Vec<WidgetId>,
    text: WidgetId,
}

impl Widget for Page {
    fn base(&self) -> &WidgetBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut WidgetBase {
        &mut self.base
    }

    fn children(&self) -> Vec<WidgetId> {
        let mut children = vec![self.track, self.text];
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
        let mut places = vec![(self.track, row(TRACK_HEIGHT))];
        let column = (width + GAP) / COLUMNS as f32;
        for buttons in self.buttons.chunks(COLUMNS) {
            let rect = row(BUTTON_HEIGHT);
            for (i, &button) in buttons.iter().enumerate() {
                let left = rect.left + i as f32 * column;
                let place = Rect::from_size(left, rect.top, column - GAP, rect.height());
                places.push((button, place));
            }
        }
        places.push((self.text, row(TEXT_HEIGHT)));
        Ok(places)
    }
}

/// A bar with a marker on it, moved by the demo.
struct Track {
    base: WidgetBase,
    /// Of the bar and the marker.
    materials: [usize; 2],
    nodes: Vec<usize>,
}

impl Track {
    /// The marker's node, once laid out, and its place at `part` (0 to 1) of the way.
    fn marker_at(&self, part: f32) -> Option<(usize, Rect)> {
        let rect = self.base.rect();
        let x = part * (rect.width() - MARKER_WIDTH);
        let place = Rect::from_size(x, 0.0, MARKER_WIDTH, rect.height());
        Some((*self.nodes.last()?, place))
    }
}

impl Widget for Track {
    fn base(&self) -> &WidgetBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut WidgetBase {
        &mut self.base
    }

    fn arrange(&mut self, cx: &mut LayoutContext) -> Result<Vec<(WidgetId, Rect)>> {
        if self.nodes.is_empty() {
            for material in self.materials {
                self.nodes.push(cx.create_quad(Some(material))?);
            }
        }
        let rect = self.base.rect();
        let bar = Rect::from_size(0.0, 0.0, rect.width(), rect.height());
        cx.set_transform(self.nodes[0], quad_transform(bar, 0.0))?;
        Ok(Vec::new())
    }
}
