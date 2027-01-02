use std::ops::RangeInclusive;

use anyhow::{bail, Result};
use winit::dpi::LogicalSize;
use winit::event_loop::EventLoop;
use winit::window::Window;

use feather::app::{set_mouse_as_finger, set_scale_factor, window_icon_from_png, App};
use feather::assetsprovider::create_assets_provider;
use feather::featherapp::FeatherApp;
use feather::storageprovider::create_storage_provider;
use feather_files::Dialogs;

use feather_testapp::testapp::testapp::{TestApp, DEMOS};

/// Usage: `testapp [demo] [/touch] [/scale:<factor>]`, where `demo` is the number of the demo to show first
/// (default: the demo shown last time, kept in `%LOCALAPPDATA%\FeatherTestApp\state.json`).
/// With `/touch` the demos have their touch interface, and the mouse acts as a finger.
/// With `/scale:2.5` the demos take the screen's scale factor for 2.5.
/// The left and right arrow keys, or the buttons on the window's sides, switch demos.
#[rustfmt::skip]
fn main() -> Result<()> {
    pretty_env_logger::init();

    let Args { demo, touch, scale } = parse_args(std::env::args().skip(1))?;
    set_mouse_as_finger(touch);
    set_scale_factor(scale);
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

/// The command line arguments.
#[derive(Debug, Default, PartialEq)]
struct Args {
    /// The demo to show first, if given.
    demo: Option<usize>,
    /// Whether the mouse acts as a finger.
    touch: bool,
    /// The scale factor in place of the screen's, if given.
    scale: Option<f32>,
}

/// The scale factors that can be given.
const SCALES: RangeInclusive<f32> = 0.25..=8.0;

/// Reads the command line arguments (without the program name), in any order.
fn parse_args(args: impl Iterator<Item = String>) -> Result<Args> {
    let mut parsed = Args::default();
    for arg in args {
        let lower = arg.to_ascii_lowercase();
        if lower == "/touch" {
            parsed.touch = true;
        } else if let Some(scale) = lower.strip_prefix("/scale") {
            let scale = scale.strip_prefix(':').and_then(|s| s.parse().ok());
            match scale.filter(|s| SCALES.contains(s)) {
                Some(scale) => parsed.scale = Some(scale),
                None => bail!(
                    "Bad scale `{arg}`: write e.g. /scale:2.5, from {} to {}.\n{}",
                    SCALES.start(),
                    SCALES.end(),
                    usage()
                ),
            }
        } else if parsed.demo.is_some() {
            bail!("Unexpected argument `{arg}`.\n{}", usage());
        } else {
            match arg.parse::<usize>() {
                Ok(demo) if demo < DEMOS.len() => parsed.demo = Some(demo),
                _ => bail!("Unknown demo `{arg}`.\n{}", usage()),
            }
        }
    }
    Ok(parsed)
}

fn usage() -> String {
    let demos: Vec<String> = DEMOS
        .iter()
        .enumerate()
        .map(|(i, d)| format!("  {i}  {}", d.name))
        .collect();
    format!(
        "Usage: testapp [demo] [/touch] [/scale:<factor>]
Without a demo, the one shown last time is shown.
With /touch the mouse acts as a finger on a touch screen.
With /scale:2.5 the screen's scale factor is taken for 2.5 (1 is 100 %).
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

    fn parse(args: &[&str]) -> Result<Args> {
        parse_args(args.iter().map(|a| a.to_string()))
    }

    #[test]
    fn no_demo_given() {
        assert_eq!(parse(&[]).unwrap(), Args::default());
    }

    #[test]
    fn demo_number_is_read() {
        assert_eq!(parse(&["1"]).unwrap().demo, Some(1));
        assert!(!parse(&["1"]).unwrap().touch);
    }

    #[test]
    fn touch_is_read_before_or_after_the_demo() {
        let both = Args {
            demo: Some(1),
            touch: true,
            scale: None,
        };
        assert_eq!(parse(&["/touch", "1"]).unwrap(), both);
        assert_eq!(parse(&["1", "/TOUCH"]).unwrap(), both);
        assert_eq!(parse(&["/touch"]).unwrap().demo, None);
        assert!(parse(&["/touch"]).unwrap().touch);
    }

    #[test]
    fn scale_is_read() {
        assert_eq!(parse(&["/scale:2.625"]).unwrap().scale, Some(2.625));
        let all = parse(&["/Scale:3", "1", "/touch"]).unwrap();
        assert_eq!((all.scale, all.demo, all.touch), (Some(3.0), Some(1), true));
        for bad in [
            "", ":", ":x", ":2,5", ":0", ":-1", ":nan", ":inf", ":9", "2",
        ] {
            let err = parse(&[&format!("/scale{bad}")]).unwrap_err().to_string();
            assert!(err.contains("Bad scale"), "{err}");
        }
    }

    #[test]
    fn bad_arguments_fail_with_usage() {
        for args in [&["99"][..], &["x"], &["-1"], &["0", "1"], &["/touchy"]] {
            let err = parse(args).unwrap_err().to_string();
            assert!(err.contains("Usage: testapp [demo] [/touch]"), "{err}");
            assert!(err.contains("0  Viking room"), "{err}");
        }
    }
}
