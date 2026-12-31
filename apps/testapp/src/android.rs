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
