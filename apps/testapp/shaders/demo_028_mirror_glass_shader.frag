#version 450

// The mirror's glass. Its texture is the scene seen from behind the glass, looking out through
// it (drawn by the engine every frame, see "mirrors" in the scene file), and covers exactly the
// glass. From behind, left and right are swapped, so the texture is read at 1 - u.

layout(binding = 1) uniform sampler2D reflection;

layout(binding = 2) uniform Glass {
    // What the glass takes from each colour.
    vec3 tint;
    // The glass's size, in scene units.
    vec2 size;
} glass;

layout(location = 0) in vec2 fragTexCoord;

layout(location = 0) out vec4 outColor;

// How wide the bevel along the edge is, in scene units.
const float BEVEL = 0.035;

void main() {
    vec3 color = texture(reflection, vec2(1.0 - fragTexCoord.x, fragTexCoord.y)).rgb;
    vec2 toEdge = min(fragTexCoord, 1.0 - fragTexCoord) * glass.size;
    float bevel = smoothstep(0.0, BEVEL, min(toEdge.x, toEdge.y));
    outColor = vec4(color * glass.tint * mix(0.55, 1.0, bevel), 1.0);
}
