#version 450

// Fragment stage of `instanced.vert`: it also declares the instance block.

struct Instance {
    mat4 model;
    vec3 tint;
    float transparency;
};

layout(std430, set = 0, binding = 1) readonly buffer Instances {
    Instance instances[];
};

layout(set = 0, binding = 3) uniform sampler2D texSampler;

layout(location = 0) flat in vec4 fragTint;
layout(location = 1) in vec2 fragTexCoord;

layout(location = 0) out vec4 outColor;

void main() {
    outColor = texture(texSampler, fragTexCoord) * fragTint * instances[0].tint.x;
}
