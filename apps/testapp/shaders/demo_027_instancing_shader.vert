#version 450

// Demo 27: the shortest instanced shader. Every node drawn with this shader, one mesh and one
// material is drawn in one call: the engine fills one `Instance` per node, by name (the
// node's transform under the scene file's `model_uniform`, the `color` the demo sets on the
// node), and the shader reads its own with `gl_InstanceIndex`. See doc/scene-format.md,
// "Instanced shaders".

layout(binding = 0) uniform Camera {
    mat4 view;
    mat4 proj;
} camera;

// What differs from node to node.
struct Instance {
    mat4 model;
    vec3 color;
};
layout(std430, binding = 1) readonly buffer Instances {
    Instance instances[];
};

layout(location = 0) in vec3 inPosition;
layout(location = 1) in vec3 inNormal;
layout(location = 2) in vec2 inTexCoord;

layout(location = 0) out vec3 fragNormal;
// The fragment stage needs the colour: one value for the whole cube, so `flat`.
layout(location = 1) flat out vec3 fragColor;

void main() {
    Instance inst = instances[gl_InstanceIndex];
    gl_Position = camera.proj * camera.view * inst.model * vec4(inPosition, 1.0);
    fragNormal = transpose(inverse(mat3(inst.model))) * inNormal;
    fragColor = inst.color;
}
