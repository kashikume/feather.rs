#version 450

// A shader for the unit tests with a cube map (material slot 0) and a flat texture (slot 1),
// used with basic.vert.

layout(binding = 1) uniform samplerCube skyMap;
layout(binding = 2) uniform sampler2D colorMap;

layout(location = 0) in vec4 fragNormal;
layout(location = 1) in vec2 fragTexCoord;

layout(location = 0) out vec4 outColor;

void main() {
    outColor = texture(skyMap, fragNormal.xzy) * texture(colorMap, fragTexCoord);
}
