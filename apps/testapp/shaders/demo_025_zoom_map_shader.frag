#version 450

// The map: the material's texture, drawn in code by the demo.

layout(binding = 1) uniform sampler2D map;

layout(location = 0) in vec2 fragTexCoord;

layout(location = 0) out vec4 outColor;

void main() {
    outColor = texture(map, fragTexCoord);
}
