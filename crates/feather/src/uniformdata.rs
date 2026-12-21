//! Turning uniform values into what a shader reads: bytes for uniform blocks (one aligned
//! slice per block in a per-frame buffer) and push constants, and an atlas for each sampler.

use super::fasthash::FastMap;
use super::material::MAX_MATERIAL_TEXTURES;
use super::math::Mat4;
use super::shader::ShaderUniformIds;
use super::shaderlayout::{ShaderLayout, UniformMember, UniformType};
use super::texture::Texture;
use super::uniform::UniformValue;
use super::uniformname::{NameSet, UniformKey, UniformName};
use super::uniforms::Uniforms;

/// The values available to one draw. `engine` values (the matrices and the texture rectangle
/// under the shader's names, see `engine_uniforms`) take precedence over the node's dynamic
/// uniforms.
pub struct UniformValues<'a> {
    pub engine: &'a [(UniformName, UniformValue)],
    pub node: &'a Uniforms,
}

impl UniformValues<'_> {
    pub fn get(&self, name: impl UniformKey) -> Option<&UniformValue> {
        let name = name.uniform_name()?;
        self.engine
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v)
            .or_else(|| self.node.get(name))
    }
}

/// Something wrong with the uniforms of a draw. The draw still happens; the affected uniform
/// keeps zero bytes. Names are ids (`UniformName`), so an issue is copied, compared and hashed
/// as integers: draws find them every frame, and only new ones are turned into text (logged).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UniformIssue {
    /// The shader uses a uniform that has no value.
    Missing(UniformName),
    /// The value doesn't match the uniform's type in the shader.
    WrongType {
        name: UniformName,
        expected: UniformType,
        found: &'static str,
    },
    /// A value is set for a uniform the shader doesn't have.
    Unused(UniformName),
    /// The shader has a texture sampler for this slot, but the material's slot is empty.
    NoTexture(usize),
    /// The material's texture in this slot belongs to an atlas that isn't in the scene.
    UnknownAtlas { slot: usize, atlas: usize },
}

impl std::fmt::Display for UniformIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UniformIssue::Missing(name) => write!(f, "uniform `{name}` has no value"),
            UniformIssue::WrongType {
                name,
                expected,
                found,
            } => write!(
                f,
                "uniform `{name}` is {expected:?} in the shader, but the value is {found}"
            ),
            UniformIssue::Unused(name) => write!(f, "uniform `{name}` is not used by the shader"),
            UniformIssue::NoTexture(slot) => {
                write!(
                    f,
                    "the shader samples texture slot {slot}, but the material has no texture there"
                )
            }
            UniformIssue::UnknownAtlas { slot, atlas } => {
                write!(
                    f,
                    "the material's texture in slot {slot} uses atlas {atlas}, which doesn't exist"
                )
            }
        }
    }
}

/// Writes the value of each member into `block` (the bytes of one block, zeroed by the caller).
pub fn fill_members(
    block: &mut [u8],
    members: &[UniformMember],
    values: &UniformValues,
    issues: &mut Vec<UniformIssue>,
) {
    for member in members {
        match values.get(member.name) {
            None => issues.push(UniformIssue::Missing(member.name)),
            Some(value) if !member.ty.accepts(value) => issues.push(UniformIssue::WrongType {
                name: member.name,
                expected: member.ty,
                found: value.glsl_type(),
            }),
            Some(value) => {
                let written = value.write_bytes(block, member.offset as usize, stride(member));
                debug_assert!(written, "uniform `{}` doesn't fit its block", member.name);
            }
        }
    }
}

fn stride(member: &UniformMember) -> usize {
    member.matrix_stride.unwrap_or(0) as usize
}

/// Bytes of all uniform blocks and instance data drawn in one frame. Each block starts at a
/// multiple of `alignment` (the larger of the device's uniform and storage buffer offset
/// alignments), so it can be bound with a dynamic offset.
pub struct UniformArena {
    data: Vec<u8>,
    alignment: usize,
    /// The size the buffer needs: instance data's descriptors cover more than the data itself
    /// (`InstanceBlock::range`), and must stay within the buffer.
    required: usize,
}

impl UniformArena {
    pub fn new(alignment: usize) -> Self {
        Self {
            data: Vec::new(),
            alignment: alignment.max(1),
            required: 0,
        }
    }

    /// Reserves `size` zeroed bytes for instance data whose descriptor covers `range` bytes,
    /// and returns their offset.
    pub fn alloc_instances(&mut self, size: usize, range: usize) -> usize {
        let offset = self.alloc(size);
        self.required = self.required.max(offset + range);
        offset
    }

    /// Bytes the frame's buffer must hold: the data, and the whole range of every instance
    /// descriptor.
    pub fn required_size(&self) -> usize {
        self.data.len().max(self.required)
    }

    /// Reserves `size` zeroed bytes and returns their offset.
    pub fn alloc(&mut self, size: usize) -> usize {
        let offset = self.data.len().next_multiple_of(self.alignment);
        self.data.resize(offset + size, 0);
        offset
    }

    pub fn bytes(&self) -> &[u8] {
        &self.data
    }

    pub fn bytes_mut(&mut self, offset: usize, size: usize) -> &mut [u8] {
        &mut self.data[offset..offset + size]
    }
}

/// Uniform data of one draw.
#[derive(Debug, Default, PartialEq)]
pub struct PackedDraw {
    /// Offset in the arena of each uniform block and of the instance data, in (set, binding)
    /// order: the order Vulkan expects dynamic offsets in. The instance data's offset is 0
    /// until it is placed (`InstanceGroup`).
    pub dynamic_offsets: Vec<u32>,
    /// Bytes of the push constant block (empty if the shader has none).
    pub push_constants: Vec<u8>,
}

/// Uniform blocks already packed for a scene's draws in this frame, which later draws may
/// share instead of packing their own copy: by (shader, block index, material, the ancestor
/// the block's inherited values come from).
///
/// For instanced shaders also by their bytes: nodes are drawn together only when their blocks
/// have the same offset, and a key misses blocks with the same bytes, e.g. those of nodes that
/// inherit the same lighting through different ancestors (each person's parts inherit from the
/// person, who sets a tint read from the instance struct). So a block of an instanced shader
/// that isn't found by its key is packed, then looked up by its bytes.
#[derive(Debug, Default)]
pub struct SharedBlocks {
    offsets: FastMap<(usize, usize, usize, Option<usize>), u32>,
    /// By (shader, block index), then bytes.
    by_bytes: FastMap<(usize, usize), FastMap<Vec<u8>, u32>>,
    /// The bytes of the block being packed.
    scratch: Vec<u8>,
}

impl SharedBlocks {
    /// How many blocks were packed to be shared.
    pub fn len(&self) -> usize {
        self.offsets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.offsets.is_empty()
    }
}

/// What decides whether a draw's uniform block may be shared with other draws of the frame
/// (`pack_draw`).
///
/// A block's bytes depend on the engine's values (the same for every draw of the scene in a
/// frame, except `per_node` ones such as the model matrix, and the texture rectangles, which
/// come from the material) and on the node's dynamic uniforms (its material's, overridden by
/// those it inherits and its own). Nodes that inherit from the same ancestor
/// (`Node::inherited_from`) inherit the same values. So a block that reads no `per_node` name,
/// and none of whose members the node's own uniforms set, holds the same bytes for every draw
/// with the same shader and material (and, if it reads inherited values, the same ancestor
/// they come from): it is packed once and shared. Values set on a common ancestor, such as
/// scene-wide lighting on a root node, don't stop sharing.
pub struct Sharing<'a> {
    pub blocks: &'a mut SharedBlocks,
    pub shader: usize,
    pub material: usize,
    /// Engine values that differ for every node (the model matrix's name).
    pub per_node: &'a [UniformName],
    /// The node's own uniforms: values that may differ from every other node's.
    pub own: &'a Uniforms,
    /// The node's inherited uniforms, and the ancestor they come from (`Node::inherited_from`).
    pub inherited: &'a Uniforms,
    pub inherited_from: Option<usize>,
}

impl Sharing<'_> {
    /// The key under which a block with these members may be shared, or `None` if its bytes
    /// are this draw's own.
    fn key(&self, block: usize, names: &NameSet) -> Option<(usize, usize, usize, Option<usize>)> {
        let own = self.per_node.iter().any(|&n| names.contains(n))
            || self.own.iter().any(|u| names.contains(u.name));
        if own {
            return None;
        }
        let inherits = self.inherited.iter().any(|u| names.contains(u.name));
        Some((
            self.shader,
            block,
            self.material,
            inherits.then_some(self.inherited_from).flatten(),
        ))
    }
}

/// Packs the uniforms of one draw: every uniform block goes into `arena`, push constants into
/// the result. The instance data of an instanced shader is packed by `pack_instance`; its
/// dynamic offset is left 0. Samplers are not handled here. With `sharing`, a block that holds
/// the same bytes for every draw of its shader and material (see `Sharing`) is packed only the
/// first time and its offset reused afterwards; its issues are found that first time. For an
/// instanced shader, a block with the same bytes as one packed before is also reused (see
/// `SharedBlocks`).
pub fn pack_draw(
    layout: &ShaderLayout,
    values: &UniformValues,
    arena: &mut UniformArena,
    issues: &mut Vec<UniformIssue>,
    mut sharing: Option<Sharing>,
) -> PackedDraw {
    let mut packed = PackedDraw::default();
    for (index, block) in layout.uniform_blocks.iter().enumerate() {
        let shared_key = sharing.as_ref().and_then(|s| s.key(index, &layout.block_names[index]));
        if let (Some(key), Some(s)) = (shared_key, &sharing) {
            if let Some(&offset) = s.blocks.offsets.get(&key) {
                packed.dynamic_offsets.push(offset);
                continue;
            }
        }
        let size = block.size as usize;
        let offset = match &mut sharing {
            Some(s) if layout.instances.is_some() => {
                let blocks = &mut *s.blocks;
                blocks.scratch.clear();
                blocks.scratch.resize(size, 0);
                fill_members(&mut blocks.scratch, &block.members, values, issues);
                let same = blocks.by_bytes.entry((s.shader, index)).or_default();
                match same.get(blocks.scratch.as_slice()) {
                    Some(&offset) => offset as usize,
                    None => {
                        let offset = arena.alloc(size);
                        arena.bytes_mut(offset, size).copy_from_slice(&blocks.scratch);
                        same.insert(blocks.scratch.clone(), offset as u32);
                        offset
                    }
                }
            }
            _ => {
                let offset = arena.alloc(size);
                fill_members(
                    arena.bytes_mut(offset, size),
                    &block.members,
                    values,
                    issues,
                );
                offset
            }
        };
        packed.dynamic_offsets.push(offset as u32);
        if let (Some(key), Some(s)) = (shared_key, &mut sharing) {
            s.blocks.offsets.insert(key, offset as u32);
        }
    }
    if let Some(index) = layout.instance_offset_index() {
        packed.dynamic_offsets.insert(index, 0);
    }
    if let Some(push) = &layout.push_constants {
        packed.push_constants = vec![0; push.size as usize];
        fill_members(&mut packed.push_constants, &push.members, values, issues);
    }
    unused_uniforms(layout, values.node, issues);
    packed
}

/// Appends one instance of an instanced shader (the instance block's struct, filled like a
/// uniform block) to `instances`. Does nothing for a shader without an instance block.
pub fn pack_instance(
    layout: &ShaderLayout,
    values: &UniformValues,
    instances: &mut Vec<u8>,
    issues: &mut Vec<UniformIssue>,
) {
    let Some(block) = &layout.instances else {
        return;
    };
    let start = instances.len();
    instances.resize(start + block.stride as usize, 0);
    fill_members(&mut instances[start..], &block.members, values, issues);
}

/// The instances of one instanced draw being gathered: consecutive draws that differ only in
/// their instance data become one draw (`GpuDraw::instance_count`).
pub struct InstanceGroup {
    /// The draw's index in the frame's draws.
    pub draw: usize,
    /// Where its instance data's offset goes in its dynamic offsets.
    pub offset_index: usize,
    /// Bytes its instance descriptor covers.
    pub range: usize,
    /// The instances so far, one after the other.
    pub bytes: Vec<u8>,
}

impl InstanceGroup {
    /// Copies the instances into `arena` and returns the dynamic offsets with their offset.
    pub fn place(&self, arena: &mut UniformArena, dynamic_offsets: &mut [u32]) {
        let offset = arena.alloc_instances(self.bytes.len(), self.range);
        arena
            .bytes_mut(offset, self.bytes.len())
            .copy_from_slice(&self.bytes);
        dynamic_offsets[self.offset_index] = offset as u32;
    }
}

/// The values the engine provides for a draw, under the names the shader gave them (see
/// `ShaderUniformNames`, here as `ShaderUniformIds`): the model, view and projection matrices,
/// the shadow light's matrix and, for each texture sampler with rectangle uniforms whose slot
/// has a texture, the edges of that texture's rectangle. Names the shader doesn't use are left
/// out.
pub fn engine_uniforms(
    names: &ShaderUniformIds,
    model: Mat4,
    view: Mat4,
    projection: Mat4,
    shadow_matrix: Mat4,
    textures: &[Option<Texture>; MAX_MATERIAL_TEXTURES],
) -> Vec<(UniformName, UniformValue)> {
    let matrices = [
        (names.model, model),
        (names.view, view),
        (names.projection, projection),
        (names.shadow_matrix, shadow_matrix),
    ]
    .into_iter()
    .filter_map(|(name, m)| Some((name?, UniformValue::Mat4(m))));
    let rects = names
        .texture_rects
        .iter()
        .zip(textures)
        .filter_map(|(rect, texture)| Some(((*rect)?, (*texture)?)))
        .flat_map(|(rect, t)| {
            [
                (rect.umin, t.get_u_min()),
                (rect.umax, t.get_u_max()),
                (rect.vmin, t.get_v_min()),
                (rect.vmax, t.get_v_max()),
            ]
            .map(|(name, v)| (name, UniformValue::Float(v)))
        });
    matrices.chain(rects).collect()
}

/// What a sampler of a shader samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SamplerSource {
    /// An atlas (by handle), or nothing (the fallback texture).
    Atlas(Option<usize>),
    /// The scene's shadow map.
    ShadowMap,
}

/// What each sampler of the shader samples, in `ShaderLayout::samplers` order: the sampler
/// named `shadow_map` the shadow map, and texture sampler `i` (`ShaderUniformIds::
/// texture_samplers`) the atlas of the material's texture in slot `i`. That is `None` (and an
/// issue) when the slot is empty or its atlas doesn't exist (`atlas_exists`). A sampler that is
/// neither (which `Shader::new` doesn't allow) gets `None` too.
pub fn sampler_sources(
    layout: &ShaderLayout,
    names: &ShaderUniformIds,
    textures: &[Option<Texture>; MAX_MATERIAL_TEXTURES],
    atlas_exists: impl Fn(usize) -> bool,
    issues: &mut Vec<UniformIssue>,
) -> Vec<SamplerSource> {
    layout
        .samplers
        .iter()
        .map(|s| {
            if names.shadow_map == Some(s.name) {
                return SamplerSource::ShadowMap;
            }
            let Some(slot) = names
                .texture_samplers
                .iter()
                .position(|n| *n == Some(s.name))
            else {
                return SamplerSource::Atlas(None);
            };
            let atlas = match textures[slot] {
                None => {
                    issues.push(UniformIssue::NoTexture(slot));
                    None
                }
                Some(texture) if !atlas_exists(texture.get_atlas()) => {
                    issues.push(UniformIssue::UnknownAtlas {
                        slot,
                        atlas: texture.get_atlas(),
                    });
                    None
                }
                Some(texture) => Some(texture.get_atlas()),
            };
            SamplerSource::Atlas(atlas)
        })
        .collect()
}

/// Adds to `issues` the node uniforms the shader has no place for.
pub fn unused_uniforms(layout: &ShaderLayout, uniforms: &Uniforms, issues: &mut Vec<UniformIssue>) {
    issues.extend(
        uniforms
            .iter()
            .filter(|u| !layout.names.contains(u.name))
            .map(|u| UniformIssue::Unused(u.name)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{Mat4, Vec4};
    use crate::shader::tests::{basic_names, FRAG, TWO_TEXTURES_FRAG, VERT};
    use crate::shader::{ShaderUniformIds, ShaderUniformNames, TextureRectNames};
    use cgmath::SquareMatrix;

    fn mat_bytes(m: Mat4) -> Vec<u8> {
        let mut buf = vec![0; 64];
        UniformValue::Mat4(m).write_bytes(&mut buf, 0, 16);
        buf
    }

    /// Engine values with their names interned, as `engine_uniforms` returns them.
    fn named<const N: usize>(
        values: [(&str, UniformValue); N],
    ) -> Vec<(UniformName, UniformValue)> {
        values
            .into_iter()
            .map(|(n, v)| (UniformName::new(n), v))
            .collect()
    }

    fn translation(x: f32) -> Mat4 {
        Mat4::from_translation(crate::math::Vec3::new(x, 0.0, 0.0))
    }

    #[test]
    fn engine_values_override_node_values() {
        let mut node = Uniforms::new();
        node.set("view", Mat4::identity()).set("tint", 1.0f32);
        let engine = named([("view", UniformValue::Mat4(translation(1.0)))]);
        let values = UniformValues {
            engine: &engine,
            node: &node,
        };
        assert_eq!(
            values.get("view"),
            Some(&UniformValue::Mat4(translation(1.0)))
        );
        assert_eq!(values.get("tint"), Some(&UniformValue::Float(1.0)));
        assert_eq!(values.get("none"), None);
    }

    #[test]
    fn arena_aligns_blocks() {
        let mut arena = UniformArena::new(256);
        assert_eq!(arena.alloc(128), 0);
        assert_eq!(arena.alloc(16), 256);
        assert_eq!(arena.alloc(4), 512);
        assert_eq!(arena.bytes().len(), 516);
        assert!(arena.bytes().iter().all(|&b| b == 0));
    }

    #[test]
    fn pack_basic_shader() {
        let layout = ShaderLayout::reflect(VERT, FRAG).unwrap();
        let node = Uniforms::new();
        let engine = named([
            ("model", UniformValue::Mat4(translation(1.0))),
            ("view", UniformValue::Mat4(translation(2.0))),
            ("proj", UniformValue::Mat4(translation(3.0))),
        ]);
        let values = UniformValues {
            engine: &engine,
            node: &node,
        };
        let mut arena = UniformArena::new(256);
        arena.alloc(10); // something drawn before
        let mut issues = Vec::new();

        let packed = pack_draw(&layout, &values, &mut arena, &mut issues, None);

        assert_eq!(issues, []);
        assert_eq!(packed.dynamic_offsets, [256]);
        let block = &arena.bytes()[256..256 + 128];
        assert_eq!(&block[..64], mat_bytes(translation(2.0)));
        assert_eq!(&block[64..], mat_bytes(translation(3.0)));
        assert_eq!(packed.push_constants, mat_bytes(translation(1.0)));
    }

    #[test]
    fn instance_data_goes_between_the_blocks_in_binding_order() {
        use crate::math::Vec3;
        use crate::shader::tests::{INSTANCED_FRAG, INSTANCED_VERT};
        // Camera (binding 0), the instances (1), Lighting (2); the model is per instance.
        let layout = ShaderLayout::reflect(INSTANCED_VERT, INSTANCED_FRAG).unwrap();
        let mut node = Uniforms::new();
        node.set("tint", Vec3::new(1.0, 0.5, 0.25))
            .set("transparency", 0.75f32)
            .set("sunDirection", Vec4::new(0.0, 1.0, 0.0, 0.0));
        let engine = named([
            ("model", UniformValue::Mat4(translation(1.0))),
            ("view", UniformValue::Mat4(translation(2.0))),
            ("proj", UniformValue::Mat4(translation(3.0))),
        ]);
        let values = UniformValues {
            engine: &engine,
            node: &node,
        };
        let model = [UniformName::new("model")];
        let none = Uniforms::new();
        let mut arena = UniformArena::new(256);
        let mut shared = SharedBlocks::default();
        let mut issues = Vec::new();
        let mut pack = |arena: &mut UniformArena, shared: &mut SharedBlocks| {
            let sharing = Sharing {
                blocks: shared,
                shader: 3,
                material: 1,
                per_node: &model,
                own: &none,
                inherited: &none,
                inherited_from: None,
            };
            pack_draw(&layout, &values, arena, &mut issues, Some(sharing))
        };

        let first = pack(&mut arena, &mut shared);
        // Camera at 0, Lighting at 256; the instance's offset (binding 1) is placed later.
        assert_eq!(first.dynamic_offsets, [0, 0, 256]);
        // With the model in the instance data, the blocks are shared.
        let second = pack(&mut arena, &mut shared);
        assert_eq!(second.dynamic_offsets, first.dynamic_offsets);
        assert_eq!(shared.len(), 2);

        // Two instances, one after the other, placed as one group.
        let mut group = InstanceGroup {
            draw: 0,
            offset_index: layout.instance_offset_index().unwrap(),
            range: layout.instances.as_ref().unwrap().range() as usize,
            bytes: Vec::new(),
        };
        pack_instance(&layout, &values, &mut group.bytes, &mut issues);
        pack_instance(&layout, &values, &mut group.bytes, &mut issues);
        assert_eq!(group.bytes.len(), 160);
        let mut offsets = first.dynamic_offsets.clone();
        group.place(&mut arena, &mut offsets);
        assert_eq!(offsets, [0, 512, 256]);
        for instance in arena.bytes()[512..512 + 160].chunks(80) {
            assert_eq!(&instance[..64], mat_bytes(translation(1.0)));
            let floats: Vec<f32> = instance[64..80]
                .chunks(4)
                .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
                .collect();
            assert_eq!(floats, [1.0, 0.5, 0.25, 0.75]);
        }
        // The buffer must hold the instance descriptor's whole range.
        assert_eq!(arena.required_size(), 512 + 80 * 1024);
        assert!(arena.bytes().len() < arena.required_size());
        assert_eq!(issues, []);
    }

    #[test]
    fn blocks_of_instanced_shaders_with_the_same_bytes_are_shared() {
        use crate::shader::tests::{INSTANCED_FRAG, INSTANCED_VERT};
        // Camera (binding 0), the instances (1), Lighting (2).
        let layout = ShaderLayout::reflect(INSTANCED_VERT, INSTANCED_FRAG).unwrap();
        let engine = named([
            ("model", UniformValue::Mat4(translation(1.0))),
            ("view", UniformValue::Mat4(translation(2.0))),
            ("proj", UniformValue::Mat4(translation(3.0))),
        ]);
        let model = [UniformName::new("model")];
        let none = Uniforms::new();
        let mut lit = Uniforms::new();
        lit.set("sunDirection", Vec4::new(0.0, 1.0, 0.0, 0.0));
        let mut other = Uniforms::new();
        other.set("sunDirection", Vec4::new(1.0, 0.0, 0.0, 0.0));
        let mut arena = UniformArena::new(256);
        let mut shared = SharedBlocks::default();
        let mut issues = Vec::new();
        // A node inheriting `inherited` from `ancestor`.
        let mut pack = |arena: &mut UniformArena,
                        shared: &mut SharedBlocks,
                        inherited: &Uniforms,
                        ancestor: usize| {
            let values = UniformValues {
                engine: &engine,
                node: inherited,
            };
            let sharing = Sharing {
                blocks: shared,
                shader: 3,
                material: 1,
                per_node: &model,
                own: &none,
                inherited,
                inherited_from: Some(ancestor),
            };
            pack_draw(&layout, &values, arena, &mut issues, Some(sharing)).dynamic_offsets
        };

        // The same lighting through two ancestors: one Lighting block.
        assert_eq!(pack(&mut arena, &mut shared, &lit, 5), [0, 0, 256]);
        assert_eq!(pack(&mut arena, &mut shared, &lit, 6), [0, 0, 256]);
        // Other lighting: a block of its own.
        assert_eq!(pack(&mut arena, &mut shared, &other, 7), [0, 0, 512]);
        assert_eq!(pack(&mut arena, &mut shared, &lit, 8), [0, 0, 256]);
    }

    #[test]
    fn blocks_of_the_same_shader_and_material_are_shared() {
        // The basic shader's block holds view and projection; the model is a push constant.
        let layout = ShaderLayout::reflect(VERT, FRAG).unwrap();
        let engine = named([
            ("model", UniformValue::Mat4(translation(1.0))),
            ("view", UniformValue::Mat4(translation(2.0))),
            ("proj", UniformValue::Mat4(translation(3.0))),
        ]);
        let material_values = Uniforms::new();
        let none = Uniforms::new();
        let mut overriding = Uniforms::new();
        overriding.set("view", Mat4::identity());
        let model = [UniformName::new("model")];
        let mut arena = UniformArena::new(256);
        let mut shared = SharedBlocks::default();
        let mut issues = Vec::new();
        let mut pack = |arena: &mut UniformArena,
                        shared: &mut SharedBlocks,
                        material: usize,
                        per_node: &[UniformName],
                        own: &Uniforms,
                        inherited: (&Uniforms, Option<usize>)| {
            let values = UniformValues {
                engine: &engine,
                node: &material_values,
            };
            let sharing = Sharing {
                blocks: shared,
                shader: 7,
                material,
                per_node,
                own,
                inherited: inherited.0,
                inherited_from: inherited.1,
            };
            pack_draw(&layout, &values, arena, &mut issues, Some(sharing))
        };

        let nothing = (&none, None);
        let first = pack(&mut arena, &mut shared, 1, &model, &none, nothing);
        let second = pack(&mut arena, &mut shared, 1, &model, &none, nothing);
        // Packed once, shared by the second draw; push constants stay per draw.
        assert_eq!(first.dynamic_offsets, [0]);
        assert_eq!(second.dynamic_offsets, [0]);
        assert_eq!(second.push_constants, mat_bytes(translation(1.0)));
        assert_eq!(arena.bytes().len(), 128);
        assert_eq!(shared.len(), 1);

        // Another material: its own block.
        let offsets = |p: PackedDraw| p.dynamic_offsets;
        assert_eq!(offsets(pack(&mut arena, &mut shared, 2, &model, &none, nothing)), [256]);
        // A node setting a member of the block: its own copy, not shared.
        assert_eq!(offsets(pack(&mut arena, &mut shared, 1, &model, &overriding, nothing)), [512]);
        // A block reading a per-node engine value: never shared.
        let view = [UniformName::new("view")];
        assert_eq!(offsets(pack(&mut arena, &mut shared, 1, &view, &none, nothing)), [768]);
        assert_eq!(offsets(pack(&mut arena, &mut shared, 1, &view, &none, nothing)), [1024]);
        // A member inherited from an ancestor: shared by the nodes inheriting from the same one.
        let from_5 = (&overriding, Some(5));
        let from_6 = (&overriding, Some(6));
        assert_eq!(offsets(pack(&mut arena, &mut shared, 1, &model, &none, from_5)), [1280]);
        assert_eq!(offsets(pack(&mut arena, &mut shared, 1, &model, &none, from_5)), [1280]);
        assert_eq!(offsets(pack(&mut arena, &mut shared, 1, &model, &none, from_6)), [1536]);
        // Inherited values the block doesn't read don't matter.
        let mut unrelated = Uniforms::new();
        unrelated.set("fog", 1.0f32);
        assert_eq!(offsets(pack(&mut arena, &mut shared, 1, &model, &none, (&unrelated, Some(9)))), [0]);
        // The first material's block is still shared.
        assert_eq!(offsets(pack(&mut arena, &mut shared, 1, &model, &none, nothing)), [0]);
        assert_eq!(shared.len(), 4);
        drop(pack);
        assert_eq!(issues, []);
    }

    /// Material texture slots holding `textures` from slot 0 on.
    fn slots<const N: usize>(textures: [Texture; N]) -> [Option<Texture>; MAX_MATERIAL_TEXTURES] {
        let mut slots = [None; MAX_MATERIAL_TEXTURES];
        for (slot, texture) in textures.into_iter().enumerate() {
            slots[slot] = Some(texture);
        }
        slots
    }

    const EMPTY: [Option<Texture>; MAX_MATERIAL_TEXTURES] = [None; MAX_MATERIAL_TEXTURES];

    #[test]
    fn engine_uniforms_use_the_shader_names() {
        let names = ShaderUniformNames::matrices("model", "view", "proj")
            .with_texture_sampler(
                "atlas",
                Some(TextureRectNames::new("umin", "umax", "vmin", "vmax")),
            )
            .with_shadow("light", "shadows")
            .ids();
        let texture = Texture::new(3, 0.25, 0.5, 0.125, 1.0);
        let values = engine_uniforms(
            &names,
            translation(1.0),
            translation(2.0),
            translation(3.0),
            translation(4.0),
            &slots([texture]),
        );
        assert_eq!(
            values,
            named([
                ("model", UniformValue::Mat4(translation(1.0))),
                ("view", UniformValue::Mat4(translation(2.0))),
                ("proj", UniformValue::Mat4(translation(3.0))),
                ("light", UniformValue::Mat4(translation(4.0))),
                ("umin", UniformValue::Float(0.25)),
                ("umax", UniformValue::Float(0.5)),
                ("vmin", UniformValue::Float(0.125)),
                ("vmax", UniformValue::Float(1.0)),
            ])
        );
    }

    #[test]
    fn engine_uniforms_give_each_slot_its_rectangle() {
        let names = ShaderUniformNames::default()
            .with_texture_sampler("a", Some(TextureRectNames::new("a0", "a1", "a2", "a3")))
            .with_texture_sampler("b", None)
            .with_texture_sampler("c", Some(TextureRectNames::new("c0", "c1", "c2", "c3")))
            .ids();
        let m = Mat4::identity();
        let a = Texture::new(1, 0.0, 0.5, 0.0, 0.25);
        let b = Texture::new(2, 0.5, 1.0, 0.0, 1.0);
        let c = Texture::new(3, 0.25, 0.75, 0.5, 1.0);
        assert_eq!(
            engine_uniforms(&names, m, m, m, m, &slots([a, b, c])),
            named([
                ("a0", UniformValue::Float(0.0)),
                ("a1", UniformValue::Float(0.5)),
                ("a2", UniformValue::Float(0.0)),
                ("a3", UniformValue::Float(0.25)),
                ("c0", UniformValue::Float(0.25)),
                ("c1", UniformValue::Float(0.75)),
                ("c2", UniformValue::Float(0.5)),
                ("c3", UniformValue::Float(1.0)),
            ])
        );
    }

    #[test]
    fn engine_uniforms_skip_unnamed_values_and_missing_texture() {
        let names = ShaderUniformNames {
            view: Some("v".to_string()),
            ..ShaderUniformNames::default()
        }
        .with_texture_sampler("t", Some(TextureRectNames::new("l", "right", "t", "b")))
        .ids();
        let m = Mat4::identity();
        assert_eq!(
            engine_uniforms(&names, m, m, m, m, &slots([Texture::full(0)])),
            named([
                ("v", UniformValue::Mat4(m)),
                ("l", UniformValue::Float(0.0)),
                ("right", UniformValue::Float(1.0)),
                ("t", UniformValue::Float(0.0)),
                ("b", UniformValue::Float(1.0)),
            ])
        );
        // Without a texture there is no rectangle; packing reports the uniforms as missing.
        assert_eq!(
            engine_uniforms(&names, m, m, m, m, &EMPTY),
            named([("v", UniformValue::Mat4(m))])
        );
    }

    /// Ids of the basic test shader's names: its one sampler samples slot 0.
    fn basic_ids() -> ShaderUniformIds {
        basic_names().ids()
    }

    #[test]
    fn samplers_get_the_material_texture_atlas() {
        let layout = ShaderLayout::reflect(VERT, FRAG).unwrap();
        let texture = Texture::new(8, 0.5, 1.0, 0.0, 0.25);
        let mut issues = Vec::new();

        let sources = sampler_sources(
            &layout,
            &basic_ids(),
            &slots([texture]),
            |a| a == 8,
            &mut issues,
        );

        assert_eq!(issues, []);
        assert_eq!(sources, [SamplerSource::Atlas(Some(8))]);
    }

    #[test]
    fn each_texture_sampler_samples_its_slot() {
        let layout = ShaderLayout::reflect(VERT, TWO_TEXTURES_FRAG).unwrap();
        let names = ShaderUniformNames::default()
            .with_texture_sampler("colorMap", None)
            .with_texture_sampler("normalMap", None)
            .ids();
        let mut issues = Vec::new();
        let sources = sampler_sources(
            &layout,
            &names,
            &slots([Texture::full(5), Texture::full(6)]),
            |_| true,
            &mut issues,
        );
        assert_eq!(issues, []);
        // In `layout.samplers` order (by binding): colorMap, normalMap.
        let atlas_of = |name: &str| {
            let i = layout.samplers.iter().position(|s| s.name == name).unwrap();
            sources[i]
        };
        assert_eq!(atlas_of("colorMap"), SamplerSource::Atlas(Some(5)));
        assert_eq!(atlas_of("normalMap"), SamplerSource::Atlas(Some(6)));

        // Slots swapped in the names: the samplers follow.
        let swapped = ShaderUniformNames::default()
            .with_texture_sampler("normalMap", None)
            .with_texture_sampler("colorMap", None)
            .ids();
        let sources = sampler_sources(
            &layout,
            &swapped,
            &slots([Texture::full(5), Texture::full(6)]),
            |_| true,
            &mut issues,
        );
        let i = layout
            .samplers
            .iter()
            .position(|s| s.name == "colorMap")
            .unwrap();
        assert_eq!(sources[i], SamplerSource::Atlas(Some(6)));
    }

    #[test]
    fn missing_texture_or_atlas_is_reported() {
        let layout = ShaderLayout::reflect(VERT, FRAG).unwrap();
        let mut issues = Vec::new();
        assert_eq!(
            sampler_sources(&layout, &basic_ids(), &EMPTY, |_| true, &mut issues),
            [SamplerSource::Atlas(None)]
        );
        assert_eq!(issues, [UniformIssue::NoTexture(0)]);

        issues.clear();
        assert_eq!(
            sampler_sources(
                &layout,
                &basic_ids(),
                &slots([Texture::full(99)]),
                |_| false,
                &mut issues
            ),
            [SamplerSource::Atlas(None)]
        );
        assert_eq!(issues, [UniformIssue::UnknownAtlas { slot: 0, atlas: 99 }]);
    }

    #[test]
    fn an_empty_second_slot_is_reported_with_its_number() {
        let layout = ShaderLayout::reflect(VERT, TWO_TEXTURES_FRAG).unwrap();
        let names = ShaderUniformNames::default()
            .with_texture_sampler("colorMap", None)
            .with_texture_sampler("normalMap", None)
            .ids();
        let mut issues = Vec::new();
        sampler_sources(
            &layout,
            &names,
            &slots([Texture::full(1)]),
            |_| true,
            &mut issues,
        );
        assert_eq!(issues, [UniformIssue::NoTexture(1)]);
    }

    #[test]
    fn shaders_without_samplers_need_no_texture() {
        let layout = ShaderLayout::default();
        let mut issues = Vec::new();
        let names = ShaderUniformIds::default();
        assert!(sampler_sources(&layout, &names, &EMPTY, |_| true, &mut issues).is_empty());
        assert_eq!(issues, []);
    }

    #[test]
    fn the_shadow_map_sampler_samples_the_shadow_map() {
        let layout = ShaderLayout::reflect(VERT, FRAG).unwrap();
        let names = ShaderUniformIds {
            shadow_map: Some(layout.samplers[0].name),
            ..ShaderUniformIds::default()
        };
        let mut issues = Vec::new();
        // The shader's only sampler is the shadow map: no texture needed.
        assert_eq!(
            sampler_sources(&layout, &names, &EMPTY, |_| true, &mut issues),
            [SamplerSource::ShadowMap]
        );
        assert_eq!(issues, []);
    }

    #[test]
    fn missing_wrong_and_unused_uniforms_are_reported() {
        let layout = ShaderLayout::reflect(VERT, FRAG).unwrap();
        let mut node = Uniforms::new();
        node.set("view", 1.0f32) // wrong type
            .set("extra", Vec4::new(0.0, 0.0, 0.0, 0.0)); // not in the shader
        let values = UniformValues {
            engine: &[],
            node: &node,
        };
        let mut arena = UniformArena::new(64);
        let mut issues = Vec::new();

        let packed = pack_draw(&layout, &values, &mut arena, &mut issues, None);

        assert_eq!(
            issues,
            [
                UniformIssue::WrongType {
                    name: UniformName::new("view"),
                    expected: UniformType::Mat4,
                    found: "float",
                },
                UniformIssue::Missing(UniformName::new("proj")),
                UniformIssue::Missing(UniformName::new("model")),
                UniformIssue::Unused(UniformName::new("extra")),
            ]
        );
        // Uniforms without a valid value stay zero.
        assert!(arena.bytes().iter().all(|&b| b == 0));
        assert!(packed.push_constants.iter().all(|&b| b == 0));
    }
}
