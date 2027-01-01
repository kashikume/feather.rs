#version 450

// What reflects the sky: the chrome ball and the pane of glass.

layout(binding = 0) uniform Camera {
    mat4 view;
    mat4 proj;
} camera;

layout(push_constant) uniform PushConstants {
    mat4 model;
} pcs;

layout(location = 0) in vec3 inPosition;
layout(location = 1) in vec3 inNormal;
layout(location = 2) in vec2 inTexCoord;

layout(location = 0) out vec3 fragNormal;
layout(location = 1) out vec3 fragPosition;
layout(location = 2) out vec3 fragCamera;

void main() {
    vec4 position = pcs.model * vec4(inPosition, 1.0);
    gl_Position = camera.proj * camera.view * position;
    fragNormal = transpose(inverse(mat3(pcs.model))) * inNormal;
    fragPosition = position.xyz;
    fragCamera = inverse(camera.view)[3].xyz;
}
