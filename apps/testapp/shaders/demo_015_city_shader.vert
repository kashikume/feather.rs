#version 450

// Demos 15 and 26, the city (shaders `Lit` and `Window`): textured, shadowed objects from OBJ
// meshes and a PNG atlas.
//
// Instanced: the nodes drawn with one mesh and one material (people's limbs, benches, lamps,
// car parts) are drawn together, in one call. What differs between them is per instance, in
// `instances` below; the fragment shader gets it as `flat` inputs. The rest of the city's
// lighting (the sun, the sky, the fog) is the same for all of them and stays in its uniform
// block. See doc/scene-format.md, "Instanced shaders".

layout(binding = 0) uniform Camera {
    mat4 view;
    mat4 proj;
    // The sun's projection x view, for the shadow map (filled by the engine).
    mat4 lightViewProj;
} camera;

// One per node drawn, filled by the engine by name.
struct Instance {
    // The node's global transform (the scene file's `model_uniform`).
    mat4 model;
    // Set on nodes (shirts, paint, glass) or their materials, or inherited from `City`.
    vec3 tint;
    float reflectivity;
    vec3 emissive;
    // 0 for opaque surfaces; glass (drawn as transparent nodes) lets some of what is behind
    // show through.
    float transparency;
};
layout(std430, binding = 6) readonly buffer Instances {
    Instance instances[];
};

layout(location = 0) in vec3 inPosition;
layout(location = 1) in vec3 inNormal;
layout(location = 2) in vec2 inTexCoord;

layout(location = 0) out vec3 fragNormal;
layout(location = 1) out vec3 fragPosition;
layout(location = 2) out vec2 fragTexCoord;
layout(location = 3) out vec4 fragLightSpace;
layout(location = 4) out vec3 fragCamera;
layout(location = 5) flat out vec3 fragTint;
layout(location = 6) flat out float fragReflectivity;
layout(location = 7) flat out vec3 fragEmissive;
layout(location = 8) flat out float fragTransparency;

void main() {
    Instance inst = instances[gl_InstanceIndex];
    vec4 world = inst.model * vec4(inPosition, 1.0);
    gl_Position = camera.proj * camera.view * world;
    fragNormal = transpose(inverse(mat3(inst.model))) * inNormal;
    fragPosition = world.xyz;
    fragTexCoord = inTexCoord;
    fragLightSpace = camera.lightViewProj * world;
    fragCamera = inverse(camera.view)[3].xyz;
    fragTint = inst.tint;
    fragReflectivity = inst.reflectivity;
    fragEmissive = inst.emissive;
    fragTransparency = inst.transparency;
}
