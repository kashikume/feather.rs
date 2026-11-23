#version 450

// The zoom demo's flat things (the map, the ring), drawn where their nodes put them on the XY
// plane, seen by an orthographic camera one unit per pixel.

layout(binding = 0) uniform Camera {
    mat4 view;
    mat4 proj;
} camera;

layout(push_constant) uniform Item {
    mat4 model;
} item;

layout(location = 0) in vec3 inPosition;
layout(location = 1) in vec3 inNormal;
layout(location = 2) in vec2 inTexCoord;

layout(location = 0) out vec2 fragTexCoord;

void main() {
    gl_Position = camera.proj * camera.view * item.model * vec4(inPosition, 1.0);
    fragTexCoord = inTexCoord;
}
