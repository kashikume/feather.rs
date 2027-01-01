#version 450

// A skybox: a cube around the eye. The engine gives a sky node's shader the view without the
// camera's position and a projection that puts everything infinitely far away, so this is the
// same as for any other node.

layout(binding = 0) uniform Camera {
    mat4 view;
    mat4 proj;
} camera;

// The node's global transform: turning the node turns the sky.
layout(push_constant) uniform PushConstants {
    mat4 model;
} pcs;

layout(location = 0) in vec3 inPosition;
layout(location = 1) in vec3 inNormal;
layout(location = 2) in vec2 inTexCoord;

// The direction from the eye, in the sky's own axes.
layout(location = 0) out vec3 fragDirection;

void main() {
    gl_Position = camera.proj * camera.view * pcs.model * vec4(inPosition, 1.0);
    fragDirection = inPosition;
}
