//! The city's people (demos 14, 15 and 26): a person in rigid parts hanging from the engine's
//! bones (`Skeleton`), posed by animation clips (`AnimationClip`): walking, standing and
//! talking (`city_person_*.json`, written by `tools/make_person_clips.py`).
//!
//! A person is a root node (where they stand, which way they face, their size) holding the
//! bones: `Hips` (with the torso, neck and head), from it `LeftShoulder` (the upper arm) and
//! `LeftElbow` (the forearm and hand), `LeftHip` (the thigh), `LeftKnee` (the shin) and
//! `LeftAnkle` (the foot), and the same on the right: 11 parts. Each part's mesh has its origin
//! at its joint, the person facing +X, standing on z = 0 (`generate_demo_015_city_assets.py`,
//! `person_torso` ...; demo 14 builds the same in `demo_014_city/geometry.rs`).
//!
//! The walk is one cycle (two steps) over a duration of 1, played by the distance walked: a
//! person of scale `s` goes `STRIDE * s` a cycle, so the foot on the ground stays put.

use anyhow::{anyhow, Result};
use cgmath::{Deg, Rad};

use feather::animationclip::{AnimationClip, BonePose, Pose};
use feather::assetsprovider::AssetsProvider;
use feather::math::{Mat4, Vec3};
use feather::scene::Scene;
use feather::skeleton::Skeleton;

/// Metres a walk cycle (two steps) for a person of scale 1 (`make_person_clips.py`).
pub const STRIDE: f32 = 1.2;
/// The parts (and bones) of a person; with the root, a person is one node more.
pub const PARTS: usize = 11;

/// The hips' joint above the ground, and from it the hip joints and the shoulders (on the left,
/// +Y); the knees below the hip joints, the ankles below the knees, the elbows below the
/// shoulders. As in `make_person_clips.py`.
const HIPS: f32 = 0.93;
const HIP: Vec3 = Vec3::new(0.0, 0.09, -0.03);
const SHOULDER: Vec3 = Vec3::new(0.0, 0.235, 0.45);
const KNEE: f32 = 0.44;
const ANKLE: f32 = 0.41;
const ELBOW: f32 = 0.30;
/// The arms hang out from the body this much (degrees).
const ARM_OUT: f32 = 4.0;

/// The people's clips.
pub struct Clips {
    pub walk: AnimationClip,
    pub stand: AnimationClip,
    pub talk: AnimationClip,
}

impl Clips {
    pub fn load(assets: &dyn AssetsProvider) -> Result<Self> {
        Ok(Self {
            walk: AnimationClip::load(assets, "city_person_walk.json")?,
            stand: AnimationClip::load(assets, "city_person_stand.json")?,
            talk: AnimationClip::load(assets, "city_person_talk.json")?,
        })
    }

    /// The walk `distance` metres into it for a person of scale `scale`.
    pub fn walking(&self, distance: f32, scale: f32) -> Pose {
        self.walk
            .sample((distance / (STRIDE * scale)).rem_euclid(1.0) * self.walk.duration)
    }
}

/// The parts' meshes and the people's material.
#[derive(Clone, Copy, Debug)]
pub struct PersonMeshes {
    pub torso: usize,
    pub upper_arm: usize,
    pub forearm: usize,
    pub thigh: usize,
    pub shin: usize,
    pub foot: usize,
    pub material: usize,
}

impl PersonMeshes {
    /// The meshes `person_torso_mesh` ... and material `person` of demo 15's (or 26's) scene.
    pub fn find(scene: &Scene) -> Result<Self> {
        let mesh = |name: &str| {
            scene
                .find_mesh(name)
                .ok_or_else(|| anyhow!("the scene has no mesh `{name}`"))
        };
        Ok(Self {
            torso: mesh("person_torso_mesh")?,
            upper_arm: mesh("person_upper_arm_mesh")?,
            forearm: mesh("person_forearm_mesh")?,
            thigh: mesh("person_thigh_mesh")?,
            shin: mesh("person_shin_mesh")?,
            foot: mesh("person_foot_mesh")?,
            material: scene
                .find_material("person")
                .ok_or_else(|| anyhow!("the scene has no material `person`"))?,
        })
    }
}

/// A person's nodes and bones.
pub struct Body {
    root: usize,
    skeleton: Skeleton,
}

impl Body {
    /// A person under `parent`, the shirt tinted `shirt` (the root's `tint`, which the parts
    /// inherit).
    pub fn build(
        scene: &mut Scene,
        parent: usize,
        meshes: &PersonMeshes,
        shirt: Vec3,
    ) -> Result<Self> {
        let root = scene.create_node(None, parent)?;
        scene.get_node_mut(root).unwrap().uniforms_mut().set("tint", shirt);
        let part = |scene: &mut Scene,
                        name: String,
                        parent: usize,
                        mesh: usize,
                        transform: Mat4|
         -> Result<usize> {
            let node = scene.create_node(Some(name), parent)?;
            scene.node_set_mesh(node, mesh)?;
            scene.node_set_material(node, meshes.material)?;
            let n = scene.get_node_mut(node).unwrap();
            n.set_transform(transform);
            n.set_casts_shadow(true);
            Ok(node)
        };
        let at = |x: f32, y: f32, z: f32| Mat4::from_translation(Vec3::new(x, y, z));
        let hips = part(scene, "Hips".into(), root, meshes.torso, at(0.0, 0.0, HIPS))?;
        for (side, s) in [("Left", 1.0f32), ("Right", -1.0)] {
            let shoulder = part(
                scene,
                format!("{side}Shoulder"),
                hips,
                meshes.upper_arm,
                at(SHOULDER.x, s * SHOULDER.y, SHOULDER.z) * Mat4::from_angle_x(Deg(s * ARM_OUT)),
            )?;
            part(
                scene,
                format!("{side}Elbow"),
                shoulder,
                meshes.forearm,
                at(0.0, 0.0, -ELBOW),
            )?;
            let hip = part(
                scene,
                format!("{side}Hip"),
                hips,
                meshes.thigh,
                at(HIP.x, s * HIP.y, HIP.z),
            )?;
            let knee = part(
                scene,
                format!("{side}Knee"),
                hip,
                meshes.shin,
                at(0.0, 0.0, -KNEE),
            )?;
            part(
                scene,
                format!("{side}Ankle"),
                knee,
                meshes.foot,
                at(0.0, 0.0, -ANKLE),
            )?;
        }
        let skeleton = Skeleton::from_nodes(scene, root)?;
        Ok(Self { root, skeleton })
    }

    /// The root node: where the person is.
    pub fn root(&self) -> usize {
        self.root
    }

    /// Stands the person at `position` facing `heading` (radians from +X, around Z), `scale`
    /// times the parts' size.
    pub fn place(&self, scene: &mut Scene, position: Vec3, heading: f32, scale: f32) {
        if let Some(node) = scene.get_node_mut(self.root) {
            node.set_transform(
                Mat4::from_translation(position)
                    * Mat4::from_angle_z(Rad(heading))
                    * Mat4::from_scale(scale),
            );
        }
    }

    /// Poses the bones.
    pub fn pose(&self, scene: &mut Scene, pose: &Pose) -> Result<()> {
        self.skeleton.apply(scene, pose)
    }

    /// Checks the bones `clip` moves are the person's.
    pub fn check(&self, clip: &AnimationClip) -> Result<()> {
        self.skeleton.check(clip)
    }
}

/// `a` turning into `b` by `w` (`0.0..=1.0`), bone by bone; a bone only in one of them moves
/// from (or to) its rest pose.
pub fn blend(a: &Pose, b: &Pose, w: f32) -> Pose {
    if w <= 0.0 {
        return a.clone();
    }
    if w >= 1.0 {
        return b.clone();
    }
    let rest = BonePose {
        rotation: Vec3::new(0.0, 0.0, 0.0),
        offset: Vec3::new(0.0, 0.0, 0.0),
    };
    let mut out = Pose::new();
    for name in a.keys().chain(b.keys()) {
        if out.contains_key(name) {
            continue;
        }
        let p = a.get(name).unwrap_or(&rest);
        let q = b.get(name).unwrap_or(&rest);
        out.insert(
            name.clone(),
            BonePose {
                rotation: p.rotation + (q.rotation - p.rotation) * w,
                offset: p.offset + (q.offset - p.offset) * w,
            },
        );
    }
    out
}

/// The arms' swing in `pose` made `k` times as big.
pub fn swing_arms(pose: &mut Pose, k: f32) {
    for (name, bone) in pose.iter_mut() {
        if name.ends_with("Shoulder") || name.ends_with("Elbow") {
            bone.rotation *= k;
        }
    }
}
