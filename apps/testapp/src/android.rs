//! The test app's entry point on Android.

use anyhow::Result;
use log::LevelFilter;
use winit::event_loop::EventLoop;
use winit::platform::android::EventLoopBuilderExtAndroid;
use winit::window::Window;

use feather::androidassetsprovider::AndroidAssetsProvider;
use feather::app::App;
use feather::dirstorageprovider::DirStorageProvider;
use feather::AndroidApp;

use feather::featherapp::FeatherApp;
use feather_files::Dialogs;

use crate::testapp::testapp::TestApp;

/// Called by `android-activity` on its own thread once the activity is created; the C++
/// engine's `android_main` in GuitarPrompter. Runs the app until the activity is finished
/// (back), then ends the process.
#[no_mangle]
fn android_main(app: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(LevelFilter::Info)
            .with_tag("feather"),
    );
    // Panics would otherwise only reach logcat as a bare abort.
    std::panic::set_hook(Box::new(|info| log::error!("{info}")));

    log::info!("Starting the feather test app for Android.");
    if let Err(e) = run(app) {
        log::error!("{e:#}");
    }
    log::info!("The feather test app has ended.");
    // Android may call `android_main` again in this process for a new activity, and winit
    // can't make a second event loop in a process: end the process instead. With `_exit`, not
    // `std::process::exit`: the latter runs C++ static destructors, and GameActivity's
    // (`GameTextInput`) aborts the process on a stale JNI reference. The engine and the app are
    // already destroyed; nothing else needs to run.
    unsafe { _exit(0) }
}

extern "C" {
    /// bionic's `_exit`: ends the process without running `atexit` handlers or destructors.
    fn _exit(status: i32) -> !;
}

fn run(app: AndroidApp) -> Result<()> {
    let event_loop = EventLoop::builder().with_android_app(app.clone()).build()?;
    let assets = Box::new(AndroidAssetsProvider::new(&app));
    // The app's internal storage: the demo shown last is kept there.
    let storage = Box::new(DirStorageProvider::android(&app)?);
    let test_app = TestApp::new(assets, storage, Dialogs::android(&app), None)?;
    let window =
        Window::default_attributes().with_title(test_app.window_title().unwrap_or_default());
    App::run(event_loop, window, Box::new(test_app))
}

/// `MainActivity.nativeMouseEvent()`: a mouse did something. The engine makes the same calls of
/// it as on Windows (`feather::androidmouse`).
#[no_mangle]
extern "system" fn Java_com_kashikume_feather_testapp_MainActivity_nativeMouseEvent(
    _env: *mut std::ffi::c_void,
    _this: *mut std::ffi::c_void,
    action: i32,
    buttons: i32,
    x: f32,
    y: f32,
    scroll_x: f32,
    scroll_y: f32,
) {
    feather::androidmouse::event(action, buttons, x, y, scroll_x, scroll_y);
}

/// `MainActivity.nativeKeyEvent()`: a key was pressed, repeats or was let go. Returns whether the
/// engine takes it (`feather::androidtext`).
#[no_mangle]
extern "system" fn Java_com_kashikume_feather_testapp_MainActivity_nativeKeyEvent(
    _env: *mut std::ffi::c_void,
    _this: *mut std::ffi::c_void,
    code: i32,
    pressed: u8,
    repeat: u8,
    meta: i32,
    character1: i32,
    character2: i32,
) -> u8 {
    let characters = [character1, character2];
    feather::androidtext::key_event(code, pressed != 0, repeat != 0, meta, characters).into()
}

/// `MainActivity.nativeTextEdited()`: the on-screen keyboard changed the text.
#[no_mangle]
unsafe extern "system" fn Java_com_kashikume_feather_testapp_MainActivity_nativeTextEdited(
    env: *mut std::ffi::c_void,
    _this: *mut std::ffi::c_void,
    serial: i32,
    text: *mut std::ffi::c_void,
    selection_start: i32,
    selection_end: i32,
    composing_start: i32,
    composing_end: i32,
) {
    let selection = [selection_start, selection_end];
    let composing = [composing_start, composing_end];
    feather::androidtext::edited(env, serial, text, selection, composing);
}

/// `MainActivity.nativeTextAction()`: the on-screen keyboard's action key.
#[no_mangle]
extern "system" fn Java_com_kashikume_feather_testapp_MainActivity_nativeTextAction(
    _env: *mut std::ffi::c_void,
    _this: *mut std::ffi::c_void,
    serial: i32,
) {
    feather::androidtext::action(serial);
}

/// `MainActivity.nativeKeyboardClosed()`: the user hid the on-screen keyboard.
#[no_mangle]
extern "system" fn Java_com_kashikume_feather_testapp_MainActivity_nativeKeyboardClosed(
    _env: *mut std::ffi::c_void,
    _this: *mut std::ffi::c_void,
    serial: i32,
) {
    feather::androidtext::closed(serial);
}

/// `MainActivity.nativeKeyboardArea()`: how much of the window's bottom the on-screen keyboard covers,
/// in pixels.
#[no_mangle]
extern "system" fn Java_com_kashikume_feather_testapp_MainActivity_nativeKeyboardArea(
    _env: *mut std::ffi::c_void,
    _this: *mut std::ffi::c_void,
    height: i32,
) {
    feather::androidtext::set_keyboard_area(height);
}

/// `MainActivity.nativeWindowInsets()`: what covers the window's edges (the camera cutout, system
/// bars) and the radii of its rounded corners, in pixels. The engine makes the safe area of them
/// (`FeatherApp::on_display_changed`).
#[no_mangle]
extern "system" fn Java_com_kashikume_feather_testapp_MainActivity_nativeWindowInsets(
    _env: *mut std::ffi::c_void,
    _this: *mut std::ffi::c_void,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    top_left: i32,
    top_right: i32,
    bottom_right: i32,
    bottom_left: i32,
) {
    feather::androiddisplay::set_insets(
        [left, top, right, bottom],
        [top_left, top_right, bottom_right, bottom_left],
    );
}

/// `MainActivity.nativeDensity()`: the screen's density changed.
#[no_mangle]
extern "system" fn Java_com_kashikume_feather_testapp_MainActivity_nativeDensity(
    _env: *mut std::ffi::c_void,
    _this: *mut std::ffi::c_void,
    dpi: i32,
) {
    feather::androiddisplay::set_density(dpi);
}

/// `MainActivity.nativeMultiWindow()`: whether the app is in a window or a split screen, and so not in
/// full screen (`Display::full_screen`).
#[no_mangle]
extern "system" fn Java_com_kashikume_feather_testapp_MainActivity_nativeMultiWindow(
    _env: *mut std::ffi::c_void,
    _this: *mut std::ffi::c_void,
    on: u8,
) {
    feather::androiddisplay::set_multi_window(on != 0);
}

/// `MainActivity.nativeRequestExit()`: back was pressed and the activity is finishing. Ends the
/// event loop (winit 0.30 doesn't, on Android), so the engine and the app are destroyed and
/// `android_main` returns.
#[no_mangle]
extern "system" fn Java_com_kashikume_feather_testapp_MainActivity_nativeRequestExit(
    _env: *mut std::ffi::c_void,
    _this: *mut std::ffi::c_void,
) {
    feather::app::request_exit();
}

/// `MainActivity.nativeActivityResult()`: another activity, the file picker, was closed.
#[no_mangle]
unsafe extern "system" fn Java_com_kashikume_feather_testapp_MainActivity_nativeActivityResult(
    env: *mut std::ffi::c_void,
    _this: *mut std::ffi::c_void,
    request_code: i32,
    result_code: i32,
    data: *mut std::ffi::c_void,
) {
    feather_files::android::activity_result(env, request_code, result_code, data);
}
