#version 450

// The pane of coloured glass, blended over what is behind it, the sky too; at a grazing angle it
// reflects the sky.

layout(binding = 1) uniform samplerCube sky;

layout(binding = 2) uniform Pane {
    vec3 tint;
    float transparency;
} pane;

layout(location = 0) in vec3 fragNormal;
layout(location = 1) in vec3 fragPosition;
layout(location = 2) in vec3 fragCamera;

layout(location = 0) out vec4 outColor;

void main() {
    vec3 normal = normalize(fragNormal);
    vec3 incoming = normalize(fragPosition - fragCamera);
    vec3 reflected = texture(sky, reflect(incoming, normal).xzy).rgb;
    float fresnel = 0.05 + 0.95 * pow(1.0 - max(dot(-incoming, normal), 0.0), 5.0);
    float alpha = mix(1.0 - pane.transparency, 1.0, fresnel);
    outColor = vec4(mix(pane.tint, reflected, fresnel / alpha), alpha);
}
