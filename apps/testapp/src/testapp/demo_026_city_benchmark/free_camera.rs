//! The `Free` camera: the user flies it through the city (`doc/archive/done-free-camera-plan.md`).
//!
//! Held keys move it (`W` `S` forward and back where it looks, `A` `D` sideways, `E` or
//! `Space` up, `Q` or `Ctrl` down, `Shift` four times as fast); dragging with the left button
//! (or a finger) turns it; the wheel or a pinch flies it forward and back. It flies through
//! buildings, but never below eye height, above `TOP`, nor far out of the city.

use std::f32::consts::{FRAC_PI_2, PI};

use cgmath::InnerSpace;
use winit::keyboard::KeyCode;

use feather::math::{Point3, Vec3};

/// Metres a second, and how much faster with `Shift`.
const SPEED: f32 = 8.0;
const FAST: f32 = 4.0;
/// How quickly it gets going and stops: its speed comes this much closer to the one asked for
/// in `SMOOTHING` seconds (by e).
const SMOOTHING: f32 = 0.07;
/// The lowest (eye height) and highest it goes, and how far out of the city.
const GROUND: f32 = 1.6;
const TOP: f32 = 300.0;
const OUTSIDE: f32 = 100.0;
/// How far up or down it can look.
const MAX_PITCH: f32 = 85.0 * PI / 180.0;
/// Dragging across the window's shorter side turns it this much.
const TURN_PER_SIDE: f32 = PI;
/// Metres flown for a zoom by `e` (the wheel's notch is 1.25, a pinch whatever the fingers do).
const FLY_PER_ZOOM: f32 = 25.0;

/// A key's job.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Move {
    Forward,
    Back,
    Left,
    Right,
    Up,
    Down,
    Fast,
}

impl Move {
    fn of(key: KeyCode) -> Option<Move> {
        Some(match key {
            KeyCode::KeyW => Move::Forward,
            KeyCode::KeyS => Move::Back,
            KeyCode::KeyA => Move::Left,
            KeyCode::KeyD => Move::Right,
            KeyCode::KeyE | KeyCode::Space => Move::Up,
            KeyCode::KeyQ | KeyCode::ControlLeft | KeyCode::ControlRight => Move::Down,
            KeyCode::ShiftLeft | KeyCode::ShiftRight => Move::Fast,
            _ => return None,
        })
    }
}

pub(super) struct FreeCamera {
    eye: Point3,
    /// Where it looks: around Z from +X, and up from level (radians).
    yaw: f32,
    pitch: f32,
    velocity: Vec3,
    /// The keys held, with their jobs.
    held: Vec<(KeyCode, Move)>,
    /// What the wheel or a pinch has yet to fly (metres, negative back).
    to_fly: f32,
    /// Half the city's side: it stays within this plus `OUTSIDE` of the middle.
    half: f32,
}

impl FreeCamera {
    /// At `eye`, looking at `target`, in a city `half` metres each way from the middle.
    pub(super) fn new(eye: Point3, target: Point3, half: f32) -> Self {
        let d = target - eye;
        let d = if d.magnitude2() > 0.0 {
            d.normalize()
        } else {
            Vec3::new(1.0, 0.0, 0.0)
        };
        let mut camera = Self {
            eye,
            yaw: d.y.atan2(d.x),
            pitch: d.z.asin().clamp(-MAX_PITCH, MAX_PITCH),
            velocity: Vec3::new(0.0, 0.0, 0.0),
            held: Vec::new(),
            to_fly: 0.0,
            half,
        };
        camera.eye = camera.limited(camera.eye);
        camera
    }

    /// A key went down (`down`) or up: whether it is one of the camera's.
    pub(super) fn key(&mut self, key: KeyCode, down: bool) -> bool {
        let Some(job) = Move::of(key) else {
            return false;
        };
        self.held.retain(|&(k, _)| k != key);
        if down {
            self.held.push((key, job));
        }
        true
    }

    /// The pointer dragged by (`dx`, `dy`) pixels, in a window whose shorter side is `side`:
    /// right turns right, up looks up.
    pub(super) fn drag(&mut self, dx: f32, dy: f32, side: f32) {
        let k = TURN_PER_SIDE / side.max(1.0);
        self.yaw = (self.yaw - dx * k).rem_euclid(2.0 * PI);
        self.pitch = (self.pitch - dy * k).clamp(-MAX_PITCH, MAX_PITCH);
    }

    /// A zoom by `factor`: above 1 flies forward, below back.
    pub(super) fn zoom(&mut self, factor: f32) {
        if factor > 0.0 {
            self.to_fly += factor.ln() * FLY_PER_ZOOM;
        }
    }

    /// Moves on by `dt` seconds.
    pub(super) fn update(&mut self, dt: f32) {
        let (forward, right, up) = self.axes();
        let mut wish = Vec3::new(0.0, 0.0, 0.0);
        let mut fast = false;
        for &(_, job) in &self.held {
            match job {
                Move::Forward => wish += forward,
                Move::Back => wish -= forward,
                Move::Right => wish += right,
                Move::Left => wish -= right,
                Move::Up => wish += up,
                Move::Down => wish -= up,
                Move::Fast => fast = true,
            }
        }
        if wish.magnitude2() > 0.0 {
            wish = wish.normalize() * SPEED * if fast { FAST } else { 1.0 };
        }
        let keep = (-dt / SMOOTHING).exp();
        self.velocity = wish + (self.velocity - wish) * keep;
        if self.velocity.magnitude2() < 1e-6 && wish.magnitude2() == 0.0 {
            self.velocity = Vec3::new(0.0, 0.0, 0.0);
        }
        // The wheel's and the pinch's flying, eased in.
        let flown = self.to_fly * (1.0 - (-dt / SMOOTHING).exp());
        self.to_fly = if (self.to_fly - flown).abs() < 1e-3 {
            0.0
        } else {
            self.to_fly - flown
        };
        let eye = self.eye + self.velocity * dt + forward * flown;
        self.eye = self.limited(eye);
    }

    /// Where it is and a point it looks at.
    pub(super) fn view(&self) -> (Point3, Point3) {
        let (forward, _, _) = self.axes();
        (self.eye, self.eye + forward * 10.0)
    }

    /// Where it looks, its right and up (Z).
    fn axes(&self) -> (Vec3, Vec3, Vec3) {
        let (cp, sp) = (self.pitch.cos(), self.pitch.sin());
        let forward = Vec3::new(self.yaw.cos() * cp, self.yaw.sin() * cp, sp);
        let right_yaw = self.yaw - FRAC_PI_2;
        let right = Vec3::new(right_yaw.cos(), right_yaw.sin(), 0.0);
        (forward, right, Vec3::new(0.0, 0.0, 1.0))
    }

    /// `eye` kept within the limits.
    fn limited(&self, eye: Point3) -> Point3 {
        let edge = self.half + OUTSIDE;
        Point3::new(
            eye.x.clamp(-edge, edge),
            eye.y.clamp(-edge, edge),
            eye.z.clamp(GROUND, TOP),
        )
    }
}
