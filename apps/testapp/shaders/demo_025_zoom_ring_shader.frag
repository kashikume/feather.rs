#version 450

// The zoom centre: a ring with a dot in the middle, drawn on a square from its texture
// coordinates, in the node's colour, with soft edges.

layout(binding = 1) uniform Ring {
    vec4 color;
} ring;

layout(location = 0) in vec2 fragTexCoord;

layout(location = 0) out vec4 outColor;

void main() {
    // 0 in the middle, 1 at the square's inscribed circle.
    float r = length(fragTexCoord - vec2(0.5)) * 2.0;
    float edge = fwidth(r);
    float band = smoothstep(0.78 - edge, 0.78, r) * (1.0 - smoothstep(0.95, 0.95 + edge, r));
    float dot = 1.0 - smoothstep(0.12, 0.12 + edge, r);
    float alpha = max(band, dot) * ring.color.a;
    if (alpha <= 0.0) {
        discard;
    }
    outColor = vec4(ring.color.rgb, alpha);
}
