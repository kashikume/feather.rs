#version 450

// Text in one colour: the font atlas's images are white, with the glyphs' coverage in alpha.
//
// The same shader draws both kinds of text (`TextMethod`): one-mesh text has the characters'
// rectangles of the atlas in its texture coordinates, and its material sets the rectangle to
// the whole atlas; glyph nodes draw the same square, each with its character's rectangle in
// its own uniforms. The scene file doesn't name these uniforms for the engine (`umin_uniform`
// ...), so the engine leaves them to the material and the nodes. The vertex shader maps the
// texture coordinates into the rectangle.

// The whole font atlas.
layout(binding = 1) uniform sampler2D font;

layout(location = 0) in vec2 fragTexCoord;
layout(location = 1) flat in vec4 fragColor;

layout(location = 0) out vec4 outColor;

void main() {
    float coverage = texture(font, fragTexCoord).a;
    outColor = vec4(fragColor.rgb, fragColor.a * coverage);
}
