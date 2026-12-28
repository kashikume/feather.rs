#version 450

// The mirror's glass: only where it is, and where on it (see the fragment shader).

layout(binding = 0) uniform Camera {
    mat4 view;
    mat4 proj;
} camera;

// The node's global transform.
layout(push_constant) uniform PushConstants {
    mat4 model;
} pcs;

layout(location = 0) in vec3 inPosition;
layout(location = 1) in vec3 inNormal;
layout(location = 2) in vec2 inTexCoord;

layout(location = 0) out vec2 fragTexCoord;

void main() {
    gl_Position = camera.proj * camera.view * pcs.model * vec4(inPosition, 1.0);
    fragTexCoord = inTexCoord;
}
