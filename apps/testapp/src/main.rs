use anyhow::{bail, Result};
use winit::dpi::LogicalSize;
use winit::event_loop::EventLoop;
use winit::window::Window;

use feather::app::{window_icon_from_png, App};
use feather::assetsprovider::create_assets_provider;
use feather::featherapp::FeatherApp;
use feather::storageprovider::create_storage_provider;
use feather_files::Dialogs;

use feather_testapp::testapp::testapp::{TestApp, DEMOS};

/// Usage: `testapp [demo]`, where `demo` is the number of the demo to show first
/// (default: the demo shown last time, kept in `%LOCALAPPDATA%\FeatherTestApp\state.json`).
/// The left and right arrow keys, or the buttons on the window's sides, switch demos.
#[rustfmt::skip]
fn main() -> Result<()> {
    pretty_env_logger::init();

    let demo = demo_from_args(std::env::args().skip(1))?;
    let assets = create_assets_provider("assets")?;
    let storage = create_storage_provider("FeatherTestApp")?;
    let app = TestApp::new(assets, storage, Dialogs::new(), demo)?;

    let event_loop = EventLoop::new()?;
    // The feather in the title bar and the taskbar (the .exe's own icon, compiled in by
    // build.rs, is for Explorer).
    let icon = window_icon_from_png(include_bytes!("../icon/feather_256.png"))?;
    let window = Window::default_attributes()
        .with_title(app.window_title().unwrap_or_default())
        .with_inner_size(LogicalSize::new(1024, 768))
        .with_window_icon(Some(icon));

    App::run(event_loop, window, Box::new(app))
}

/// The demo number from the command line arguments (without the program name); `None` when
/// there is none.
fn demo_from_args(mut args: impl Iterator<Item = String>) -> Result<Option<usize>> {
    let demo = match args.next() {
        None => None,
        Some(arg) => match arg.parse::<usize>() {
            Ok(demo) if demo < DEMOS.len() => Some(demo),
            _ => bail!(
                "Unknown demo `{arg}`.
{}",
                usage()
            ),
        },
    };
    if let Some(extra) = args.next() {
        bail!(
            "Unexpected argument `{extra}`.
{}",
            usage()
        );
    }
    Ok(demo)
}

fn usage() -> String {
    let demos: Vec<String> = DEMOS
        .iter()
        .enumerate()
        .map(|(i, d)| format!("  {i}  {}", d.name))
        .collect();
    format!(
        "Usage: testapp [demo]
Without a demo, the one shown last time is shown.
Demos:
{}",
        demos.join(
            "
"
        )
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Option<usize>> {
        demo_from_args(args.iter().map(|a| a.to_string()))
    }

    #[test]
    fn no_demo_given() {
        assert_eq!(parse(&[]).unwrap(), None);
    }

    #[test]
    fn demo_number_is_read() {
        assert_eq!(parse(&["1"]).unwrap(), Some(1));
    }

    #[test]
    fn bad_arguments_fail_with_usage() {
        for args in [&["99"][..], &["x"], &["-1"], &["0", "1"]] {
            let err = parse(args).unwrap_err().to_string();
            assert!(err.contains("Usage: testapp [demo]"), "{err}");
            assert!(err.contains("0  Viking room"), "{err}");
        }
    }
}
