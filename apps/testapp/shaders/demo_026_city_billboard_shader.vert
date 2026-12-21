#version 450

// Demo 26: a billboard (see the fragment shader). As the city's vertex shader, instanced: the
// billboards are drawn in one call, each with its own picture and brightness, which go to the
// fragment shader as `flat` inputs. See doc/scene-format.md, "Instanced shaders".

layout(binding = 0) uniform Camera {
    mat4 view;
    mat4 proj;
    // The sun's projection x view, for the shadow map (filled by the engine).
    mat4 lightViewProj;
} camera;

// One per billboard drawn, filled by the engine by name; the demo sets all but `model` on the
// billboard's node.
struct Instance {
    // The node's global transform (the shader's `model_uniform`).
    mat4 model;
    // The picture shown and the next one, wiped in from the left as `blend` goes from 0 to 1.
    float slide;
    float next;
    float blend;
    float brightness;
};
layout(std430, binding = 5) readonly buffer Instances {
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
layout(location = 5) flat out vec4 fragSlides;

void main() {
    Instance inst = instances[gl_InstanceIndex];
    vec4 world = inst.model * vec4(inPosition, 1.0);
    gl_Position = camera.proj * camera.view * world;
    fragNormal = transpose(inverse(mat3(inst.model))) * inNormal;
    fragPosition = world.xyz;
    fragTexCoord = inTexCoord;
    fragLightSpace = camera.lightViewProj * world;
    fragCamera = inverse(camera.view)[3].xyz;
    fragSlides = vec4(inst.slide, inst.next, inst.blend, inst.brightness);
}
