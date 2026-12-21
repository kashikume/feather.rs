#version 450

// The test app HUD's panels and buttons, drawn where their nodes put them on the XY plane, seen
// by the HUD's orthographic camera.
//
// Instanced: panels with the same mesh and material (the bars of a graph, say) are drawn
// together, in one call, each with its own place and colour. See doc/scene-format.md,
// "Instanced shaders".

layout(binding = 0) uniform Camera {
    mat4 view;
    mat4 proj;
} camera;

// One per node drawn, filled by the engine by name.
struct Instance {
    // The node's global transform (the scene file's `model_uniform`).
    mat4 model;
    // Colour and opacity, set on the material or the node.
    vec4 color;
};
layout(std430, binding = 2) readonly buffer Instances {
    Instance instances[];
};

layout(location = 0) in vec3 inPosition;
layout(location = 1) in vec3 inNormal;
layout(location = 2) in vec2 inTexCoord;

layout(location = 0) flat out vec4 fragColor;

void main() {
    Instance inst = instances[gl_InstanceIndex];
    gl_Position = camera.proj * camera.view * inst.model * vec4(inPosition, 1.0);
    fragColor = inst.color;
}
