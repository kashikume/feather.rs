#version 450

// The test app HUD's text, drawn where its nodes put it on the XY plane, seen by the HUD's
// orthographic camera.
//
// Instanced: the characters of glyph-node text all draw the same square with the same material,
// so they are drawn together, in one call; what differs between them (the place, the colour and
// the character's rectangle of the atlas) is per instance, and goes to the fragment shader as
// `flat` inputs. See doc/scene-format.md, "Instanced shaders".

layout(binding = 0) uniform Camera {
    mat4 view;
    mat4 proj;
} camera;

// One per node drawn, filled by the engine by name.
struct Instance {
    // The node's global transform (the scene file's `model_uniform`).
    mat4 model;
    // The text's colour and opacity, set on its node (or inherited from an ancestor).
    vec4 color;
    // The rectangle of the atlas the texture coordinates span: a glyph node's character, or
    // the whole atlas for one-mesh text (set on the material).
    float umin;
    float umax;
    float vmin;
    float vmax;
};
layout(std430, binding = 3) readonly buffer Instances {
    Instance instances[];
};

layout(location = 0) in vec3 inPosition;
layout(location = 1) in vec3 inNormal;
layout(location = 2) in vec2 inTexCoord;

layout(location = 0) out vec2 fragTexCoord;
layout(location = 1) flat out vec4 fragColor;

void main() {
    Instance inst = instances[gl_InstanceIndex];
    gl_Position = camera.proj * camera.view * inst.model * vec4(inPosition, 1.0);
    // The texture coordinates span 0..1 over the rectangle.
    fragTexCoord = mix(vec2(inst.umin, inst.vmin), vec2(inst.umax, inst.vmax), inTexCoord);
    fragColor = inst.color;
}
