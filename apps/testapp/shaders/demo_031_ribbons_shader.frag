#version 450

// A texture in the node's colour, with Blinn-Phong lighting from one directional light. Used
// with demo 4's vertex shader.

layout(binding = 1) uniform sampler2D texSampler;

layout(binding = 2) uniform Lighting {
    // Direction towards the light, in world space (need not be normalized). Set on the scene's
    // root node, so every node inherits it.
    vec3 light;
    // The ribbon's colour, set on its node.
    vec3 color;
    // From the material: how sharp the highlight is (higher = smaller, sharper) ...
    float shininess;
    // ... and how bright it is (0 = no highlight).
    float specularStrength;
} lighting;

layout(location = 0) in vec3 fragNormal;
layout(location = 1) in vec2 fragTexCoord;
layout(location = 2) in vec3 fragPosition;
layout(location = 3) in vec3 fragCamera;

layout(location = 0) out vec4 outColor;

const float AMBIENT = 0.12;

void main() {
    vec3 normal = normalize(fragNormal);
    vec3 light = normalize(lighting.light);
    vec3 toCamera = normalize(fragCamera - fragPosition);

    float diffuse = max(dot(normal, light), 0.0);
    vec3 halfway = normalize(light + toCamera);
    float specular = diffuse > 0.0
        ? pow(max(dot(normal, halfway), 0.0), lighting.shininess) * lighting.specularStrength
        : 0.0;

    vec3 color = texture(texSampler, fragTexCoord).rgb * lighting.color;
    outColor = vec4(color * (AMBIENT + diffuse) + vec3(specular), 1.0);
}
