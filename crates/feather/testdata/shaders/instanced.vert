#version 450

// Test shader for instance blocks: per-instance values in a read-only storage buffer between
// two uniform blocks (dynamic offsets go in binding order), also read by the fragment stage.

layout(set = 0, binding = 0) uniform Camera {
    mat4 view;
    mat4 proj;
} camera;

struct Instance {
    mat4 model;
    vec3 tint;
    float transparency;
};

layout(std430, set = 0, binding = 1) readonly buffer Instances {
    Instance instances[];
};

layout(set = 0, binding = 2) uniform Lighting {
    vec4 sunDirection;
} lighting;

layout(location = 0) in vec3 inPosition;
layout(location = 1) in vec3 inNormal;
layout(location = 2) in vec2 inTexCoord;

layout(location = 0) flat out vec4 fragTint;
layout(location = 1) out vec2 fragTexCoord;

void main() {
    Instance inst = instances[gl_InstanceIndex];
    gl_Position = camera.proj * camera.view * inst.model * vec4(inPosition, 1.0);
    fragTint = vec4(inst.tint * max(dot(inNormal, lighting.sunDirection.xyz), 0.2), 1.0 - inst.transparency);
    fragTexCoord = inTexCoord;
}
