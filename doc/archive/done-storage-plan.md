# App storage, like the assets provider but writable: plan (done)

Implemented on 2026-11-24; see *Done* at the end for what changed from the plan and what is
still to check. The plan is kept as written.

Goal: an API **like `AssetsProvider`, but for the app's own data**: files the app writes and
reads back, so its state survives between runs. On Android the files go to the app's private
storage (`/data/data/<package>/files`); on Windows to a directory the app names, inside the
user's home directory (`%LOCALAPPDATA%\<name>`, i.e. `C:\Users\<user>\AppData\Local\<name>`).
First use: the test app remembers which demo was shown and starts with it again.

File references are relative to `crates/feather/src/`.

## What the C++ engine and GuitarPrompter do

- **C++ feather**: nothing. `feather::AssetManager` (`feather-AssetManager.h`) only reads:
  `open(path)` and `enumerate_files(dir)`, from the APK or from a directory.
- **GuitarPrompter** keeps its user settings in one JSON file, `prompter::Config`
  (`src/gp/config/gp.config.cpp`), outside the engine:
  - **Where**: the platform's `main` gives the path to `Application`:
    - Windows (`platform/windows/gp/application/gp.winapp.cpp`):
      `easywin::getAppDataFolderPath(u8"GuitarPrompter") / "config.json"`, which is
      `SHGetFolderPathAndSubDirW(CSIDL_FLAG_CREATE | CSIDL_LOCAL_APPDATA, ..., "GuitarPrompter")`
      (`contrib/easywin/src/easywin-tools.cpp`): `%LOCALAPPDATA%\GuitarPrompter`, created if
      missing. The same folder also holds `converted.mp3` (`gp.utils.winAudioConverter.cpp`).
    - Android (`platform/android/gp/application/main.cpp`):
      `pApp->activity->internalDataPath / "user_config.json"`.
  - **Reading** (`Config::reload`): defaults from the assets' `config/*.json` and
    `config/<platform>/*.json`, merged; then the user file over them. A missing or broken user
    file gives an empty object (logged).
  - **Saving** (`Config::saveUserData`): only when dirty; writes `<file>_next`, removes
    `<file>_old`, renames `<file>` to `<file>_old`, then `<file>_next` to `<file>`.
    Each change asks for a save (`setOnSaveRequired`), which `Application::scheduleConfigSave`
    runs on a background task after 200 ms.
  - **Not to port**:
    - The save swap has a moment with no `<file>` at all (between the two renames); a crash
      there loses the settings, and `reload` never looks at `_old`. The second rename's error
      is only an `assert`, and the first's `ec` is overwritten by it.
    - The `ofstream` write isn't checked or flushed to disk before the renames.
    - Android: nothing saves on pause; the save is only the delayed task after a change, so
      a change made just before the app is killed in the background may be lost.

So the idea to keep: a per-app directory (local AppData / internal data path) that the
platform's entry point finds and gives to the app, and files replaced whole, safely.

## What feather.rs has today

- `AssetsProvider` (`assetsprovider.rs`): `get_asset(name) -> Result<Vec<u8>>`, names relative
  with `/`. `WindowsAssetsProvider` (a directory next to the executable, from
  `create_assets_provider(dir)`), `AndroidAssetsProvider::new(&AndroidApp)` (the APK through
  `AAssetManager`), `MemoryAssetsProvider` in tests.
- `android-activity` 0.6 (through winit) has `AndroidApp::internal_data_path()` and
  `external_data_path()` (`Option<PathBuf>`). Nothing uses them yet.
- `serde` and `serde_json` are already dependencies of `feather`.
- `FeatherApp` has `on_destroy`, called on exit (`App::destroy`). There is **no call when the
  app is suspended**: on Android, `Runner::suspended` (`app.rs`) ends gestures and drops the
  surface, but doesn't tell the app. After that Android may kill the process without any
  further call, so `on_destroy` alone can't be where state is saved.
- The Android manifest doesn't set `android:allowBackup`, so it is on (Android's Auto Backup
  copies the app's files to the user's Google account, and restores them on reinstall).

## Proposal

### The interface

```rust
/// Platform-independent storage of the app's own data: files it writes and reads back, kept
/// between runs.
///
/// - Windows: a directory in the user's local application data,
///   `%LOCALAPPDATA%\<app_dir>` (`create_storage_provider`).
/// - Android: the app's internal storage, `/data/data/<package>/files`
///   (`DirStorageProvider::android`), private to the app, removed when it is uninstalled.
///
/// Names are paths relative to the storage root with `/` as separator, like asset names, e.g.
/// `"state.json"` or `"scores/level1.bin"`. `..`, absolute paths and empty names are refused.
pub trait StorageProvider {
    /// The contents of `name`, or `None` when there is no such file.
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>>;
    /// Replaces `name` with `data`, as a whole: after a crash or a power cut it holds either the
    /// old contents or the new ones, never a mix. Creates the directories it needs.
    fn write(&self, name: &str, data: &[u8]) -> Result<()>;
    /// Removes `name`; no error when it doesn't exist.
    fn remove(&self, name: &str) -> Result<()>;
    /// Whether `name` exists.
    fn exists(&self, name: &str) -> Result<bool>;
    /// The names of the files directly in directory `dir` ("" for the root), sorted.
    fn list(&self, dir: &str) -> Result<Vec<String>>;
    /// The directory on disk, for logs and for files the app opens itself; `None` for storage
    /// that isn't on disk (tests).
    fn get_base_dir(&self) -> Option<&Path>;
}

/// `read` of a JSON file, parsed into `T`; `None` when there is no file.
pub fn read_json<T: DeserializeOwned>(storage: &dyn StorageProvider, name: &str)
    -> Result<Option<T>>;
/// `write` of `value` as pretty JSON.
pub fn write_json<T: Serialize>(storage: &dyn StorageProvider, name: &str, value: &T)
    -> Result<()>;
```

A missing file is `Ok(None)`, not an error: "first run" is the normal case, and the app falls
back to defaults. A file that exists but can't be read or parsed is an error; the app decides
(the test app logs it and uses the defaults).

`read_json`/`write_json` are free functions, because generic methods would stop the trait being
used as `dyn StorageProvider`, the way `AssetsProvider` is passed around.

### One implementation for both platforms

Both platforms store plain files in a directory, so unlike the assets there is **one**
implementation, `DirStorageProvider` (`dirstorageprovider.rs`), with a constructor per platform
finding the directory:

```rust
pub struct DirStorageProvider { base_dir: PathBuf }

impl DirStorageProvider {
    /// Storage in `base_dir` as given; it is created on the first `write`. Tests, and apps that
    /// want their own place.
    pub fn from_path(base_dir: impl Into<PathBuf>) -> Self;

    /// Windows: `%LOCALAPPDATA%\<app_dir>`, created now.
    #[cfg(windows)]
    pub fn local_app_data(app_dir: &str) -> Result<Self>;

    /// Android: the activity's internal data path, created now.
    #[cfg(target_os = "android")]
    pub fn android(app: &AndroidApp) -> Result<Self>;
}

/// Windows: `DirStorageProvider::local_app_data(app_dir)`, boxed (like `create_assets_provider`).
#[cfg(windows)]
pub fn create_storage_provider(app_dir: &str) -> Result<Box<dyn StorageProvider>>;
```

- **Windows directory**: `%LOCALAPPDATA%` (the same folder as GuitarPrompter's
  `CSIDL_LOCAL_APPDATA`), found with `SHGetKnownFolderPath(FOLDERID_LocalAppData)` through
  `windows-sys` (already in `Cargo.lock` through winit; it would become a direct,
  Windows-only dependency with the `Win32_UI_Shell` feature). Not from the `LOCALAPPDATA`
  environment variable: it can be missing or changed when the app is started from another
  process. `app_dir` must be a single directory name (refused with `/`, `\`, `..`).
  Local, not roaming, AppData: state is about this machine (window size, last demo), and it
  isn't copied around domain logins.
- **Android directory**: `app.internal_data_path()`; `None` is an error ("no internal data
  path"). External storage isn't offered: it needs no permission only for app-specific dirs,
  can be unmounted, and isn't needed for app state.
- **Safe writes** (fixing the C++ gap): write `<name>.tmp` in the same directory, `sync_all`
  it, then `std::fs::rename` it over `<name>`. On Windows Rust's `rename` is
  `MoveFileExW(MOVEFILE_REPLACE_EXISTING)`, on Android `rename(2)`: both replace the target in
  one step, so there is always a whole `<name>`. A `.tmp` left by a crash is ignored by `read`
  and `list`, and overwritten by the next write.
- **Names**: checked by one function shared with the in-memory storage (split on `/`; each part
  non-empty, not `.` or `..`, no `\` or `:`), so a name can't leave the directory on either
  platform. Names ending in `.tmp` are refused (they are the write's own).
- **Not thread-safe by design beyond what the file system gives**: calls are synchronous and
  meant for small files (state, settings). `&self` methods, so the app may share it, but two
  writes of the same name at once are the app's problem.
- `MemoryStorageProvider` in tests (a `RefCell<HashMap>`), like `MemoryAssetsProvider`.

### Saving on suspend: `FeatherApp::on_suspended`

New `FeatherApp` call, default doing nothing:

```rust
/// The app goes to the background (Android: another app is in front, the screen is off;
/// Windows debug builds: F9). Nothing is drawn until it is resumed. On Android the process may
/// be killed after this without `on_destroy`: save the state that should survive here.
fn on_suspended(&mut self) -> Result<()> { Ok(()) }
```

Called by `Runner::suspended` after the gestures end and before `engine.suspend()`; an error is
logged, not fatal (suspending must go on). A matching `on_resumed` isn't needed yet (the app
learns about it from `on_resized`), and isn't added. Apps save in `on_suspended` and in
`on_destroy`, or when something changes; the engine doesn't save anything by itself.

### Where the app gets it

Like the assets: the platform entry point makes it and gives it to the app.

- Windows `main.rs`: `create_storage_provider("FeatherTestApp")?`.
- Android `android.rs`: `DirStorageProvider::android(&app)?`, next to `AndroidAssetsProvider`.
- `TestApp::new(demo)` (Windows only) and `TestApp::with_assets(assets, demo)` become one
  `TestApp::new(assets, storage, demo_index: Option<usize>)` for both platforms; see *How the
  app receives the storage*.

### The test app: remember the demo

- `state.json`: `{ "demo": 25 }` (a `#[derive(Serialize, Deserialize)] struct TestAppState`,
  `#[serde(default)]` so older or newer files still load).
- At start: the command line's demo if given, else the stored one, else 0. A stored number past
  the last demo is ignored (demos may be removed).
- Saved when the demo changes (it's a tiny file; switching demos is rare), so nothing is lost
  if the process is killed. `on_suspended` and `on_destroy` also save it, to show the pattern.
- The HUD's info line (or the log at start) shows where the storage is, so it is easy to find.

## Steps

1. `storageprovider.rs`: the trait, `read_json`/`write_json`, the name check,
   `MemoryStorageProvider` for tests. Tests: name check (`..`, `/a`, `a//b`, `a\b`, `c:x`, `x.tmp`
   refused), JSON round trip, missing file is `None`.
2. `dirstorageprovider.rs`: `from_path`, safe write, read, remove, exists, list (no `.tmp`),
   subdirectories. Tests on a fresh directory under `target/` (`CARGO_TARGET_TMPDIR` for
   integration tests, or `std::env::temp_dir()` plus a unique name): write then read, overwrite,
   a leftover `.tmp` is ignored, remove of a missing file is fine, list is sorted.
3. Windows: `windows-sys` as a `cfg(windows)` dependency, `local_app_data`,
   `create_storage_provider`; a test that the directory is under `FOLDERID_LocalAppData`
   (using a test-only `app_dir`, removed after).
4. Android: `DirStorageProvider::android`.
5. `FeatherApp::on_suspended`, called from `Runner::suspended`.
6. Test app: `TestAppState` in `state.json`, start demo from arguments / storage, save on demo
   change, suspend and destroy; usage text of `testapp` says the stored demo is the default.
7. Check on Windows: run, switch to demo 7, close, run again without arguments (demo 7);
   `%LOCALAPPDATA%\FeatherTestApp\state.json` is there; a broken `state.json` is logged and
   demo 0 shown. F9 (suspend) saves.
8. Check on the Galaxy S25: switch demo, back out, start again (same demo); switch demo, home,
   `adb shell am kill com.kashikume.feather.testapp` (process killed in the background, no
   `on_destroy`), start again (same demo: saved on change / suspend);
   `adb shell run-as com.kashikume.feather.testapp cat files/state.json`.
9. Docs: README (Storage section next to Assets, `on_suspended`), `doc/android.md` (where the
   files are, `run-as` to look at them, Auto Backup, uninstall removes them), tutorial (the
   provider exists; the tutorial app needn't use it), archive the plan.

## Decisions (2026-11-24)

1. **Windows directory**: `%LOCALAPPDATA%\<app_dir>`, as proposed.
2. **Test app directory name**: `FeatherTestApp`; `app_dir` is a single directory name.
3. **No settings layer** in the engine: files and the JSON helpers only; the app decides what
   it stores and how.
4. **Synchronous writes only**, no background saving.
5. **Android Auto Backup stays on** (the manifest is left as it is).
6. **The storage is one more constructor argument**; see below. A `Platform` struct gathering
   the providers was considered and left out: with only assets and storage, an explicit
   argument is smaller and shows what each app uses.

## How the app receives the storage

Each provider is made by the entry point and handed to the app on its own, as the assets are
today.

```rust
// main.rs (Windows)
let assets = create_assets_provider("assets")?;
let storage = create_storage_provider("FeatherTestApp")?;
// `demo`: `Some` from the command line, else `None` (the stored demo, or 0)
App::run(event_loop, window, Box::new(TestApp::new(assets, storage, demo)?))

// android.rs
let assets = Box::new(AndroidAssetsProvider::new(&app));
let storage = Box::new(DirStorageProvider::android(&app)?);
App::run(event_loop, window, Box::new(TestApp::new(assets, storage, None)?))

// testapp.rs
pub fn new(
    assets: Box<dyn AssetsProvider>,
    storage: Box<dyn StorageProvider>,
    demo_index: Option<usize>,
) -> Result<Self>

// tests
TestApp::new(Box::new(SourceAssets), Box::new(MemoryStorageProvider::default()), Some(0))
```

Explicit: the signature says what the app uses, and an app without storage doesn't take one.
The cost, accepted: each later provider (clipboard, file dialogs, ...) adds an argument to the
app's constructor, its entry points and its tests.

## Done

- `storageprovider.rs`: `StorageProvider`, `check_storage_name` / `check_storage_dir`,
  `read_json` / `write_json`, `create_storage_provider` (Windows), `MemoryStorageProvider`.
  `dirstorageprovider.rs`: `DirStorageProvider` with `from_path`, `local_app_data` (Windows,
  `SHGetKnownFolderPath(FOLDERID_LocalAppData, KF_FLAG_CREATE)` through `windows-sys` 0.59) and
  `android`.
- Changed from the plan:
  - `MemoryStorageProvider` is public, not test-only: the test app's tests (another crate) use
    it, and so can other apps' tests.
  - `on_suspended` is called from `App::suspend`, so F9 in Windows debug builds calls it too,
    not only winit's `Suspended`.
  - The storage's directory is logged at start (`The app's storage: ...`), not shown in the HUD.
  - The entry points create the app before the window, and take the window's first title from
    `FeatherApp::window_title`, so it names the stored demo from the start.
- Tests: names, JSON round trip, broken JSON, memory storage; on disk: write, overwrite, remove,
  subdirectories, `list` skipping a leftover `.tmp`, the next write replacing it, bad names
  touching nothing, the Windows directory being the shell's local AppData; test app: the demo
  kept across "runs" (on change, on suspend, on destroy, command line first), a broken or
  out-of-range state giving demo 0, unknown fields ignored.
- Checked on Windows: `testapp 9`, closed; `%LOCALAPPDATA%\FeatherTestApp\state.json` holds
  `{"demo": 9}`; `testapp` alone starts with demo 9; a broken `state.json` is logged
  (`Ignoring the stored state: ...`) and demo 0 shown, then saved. No validation errors.
- Checked on the Galaxy S25 (2026-11-24): the log names the storage,
  `/data/user/0/com.kashikume.feather.testapp/files`; demos switched with the arrow keys
  (`adb shell input keyevent KEYCODE_DPAD_RIGHT`) are saved at once (`run-as ... cat
  files/state.json`); after back (the process ends) the app starts again with the same demo;
  after home and `adb shell am kill` (the process killed in the background, no `on_destroy`)
  too. No `.tmp` left in `files/`, no validation errors. The commands in `doc/android.md`'s
  *Storage* were run as written.
