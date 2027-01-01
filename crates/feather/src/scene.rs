use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::Result;

use std::collections::{HashMap, HashSet};

use crate::{
    animation::Animation,
    animator::Animator,
    assetsprovider::AssetsProvider,
    atlas::{Atlas, ColorSpace},
    bounds::Frustum,
    camera::Camera,
    clip::{ActiveClip, ClipView, PixelRect},
    lod::LodView,
    material::{Material, MAX_MATERIAL_TEXTURES},
    mirror::Mirror,
    object::Object,
    shader::{Shader, ShaderUniformNames},
    shadow::ShadowLight,
    texture::Texture,
};

use super::{
    math::Mat4,
    mesh::Mesh,
    meshbuffer::MeshBuffer,
    node::{Node, UniformSources},
    objdb::ObjDB,
    uniforms::Uniforms,
};

/// One draw call: a node's mesh, located in a mesh buffer, drawn with the node's material (its
/// shader and texture) and the node's model matrix.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawItem {
    pub node: usize,
    /// Whether the node is transparent (`Node::is_transparent`): blended, and drawn after the
    /// opaque nodes, back to front.
    pub transparent: bool,
    /// Whether the node is a sky (`Node::is_sky`): drawn between the opaque and the transparent
    /// nodes, with matrices of its own (see `sky`).
    pub sky: bool,
    /// Whether the node casts a shadow (`Node::casts_shadow`) and, when culling, may be in the
    /// shadow light's view: whether to draw it into the shadow map.
    pub casts_shadow: bool,
    /// Whether the node may be in the camera's view (always, without culling): whether to draw
    /// it in the main pass.
    pub in_view: bool,
    /// Handle of the node's material (in `Scene::materials`).
    pub material: usize,
    /// Handle of the shader (in `Scene::shaders`) of the node's material.
    pub shader: usize,
    /// Handle of the mesh buffer (in `Scene::buffers`) holding the mesh.
    pub mesh_buffer: usize,
    pub model: Mat4,
    /// First index of the mesh in the buffer's index buffer.
    pub first_index: u32,
    pub index_count: u32,
    /// Added to every index: where the mesh's vertices start in the buffer's vertex buffer.
    pub vertex_offset: i32,
    /// The pixels the node may be drawn in, when clips leave only a part of the image (see
    /// `clip`); only with `Culling::with_target_size`. They are never empty while `in_view`.
    pub clip: Option<PixelRect>,
}

/// What `Scene::draw_items` leaves out: nodes outside the camera's view, and shadow casters
/// outside the shadow light's view (see `bounds`).
#[derive(Debug, Clone)]
pub struct Culling {
    /// The camera's frustum (from its projection × view).
    pub camera: Frustum,
    /// The shadow light's frustum (from `ShadowLight::view_projection`), when the scene has one.
    pub light: Option<Frustum>,
    /// Where the levels of detail are measured from; `None`: every mesh is drawn as it is.
    lod: Option<LodView>,
    view_projection: Mat4,
    /// Turns clips into pixels; `None`: nothing is clipped.
    clip: Option<ClipView>,
    /// Nodes found outside the camera's view, by every `draw_items` call with this culling.
    culled: Cell<usize>,
}

impl Culling {
    /// Culling for a camera's view-projection and, if any, a shadow light's.
    pub fn new(camera_view_projection: &Mat4, light_view_projection: Option<&Mat4>) -> Self {
        Self {
            camera: Frustum::from_matrix(camera_view_projection),
            light: light_view_projection.map(Frustum::from_matrix),
            lod: None,
            view_projection: *camera_view_projection,
            clip: None,
            culled: Cell::new(0),
        }
    }

    /// Draws far meshes with their levels of detail, measured from `lod` (see the `lod` module).
    pub fn with_lod(mut self, lod: Option<LodView>) -> Self {
        self.lod = lod;
        self
    }

    /// Clips nodes (`Node::set_clip`) in an image of this size, in pixels.
    pub fn with_target_size(mut self, width: u32, height: u32) -> Self {
        self.clip = Some(ClipView::new(self.view_projection, width, height));
        self
    }

    /// How many nodes `draw_items` found outside the camera's view with this culling (left out
    /// of the main pass; some may still be drawn into the shadow map), or outside their clip.
    pub fn culled_count(&self) -> usize {
        self.culled.get()
    }
}

/// Puts draw items in the order to draw them:
/// 1. opaque items, grouped by shader so the renderer switches pipelines as little as possible,
///    within a shader by material (descriptor sets) and within a material by mesh buffer
///    (vertex and index buffers); for shaders `instanced` says draw nodes together, also by
///    mesh, so nodes with the same mesh come one after the other (other shaders' nodes keep
///    their order within a mesh buffer: visiting them in mesh order costs cache misses), and
///    then by clip;
/// 2. skies, in the order given: the opaque items hide them, and a sky covers those before it;
/// 3. transparent items, from the farthest to the nearest, so each is blended over everything
///    behind it.
///
/// Distances are measured along the view direction of `view` (the camera's view matrix) to each
/// node's origin. Every item's key is computed once (one matrix product per transparent item,
/// not per comparison); the sort is stable, so items with the same key (at the same place)
/// keep their order.
pub fn sort_for_rendering(
    items: &mut [DrawItem],
    view: &Mat4,
    instanced: impl Fn(usize) -> bool,
) {
    let key = |item: &DrawItem| {
        if item.sky {
            (1u8, 0, 0, 0, 0)
        } else if item.transparent {
            // Distance in front of the camera (it looks down -Z in view space), farthest first.
            let depth = -(view * item.model.w).z;
            (2u8, !ordered_bits(depth) as usize, 0, 0, 0)
        } else {
            let mesh = if instanced(item.shader) {
                item.first_index
            } else {
                0
            };
            (0u8, item.shader, item.material, item.mesh_buffer, mesh)
        }
    };
    if items.iter().any(|item| item.clip.is_some()) {
        items.sort_by_cached_key(|item| {
            let together = !item.transparent && !item.sky && instanced(item.shader);
            (key(item), item.clip.filter(|_| together))
        });
    } else {
        items.sort_by_cached_key(key);
    }
}

/// How many nodes with the same mesh and material a shader without an instance block must draw
/// in one frame for the engine to log, once, that an instance block would draw them together.
pub const INSTANCING_HINT_COUNT: usize = 32;

/// How often, in frames, the engine looks for draws an instance block would save (counting
/// them costs a hash map insert per node).
pub const INSTANCING_HINT_INTERVAL: u64 = 60;

/// For each shader that isn't `instanced` (no instance block), the most `items` drawing the same
/// mesh range with the same material and clip: how many draw calls an instance block would save,
/// for the engine's hint (`INSTANCING_HINT_COUNT`).
pub fn repeated_draws(
    items: &[DrawItem],
    instanced: impl Fn(usize) -> bool,
) -> HashMap<usize, usize> {
    let mut counts = HashMap::<_, usize>::new();
    for item in items.iter().filter(|i| !instanced(i.shader)) {
        let key = (
            item.shader,
            item.material,
            item.mesh_buffer,
            item.first_index,
            item.index_count,
            item.vertex_offset,
            item.clip,
        );
        *counts.entry(key).or_default() += 1;
    }
    let mut most: HashMap<usize, usize> = HashMap::new();
    for (key, count) in counts {
        let entry = most.entry(key.0).or_default();
        *entry = (*entry).max(count);
    }
    most
}

/// The bits of `x` as an integer in the order of `f32::total_cmp`.
fn ordered_bits(x: f32) -> u32 {
    let bits = x.to_bits();
    if bits & 0x8000_0000 != 0 {
        !bits
    } else {
        bits | 0x8000_0000
    }
}

/// Source of `Scene::get_id` values.
static NEXT_SCENE_ID: AtomicU64 = AtomicU64::new(0);

pub struct Scene {
    /// Unique among all scenes created by the process.
    id: u64,
    pub meshes: ObjDB<Mesh>,
    pub buffers: ObjDB<MeshBuffer>,
    /// Add and remove nodes with `create_root_node`, `create_node` and `remove_node`, which
    /// keep the hierarchy and the root list in step.
    pub nodes: ObjDB<Node>,
    /// The nodes without a parent, in the order they became roots.
    roots: Vec<usize>,
    /// Nodes whose uniforms `update_nodes` recomputed.
    nodes_updated: usize,
    /// Kept between walks of `update_subtree`, so they allocate nothing once grown.
    walk_stack: Vec<usize>,
    walk_inherited: Uniforms,
    pub atlases: ObjDB<Atlas>,
    pub shaders: ObjDB<Shader>,
    pub materials: ObjDB<Material>,
    /// The cameras; the scene is drawn through the active one (`set_active_camera`).
    pub cameras: ObjDB<Camera>,
    active_camera: Option<usize>,
    shadow_light: Option<ShadowLight>,
    mirrors: ObjDB<Mirror>,
    needs_create_mesh_buffer: bool,
    /// See `set_lod_distance_scale`.
    pub(crate) lod_distance_scale: f32,
    /// Animations changing the scene; see `add_animation`.
    animations: Animator<Scene>,
}

impl Scene {
    pub fn new() -> Self {
        Self {
            id: NEXT_SCENE_ID.fetch_add(1, Ordering::Relaxed),
            meshes: ObjDB::new(),
            buffers: ObjDB::new(),
            nodes: ObjDB::new(),
            roots: Vec::new(),
            nodes_updated: 0,
            walk_stack: Vec::new(),
            walk_inherited: Uniforms::new(),
            atlases: ObjDB::new(),
            shaders: ObjDB::new(),
            materials: ObjDB::new(),
            cameras: ObjDB::new(),
            active_camera: None,
            shadow_light: None,
            mirrors: ObjDB::new(),
            needs_create_mesh_buffer: false,
            lod_distance_scale: 1.0,
            animations: Animator::new(),
        }
    }

    /// Identifies the scene: no two scenes created by the process have the same id. The
    /// renderer uses it to notice when it is given a different scene, whose handles mean
    /// different objects.
    pub fn get_id(&self) -> u64 {
        self.id
    }

    /// Sets the light casting the scene's shadows (`None`: no shadows). See `shadow`.
    pub fn set_shadow_light(&mut self, light: Option<ShadowLight>) {
        self.shadow_light = light;
    }

    pub fn get_shadow_light(&self) -> Option<&ShadowLight> {
        self.shadow_light.as_ref()
    }

    pub fn add_mesh(&mut self, mesh: Mesh) -> usize {
        self.needs_create_mesh_buffer = true;
        self.meshes.add(mesh)
    }

    pub fn create_root_node(&mut self, name: Option<String>) -> usize {
        let handle = self.nodes.add(Node::new_root(name));
        self.roots.push(handle);
        handle
    }

    pub fn create_node(&mut self, name: Option<String>, parent_handle: usize) -> Result<usize> {
        if self.nodes.get(parent_handle).is_none() {
            anyhow::bail!("Parent node {parent_handle} not found");
        }
        let node_handle = self.nodes.add(Node::new(name, parent_handle));
        self.nodes
            .get_mut(parent_handle)
            .unwrap()
            .add_child(node_handle);
        Ok(node_handle)
    }

    /// Detaches a node from its parent. The node stays in the scene, with no parent.
    pub fn disconnect_node(&mut self, node_handle: usize) -> Result<()> {
        let node = self
            .nodes
            .get_mut(node_handle)
            .ok_or_else(|| anyhow::anyhow!("Node {node_handle} not found"))?;
        let Some(parent) = node.get_parent() else {
            return Ok(());
        };
        node.set_parent(None);
        if let Some(parent_node) = self.nodes.get_mut(parent) {
            parent_node.remove_child(node_handle);
        }
        self.roots.push(node_handle);
        Ok(())
    }

    /// Removes a node and all its descendants from the scene. Their meshes and materials stay.
    /// Fails if the node does not exist.
    /// Animations targeting any of the removed nodes (`Animation::get_target`) are cancelled, and
    /// mirrors with a removed node as their glass are removed.
    pub fn remove_node(&mut self, node_handle: usize) -> Result<()> {
        self.disconnect_node(node_handle)?;
        self.roots.retain(|&r| r != node_handle);
        let mut removed = HashSet::new();
        let mut stack = vec![node_handle];
        while let Some(handle) = stack.pop() {
            if let Some(node) = self.nodes.get(handle) {
                stack.extend(node.get_children().iter().copied());
            }
            self.nodes.remove(handle);
            removed.insert(handle);
        }
        self.animations.cancel_targeting(&removed);
        let mirrors: Vec<usize> = self
            .mirrors
            .iter()
            .filter(|m| removed.contains(&m.get_node()))
            .map(|m| m.get_handle())
            .collect();
        for mirror in mirrors {
            self.mirrors.remove(mirror);
        }
        Ok(())
    }

    /// Adds an animation changing the scene and returns its handle. It runs from the next
    /// update: the engine advances the animations of every rendered scene once per frame, after
    /// `FeatherApp::on_update` and before drawing (`advance_animations_to`). Its callbacks get the
    /// scene, so they can change anything in it, including its animations. See `animation`.
    ///
    /// `name` lets `find_animation` look the animation up. If the animation has a target node,
    /// removing that node (or an ancestor) cancels it.
    pub fn add_animation(
        &mut self,
        name: Option<String>,
        animation: impl Animation<Scene> + 'static,
    ) -> usize {
        self.animations.add(name, animation)
    }

    /// Handle of the running animation named `name`.
    pub fn find_animation(&self, name: &str) -> Option<usize> {
        self.animations.find(name)
    }

    /// Whether `handle` is a running animation (not finished or cancelled). Handles of finished
    /// animations can be given to new ones.
    pub fn is_animation_running(&self, handle: usize) -> bool {
        self.animations.is_running(handle)
    }

    /// Number of running animations.
    pub fn animation_count(&self) -> usize {
        self.animations.len()
    }

    /// Ends an animation now: applies its final state, runs its end-of-animation callback and
    /// removes it (`Animation::finish`). Does nothing for handles that aren't running, and for
    /// the animation whose callback is calling this.
    pub fn finish_animation(&mut self, handle: usize) {
        let Some(serial) = self.animations.serial_of(handle) else {
            return;
        };
        if let Some(mut taken) = self.animations.take(handle, serial) {
            taken.animation.finish(self);
            self.animations.restore(taken, true);
        }
    }

    /// Removes an animation without running any of its callbacks.
    pub fn cancel_animation(&mut self, handle: usize) {
        self.animations.cancel(handle);
    }

    /// Removes every animation without running any callbacks.
    pub fn cancel_all_animations(&mut self) {
        self.animations.clear();
    }

    /// Sets the time elapsed since an animation started (`Animation::set_elapsed`).
    pub fn set_animation_elapsed(&mut self, handle: usize, time: f32) {
        self.animations.set_elapsed(handle, time);
    }

    /// Advances every animation by `dt` seconds, removing the ones that finish. Animations
    /// added meanwhile by callbacks start in the next update.
    pub fn update_animations(&mut self, dt: f32) {
        for (handle, serial) in self.animations.running() {
            if let Some(mut taken) = self.animations.take(handle, serial) {
                let finished = taken.animation.update(self, dt);
                self.animations.restore(taken, finished);
            }
        }
    }

    /// Advances every animation to `time` (seconds, on a clock that only goes forward): by the
    /// time since the previous call, or by 0 on the first call. The engine calls it every frame
    /// with the time it passes to `FeatherApp::on_update`; an app calling it first, with the same
    /// time, gets the animations applied earlier and the engine's call then changes nothing.
    pub fn advance_animations_to(&mut self, time: f32) {
        let dt = self.animations.advance_time(time);
        self.update_animations(dt);
    }

    pub fn get_node(&self, handle: usize) -> Option<&Node> {
        self.nodes.get(handle)
    }

    pub fn get_node_mut(&mut self, handle: usize) -> Option<&mut Node> {
        self.nodes.get_mut(handle)
    }

    pub fn get_mesh(&self, handle: usize) -> Option<&Mesh> {
        self.meshes.get(handle)
    }

    /// Removes a mesh from the scene, from every node that uses it, and from the levels of
    /// detail of other meshes. Its mesh buffer is
    /// removed with its last mesh, and the renderer then releases its GPU memory. Use it for
    /// meshes that are replaced while the scene is shown, like changing text. Fails if the
    /// mesh does not exist.
    pub fn remove_mesh(&mut self, mesh_handle: usize) -> Result<()> {
        let mesh = self
            .meshes
            .get(mesh_handle)
            .ok_or_else(|| anyhow::anyhow!("Mesh {mesh_handle} not found"))?;
        if let Some(data) = &mesh.mesh_buffer_data {
            let buffer_handle = data.buffer_handle;
            if let Some(buffer) = self.buffers.get_mut(buffer_handle) {
                if buffer.remove_mesh(mesh_handle) {
                    self.buffers.remove(buffer_handle);
                }
            }
        }
        self.meshes.remove(mesh_handle);
        for mesh in self.meshes.iter_mut() {
            mesh.lods.retain(|lod| lod.mesh != mesh_handle);
        }
        for node in self.nodes.iter_mut() {
            if node.get_mesh() == Some(mesh_handle) {
                node.remove_mesh();
            }
        }
        Ok(())
    }

    pub fn node_set_mesh(&mut self, node_handle: usize, mesh_handle: usize) -> Result<()> {
        self.get_node_mut(node_handle)
            .ok_or(anyhow::anyhow!("Node not found"))?
            .set_mesh(mesh_handle);
        Ok(())
    }

    /// Assigns a material to a node. Fails if the node or the material does not exist.
    pub fn node_set_material(&mut self, node_handle: usize, material_handle: usize) -> Result<()> {
        if self.materials.get(material_handle).is_none() {
            anyhow::bail!("Material {material_handle} not found");
        }
        self.get_node_mut(node_handle)
            .ok_or_else(|| anyhow::anyhow!("Node {node_handle} not found"))?
            .set_material(material_handle);
        Ok(())
    }

    // --- shaders and materials ---

    pub fn add_shader(&mut self, shader: Shader) -> usize {
        self.shaders.add(shader)
    }

    /// Creates a shader from vertex and fragment SPIR-V and adds it to the scene.
    /// See `Shader::new` and `ShaderUniformNames` for `uniform_names`.
    pub fn create_shader(
        &mut self,
        name: Option<String>,
        vertex: &[u8],
        fragment: &[u8],
        uniform_names: ShaderUniformNames,
    ) -> Result<usize> {
        let shader = Shader::new(name, vertex, fragment, uniform_names)?;
        Ok(self.add_shader(shader))
    }

    pub fn get_shader(&self, handle: usize) -> Option<&Shader> {
        self.shaders.get(handle)
    }

    pub fn get_shader_mut(&mut self, handle: usize) -> Option<&mut Shader> {
        self.shaders.get_mut(handle)
    }

    /// Creates a material using the given shader. Fails if the shader does not exist.
    pub fn create_material(&mut self, name: Option<String>, shader_handle: usize) -> Result<usize> {
        if self.shaders.get(shader_handle).is_none() {
            anyhow::bail!("Shader {shader_handle} not found");
        }
        Ok(self.materials.add(Material::new(name, shader_handle)))
    }

    pub fn get_material(&self, handle: usize) -> Option<&Material> {
        self.materials.get(handle)
    }

    pub fn get_material_mut(&mut self, handle: usize) -> Option<&mut Material> {
        self.materials.get_mut(handle)
    }

    /// Changes a material's shader. Fails if the material or the shader does not exist.
    pub fn material_set_shader(
        &mut self,
        material_handle: usize,
        shader_handle: usize,
    ) -> Result<()> {
        if self.shaders.get(shader_handle).is_none() {
            anyhow::bail!("Shader {shader_handle} not found");
        }
        self.materials
            .get_mut(material_handle)
            .ok_or_else(|| anyhow::anyhow!("Material {material_handle} not found"))?
            .set_shader(shader_handle);
        Ok(())
    }

    /// Sets the texture in slot 0 of a material (`None` to empty it). Fails if the material or
    /// the texture's atlas does not exist. See `material_set_texture_at`.
    pub fn material_set_texture(
        &mut self,
        material_handle: usize,
        texture: Option<Texture>,
    ) -> Result<()> {
        self.material_set_texture_at(material_handle, 0, texture)
    }

    /// Sets the texture in slot `slot` of a material (`None` to empty it). Fails if the
    /// material or the texture's atlas does not exist, or if `slot` is not below
    /// `MAX_MATERIAL_TEXTURES`.
    pub fn material_set_texture_at(
        &mut self,
        material_handle: usize,
        slot: usize,
        texture: Option<Texture>,
    ) -> Result<()> {
        if slot >= MAX_MATERIAL_TEXTURES {
            anyhow::bail!(
                "Texture slot {slot} out of range (a material has {MAX_MATERIAL_TEXTURES})"
            );
        }
        if let Some(texture) = &texture {
            let atlas = texture.get_atlas();
            if self.atlases.get(atlas).is_none() {
                anyhow::bail!("Atlas {atlas} not found");
            }
        }
        self.materials
            .get_mut(material_handle)
            .ok_or_else(|| anyhow::anyhow!("Material {material_handle} not found"))?
            .set_texture_at(slot, texture);
        Ok(())
    }

    /// The root nodes, in the order they became roots.
    pub fn root_nodes(&self) -> &[usize] {
        &self.roots
    }

    /// Recomputes the global transforms of every node, and the uniforms of the nodes whose
    /// uniforms may have changed since the last time: their own, their material's or their
    /// parent's changed (`Node::uniforms_mut`, `Material::uniforms_mut`), or they have a new
    /// parent or material. `nodes_updated` says how many.
    pub fn update_nodes(&mut self) {
        self.nodes_updated = 0;
        for index in 0..self.roots.len() {
            let root = self.roots[index];
            self.update_subtree(root);
        }
    }

    /// Recomputes the global transforms of a node and all its descendants, and their uniforms
    /// where they may have changed (see `update_nodes`). Use it after changing one node (its
    /// transform, uniforms or material); the node's parent must already be up to date.
    pub fn update_node(&mut self, node_handle: usize) -> Result<()> {
        if self.nodes.get(node_handle).is_none() {
            anyhow::bail!("Node {node_handle} not found");
        }
        self.update_subtree(node_handle);
        Ok(())
    }

    /// How many nodes' uniforms the last `update_nodes` recomputed (with any `update_node`
    /// since).
    pub fn nodes_updated(&self) -> usize {
        self.nodes_updated
    }

    fn update_subtree(&mut self, node_handle: usize) {
        // Depth-first, without recursion, parents before their children; the stack and the
        // list of inherited uniforms are kept for the next walk.
        let mut stack = std::mem::take(&mut self.walk_stack);
        let mut inherited = std::mem::take(&mut self.walk_inherited);
        stack.clear();
        stack.push(node_handle);
        while let Some(handle) = stack.pop() {
            let Some(node) = self.nodes.get(handle) else {
                continue;
            };
            let material = node.get_material().and_then(|m| self.materials.get(m));
            let parent = node.get_parent().and_then(|p| self.nodes.get(p));
            let sources = UniformSources {
                own: node.uniforms_change(),
                material: material.map(|m| (m.get_handle(), m.uniforms_change())),
                parent: parent.map(|p| (p.get_handle(), p.children_change())),
            };
            let parent_transform =
                parent.map(|p| p.get_global_transform().unwrap_or(p.get_transform()));
            let recompute = node.computed_from() != Some(sources);
            let mut inherited_from = None;
            if recompute {
                match parent {
                    Some(parent) => {
                        inherited.clone_from_uniforms(parent.uniforms_for_children());
                        inherited_from = parent.source_for_children();
                    }
                    None => inherited.clear(),
                }
            }

            let node = self.nodes.get_mut(handle).unwrap();
            node.update_global_transform(parent_transform.as_ref());
            if recompute {
                let material = material.map(|m| m.uniforms());
                node.update_dynamic_uniforms(&inherited, inherited_from, material);
                node.set_computed_from(sources);
                self.nodes_updated += 1;
            }
            // Reversed, so that children are visited in the order they were added.
            stack.extend(node.get_children().iter().rev());
        }
        self.walk_stack = stack;
        self.walk_inherited = inherited;
    }

    /// Lists what to draw: every visible node that has a material with an existing shader and
    /// a mesh already placed in a mesh buffer. A hidden node hides its descendants too. Uses
    /// the global transforms computed by `update_nodes`.
    ///
    /// With `culling`, each item says whether its mesh may be in the camera's view (`in_view`)
    /// and whether it casts a shadow that may be in the light's view (`casts_shadow`); nodes
    /// that are neither aren't listed. Nodes with `Node::set_culled(false)` and skies
    /// (`Node::set_sky`) are never culled; skies cast no shadow.
    /// Without `culling`, every item is `in_view`.
    ///
    /// With levels of detail (`Culling::with_lod`), a far node's item has the range of the level
    /// to draw, for the main pass and the shadow alike, and a node too far to be drawn isn't
    /// listed, also when it is never culled.
    ///
    /// With the image's size (`Culling::with_target_size`), nodes are clipped (see `clip`): an
    /// item says to which pixels, and one wholly outside them isn't `in_view`.
    pub fn draw_items(&self, culling: Option<&Culling>) -> Vec<DrawItem> {
        // Room for all, so that a long list isn't moved as it grows; memory not used costs nothing.
        let mut items = Vec::with_capacity(self.nodes.len());
        let clip_view = culling.and_then(|c| c.clip.as_ref());
        // The clips met, and for each node waiting the one it is in, counted from 1 (0: none).
        let mut clips: Vec<ActiveClip> = Vec::new();
        // Reversed, so that nodes are listed in the order they were added, parents first.
        let mut stack: Vec<(u32, u32)> = self.roots.iter().rev().map(|&r| (r as u32, 0)).collect();
        while let Some((handle, mut clip)) = stack.pop() {
            let handle = handle as usize;
            let Some(node) = self.nodes.get(handle) else {
                continue;
            };
            if !node.is_visible() {
                continue;
            }
            if let (Some(own), Some(view)) = (node.get_clip(), clip_view) {
                let model = node.get_global_transform().unwrap_or(node.get_transform());
                let outer = clip.checked_sub(1).map(|i| &clips[i as usize]);
                // One that cuts nothing off leaves the node in no clip, as its parent is then.
                clip = view.activate(&own, &model, outer).map_or(0, |active| {
                    clips.push(active);
                    clips.len() as u32
                });
            }
            stack.extend(node.get_children().iter().rev().map(|&c| (c as u32, clip)));
            let clip = clip.checked_sub(1).map(|i| &clips[i as usize]);

            let Some(mesh) = node.get_mesh().and_then(|m| self.meshes.get(m)) else {
                continue;
            };
            let Some(material) = node.get_material().and_then(|m| self.materials.get(m)) else {
                continue;
            };
            let shader = material.get_shader();
            if self.shaders.get(shader).is_none() {
                continue;
            }
            let model = node.get_global_transform().unwrap_or(node.get_transform());
            // Nothing is seen through an empty clip, also of a node that is never culled.
            let mut in_view = clip.is_none_or(|c| !c.pixels.is_empty());
            let sky = node.is_sky();
            let mut casts_shadow = node.casts_shadow() && !sky;
            if let Some(culling) = culling {
                if let Some(bounds) = mesh.get_bounds().filter(|_| node.is_culled() && !sky) {
                    // Through its clip the camera sees a part of what it sees.
                    let camera = clip.and_then(|c| c.frustum.as_ref());
                    let camera = camera.unwrap_or(&culling.camera);
                    in_view = in_view && camera.intersects(bounds, &model);
                    casts_shadow = casts_shadow
                        && culling.light.map_or(true, |f| f.intersects(bounds, &model));
                }
                if !in_view {
                    culling.culled.set(culling.culled.get() + 1);
                    if !casts_shadow {
                        continue;
                    }
                }
            }
            // The mesh itself, or its level of detail at this distance.
            let level = match culling.and_then(|c| c.lod.as_ref()).filter(|_| !sky) {
                Some(view) => match mesh.level_seen(view, &model) {
                    Some(level) if level != mesh.get_handle() => self.meshes.get(level),
                    Some(_) => Some(mesh),
                    None => None,
                },
                None => Some(mesh),
            };
            let Some(data) = level.and_then(|m| m.mesh_buffer_data.as_ref()) else {
                continue;
            };
            items.push(DrawItem {
                node: handle,
                transparent: node.is_transparent(),
                sky,
                casts_shadow,
                in_view,
                material: material.get_handle(),
                shader,
                mesh_buffer: data.buffer_handle,
                model,
                first_index: data.index_begin_index as u32,
                index_count: data.index_size as u32,
                vertex_offset: data.vertex_begin_index as i32,
                clip: clip.map(|c| c.pixels),
            });
        }
        items
    }

    pub fn add_atlas(&mut self, atlas: Atlas) -> usize {
        self.atlases.add(atlas)
    }

    /// Loads an atlas from the image asset `bitmap` (a PNG or a JPEG) and, when given, its
    /// metadata asset `metadata` (a `.atlas` file), and adds it to the scene. When `name` is
    /// `None` or empty, the bitmap's file name is used. `color_space` says what the pixels mean
    /// (sRGB colours, or linear data such as a normal map). See `Atlas::new_from_image`.
    pub fn create_atlas_from_image(
        &mut self,
        assets: &dyn AssetsProvider,
        bitmap: &str,
        metadata: Option<&str>,
        name: Option<String>,
        color_space: ColorSpace,
    ) -> Result<usize> {
        let atlas = Atlas::new_from_image(assets, bitmap, metadata, name, color_space)?;
        Ok(self.add_atlas(atlas))
    }

    /// Deprecated: the old name of `create_atlas_from_image`, which it calls.
    pub fn create_atlas_from_png(
        &mut self,
        assets: &dyn AssetsProvider,
        bitmap: &str,
        metadata: Option<&str>,
        name: Option<String>,
        color_space: ColorSpace,
    ) -> Result<usize> {
        self.create_atlas_from_image(assets, bitmap, metadata, name, color_space)
    }

    pub fn get_atlas(&self, handle: usize) -> Option<&Atlas> {
        self.atlases.get(handle)
    }

    /// Handle of the first atlas named `name`.
    pub fn find_atlas(&self, name: &str) -> Option<usize> {
        self.atlases.get_by_name(name).map(|a| a.get_handle())
    }

    /// Handle of the first shader named `name`.
    pub fn find_shader(&self, name: &str) -> Option<usize> {
        self.shaders.get_by_name(name).map(|s| s.get_handle())
    }

    /// Handle of the first mesh named `name`.
    pub fn find_mesh(&self, name: &str) -> Option<usize> {
        self.meshes.get_by_name(name).map(|m| m.get_handle())
    }

    /// Handle of the first material named `name`.
    pub fn find_material(&self, name: &str) -> Option<usize> {
        self.materials.get_by_name(name).map(|m| m.get_handle())
    }

    // --- cameras ---

    /// Adds a camera and returns its handle. The first camera added (more exactly: a camera
    /// added while the scene has no active camera) becomes the active camera.
    pub fn add_camera(&mut self, camera: Camera) -> usize {
        let handle = self.cameras.add(camera);
        if self.active_camera.is_none() {
            self.active_camera = Some(handle);
        }
        handle
    }

    pub fn get_camera(&self, handle: usize) -> Option<&Camera> {
        self.cameras.get(handle)
    }

    pub fn get_camera_mut(&mut self, handle: usize) -> Option<&mut Camera> {
        self.cameras.get_mut(handle)
    }

    /// Handle of the first camera named `name`.
    pub fn find_camera(&self, name: &str) -> Option<usize> {
        self.cameras.get_by_name(name).map(|c| c.get_handle())
    }

    /// Removes a camera. If it was the active camera, the remaining camera with the lowest
    /// handle becomes active, or none if no camera is left. Invalid handles are ignored.
    pub fn remove_camera(&mut self, handle: usize) {
        self.cameras.remove(handle);
        if self.active_camera == Some(handle) {
            self.active_camera = self.cameras.iter().map(|c| c.get_handle()).min();
        }
    }

    /// Makes camera `handle` the one the scene is drawn through. Fails if there is no such
    /// camera.
    pub fn set_active_camera(&mut self, handle: usize) -> Result<()> {
        if self.cameras.get(handle).is_none() {
            anyhow::bail!("Camera {handle} not found");
        }
        self.active_camera = Some(handle);
        Ok(())
    }

    /// Handle of the camera the scene is drawn through; `None` when the scene has no camera.
    pub fn active_camera_handle(&self) -> Option<usize> {
        self.active_camera
    }

    /// The camera the scene is drawn through; `None` when the scene has no camera.
    pub fn active_camera(&self) -> Option<&Camera> {
        self.cameras.get(self.active_camera?)
    }

    pub fn active_camera_mut(&mut self) -> Option<&mut Camera> {
        self.cameras.get_mut(self.active_camera?)
    }

    // --- mirrors ---

    /// Adds a mirror and returns its handle: while its glass is in the camera's view, the engine
    /// draws the scene as the glass reflects it into the mirror's scene texture, every frame,
    /// before the scene itself. See `mirror`. Only mirrors of the window's scenes are drawn, not
    /// of texture scenes.
    ///
    /// Fails if the node or the atlas doesn't exist, if the atlas isn't a scene texture, or if
    /// another mirror has it.
    pub fn add_mirror(&mut self, mirror: Mirror) -> Result<usize> {
        let (node, atlas) = (mirror.get_node(), mirror.get_atlas());
        if self.nodes.get(node).is_none() {
            anyhow::bail!("Node {node} not found");
        }
        let Some(texture) = self.atlases.get(atlas) else {
            anyhow::bail!("Atlas {atlas} not found");
        };
        if texture.get_scene_texture().is_none() {
            anyhow::bail!("Atlas {atlas} isn't a scene texture");
        }
        if self.mirrors.iter().any(|m| m.get_atlas() == atlas) {
            anyhow::bail!("Atlas {atlas} is another mirror's");
        }
        Ok(self.mirrors.add(mirror))
    }

    /// Removes a mirror; its glass and its scene texture stay. Invalid handles are ignored.
    pub fn remove_mirror(&mut self, handle: usize) {
        self.mirrors.remove(handle);
    }

    pub fn get_mirror(&self, handle: usize) -> Option<&Mirror> {
        self.mirrors.get(handle)
    }

    pub fn mirrors(&self) -> impl Iterator<Item = &Mirror> {
        self.mirrors.iter()
    }

    pub fn create_mesh_buffer(&mut self) -> usize {
        let mesh_buffer = MeshBuffer::new();
        self.buffers.add(mesh_buffer)
    }

    pub fn build_missing_mesh_buffers(&mut self) -> Result<()> {
        if !self.needs_create_mesh_buffer {
            return Ok(());
        }
        let mut to_build = Vec::new();
        for mesh in self.meshes.iter() {
            if !mesh.has_buffers_assigned() {
                to_build.push(mesh.get_handle());
            }
        }

        if to_build.is_empty() {
            self.needs_create_mesh_buffer = false;
            return Ok(());
        }

        let mesh_buffer_handle = self.create_mesh_buffer();
        let mesh_buffer = self.buffers.get_mut(mesh_buffer_handle).unwrap();

        for mesh_handle in to_build {
            let mesh = self.meshes.get_mut(mesh_handle).unwrap();
            mesh_buffer.add_mesh(mesh);
        }
        self.needs_create_mesh_buffer = false;
        Ok(())
    }
}

impl Default for Scene {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 512x512 PNG in testdata/.
    const TEST_PNG: &str = "atlas_512.png";
    use crate::math::{Vec2, Vec3};
    use crate::uniform::UniformValue;
    use crate::vertex::Vertex;
    use cgmath::SquareMatrix;

    /// Mesh with `num_vertices` dummy vertices and `num_indices` indices.
    fn test_mesh(num_vertices: usize, num_indices: usize) -> Mesh {
        let vertices = (0..num_vertices)
            .map(|i| {
                Vertex::new(
                    Vec3::new(i as f32, 0.0, 0.0),
                    Vec3::new(0.0, 0.0, 1.0),
                    Vec2::new(0.0, 0.0),
                )
            })
            .collect();
        let indices = (0..num_indices as u32).collect();
        Mesh::new(None, vertices, indices)
    }

    // --- nodes ---

    #[test]
    fn new_scene_is_empty() {
        let scene = Scene::new();
        assert_eq!(scene.meshes.iter().count(), 0);
        assert_eq!(scene.buffers.iter().count(), 0);
        assert_eq!(scene.nodes.iter().count(), 0);
    }

    #[test]
    fn scenes_have_unique_ids() {
        let a = Scene::new();
        let b = Scene::new();
        let c = Scene::default();
        assert_ne!(a.get_id(), b.get_id());
        assert_ne!(b.get_id(), c.get_id());
        assert_ne!(a.get_id(), c.get_id());
    }

    #[test]
    fn default_scene_is_empty() {
        let scene = Scene::default();
        assert_eq!(scene.nodes.iter().count(), 0);
    }

    #[test]
    fn create_root_node() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(Some("root".to_string()));

        let node = scene.get_node(root).unwrap();
        assert!(node.is_root());
        assert_eq!(node.get_parent(), None);
        assert_eq!(node.get_handle(), root);
        assert_eq!(node.get_name(), Some("root".to_string()));
        assert!(node.get_children().is_empty());
        assert_eq!(node.get_mesh(), None);
    }

    #[test]
    fn create_node_links_parent_and_child() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(Some("root".to_string()));
        let child = scene.create_node(Some("child".to_string()), root).unwrap();

        assert_ne!(root, child);

        let child_node = scene.get_node(child).unwrap();
        assert!(!child_node.is_root());
        assert_eq!(child_node.get_parent(), Some(root));
        assert_eq!(child_node.get_handle(), child);

        let root_node = scene.get_node(root).unwrap();
        assert!(root_node.get_children().contains(&child));
        assert_eq!(root_node.get_children().len(), 1);
    }

    #[test]
    fn create_multiple_children() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let a = scene.create_node(Some("a".to_string()), root).unwrap();
        let b = scene.create_node(Some("b".to_string()), root).unwrap();
        let c = scene.create_node(None, root).unwrap();

        let children = scene.get_node(root).unwrap().get_children();
        assert_eq!(children.len(), 3);
        assert!(children.contains(&a));
        assert!(children.contains(&b));
        assert!(children.contains(&c));
    }

    #[test]
    fn create_nested_hierarchy() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let child = scene.create_node(None, root).unwrap();
        let grandchild = scene.create_node(None, child).unwrap();

        assert_eq!(
            scene.get_node(grandchild).unwrap().get_parent(),
            Some(child)
        );
        assert_eq!(scene.get_node(child).unwrap().get_parent(), Some(root));

        // Grandchild is a child of `child` only, not of the root.
        assert!(scene
            .get_node(child)
            .unwrap()
            .get_children()
            .contains(&grandchild));
        assert!(!scene
            .get_node(root)
            .unwrap()
            .get_children()
            .contains(&grandchild));
    }

    #[test]
    fn get_node_mut_modifies_node() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);

        scene.get_node_mut(root).unwrap().set_mesh(7);
        assert_eq!(scene.get_node(root).unwrap().get_mesh(), Some(7));
    }

    #[test]
    fn disconnect_node_removes_it_from_parent() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let a = scene.create_node(None, root).unwrap();
        let b = scene.create_node(None, root).unwrap();

        scene.disconnect_node(a).unwrap();

        let children = scene.get_node(root).unwrap().get_children();
        assert!(!children.contains(&a));
        assert!(children.contains(&b));
        // The node itself still exists in the scene, now without a parent.
        let node = scene.get_node(a).unwrap();
        assert_eq!(node.get_parent(), None);
        assert!(node.is_root());
    }

    #[test]
    fn children_keep_the_order_they_were_added_in() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let children: Vec<usize> = (0..20)
            .map(|_| scene.create_node(None, root).unwrap())
            .collect();
        assert_eq!(scene.get_node(root).unwrap().get_children(), children);

        scene.remove_node(children[5]).unwrap();
        scene.disconnect_node(children[12]).unwrap();
        let kept: Vec<usize> = children
            .iter()
            .copied()
            .filter(|&c| c != children[5] && c != children[12])
            .collect();
        assert_eq!(scene.get_node(root).unwrap().get_children(), kept);
    }

    #[test]
    fn root_list_follows_creating_disconnecting_and_removing() {
        let mut scene = Scene::new();
        let a = scene.create_root_node(None);
        let b = scene.create_root_node(None);
        let child = scene.create_node(None, a).unwrap();
        let grandchild = scene.create_node(None, child).unwrap();
        assert_eq!(scene.root_nodes(), [a, b]);

        // A disconnected node becomes a root, with its subtree.
        scene.disconnect_node(child).unwrap();
        assert_eq!(scene.root_nodes(), [a, b, child]);
        // Disconnecting a root changes nothing.
        scene.disconnect_node(child).unwrap();
        assert_eq!(scene.root_nodes(), [a, b, child]);

        // Removing a root removes it from the list; removing a non-root doesn't touch it.
        scene.remove_node(grandchild).unwrap();
        scene.remove_node(a).unwrap();
        assert_eq!(scene.root_nodes(), [b, child]);

        // A handle given again to a node with a parent isn't a root.
        let reused = scene.create_node(None, b).unwrap();
        assert_ne!(reused, child);
        assert_eq!(scene.root_nodes(), [b, child]);

        // The root list is the set of nodes without a parent.
        let mut expected: Vec<usize> = scene
            .nodes
            .iter()
            .filter(|n| n.is_root())
            .map(|n| n.get_handle())
            .collect();
        let mut roots = scene.root_nodes().to_vec();
        expected.sort();
        roots.sort();
        assert_eq!(roots, expected);
    }

    #[test]
    fn update_nodes_reaches_disconnected_subtrees() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let child = scene.create_node(None, root).unwrap();
        let grandchild = scene.create_node(None, child).unwrap();
        scene.get_node_mut(child).unwrap().uniforms_mut().set("x", 1u32);
        scene.disconnect_node(child).unwrap();
        scene.update_nodes();
        assert!(scene
            .get_node(grandchild)
            .unwrap()
            .dynamic_uniforms()
            .get("x")
            .is_some());
    }

    #[test]
    fn disconnect_node_with_invalid_handle_fails() {
        let mut scene = Scene::new();
        assert!(scene.disconnect_node(42).is_err());
    }

    #[test]
    fn create_node_with_invalid_parent_fails() {
        let mut scene = Scene::new();
        assert!(scene.create_node(None, 42).is_err());
        // Nothing was added.
        assert_eq!(scene.nodes.iter().count(), 0);
    }

    #[test]
    fn nodes_with_same_name_do_not_overwrite_each_other() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let first = scene.create_node(Some("a".to_string()), root).unwrap();
        let grandchild = scene.create_node(None, first).unwrap();
        let second = scene.create_node(Some("a".to_string()), root).unwrap();

        assert_ne!(first, second);
        assert_eq!(scene.get_node(root).unwrap().get_children().len(), 2);
        // The first node keeps its own child.
        assert!(scene
            .get_node(first)
            .unwrap()
            .get_children()
            .contains(&grandchild));
        assert!(scene.get_node(second).unwrap().get_children().is_empty());
    }

    #[test]
    fn get_node_with_invalid_handle_returns_none() {
        let mut scene = Scene::new();
        assert!(scene.get_node(42).is_none());
        assert!(scene.get_node_mut(42).is_none());
        assert!(scene.get_mesh(42).is_none());
    }

    #[test]
    fn node_set_mesh_with_invalid_handle_fails() {
        let mut scene = Scene::new();
        assert!(scene.node_set_mesh(42, 0).is_err());
    }

    #[test]
    fn disconnect_root_node_is_noop() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let child = scene.create_node(None, root).unwrap();

        scene.disconnect_node(root).unwrap();

        assert!(scene
            .get_node(root)
            .unwrap()
            .get_children()
            .contains(&child));
    }

    // --- meshes ---

    #[test]
    fn add_mesh_and_get_mesh() {
        let mut scene = Scene::new();
        let m0 = scene.add_mesh(test_mesh(3, 3));
        let m1 = scene.add_mesh(test_mesh(4, 6));

        assert_ne!(m0, m1);
        assert_eq!(scene.get_mesh(m0).unwrap().gen_num_vertexes(), 3);
        assert_eq!(scene.get_mesh(m1).unwrap().gen_num_vertexes(), 4);
        assert_eq!(scene.get_mesh(m1).unwrap().get_handle(), m1);
    }

    #[test]
    fn node_set_mesh_assigns_mesh() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let mesh = scene.add_mesh(test_mesh(3, 3));

        scene.node_set_mesh(root, mesh).unwrap();

        assert_eq!(scene.get_node(root).unwrap().get_mesh(), Some(mesh));
    }

    #[test]
    fn node_set_mesh_on_removed_node_fails() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        scene.nodes.remove(root);

        assert!(scene.node_set_mesh(root, 0).is_err());
    }

    // --- shaders and materials ---

    use crate::assetsprovider::tests::test_resources;
    use crate::shader::tests::{basic_names, FRAG, VERT};

    #[test]
    fn create_shader_adds_it() {
        let mut scene = Scene::new();
        let shader = scene
            .create_shader(
                Some("basic".to_string()),
                VERT,
                FRAG,
                ShaderUniformNames::matrices("model", "view", "proj")
                    .with_texture_sampler("texSampler", None),
            )
            .unwrap();

        let shader_obj = scene.get_shader(shader).unwrap();
        assert_eq!(shader_obj.get_handle(), shader);
        assert_eq!(shader_obj.get_vertex(), VERT);
        assert_eq!(shader_obj.get_uniform_model_name(), Some("model"));
        assert_eq!(shader_obj.get_uniform_view_name(), Some("view"));
        assert_eq!(shader_obj.get_uniform_proj_name(), Some("proj"));
        assert_eq!(
            scene.shaders.get_by_name("basic").unwrap().get_handle(),
            shader
        );
    }

    #[test]
    fn create_shader_with_invalid_code_fails() {
        let mut scene = Scene::new();
        assert!(scene
            .create_shader(None, &[1, 2, 3], FRAG, ShaderUniformNames::default())
            .is_err());
        assert_eq!(scene.shaders.iter().count(), 0);
    }

    #[test]
    fn create_material_uses_shader() {
        let mut scene = Scene::new();
        let shader = scene
            .create_shader(None, VERT, FRAG, basic_names())
            .unwrap();
        let material = scene
            .create_material(Some("wood".to_string()), shader)
            .unwrap();

        let material_obj = scene.get_material(material).unwrap();
        assert_eq!(material_obj.get_handle(), material);
        assert_eq!(material_obj.get_shader(), shader);
        assert_eq!(material_obj.get_name(), Some("wood".to_string()));
    }

    #[test]
    fn create_material_with_invalid_shader_fails() {
        let mut scene = Scene::new();
        assert!(scene.create_material(None, 42).is_err());
        assert_eq!(scene.materials.iter().count(), 0);
    }

    #[test]
    fn material_set_texture() {
        let mut scene = Scene::new();
        let atlas = scene.add_atlas(test_atlas(None));
        let shader = scene
            .create_shader(None, VERT, FRAG, basic_names())
            .unwrap();
        let material = scene.create_material(None, shader).unwrap();

        let texture = scene.get_atlas(atlas).unwrap().get_full_texture();
        assert_eq!(texture.get_atlas(), atlas);
        scene.material_set_texture(material, Some(texture)).unwrap();
        assert_eq!(
            scene.get_material(material).unwrap().get_texture(),
            Some(&texture)
        );

        scene.material_set_texture(material, None).unwrap();
        assert_eq!(scene.get_material(material).unwrap().get_texture(), None);
    }

    #[test]
    fn material_set_texture_with_invalid_handles_fails() {
        let mut scene = Scene::new();
        let atlas = scene.add_atlas(test_atlas(None));
        let shader = scene
            .create_shader(None, VERT, FRAG, basic_names())
            .unwrap();
        let material = scene.create_material(None, shader).unwrap();

        assert!(scene
            .material_set_texture(material, Some(Texture::full(42)))
            .is_err());
        assert!(scene
            .material_set_texture(42, Some(Texture::full(atlas)))
            .is_err());
        assert_eq!(scene.get_material(material).unwrap().get_texture(), None);
    }

    #[test]
    fn material_set_texture_at() {
        let mut scene = Scene::new();
        let color = scene.add_atlas(test_atlas(Some("color")));
        let normals = scene.add_atlas(test_atlas(Some("normals")));
        let shader = scene
            .create_shader(None, VERT, FRAG, basic_names())
            .unwrap();
        let material = scene.create_material(None, shader).unwrap();

        scene
            .material_set_texture(material, Some(Texture::full(color)))
            .unwrap();
        scene
            .material_set_texture_at(material, 1, Some(Texture::full(normals)))
            .unwrap();
        let m = scene.get_material(material).unwrap();
        assert_eq!(m.get_texture_at(0), Some(&Texture::full(color)));
        assert_eq!(m.get_texture_at(1), Some(&Texture::full(normals)));

        // Past the last slot, or an unknown atlas: an error, nothing changes.
        assert!(scene
            .material_set_texture_at(material, MAX_MATERIAL_TEXTURES, None)
            .is_err());
        assert!(scene
            .material_set_texture_at(material, 2, Some(Texture::full(42)))
            .is_err());
        assert_eq!(
            scene.get_material(material).unwrap().get_texture_at(2),
            None
        );
    }

    #[test]
    fn material_set_shader() {
        let mut scene = Scene::new();
        let s1 = scene
            .create_shader(None, VERT, FRAG, basic_names())
            .unwrap();
        let s2 = scene
            .create_shader(None, VERT, FRAG, basic_names())
            .unwrap();
        let material = scene.create_material(None, s1).unwrap();

        scene.material_set_shader(material, s2).unwrap();
        assert_eq!(scene.get_material(material).unwrap().get_shader(), s2);

        assert!(scene.material_set_shader(material, 42).is_err());
        assert!(scene.material_set_shader(42, s1).is_err());
        assert_eq!(scene.get_material(material).unwrap().get_shader(), s2);
    }

    #[test]
    fn node_set_material() {
        let mut scene = Scene::new();
        let node = scene.create_root_node(None);
        let shader = scene
            .create_shader(None, VERT, FRAG, basic_names())
            .unwrap();
        let material = scene.create_material(None, shader).unwrap();

        scene.node_set_material(node, material).unwrap();
        assert_eq!(scene.get_node(node).unwrap().get_material(), Some(material));
    }

    #[test]
    fn node_set_material_with_invalid_handles_fails() {
        let mut scene = Scene::new();
        let node = scene.create_root_node(None);
        let shader = scene
            .create_shader(None, VERT, FRAG, basic_names())
            .unwrap();
        let material = scene.create_material(None, shader).unwrap();

        assert!(scene.node_set_material(node, 42).is_err());
        assert!(scene.node_set_material(42, material).is_err());
        assert_eq!(scene.get_node(node).unwrap().get_material(), None);
    }

    #[test]
    fn materials_are_shared_between_nodes() {
        let mut scene = Scene::new();
        let a = scene.create_root_node(None);
        let b = scene.create_root_node(None);
        let shader = scene
            .create_shader(None, VERT, FRAG, basic_names())
            .unwrap();
        let material = scene.create_material(None, shader).unwrap();

        scene.node_set_material(a, material).unwrap();
        scene.node_set_material(b, material).unwrap();

        assert_eq!(scene.get_node(a).unwrap().get_material(), Some(material));
        assert_eq!(scene.get_node(b).unwrap().get_material(), Some(material));
        assert_eq!(scene.materials.iter().count(), 1);
    }

    // --- dynamic uniforms ---

    #[test]
    fn dynamic_uniforms_are_inherited_through_hierarchy() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let child = scene.create_node(None, root).unwrap();
        let grandchild = scene.create_node(None, child).unwrap();
        scene
            .get_node_mut(root)
            .unwrap()
            .uniforms_mut()
            .set("a", 1u32);
        scene
            .get_node_mut(child)
            .unwrap()
            .uniforms_mut()
            .set("b", 2u32);

        scene.update_nodes();

        let dynamic = scene.get_node(grandchild).unwrap().dynamic_uniforms();
        assert_eq!(dynamic.get("a"), Some(&UniformValue::UInt(1)));
        assert_eq!(dynamic.get("b"), Some(&UniformValue::UInt(2)));
        assert_eq!(dynamic.len(), 2);

        // A parent does not see its children's uniforms.
        assert_eq!(
            scene.get_node(root).unwrap().dynamic_uniforms().get("b"),
            None
        );
    }

    #[test]
    fn own_uniforms_override_inherited_ones() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let child = scene.create_node(None, root).unwrap();
        let grandchild = scene.create_node(None, child).unwrap();
        scene
            .get_node_mut(root)
            .unwrap()
            .uniforms_mut()
            .set("a", 1u32);
        scene
            .get_node_mut(child)
            .unwrap()
            .uniforms_mut()
            .set("a", 10u32);

        scene.update_nodes();

        assert_eq!(
            scene.get_node(root).unwrap().dynamic_uniforms().get("a"),
            Some(&UniformValue::UInt(1))
        );
        assert_eq!(
            scene.get_node(child).unwrap().dynamic_uniforms().get("a"),
            Some(&UniformValue::UInt(10))
        );
        // The override is passed further down.
        assert_eq!(
            scene
                .get_node(grandchild)
                .unwrap()
                .dynamic_uniforms()
                .get("a"),
            Some(&UniformValue::UInt(10))
        );
    }

    #[test]
    fn siblings_do_not_affect_each_other() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let a = scene.create_node(None, root).unwrap();
        let b = scene.create_node(None, root).unwrap();
        scene
            .get_node_mut(root)
            .unwrap()
            .uniforms_mut()
            .set("x", 1u32);
        scene.get_node_mut(a).unwrap().uniforms_mut().set("x", 2u32);

        scene.update_nodes();

        assert_eq!(
            scene.get_node(a).unwrap().dynamic_uniforms().get("x"),
            Some(&UniformValue::UInt(2))
        );
        assert_eq!(
            scene.get_node(b).unwrap().dynamic_uniforms().get("x"),
            Some(&UniformValue::UInt(1))
        );
    }

    #[test]
    fn separate_roots_do_not_share_uniforms() {
        let mut scene = Scene::new();
        let r1 = scene.create_root_node(None);
        let r2 = scene.create_root_node(None);
        scene
            .get_node_mut(r1)
            .unwrap()
            .uniforms_mut()
            .set("x", 1u32);

        scene.update_nodes();

        assert!(scene.get_node(r2).unwrap().dynamic_uniforms().is_empty());
    }

    #[test]
    fn update_node_updates_subtree_only() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let a = scene.create_node(None, root).unwrap();
        let a_child = scene.create_node(None, a).unwrap();
        let b = scene.create_node(None, root).unwrap();
        scene
            .get_node_mut(root)
            .unwrap()
            .uniforms_mut()
            .set("x", 1u32);
        scene.update_nodes();

        scene.get_node_mut(a).unwrap().uniforms_mut().set("y", 2u32);
        scene.get_node_mut(b).unwrap().uniforms_mut().set("y", 3u32);
        scene.update_node(a).unwrap();

        // `a` and its child are updated and still inherit from the root.
        let a_child_dynamic = scene.get_node(a_child).unwrap().dynamic_uniforms();
        assert_eq!(a_child_dynamic.get("x"), Some(&UniformValue::UInt(1)));
        assert_eq!(a_child_dynamic.get("y"), Some(&UniformValue::UInt(2)));
        // `b` is outside the subtree, so it is not updated yet.
        assert_eq!(scene.get_node(b).unwrap().dynamic_uniforms().get("y"), None);
    }

    #[test]
    fn update_node_with_invalid_handle_fails() {
        let mut scene = Scene::new();
        assert!(scene.update_node(42).is_err());
    }

    #[test]
    fn disconnected_node_stops_inheriting() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let child = scene.create_node(None, root).unwrap();
        scene
            .get_node_mut(root)
            .unwrap()
            .uniforms_mut()
            .set("x", 1u32);
        scene
            .get_node_mut(child)
            .unwrap()
            .uniforms_mut()
            .set("y", 2u32);
        scene.update_nodes();

        scene.disconnect_node(child).unwrap();
        scene.update_nodes();

        let dynamic = scene.get_node(child).unwrap().dynamic_uniforms();
        assert_eq!(dynamic.get("x"), None);
        assert_eq!(dynamic.get("y"), Some(&UniformValue::UInt(2)));
    }

    /// Creates a material with one uniform and returns its handle.
    fn material_with(scene: &mut Scene, name: &str, value: u32) -> usize {
        let shader = scene
            .create_shader(None, VERT, FRAG, basic_names())
            .unwrap();
        let material = scene.create_material(None, shader).unwrap();
        scene
            .get_material_mut(material)
            .unwrap()
            .uniforms_mut()
            .set(name, value);
        material
    }

    #[test]
    fn material_uniforms_are_part_of_dynamic_uniforms() {
        let mut scene = Scene::new();
        let node = scene.create_root_node(None);
        let material = material_with(&mut scene, "m", 1);
        scene.node_set_material(node, material).unwrap();

        scene.update_nodes();

        assert_eq!(
            scene.get_node(node).unwrap().dynamic_uniforms().get("m"),
            Some(&UniformValue::UInt(1))
        );
    }

    #[test]
    fn node_uniforms_override_material_uniforms() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let child = scene.create_node(None, root).unwrap();
        let material = material_with(&mut scene, "x", 1);
        scene.node_set_material(child, material).unwrap();
        scene.node_set_material(root, material).unwrap();
        // Own uniform beats the root's material; inherited beats the child's material.
        scene
            .get_node_mut(root)
            .unwrap()
            .uniforms_mut()
            .set("x", 2u32);

        scene.update_nodes();

        assert_eq!(
            scene.get_node(root).unwrap().dynamic_uniforms().get("x"),
            Some(&UniformValue::UInt(2))
        );
        assert_eq!(
            scene.get_node(child).unwrap().dynamic_uniforms().get("x"),
            Some(&UniformValue::UInt(2))
        );
    }

    #[test]
    fn material_uniforms_are_not_inherited() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let child = scene.create_node(None, root).unwrap();
        let root_material = material_with(&mut scene, "texSampler", 1);
        let child_material = material_with(&mut scene, "texSampler", 2);
        scene.node_set_material(root, root_material).unwrap();
        scene.node_set_material(child, child_material).unwrap();
        let grandchild = scene.create_node(None, child).unwrap();

        scene.update_nodes();

        // The child uses its own material, not the root's.
        assert_eq!(
            scene
                .get_node(child)
                .unwrap()
                .dynamic_uniforms()
                .get("texSampler"),
            Some(&UniformValue::UInt(2))
        );
        // A node without a material gets nothing from its ancestors' materials.
        assert_eq!(
            scene
                .get_node(grandchild)
                .unwrap()
                .dynamic_uniforms()
                .get("texSampler"),
            None
        );
    }

    #[test]
    fn update_node_picks_up_material_change() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let child = scene.create_node(None, root).unwrap();
        scene
            .get_node_mut(root)
            .unwrap()
            .uniforms_mut()
            .set("a", 1u32);
        let material = material_with(&mut scene, "m", 1);
        scene.node_set_material(child, material).unwrap();
        scene.update_nodes();

        scene
            .get_material_mut(material)
            .unwrap()
            .uniforms_mut()
            .set("m", 5u32);
        scene.update_node(child).unwrap();

        let dynamic = scene.get_node(child).unwrap().dynamic_uniforms();
        assert_eq!(dynamic.get("m"), Some(&UniformValue::UInt(5)));
        // Still inherits from the parent.
        assert_eq!(dynamic.get("a"), Some(&UniformValue::UInt(1)));
    }

    #[test]
    fn update_node_does_not_inherit_parent_material() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let child = scene.create_node(None, root).unwrap();
        let material = material_with(&mut scene, "m", 1);
        scene.node_set_material(root, material).unwrap();
        scene.update_nodes();

        scene.update_node(child).unwrap();

        assert_eq!(
            scene.get_node(child).unwrap().dynamic_uniforms().get("m"),
            None
        );
    }

    // --- atlases and textures ---

    /// 1x1 in-memory atlas.
    fn test_atlas(name: Option<&str>) -> Atlas {
        Atlas::from_rgba(
            name.map(str::to_string),
            1,
            1,
            vec![0, 0, 0, 255],
            ColorSpace::Srgb,
        )
    }

    #[test]
    fn create_atlas_from_image_adds_atlas() {
        let mut scene = Scene::new();
        let atlas = scene
            .create_atlas_from_image(&*test_resources(), TEST_PNG, None, None, ColorSpace::Srgb)
            .unwrap();

        let atlas_obj = scene.get_atlas(atlas).unwrap();
        assert_eq!(atlas_obj.get_handle(), atlas);
        assert_eq!(atlas_obj.get_name(), Some(TEST_PNG.to_string()));
        assert_eq!((atlas_obj.get_width(), atlas_obj.get_height()), (512, 512));
        assert_eq!(
            scene.atlases.get_by_name(TEST_PNG).unwrap().get_handle(),
            atlas
        );
    }

    #[test]
    fn create_atlas_from_image_with_name() {
        let mut scene = Scene::new();
        let atlas = scene
            .create_atlas_from_image(
                &*test_resources(),
                TEST_PNG,
                None,
                Some("bricks".to_string()),
                ColorSpace::Linear,
            )
            .unwrap();
        assert_eq!(
            scene.get_atlas(atlas).unwrap().get_name(),
            Some("bricks".to_string())
        );
        assert_eq!(
            scene.get_atlas(atlas).unwrap().get_color_space(),
            ColorSpace::Linear
        );
    }

    #[test]
    fn create_atlas_from_image_with_missing_file_fails() {
        let mut scene = Scene::new();
        assert!(scene
            .create_atlas_from_image(
                &*test_resources(),
                "does_not_exist.png",
                None,
                None,
                ColorSpace::Srgb
            )
            .is_err());
        assert_eq!(scene.atlases.iter().count(), 0);
    }

    #[test]
    fn textures_of_an_atlas_in_the_scene_refer_to_it() {
        let mut scene = Scene::new();
        scene.add_atlas(test_atlas(Some("first")));
        let mut atlas =
            Atlas::from_rgba(Some("b".to_string()), 4, 4, vec![0; 64], ColorSpace::Srgb);
        atlas.set_metadata("quarter 0 0 2 2").unwrap();
        let b = scene.add_atlas(atlas);

        let atlas = scene.get_atlas(b).unwrap();
        assert_eq!(atlas.get_full_texture(), Texture::full(b));
        assert_eq!(
            atlas.get_texture("quarter"),
            Some(Texture::new(b, 0.0, 0.5, 0.0, 0.5))
        );
    }

    // --- cameras ---

    #[test]
    fn scene_starts_without_camera() {
        let mut scene = Scene::new();
        assert_eq!(scene.active_camera_handle(), None);
        assert!(scene.active_camera().is_none());
        assert!(scene.active_camera_mut().is_none());
    }

    #[test]
    fn first_camera_added_is_active() {
        let mut scene = Scene::new();
        let first = scene.add_camera(Camera::perspective().with_name("first"));
        let second = scene.add_camera(Camera::perspective().with_name("second"));
        assert_ne!(first, second);
        assert_eq!(scene.active_camera_handle(), Some(first));
        assert_eq!(
            scene.active_camera().unwrap().get_name().as_deref(),
            Some("first")
        );
        assert_eq!(scene.find_camera("second"), Some(second));
        assert_eq!(scene.find_camera("nope"), None);
    }

    #[test]
    fn set_active_camera_switches_cameras() {
        let mut scene = Scene::new();
        let first = scene.add_camera(Camera::perspective());
        let second = scene.add_camera(Camera::perspective());
        scene.set_active_camera(second).unwrap();
        assert_eq!(scene.active_camera_handle(), Some(second));

        scene.active_camera_mut().unwrap().set_fov(70.0);
        assert_eq!(scene.get_camera(second).unwrap().get_fov(), 70.0);
        assert_eq!(scene.get_camera(first).unwrap().get_fov(), 45.0);

        let error = scene.set_active_camera(99).unwrap_err().to_string();
        assert!(error.contains("Camera 99 not found"), "{error}");
        assert_eq!(scene.active_camera_handle(), Some(second));
    }

    #[test]
    fn removing_the_active_camera_activates_the_lowest_handle() {
        let mut scene = Scene::new();
        let a = scene.add_camera(Camera::perspective());
        let b = scene.add_camera(Camera::perspective());
        let c = scene.add_camera(Camera::perspective());
        scene.set_active_camera(c).unwrap();

        // Removing an inactive camera keeps the active one.
        scene.remove_camera(b);
        assert_eq!(scene.active_camera_handle(), Some(c));

        scene.remove_camera(c);
        assert_eq!(scene.active_camera_handle(), Some(a));

        scene.remove_camera(a);
        assert_eq!(scene.active_camera_handle(), None);
        assert!(scene.active_camera().is_none());

        // With no active camera, the next camera added becomes active.
        let d = scene.add_camera(Camera::perspective());
        assert_eq!(scene.active_camera_handle(), Some(d));
    }

    #[test]
    fn find_objects_by_name() {
        let mut scene = Scene::new();
        let atlas = scene.add_atlas(test_atlas(Some("atlas")));
        let shader = scene
            .create_shader(Some("shader".to_string()), VERT, FRAG, basic_names())
            .unwrap();
        let material = scene
            .create_material(Some("material".to_string()), shader)
            .unwrap();
        let mesh = scene.add_mesh(Mesh::new(Some("mesh".to_string()), Vec::new(), Vec::new()));

        assert_eq!(scene.find_atlas("atlas"), Some(atlas));
        assert_eq!(scene.find_shader("shader"), Some(shader));
        assert_eq!(scene.find_material("material"), Some(material));
        assert_eq!(scene.find_mesh("mesh"), Some(mesh));
        assert_eq!(scene.find_atlas("shader"), None);
        assert_eq!(scene.find_mesh("missing"), None);
    }

    // --- mesh buffers ---

    #[test]
    fn create_mesh_buffer_returns_distinct_handles() {
        let mut scene = Scene::new();
        let b0 = scene.create_mesh_buffer();
        let b1 = scene.create_mesh_buffer();

        assert_ne!(b0, b1);
        assert_eq!(scene.buffers.iter().count(), 2);
    }

    #[test]
    fn build_missing_mesh_buffers_without_meshes_creates_nothing() {
        let mut scene = Scene::new();
        scene.build_missing_mesh_buffers().unwrap();
        assert_eq!(scene.buffers.iter().count(), 0);
    }

    #[test]
    fn build_missing_mesh_buffers_packs_meshes_into_one_buffer() {
        let mut scene = Scene::new();
        let m0 = scene.add_mesh(test_mesh(3, 6));
        let m1 = scene.add_mesh(test_mesh(4, 9));

        scene.build_missing_mesh_buffers().unwrap();

        assert_eq!(scene.buffers.iter().count(), 1);
        let buffer = scene.buffers.iter().next().unwrap();
        let buffer_handle = buffer.get_handle();
        assert_eq!(buffer.data_size_for_vertexes(), 7 * size_of::<Vertex>());
        assert_eq!(buffer.data_size_for_indexes(), 15 * size_of::<u32>());

        let d0 = scene
            .get_mesh(m0)
            .unwrap()
            .mesh_buffer_data
            .as_ref()
            .unwrap();
        assert_eq!(d0.buffer_handle, buffer_handle);
        assert_eq!(d0.vertex_begin_index, 0);
        assert_eq!(d0.index_begin_index, 0);
        assert_eq!(d0.index_size, 6);

        // Second mesh starts right after the first one.
        let d1 = scene
            .get_mesh(m1)
            .unwrap()
            .mesh_buffer_data
            .as_ref()
            .unwrap();
        assert_eq!(d1.buffer_handle, buffer_handle);
        assert_eq!(d1.vertex_begin_index, 3);
        assert_eq!(d1.index_begin_index, 6);
        assert_eq!(d1.index_size, 9);
    }

    #[test]
    fn remove_node_removes_its_subtree() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let kept = scene.create_node(Some("kept".into()), root).unwrap();
        let node = scene.create_node(None, root).unwrap();
        let child = scene.create_node(None, node).unwrap();
        let grandchild = scene.create_node(None, child).unwrap();
        let mesh = scene.add_mesh(test_mesh(3, 3));
        scene.node_set_mesh(child, mesh).unwrap();

        scene.remove_node(node).unwrap();
        for removed in [node, child, grandchild] {
            assert!(scene.get_node(removed).is_none());
        }
        assert_eq!(
            scene
                .get_node(root)
                .unwrap()
                .get_children()
                .iter()
                .copied()
                .collect::<Vec<_>>(),
            vec![kept]
        );
        assert!(scene.get_mesh(mesh).is_some());
        assert!(scene.remove_node(node).is_err());
    }

    #[test]
    fn remove_mesh_removes_it_from_nodes_and_its_buffer() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let node = scene.create_node(None, root).unwrap();
        let m0 = scene.add_mesh(test_mesh(3, 3));
        let m1 = scene.add_mesh(test_mesh(4, 6));
        scene.node_set_mesh(node, m0).unwrap();
        scene.build_missing_mesh_buffers().unwrap();
        let buffer = scene.buffers.iter().next().unwrap().get_handle();

        scene.remove_mesh(m0).unwrap();
        assert!(scene.get_mesh(m0).is_none());
        assert_eq!(scene.get_node(node).unwrap().get_mesh(), None);
        // The other mesh keeps the buffer, and its place in it.
        let data = scene
            .get_mesh(m1)
            .unwrap()
            .mesh_buffer_data
            .as_ref()
            .unwrap();
        assert_eq!((data.buffer_handle, data.vertex_begin_index), (buffer, 3));
        assert_eq!(
            scene.buffers.get(buffer).unwrap().get_mesh_handles(),
            vec![m1]
        );

        // The last mesh takes the buffer with it.
        scene.remove_mesh(m1).unwrap();
        assert_eq!(scene.buffers.iter().count(), 0);
        assert!(scene.remove_mesh(m1).is_err());
    }

    #[test]
    fn a_new_buffer_reusing_a_removed_buffers_handle_has_another_id() {
        let mut scene = Scene::new();
        let m0 = scene.add_mesh(test_mesh(3, 3));
        scene.build_missing_mesh_buffers().unwrap();
        let old = scene.buffers.iter().next().unwrap();
        let (old_handle, old_id) = (old.get_handle(), old.get_id());

        scene.remove_mesh(m0).unwrap();
        let m1 = scene.add_mesh(test_mesh(5, 6));
        scene.build_missing_mesh_buffers().unwrap();
        let new = scene.buffers.iter().next().unwrap();
        assert_eq!(new.get_handle(), old_handle);
        assert_ne!(new.get_id(), old_id);
        assert_eq!(new.get_mesh_handles(), vec![m1]);
    }

    #[test]
    fn build_missing_mesh_buffers_twice_does_not_create_another_buffer() {
        let mut scene = Scene::new();
        scene.add_mesh(test_mesh(3, 3));

        scene.build_missing_mesh_buffers().unwrap();
        scene.build_missing_mesh_buffers().unwrap();

        assert_eq!(scene.buffers.iter().count(), 1);
    }

    #[test]
    fn build_missing_mesh_buffers_only_builds_new_meshes() {
        let mut scene = Scene::new();
        let m0 = scene.add_mesh(test_mesh(3, 3));
        scene.build_missing_mesh_buffers().unwrap();
        let first_buffer = scene
            .get_mesh(m0)
            .unwrap()
            .mesh_buffer_data
            .as_ref()
            .unwrap()
            .buffer_handle;

        let m1 = scene.add_mesh(test_mesh(5, 6));
        scene.build_missing_mesh_buffers().unwrap();

        assert_eq!(scene.buffers.iter().count(), 2);

        // The first mesh keeps its original buffer.
        let d0 = scene
            .get_mesh(m0)
            .unwrap()
            .mesh_buffer_data
            .as_ref()
            .unwrap();
        assert_eq!(d0.buffer_handle, first_buffer);

        // The new mesh goes into a new buffer, starting at offset 0.
        let d1 = scene
            .get_mesh(m1)
            .unwrap()
            .mesh_buffer_data
            .as_ref()
            .unwrap();
        assert_ne!(d1.buffer_handle, first_buffer);
        assert_eq!(d1.vertex_begin_index, 0);
        assert_eq!(d1.index_begin_index, 0);

        let new_buffer = scene.buffers.get(d1.buffer_handle).unwrap();
        assert_eq!(new_buffer.data_size_for_vertexes(), 5 * size_of::<Vertex>());
        assert_eq!(new_buffer.data_size_for_indexes(), 6 * size_of::<u32>());
    }

    // --- transforms and drawing ---

    fn translation(x: f32, y: f32, z: f32) -> Mat4 {
        Mat4::from_translation(Vec3::new(x, y, z))
    }

    /// Creates a shader and a material using it; returns (shader, material).
    // --- recomputing only what changed ---

    /// A material without a shader: enough for uniforms.
    fn uniform_material(scene: &mut Scene) -> usize {
        scene.materials.add(crate::material::Material::new(None, 0))
    }

    #[test]
    fn update_nodes_recomputes_only_the_changed_subtree() {
        use crate::uniform::UniformValue;

        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let a = scene.create_node(None, root).unwrap();
        let a1 = scene.create_node(None, a).unwrap();
        let b = scene.create_node(None, root).unwrap();
        let b1 = scene.create_node(None, b).unwrap();
        scene.update_nodes();
        assert_eq!(scene.nodes_updated(), 5); // all of them, the first time
        scene.update_nodes();
        assert_eq!(scene.nodes_updated(), 0);

        scene.get_node_mut(a).unwrap().uniforms_mut().set("x", 1u32);
        scene.update_nodes();
        assert_eq!(scene.nodes_updated(), 2); // a and a1
        let x = |scene: &Scene, n: usize| {
            scene.get_node(n).unwrap().dynamic_uniforms().get("x").copied()
        };
        assert_eq!(x(&scene, a1), Some(UniformValue::UInt(1)));
        assert_eq!(x(&scene, b1), None);

        // Set on the root, it reaches everyone.
        scene.get_node_mut(root).unwrap().uniforms_mut().set("y", 2u32);
        scene.update_nodes();
        assert_eq!(scene.nodes_updated(), 5);
        assert!(scene.get_node(b1).unwrap().dynamic_uniforms().get("y").is_some());

        // Transforms are still computed every time.
        scene
            .get_node_mut(b)
            .unwrap()
            .set_transform(Mat4::from_translation(cgmath::vec3(1.0, 0.0, 0.0)));
        scene.update_nodes();
        assert_eq!(scene.nodes_updated(), 0);
        assert_eq!(
            scene.get_node(b1).unwrap().get_global_transform(),
            Some(Mat4::from_translation(cgmath::vec3(1.0, 0.0, 0.0)))
        );
    }

    #[test]
    fn setting_the_same_value_again_does_not_recompute_the_children() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let child = scene.create_node(None, root).unwrap();
        scene.create_node(None, child).unwrap();
        scene.get_node_mut(root).unwrap().uniforms_mut().set("x", 1u32);
        scene.update_nodes();

        scene.get_node_mut(root).unwrap().uniforms_mut().set("x", 1u32);
        scene.update_nodes();
        assert_eq!(scene.nodes_updated(), 1); // the root alone
    }

    #[test]
    fn a_changed_material_reaches_every_node_with_it() {
        use crate::uniform::UniformValue;

        let mut scene = Scene::new();
        let material = uniform_material(&mut scene);
        let other = uniform_material(&mut scene);
        let root = scene.create_root_node(None);
        let a = scene.create_node(None, root).unwrap();
        let b = scene.create_node(None, root).unwrap();
        let c = scene.create_node(None, root).unwrap();
        for n in [a, b] {
            scene.get_node_mut(n).unwrap().set_material(material);
        }
        scene.get_node_mut(c).unwrap().set_material(other);
        scene.update_nodes();

        scene.get_material_mut(material).unwrap().uniforms_mut().set("m", 3u32);
        scene.update_nodes();
        assert_eq!(scene.nodes_updated(), 2);
        for n in [a, b] {
            assert_eq!(
                scene.get_node(n).unwrap().dynamic_uniforms().get("m"),
                Some(&UniformValue::UInt(3))
            );
        }

        // Another material: the node recomputes with it.
        scene.get_node_mut(c).unwrap().set_material(material);
        scene.update_nodes();
        assert_eq!(scene.nodes_updated(), 1);
        assert_eq!(
            scene.get_node(c).unwrap().dynamic_uniforms().get("m"),
            Some(&UniformValue::UInt(3))
        );
    }

    #[test]
    fn new_disconnected_and_reused_nodes_get_the_right_uniforms() {
        use crate::uniform::UniformValue;

        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        scene.get_node_mut(root).unwrap().uniforms_mut().set("x", 1u32);
        let child = scene.create_node(None, root).unwrap();
        let grandchild = scene.create_node(None, child).unwrap();
        scene.update_nodes();

        // A node created under an existing parent: it alone is computed.
        let late = scene.create_node(None, root).unwrap();
        scene.update_nodes();
        assert_eq!(scene.nodes_updated(), 1);
        assert_eq!(
            scene.get_node(late).unwrap().dynamic_uniforms().get("x"),
            Some(&UniformValue::UInt(1))
        );

        // Disconnected, the subtree no longer inherits.
        scene.disconnect_node(child).unwrap();
        scene.update_nodes();
        assert_eq!(scene.nodes_updated(), 2);
        assert!(scene.get_node(grandchild).unwrap().dynamic_uniforms().is_empty());
        assert_eq!(scene.get_node(grandchild).unwrap().inherited_from(), None);

        // A removed node's handle given to a new node: the new node doesn't keep old lists.
        scene.remove_node(late).unwrap();
        let reused = scene.create_node(None, child).unwrap();
        assert_eq!(reused, late);
        scene.update_nodes();
        assert!(scene.get_node(reused).unwrap().dynamic_uniforms().is_empty());
    }

    /// The uniforms a node should have, computed from scratch: its material's, then its
    /// ancestors' own from the root down, then its own; and the nearest ancestor with uniforms.
    fn expected_uniforms(scene: &Scene, node: usize) -> (Uniforms, Uniforms, Option<usize>) {
        let mut ancestors = Vec::new();
        let mut parent = scene.get_node(node).unwrap().get_parent();
        while let Some(p) = parent {
            ancestors.push(p);
            parent = scene.get_node(p).unwrap().get_parent();
        }
        let mut inherited = Uniforms::new();
        for &a in ancestors.iter().rev() {
            for u in scene.get_node(a).unwrap().uniforms() {
                inherited.set(u.name, u.value);
            }
        }
        let from = ancestors
            .iter()
            .copied()
            .find(|&a| !scene.get_node(a).unwrap().uniforms().is_empty());
        let n = scene.get_node(node).unwrap();
        let mut dynamic = n
            .get_material()
            .and_then(|m| scene.materials.get(m))
            .map(|m| m.uniforms().clone())
            .unwrap_or_default();
        for u in inherited.iter().chain(n.uniforms().iter()) {
            dynamic.set(u.name, u.value);
        }
        (inherited, dynamic, from)
    }

    #[test]
    fn uniforms_after_any_changes_equal_a_full_recompute() {
        let mut scene = Scene::new();
        let materials = [uniform_material(&mut scene), uniform_material(&mut scene)];
        let mut nodes = vec![scene.create_root_node(None)];
        // A small generator, so the test is the same every run.
        let mut seed = 12345u64;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) % n as u64) as usize
        };
        let names = ["a", "b", "c"];
        for round in 0..300 {
            for _ in 0..1 + next(4) {
                let node = nodes[next(nodes.len())];
                match next(9) {
                    0 | 1 => {
                        nodes.push(scene.create_node(None, node).unwrap());
                    }
                    2 | 3 => {
                        let name = names[next(3)];
                        let value = next(3) as u32;
                        let node = scene.get_node_mut(node).unwrap();
                        node.uniforms_mut().set(name, value);
                    }
                    4 => {
                        let name = names[next(3)];
                        scene.get_node_mut(node).unwrap().uniforms_mut().remove(name);
                    }
                    5 => {
                        let material = materials[next(2)];
                        scene.get_node_mut(node).unwrap().set_material(material);
                    }
                    6 => {
                        let material = materials[next(2)];
                        let (name, value) = (names[next(3)], next(3) as u32);
                        let material = scene.get_material_mut(material).unwrap();
                        material.uniforms_mut().set(name, value);
                    }
                    7 => scene.disconnect_node(node).unwrap(),
                    _ => {
                        if nodes.len() > 1 {
                            scene.remove_node(node).unwrap();
                            nodes.retain(|&n| scene.get_node(n).is_some());
                        }
                    }
                }
                if nodes.is_empty() {
                    nodes.push(scene.create_root_node(None));
                }
            }
            scene.update_nodes();
            for &n in &nodes {
                let (inherited, dynamic, from) = expected_uniforms(&scene, n);
                let node = scene.get_node(n).unwrap();
                assert_eq!(node.inherited_uniforms(), &inherited, "round {round}, node {n}");
                assert_eq!(node.dynamic_uniforms(), &dynamic, "round {round}, node {n}");
                assert_eq!(node.inherited_from(), from, "round {round}, node {n}");
            }
        }
        assert!(nodes.len() > 20, "{}", nodes.len());
    }

    fn test_material(scene: &mut Scene) -> (usize, usize) {
        let shader = scene
            .create_shader(None, VERT, FRAG, basic_names())
            .unwrap();
        let material = scene.create_material(None, shader).unwrap();
        (shader, material)
    }

    #[test]
    fn update_nodes_computes_global_transforms() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let child = scene.create_node(None, root).unwrap();
        let grandchild = scene.create_node(None, child).unwrap();
        scene
            .get_node_mut(root)
            .unwrap()
            .set_transform(translation(1.0, 0.0, 0.0));
        scene
            .get_node_mut(child)
            .unwrap()
            .set_transform(translation(0.0, 2.0, 0.0));
        scene
            .get_node_mut(grandchild)
            .unwrap()
            .set_transform(translation(0.0, 0.0, 3.0));

        scene.update_nodes();

        let global = |h| scene.get_node(h).unwrap().get_global_transform();
        assert_eq!(global(root), Some(translation(1.0, 0.0, 0.0)));
        assert_eq!(global(child), Some(translation(1.0, 2.0, 0.0)));
        assert_eq!(global(grandchild), Some(translation(1.0, 2.0, 3.0)));
    }

    #[test]
    fn update_node_recomputes_subtree_transforms() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let child = scene.create_node(None, root).unwrap();
        let grandchild = scene.create_node(None, child).unwrap();
        scene
            .get_node_mut(root)
            .unwrap()
            .set_transform(translation(1.0, 0.0, 0.0));
        scene.update_nodes();

        scene
            .get_node_mut(child)
            .unwrap()
            .set_transform(translation(0.0, 5.0, 0.0));
        scene.update_node(child).unwrap();

        let global = |h| scene.get_node(h).unwrap().get_global_transform();
        assert_eq!(global(child), Some(translation(1.0, 5.0, 0.0)));
        assert_eq!(global(grandchild), Some(translation(1.0, 5.0, 0.0)));
    }

    #[test]
    fn draw_items_list_nodes_with_meshes() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let a = scene.create_node(None, root).unwrap();
        let b = scene.create_node(None, a).unwrap();
        let _no_mesh = scene.create_node(None, root).unwrap();
        let mesh_a = scene.add_mesh(test_mesh(4, 6));
        let mesh_b = scene.add_mesh(test_mesh(3, 3));
        scene.node_set_mesh(a, mesh_a).unwrap();
        scene.node_set_mesh(b, mesh_b).unwrap();
        let (shader, material) = test_material(&mut scene);
        scene.node_set_material(a, material).unwrap();
        scene.node_set_material(b, material).unwrap();
        scene
            .get_node_mut(a)
            .unwrap()
            .set_transform(translation(1.0, 0.0, 0.0));
        scene
            .get_node_mut(b)
            .unwrap()
            .set_transform(translation(0.0, 1.0, 0.0));
        scene.build_missing_mesh_buffers().unwrap();
        scene.update_nodes();

        let mut items = scene.draw_items(None);
        items.sort_by_key(|i| i.node);
        assert_eq!(items.len(), 2);

        let buffer = scene.buffers.iter().next().unwrap().get_handle();
        let data_a = scene
            .get_mesh(mesh_a)
            .unwrap()
            .mesh_buffer_data
            .as_ref()
            .unwrap();
        let data_b = scene
            .get_mesh(mesh_b)
            .unwrap()
            .mesh_buffer_data
            .as_ref()
            .unwrap();
        let item = |node| *items.iter().find(|i| i.node == node).unwrap();

        assert_eq!(
            item(a),
            DrawItem {
                node: a,
                transparent: false,
                sky: false,
                casts_shadow: false,
                in_view: true,
                material,
                shader,
                mesh_buffer: buffer,
                model: translation(1.0, 0.0, 0.0),
                first_index: data_a.index_begin_index as u32,
                index_count: 6,
                vertex_offset: data_a.vertex_begin_index as i32,
                clip: None,
            }
        );
        assert_eq!(
            item(b),
            DrawItem {
                node: b,
                transparent: false,
                sky: false,
                casts_shadow: false,
                in_view: true,
                material,
                shader,
                mesh_buffer: buffer,
                model: translation(1.0, 1.0, 0.0),
                first_index: data_b.index_begin_index as u32,
                index_count: 3,
                vertex_offset: data_b.vertex_begin_index as i32,
                clip: None,
            }
        );
    }

    #[test]
    fn draw_items_list_nodes_in_the_order_they_were_added() {
        let mut scene = Scene::new();
        let mesh = scene.add_mesh(test_mesh(3, 3));
        let (_, material) = test_material(&mut scene);
        let with_mesh = |scene: &mut Scene, node: usize| {
            scene.node_set_mesh(node, mesh).unwrap();
            scene.node_set_material(node, material).unwrap();
            node
        };
        // Depth first, parents before their children, siblings and roots in the order they
        // were added.
        let first = scene.create_root_node(None);
        let mut expected = vec![with_mesh(&mut scene, first)];
        let parent = scene.create_node(None, first).unwrap();
        expected.push(with_mesh(&mut scene, parent));
        let children: Vec<usize> = (0..10)
            .map(|_| scene.create_node(None, parent).unwrap())
            .collect();
        let sibling = scene.create_node(None, first).unwrap();
        let second = scene.create_root_node(None);
        for &child in &children {
            expected.push(with_mesh(&mut scene, child));
        }
        expected.push(with_mesh(&mut scene, sibling));
        expected.push(with_mesh(&mut scene, second));
        scene.build_missing_mesh_buffers().unwrap();
        scene.update_nodes();

        let nodes: Vec<usize> = scene.draw_items(None).iter().map(|i| i.node).collect();
        assert_eq!(nodes, expected);
    }

    #[test]
    fn draw_items_skip_meshes_without_buffers() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let mesh = scene.add_mesh(test_mesh(3, 3));
        scene.node_set_mesh(root, mesh).unwrap();
        let (_, material) = test_material(&mut scene);
        scene.node_set_material(root, material).unwrap();
        scene.update_nodes();

        assert!(scene.draw_items(None).is_empty());
    }

    #[test]
    fn draw_items_skip_nodes_without_material() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let mesh = scene.add_mesh(test_mesh(3, 3));
        scene.node_set_mesh(root, mesh).unwrap();
        scene.build_missing_mesh_buffers().unwrap();
        scene.update_nodes();

        assert!(scene.draw_items(None).is_empty());
    }

    #[test]
    fn draw_items_skip_materials_with_removed_shader() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let mesh = scene.add_mesh(test_mesh(3, 3));
        scene.node_set_mesh(root, mesh).unwrap();
        let (shader, material) = test_material(&mut scene);
        scene.node_set_material(root, material).unwrap();
        scene.shaders.remove(shader);
        scene.build_missing_mesh_buffers().unwrap();
        scene.update_nodes();

        assert!(scene.draw_items(None).is_empty());
    }

    #[test]
    fn draw_items_use_the_material_shader() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let a = scene.create_node(None, root).unwrap();
        let b = scene.create_node(None, root).unwrap();
        let mesh = scene.add_mesh(test_mesh(3, 3));
        let (shader_a, material_a) = test_material(&mut scene);
        let (shader_b, material_b) = test_material(&mut scene);
        for (node, material) in [(a, material_a), (b, material_b)] {
            scene.node_set_mesh(node, mesh).unwrap();
            scene.node_set_material(node, material).unwrap();
        }
        scene.build_missing_mesh_buffers().unwrap();
        scene.update_nodes();

        let items = scene.draw_items(None);
        let shader_of = |node| items.iter().find(|i| i.node == node).unwrap().shader;
        assert_eq!(shader_of(a), shader_a);
        assert_eq!(shader_of(b), shader_b);
    }

    #[test]
    fn draw_items_report_transparent_nodes() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let opaque = scene.create_node(None, root).unwrap();
        let glass = scene.create_node(None, root).unwrap();
        let mesh = scene.add_mesh(test_mesh(3, 3));
        let (_, material) = test_material(&mut scene);
        for node in [opaque, glass] {
            scene.node_set_mesh(node, mesh).unwrap();
            scene.node_set_material(node, material).unwrap();
        }
        assert!(!scene.get_node(glass).unwrap().is_transparent());
        scene.get_node_mut(glass).unwrap().set_transparent(true);
        assert!(scene.get_node(glass).unwrap().is_transparent());
        scene.build_missing_mesh_buffers().unwrap();
        scene.update_nodes();

        let items = scene.draw_items(None);
        let item = |node| items.iter().find(|i| i.node == node).unwrap();
        assert!(!item(opaque).transparent);
        assert!(item(glass).transparent);
    }

    #[test]
    fn draw_items_say_which_nodes_cast_shadows() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let mesh = scene.add_mesh(test_mesh(3, 3));
        let (_, material) = test_material(&mut scene);
        let caster = scene.create_node(None, root).unwrap();
        let other = scene.create_node(None, root).unwrap();
        for node in [caster, other] {
            scene.node_set_mesh(node, mesh).unwrap();
            scene.node_set_material(node, material).unwrap();
        }
        scene.get_node_mut(caster).unwrap().set_casts_shadow(true);
        scene.build_missing_mesh_buffers().unwrap();
        scene.update_nodes();

        let items = scene.draw_items(None);
        let item = |node| items.iter().find(|i| i.node == node).unwrap();
        assert!(item(caster).casts_shadow);
        assert!(!item(other).casts_shadow);

        assert!(scene.get_shadow_light().is_none());
        let light = crate::shadow::ShadowLight::from_matrix(translation(1.0, 0.0, 0.0));
        scene.set_shadow_light(Some(light));
        assert_eq!(scene.get_shadow_light(), Some(&light));
    }

    #[test]
    fn draw_items_cull_by_camera_and_light() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        // Vertices at x = 0, 1, 2.
        let mesh = scene.add_mesh(test_mesh(3, 3));
        let (_, material) = test_material(&mut scene);
        let node = |scene: &mut Scene, x: f32, casts_shadow: bool| {
            let node = scene.create_node(None, root).unwrap();
            scene.node_set_mesh(node, mesh).unwrap();
            scene.node_set_material(node, material).unwrap();
            let n = scene.get_node_mut(node).unwrap();
            n.set_transform(translation(x, 0.0, 0.5));
            n.set_casts_shadow(casts_shadow);
            node
        };
        // The camera sees x in -1..1, the light x in 99..101 (y -1..1, z 0..1 for both).
        let seen = node(&mut scene, 0.0, false);
        let seen_caster = node(&mut scene, 0.0, true);
        let lit_caster = node(&mut scene, 99.5, true);
        let lit_not_caster = node(&mut scene, 99.5, false);
        let neither = node(&mut scene, 50.0, true);
        let unculled = node(&mut scene, 50.0, true);
        scene.get_node_mut(unculled).unwrap().set_culled(false);
        scene.build_missing_mesh_buffers().unwrap();
        scene.update_nodes();

        let light = translation(-100.0, 0.0, 0.0);
        let culling = Culling::new(&Mat4::identity(), Some(&light));
        let items = scene.draw_items(Some(&culling));
        let item = |node| items.iter().find(|i: &&DrawItem| i.node == node);
        let flags = |node| item(node).map(|i| (i.in_view, i.casts_shadow));
        assert_eq!(culling.culled_count(), 3);
        assert_eq!(flags(seen), Some((true, false)));
        assert_eq!(flags(seen_caster), Some((true, false)));
        assert_eq!(flags(lit_caster), Some((false, true)));
        assert_eq!(flags(lit_not_caster), None);
        assert_eq!(flags(neither), None);
        assert_eq!(flags(unculled), Some((true, true)));

        // Without a shadow light, casters keep casting wherever they are.
        let culling = Culling::new(&Mat4::identity(), None);
        let items = scene.draw_items(Some(&culling));
        let flags = |node| {
            items
                .iter()
                .find(|i| i.node == node)
                .map(|i| (i.in_view, i.casts_shadow))
        };
        assert_eq!(flags(seen), Some((true, false)));
        assert_eq!(flags(neither), Some((false, true)));
        assert_eq!(flags(lit_not_caster), None);

        // Without culling, everything is listed and in view.
        let items = scene.draw_items(None);
        assert_eq!(items.len(), 6);
        assert!(items.iter().all(|i| i.in_view));
    }

    #[test]
    fn draw_items_culling_keeps_hidden_nodes_hidden() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let mesh = scene.add_mesh(test_mesh(3, 3));
        let (_, material) = test_material(&mut scene);
        let node = scene.create_node(None, root).unwrap();
        scene.node_set_mesh(node, mesh).unwrap();
        scene.node_set_material(node, material).unwrap();
        let n = scene.get_node_mut(node).unwrap();
        n.set_transform(translation(0.0, 0.0, 0.5));
        n.set_culled(false);
        n.set_visible(false);
        scene.build_missing_mesh_buffers().unwrap();
        scene.update_nodes();

        let culling = Culling::new(&Mat4::identity(), None);
        assert!(scene.draw_items(Some(&culling)).is_empty());
    }

    fn item_at(node: usize, shader: usize, transparent: bool, y: f32) -> DrawItem {
        DrawItem {
            node,
            transparent,
            sky: false,
            casts_shadow: false,
            in_view: true,
            material: 0,
            shader,
            mesh_buffer: 0,
            model: translation(0.0, y, 0.0),
            first_index: 0,
            index_count: 3,
            vertex_offset: 0,
            clip: None,
        }
    }

    #[test]
    fn skies_come_between_opaque_and_transparent_in_the_order_given() {
        let sky = |node, shader, transparent| DrawItem {
            sky: true,
            ..item_at(node, shader, transparent, 0.0)
        };
        let mut items = vec![
            item_at(1, 5, true, 0.0),
            sky(2, 9, false),
            sky(3, 0, true),
            sky(4, 4, false),
            item_at(5, 7, false, 0.0),
            item_at(6, 1, false, 0.0),
        ];
        sort_for_rendering(&mut items, &Mat4::identity(), |_| true);
        let order: Vec<_> = items.iter().map(|i| i.node).collect();
        assert_eq!(order, [6, 5, 2, 3, 4, 1]);
    }

    #[test]
    fn skies_are_always_drawn_and_cast_no_shadow() {
        let mut scene = Scene::new();
        let node = scene.create_root_node(None);
        let mesh = scene.add_mesh(test_mesh(3, 3));
        let (_, material) = test_material(&mut scene);
        scene.node_set_mesh(node, mesh).unwrap();
        scene.node_set_material(node, material).unwrap();
        let n = scene.get_node_mut(node).unwrap();
        n.set_transform(translation(500.0, 0.0, 0.0));
        n.set_casts_shadow(true);
        scene.build_missing_mesh_buffers().unwrap();
        scene.update_nodes();
        // Outside both views.
        let culling = Culling::new(&Mat4::identity(), Some(&Mat4::identity()));
        assert!(scene.draw_items(Some(&culling)).is_empty());
        scene.get_node_mut(node).unwrap().set_sky(true);
        let items = scene.draw_items(Some(&culling));
        assert_eq!(items.len(), 1);
        assert!(items[0].sky && items[0].in_view && !items[0].casts_shadow);
    }

    #[test]
    fn repeated_draws_count_the_same_mesh_and_material() {
        let at = |node, shader, material, first_index| DrawItem {
            material,
            first_index,
            ..item_at(node, shader, false, 0.0)
        };
        let items = vec![
            at(0, 1, 0, 0),
            at(1, 1, 0, 0),
            at(2, 1, 0, 6),
            at(3, 1, 7, 0),
            at(4, 1, 0, 0),
            at(5, 2, 0, 0),
            at(6, 3, 0, 0),
            at(7, 3, 0, 0),
        ];
        let most = repeated_draws(&items, |shader| shader == 3);
        assert_eq!(most.get(&1), Some(&3));
        assert_eq!(most.get(&2), Some(&1));
        // Instanced shaders already draw them together.
        assert_eq!(most.get(&3), None);
    }

    #[test]
    fn instanced_shaders_items_are_sorted_by_mesh() {
        let view = <Mat4 as cgmath::SquareMatrix>::identity();
        let at = |node, shader, first_index| DrawItem {
            first_index,
            ..item_at(node, shader, false, 0.0)
        };
        let mut items = vec![at(0, 1, 6), at(1, 1, 0), at(2, 1, 6), at(3, 2, 6), at(4, 2, 0)];
        // Shader 1 is instanced: its nodes by mesh; shader 2's keep their order.
        sort_for_rendering(&mut items, &view, |shader| shader == 1);
        let nodes: Vec<usize> = items.iter().map(|i| i.node).collect();
        assert_eq!(nodes, [1, 0, 2, 3, 4]);
    }

    #[test]
    fn instanced_shaders_items_with_the_same_clip_stay_together() {
        let view = <Mat4 as cgmath::SquareMatrix>::identity();
        let pixels = |left| PixelRect {
            left,
            top: 0,
            right: 100,
            bottom: 100,
        };
        let at = |node, shader, transparent, clip: Option<u16>| DrawItem {
            clip: clip.map(pixels),
            ..item_at(node, shader, transparent, 0.0)
        };
        let mut items = vec![
            at(0, 1, false, Some(20)),
            at(1, 1, false, Some(10)),
            at(2, 1, false, Some(20)),
            at(3, 1, false, None),
            at(4, 2, false, Some(20)),
            at(5, 2, false, Some(10)),
            at(6, 1, true, Some(20)),
            at(7, 1, true, Some(10)),
        ];
        // Shader 1 is instanced. Shader 2's and transparent items keep their order.
        sort_for_rendering(&mut items, &view, |shader| shader == 1);
        let nodes: Vec<usize> = items.iter().map(|i| i.node).collect();
        assert_eq!(nodes, [3, 1, 0, 2, 4, 5, 6, 7]);

        // The hint counts what could be drawn together.
        let most = repeated_draws(&items, |_| false);
        assert_eq!((most[&1], most[&2]), (3, 1));
    }

    #[test]
    fn opaque_items_come_first_grouped_by_shader() {
        let view = <Mat4 as cgmath::SquareMatrix>::identity();
        let mut items = vec![
            item_at(0, 2, false, 0.0),
            item_at(1, 1, true, 0.0),
            item_at(2, 1, false, 0.0),
            item_at(3, 2, false, 0.0),
            item_at(4, 0, false, 0.0),
        ];
        sort_for_rendering(&mut items, &view, |_| false);
        let order: Vec<usize> = items.iter().map(|i| i.node).collect();
        // Shader 0, then 1, then 2 (in their original order), then the transparent item.
        assert_eq!(order, [4, 2, 0, 3, 1]);
    }

    #[test]
    fn opaque_items_of_a_shader_are_grouped_by_material_then_mesh_buffer() {
        let view = <Mat4 as cgmath::SquareMatrix>::identity();
        let item = |node, material, mesh_buffer| DrawItem {
            material,
            mesh_buffer,
            ..item_at(node, 1, false, 0.0)
        };
        let mut items = vec![
            item(0, 2, 0),
            item(1, 1, 1),
            item(2, 2, 1),
            item(3, 1, 0),
            item(4, 1, 1),
            item(5, 2, 0),
        ];
        sort_for_rendering(&mut items, &view, |_| false);
        let order: Vec<usize> = items.iter().map(|i| i.node).collect();
        assert_eq!(order, [3, 1, 4, 0, 5, 2]);
    }

    #[test]
    fn ordered_bits_follow_total_cmp() {
        let values = [-f32::INFINITY, -5.0, -0.5, -0.0, 0.0, 0.25, 3.0, 1e30, f32::INFINITY];
        for pair in values.windows(2) {
            assert!(ordered_bits(pair[0]) < ordered_bits(pair[1]), "{pair:?}");
        }
    }

    #[test]
    fn transparent_items_go_from_far_to_near() {
        // A camera at the origin looking along +Y, Z up: farther means larger Y.
        let view = Mat4::look_at_rh(
            crate::math::Point3::new(0.0, 0.0, 0.0),
            crate::math::Point3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
        );
        let mut items = vec![
            item_at(0, 0, true, 2.0),
            item_at(1, 0, true, 9.0),
            item_at(2, 5, false, 1.0),
            item_at(3, 0, true, 5.0),
            item_at(4, 3, true, -3.0), // behind the camera: nearest
        ];
        sort_for_rendering(&mut items, &view, |_| false);
        let order: Vec<usize> = items.iter().map(|i| i.node).collect();
        assert_eq!(order, [2, 1, 3, 0, 4]);
    }

    #[test]
    fn nodes_know_which_ancestor_they_inherit_from() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let child = scene.create_node(None, root).unwrap();
        let tinted = scene.create_node(None, child).unwrap();
        let below_tinted = scene.create_node(None, tinted).unwrap();
        let other_root = scene.create_root_node(None);
        let plain = scene.create_node(None, other_root).unwrap();
        scene.get_node_mut(root).unwrap().uniforms_mut().set("sun", 1.0f32);
        scene.get_node_mut(tinted).unwrap().uniforms_mut().set("tint", 2.0f32);
        scene.update_nodes();

        let from = |scene: &Scene, n: usize| scene.get_node(n).unwrap().inherited_from();
        assert_eq!(from(&scene, root), None);
        assert_eq!(from(&scene, child), Some(root));
        assert_eq!(from(&scene, tinted), Some(root));
        assert_eq!(from(&scene, below_tinted), Some(tinted));
        assert_eq!(from(&scene, other_root), None);
        assert_eq!(from(&scene, plain), None);

        // Updating one subtree gives the same.
        scene.get_node_mut(tinted).unwrap().uniforms_mut().clear();
        scene.update_node(tinted).unwrap();
        assert_eq!(from(&scene, below_tinted), Some(root));
    }

    #[test]
    fn hidden_node_hides_its_subtree() {
        let mut scene = Scene::new();
        let root = scene.create_root_node(None);
        let hidden = scene.create_node(None, root).unwrap();
        let below_hidden = scene.create_node(None, hidden).unwrap();
        let shown = scene.create_node(None, root).unwrap();
        let mesh = scene.add_mesh(test_mesh(3, 3));
        let (_, material) = test_material(&mut scene);
        for node in [hidden, below_hidden, shown] {
            scene.node_set_mesh(node, mesh).unwrap();
            scene.node_set_material(node, material).unwrap();
        }
        scene.get_node_mut(hidden).unwrap().set_visible(false);
        scene.build_missing_mesh_buffers().unwrap();
        scene.update_nodes();

        let nodes: Vec<usize> = scene.draw_items(None).iter().map(|i| i.node).collect();
        assert_eq!(nodes, [shown]);
    }

    mod animations {
        use std::ops::ControlFlow;
        use std::sync::{Arc, Mutex};

        use super::*;
        use crate::animation::{PerpetualAnimation, SlideAnimation};

        /// A slide moving `node` along X from 0 to `distance`.
        fn move_x(node: usize, duration: f32, distance: f32) -> SlideAnimation<Scene> {
            SlideAnimation::new(duration, move |scene: &mut Scene, p| {
                if let Some(n) = scene.get_node_mut(node) {
                    n.set_transform(Mat4::from_translation(Vec3::new(distance * p, 0.0, 0.0)));
                }
            })
            .target(node)
        }

        fn x_of(scene: &Scene, node: usize) -> f32 {
            scene.get_node(node).unwrap().get_transform().w.x
        }

        type Log = Arc<Mutex<Vec<String>>>;

        /// Events recorded by callbacks, shared with the test.
        fn log() -> Log {
            Arc::new(Mutex::new(Vec::new()))
        }

        fn events(log: &Log) -> Vec<String> {
            std::mem::take(&mut *log.lock().unwrap())
        }

        #[test]
        fn slide_moves_a_node_and_finishes() {
            let mut scene = Scene::new();
            let root = scene.create_root_node(None);
            let node = scene.create_node(None, root).unwrap();
            let a = scene.add_animation(Some("move".into()), move_x(node, 2.0, 4.0));
            assert_eq!(scene.find_animation("move"), Some(a));
            assert_eq!(scene.animation_count(), 1);

            scene.update_animations(1.0);
            assert_eq!(x_of(&scene, node), 2.0);
            assert!(scene.is_animation_running(a));
            scene.update_animations(1.0);
            assert_eq!(x_of(&scene, node), 4.0);
            assert!(!scene.is_animation_running(a));
            assert_eq!(scene.find_animation("move"), None);
            assert_eq!(scene.animation_count(), 0);
        }

        #[test]
        fn advance_animations_to_uses_time_differences() {
            let mut scene = Scene::new();
            let root = scene.create_root_node(None);
            let node = scene.create_node(None, root).unwrap();
            scene.add_animation(None, move_x(node, 4.0, 4.0));
            scene.advance_animations_to(100.0);
            assert_eq!(x_of(&scene, node), 0.0);
            scene.advance_animations_to(101.0);
            assert_eq!(x_of(&scene, node), 1.0);
            // Same time again (the app first, then the engine): no change.
            scene.advance_animations_to(101.0);
            assert_eq!(x_of(&scene, node), 1.0);
            scene.advance_animations_to(103.0);
            assert_eq!(x_of(&scene, node), 3.0);
        }

        #[test]
        fn callbacks_can_add_animations_which_start_in_the_next_update() {
            let mut scene = Scene::new();
            let root = scene.create_root_node(None);
            let node = scene.create_node(None, root).unwrap();
            // Out to 2 in one second, then back from 2 to 0 in one second.
            scene.add_animation(
                None,
                move_x(node, 1.0, 2.0).on_finish(move |scene: &mut Scene| {
                    scene.add_animation(
                        Some("back".into()),
                        SlideAnimation::new(1.0, move |scene: &mut Scene, p| {
                            let x = 2.0 * (1.0 - p);
                            scene
                                .get_node_mut(node)
                                .unwrap()
                                .set_transform(Mat4::from_translation(Vec3::new(x, 0.0, 0.0)));
                        }),
                    );
                }),
            );
            scene.update_animations(1.0);
            assert_eq!(x_of(&scene, node), 2.0);
            let back = scene.find_animation("back").unwrap();
            assert!(scene.is_animation_running(back));
            scene.update_animations(0.5);
            assert_eq!(x_of(&scene, node), 1.0);
            scene.update_animations(0.5);
            assert_eq!(x_of(&scene, node), 0.0);
            assert_eq!(scene.animation_count(), 0);
        }

        #[test]
        fn callbacks_can_cancel_and_finish_other_animations() {
            let mut scene = Scene::new();
            let root = scene.create_root_node(None);
            let a = scene.create_node(None, root).unwrap();
            let b = scene.create_node(None, root).unwrap();
            let c = scene.create_node(None, root).unwrap();
            let slide_b = scene.add_animation(None, move_x(b, 10.0, 10.0));
            let slide_c = scene.add_animation(None, move_x(c, 10.0, 10.0));
            scene.add_animation(
                None,
                move_x(a, 1.0, 1.0).on_finish(move |scene: &mut Scene| {
                    scene.cancel_animation(slide_b);
                    scene.finish_animation(slide_c);
                }),
            );
            scene.update_animations(1.0);
            assert_eq!(scene.animation_count(), 0);
            // b was moved once (it was added before a, so it ran first), then cancelled; c was
            // moved to its end.
            assert_eq!(x_of(&scene, b), 1.0);
            assert_eq!(x_of(&scene, c), 10.0);
            scene.update_animations(1.0);
            assert_eq!(x_of(&scene, b), 1.0);
        }

        #[test]
        fn an_animation_can_cancel_itself() {
            let mut scene = Scene::new();
            let log = log();
            let seen = log.clone();
            scene.add_animation(
                Some("self".into()),
                PerpetualAnimation::new(move |scene: &mut Scene, _, _| {
                    seen.lock().unwrap().push("step".into());
                    let me = scene.find_animation("self").unwrap();
                    scene.cancel_animation(me);
                    ControlFlow::Continue(())
                }),
            );
            scene.update_animations(1.0);
            scene.update_animations(1.0);
            assert_eq!(events(&log), ["step"]);
            assert_eq!(scene.animation_count(), 0);
        }

        #[test]
        fn a_handle_reused_during_an_update_keeps_the_new_animation() {
            let mut scene = Scene::new();
            let log = log();
            let seen = log.clone();
            // Cancels itself and adds a new animation, which gets its handle.
            scene.add_animation(
                Some("old".into()),
                PerpetualAnimation::new(move |scene: &mut Scene, _, _| {
                    let me = scene.find_animation("old").unwrap();
                    scene.cancel_animation(me);
                    let seen = seen.clone();
                    let new = scene.add_animation(
                        None,
                        PerpetualAnimation::new(move |_: &mut Scene, _, elapsed| {
                            seen.lock().unwrap().push(format!("new {elapsed}"));
                            ControlFlow::Continue(())
                        }),
                    );
                    assert_eq!(new, me);
                    ControlFlow::Continue(())
                }),
            );
            scene.update_animations(1.0);
            // The new animation didn't run in the update that added it ...
            assert!(events(&log).is_empty());
            assert_eq!(scene.animation_count(), 1);
            // ... and wasn't replaced by the old one when that one was put back.
            scene.update_animations(1.0);
            assert_eq!(events(&log), ["new 1"]);
        }

        #[test]
        fn finishing_an_animation_runs_its_end() {
            let mut scene = Scene::new();
            let root = scene.create_root_node(None);
            let node = scene.create_node(None, root).unwrap();
            let log = log();
            let seen = log.clone();
            let a = scene.add_animation(
                None,
                move_x(node, 10.0, 5.0)
                    .on_finish(move |_: &mut Scene| seen.lock().unwrap().push("done".into())),
            );
            scene.update_animations(1.0);
            scene.finish_animation(a);
            assert_eq!(x_of(&scene, node), 5.0);
            assert_eq!(events(&log), ["done"]);
            assert!(!scene.is_animation_running(a));
            scene.finish_animation(a);
            assert!(events(&log).is_empty());
        }

        #[test]
        fn set_elapsed_and_cancel_all() {
            let mut scene = Scene::new();
            let root = scene.create_root_node(None);
            let node = scene.create_node(None, root).unwrap();
            let a = scene.add_animation(None, move_x(node, 4.0, 4.0));
            scene.set_animation_elapsed(a, 3.0);
            scene.update_animations(0.0);
            assert_eq!(x_of(&scene, node), 3.0);
            scene.add_animation(None, move_x(node, 4.0, 4.0));
            scene.cancel_all_animations();
            assert_eq!(scene.animation_count(), 0);
        }

        #[test]
        fn removing_a_target_node_cancels_its_animations() {
            let mut scene = Scene::new();
            let root = scene.create_root_node(None);
            let parent = scene.create_node(None, root).unwrap();
            let child = scene.create_node(None, parent).unwrap();
            let other = scene.create_node(None, root).unwrap();
            let log = log();
            let seen = log.clone();
            let on_child = scene.add_animation(
                None,
                move_x(child, 1.0, 1.0)
                    .on_finish(move |_: &mut Scene| seen.lock().unwrap().push("done".into())),
            );
            let on_other = scene.add_animation(None, move_x(other, 1.0, 1.0));
            scene.remove_node(parent).unwrap();
            assert!(!scene.is_animation_running(on_child));
            assert!(scene.is_animation_running(on_other));
            scene.update_animations(1.0);
            assert!(events(&log).is_empty());
            assert_eq!(x_of(&scene, other), 1.0);
        }

        #[test]
        fn an_animation_can_remove_its_own_target() {
            let mut scene = Scene::new();
            let root = scene.create_root_node(None);
            let node = scene.create_node(None, root).unwrap();
            let a = scene.add_animation(
                None,
                move_x(node, 1.0, 1.0).on_finish(move |scene: &mut Scene| {
                    scene.remove_node(node).unwrap();
                }),
            );
            scene.update_animations(0.5);
            scene.update_animations(0.5);
            assert!(scene.get_node(node).is_none());
            assert!(!scene.is_animation_running(a));
            assert_eq!(scene.animation_count(), 0);
        }

        #[test]
        fn scenes_with_animations_can_go_to_other_threads() {
            fn assert_send_sync<T: Send + Sync>() {}
            assert_send_sync::<Scene>();
            assert_send_sync::<Animator<Scene>>();

            let mut scene = Scene::new();
            let root = scene.create_root_node(None);
            let node = scene.create_node(None, root).unwrap();
            scene.add_animation(None, move_x(node, 2.0, 2.0));
            let scene = std::thread::spawn(move || {
                let mut scene = scene;
                scene.update_animations(1.0);
                scene
            })
            .join()
            .unwrap();
            assert_eq!(x_of(&scene, node), 1.0);
            assert_eq!(scene.animation_count(), 1);
        }
    }
}
