#version 450

// Demo 26: a building's window with a room behind it, by interior mapping. The pane is flat and
// opaque; for every pixel the view ray goes on into a virtual room behind it (as wide as the
// bay, as high as the floor, `roomDepth` deep), and the face it meets (the back wall, a side
// wall, the floor or the ceiling; or the furniture standing halfway in) is sampled from the
// rooms texture: one row per room type, one column per face (see tools/building_interiors.py).
// Which room, its colours, whether it is lit and whether blinds are down come from a hash of
// the bay's place in the world, so each window keeps its room. The frame comes from the style's
// window texture (alpha 1 on the frame); the glass reflects the sky as the city shader does.
//
// The texture coordinates are the facade's: the place in the bay (the fraction of `u`) and the
// floor's number from the top plus the place in it (`v`, down). The whole part of `u` says
// whether the bay is at a corner of the building (1: the corner on its left, seen from
// outside; 2: on its right) with a window round the corner: then the room is a corner room,
// one box behind both windows (as wide as the bay each way), traced the same from either, with
// the other window in its side wall (the sky seen through it).

layout(binding = 1) uniform sampler2D frameMap;
layout(binding = 2) uniform sampler2D roomsMap;
layout(binding = 3) uniform sampler2D shadowMap;

// The two textures' rectangles in the packed atlas (filled by the engine).
layout(binding = 4) uniform TextureRects {
    float frameUmin;
    float frameUmax;
    float frameVmin;
    float frameVmax;
    float roomsUmin;
    float roomsUmax;
    float roomsVmin;
    float roomsVmax;
} rects;

layout(binding = 5) uniform Lighting {
    vec3 sunDirection;
    vec3 sunColor;
    vec3 skyColor;
    vec3 horizonColor;
    vec3 groundColor;
    float fogDensity;
    float shininess;
    float specularStrength;
    // The style's window opening within a bay and floor (facade texture coordinates).
    float windowU0;
    float windowU1;
    float windowV0;
    float windowV1;
    // How many of the style's rooms are offices (the rest are flats; shops on the ground floor).
    float officeShare;
    float roomDepth;
    // Past this distance the rooms fade to `roomAverage`, and aren't traced.
    float roomsFar;
    vec3 roomAverage;
    // How far the pane is set back into the wall.
    float windowDepth;
} lighting;

layout(location = 0) in vec3 fragNormal;
layout(location = 1) in vec3 fragPosition;
layout(location = 2) in vec2 fragTexCoord;
layout(location = 3) in vec4 fragLightSpace;
layout(location = 4) in vec3 fragCamera;
// Per node (see the vertex shader's instances).
layout(location = 5) flat in vec3 fragTint;
layout(location = 6) flat in float fragReflectivity;
layout(location = 7) flat in vec3 fragEmissive;
layout(location = 8) flat in float fragTransparency;

layout(location = 0) out vec4 outColor;

const float BAY = 3.0;
const float FLOOR = 3.5;
const float FACES = 5.0;
const float ROWS = 8.0;
const int BACK = 0;
const int SIDE = 1;
const int FLOOR_FACE = 2;
const int CEILING = 3;
const int FURNITURE = 4;
const int OFFICE = 0;
const int LIVING = 1;
const int BEDROOM = 2;
const int KITCHEN = 3;
const int STAIRWELL = 4;
const int EMPTY = 5;
const int SHOP = 6;

vec3 sky(vec3 d) {
    float h = d.z;
    vec3 c = h > 0.0
        ? mix(lighting.horizonColor, lighting.skyColor, pow(h, 0.45))
        : mix(lighting.horizonColor, lighting.groundColor, pow(min(-h * 4.0, 1.0), 0.7));
    float sun = max(dot(d, normalize(lighting.sunDirection)), 0.0);
    return c + lighting.sunColor * (pow(sun, 600.0) * 8.0 + pow(sun, 12.0) * 0.18);
}

float sunlight(vec3 normal, vec3 sunDir) {
    vec3 p = fragLightSpace.xyz / fragLightSpace.w;
    vec2 uv = p.xy * 0.5 + 0.5;
    if (p.z >= 1.0 || any(lessThan(uv, vec2(0.0))) || any(greaterThan(uv, vec2(1.0)))) {
        return 1.0;
    }
    float slope = 1.0 - max(dot(normal, sunDir), 0.0);
    float bias = 0.00025 + 0.0012 * slope;
    vec2 texel = 1.0 / vec2(textureSize(shadowMap, 0));
    float lit = 0.0;
    for (int x = -1; x <= 1; x++) {
        for (int y = -1; y <= 1; y++) {
            lit += p.z - bias <= texture(shadowMap, uv + vec2(x, y) * texel).r ? 1.0 : 0.0;
        }
    }
    return lit / 9.0;
}

uint hash(uint x) {
    x ^= x >> 16;
    x *= 0x7feb352du;
    x ^= x >> 15;
    x *= 0x846ca68bu;
    x ^= x >> 16;
    return x;
}

// The `k`th random number in 0..1 of the room `seed`.
float random(uint seed, uint k) {
    return float(hash(seed + k * 0x9e3779b9u) & 0xffffu) / 65535.0;
}

// The room texture's face `face` of room type `room`, at `uv` (0..1 over the face).
vec4 roomTexel(int room, int face, vec2 uv, vec2 gx, vec2 gy) {
    vec2 size = vec2(rects.roomsUmax - rects.roomsUmin, rects.roomsVmax - rects.roomsVmin);
    vec2 tile = size / vec2(FACES, ROWS);
    // A texel and a half from the tile's edges, so filtering stays inside it.
    vec2 pad = 1.5 / (vec2(textureSize(roomsMap, 0)) * tile);
    uv = clamp(uv, pad, 1.0 - pad);
    vec2 at = vec2(rects.roomsUmin, rects.roomsVmin) + (vec2(float(face), float(room)) + uv) * tile;
    return textureGrad(roomsMap, at, gx * tile, gy * tile);
}

// Whether `at` (the place in a bay, `v` down) is in the window opening; `w`: where in it.
bool inWindow(vec2 at, out vec2 w) {
    w = (at - vec2(lighting.windowU0, lighting.windowV0))
        / vec2(lighting.windowU1 - lighting.windowU0, lighting.windowV1 - lighting.windowV0);
    return all(greaterThan(w, vec2(0.0))) && all(lessThan(w, vec2(1.0)));
}

// The blinds' colour at `w` (in the window), lit by `light`, if they are down that far.
bool blinds(vec2 w, float blind, vec3 light, out vec3 color) {
    if (w.y >= blind) {
        return false;
    }
    float slat = smoothstep(0.0, 0.25, fract(w.y * 28.0)) * 0.25 + 0.75;
    color = vec3(0.80, 0.77, 0.70) * slat * light;
    return true;
}

void main() {
    vec2 cell = floor(fragTexCoord);
    vec2 f = fragTexCoord - cell;
    vec3 n = normalize(fragNormal);
    vec3 toCamera = normalize(fragCamera - fragPosition);
    vec3 sunDir = normalize(lighting.sunDirection);
    float distance = length(fragCamera - fragPosition);

    // The frame, lit like the facade.
    vec2 windowSize = vec2(lighting.windowU1 - lighting.windowU0, lighting.windowV1 - lighting.windowV0);
    vec2 w = (f - vec2(lighting.windowU0, lighting.windowV0)) / windowSize;
    vec2 frameSize = vec2(rects.frameUmax - rects.frameUmin, rects.frameVmax - rects.frameVmin);
    vec2 framePad = 0.5 / (vec2(textureSize(frameMap, 0)) * frameSize);
    vec2 frameAt = vec2(rects.frameUmin, rects.frameVmin) + clamp(w, framePad, 1.0 - framePad) * frameSize;
    vec4 frame = textureGrad(frameMap, frameAt, dFdx(fragTexCoord) / windowSize * frameSize, dFdy(fragTexCoord) / windowSize * frameSize);

    float up = n.z * 0.5 + 0.5;
    vec3 ambient = mix(lighting.groundColor, lighting.skyColor, up) * 0.9;
    float street = mix(0.55, 1.0, clamp(fragPosition.z / 6.0, 0.0, 1.0));
    float diffuse = max(dot(n, sunDir), 0.0);
    float sun = diffuse > 0.0 ? sunlight(n, sunDir) : 0.0;
    vec3 halfway = normalize(sunDir + toCamera);
    float specular = pow(max(dot(n, halfway), 0.0), lighting.shininess) * lighting.specularStrength;
    vec3 frameColor = frame.rgb * fragTint * (ambient * street + lighting.sunColor * diffuse * sun);

    // The room: which one, from the bay's corner in the world.
    vec3 along = normalize(cross(vec3(0.0, 0.0, 1.0), n));
    vec3 corner = fragPosition - along * (f.x * BAY) - vec3(0.0, 0.0, (1.0 - f.y) * FLOOR);
    // A corner room's frame, the same from both its windows: from `origin` (where the two
    // panes' planes meet, on the floor) `ax` along the left-corner wall's window and `ny` out
    // of it; its rooms are `x` along `ax`, `y` into the building (from that wall's pane).
    int cornerKind = int(clamp(cell.x, 0.0, 2.0));
    float setBack = lighting.windowDepth;
    vec3 ax = along;
    vec3 ny = n;
    vec3 origin = corner;
    if (cornerKind == 1) {
        origin = corner + along * setBack;
    } else if (cornerKind == 2) {
        origin = corner + along * (BAY - setBack);
        ax = -n;
        ny = along;
    }
    ivec3 key = ivec3(floor((cornerKind == 0 ? corner : origin) * 2.0 + 0.5));
    uint seed = hash(uint(key.x) * 73856093u ^ uint(key.y) * 19349663u ^ uint(key.z) * 83492791u);
    bool ground = corner.z < 1.5;
    int room;
    if (ground && random(seed, 0u) < 0.6) {
        room = SHOP;
    } else if (random(seed, 1u) < lighting.officeShare) {
        room = OFFICE;
    } else {
        float r = random(seed, 2u);
        room = r < 0.3 ? LIVING : r < 0.55 ? BEDROOM : r < 0.75 ? KITCHEN : r < 0.87 ? STAIRWELL : EMPTY;
    }
    bool lit = room != EMPTY && random(seed, 3u) < (room == SHOP ? 0.8 : room == OFFICE ? 0.3 : 0.2);
    float blind = random(seed, 4u) < 0.25 && room != SHOP ? 0.15 + 0.75 * random(seed, 5u) : 0.0;
    bool mirrored = random(seed, 6u) < 0.5;
    vec3 wallTint = mix(vec3(1.0), vec3(random(seed, 7u), random(seed, 8u), random(seed, 9u)) * 0.6 + 0.55, 0.35);
    // Daylight from the window, or the room's own lamps.
    vec3 light = lit
        ? (room == SHOP ? vec3(1.25, 1.22, 1.15) : room == OFFICE ? vec3(1.05, 1.05, 1.0) : vec3(1.15, 0.92, 0.62))
        : mix(lighting.groundColor, lighting.skyColor, 0.5) * 0.9;

    vec3 roomColor;
    float near = 1.0 - smoothstep(lighting.roomsFar * 0.6, lighting.roomsFar, distance);
    vec3 farColor = lighting.roomAverage * wallTint * light * (lit ? 1.0 : 0.6);
    if (near > 0.0 && cornerKind != 0) {
        // The corner room: a box `side` by `side` by FLOOR, between the two panes' planes
        // (x = 0 and y = 0) and the inner walls; the ray starts on this window's pane.
        float side = BAY - setBack;
        vec3 view = -toCamera;
        vec3 d = vec3(dot(view, ax), -dot(view, ny), view.z);
        vec3 p = fragPosition - origin;
        p = vec3(dot(p, ax), -dot(p, ny), (1.0 - f.y) * FLOOR);
        if (cornerKind == 1) {
            p.y = 0.0;
            d.y = max(d.y, 1e-4);
        } else {
            p.x = 0.0;
            d.x = max(d.x, 1e-4);
        }
        vec3 size = vec3(side, side, FLOOR);
        vec3 far = vec3(
            d.x > 0.0 ? (size.x - p.x) / d.x : d.x < 0.0 ? -p.x / d.x : 1e9,
            d.y > 0.0 ? (size.y - p.y) / d.y : d.y < 0.0 ? -p.y / d.y : 1e9,
            d.z > 0.0 ? (size.z - p.z) / d.z : d.z < 0.0 ? -p.z / d.z : 1e9);
        float t = min(far.x, min(far.y, far.z));
        vec3 hit = p + d * t;
        vec2 gx = dFdx(fragTexCoord) * 1.5;
        vec2 gy = dFdy(fragTexCoord) * 1.5;
        float height = 1.0 - hit.z / size.z;
        vec3 surface;
        bool outside = false;
        if (t == far.x || t == far.y) {
            bool alongX = t == far.y;
            bool outer = alongX ? d.y < 0.0 : d.x < 0.0;
            // Across the wall: x on the walls at y = 0 and y = side, y on the others.
            float across = alongX ? hit.x : hit.y;
            if (outer) {
                // A pane's wall from inside: the left-corner wall's (y = 0) or the other's
                // (x = 0), its window as seen from outside the building at that place.
                vec2 at = vec2(alongX ? (across + setBack) / BAY : 1.0 - (across + setBack) / BAY, height);
                vec2 ww;
                if (inWindow(at, ww)) {
                    outside = true;
                    vec3 shade;
                    surface = blinds(ww, blind, lit ? light * 0.8 : ambient * 1.1, shade)
                        ? shade
                        : sky(view) * (view.z < 0.0 ? 0.7 : 1.0) / light;
                }
            }
            if (!outside) {
                vec4 texel = roomTexel(room, outer || !alongX ? SIDE : BACK, vec2(across / side, height), gx, gy);
                surface = texel.rgb * wallTint;
            }
        } else if (d.z < 0.0) {
            surface = roomTexel(room, FLOOR_FACE, hit.xy / side, gx, gy).rgb;
        } else {
            surface = roomTexel(room, CEILING, vec2(hit.x / side, 1.0 - hit.y / side), gx, gy).rgb;
        }
        // The furniture, along the wall across from the left-corner wall's window.
        float cardY = side * 0.8;
        float card = abs(d.y) > 1e-4 ? (cardY - p.y) / d.y : -1.0;
        if (card > 0.0 && card < t) {
            vec3 at = p + d * card;
            vec4 furniture = roomTexel(room, FURNITURE, vec2(at.x / side, 1.0 - at.z / size.z), gx, gy);
            if (furniture.a >= 0.5) {
                surface = furniture.rgb;
                hit = at;
                outside = false;
            }
        }
        // Daylight fades in from the nearer window; lamps light it evenly.
        float depth = min(hit.x, hit.y) / side;
        roomColor = outside ? surface * light : surface * light * (lit ? 1.0 : mix(1.0, 0.45, depth));
        roomColor = mix(farColor, roomColor, near);
    } else if (near > 0.0) {
        // The ray in the room's frame: x along the bay, y into the building, z up.
        vec3 view = -toCamera;
        vec3 d = vec3(dot(view, along), -dot(view, n), view.z);
        vec3 p = vec3(f.x * BAY, 0.0, (1.0 - f.y) * FLOOR);
        if (mirrored) {
            p.x = BAY - p.x;
            d.x = -d.x;
        }
        vec3 size = vec3(BAY, lighting.roomDepth, FLOOR);
        d.y = max(d.y, 1e-4);
        vec3 far = vec3(
            d.x > 0.0 ? (size.x - p.x) / d.x : d.x < 0.0 ? -p.x / d.x : 1e9,
            size.y / d.y,
            d.z > 0.0 ? (size.z - p.z) / d.z : d.z < 0.0 ? -p.z / d.z : 1e9);
        float t = min(far.x, min(far.y, far.z));
        vec3 hit = p + d * t;
        int face;
        vec2 uv;
        if (t == far.y) {
            face = BACK;
            uv = vec2(hit.x / size.x, 1.0 - hit.z / size.z);
        } else if (t == far.x) {
            face = SIDE;
            uv = vec2(hit.y / size.y, 1.0 - hit.z / size.z);
        } else if (d.z < 0.0) {
            face = FLOOR_FACE;
            uv = vec2(hit.x / size.x, hit.y / size.y);
        } else {
            face = CEILING;
            uv = vec2(hit.x / size.x, 1.0 - hit.y / size.y);
        }
        // Texture detail like the facade's, a little coarser for the room is behind the pane.
        vec2 gx = dFdx(fragTexCoord) * 1.5;
        vec2 gy = dFdy(fragTexCoord) * 1.5;
        vec4 texel = roomTexel(room, face, uv, gx, gy);
        vec3 surface = texel.rgb * (face == BACK || face == SIDE ? wallTint : vec3(1.0));
        // The furniture, halfway in, in front of whatever is behind it.
        float card = size.y * 0.55 / d.y;
        if (card < t) {
            vec3 at = p + d * card;
            vec4 furniture = roomTexel(room, FURNITURE, vec2(at.x / size.x, 1.0 - at.z / size.z), gx, gy);
            surface = mix(surface, furniture.rgb, step(0.5, furniture.a));
            hit = at;
        }
        // Daylight fades into the room; lamps light it evenly.
        float depth = hit.y / size.y;
        roomColor = surface * light * (lit ? 1.0 : mix(1.0, 0.45, depth));
        roomColor = mix(farColor, roomColor, near);
    } else {
        roomColor = farColor;
    }
    // Blinds, on the glass, down from the top of the window.
    vec3 shade;
    if (blinds(w, blind, lit ? light * 0.8 : ambient * 1.1, shade)) {
        roomColor = shade;
    }

    // The glass: a little darker than the room behind it, reflecting the sky as it turns away.
    vec3 r = reflect(-toCamera, n);
    float fresnel = mix(0.15, 1.0, pow(1.0 - max(dot(n, toCamera), 0.0), 4.0));
    vec3 reflection = sky(r) * (r.z < 0.0 ? sun * 0.6 + 0.4 : 1.0);
    vec3 glass = mix(roomColor * 0.85, reflection, clamp(fragReflectivity * fresnel, 0.0, 1.0))
        + lighting.sunColor * specular * sun;

    vec3 color = mix(glass, frameColor, frame.a) + fragEmissive;

    float fog = 1.0 - exp(-pow(distance * lighting.fogDensity, 2.0));
    color = mix(color, sky(-toCamera), fog);

    color = vec3(1.0) - exp(-color * 1.35);
    outColor = vec4(color, 1.0 - fragTransparency);
}
