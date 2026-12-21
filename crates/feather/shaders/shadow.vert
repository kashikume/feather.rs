#version 450

// The engine's shadow pass: draws shadow casters from the shadow light into the shadow map,
// depth only (there is no fragment shader). Casters with the same mesh are drawn together, as
// instances: each instance's model matrix comes from `models`.

layout(push_constant) uniform Shadow {
    // The scene's shadow light: projection x view.
    mat4 lightViewProj;
} shadow;

// The casters' global transforms, one per instance.
layout(std430, set = 0, binding = 0) readonly buffer Models {
    mat4 models[];
};

layout(location = 0) in vec3 inPosition;

void main() {
    gl_Position = shadow.lightViewProj * models[gl_InstanceIndex] * vec4(inPosition, 1.0);
}
