use anyhow::{anyhow, Result};
use winit::event::MouseButton;

use feather::assetsprovider::AssetsProvider;
use feather::atlas::{Atlas, ColorSpace};
use feather::featherapp::{Click, Zoom, ZoomPhase};
use feather::math::{Mat4, Vec3};
use feather::scene::Scene;

use super::testapp::Demo;

/// The map texture's width and height in pixels.
const MAP_PIXELS: u32 = 2048;
/// How far the map can be zoomed: 1 shows it whole, fitting the window.
const MIN_ZOOM: f32 = 1.0;
const MAX_ZOOM: f32 = 16.0;
/// How long the zoom takes to ease to a power of two after a gesture.
const SNAP_SECONDS: f32 = 0.3;
/// The ring at the zoom centre: its width and height in pixels.
const RING_SIZE: f32 = 56.0;

/// Demo 25: zoom. A flat map, drawn in code (water, a coast, a river, a city of streets and
/// blocks, fields), seen through an orthographic camera one unit per pixel, zoomed with
/// `FeatherApp::on_zoom`: the mouse wheel on Windows, two fingers pinching on Android. The map
/// point under the pointer, or midway between the fingers, stays under it. Dragging (left
/// button, one finger) pans; the map never leaves the window. A double click or double tap zooms in
/// on its point, to the next level.
///
/// A ring marks the zoom centre from the gesture's `Started` to its `Ended`; then the zoom eases
/// to a power of two (1x, 2x, 4x... 16x) about the same point, the next one in the direction
/// the gesture zoomed. So one notch of the wheel goes to the next level. The HUD's caption
/// shows the zoom.
pub struct ZoomDemo {
    scene: Scene,
    map: usize,
    ring: usize,
    view: MapView,
    /// Where the left button (or the finger) dragging the map was last, while it is down.
    drag: Option<(f32, f32)>,
    /// The product of the current gesture's factors: > 1 if it zoomed in.
    gesture: f32,
    snap: Option<Snap>,
    /// The time of the last update, for starting a snap.
    time: f32,
    caption: String,
}

/// The zoom easing to a power of two about `(x, y)`, from `start` (demo time).
#[derive(Clone, Copy, Debug)]
struct Snap {
    from: f32,
    to: f32,
    x: f32,
    y: f32,
    start: f32,
}

impl ZoomDemo {
    pub fn new(assets: &dyn AssetsProvider) -> Result<Self> {
        let mut scene = Scene::load(assets, "demo_025_zoom_scene.json")?;
        let find = |what: &str, handle: Option<usize>| {
            handle.ok_or_else(|| anyhow!("the scene has no {what}"))
        };
        let map = find("node `Map`", scene.find_node("Map"))?;
        let ring = find("node `Ring`", scene.find_node("Ring"))?;
        let square = find("mesh `Square`", scene.find_mesh("Square"))?;
        let shader = find("shader `Map`", scene.find_shader("Map"))?;

        let atlas = scene.add_atlas(Atlas::from_rgba(
            Some("Map".into()),
            MAP_PIXELS,
            MAP_PIXELS,
            draw_map(MAP_PIXELS as usize),
            ColorSpace::Srgb,
        ));
        let material = scene.create_material(Some("Map".into()), shader)?;
        let texture = scene.get_atlas(atlas).unwrap().get_full_texture();
        scene.material_set_texture(material, Some(texture))?;
        scene.node_set_mesh(map, square)?;
        scene.node_set_material(map, material)?;

        let mut demo = Self {
            scene,
            map,
            ring,
            view: MapView::new(1024.0, 768.0),
            drag: None,
            gesture: 1.0,
            snap: None,
            time: 0.0,
            caption: String::new(),
        };
        demo.place_nodes();
        Ok(demo)
    }

    fn show_ring(&mut self, x: f32, y: f32) {
        let node = self.scene.get_node_mut(self.ring).unwrap();
        // The square's top left is at the node's origin; y is up in the scene.
        let half = RING_SIZE / 2.0;
        node.set_transform(
            Mat4::from_translation(Vec3::new(x - half, -(y - half), 1.0))
                * Mat4::from_nonuniform_scale(RING_SIZE, RING_SIZE, 1.0),
        );
        node.set_visible(true);
    }

    fn hide_ring(&mut self) {
        self.scene
            .get_node_mut(self.ring)
            .unwrap()
            .set_visible(false);
    }

    /// Puts the map where the view says, and the caption.
    fn place_nodes(&mut self) {
        let (x, y) = self.view.offset;
        let size = self.view.size();
        self.scene.get_node_mut(self.map).unwrap().set_transform(
            Mat4::from_translation(Vec3::new(x, -y, 0.0))
                * Mat4::from_nonuniform_scale(size, size, 1.0),
        );
        self.caption = format!("Zoom {:.1}x", self.view.zoom);
    }
}

impl Demo for ZoomDemo {
    fn scene(&mut self) -> &mut Scene {
        &mut self.scene
    }

    fn update(&mut self, time: f32) -> Result<()> {
        self.time = time;
        if let Some(snap) = self.snap {
            let t = ((time - snap.start) / SNAP_SECONDS).clamp(0.0, 1.0);
            let eased = 1.0 - (1.0 - t).powi(3);
            let zoom = snap.from * (snap.to / snap.from).powf(eased);
            self.view.zoom_about(zoom / self.view.zoom, snap.x, snap.y);
            if t >= 1.0 {
                self.snap = None;
            }
        }
        self.place_nodes();
        Ok(())
    }

    fn caption(&self) -> Option<&str> {
        Some(&self.caption)
    }

    fn on_resized(&mut self, width: u32, height: u32) -> Result<()> {
        self.view.resize(width as f32, height as f32);
        self.place_nodes();
        Ok(())
    }

    fn on_mouse_moved(&mut self, x: f32, y: f32) -> Result<()> {
        if let Some((last_x, last_y)) = self.drag {
            self.view.pan(x - last_x, y - last_y);
            self.drag = Some((x, y));
        }
        Ok(())
    }

    fn on_mouse_button(
        &mut self,
        button: MouseButton,
        pressed: bool,
        x: f32,
        y: f32,
    ) -> Result<()> {
        if button == MouseButton::Left {
            self.drag = pressed.then_some((x, y));
        }
        Ok(())
    }

    /// A double click zooms in to the next power of two, also from the one being eased to.
    fn on_click(&mut self, click: Click) -> Result<()> {
        if click.button == MouseButton::Left && click.count == 2 {
            let from = self.snap.map_or(self.view.zoom, |snap| snap.to);
            self.snap = Some(Snap {
                from: self.view.zoom,
                to: snapped_zoom(from * 1.5, 1.5),
                x: click.x,
                y: click.y,
                start: self.time,
            });
        }
        Ok(())
    }

    /// A finger turned into a pinch: it no longer drags.
    fn on_mouse_cancelled(&mut self) -> Result<()> {
        self.drag = None;
        Ok(())
    }

    fn on_zoom(&mut self, zoom: Zoom) -> Result<()> {
        match zoom.phase {
            ZoomPhase::Started => {
                self.snap = None;
                self.gesture = 1.0;
                self.show_ring(zoom.x, zoom.y);
            }
            ZoomPhase::Changed => {
                self.view.zoom_about(zoom.factor, zoom.x, zoom.y);
                self.gesture *= zoom.factor;
                self.show_ring(zoom.x, zoom.y);
            }
            ZoomPhase::Ended => {
                self.hide_ring();
                let to = snapped_zoom(self.view.zoom, self.gesture);
                if to != self.view.zoom {
                    self.snap = Some(Snap {
                        from: self.view.zoom,
                        to,
                        x: zoom.x,
                        y: zoom.y,
                        start: self.time,
                    });
                }
            }
        }
        self.place_nodes();
        Ok(())
    }
}

/// Where the square map is in a window: its top left corner in window pixels, and its zoom
/// (1: as big as fits the window).
#[derive(Clone, Copy, Debug, PartialEq)]
struct MapView {
    window: (f32, f32),
    offset: (f32, f32),
    zoom: f32,
}

impl MapView {
    /// The whole map, centred in a `width` x `height` window.
    fn new(width: f32, height: f32) -> Self {
        let mut view = Self {
            window: (width, height),
            offset: (0.0, 0.0),
            zoom: MIN_ZOOM,
        };
        view.clamp();
        view
    }

    /// The map's width and height in window pixels.
    fn size(&self) -> f32 {
        self.window.0.min(self.window.1).max(1.0) * self.zoom
    }

    /// Where window point `(x, y)` is on the map, from 0 to 1 across it.
    fn map_point(&self, x: f32, y: f32) -> (f32, f32) {
        let size = self.size();
        ((x - self.offset.0) / size, (y - self.offset.1) / size)
    }

    /// Zooms by `factor` (within `MIN_ZOOM..MAX_ZOOM`), keeping the map point under `(x, y)`
    /// under it, as far as the window's edges allow.
    fn zoom_about(&mut self, factor: f32, x: f32, y: f32) {
        let zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let factor = zoom / self.zoom;
        self.offset = (
            x - (x - self.offset.0) * factor,
            y - (y - self.offset.1) * factor,
        );
        self.zoom = zoom;
        self.clamp();
    }

    fn pan(&mut self, dx: f32, dy: f32) {
        self.offset = (self.offset.0 + dx, self.offset.1 + dy);
        self.clamp();
    }

    /// The window's new size; the map point in the middle stays in the middle.
    fn resize(&mut self, width: f32, height: f32) {
        let (cx, cy) = (self.window.0 / 2.0, self.window.1 / 2.0);
        let (u, v) = self.map_point(cx, cy);
        self.window = (width, height);
        let size = self.size();
        self.offset = (width / 2.0 - u * size, height / 2.0 - v * size);
        self.clamp();
    }

    /// Keeps the map filling the window on each axis where it is bigger, centred where it is
    /// smaller.
    fn clamp(&mut self) {
        let size = self.size();
        let fit = |offset: f32, window: f32| {
            if size <= window {
                (window - size) / 2.0
            } else {
                offset.clamp(window - size, 0.0)
            }
        };
        self.offset = (
            fit(self.offset.0, self.window.0),
            fit(self.offset.1, self.window.1),
        );
    }
}

/// The power of two to ease to after a gesture that zoomed by `gesture` in all to `zoom`: the
/// next one up after zooming in, down after zooming out, the nearest if neither.
fn snapped_zoom(zoom: f32, gesture: f32) -> f32 {
    const EPSILON: f32 = 1e-3;
    let level = zoom.log2();
    let level = if gesture > 1.0 + EPSILON {
        (level - EPSILON).ceil()
    } else if gesture < 1.0 - EPSILON {
        (level + EPSILON).floor()
    } else {
        level.round()
    };
    2f32.powf(level).clamp(MIN_ZOOM, MAX_ZOOM)
}

/// The map, `size` x `size` RGBA pixels: a land with a wavy coast in the sea, a river across it,
/// a city of streets, avenues, blocks of houses and parks in the middle, and fields around it.
fn draw_map(size: usize) -> Vec<u8> {
    const WATER: [f32; 3] = [64.0, 126.0, 186.0];
    const DEEP: [f32; 3] = [32.0, 78.0, 140.0];
    const SAND: [f32; 3] = [226.0, 208.0, 160.0];
    const STREET: [f32; 3] = [236.0, 234.0, 228.0];
    const AVENUE: [f32; 3] = [246.0, 206.0, 96.0];
    const PAVEMENT: [f32; 3] = [206.0, 198.0, 188.0];
    const PARK: [f32; 3] = [118.0, 176.0, 98.0];
    const TREE: [f32; 3] = [72.0, 132.0, 70.0];
    const ROOFS: [[f32; 3]; 5] = [
        [192.0, 108.0, 88.0],
        [168.0, 158.0, 150.0],
        [204.0, 178.0, 136.0],
        [146.0, 148.0, 172.0],
        [180.0, 132.0, 110.0],
    ];
    const FIELDS: [[f32; 3]; 4] = [
        [150.0, 190.0, 100.0],
        [196.0, 200.0, 112.0],
        [126.0, 168.0, 92.0],
        [214.0, 192.0, 120.0],
    ];
    /// Blocks are this many pixels apart; avenues every this many blocks.
    const BLOCK: usize = 64;
    const AVENUE_EVERY: usize = 4;

    let hash = |a: usize, b: usize, salt: usize| -> usize {
        let mut h = (a as u64)
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .wrapping_add((b as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F))
            .wrapping_add(salt as u64);
        h ^= h >> 29;
        h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h ^= h >> 32;
        h as usize
    };

    let mut pixels = vec![0u8; size * size * 4];
    let scale = 1.0 / size as f32;
    for py in 0..size {
        let v = py as f32 * scale;
        for px in 0..size {
            let u = px as f32 * scale;
            // Height above the sea: a round island with a wavy coast.
            let (du, dv) = (u - 0.5, v - 0.5);
            let height = 0.6 - (du * du + dv * dv).sqrt() * 1.35
                + 0.07 * (u * 13.0 + 1.3).sin() * (v * 11.0).cos()
                + 0.04 * ((u + v) * 23.0).sin();
            let river = (v - (0.36 + 0.07 * (u * 9.0).sin())).abs() < 0.011;
            let color = if height <= 0.0 {
                let depth = (-height * 5.0).min(1.0);
                lerp(WATER, DEEP, depth)
            } else if river {
                WATER
            } else if height < 0.025 {
                SAND
            } else {
                let (bx, by) = (px / BLOCK, py / BLOCK);
                let (ix, iy) = (px % BLOCK, py % BLOCK);
                let avenue = |i: usize, b: usize| b % AVENUE_EVERY == 0 && i < 10;
                let street = |i: usize| i < 5;
                if height > 0.16 {
                    // The city.
                    if avenue(ix, bx) || avenue(iy, by) {
                        AVENUE
                    } else if street(ix) || street(iy) {
                        STREET
                    } else if hash(bx, by, 1) % 7 == 0 {
                        // A park, with trees.
                        let (tx, ty) = (px / 6, py / 6);
                        let (cx, cy) = (px % 6, py % 6);
                        if hash(tx, ty, 2) % 3 == 0 && (1..5).contains(&cx) && (1..5).contains(&cy)
                        {
                            TREE
                        } else {
                            PARK
                        }
                    } else {
                        // Houses, 12 pixels apart in the block, with pavement between.
                        let (hx, hy) = (px / 12, py / 12);
                        let (cx, cy) = (px % 12, py % 12);
                        if (2..11).contains(&cx) && (2..11).contains(&cy) {
                            ROOFS[hash(hx, hy, 3) % ROOFS.len()]
                        } else {
                            PAVEMENT
                        }
                    }
                } else if avenue(ix, bx) || avenue(iy, by) {
                    // The avenues go on into the country.
                    AVENUE
                } else {
                    // Fields, a few blocks each, with a thin hedge.
                    let (fx, fy) = (px / (BLOCK * 2), py / (BLOCK * 2));
                    let field = FIELDS[hash(fx, fy, 4) % FIELDS.len()];
                    let stripe = if (px + py) / 4 % 2 == 0 { 1.0 } else { 0.94 };
                    if px % (BLOCK * 2) < 3 || py % (BLOCK * 2) < 3 {
                        TREE
                    } else {
                        field.map(|c| c * stripe)
                    }
                }
            };
            let i = (py * size + px) * 4;
            pixels[i] = color[0] as u8;
            pixels[i + 1] = color[1] as u8;
            pixels[i + 2] = color[2] as u8;
            pixels[i + 3] = 255;
        }
    }
    pixels
}

fn lerp(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn the_whole_map_fits_and_is_centred_at_first() {
        let view = MapView::new(1000.0, 600.0);
        assert_eq!(view.size(), 600.0);
        assert_eq!(view.offset, (200.0, 0.0));
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        let mut view = MapView::new(1000.0, 600.0);
        let before = view.map_point(450.0, 250.0);
        view.zoom_about(3.0, 450.0, 250.0);
        assert_eq!(view.zoom, 3.0);
        let after = view.map_point(450.0, 250.0);
        assert!(close(before.0, after.0) && close(before.1, after.1));
        view.zoom_about(0.8, 450.0, 250.0);
        let after = view.map_point(450.0, 250.0);
        assert!(close(before.0, after.0) && close(before.1, after.1));
    }

    #[test]
    fn the_zoom_stays_in_its_range() {
        let mut view = MapView::new(800.0, 800.0);
        view.zoom_about(100.0, 10.0, 10.0);
        assert_eq!(view.zoom, MAX_ZOOM);
        view.zoom_about(0.001, 10.0, 10.0);
        assert_eq!(view.zoom, MIN_ZOOM);
    }

    #[test]
    fn the_map_never_leaves_the_window() {
        let mut view = MapView::new(800.0, 600.0);
        view.zoom_about(4.0, 400.0, 300.0);
        view.pan(1e6, 1e6);
        assert_eq!(view.offset, (0.0, 0.0));
        view.pan(-1e7, -1e7);
        let size = view.size();
        assert_eq!(view.offset, (800.0 - size, 600.0 - size));
    }

    #[test]
    fn resizing_keeps_the_middle() {
        let mut view = MapView::new(800.0, 600.0);
        view.zoom_about(4.0, 200.0, 200.0);
        let middle = view.map_point(400.0, 300.0);
        view.resize(1000.0, 700.0);
        let after = view.map_point(500.0, 350.0);
        assert!(close(middle.0, after.0) && close(middle.1, after.1));
    }

    #[test]
    fn a_gesture_snaps_to_the_next_power_of_two_its_way() {
        assert_eq!(snapped_zoom(1.1, 1.1), 2.0);
        assert_eq!(snapped_zoom(3.9, 0.9), 2.0);
        assert_eq!(snapped_zoom(2.0, 1.0), 2.0);
        assert_eq!(snapped_zoom(2.6, 1.0), 2.0);
        assert_eq!(snapped_zoom(3.0, 1.0), 4.0);
        // Already on a level, or at the ends: stays.
        assert_eq!(snapped_zoom(4.0, 2.0), 4.0);
        assert_eq!(snapped_zoom(4.0001, 1.5), 4.0);
        assert_eq!(snapped_zoom(MAX_ZOOM, 1.5), MAX_ZOOM);
        assert_eq!(snapped_zoom(MIN_ZOOM, 0.5), MIN_ZOOM);
    }
}
