#version 450

// Demo 26: a billboard's picture, lit from behind. The pictures (screenshots of other demos)
// are a 4 x 3 grid in one texture (`billboards.png`, tools/make_billboards.py); the node's
// `slide` says which one is shown and `next` which comes next, wiped in from the left as
// `blend` goes from 0 to 1. `brightness` changes every frame (a pulse, and off now and then).
// These four are per instance (see the vertex shader), in `fragSlides`.
// The picture's colours are light, not lit by the sun; a little sky and sun glint on the glass
// in front of it; the city's fog.

layout(binding = 1) uniform sampler2D picture;
layout(binding = 2) uniform sampler2D shadowMap;

// The pictures' rectangle in the packed atlas (filled by the engine).
layout(binding = 3) uniform TextureRect {
    float umin;
    float umax;
    float vmin;
    float vmax;
} rect;

layout(binding = 4) uniform Lighting {
    // Inherited from the `City` node, as the city shader's.
    vec3 sunDirection;
    vec3 sunColor;
    vec3 skyColor;
    vec3 horizonColor;
    vec3 groundColor;
    float fogDensity;
    vec3 tint;
    vec3 emissive;
    float transparency;
} lighting;

layout(location = 0) in vec3 fragNormal;
layout(location = 1) in vec3 fragPosition;
layout(location = 2) in vec2 fragTexCoord;
layout(location = 3) in vec4 fragLightSpace;
layout(location = 4) in vec3 fragCamera;
// The billboard's slide, next, blend and brightness.
layout(location = 5) flat in vec4 fragSlides;

layout(location = 0) out vec4 outColor;

const vec2 GRID = vec2(4.0, 3.0);

vec3 sky(vec3 d) {
    float h = d.z;
    vec3 c = h > 0.0
        ? mix(lighting.horizonColor, lighting.skyColor, pow(h, 0.45))
        : mix(lighting.horizonColor, lighting.groundColor, pow(min(-h * 4.0, 1.0), 0.7));
    float sun = max(dot(d, normalize(lighting.sunDirection)), 0.0);
    return c + lighting.sunColor * (pow(sun, 600.0) * 8.0 + pow(sun, 12.0) * 0.18);
}

float sunlight() {
    vec3 p = fragLightSpace.xyz / fragLightSpace.w;
    vec2 uv = p.xy * 0.5 + 0.5;
    if (p.z >= 1.0 || any(lessThan(uv, vec2(0.0))) || any(greaterThan(uv, vec2(1.0)))) {
        return 1.0;
    }
    return p.z - 0.0005 <= texture(shadowMap, uv).r ? 1.0 : 0.0;
}

// Picture `index` of the grid at `uv` (0..1 over the picture, v down).
vec3 pictureAt(float index, vec2 uv) {
    vec2 size = vec2(rect.umax - rect.umin, rect.vmax - rect.vmin);
    vec2 cell = vec2(mod(index, GRID.x), floor(index / GRID.x));
    vec2 pad = 1.0 / (vec2(textureSize(picture, 0)) * size / GRID);
    vec2 at = vec2(rect.umin, rect.vmin) + (cell + clamp(uv, pad, 1.0 - pad)) / GRID * size;
    vec2 scale = size / GRID;
    return textureGrad(picture, at, dFdx(fragTexCoord) * scale, dFdy(fragTexCoord) * scale).rgb;
}

void main() {
    vec2 uv = fragTexCoord;
    float slide = fragSlides.x;
    float next = fragSlides.y;
    float blend = fragSlides.z;
    float brightness = fragSlides.w;
    // The next picture wipes in from the left, behind a bright edge.
    bool showNext = uv.x < blend;
    vec3 color = pictureAt(showNext ? next : slide, uv) * brightness;
    float edge = 1.0 - smoothstep(0.0, 0.015, abs(uv.x - blend));
    color += vec3(0.8) * edge * step(0.001, blend) * step(blend, 0.999);

    vec3 n = normalize(fragNormal);
    vec3 toCamera = normalize(fragCamera - fragPosition);
    vec3 r = reflect(-toCamera, n);
    float fresnel = mix(0.04, 0.6, pow(1.0 - max(dot(n, toCamera), 0.0), 5.0));
    vec3 sunDir = normalize(lighting.sunDirection);
    float sun = dot(n, sunDir) > 0.0 ? sunlight() : 0.0;
    float glint = pow(max(dot(r, sunDir), 0.0), 200.0) * sun;
    color = mix(color, sky(r), fresnel) + lighting.sunColor * glint + lighting.emissive;

    float distance = length(fragCamera - fragPosition);
    float fog = 1.0 - exp(-pow(distance * lighting.fogDensity, 2.0));
    color = mix(color, sky(-toCamera), fog);

    color = vec3(1.0) - exp(-color * 1.35);
    outColor = vec4(color, 1.0 - lighting.transparency);
}
