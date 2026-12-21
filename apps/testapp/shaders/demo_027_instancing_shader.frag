#version 450

// Demo 27: a colour lit by one directional light. The light is the same for every cube: it is
// set on the scene's root node and stays in a uniform block.

layout(binding = 2) uniform Lighting {
    // Direction towards the light, in world space (need not be normalized).
    vec3 light;
} lighting;

layout(location = 0) in vec3 fragNormal;
layout(location = 1) flat in vec3 fragColor;

layout(location = 0) out vec4 outColor;

const float AMBIENT = 0.3;

void main() {
    float diffuse = max(dot(normalize(fragNormal), normalize(lighting.light)), 0.0);
    outColor = vec4(fragColor * (AMBIENT + (1.0 - AMBIENT) * diffuse), 1.0);
}
