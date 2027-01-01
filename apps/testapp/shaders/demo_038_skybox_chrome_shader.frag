#version 450

// The chrome ball: the sky in the direction the ball reflects, and the floor where it is in the
// way (only its plate, computed; the other things aren't in the reflection).

layout(binding = 1) uniform samplerCube sky;

layout(binding = 2) uniform Chrome {
    // What the metal takes from each colour.
    vec3 tint;
    // The floor's colour, as it looks in the sun, and half the length of its sides (its top is at
    // z = 0, its middle at the origin).
    vec3 floorColor;
    float floorHalfSize;
} chrome;

layout(location = 0) in vec3 fragNormal;
layout(location = 1) in vec3 fragPosition;
layout(location = 2) in vec3 fragCamera;

layout(location = 0) out vec4 outColor;

void main() {
    vec3 normal = normalize(fragNormal);
    vec3 incoming = normalize(fragPosition - fragCamera);
    vec3 direction = reflect(incoming, normal);
    vec3 color = texture(sky, direction.xzy).rgb;
    if (direction.z < 0.0) {
        vec2 hit = abs(fragPosition.xy - direction.xy * fragPosition.z / direction.z);
        float beyond = max(hit.x, hit.y) - chrome.floorHalfSize;
        float width = max(fwidth(beyond), 1e-4);
        color = mix(chrome.floorColor, color, clamp(beyond / width + 0.5, 0.0, 1.0));
    }
    // Metal reflects nearly everything at a grazing angle.
    float grazing = pow(1.0 - max(dot(-incoming, normal), 0.0), 5.0);
    outColor = vec4(color * mix(chrome.tint, vec3(1.0), grazing), 1.0);
}
