#version 450

layout(binding = 1) uniform samplerCube sky;

layout(location = 0) in vec3 fragDirection;

layout(location = 0) out vec4 outColor;

void main() {
    // Cube maps have Y up and are left-handed: with Z up, swapping y and z does both.
    outColor = vec4(texture(sky, fragDirection.xzy).rgb, 1.0);
}
