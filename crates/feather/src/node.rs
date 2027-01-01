use cgmath::SquareMatrix;

use super::clip::ClipRect;
use super::math::Mat4;
use super::object::Object;
use super::uniforms::{next_change, Uniforms};

/// Walking the nodes takes longer when a node doesn't fill whole cache lines (64 bytes): 16 bytes
/// more than 7 of them cost 10 % of `Scene::draw_items`. So what few nodes have is in a `Box`.
pub struct Node {
    name: Option<Box<str>>,
    handle: usize,
    parent: Option<usize>,
    /// In the order they were added.
    children: Vec<usize>,
    /// Transform relative to the parent node.
    transform: Mat4,
    /// Transform relative to the scene (parent's global transform × `transform`).
    /// Computed by `Scene::update_nodes`.
    global_transform: Option<Mat4>,
    transparent: bool,
    casts_shadow: bool,
    culled: bool,
    pickable: bool,
    visible: bool,
    sky: bool,
    clip: Option<Box<ClipRect>>,
    mesh: Option<usize>,
    material: Option<usize>,
    /// Uniforms set on this node.
    uniforms: Uniforms,
    /// Changes (`next_change`) whenever `uniforms` may have: `uniforms_mut` was called.
    uniforms_change: u64,
    /// Uniforms inherited from ancestor nodes (their own uniforms, not their materials').
    /// Computed by `Scene::update_nodes`.
    inherited_uniforms: Uniforms,
    /// The nearest ancestor with uniforms of its own, whose `uniforms_for_children` are this
    /// node's `inherited_uniforms`: nodes with the same one inherit the same values. `None`
    /// when no ancestor has uniforms. Computed by `Scene::update_nodes`.
    inherited_from: Option<usize>,
    /// Final uniforms of this node: material, then `inherited_uniforms`, then `uniforms`,
    /// each overriding the previous. Computed by `Scene::update_nodes`.
    dynamic_uniforms: Uniforms,
    /// What the lists above were computed from; `None` before the first time. When it is
    /// what they would be computed from now, `Scene::update_nodes` leaves them alone.
    computed_from: Option<UniformSources>,
    /// What children inherit, when this node has uniforms of its own (`children_from_own`):
    /// `inherited_uniforms` overridden by `uniforms`. Otherwise children inherit
    /// `inherited_uniforms`, and this is empty.
    children_uniforms: Uniforms,
    children_from_own: bool,
    /// The ancestor children inherit from: this node if it has uniforms, else `inherited_from`.
    children_source: Option<usize>,
    /// Changes (`next_change`) whenever what children inherit changes, values or source.
    children_change: u64,
}

/// What a node's uniform lists are computed from, as change numbers (`next_change`): its own
/// uniforms, its material's (with the material's handle) and what its parent passes down (with
/// the parent's handle).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct UniformSources {
    pub own: u64,
    pub material: Option<(usize, u64)>,
    pub parent: Option<(usize, u64)>,
}

impl Object for Node {
    fn get_name(&self) -> Option<String> {
        self.name.as_deref().map(str::to_string)
    }

    fn set_handle(&mut self, handle: usize) {
        self.handle = handle;
    }

    fn get_handle(&self) -> usize {
        self.handle
    }
}

impl Node {
    fn internal_new(name: Option<String>, parent: Option<usize>, transparent: bool) -> Self {
        Self {
            name: name.map(String::into_boxed_str),
            handle: usize::MAX,
            parent: parent,
            children: Vec::new(),
            transform: Mat4::identity(),
            global_transform: None,
            transparent,
            casts_shadow: false,
            culled: true,
            pickable: true,
            visible: true,
            sky: false,
            clip: None,
            mesh: None,
            material: None,
            uniforms: Uniforms::new(),
            uniforms_change: next_change(),
            inherited_uniforms: Uniforms::new(),
            inherited_from: None,
            dynamic_uniforms: Uniforms::new(),
            computed_from: None,
            children_uniforms: Uniforms::new(),
            children_from_own: false,
            children_source: None,
            children_change: next_change(),
        }
    }

    pub fn new_root(name: Option<String>) -> Self {
        Self::internal_new(name, None, false)
    }

    pub fn new_with_transparency(name: Option<String>, parent: usize, transparent: bool) -> Self {
        Self::internal_new(name, Some(parent), transparent)
    }

    pub fn new(name: Option<String>, parent: usize) -> Self {
        Self::internal_new(name, Some(parent), false)
    }

    pub fn is_root(&self) -> bool {
        self.parent.is_none()
    }

    /// Adds `child` after the existing children. Use `Scene::create_node`, which also sets the
    /// child's parent.
    pub(crate) fn add_child(&mut self, child: usize) {
        debug_assert!(!self.children.contains(&child), "node {child} added twice");
        self.children.push(child);
    }

    /// Removes `child`, keeping the order of the others.
    pub(crate) fn remove_child(&mut self, child: usize) {
        if let Some(index) = self.children.iter().position(|&c| c == child) {
            self.children.remove(index);
        }
    }

    /// The children, in the order they were added.
    pub fn get_children(&self) -> &[usize] {
        &self.children
    }

    pub(crate) fn set_parent(&mut self, parent: Option<usize>) {
        self.parent = parent;
    }

    pub fn get_parent(&self) -> Option<usize> {
        self.parent
    }

    /// Sets the transform relative to the parent node.
    pub fn set_transform(&mut self, transform: Mat4) {
        self.transform = transform;
    }

    pub fn get_transform(&self) -> Mat4 {
        self.transform
    }

    /// Transform relative to the scene. `None` until `Scene::update_nodes` has run.
    pub fn get_global_transform(&self) -> Option<Mat4> {
        self.global_transform
    }

    /// Sets whether the node and its descendants are drawn.
    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Sets whether the node is drawn as transparent: blended over what is behind it, using
    /// the alpha its shader outputs. Transparent nodes are drawn after all opaque ones, from
    /// the farthest to the nearest, and don't hide what is drawn after them. Applies to this
    /// node only, not to its children.
    pub fn set_transparent(&mut self, transparent: bool) {
        self.transparent = transparent;
    }

    pub fn is_transparent(&self) -> bool {
        self.transparent
    }

    /// Sets whether the node's mesh casts a shadow when its scene has a shadow light (see
    /// `shadow`). Applies to this node only, not to its children.
    pub fn set_casts_shadow(&mut self, casts_shadow: bool) {
        self.casts_shadow = casts_shadow;
    }

    pub fn casts_shadow(&self) -> bool {
        self.casts_shadow
    }

    /// Sets whether the node may be left out of a frame when its mesh is outside the camera's
    /// view (or, for a shadow caster, the shadow light's view): frustum culling, on by default
    /// (see `bounds`). Turn it off for a node whose vertex shader moves vertices beyond the
    /// mesh (waving, billboards), so the mesh's bounds don't hold what is drawn. Applies to this
    /// node only, not to its children.
    pub fn set_culled(&mut self, culled: bool) {
        self.culled = culled;
    }

    pub fn is_culled(&self) -> bool {
        self.culled
    }

    /// Draws the node and all its descendants only inside `clip`, a rectangle in the node's own X
    /// and Y (`None`, the default: wherever they are). Inside another clip, only in what both
    /// have in common. To scroll, clip a node that stays and move a child of it. See `clip`.
    pub fn set_clip(&mut self, clip: Option<ClipRect>) {
        self.clip = clip.map(Box::new);
    }

    /// The node's own clip; those of its ancestors cut it too.
    pub fn get_clip(&self) -> Option<ClipRect> {
        self.clip.as_deref().copied()
    }

    /// Sets whether rays can hit the node's mesh (`Scene::pick`, `Scene::raycast`; on by
    /// default). Turn it off for what isn't meant to be clicked and is in the way: a sky, an
    /// effect, a marker. Applies to this node only, not to its children.
    pub fn set_pickable(&mut self, pickable: bool) {
        self.pickable = pickable;
    }

    pub fn is_pickable(&self) -> bool {
        self.pickable
    }

    /// Sets whether the node is a sky (see `sky`): its mesh is drawn infinitely far away, around
    /// whoever looks at the scene, behind the opaque nodes. The node's global transform is then
    /// relative to the eye. Applies to this node only, not to its children.
    pub fn set_sky(&mut self, sky: bool) {
        self.sky = sky;
    }

    pub fn is_sky(&self) -> bool {
        self.sky
    }

    pub fn set_mesh(&mut self, mesh: usize) {
        self.mesh = Some(mesh);
    }

    pub fn get_mesh(&self) -> Option<usize> {
        self.mesh
    }

    pub fn remove_mesh(&mut self) {
        self.mesh = None;
    }

    /// Sets the handle of the node's material (in `Scene::materials`).
    pub fn set_material(&mut self, material: usize) {
        self.material = Some(material);
    }

    pub fn get_material(&self) -> Option<usize> {
        self.material
    }

    pub fn remove_material(&mut self) {
        self.material = None;
    }

    pub fn uniforms(&self) -> &Uniforms {
        &self.uniforms
    }

    /// The node's own uniforms, to change. The node and its descendants get the new values at
    /// the next `Scene::update_nodes`; only nodes whose uniforms may have changed are
    /// recomputed, so a value changed often is cheapest on the nodes that use it (or on their
    /// nearest common ancestor) rather than on a node far above them.
    pub fn uniforms_mut(&mut self) -> &mut Uniforms {
        self.uniforms_change = next_change();
        &mut self.uniforms
    }

    /// Final uniforms of this node: its material's uniforms, overridden by uniforms inherited
    /// from ancestor nodes, overridden by the node's own uniforms.
    /// Valid after `Scene::update_nodes`.
    pub fn dynamic_uniforms(&self) -> &Uniforms {
        &self.dynamic_uniforms
    }

    /// Uniforms inherited from ancestor nodes. Materials of ancestors are not included.
    /// Valid after `Scene::update_nodes`.
    pub fn inherited_uniforms(&self) -> &Uniforms {
        &self.inherited_uniforms
    }

    /// The nearest ancestor with uniforms of its own (`None`: none has any): nodes with the
    /// same one have the same `inherited_uniforms`. Valid after `Scene::update_nodes`.
    pub fn inherited_from(&self) -> Option<usize> {
        self.inherited_from
    }

    /// What this node's children inherit from (`inherited_from`): this node if it has uniforms
    /// of its own, else what it inherits from. Valid after `Scene::update_nodes`.
    pub(crate) fn source_for_children(&self) -> Option<usize> {
        self.children_source
    }

    /// Changes whenever the node's own uniforms may have (see `uniforms::next_change`).
    pub(crate) fn uniforms_change(&self) -> u64 {
        self.uniforms_change
    }

    /// Changes whenever what children inherit (`uniforms_for_children`, `source_for_children`)
    /// changed at the last recompute.
    pub(crate) fn children_change(&self) -> u64 {
        self.children_change
    }

    pub(crate) fn computed_from(&self) -> Option<UniformSources> {
        self.computed_from
    }

    pub(crate) fn set_computed_from(&mut self, sources: UniformSources) {
        self.computed_from = Some(sources);
    }

    /// Recomputes `inherited_uniforms`, `dynamic_uniforms` and what children inherit; when the
    /// latter changed (values or source), `children_change` changes too.
    ///
    /// `inherited` comes from the parent (`uniforms_for_children` of the parent), `material`
    /// is the uniforms of this node's material, if it has one. Later layers override earlier
    /// ones with the same name: material, then inherited, then own.
    pub(crate) fn update_dynamic_uniforms(
        &mut self,
        inherited: &Uniforms,
        inherited_from: Option<usize>,
        material: Option<&Uniforms>,
    ) {
        // What children inherit, compared with what they inherited until now (before
        // `inherited_uniforms` is replaced, as it may be that).
        let source = if self.uniforms.is_empty() {
            inherited_from
        } else {
            Some(self.handle)
        };
        let changed = if self.uniforms.is_empty() {
            let changed = self.uniforms_for_children() != inherited;
            if self.children_from_own {
                self.children_uniforms = Uniforms::new();
                self.children_from_own = false;
            }
            changed
        } else {
            let mut list = inherited.clone();
            for uniform in &self.uniforms {
                list.set(uniform.name, uniform.value);
            }
            let changed = *self.uniforms_for_children() != list;
            self.children_uniforms = list;
            self.children_from_own = true;
            changed
        };
        if changed || source != self.children_source {
            self.children_source = source;
            self.children_change = next_change();
        }

        self.inherited_from = inherited_from;
        // Refilled in place: unchanged lists allocate nothing.
        self.inherited_uniforms.clone_from_uniforms(inherited);
        match material {
            Some(material) => self.dynamic_uniforms.clone_from_uniforms(material),
            None => self.dynamic_uniforms.clear(),
        }
        for uniform in inherited.iter().chain(self.uniforms.iter()) {
            self.dynamic_uniforms.set(uniform.name, uniform.value);
        }
    }

    /// Recomputes the global transform from the parent's global transform (`None` for a root).
    pub(crate) fn update_global_transform(&mut self, parent: Option<&Mat4>) {
        self.global_transform = Some(match parent {
            Some(parent) => parent * self.transform,
            None => self.transform,
        });
    }

    /// Uniforms this node passes to its children: inherited ones overridden by its own.
    /// The node's material is not passed down; it applies to this node only. Valid after
    /// `Scene::update_nodes`.
    pub(crate) fn uniforms_for_children(&self) -> &Uniforms {
        if self.children_from_own {
            &self.children_uniforms
        } else {
            &self.inherited_uniforms
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_root_has_no_parent() {
        let node = Node::new_root(Some("root".to_string()));
        assert!(node.is_root());
        assert_eq!(node.get_parent(), None);
        assert_eq!(node.get_name(), Some("root".to_string()));
    }

    #[test]
    fn new_has_parent() {
        let node = Node::new(None, 3);
        assert!(!node.is_root());
        assert_eq!(node.get_parent(), Some(3));
        assert_eq!(node.get_name(), None);
        assert!(!node.transparent);
    }

    #[test]
    fn new_with_transparency() {
        let transparent = Node::new_with_transparency(None, 1, true);
        assert_eq!(transparent.get_parent(), Some(1));
        assert!(transparent.transparent);

        let opaque = Node::new_with_transparency(None, 1, false);
        assert!(!opaque.transparent);
    }

    #[test]
    fn new_node_defaults() {
        let node = Node::new_root(None);
        assert_eq!(node.get_handle(), usize::MAX);
        assert!(node.get_children().is_empty());
        assert_eq!(node.get_mesh(), None);
        assert_eq!(node.get_material(), None);
        assert_eq!(node.transform, Mat4::identity());
        assert_eq!(node.global_transform, None);
        assert!(node.visible);
        assert!(!node.transparent);
    }

    #[test]
    fn set_handle() {
        let mut node = Node::new_root(None);
        node.set_handle(5);
        assert_eq!(node.get_handle(), 5);
    }

    #[test]
    fn add_and_remove_children() {
        let mut node = Node::new_root(None);
        node.add_child(3);
        node.add_child(1);
        node.add_child(2);
        assert_eq!(node.get_children(), [3, 1, 2]); // the order they were added

        node.remove_child(1);
        assert_eq!(node.get_children(), [3, 2]); // the others keep their order
    }

    #[test]
    fn remove_missing_child_is_noop() {
        let mut node = Node::new_root(None);
        node.add_child(1);
        node.remove_child(2);
        assert_eq!(node.get_children().len(), 1);
    }

    #[test]
    fn set_parent_changes_root_status() {
        let mut node = Node::new_root(None);
        node.set_parent(Some(4));
        assert!(!node.is_root());
        assert_eq!(node.get_parent(), Some(4));

        node.set_parent(None);
        assert!(node.is_root());
        assert_eq!(node.get_parent(), None);
    }

    #[test]
    fn new_node_has_no_uniforms() {
        let node = Node::new_root(None);
        assert!(node.uniforms().is_empty());
    }

    #[test]
    fn node_keeps_its_own_uniforms() {
        let mut a = Node::new_root(None);
        let b = Node::new_root(None);
        a.uniforms_mut().set("tint", 0.5f32);

        assert_eq!(
            a.uniforms().get("tint"),
            Some(&crate::uniform::UniformValue::Float(0.5))
        );
        assert!(b.uniforms().is_empty());
    }

    #[test]
    fn dynamic_uniforms_merge_inherited_and_own() {
        use crate::uniform::UniformValue;

        let mut inherited = Uniforms::new();
        inherited.set("a", 1u32).set("b", 2u32);

        let mut node = Node::new_root(None);
        node.uniforms_mut().set("b", 20u32).set("c", 30u32);
        node.update_dynamic_uniforms(&inherited, None, None);

        let dynamic = node.dynamic_uniforms();
        assert_eq!(dynamic.get("a"), Some(&UniformValue::UInt(1)));
        assert_eq!(dynamic.get("b"), Some(&UniformValue::UInt(20))); // own wins
        assert_eq!(dynamic.get("c"), Some(&UniformValue::UInt(30)));
        // Inherited first (overrides keep their place), then new own ones.
        let names: Vec<_> = dynamic.iter().map(|u| u.name.as_str()).collect();
        assert_eq!(names, ["a", "b", "c"]);
        // Own uniforms are unchanged.
        assert_eq!(node.uniforms().len(), 2);
    }

    #[test]
    fn dynamic_uniforms_are_replaced_on_update() {
        let mut first = Uniforms::new();
        first.set("old", 1u32);

        let mut node = Node::new_root(None);
        node.update_dynamic_uniforms(&first, None, None);
        node.update_dynamic_uniforms(&Uniforms::new(), None, None);

        assert!(node.dynamic_uniforms().is_empty());
        assert!(node.inherited_uniforms().is_empty());
    }

    #[test]
    fn dynamic_uniforms_layer_material_inherited_and_own() {
        use crate::uniform::UniformValue;

        let mut material = Uniforms::new();
        material.set("m", 1u32).set("x", 1u32).set("y", 1u32);
        let mut inherited = Uniforms::new();
        inherited.set("x", 2u32).set("y", 2u32);

        let mut node = Node::new_root(None);
        node.uniforms_mut().set("y", 3u32);
        node.update_dynamic_uniforms(&inherited, None, Some(&material));

        let dynamic = node.dynamic_uniforms();
        assert_eq!(dynamic.get("m"), Some(&UniformValue::UInt(1))); // material only
        assert_eq!(dynamic.get("x"), Some(&UniformValue::UInt(2))); // inherited beats material
        assert_eq!(dynamic.get("y"), Some(&UniformValue::UInt(3))); // own beats both
        assert_eq!(node.inherited_uniforms(), &inherited);
    }

    #[test]
    fn uniforms_for_children_exclude_material() {
        use crate::uniform::UniformValue;

        let mut material = Uniforms::new();
        material.set("m", 1u32);
        let mut inherited = Uniforms::new();
        inherited.set("a", 1u32).set("b", 1u32);

        let mut node = Node::new_root(None);
        node.uniforms_mut().set("b", 2u32);
        node.update_dynamic_uniforms(&inherited, None, Some(&material));

        let for_children = node.uniforms_for_children();
        assert_eq!(for_children.get("m"), None);
        assert_eq!(for_children.get("a"), Some(&UniformValue::UInt(1)));
        assert_eq!(for_children.get("b"), Some(&UniformValue::UInt(2)));
    }

    #[test]
    fn set_replace_and_remove_material() {
        let mut node = Node::new_root(None);
        node.set_material(2);
        assert_eq!(node.get_material(), Some(2));

        node.set_material(5);
        assert_eq!(node.get_material(), Some(5));

        node.remove_material();
        assert_eq!(node.get_material(), None);
    }

    #[test]
    fn set_transform() {
        use cgmath::{vec3, Matrix4};

        let mut node = Node::new_root(None);
        let t = Matrix4::from_translation(vec3(1.0, 2.0, 3.0));
        node.set_transform(t);
        assert_eq!(node.get_transform(), t);
        assert_eq!(node.get_global_transform(), None);
    }

    #[test]
    fn global_transform_of_root_is_its_transform() {
        use cgmath::{vec3, Matrix4};

        let mut node = Node::new_root(None);
        let t = Matrix4::from_translation(vec3(1.0, 0.0, 0.0));
        node.set_transform(t);
        node.update_global_transform(None);
        assert_eq!(node.get_global_transform(), Some(t));
    }

    #[test]
    fn global_transform_applies_parent_first() {
        use cgmath::{vec3, vec4, Deg, Matrix4};

        // Parent moves by +X; child rotates 90° around Z. A point at +X in the child ends up
        // at (1, 1): rotated by the child, then moved by the parent.
        let parent = Matrix4::from_translation(vec3(1.0, 0.0, 0.0));
        let mut node = Node::new(None, 0);
        node.set_transform(Matrix4::from_angle_z(Deg(90.0)));
        node.update_global_transform(Some(&parent));

        let p = node.get_global_transform().unwrap() * vec4(1.0, 0.0, 0.0, 1.0);
        assert!(
            (p.x - 1.0).abs() < 1e-6 && (p.y - 1.0).abs() < 1e-6,
            "{p:?}"
        );
    }

    #[test]
    fn visibility() {
        let mut node = Node::new_root(None);
        assert!(node.is_visible());
        node.set_visible(false);
        assert!(!node.is_visible());
    }

    #[test]
    fn set_replace_and_remove_mesh() {
        let mut node = Node::new_root(None);
        node.set_mesh(2);
        assert_eq!(node.get_mesh(), Some(2));

        node.set_mesh(5);
        assert_eq!(node.get_mesh(), Some(5));

        node.remove_mesh();
        assert_eq!(node.get_mesh(), None);
    }
}
