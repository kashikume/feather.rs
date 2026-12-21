#version 450

// A flat, possibly see-through colour: the panel behind the text, and the buttons. The colour
// is per instance (see the vertex shader).

layout(location = 0) flat in vec4 fragColor;

layout(location = 0) out vec4 outColor;

void main() {
    outColor = fragColor;
}
