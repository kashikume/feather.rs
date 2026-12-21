#version 450

// Test shader: an instance block that isn't `readonly` is refused.

struct Instance {
    mat4 model;
};

layout(std430, set = 0, binding = 0) buffer Instances {
    Instance instances[];
};

layout(location = 0) in vec3 inPosition;

void main() {
    gl_Position = instances[gl_InstanceIndex].model * vec4(inPosition, 1.0);
}
