# feather.rs

A lightweight 3D engine written in Rust on top of the Vulkan API.

Targets Windows and Android, with other platforms possible later.

> **Status: early development.** The project is being turned from a Vulkan tutorial-style example
> into the basic parts of an engine. APIs, file layout and module names change often.

## Features

What works today:

- Vulkan renderer (via [`vulkanalia`](https://github.com/KyleMayes/vulkanalia)) with swapchain recreation on resize
- Windowing and event loop via [`winit`](https://github.com/rust-windowing/winit)
- Scene graph made of nodes with transforms, visibility, meshes and materials; every visible node
  with a mesh and a material is drawn
- Scene objects (meshes, nodes, atlases, shaders, materials) stored in the scene and referenced
  by handle
- Mesh builders: binary `.fmesh` meshes (made from OBJ files at build time by the mesh converter,
  every number kept exactly; about ten times faster to load than the OBJ and a tenth or less of
  its size, see [doc/fmesh-format.md](doc/fmesh-format.md)), Wavefront `.obj` loading (via
  `tobj`), procedural cuboids, subdivided planes, balls (UV spheres) and ribbons
  (strips through pairs of points, with computed normals)
- Atlases loaded from PNG (any color type, converted to 8-bit RGBA) or JPEG, with optional
  `.atlas` metadata naming their textures, or made from pixels generated in code (`Atlas::from_rgba`);
  sRGB colours or linear data (e.g. normal maps); textures are plain values taken from an atlas
- Shaders (SPIR-V) and materials (a shader, up to four textures and uniform values); each shader's uniform
  blocks, push constants and samplers are read from its SPIR-V, and each shader gets its own
  pipeline
- Uniforms on materials and nodes, inherited down the scene graph
- Assets loaded through a platform-specific `AssetsProvider`
- The app's own files, kept between runs, through a `StorageProvider` (the user's local
  application data on Windows, the app's internal storage on Android)
- Scenes described in JSON files, with objects referring to each other by name
- Cameras, perspective or orthographic (flat, for 2D scenes), switchable at run time; a scene
  holds any number of cameras, from code or its JSON file, and is drawn through its active one
- Several scenes drawn together, one over the other, each through its active camera (e.g. a 2D
  overlay over a 3D scene)
- Scenes drawn into textures every frame (scene textures, with multisampling and mipmaps),
  shown by another scene like any texture (e.g. a screen showing a live scene)
- Mirrors: a flat, rectangular glass shows the scene it stands in, live, drawn once more only
  while the glass is seen (`Scene::add_mirror`, or `mirrors` in a scene file); mirrors show each
  other, endlessly when they face each other
- Picking: the node whose mesh is seen at a point of the window, with the place that was hit
  (`Scene::pick`), or what any other ray meets (`Scene::raycast`)
- Clipping: a node with everything below it drawn only inside a rectangle (`Node::set_clip`, or
  `clip` in a scene file); in `feather-ui`, a widget that cuts what it holds, for the mouse too
- Levels of detail: a mesh drawn as simpler ones when it is far from the camera, and not at all
  farther still (`Scene::mesh_add_lod`, `Scene::mesh_hide_from`, or `lods` in a scene file)
- Atlases uploaded with mipmaps; each texture of a material passes its UV rectangle to the
  shader (four `float` uniforms named for its sampler)
- Atlases built from `.atlist` image lists by the atlas creator during the build, and font
  atlases rendered from Windows fonts described in `.font` files
- Transparent nodes, alpha-blended; draws sorted: opaque nodes by shader, then skies, then
  transparent nodes back to front
- Skies: a node drawn around the eye, infinitely far away (`Node::set_sky`, or `sky` in a scene
  file), with any shader; and cube maps (`Atlas::new_cube_map`), for a sky of six pictures and for
  what reflects it, see [Sky](#sky)
- Text from font atlases made by the font creator: laid out (alignment including justified,
  several lines, word wrapping, in the XY or XZ plane) into one mesh per text or a node per character, updated when the text changes
  (`TextBuilder`, `Text`)
- Nodes and meshes removable while the scene is shown (`Scene::remove_node`,
  `Scene::remove_mesh`); mesh GPU buffers are released with their last mesh
- Skeletal animation (rigid): bones are scene nodes (`Skeleton`), moved by looping keyframe
  clips loaded from JSON (`AnimationClip`)
- Animations: slides with easing and perpetual animations, owned by the scene and advanced by
  the engine every frame (`Scene::add_animation`, `SlideAnimation`, `PerpetualAnimation`,
  `Easing`), including the scene's cameras, or by a standalone `Animator` for anything else
- Shadows: a directional light per scene draws the shadow casters into a shadow map before each
  frame, and shaders sample it (`ShadowLight`, `Node::set_casts_shadow`); casters with the same
  mesh are drawn together (instanced)
- Instancing: a shader that reads its per-node values from an instance block (a `readonly`
  storage buffer indexed by `gl_InstanceIndex`) has nodes with the same mesh and material drawn
  in one call; uniform blocks that hold the same values for many nodes are packed once
- Mouse input (moves, buttons, wheel) and the window's size passed to the app; on Android,
  touches as the mouse (one finger at a time), and a connected mouse as on Windows (not tried on
  a device yet); the app can tell the two apart (`FeatherApp::on_pointer_kind`)
- Typed text (`FeatherApp::on_text_input`, `textinput`): characters as the keyboard layout makes them, and, on Android,
  the on-screen keyboard with its suggestions, see [Text input](#text-input); keys held down repeat
  (`FeatherApp::on_key_repeated`)
- Clicks told from drags, double clicks, and a finger held still as the right click
  (`FeatherApp::on_click`, `Click`)
- Zoom, one call for both platforms (`FeatherApp::on_zoom`, `Zoom`): the mouse wheel on Windows,
  two fingers pinching on Android, with the point to zoom about (the pointer, or midway between
  the fingers), the factor, and the gesture's phase (started, changed, ended)
- Android: the same apps run on phones (GameActivity, through winit), with assets read from the
  APK, logs in logcat, the window's surface released and recreated as the app goes to the
  background and back, and back to leave; see [doc/android.md](doc/android.md)
- A UI library, `feather-ui` (after the C++ engine's `featherui`): a hud drawn in a scene of its
  own, with layouts, labels, buttons and scrollbars, laid out in the window and fed the mouse;
  areas and long lists scrolled by finger, wheel and scrollbar, see [Scrolling](#scrolling); popups and
  modal dialogs, see [Popups and dialogs](#popups-and-dialogs); menus as a popup, a panel for touch and a menu
  bar, see [Menus](#menus)
- Sound, `feather-audio`: several sounds (WAV, MP3) mixed at once, each through its own effects
  first, built in (slowing down without changing the pitch, a low pass) or the app's; on Windows
  and Android, see [Sound](#sound)
- File dialogs, `feather-files`: open, save and choose a folder with the system's own dialogs, on
  Windows and Android, and access to what was chosen that outlasts a restart, see
  [Files the user chooses](#files-the-user-chooses)
- MSAA (4× by default; the app can choose the sample count and turn on sample-rate shading
  with `FeatherApp::render_settings`; with 1 sample the window is drawn straight into the
  swapchain image, with no resolve)
- Vulkan validation layers turned on automatically in debug builds

> The renderer draws every visible node that has a mesh and a material, with the material's
> shader and texture, and the node's uniforms. An app can draw several scenes, one over the
> other, each through its active camera. See
> [doc/archive](doc/archive/done-node-uniforms-rendering.md) for how it was built and
> [doc/todo](doc/todo/node-uniforms-rendering.md) for known limitations.

## Requirements

- **Rust** (stable, edition 2021): <https://rustup.rs>
- **Vulkan SDK**: <https://vulkan.lunarg.com>. You need it for:
  - `glslc`, which the build uses to compile the GLSL shaders to SPIR-V
  - `VK_LAYER_KHRONOS_validation`, which debug builds **require**. Without it, start-up fails with
    `Validation layer requested but not supported.`
- A GPU and driver that support Vulkan
- On Windows, the Windows SDK's resource compiler (`rc.exe`), which comes with the MSVC build
  tools Rust needs: the test app's build compiles its icon into `testapp.exe` with it
- For Android: the Android SDK and NDK, a JDK, the `aarch64-linux-android` Rust target and
  `cargo-ndk`, and a phone with Vulkan; see [doc/android.md](doc/android.md#setup)

## Building

```powershell
cargo run              # debug build, validation layers on
cargo run --release    # release build, validation layers off
cargo run -- 1         # start with demo 1
cargo run -- 1 /touch  # the same, with the mouse as a finger
cargo run -- 1 /touch /scale:2.625  # and with the sizes of a phone
cargo test --workspace # unit tests of every crate (plain `cargo test` tests only the test app)
cargo run -p atlas-creator -- --help   # run a tool
```

The repository is a Cargo workspace. `cargo run` and `cargo build` at the root work on the test
app (`default-members`); use `-p <package>` or `--workspace` for the others.

The development app (`apps/testapp`) opens a 1024×768 window and shows one demo at a time. The
command line arguments, in any order, are the number of the demo to start with (default: the one shown last
time), `/touch`, with which the demos have their touch interface and the mouse
[acts as a finger](#the-mouse-as-a-finger), and `/scale:2.5`, which sets the [scale factor](#the-screen) (0.25 to 8) in
place of the screen's; demo 36 and the panels of demo 40 follow it, the others fit the window's height. Git Bash makes paths of them: write `//touch` and `//scale:2.5` there. The **left** and
**right** arrow keys, or the **<** and **>** buttons on the window's left and right edges, switch
to the previous and next demo; after the last demo comes the first. Over every demo, the bottom
left corner shows the demo's number and name, the frame rate, and what the engine draws per frame
(the time taken to collect the draws, then per scene, the demo's and the HUD's own: main-pass
draws, i.e. nodes drawn, nodes culled as out of view and shadow draws, and the scene's nodes,
meshes, mesh buffers and atlases; then the triangles drawn, all scenes together, and into the
shadow maps; then where the frame's CPU time goes, in ms: the app's update,
preparing the scenes, syncing the GPU state, waiting for the GPU or the display, walking the nodes,
sorting, packing uniforms, uploading them, recording and presenting; and where an earlier frame's
GPU time went: the shadow passes, the texture scenes and the main pass, when the GPU has
timestamps; from `FeatherApp::on_frame_stats`, `FrameStats::timings` and `FrameStats::gpu`). All
are the app's own HUD
(`apps/testapp/src/testapp/testapp_hud.rs`), made with [`feather-ui`](#ui) and drawn after the
demo's scenes, so it shows in full screen too. It takes the mouse first; demos get what it
doesn't take. **H** hides it (and shows it again), e.g. for screenshots; while hidden, the mouse
goes to the demo alone.

| Demo | Name        | What it shows                                                        |
| ---- | ----------- | -------------------------------------------------------------------- |
| 0    | Viking room | A model with a texture, loaded from a [scene file](#scene-files)     |
| 1    | Cuboid      | A textured cuboid from its scene file: a node spun in code holds a node scaled in the file |
| 2    | Atlas       | 16 still plates in a 4×4 grid, each showing one texture of an atlas built from 16 images |
| 3    | Waving atlas | The same plates waving in the wind, bent by the vertex shader       |
| 4    | Lit cuboid  | The tumbling cuboid of demo 1 with diffuse and specular lighting, from the direction in the `light` uniform set on the scene's root node |
| 5    | Globe       | A world map on a ball, spinning around its tilted axis while drifting along an oval path, with a cratered moon going around it; both lit by a strong light from the side: a dark night side, a highlight on water only and a glowing atmosphere on the globe |
| 6    | Vases       | 12 vases of 3 shapes (generated OBJ files with thick walls) in different sizes and colours on a turning floor plate; some opaque, some see-through glass, all from the scene file |
| 7    | Walker      | A textured person walking in a circle: body parts hang from bones, moved by a walk-cycle animation clip |
| 8    | Spider      | A textured spider walking in a circle with the same bone system: 8 legs of 4 bones each, in the alternating tetrapod gait |
| 9    | Text        | Text in two fonts (Segoe UI and Segoe UI Bold, made with the font creator): a title changing colour, lines aligned left, centred and right, Polish, German and Spanish letters, a clock updated ten times a second, a line whose letters (a node each) bob in a wave in their own colours, and text lying on a turning floor |
| 10   | Crawl       | An endless crawl: made-up episodes (number, title, justified paragraphs) sliding away over a twinkling star field and fading out towards the horizon; each episode is added when there is room and removed once it is gone |
| 11   | Overlay     | Two scenes together: demo 0's spinning room behind, and in front a 2D overlay seen by an orthographic camera, with see-through panels, text and the room's texture as an image, which slide and fade in at the start with eased scene animations |
| 12   | Simple shadow | A human figure (a generated mesh) standing on a floor, casting its shadow from a fixed light; nothing moves, the shader takes one shadow-map sample |
| 13   | Shadows     | A sun going round the sky over a ring of stone pillars, a spinning golden cube on a pedestal and bouncing balls; their soft-edged shadows turn and stretch with it |
| 14   | City        | A busy city a camera glides through, with cuts to a second camera above an intersection (a scene animation switching the active camera): 5 x 5 blocks of buildings in four styles, streets with lanes, crosswalks and traffic lights, trees, lamps and a park; over 100 cars stopping at red lights and keeping their distance, over 100 people walking (on bones, knees bending and feet rolling, see [The city's people](#the-citys-people)); everything textured (textures painted in code, no image files) and casting shadows from the afternoon sun, with sky reflections on glass and fog into a sky dome |
| 15   | City (assets) | The same city as demo 14, but every model is an OBJ and every texture is a PNG packed into an atlas at build time (`tools/generate_demo_015_city_assets.py`); denser geometry (recessed windows, richer people and trees); eight low-poly vehicles (cars, a van, a bus, trucks) imported from one OBJ, with a generated texture and per-car paint. A tap or click switches cameras: through the streets, above a crossroads, chasing a car, circling above the city |
| 16   | Bouncing balls (shadows) | Balls dropping onto a floor plate, bouncing off its edge and out of the screen, in a loop, casting real shadows into a shadow map; no textures, every object has its own `color` uniform |
| 17   | Vases (shadows) | Demo 6 again, with real shadows: the vases, glass included, cast onto the turning floor |
| 18   | Walker (shadows) | Demo 7 again, with real shadows: the walking person's body casts onto the floor, with no shadow disc |
| 19   | Spider (shadows) | Demo 8 again, with real shadows: the spider's body and legs cast onto the floor, with no shadow disc |
| 20   | Animation   | A lane per kind of easing with a cube sliding across, round after round (in, out, in-out); a cube spinning forever; a cube fading in and out, then removed and replaced; the scene's camera dollying in and swaying |
| 21   | Scrolling   | A list of 80 lines of text with a vertical and a horizontal scrollbar, made with `feather-ui`: drag the knobs, click the tracks to page, turn the wheel, or drag the list with a finger; the scrollbars hide when everything fits. The list is in a `ScrollArea`, which clips: lines and letters are cut at the view's edges. Every third line has a button, `Mark`, that colours the line; cut in half at an edge, it lights up and can be clicked only where it is seen. See [Clipping](#clipping) |
| 22   | Tennis ball | A tennis ball turning under a light from the side: a material with two textures, the felt's colours and a normal map (a linear atlas) that gives the seam its groove and the felt its fuzz, with the tangent frame computed in the fragment shader. Both images are made by `tools/scripts/make_tennis_ball_textures.py` |
| 23   | Drive-in    | A drive-in cinema at night: two of the city's cars parked before a big screen that shows demo 0's turning room, live: the room's scene is drawn into a scene texture every frame. The screen lights the lot and the cars with the movie's average colour (the texture's smallest mipmap); the camera sways behind the cars |
| 24   | Drive-in (spider) | The drive-in again, showing demo 19's walking spider with its shadow (the movie has its own shadow pass) on a canvas screen hanging from a beam and waving in the wind like demo 3's plates; its folds turn brighter or darker towards the projector |
| 25   | Zoom        | A flat map drawn in code (an island with a river, a city and fields), zoomed with `on_zoom`: the mouse wheel, or two fingers on Android, about the point under the pointer or between the fingers; drag to pan, double click or double tap to zoom in on a point. A ring marks the zoom centre during a gesture; when it ends the zoom eases to the next power of two (1x to 16x) in the gesture's direction. The caption shows the zoom |
| 26   | City benchmark | Demo 15's city as a load for measuring the engine: four load levels (Light; Medium, demo 15's city; Heavy, 2×2 tiles of it; Extreme, 3×3), shadows, culling and MSAA to switch, extras demo 15 doesn't have (benches and bins as separate nodes, billboards showing screenshots of other demos, changing picture every few seconds and brightness every frame, glass bus shelters, departure boards counting down, cars getting new nodes as they come back, people standing in twos and threes talking and waiting in the shelters, walkers stopping now and then at the shop windows), vehicles with see-through windows and a full interior (seats, dashboard, steering wheel, a driver and passengers; glass clear, tinted, privacy, green or mirrored, picked per car), rooms behind every building window (drawn by the shader, by interior mapping) and a few real shops, a free camera the user flies (`F`), and a repeatable run that measures each camera and writes a report. See [The city benchmark](#the-city-benchmark) |
| 27   | Instancing  | 64 × 64 cubes, each its own node with its own colour, rising and falling in a ripple, drawn in one call (up to 1,024 a call): the shortest example of an instanced shader (the model matrix and the colour in an instance block). `N` or a click turns instancing off and on; the picture stays the same, the HUD shows the draw calls. See [Instancing](#instancing) |
| 28   | Mirror      | Demo 18's person walking, with shadows, in front of a mirror: the glass shows the room from wherever the camera is, with a sign on the wall behind the camera reading backwards in it, and under the sign a second mirror, facing the first, so that they reflect each other again and again. The camera sways round the mirror and looks past its edge once on each side. The HUD has a `Texture` line for each mirror drawn. See [Mirrors](#mirrors) |
| 29   | Picking     | Vases, solid and glass, two boxes and a grille on a floor: a click or a tap turns the object under the pointer lighter and stands a red pin on the place that was hit, along the surface's normal; the HUD names the object and how far it is. The grille can be clicked between its bars, the floor can't be. Drag to turn the camera, `O` switches between perspective and a flat view. See [Picking](#picking) |
| 30   | Sound       | A guitar phrase playing over and over, with a line moving over its waveform where it is heard; a click on the waveform goes there. `-` and `+` slow it down to 20 % without changing its pitch, `L` turns a low pass on, `Space` pauses it. `1`–`4` play short sounds over it and over each other. Every key has a button too. Below, the mixer's numbers: voices, clipped samples, the longest mix and how much of its time it took, underruns. The sounds are made by `tools/make_sounds.py`. See [Sound](#sound) |
| 31   | Ribbons     | Strips built from pairs of points (`MeshBuilderRibbon`), textured and lit: on a board five like the tails Guitar Prompter gives to long notes (straight, a bend, a vibrato, a tremolo and a slide), and above them a waving pennant that ends in a point, its mesh built again for every frame. The arrow heads of the texture (made by `tools/scripts/make_ribbon_texture.py`) point from the first pair to the last |
| 32   | Files       | The system's file dialogs and the files they give. Buttons, or `1`–`8`: open a file, choose where to save one, choose a folder; play a sound, read again, write the saved file (in turn longer and shorter), make a file in the folder, forget everything. The text shows each file's name, size and beginning, and the folder's files, subfolders included, with the time it took. What was chosen is opened again at the next start. The marker on top moves on, and the sound plays, while a dialog is open on Windows. See [Files the user chooses](#files-the-user-chooses) |
| 33   | Cards       | A list of 1000 cards, as many in a row as have room, each with a text and a button that marks it: only the cards in view have widgets (`ScrollGrid`). Beside it a small board of 64 buttons that scrolls both ways (`ScrollArea`). Drag either with a finger and let go, turn the wheel, or use the scrollbars; a tap on a button clicks it, a finger that moves on from there scrolls. Buttons add a card on top, remove the first in view, go to card 500, and let the mouse drag too. With the keyboard: Tab goes to the cards, the arrows from card to card, and Enter marks one. See [Scrolling](#scrolling) |
| 34   | Stacks      | Layouts that place any number of widgets (`Stack`), in each other: a row of buttons, a row of three parts that share its width as 1 : 2 : 3, a form, and cards as wide as their titles that wrap again when the window is resized, in an area that scrolls as far as they go. A card's button puts it first; the buttons at the top add and remove cards and hide every third. See [Stacks](#stacks) |
| 35   | Buttons     | Every look of a `Button` side by side: normal, under the pointer, pressed, on and disabled. A toolbar of icons and a menu made from one table of commands, which says in every frame what each one's text and icon are, whether it is on and whether it can be clicked; the menu's texts start at the same place with and without an icon. `Enable the next` enables and disables the button beside it, and `Po polsku` changes the language, which the buttons' sizes follow. Below them contents at the left, in the middle, at the right, and a text too long for its button. See [Buttons](#buttons) |
| 36   | Display     | What the engine tells of the screen: the scale factor and the safe area's insets in numbers, the safe area outlined (what is outside it is red), and a square of 48 dp in each of its corners. Its units are density-independent pixels. See [The screen](#the-screen) |
| 37   | Text input  | A `TextField`, typed into with a physical or an on-screen keyboard: click or tap it, or press Tab. It shows the cursor, the selection and what the on-screen keyboard is composing (underlined), and stays above that keyboard; buttons start, stop, clear, replace, select and disable; the latest events are listed, each key with who took it, the UI or the app. While it types, the arrows and `H` are its own. See [Text fields](#text-fields) |
| 38   | Skybox      | A sky from six pictures (a cube map) around a plate with a chrome ball that reflects it, a pane of coloured glass it shows through, and a mirror that shows the sky behind the camera. Drag to go round the ball and to look up and down; it rests while nothing is dragged. The pictures are made by `tools/scripts/make_sky.py`. See [Sky](#sky) |
| 39   | Popups      | Popups and a modal dialog. The button at each edge opens a menu on its outer side, where there is no room, so it goes to the other one; the right mouse button opens it at the pointer. From the menu open a submenu and a list longer than the window, which scrolls. The dialog has a text field and buttons, dims what is behind it and stays above the on-screen keyboard; Esc is its `Cancel`. What opens and closes, and by whom, is listed. See [Popups and dialogs](#popups-and-dialogs) |
| 40   | Menus       | A menu bar, the same menus as a panel at the left or right edge with rows for a finger, and a popup menu by the right mouse button or a button. One submenu has 100 rows and opens at the checked one. F10 opens the bar's first menu. `Space` and `R` are the app's shortcuts and work while a menu is open, whose rows change at once. See [Menus](#menus) |
| 41   | Closing the window | Asking about unsaved changes before the window closes. Change the text and close the window: a dialog has `Save` and `Discard`, which end the app, and `Cancel` (Esc), which goes back. Saved, the window closes at once. Nothing asks on Android. See [Closing the window](#closing-the-window) |

Each demo is in its own file, `apps/testapp/src/testapp/demo_NNN_<name>.rs`, and its own
resources are named `demo_NNN_<name>_<kind>` (`scene`, `atlas`, `shader`, ...). Models and images
are shared: they are named after what they show, not after a demo, so any demo can use them:
meshes `apps/testapp/resources/<name>.obj` (e.g. `viking_room.obj`, `walker_thigh.obj`,
`city_bus.obj`), images used whole as atlases `resources/<name>.png` or `.jpg` (e.g. `earth.png`), and the
images packed into atlases `atlases/images/<subject>/<name>.png`. Demos are listed in `DEMOS` in
`apps/testapp/src/testapp/testapp.rs`.

Everything the app loads comes from the `assets/` directory next to the executable, so it can be
started from any directory.

### The city benchmark

Demo 26 is the standard load for measuring the engine (its plan:
[doc/archive/done-city-benchmark-plan.md](doc/archive/done-city-benchmark-plan.md)). A panel at the top shows the
load, the switches, how long the demo took to load, the last frames' times as a graph, and a
run's progress or results. Keys, or a right click (on a touch screen, a long press) for a menu with the same:

| Key | What it does |
| --- | ------------ |
| `L` | Next load level: Light, Medium (demo 15's city), Heavy (2×2 tiles of it, about 9,000 nodes; 13,500 with the interiors), Extreme (3×3, about 25,000; 36,000) |
| `S` | Next shadow setting: off, 1024, 2048, 4096 (demo 15's) |
| `C` | Culling on or off |
| `D` | Levels of detail on or off: simpler people from 25 and 60 m, the smallest parts not drawn from 120 m, whole people from 400 m |
| `X` | The extras on or off |
| `I` | The vehicles' interiors on (the default) or off |
| `W` | The rooms behind the buildings' windows, and the shops, on (the default) or off |
| `M` | MSAA 1 or 4, from the next start of the app (the engine reads it once) |
| `B` | Start a run, or stop the one going on (the other keys here do nothing during a run) |
| `F` | The free camera, or back to the camera before it |

A tap or click switches cameras, as in demo 15 (not during a run), with a fifth one after
`Above`: **the free camera** (`Free`), which the user flies through the city. It starts where the
camera before it was. While it is active `W` `S` fly it forward and back where it looks, `A` `D`
sideways, `E` (or `Space`) up, `Q` (or `Ctrl`) down, `Shift` four times as fast (8 m/s, 32);
those keys then don't change the settings (the menu still does). Dragging with the mouse or a
finger turns it (across the window's shorter side: half a turn); the wheel or a pinch flies it
forward and back. It flies through buildings, but stays between 1.6 m and 300 m up and within
100 m of the city's edge. Runs don't use it. Plan:
[doc/archive/done-free-camera-plan.md](doc/archive/done-free-camera-plan.md). A run creates the demo again,
so that every run starts from the same state, then advances the demo's clock 1/60 s per frame
whatever the wall clock does (so every run draws the same frames), on Windows with the frame rate
not capped at the display's (`FramePacing::Uncapped`; the rest of the time it is): 2 s of warm-up, then 10 s on
each camera. For each camera it measures the frame time (mean, p50, p95, p99, worst), the frame
rate, the engine's collect time, the demo's own update time, the draws, culled nodes and
shadow draws, their triangles (`triangles`, `shadow_triangles`), what the command buffers bound, and the split of the frame's CPU time
(`cpu_ms`, the engine's `FrameTimings`) and of the GPU's (`gpu_ms`, `GpuTimings`; none without
timestamps). The results are shown, logged, and written with the settings, the platform and
the load times to the app's storage as `bench/<unix time>_<level>.json`
(`%LOCALAPPDATA%\FeatherTestApp\bench\` on Windows; on Android see
[doc/android.md](doc/android.md#storage)). Measure release builds (`cargo run --release -- 26`). Measurements, with the commit and the hardware they were made on, are kept in
[doc/perf/](doc/perf): a note a measurement, named `<date>_<hhmm>_<commit>.md` (when the note was
made, so that several a day still sort by time), with the runs' reports in a folder of the same
name. The first: [2026-12-21_1519_bdbc861.md](doc/perf/2026-12-21_1519_bdbc861.md), Windows and
the Galaxy S25. `tools/perf_note.py` writes such a note from a set of Windows runs (the hardware read
with PowerShell), compared with an earlier one (`--baseline`).

The load level and switches are kept in `state.json` with the demo shown last.

**The vehicles' interiors.** With `I` on, each car is its body without the window faces, with
children: its interior (a lining inside the body, the floor, dashboard, seats, steering wheel,
...), seated people (a low-poly driver and passengers, about 1,000 triangles each: cars carry 1
to 4, the bus 6 to 25, drivers included) and its glass (front and rear, drawn transparent, in one of five
configurations picked at random per car). So a car is about 6 nodes instead of one, a third of
them transparent and sorted every frame. The meshes and `city_vehicles.json` (where people sit)
come from `tools/import_demo_015_city_vehicles.py` and `tools/vehicle_interiors.py`, demo 26's
scene file from `tools/generate_demo_015_city_assets.py`; demo 15 keeps its own vehicles. With
`I` off the cars are demo 15's, so a run compares with runs made before the interiors (reports
say `interiors` and `riders`). Plan: [doc/archive/done-car-interiors-plan.md](doc/archive/done-car-interiors-plan.md).

<a id="the-citys-people"></a>**The city's people.** In demos 14, 15 and 26 people walk on the engine's bones
([Bones and animation](#bones-and-animation)): a person is a root node (where they stand,
which way they face, their size) and 11 parts, each a bone: `Hips` (torso and head), and on
each side `Shoulder` (upper arm), `Elbow` (forearm and hand), `Hip` (thigh), `Knee` (shin) and
`Ankle` (foot); shared by the demos in `apps/testapp/src/testapp/walking.rs`. Their meshes are
demo 15's person cut at the joints (`person_torso` ... `person_foot`, from
`generate_demo_015_city_assets.py`; demo 14 makes the same in code). A walk clip
(`city_person_walk.json`) poses them, played by the distance walked, not the time: one cycle
(two steps) is 1.2 m for a person of scale 1, so the foot on the ground stays put. The clip is
worked out by `tools/make_person_clips.py`: where each foot is on the ground first (striking
with the heel, flat, rolling onto the toes, then swung forward), then the legs' angles from it
(two-bone inverse kinematics, the hip also rolling sideways as the hips sway and turn), the hips
as high as the legs allow; it checks the soles against the ground as the engine plays the clip
(they slide less than 1 cm). It also writes the standing and talking clips
(`city_person_stand.json`, `city_person_talk.json`). After changing it:

```powershell
python tools\make_person_clips.py
```

In demo 26, with the extras, there is more (`CityOptions::behaviours` and the extras): six in
ten walkers stop now and then (every 12 to 35 s) for 3 to 7 s, slowing down into the standing
clip, turn to look at the shop windows, then turn back and walk on; groups of two or three
stand and talk (one group a block, by the buildings: the walkers keep off that side of the
sidewalk) and one to three people wait in each bus shelter, facing the street. A person is 12
nodes instead of demo 15's 3 before (a body and two legs), so the people cost much more: on
Heavy, all cameras, 45 to 24 fps (twice the draws, 3 ms more update); see the plan:
[doc/archive/done-walking-people-plan.md](doc/archive/done-walking-people-plan.md).

**The billboards.** One of the extras: a panel on a pole on each side of every block (100 on
Medium), showing pictures: screenshots of 12 other demos, in `billboards.png` in the city atlas
(a 4 × 3 grid of 512 × 320). Each shows a picture for 6 to 10 s, then wipes in the next, in an
order of its own; its brightness pulses every frame (and goes off for a moment now and then), so
every billboard's uniforms change every frame. The pictures are drawn by
`demo_026_city_billboard_shader.frag`, lit from behind, not by the sun. To take the pictures
again (after a demo changed), with a release build:

```powershell
cargo build -p testapp --release
```

```powershell
powershell -ExecutionPolicy Bypass -File tools\capture_billboards.ps1
```

```powershell
python tools\make_billboards.py
```

The first starts the test app on each demo, hides the HUD (`H`) and captures the window's
drawing area into `target\billboards\` (leave the mouse and keyboard alone while it runs; the
app's `state.json` is put back afterwards); the second crops them to 16:10, scales and puts
them into `apps/testapp/atlases/images/city/billboards.png`. Plan:
[doc/archive/done-billboard-images-plan.md](doc/archive/done-billboard-images-plan.md).

**The buildings' rooms.** With `W` on, every window (about 20,000 a tile) shows a room behind it:
the panes are meshes of their own, drawn by `demo_026_city_window_shader.frag`, which goes on
with the view ray into a virtual room behind the pane (as wide as the bay, as high as the floor,
4 m deep) and samples the face it meets (back wall, side walls, floor, ceiling, and the furniture
halfway in) from `rooms.png` (*interior mapping*): no geometry and no nodes, only more work per
pixel of window. A hash of the window's place picks its room (office, living room, bedroom,
kitchen, stairwell, empty; a shop on the ground floor), colours, whether it is lit and whether
blinds are down; past 160 m the rooms fade to an average colour and aren't traced. At a
building's corner the two windows round it (in the same floor) look into one **corner room**, a
box as wide as the bay each way: the same room from either window, with the other window in its
side wall and the sky through it (the generator marks those panes in the whole part of their
`u`, only where both windows can be seen, not behind a neighbour). A few
ground-floor windows along the Street camera's routes (about 22 a tile) are real shops instead:
a room with shelves, goods, a counter and lights behind transparent glass, with a shopkeeper.
`tools/building_interiors.py` makes the textures, the shops and `city_shops.json`;
`tools/generate_demo_015_city_assets.py` the facades without panes and the panes alone (demo
15's facades stay as they were). With `W` off the buildings are demo 15's (reports say `rooms`
and `shopkeepers`). Plan: [doc/archive/done-building-interiors-plan.md](doc/archive/done-building-interiors-plan.md).

### Android

The test app also runs on Android phones, with touch as the mouse and back to leave. Its Android
project is in `apps/testapp/android`; with the phone connected for debugging:

```powershell
cd apps/testapp/android
.\gradlew.bat installDebug
adb shell am start -n com.kashikume.feather.testapp/.MainActivity
```

[doc/android.md](doc/android.md) covers the setup, building, logs and how an app is made to run
on Android.

### Shaders

The test app's `build.rs` compiles every shader in `apps/testapp/shaders/` (`.vert`, `.frag`,
`.comp`, `.geom`, `.tesc`, `.tese`) with `glslc` during `cargo build`, and recompiles whenever
anything there changes. Shaders are compiled without `-O`, also in release builds: optimization
strips the debug names the engine reads uniform names from. A compiled shader keeps its path
relative to `shaders/` and gets `.spv` added, so `shaders/demo_000_viking_room_shader.vert`
becomes `demo_000_viking_room_shader.vert.spv`. It is written to:

- the `assets/` directory next to the executable, where applications load it through the assets
  provider as `"demo_000_viking_room_shader.vert.spv"` (see [Assets](#assets)),
- `$OUT_DIR/shaders/`, for embedding with
  `include_bytes!(concat!(env!("OUT_DIR"), "/shaders/demo_000_viking_room_shader.vert.spv"))`.

The engine's own `build.rs` compiles its built-in shaders, from `crates/feather/shaders/` (the
shadow pass's), and the shaders its unit tests use, from `crates/feather/testdata/shaders/`. Both build scripts use the helpers in `crates/feather-build`,
which look for `glslc` in this order: the `GLSLC` environment variable, `$VULKAN_SDK/Bin/glslc`,
then `glslc` on `PATH`.

### Atlases

The test app's `build.rs` also packs the images listed in every `apps/testapp/atlases/<name>.atlist`
into an atlas, with the atlas creator (`tools/atlas-creator`, used as a library through
`feather_build::build_atlases`). An `.atlist` file lists PNG files, one per line, relative to the
list. The result is `<name>.png` (the atlas) and `<name>.atlas` (its metadata: one
`image-name x y width height` line per image, in pixels), copied to `assets/`. Each atlas gets the
smallest size from 64×32, 64×64, 128×64, ... that its images fit in, with a 1-pixel frame
around every image. The generated atlases are not in the repository, only the images and lists:
demo 2's are `apps/testapp/atlases/demo_002_atlas_atlas.atlist` and
`apps/testapp/atlases/images/plates/plate_01.png` ... `plate_16.png`.

Each atlas has its own list, but the images are kept once, in `apps/testapp/atlases/images/`, one
directory per subject (`plates`, `walker`, `spider`, `city`), and lists name them from there
(`images/plates/plate_01.png`): demo 3's list packs the same plates as demo 2's. A texture is named
after its image's file name without the directory (`plate_01`), so two subjects may each have a
`floor.png` (the walker's and the spider's differ), but one list shouldn't name both: their
textures would have the same name.

### Fonts

Font atlases are made entirely during the build: an `apps/testapp/atlases/<name>.font` file
describes one, and `build_atlases` renders the font's characters with the font creator
(`tools/font-creator`, used as a library) into `$OUT_DIR/atlases/<name>/`, lists them in
`$OUT_DIR/atlases/<name>.atlist` and packs them like any other atlas into `<name>.png` and
`<name>.atlas`. No character images are in the repository. Demo 9's regular font:

```
# Segoe UI, 64 pixels high, with the default characters.
font = Segoe UI
height = 64
```

`font` is a font installed in Windows, by its full name (`Arial Bold`), its file name in the
Windows font directory (`arialbd`) or a path; the build fails if it isn't found. Every image is
`height` pixels high (the font's ascent to descent, with the baseline at the same row in all of
them) and as wide as the character's advance, so images put side by side make the text. Images
are named by the character's code point (`65.png` for `A`), which becomes the texture name in
the `.atlas` file. The default characters are printable ASCII (with the space), Polish, German
and Spanish letters, typographic quotes and apostrophe, ellipsis, the non-breaking space and a
few symbols (`€ ° • § ·`); `chars = ...` replaces them and `add-chars = ...` adds to them.
Characters the font has no glyph for are skipped.

The font creator is also a command line tool, to look at the images or list the fonts:

```powershell
cargo run -p font-creator -- --list    # installed fonts
cargo run -p font-creator -- -f "Segoe UI Bold" -h 32 -o font -a font.atlist
```

### Meshes

The test app's `build.rs` converts every `apps/testapp/resources/<name>.obj` into
`$OUT_DIR/meshes/<name>.fmesh` with the mesh converter (`tools/mesh-converter`, used as a library
through `feather_build::build_meshes`), copied to `assets/`; the scene files load the `.fmesh`
files, and the OBJs aren't copied. Only the OBJs are in the repository. The converter keeps
every number of the OBJ exactly (each stream as integers with as many decimals as its most
precise number), merges identical vertices and flips V, so the mesh is the one
`MeshBuilderObjFile` would make. The data is deflated, except in Android builds (the APK
compresses its assets already). The format and the measurements behind these choices are in
[doc/fmesh-format.md](doc/fmesh-format.md).

The converter is also a command line tool, e.g. to look at a mesh's precision and sizes or to
compute normals for an OBJ without them:

```powershell
cargo run --release -p mesh-converter -- --help
cargo run --release -p mesh-converter -- apps/testapp/resources/city_sedan.obj out.fmesh --stats --check
cargo run --release -p mesh-converter -- model.obj --soft-normals --split --out-dir meshes
```

## Assets

The test app's `build.rs` copies everything in `apps/testapp/resources/` but the OBJ files to an
`assets/` directory next to the executable (e.g. `target/debug/assets/`), together with the
compiled shaders, the generated atlases and the meshes converted from the OBJs. It copies again whenever anything in `resources/` changes.

At runtime assets are read through the `AssetsProvider` trait, which has one implementation per
platform:

| Platform | Implementation          | Reads assets from                        |
| -------- | ----------------------- | ---------------------------------------- |
| Windows  | `WindowsAssetsProvider` | a directory relative to the executable   |
| Android  | `AndroidAssetsProvider` | the APK's assets                         |

`create_assets_provider` returns the provider for the current platform. Asset names are relative to
the assets root and use `/`, e.g. `"textures/wall.png"`.

```rust
let assets = create_assets_provider("assets")?;

let bytes = assets.get_asset("demo_000_viking_room_shader.vert.spv")?;
let mesh = MeshBuilderFmeshFile::new(&*assets, "viking_room.fmesh")?
    .build(&mut scene, Some("Room".to_string()))?;
let atlas = scene.create_atlas_from_image(&*assets, "viking_room.jpg", None, None, ColorSpace::Srgb)?;
let plates = scene.create_atlas_from_image(
    &*assets,
    "demo_002_atlas_atlas.png",
    Some("demo_002_atlas_atlas.atlas"),
    Some("Plates".to_string()),
    ColorSpace::Srgb,
)?;
```

Every atlas says what its pixels are (`ColorSpace`): `Srgb` for colours, as image files store
them, or `Linear` for data such as normal maps, which shaders must read as stored.

An image is a PNG or a JPEG, told apart by its content, not by its name. JPEG suits photo-like
images used whole: the viking room's texture is a fifth of its PNG. Images packed into an atlas
are PNG (the atlas creator reads nothing else), and normal maps should be: JPEG has no
transparency, smears colours across the borders of packed images, and its losses show in the
lighting. A JPEG's orientation and colour profile are ignored. `imagedecoder::decode_rgba` gives
the pixels of an image in memory, for an app that wants to change them first.

`MeshBuilderObjFile` reads an OBJ the same way. Atlases and meshes can also be built from bytes
already in memory (`Atlas::new_from_image_bytes`, `MeshBuilderFmeshFile::from_bytes`,
`MeshBuilderObjFile::from_bytes`).

## Storage

Assets are read-only. What the app writes and reads back, so that it is kept between runs (its
state, settings, saved games), goes through the `StorageProvider` trait, made by the platform's
entry point and given to the app like the assets:

| Platform | Made by                             | Files are in                                               |
| -------- | ----------------------------------- | ---------------------------------------------------------- |
| Windows  | `create_storage_provider("MyApp")`  | `%LOCALAPPDATA%\MyApp`, i.e. `C:\Users\<user>\AppData\Local\MyApp` |
| Android  | `DirStorageProvider::android(&app)` | the app's internal storage, `/data/data/<package>/files`   |

Both are a `DirStorageProvider` (`dirstorageprovider.rs`), which keeps plain files in a
directory; `DirStorageProvider::from_path(dir)` uses any directory. `MemoryStorageProvider` keeps
them in memory, for tests. Files the user chooses are another matter: see
[Files the user chooses](#files-the-user-chooses).

```rust
pub trait StorageProvider {
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>>;  // None: no such file
    fn write(&self, name: &str, data: &[u8]) -> Result<()>;  // replaces the file as a whole
    fn remove(&self, name: &str) -> Result<()>;             // no error when missing
    fn exists(&self, name: &str) -> Result<bool>;
    fn list(&self, dir: &str) -> Result<Vec<String>>;       // files in `dir` ("" = root), sorted
    fn get_base_dir(&self) -> Option<&Path>;                // the directory, for logs
}
```

Names are like asset names: relative, with `/`, e.g. `"state.json"` or `"saves/slot1.bin"`;
`..`, absolute names and names ending in `.tmp` are refused. A write goes to `<name>.tmp`,
flushed to disk, then renamed over `<name>`, so a crash or a power cut leaves the old file or the
new one, never half of each. Calls are synchronous: the storage is meant for small files.

`read_json` and `write_json` read and write any `serde` type:

```rust
#[derive(Serialize, Deserialize, Default)]
#[serde(default)] // files from older or newer versions still load
struct State {
    demo: Option<usize>,
}

let state: State = read_json(&*storage, "state.json")?.unwrap_or_default();
write_json(&*storage, "state.json", &State { demo: Some(7) })?;
```

When to save is the app's choice. On Android the process may be killed while in the background
without `on_destroy` being called, so save in `FeatherApp::on_suspended` (called when the app
goes to the background) as well as in `on_destroy`, or as soon as something changes. The test
app keeps the demo shown last in `state.json`, saved whenever the demo changes, and starts with
it when no demo is given on the command line. The same file keeps the demos' own settings
(`Demo::settings`, e.g. the city benchmark's load level) and the MSAA samples the app starts
with.

An app that returns its storage from `FeatherApp::storage` lets the engine keep its **pipeline
cache** there, in `feather/pipeline_cache.bin`: what the driver learned compiling the shaders'
pipelines, loaded when the engine starts and saved when the app is suspended and when it is
destroyed. The next start then creates pipelines from the cache instead of compiling them (demo
26 on Windows: its 10 pipelines in 1.4 ms instead of 123 ms). Data from another device or driver
is recognised by its header and not used. The test app returns its storage.

## Logging

Logging uses [`pretty_env_logger`](https://docs.rs/pretty_env_logger) and is controlled by `RUST_LOG`.
Validation layer messages also go to the log.

**PowerShell**

```powershell
$env:RUST_LOG="debug"   # or: error, warn, info, trace
cargo run
```

**Bash**

```bash
RUST_LOG=debug cargo run
```

`trace` is very verbose: it logs every frame callback.

## VS Code

`.vscode/` contains ready-made configurations. Recommended extensions are listed in
`.vscode/extensions.json`.

| Launch configuration          | What it does                                          |
| ----------------------------- | ----------------------------------------------------- |
| `Run feather-rs`              | `cargo run` with `RUST_LOG=debug`, no debugger        |
| `Run feather-rs (release)`    | `cargo run --release` with `RUST_LOG=info`            |
| `Debug feather-rs`            | builds, then attaches the MSVC debugger (`cppvsdbg`)  |
| `Debug feather-rs (release)`  | the same for the release build                        |

Tasks: `cargo build`, `cargo build --release`, `cargo run`, `cargo run --release`, `cargo fmt`.

## Project layout

```
Cargo.toml           workspace: members and shared dependency versions
crates/
  feather/           the engine (library crate `feather`)
    build.rs         compiles the engine's shaders in shaders/ and, for the unit tests, those in
                     testdata/shaders/
    shaders/         the engine's built-in shaders (the shadow pass)
    testdata/        small files used only by the unit tests
    src/             engine sources (lib.rs lists the modules):
    app.rs           Vulkan setup, main loop, frame rendering
    featherapp.rs    FeatherApp trait implemented by applications
    scene.rs         scene: owns all objects and the node graph
    scenefile.rs     loading a scene from a JSON file
    objdb.rs         handle-based object storage used by the scene
    node.rs          scene graph node (mesh, material, uniforms)
    mesh*.rs         meshes and mesh builders (.fmesh file, .obj file, cuboid, plane, sphere,
                     ribbon)
    atlas.rs, texture.rs
                     images with their .atlas metadata, and textures cut from them
    imagedecoder.rs  PNG and JPEG files decoded into pixels
    text.rs          text laid out with a font atlas into meshes, and nodes showing it
    gpuimage.rs      atlases uploaded to the GPU, and the texture sampler
    shader.rs, material.rs
                     SPIR-V shaders and materials
    shaderlayout.rs  uniform blocks, push constants and samplers read from a shader's SPIR-V
    uniform.rs, uniforms.rs, uniformname.rs
                     uniform values, named uniform lists and interned uniform names
    uniformdata.rs   packing uniform values into the bytes a shader reads
    assetsprovider.rs, windowsassetsprovider.rs
                     platform-independent asset access and its Windows implementation
    storageprovider.rs, dirstorageprovider.rs
                     the app's own files kept between runs, and their directory implementation
    camera.rs        cameras: perspective or orthographic
    display.rs, androiddisplay.rs
                     the screen's scale factor and safe area, and where Android's values come in
    textinput.rs, androidtext.rs
                     typed text, and where Android's keys and on-screen keyboard come in
    clip.rs          clips: turning a node's rectangle into the pixels it is drawn in
    shadow.rs, shadowpass.rs
                     shadow lights, and the shadow pass drawing casters into shadow maps
    mirror.rs        mirrors: how a glass reflects the scene
    lod.rs           levels of detail: which mesh is drawn at which distance
    sky.rs           skies: the matrices that put a node around the eye, infinitely far away
    scenetexture.rs  scene textures on the GPU: drawing texture scenes into them, and mipmaps
    instance.rs, physicaldevice.rs, logicaldevice.rs, swapchain.rs, pipeline.rs, ...
                     Vulkan object wrappers
  feather-ui/        the UI library (crate `feather_ui`): Hud, widgets (layouts, labels, buttons,
                     scrollbars); testdata/ holds the shaders its unit tests use
  feather-audio/     sound (crate `feather_audio`, doesn't depend on `feather`): decoding, voices,
                     effects, the mixer and its output
  feather-files/     file dialogs, and the files and folders the user chooses (crate
                     `feather_files`, doesn't depend on `feather`)
  feather-build/     build script helpers: compiling shaders with glslc, creating atlases,
                     converting meshes, copying assets
  feather-fmesh/     reading and writing .fmesh files (no Vulkan: used by the engine and the
                     mesh converter); testdata/ holds the format document's example
apps/
  testapp/           development application (binary `testapp`)
    src/main.rs      entry point: creates the window and starts the engine with TestApp
    src/testapp/     one file per demo, testapp.rs switches them, testapp_hud.rs is the HUD
                     over them
    shaders/         GLSL sources, compiled by build.rs
    atlases/         .atlist image lists and .font font descriptions, made into atlases by
                     build.rs; images/ holds the listed images, shared between the lists
    resources/       scene files, models (OBJ, converted into .fmesh) and images used whole,
                     copied to assets/ by build.rs; models and images are shared between demos
    icon/            the feather icon: feather.ico and testapp.rc (compiled into testapp.exe),
                     feather_256.png (the window's icon); made by
                     tools/scripts/make_feather_icon.py, as is the Android launcher icon
    build.rs         compiles shaders, builds atlases, converts meshes, copies assets next
                     to the executable and, on Windows, compiles the icon into it
tools/
  atlas-creator/     packs PNG images into an atlas: command line tool and library
  font-creator/      renders a Windows font's characters to PNG images and an .atlist: command
                     line tool and library
  mesh-converter/    converts OBJ files into .fmesh files: command line tool and library;
                     examples/measure.rs measures sizes and load times
doc/                 scene file and .fmesh formats, Android, and plans
```

To add a tool, create `tools/<name>/` with its own `Cargo.toml` (use `edition.workspace = true`
and `<dependency>.workspace = true` for dependencies listed in the root `Cargo.toml`). The
workspace picks it up automatically; run it with `cargo run -p <name>`. Tools should not depend
on the `feather` crate unless they need the engine: it requires the Vulkan SDK to build.

## Writing an application

To start an app of your own, step by step, from an empty directory to a turning feather on
Windows and Android, see the [tutorial](doc/tutorial/README.md).

An application implements the `FeatherApp` trait and gives the engine the scenes to render, each
drawn through its active camera:

```rust
pub trait FeatherApp {
    fn on_create(&mut self) -> Result<()>;
    fn on_render(&mut self) -> Result<()>;
    /// Before every frame: `time` is in seconds since the start (see "Frame pacing" below).
    fn on_update(&mut self, time: f32) -> Result<()>;
    /// Optional: called right before it with the same moment as an `Instant`, for what has a
    /// clock of its own, like a sound's position.
    fn on_frame_moment(&mut self, moment: Instant) {}
    fn on_destroy(&mut self);

    fn get_num_scenes_to_render(&self) -> usize;
    fn get_scene_to_render(&mut self, scene_index: usize) -> &mut Scene;

    /// Optional: called when a key is pressed, and when it is let go (also, for the keys
    /// still down, when the window loses the focus).
    fn on_key_pressed(&mut self, key: KeyCode) -> Result<()> { Ok(()) }
    fn on_key_released(&mut self, key: KeyCode) -> Result<()> { Ok(()) }
    /// Optional: a key passed to `on_key_pressed` is held down; comes as often as the system repeats it.
    fn on_key_repeated(&mut self, key: KeyCode) -> Result<()> { Ok(()) }
    /// Optional: what the user types, between `textinput::start` and `stop`; see "Text input" below.
    fn on_text_input(&mut self, input: &TextInput) -> Result<()> { Ok(()) }
    /// Optional: how many pixels of the window's bottom Android's on-screen keyboard covers.
    fn on_keyboard_area_changed(&mut self, height: u32) -> Result<()> { Ok(()) }

    /// Optional: the window's size in pixels, at startup and when it changes.
    fn on_resized(&mut self, width: u32, height: u32) -> Result<()> { Ok(()) }
    /// Optional: the screen's scale factor, the window's safe area and whether it is in full screen,
    /// before the first `on_resized` and when one of them changes; see "The screen" below.
    fn on_display_changed(&mut self, display: &Display) -> Result<()> { Ok(()) }

    /// Optional: the mouse, in window pixels from the top left corner, Y down.
    fn on_mouse_moved(&mut self, x: f32, y: f32) -> Result<()> { Ok(()) }
    fn on_mouse_left(&mut self) -> Result<()> { Ok(()) }
    fn on_mouse_button(&mut self, button: MouseButton, pressed: bool, x: f32, y: f32) -> Result<()> { Ok(()) }
    /// Optional: a press was released without having been dragged; see "Clicks" below.
    fn on_click(&mut self, click: Click) -> Result<()> { Ok(()) }
    fn on_mouse_wheel(&mut self, delta_x: f32, delta_y: f32, x: f32, y: f32) -> Result<()> { Ok(()) }
    /// A touch press turned into a pinch or, held still, into a right click, or the system took it
    /// over: end it without a click (no release follows).
    fn on_mouse_cancelled(&mut self) -> Result<()> { Ok(()) }

    /// Optional: zooming, the wheel (Windows) or a pinch (Android); see "Zoom" below.
    fn on_zoom(&mut self, zoom: Zoom) -> Result<()> { Ok(()) }

    /// Optional: the user closes the window; `false` keeps it open. See "Closing the window" below.
    fn on_close_requested(&mut self) -> Result<bool> { Ok(true) }

    /// Optional: the app goes to the background (Android; F9 in Windows debug builds). Save
    /// here what should survive: Android may end the process without `on_destroy`.
    fn on_suspended(&mut self) -> Result<()> { Ok(()) }
    /// ... and is back: go on with what was stopped there, e.g. sound.
    fn on_resumed(&mut self) -> Result<()> { Ok(()) }

    /// Optional: the window title. `None` leaves the title the window was created with.
    fn window_title(&self) -> Option<String> { None }

    /// Optional: where the engine keeps its pipeline cache between runs (see "Storage").
    fn storage(&self) -> Option<&dyn StorageProvider> { None }

    /// Optional: whether nodes of instanced shaders are drawn together, as instances of one
    /// draw call (on by default; read every frame).
    fn instancing(&self) -> bool { true }

    /// Optional: one frame per display refresh (the default), or as many as the GPU can.
    fn frame_pacing(&self) -> FramePacing { FramePacing::Display }

    /// Optional: when the next frame is needed (see "Resting").
    fn next_frame(&self) -> NextFrame { NextFrame::Now }
}
```

### The screen

`on_display_changed` tells the app what it needs for controls of a physical size that nothing covers:

- **`display.scale_factor`**: window pixels per density-independent pixel (dp), 1.0 at 96 dpi on Windows
  (100 % scaling) and at 160 dpi on Android. A finger hits 48 dp well: `48.0 * scale_factor` pixels.
- **`display.safe_area`**: how far the camera cutout, the screen's rounded corners and the system bars that are
  shown reach into the window from its `left`, `top`, `right` and `bottom`, in the pixels of `on_resized`.
  All zero on Windows. The on-screen keyboard (see [Text input](#text-input)) and the areas of the system's
  gestures aren't in it.
- **`display.full_screen`**: whether the window covers its screen, without a frame (see
  [Full screen](#full-screen)). Not when it is only maximized. On Android, false in a window,
  as in DeX, and in a split screen.

```rust
fn on_display_changed(&mut self, display: &Display) -> Result<()> {
    self.display = *display;
    self.lay_out()          // a Hud in dp: hud.set_scale(display.scale_factor)
}
fn on_resized(&mut self, width: u32, height: u32) -> Result<()> {
    self.size = (width, height);
    self.lay_out()
}
```

It is called once before the first `on_resized`, then whenever a value changed, always with all of them, and a
frame is drawn then, also when the app rests. When the size changes at the same moment, it can come before or
after that `on_resized`, so lay out in both. In the background it isn't called; what changed there is told when the
app is back.

The safe area is a rectangle whose own corners are inside the rounded ones: a corner of radius r moves both
its edges in by 0.29 r, or only one of them, by less, where the cutout has moved the other already
(`Insets::clear_corners` in `display.rs`). `feather-ui` doesn't know of it: the app sets its HUD's scale and margins.

`app::set_scale_factor(Some(2.625))` takes another scale factor in place of the system's, before `App::run` or while it
runs, e.g. to see a phone's sizes on Windows; `None` goes back. How far the pointer may move in a click follows it. The
window's size doesn't: a phone of 2340 × 1080 pixels at 2.625 is 891 × 411 dp, as is a window of 1337 × 617 pixels at 1.5.
Apps read a switch for it themselves, like the test app's `/scale:2.5`.

On Android the activity has to pass the insets and a new density on; without that the safe area is zero and the
scale factor stays what it was at the start. See [doc/android.md](doc/android.md#scale-factor-and-safe-area). Demo 36 shows all of it.

### Frame pacing

By default (`FramePacing::Display`) the engine draws one frame per refresh of the display the
window is on. For every frame it first waits until it can draw, and only then calls `on_update`, so
the calls come one refresh apart. Not all of them: a driver may hold a frame up for a moment (the
Adreno X1-85's does, by 20 to 40 ms, up to twice a second at 60 Hz) and let the next follow at once.
The display still shows both in turn, so the `time` passed to `on_update` leaves that out: it goes on
as evenly as the display (`frameclock.rs`), and stays close to the real time. Move things by `time`:
at a constant speed they look smooth, as long as a frame takes less than a refresh. A clock read in
`on_update`, and so `Voice::position`, still has those jerks. What follows a sound should ask for
`Voice::position_at(moment)`, with the moment `on_frame_moment` gave for this frame.

The picture is seen a little after its `on_update`: the frame waits for its turn on the display. On
Windows that is about two or three refreshes (33 to 50 ms at 60 Hz, worked out from the three
images the engine draws in turn, not measured), a refresh or two more than uncapped. Something that
follows a sound therefore trails what is heard by that much; to line them up, draw where the sound
will be then: `voice.position_at(moment)` plus that time (times the speed it is played at).

`FramePacing::Uncapped` draws as many frames as the GPU can, for benchmarks: demo 26 asks for it
during its runs on Windows. The updates then come unevenly, and what moves judders. The driver may
still have a limit: the Adreno X1-85's stops at two frames per refresh. `frame_pacing` is read
every frame, so an app can change it at any time.

### Resting

By default every refresh is drawn, also when the picture stands still. An app that says when it needs the
next frame lets the engine **rest** instead: nothing is drawn, `on_update` isn't called and the loop sleeps,
which saves battery and heat.

```rust
fn next_frame(&self) -> NextFrame {
    if self.playing || self.hud.needs_frame() {
        NextFrame::Now          // something moves
    } else {
        NextFrame::WhenNeeded   // or NextFrame::At(moment), e.g. for a clock
    }
}
```

It is asked after every frame. Whatever the answer, the engine draws:

- after input, a new size, `on_display_changed`, coming back from the background, and when the system asks;
- while an animation of a scene it draws runs (`Scene::add_animation`; one that never ends, a
  `PerpetualAnimation`, keeps it drawing, also when what it moves isn't seen);
- while a finger or a mouse button is down;
- after `app::request_frame()`, which can be called from any thread;

and then two frames more. The app answers for what the engine can't know:

- **an `Animator` of its own**: `Now` unless `is_empty()`;
- **what it moves in `on_update`**, e.g. following a sound: `Now`;
- **a `Hud`**: `Now` while `needs_frame()` (a fling, or widgets changed);
- **an open file dialog**: `Now` while `Dialogs::is_open()`, as its answer is asked for every frame;
- **sound while the picture stands still**: `Audio::update` isn't called then, so an output that is lost
  (headphones unplugged) is opened again only at the next frame;
- **work on another thread**: `request_frame()` when it is done.

After a rest `time` is the real time, so it has gone on by the whole rest. An animation added then begins at
its beginning. Who counts frames a second has to leave the rests out.

**A change nobody asks a frame for isn't seen** until the next frame. To find such places, run a debug build
with the environment variable `FEATHER_CHECK_REST` set: it draws on instead of resting, and logs a
warning when the picture changes in a frame nobody asked for. `RUST_LOG=feather=debug` logs when the engine rests
and for how long. The code is `crates/feather/src/rest.rs` and `App::run`.

In the test app demos 2, 21, 29, 33, 34, 35, 36, 37, 38, 39, 40 and 41 rest; the HUD then says *at rest* instead of the frame rate.

### Text input

`on_key_pressed` tells which key was pressed, not what it types: that depends on the keyboard layout (AltGr+A is ą on a
Polish one), and an on-screen keyboard has no keys at all. An app that wants text switches text input on, keeps
the text itself, and changes it as it is told:

```rust
use feather::textinput::{self, ActionKey, TextInput, TextState};

// The user taps the search field. On Android this shows the on-screen keyboard.
textinput::start(self.text.clone(), ActionKey::Search);

fn on_text_input(&mut self, input: &TextInput) -> Result<()> {
    match input {
        TextInput::Typed(characters) => {
            self.text.insert(characters);               // in place of the selection
            textinput::set(self.text.clone());
        }
        TextInput::Edited(state) => self.text = (*state).clone(),
        TextInput::Action => { self.search(); textinput::stop(); }
        TextInput::Closed => {}                         // the user hid the on-screen keyboard
    }
    Ok(())
}
```

- **`Typed`** comes from a physical keyboard: usually one character; two when a dead key doesn't combine with the
  next letter. Never control characters, and nothing with Ctrl or Alt (AltGr isn't Alt).
- **`Edited`** comes from Android's on-screen keyboard, which works on a copy of the text and may change any of it
  (suggestions, autocorrection): all of the text, with its selection and what is being composed.
- **After changing the text or the selection itself, for whatever reason, the app calls `textinput::set`**: also after
  `Typed`, Backspace, or a click that moves the cursor. Edits the on-screen keyboard made before it knew are dropped,
  so the old text doesn't come back. A `set` that changes nothing is ignored, so it may be called after every
  event.
- **Keys still come**, before the text they make. Backspace, Delete, Enter, Esc, the arrows, Home and End are handled
  in `on_key_pressed` and `on_key_repeated`. Shortcuts that are letters, digits or Space have to be ignored meanwhile.
  Enter on a physical keyboard is a key, not `Action`.
- **Positions** in `TextState` are bytes of its `text`, always between characters.
- **After `Closed`** text input stays on, as a physical keyboard may go on typing. `start` shows the keyboard again.
- **`on_keyboard_area_changed`** says how much of the window's bottom the on-screen keyboard covers; the window keeps its
  size, and the app moves what it hides. 0 when it is hidden or floats.

`start`, `set` and `stop` can be called from any callback and any thread, and wake an app that rests. They are the
input alone. `feather-ui` has a text field built on it, which does all of the above: see
[Text fields](#text-fields).

Not supported: input methods on Windows, as for Chinese and Japanese (they are switched off), and Alt with digits on the
number pad. On Android such keyboards work through composing like any other; not tried.

On Android the activity has to have the code for it: see [doc/android.md](doc/android.md#text-input). Demo 37 shows all of it.

### Clicks

`on_mouse_button` tells of presses and releases as they happen; `on_click` tells what a press turned
out to be, when it is released:

| What the user does | `on_click`'s `button` and `count` |
|---|---|
| click, tap | `Left`, 1 |
| double click, double tap | `Left`, 1, then `Left`, 2 |
| right click; a finger held for 0.5 s without moving, then lifted | `Right`, 1 |
| drag, pinch, a press that was cancelled | no call |

It doesn't replace the press. To show that something is pressed, do it in `on_mouse_button(Left, true,
..)`, which comes at once, and end it both in `on_mouse_button(Left, false, ..)` and in
`on_mouse_cancelled`:

| | Calls | A button |
|---|---|---|
| the finger goes down | `on_mouse_button(Left, true)` | lights up |
| it lifts | `on_mouse_button(Left, false)`, `on_click(Left)` | goes dark, clicked |
| it lifts after 0.5 s | `on_mouse_cancelled`, `on_mouse_button(Right, true)` and `(Right, false)`, `on_click(Right)` | goes dark, not clicked |
| it moves away and lifts | `on_mouse_moved`, `on_mouse_button(Left, false)` | goes dark, not clicked |
| a second finger comes down | `on_mouse_cancelled`, `on_zoom` | goes dark, not clicked |

- **A single click isn't held back** to wait for a second one. Where a double click does something
  else, what the first one did has to be undone, or not matter.
- **A finger held and then moved** drags with the left button, so a knob can be held before it is
  dragged. A mouse's left button held long is a left click.
- **How far and how fast**: a mouse may move 4 density-independent pixels in a click, a finger 8. A
  double click's time and distance are the user's settings on Windows; 0.5 s and 4 for a mouse on
  Android; 0.4 s and 24 for a finger (`feather::click::ClickRules`).
- **With a UI over the scene**: the engine doesn't know what was clicked, so a click on a `Hud`'s
  button comes too. Leave it out by what the hud said of its press:

```rust
fn on_mouse_button(&mut self, button: MouseButton, pressed: bool, x: f32, y: f32) -> Result<()> {
    let taken = button == MouseButton::Left
        && if pressed { self.hud.mouse_down(x, y)? } else { self.hud.mouse_up(x, y)? };
    if pressed {
        self.hud_press = taken;
    }
    Ok(())
}

fn on_click(&mut self, click: Click) -> Result<()> {
    match (click.button, click.count) {
        _ if self.hud_press => {}
        (MouseButton::Left, 2) => self.open(click.x, click.y)?,
        (MouseButton::Right, _) => self.show_menu(click.x, click.y)?,
        _ => {}
    }
    Ok(())
}
```

### Zoom

`on_zoom` is the same on both platforms. Each `Zoom` has a `phase`, a `factor` and a point
`(x, y)` in window pixels:

- **Windows**: every turn of the mouse wheel (also passed to `on_mouse_wheel`) zooms by
  `ZOOM_PER_WHEEL_LINE` (1.1) a line, wheel away from the user zooming in, about the pointer.
  Precision touchpads send their pinch as Ctrl+wheel, so it zooms too.
- **Android**: two fingers pinching zoom by how much further apart they get, about the point
  midway between them. The first finger had already pressed the mouse: it gets
  `on_mouse_cancelled` (featherui: `Hud::mouse_cancel`, no click) and `on_mouse_left` first.
  See [doc/android.md](doc/android.md#touch).

A gesture is `ZoomPhase::Started` (factor 1), any number of `Changed`, then `Ended` (factor 1).
The wheel's gesture ends once it has been still for `ZOOM_WHEEL_END_DELAY` (0.25 s), or at once
when a mouse button is pressed, the pointer leaves the window or the app is suspended; a pinch
ends when one of its fingers lifts. To zoom a 2D view about the point, with `offset` where the
content's origin is on the screen:

```rust
scale *= zoom.factor;
offset = (zoom.x - (zoom.x - offset.0) * zoom.factor, zoom.y - (zoom.y - offset.1) * zoom.factor);
```

Demo 25 does this with a map.

The app may return a different scene at any time. The engine notices (each `Scene` has a unique
`get_id()`), waits for the GPU and releases everything it uploaded for the previous scene, then
uploads the new one. Scenes hold no GPU objects themselves, so the app can simply drop them.

Each demo of the test app loads its scene from a [scene file](#scene-files) and finds the node it
animates by name, e.g. `apps/testapp/src/testapp/demo_000_viking_room.rs`:

```rust
let scene = Scene::load(assets, "demo_000_viking_room_scene.json")?;
let room_node = scene.find_node("Room").unwrap();
```

Scenes can also be built in code, with `create_root_node`, `create_node`, `MeshBuilderCuboid`,
`MeshBuilderPlane`, `MeshBuilderSphere`, `MeshBuilderRibbon`, `MeshBuilderFmeshFile`, `MeshBuilderObjFile`, `create_shader`, `create_atlas_from_image`,
`create_material`, `material_set_texture`, `material_set_texture_at` and the other `Scene` methods. Demos 2 and 3
(`demo_002_atlas.rs`, `demo_003_waving_atlas.rs`) load their atlas, mesh and shader from a scene
file and create a material and a node for every texture of the atlas in code.

`main.rs` passes the app to the engine, which runs it until the window is closed:

```rust
let assets = create_assets_provider("assets")?;
let storage = create_storage_provider("FeatherTestApp")?;
let app = TestApp::new(assets, storage, demo)?; // demo: Option<usize>, from the command line
App::run(event_loop, window, Box::new(app))?;
```

The engine itself (the Vulkan device, the window's surface) is created on winit's first
`resumed` (winit's `ApplicationHandler`), which then calls the app's `on_create`. On Android the window's surface also
goes away when the app is in the background (`Suspended`) and comes back on `Resumed`; the
engine handles that, and the app keeps its scenes. In debug builds, F9 suspends and resumes at
once, to try this on Windows.

While the window is minimized (Windows) nothing is drawn and `on_update` isn't called: the loop
sleeps until the next event, so the app uses no processor time.

### Full screen

On Windows, **Alt+Enter** makes the window cover its screen, without a frame, and puts it back.
The app does nothing for it, and isn't told of that Enter. The app can do the same, e.g. from a menu:

```rust
feather::app::set_full_screen(!self.display.full_screen);
```

- **`set_full_screen(true)`** covers the screen the window is on, in the mode that screen has; **`false`** puts the
  window back to the size and place it had, maximized too. It can be called from any thread, and the loop does it right after;
  while the window is minimized, once it is back. Called before `App::run`, it chooses how the window opens.
- **Either way the app is told**: `display.full_screen` (`on_display_changed`, see [The screen](#the-screen)), then the new size
  (`on_resized`). So show the state, like a menu's check mark, from there and not from the call.
- **On Android** the call does nothing: the user puts the app into a window and back, and `full_screen` tells which it is,
  with the help of the app's activity (`doc/android.md`, *Scale factor and safe area*). Without that it is always true.

Demo 40 has it in its View menu and its popup menu.

### The mouse as a finger

To try an app's touch interface on Windows, without a phone, call `app::set_mouse_as_finger` before `App::run`,
e.g. for a switch on the command line, which the app reads itself:

```rust
let touch = std::env::args().skip(1).any(|arg| arg.eq_ignore_ascii_case("/touch"));
feather::app::set_mouse_as_finger(touch);
App::run(event_loop, window, Box::new(app))
```

- `FeatherApp::on_pointer_kind` comes once, with `PointerKind::Touch`, after `on_create`. An app that chooses its
  interface by it, and not by the system, needs nothing else.
- The left button is the finger: there is no hovering, lists are dragged and flung, and held still it
  makes a right click. The other buttons do nothing.
- The wheel does nothing either, but with Ctrl it zooms (`on_zoom`), in place of two fingers.
- Sizes follow the screen's scale factor, as always, so the window's size decides how much fits;
  `app::set_scale_factor` sets another one ([The screen](#the-screen)).
- On Android it does nothing. A real touch screen on Windows still comes as the mouse, and so as a finger.

### Closing the window

When the user closes the window on Windows (the X, Alt + F4, its menu, the taskbar) the engine asks the app first, with
`on_close_requested`. By default the window closes. An app with unsaved changes answers `false` and shows a dialog of its
own:

```rust
fn on_close_requested(&mut self) -> Result<bool> {
    if self.unsaved && self.asking.is_none() {
        self.asking = Some(self.hud.open_dialog(self.question, Some(dim))?);
    }
    Ok(!self.unsaved)
}
// "Save" and "Discard" of the dialog, once they are done:
feather::app::request_exit();
```

- **After `false`** everything goes on, and a frame is drawn, so the dialog is seen at once, also when the app rests. A
  minimized window is restored, as large as it was before.
- **`app::request_exit`** ends the app without asking.
- **Closing again** while the dialog is open asks again: don't open a second one.
- **An error** is logged, and the window stays open.
- **Not asked**: when Windows shuts down or the user signs out, and on Android, where the activity handles back. Keep
  what must not be lost by other means as well (see *Storage*).

Demo 41 shows it.

### Drawing order and transparency

A node marked transparent (`Node::set_transparent(true)`, or `"transparent": true` in a scene
file) is blended over what is behind it, using the alpha its shader outputs. Each frame the
engine sorts the draws (`scene::sort_for_rendering`):

1. opaque nodes, grouped by shader, so the pipeline changes as rarely as possible;
2. skies (see [Sky](#sky));
3. transparent nodes, from the farthest to the nearest (by the distance of each node's origin
   along the camera's view direction), so each one is blended over everything behind it.

Draws that sort equal keep the hierarchy's order: depth first, a parent before its children,
siblings (and root nodes) in the order they were created. So the order is the same in every
run.

Transparent nodes are drawn with a second pipeline of their shader: blending on, and the depth
test on but depth writes off, so they are hidden by opaque objects in front of them but don't hide
each other. The vases demos (6 and 17) use this for their glass vases.

### Sky

A node marked as a sky (`Node::set_sky(true)`, or `"sky": true` in a scene file) is drawn all
around the eye and infinitely far away. The app doesn't move it, and neither its mesh's size nor
the camera's near and far planes matter:

```json
"atlases":   [{ "name": "Sky", "cube_map": { "right": "sky_right.jpg", "left": "sky_left.jpg",
                "up": "sky_up.jpg", "down": "sky_down.jpg",
                "front": "sky_front.jpg", "back": "sky_back.jpg" } }],
"meshes":    [{ "name": "Box", "cuboid": {} }],
"materials": [{ "name": "Sky", "shader": "Sky", "texture": { "atlas": "Sky" } }],
...
{ "name": "Sky", "mesh": "Box", "material": "Sky", "sky": true }
```

Its material is an ordinary one. Here it samples a [cube map](#cube-maps); a shader can as well
compute the colour from the direction, as the cities' do (demos 14, 15 and 26):

```glsl
gl_Position = camera.proj * camera.view * pcs.model * vec4(inPosition, 1.0);
fragDirection = inPosition;                                 // the vertex shader
outColor = vec4(texture(sky, fragDirection.xzy).rgb, 1.0);  // the fragment shader, Z up
```

- The engine gives a sky's shader other matrices under the same names: the view without the
  camera's position, and a projection that puts everything just before the largest depth. So the
  node's transform is relative to the eye, and turning the node turns the sky.
- It is drawn after the opaque nodes, so what they cover isn't shaded, and before the transparent
  ones, which are blended over it. Several skies are drawn in the order of the tree; transparent
  ones are blended (stars over a gradient, say).
- Both sides of its triangles are drawn, so an ordinary cuboid or sphere will do.
- It is never culled and has no levels of detail, casts no shadow, and isn't picked. The mark
  isn't inherited by the node's children.
- Mirrors and scene textures show it as their own eye sees it.
- **Perspective cameras only**: with an orthographic one the sky isn't drawn, which is logged
  once. And it covers the whole picture, so with several scenes it belongs in the first.

Demo 38 shows one, with a chrome ball and a mirror that reflect it. Plan, with what was
considered instead: [doc/todo/skybox-plan.md](doc/todo/skybox-plan.md).

### Instancing

Many nodes with the same mesh and material, such as trees, people or the letters of a text, can
be drawn with one draw call. The shader declares the values that differ between them (at least
the model matrix) in an instance block, a struct per node in a `readonly` storage buffer that
it reads with `gl_InstanceIndex`; the engine fills it by name, like uniform blocks, and draws
nodes that differ only in those values together. The pattern and its rules are in
[doc/scene-format.md, "Instanced shaders"](doc/scene-format.md#instanced-shaders).

- Shaders without the block draw one node per call. When one draws the same mesh and material
  32 times or more in a frame, the engine logs a hint naming it.
- When values outside the block differ between such nodes, they are drawn apart, and the engine
  logs once which value it was.
- The shadow pass draws casters with the same mesh together for every shader.
- Examples: demo 27 is the shortest (cubes with a colour each). The city's shaders (demos 15
  and 26: `Lit`, `Window`, `Billboard`) and the test app HUD's (`Text`, `Panel`) are larger
  ones: people's shirts, car paint, glass, billboard pictures, text colours and the characters'
  rectangles of the font atlas are per instance, the city's lighting in uniform blocks.
- `SceneStats::draw_calls` and `shadow_draw_calls` count the calls issued (`draws` and
  `shadow_draws` count the nodes); `FeatherApp::instancing` turns it off at run time.
  `SceneStats::triangles` and `shadow_triangles` count the triangles of all instances.

### Levels of detail

A mesh far from the camera can be drawn as a simpler one, and farther still not at all:

```rust
scene.mesh_add_lod(torso, torso_simple, 25.0)?; // drawn instead of `torso` from 25 units away
scene.mesh_add_lod(torso, torso_simplest, 60.0)?;
scene.mesh_hide_from(torso, Some(400.0))?;      // not drawn from 400
```

A scene file says the same with a mesh's `lods` and `hidden_from`
([doc/scene-format.md](doc/scene-format.md#levels-of-detail)). The levels belong to the mesh, so
every node with it has them; `Node::get_mesh` still gives the base mesh. The app makes the simpler
meshes itself, e.g. with fewer segments, or with Decimate in Blender.

- **The distance** is from the camera to the nearest point of the mesh's box, so a large mesh isn't
  simplified while the camera stands by its side.
- **One number for all**: `Scene::set_lod_distance_scale` multiplies every distance: 0.5 for a
  weaker device, more than 1 for a narrow field of view, `f32::INFINITY` for no levels.
- **Shadows** are cast by the mesh the camera sees; what isn't drawn casts none. So don't hide what
  is large, or stands where its shadow is seen without it.
- **Mirrors** measure from the eye's reflection. **Orthographic cameras** draw every mesh as it is,
  as distance doesn't make it smaller there.
- **A level should stay within the base mesh's box** (culling uses that box; a warning says when it
  doesn't) and has the node's material, so it needs the same texture layout.
- **Levels change at once**, without blending: choose distances where the change can't be seen.
- **Whether it pays** shows in `SceneStats::triangles` and `shadow_triangles`. Simpler meshes save
  the GPU's time, hiding also the CPU's. In demo 26 its people's levels raise the frame rate from
  above the city from 50 to 68 at Heavy and from 19 to 31 at Extreme, and hardly change it in the
  streets at Heavy ([measured on Windows](doc/perf/2026-12-30_1935_228b303.md)).

### Shadows

A scene casts shadows when it has a `ShadowLight` (`Scene::set_shadow_light`, or `shadow_light`
in a scene file): a light's view-projection matrix, for a directional light like the sun made by
`ShadowLight::directional(direction, center, radius)`, and the size of its shadow map. Before
each frame, the engine draws every node that casts a shadow (`Node::set_casts_shadow`, or
`"casts_shadow": true`) from the light into the scene's shadow map, a depth image, with a
built-in depth-only shader and a depth bias. This is the shadow mapping of the C++ feather
(`CastShadow` nodes, `shadowPV`, `ShadowGenerateShaderProgram`), with a real depth image instead
of depth packed into RGBA.

Shaders receive shadows by naming two values the engine fills, like the matrices:

```rust
let names = ShaderUniformNames::matrices("model", "view", "proj")
    .with_shadow("lightViewProj", "shadowMap"); // a mat4 uniform, a sampler
```

```glsl
fragLightSpace = camera.lightViewProj * world;   // vertex shader
...
vec3 p = fragLightSpace.xyz / fragLightSpace.w;  // fragment shader
float lit = p.z - bias <= texture(shadowMap, p.xy * 0.5 + 0.5).r ? 1.0 : 0.0;
```

The map is cleared to depth 1 and sampled with nearest filtering and a white border, so places
outside it are lit; in a scene without a light, the sampler gets a map that is lit everywhere.
For a large scene, the light can follow the camera: `ShadowLight::directional_snapped` moves
the shadow map's area by whole texels only, so shadows don't shimmer as it moves (demo 14).
Demo 12 is the simplest use: one caster, one fixed light, one shadow-map sample per fragment
(`demo_012_simple_shadow_shader.frag`). Demo 13's shader averages 3x3 samples for soft edges
(`demo_013_shadows_shader.frag`).

### Cameras

Cameras are scene objects: `Scene::add_camera` returns a handle, `get_camera_mut` and
`find_camera` reach them, and `remove_camera` removes one. A scene is drawn through its active
camera; the first camera added is active until `set_active_camera` picks another, so cutting
between cameras is one call, e.g. from a scene animation (demo 14). A scene without a camera
isn't drawn.

A `Camera` has a position, a target and an up direction (`set_view`), a depth range
(`set_near_far`) and a projection, `Projection::Perspective` or `Projection::Orthographic`,
which `set_projection` switches at run time. A camera keeps the settings of both kinds: a
field of view for perspective (`set_fov`), and for orthographic a `ScreenOrigin` (the origin
at the top left, the centre or the bottom left of the screen) and `ScreenUnits` (pixels, or a
fixed screen height in units, the width following the window's aspect ratio). The renderer
gives the active camera the image's size every frame.

```rust
// A perspective camera for a 3D scene, and a flat one for a 2D overlay.
let mut camera = Camera::perspective().with_name("Main");
camera.set_fov(60.0).set_near_far(0.1, 100.0).set_view(eye, target, Vec3::new(0.0, 0.0, 1.0));
let main = scene.add_camera(camera);

let flat = Camera::orthographic(ScreenOrigin::TopLeft, ScreenUnits::Height(768.0));
// Looks down -Z from the origin with Y up: the screen spans x 0..width and y -768..0, and
// get_visible_size() gives the width. Nearer objects (greater z) are drawn over farther ones.
overlay.add_camera(flat);
```

Scene files define cameras too (`cameras` and `active_camera`, see
[doc/scene-format.md](doc/scene-format.md#cameras)); the test app's demos all do.

### Several scenes

A `FeatherApp` says how many scenes to draw (`get_num_scenes_to_render`) and gives them
(`get_scene_to_render(i)`). Scenes are drawn in order, each sorted as above and through its
active camera; the depth buffer is cleared before each
scene after the first, so a later scene is drawn over the earlier ones, whatever their depths.
Each scene keeps its own GPU state (mesh buffers, atlases, pipelines), released when the app
stops drawing it.

The test app's demos draw one scene, unless they override `Demo::scene_count` and `scene_at`. Demo 11 draws demo 0's room with a 2D overlay over it.

### Scenes in textures

A scene can also be drawn into a texture of another scene, every frame, before the window's
scenes: a **scene texture**. It is an atlas with a size but no pixels (`Atlas::scene_texture`, or
`"scene_texture"` in a scene file), which materials use like any atlas:

```json
"atlases": [{ "name": "Screen", "scene_texture": { "width": 1280, "height": 544 } }]
```

The app lists the scenes it draws into textures, and where, next to the window's scenes:

```rust
fn get_num_texture_scenes(&self) -> usize { 1 }

fn get_texture_scene(&mut self, _index: usize) -> (&mut Scene, SceneTextureTarget) {
    let target = SceneTextureTarget { scene: self.cinema.get_id(), atlas: self.screen };
    (&mut self.movie, target)
}
```

The texture scene is drawn through its active camera, with the texture's aspect, into its own
render pass: with the device's multisampling (as the window), resolved into the texture, unless
the scene texture says `"msaa": false`. Then its mipmaps are made again, so the texture is
filtered like an image at any distance, and its smallest level is the scene's average colour.
The target must be one of the window's scenes; a texture scene's own scene textures stay empty
(no nesting). Until a scene is drawn into it, a scene texture samples as the fallback texture.
`FrameStats::texture_scenes` has the stats of each texture scene.

In the test app, a demo lists its texture scenes with `Demo::texture_scene_count` and
`texture_scene_at`. Demo 23 (the drive-in) shows demo 0's room on a cinema screen; demo 24
shows demo 19's spider, with its shadow, on a waving canvas.

Scene textures clamp: coordinates outside 0..1 give the edge's colour, where atlases repeat.

### Mirrors

A mirror joins a node, its glass, with a scene texture of the same scene:

```json
"atlases": [{ "name": "Reflection", "scene_texture": { "width": 1200, "height": 1000 } }],
"meshes": [{ "name": "Pane", "plane": { "x": [-1.2, 1.2], "y": [0, 2] } }],
...
"mirrors": [{ "node": "Glass", "atlas": "Reflection" }]
```

or in code `scene.add_mirror(Mirror::new(glass_node, reflection_atlas))`. The app does nothing
more: every frame the glass is in the camera's view, seen from its front, the engine draws the
scene once more into the texture, as the glass reflects it. The glass's material is an ordinary
one with the texture; its shader reads it with left and right swapped:

```glsl
outColor = texture(reflection, vec2(1.0 - fragTexCoord.x, fragTexCoord.y));
```

- The glass is a flat rectangle facing +Z in its own space, as the `plane` mesh is. Its node can
  move, turn and be scaled, but not sheared.
- The scene is drawn from the eye's reflection behind the glass, looking out through it, so the
  texture covers exactly the glass, things behind the mirror are left out, and the scene's shaders
  need nothing special (the view matrix's inverse has the reflected eye, for highlights).
- Give the texture the glass's proportions, and about as many pixels as the glass gets on the
  screen from close by.
- It costs another drawing of what the glass shows, and walking the scene's nodes once more; the
  shadow map is shared. A mirror out of view costs neither. `FrameStats::texture_scenes` has the
  stats of each mirror drawn, after the texture scenes'.
- Scene textures that texture scenes are drawn into show in mirrors, and mirrors show each other.
  Each mirror is drawn at most once a frame, also one the camera sees only in another mirror, and
  after those it shows, so nothing is late. Only where mirrors see each other in a loop (facing
  each other, say) does one show the other's picture from the frame before; the reflections then
  repeat endlessly, for the price of one drawing per mirror.
- A mirror has one texture, drawn for the eye that sees it most directly. So one seen directly and
  in another mirror too is exact directly, and a little off in the other, as are the repeated
  reflections of a loop.
- Only mirrors of the window's scenes are drawn, and only for a perspective camera. A mirror that
  can't be drawn is logged once and stays dark grey.

Demo 28 of the test app shows two, facing each other.

### Clipping

`Node::set_clip` draws a node, with everything below it, only inside a rectangle, e.g. a list
scrolling in its view:

```rust
// `view` stays; its child `content` is moved to scroll. 300 units wide and 200 high, from the
// view's place down.
let clip = ClipRect::new(Vec2::new(0.0, -200.0), Vec2::new(300.0, 0.0));
scene.get_node_mut(view).unwrap().set_clip(Some(clip));
scene.get_node_mut(content).unwrap().set_transform(scrolled);
```

- **The rectangle is in the node's own X and Y** (Y up, at its Z = 0), so it follows the node, the
  camera and the window's size. It can be changed at any time, and `None` removes it. In a scene
  file it is the node's `clip`.
- **Inside another clip**, what both have in common is drawn.
- **Rotated nodes and perspective cameras**: the GPU can only cut along pixel rows and columns, so
  it cuts to the smallest upright rectangle around the clip's corners as they are seen: too
  little, never too much. For a flat camera and a node that isn't rotated that is the clip itself.
- **Clips that share an edge** neither overlap nor leave a gap, also while scrolling by parts of a
  pixel.
- **What is wholly outside isn't drawn**: nodes outside their clip count as culled, and cost only
  being looked at. Nodes with `set_culled(false)` are drawn and cut, but not under an empty clip.
- **Drawing together**: nodes with different clips aren't [instances](#instancing) of one draw.
  Those cut to the same pixels are, like the letters of a list.
- **Mirrors and scene textures** are clipped as they see the scene, in their own pixels. **Shadows
  aren't clipped**: what is cut away still casts its whole shadow.
- **Picking**: `Scene::pick` doesn't find what is cut away; for rays of your own, see
  `Scene::is_clipped_at`.

Widgets have it as a switch, see [UI](#ui).

### Picking

`Scene::pick` answers what is seen at a point of the window: it sends a ray from the active camera
through that pixel and returns the nearest hit, or `None`. The point is what the mouse calls give:

```rust
// on_click, when the UI didn't take the press:
if let Some(hit) = self.scene.pick(click.x, click.y) {
    if let Some(&door) = self.door_of_node.get(&hit.node) {
        self.toggle(door);
    }
}
```

A `RayHit` has the `node`, its `mesh` and which `triangle` of it, the `distance`, and the
`position`, `normal` and `tex_coord` there. `on_click` tells a click from a drag
(see *Clicks*). Demo 29, which is older, does that itself.

- **What can be hit**: visible nodes with a mesh, transparent ones too, where the last
  `update_nodes` put them (the last frame, usually). `Node::set_pickable(false)`, or
  `"pickable": false` in a scene file, leaves a node out (not its children), e.g. a floor. Skies are always
  left out.
- **A simpler shape to click**: a node with a mesh and **no material** isn't drawn, but can be
  hit. Give a grille a cuboid like that as a child, and make its bars not pickable. The hit names
  the cuboid's node; `Node::get_parent` leads to the grille.
- **Only what is drawn counts**: triangles facing away, and what is before the camera's near plane
  or beyond the far one, aren't hit.
- **Going on past a hit**: `Scene::raycast_where` takes a function that accepts or refuses hits,
  e.g. for walls to see through, a cut-away part, or holes in a texture (by `tex_coord`).
- **Other rays**: `Scene::raycast` takes any `Ray` (`Ray::new(origin, direction)`), e.g. for what
  is ahead of a walker; `RaycastOptions::back_faces` makes it hit triangles from both sides.
  `Camera::ray_through` gives the ray `pick` uses.
- **Not known to it**: vertices moved by a shader (the mesh is hit where its own vertices are),
  pixels a shader discards, and reflections: a mirror is hit as its glass.
- **Levels of detail**: the node's own mesh is hit, also where a simpler one is drawn. `pick`
  misses nodes too far to be drawn; `raycast` hits them.
- **Clips**: `pick` goes on past what a [clip](#clipping) cuts away; `raycast` hits it.
- **Several scenes**: `pick` asks one; ask them from the last drawn to the first.

It runs on the CPU and tests every triangle of the meshes whose box the ray enters. In demo 26's
city at Heavy a pick takes about 6 ms in a release build and 0.3 s in a debug one (on Windows, a
Snapdragon X Elite): fine for a click, too slow to do every frame there.

### Bones and animation

A `Skeleton` is made from a node's subtree: every named node in it is a bone, and its transform at
that moment is the bone's rest pose. An `AnimationClip` (loaded from JSON with
`AnimationClip::load`) has keyframes per bone: a rotation (degrees around X, Y, Z) and an offset
from the rest position. It loops, interpolated smoothly between keys.

```rust
let skeleton = Skeleton::from_nodes(&scene, walker_node)?;
let walk = AnimationClip::load(assets, "demo_007_walker_walk.json")?;
skeleton.check(&walk)?; // every animated bone exists
// every frame:
skeleton.apply(&mut scene, &walk.sample(time))?;
```

```json
{
  "name": "Walk",
  "duration": 1.1,
  "bones": {
    "LeftHip": { "rotation": [[0.0, [25, 0, 0]], [0.55, [-15, 0, 0]]] },
    "Hips":    { "offset":   [[0.0, [0, 0, -0.02]], [0.275, [0, 0, 0.012]]] }
  }
}
```

Each key is `[time, [x, y, z]]`, times in seconds in `0..duration`, in increasing order. The
animation is rigid: meshes hang from bones as child nodes (unnamed, so they aren't bones) and move
as a whole; they don't bend at the joints (there is no mesh skinning). Demo 7 builds a person this
way (`demo_007_walker_scene.json`), and demo 8 a spider (`demo_008_spider_scene.json`). A bone
can also carry a mesh itself: the city's people are made so ([The city's
people](#the-citys-people)), their clips played by the distance walked.

### Text

Text is drawn with a font atlas: images of characters made by the font creator
([Fonts](#fonts)) and packed by the atlas creator, named after their code points. A
`TextBuilder` lays text out in scene units; a `Text` shows it on a node and updates it when the
text changes:

```rust
let material = create_text_material(&mut scene, None, shader, font_atlas)?; // whole atlas
let builder = TextBuilder::new(font_atlas)
    .height(0.5) // line height in scene units
    .align(HorizontalAlign::Center, VerticalAlign::Center)
    .plane(TextPlane::XY) // or XZ, lying on a floor
    .wrap(None) // or Some(width): break lines between words
    .method(TextMethod::OneMesh); // or NodePerGlyph
let mut clock = Text::create(&mut scene, parent, Some("Clock".into()), material, builder, "")?;
// every frame; updated only when the text changes:
clock.set_text(&mut scene, &format!("{:.1} s", time))?;
```

There are two ways to draw text (`TextMethod`), the two methods of the C++ feather's
`TextBuilder` (`oneMesh` and `treeOfUnits`):

| | `OneMesh` | `NodePerGlyph` |
|---|---|---|
| Nodes | the text's node, transparent, with the mesh | a transparent child per drawn character (`Text::get_glyph_nodes`) |
| Meshes | one per text: a quad per character, the character's rectangle of the atlas in the texture coordinates | one square shared by all glyph nodes; each node's transform places it, its `umin`, `umax`, `vmin`, `vmax` uniforms hold the rectangle |
| Draws | one per text | one per character |
| Changing the text | builds a new mesh, removes the old one (`Scene::remove_mesh`) | reuses the glyph nodes, adding or removing (`Scene::remove_node`) the difference; no meshes |
| Good for | most text | text whose characters move or are coloured one by one |

Both use one material per font, whose texture is the whole atlas. The shader samples the atlas
at `mix(vec2(umin, vmin), vec2(umax, vmax), uv)` and takes the colour's alpha from the font
images, which are white. `create_text_material` sets those uniforms to the whole atlas (0..1),
which is what one-mesh text needs, and glyph nodes override them with their own. For that the
shader must not name them as its font sampler's rectangle (`texture_samplers` in the scene
file), or the engine would fill them from the material's texture over the nodes' values;
`Text::create` checks this.
Uniforms set on a text's node, like a colour, reach its glyph nodes too.

A `\n` starts a new line (a new paragraph, with wrapping); characters missing from the font take
a quarter of the line height and aren't drawn. `HorizontalAlign::Justify` stretches the lines
broken by wrapping to the wrap width, widening their spaces. `Text::remove` removes a text with
its node and mesh. Demo 10's crawl uses wrapped, justified text. Demo 9 shows both methods with one shader (`demo_009_text_shader.frag`, coloured
with a `color` uniform): the wave is a node per glyph, everything else one mesh per text.
[doc/text-performance.md](doc/text-performance.md) compares the two methods' performance.

### UI

`feather-ui` (crate `feather_ui`) is a small UI library on top of the engine, after the C++
engine's `featherui`. A `Hud` owns a scene (give it one with the shaders, fonts and materials the
widgets draw with, e.g. loaded from a scene file), adds to it a camera showing the window with
the origin at the top left, and holds widgets. The app keeps typed handles to them:

```rust
let mut hud = Hud::new(Scene::load(assets, "ui_scene.json")?)?;
let next = hud.add(
    Button::new()
        .material(button).hover_material(hover).pressed_material(pressed)
        .label(Label::new(TextBuilder::new(font).height(40.0), text_material, ">"))
        .with_size(48.0, 96.0)
        .with_align(Align::End, Align::Center)
        .with_margin(12.0),
)?;
let root = hud.add(LayoutNswe::new().with(Slot::East, next))?;
hud.set_root(Some(root.into()));

// on_resized: hud.set_window_size(width, height); hud.set_scale(height as f32 / 768.0);
// on_update: hud.advance(time)?;  (lays the widgets out when something changed, moves what is flung)
// on_pointer_kind: hud.set_pointer_kind(kind);
// on_mouse_*: if !hud.mouse_down(x, y)? { /* the app's own handling */ }
// on_key_*: if !hud.key_pressed(key)? { /* the app's shortcuts */ }
for event in hud.take_events() {
    if event == (UiEvent::Clicked { widget: next.into() }) { /* ... */ }
}
```

- **Widgets**: `LayoutNswe` (north, south, east, west and center slots; nest layouts to use the
  corners), `Stack` (any number of widgets in a row, a column or lines, see [Stacks](#stacks)),
  `Spacer`, `Label` (a `Text` as big as it is), `Button` (a text, an icon or both, on, off
  or disabled, a `Clicked` event when released over it, see [Buttons](#buttons)), `Scrollbar` (vertical or horizontal: range, page,
  value, knob dragging, paging clicks, wheel, `ValueChanged` events, hiding itself when there is
  nothing to scroll), `TextField` (see [Text fields](#text-fields)), `ScrollArea` and `ScrollGrid` (see [Scrolling](#scrolling)). Apps can write their own by implementing `Widget`, like the test app's
  info panel and demo 21's list.
- **Layout**: each widget has a preferred size, an alignment per axis (`Fill`, `Start`,
  `Center`, `End`), a margin and a visibility (`Automatic`, `Gone`, `Invisible`, `Visible`). The
  hud measures the tree (children first), then arranges it (parents first). A widget whose height
  follows from its width says so in `Widget::height_at`.
- **Units**: window pixels divided by the scale (`Hud::set_scale`); Y goes down, as for the
  mouse. Every widget has a node at its top left corner; its own nodes go under it.
- **Mouse**: a press goes to the innermost visible widget under the pointer that takes it, which
  then gets the drag and the release wherever the pointer goes. The hud's methods return whether
  the UI took the event.
- **Clipping**: a widget with `set_clips(true)` (`with_clips` when building it) is drawn, with the
  widgets it holds, only inside its rectangle, at every scale. What is cut away of those widgets
  can't be hovered, pressed or turned with the wheel; a press begun inside goes on outside, but a
  button released over its cut-away part isn't clicked. In widgets of your own, ask
  `EventContext::is_over` instead of the rectangle.
- **Hover follows the layout**: widgets hear `mouse_move` again after they were laid out, so what is
  scrolled under a pointer that stands still lights up, and what is scrolled away goes dark. An app
  must pass `on_mouse_left` on (`Hud::mouse_left`), or the hud takes the pointer to be still there.

#### Keyboard focus

One widget has the keyboard focus. The app passes its keys on; what the hud doesn't take is a shortcut:

```rust
hud.set_focus_ring(focus_material, 2.0)?;      // once; without it the focus isn't seen

fn on_key_pressed(&mut self, key: KeyCode) -> Result<()> {
    if !self.hud.key_pressed(key)? { self.shortcut(key); }
    Ok(())
}
// The same with on_key_repeated and hud.key_repeated, on_key_released and hud.key_released,
// and for text fields: on_text_input: self.hud.text_input(input)?;

hud.set_focus(search)?;                        // also clear_focus, focus, move_focus
```

- **Pass on every key**, also Shift, Ctrl and Alt alone, and the releases. Whoever took the press of a key has it until it
  is let go: an Enter that closed a field doesn't become the app's while it is held.
- **Tab and Shift + Tab** go through the widgets that are shown and enabled, and scroll them into view (reported as
  `Scrolled`). The order is that of the layouts, a `LayoutNswe`'s being north, west, center, east, south. **Enter and
  Space** click the focused button, **Esc** takes the focus away.
- **A click never gives a button the focus**, so Space stays the app's after one. Only text fields get it by click or tap;
  a click anywhere else takes it away. To have it back after a click on, say, a button that clears the field, call `set_focus`.
- **Arrows** don't move between widgets. In a `ScrollGrid` they go from item to item, also to those without a widget yet, and
  Enter reports `UiEvent::ItemActivated`. Left and Right only if several items stand in a row. The grid is one stop of Tab;
  the next ones are the widgets inside the current item (`focused_item`), not those of the other items.
- **The frame** is drawn by the hud just inside the focused widget, or around the grid's item, the same for all widgets.
- **A widget that is removed, hidden or disabled** loses the focus. Scrolled out of view it keeps it, but in a
  `ScrollGrid` its item may lose its widget, and the focus with it.
- **Widgets of your own** say `takes_focus` and handle `key_pressed`. `focus_rect` puts the frame around a part of them;
  a layout whose children aren't in reading order has a `focus_order`.

#### Text fields

A `TextField` is one line of text with a cursor. It moves sideways when the text is wider.

```rust
let search = hud.add(
    TextField::new(text, text_material)                       // a TextBuilder, as for a Label
        .material(normal)
        .material_for(TextFieldLook::Focused, focused)
        .material_for(TextFieldLook::Disabled, disabled)
        .cursor_material(cursor).selection_material(selection).composing_material(line)
        .hint(Label::new(hint_text, hint_material, "Search"))
        .padding(8.0, 6.0)
        .action(ActionKey::Search),
)?;

for event in hud.take_events() {
    match event {
        UiEvent::TextChanged { .. } => filter(hud.get(search).unwrap().text()),
        UiEvent::Confirmed { .. } => hud.clear_focus()?,      // also hides the on-screen keyboard
        _ => {}
    }
}
```

- **The focus switches text input** (`textinput`) on and off; the app never calls `textinput` for it. A tap on the field that
  has the focus shows a keyboard the user has hidden.
- **Keys**: it takes those that type, with Shift and AltGr too, and Backspace, Delete, Left, Right, Home, End and Enter. F keys,
  Up, Down, and letters with Ctrl or Alt are the app's. The right Alt counts as AltGr on every layout.
- **A shortcut that gives it the focus** isn't typed into it.
- **Confirming**, with Enter or the on-screen keyboard's action key, keeps the focus.
- **The app's text**: `text`, `set_text`, `clear`, `select_all`, and `Hud::set_field_text` and `set_field_enabled`, which
  do nothing when nothing changes. Not reported as `TextChanged`.
- **A finger** that begins on it scrolls the area it is in; only a tap gives it the focus.
- **Above the on-screen keyboard**: the app makes room (`on_keyboard_area_changed`). If the field is in an area that got smaller
  by that, `Hud::show_focus` scrolls it into view again.

Not supported: selecting with the mouse or Shift, the clipboard, moving by words.

#### Popups and dialogs

Above the root, a hud shows any number of layers, each with a widget of yours, usually a layout with a background:

```rust
let menu = hud.open_popup(content, PopupPlace::Below(button.into()))?;  // or At a point, Above, RightOf, LeftOf

let ask = hud.open_dialog(question, Some(dim_material))?;               // a half transparent material, or None
hud.set_focus(save)?;                                                   // who has the keyboard first

for event in hud.take_events() {
    match event {
        UiEvent::Clicked { widget } if widget == save => hud.close_layer(ask)?,
        UiEvent::LayerClosed { layer, by } => { /* ClosedBy::User or ClosedBy::App */ }
        _ => {}
    }
}

// Back on Android: what Esc does, too.
if !hud.close_top()? { /* nothing was open: back is the app's */ }
```

- **A popup** is as large as its content prefers to be. Without room it goes to the other side of its widget or point, or else moves
  until it is inside. Only if it is larger than the window is it made smaller: what scrolls in it then scrolls, the rest is
  cut. A `ScrollArea` needs a size (`with_size`) for that, as high as its content.
- **A click outside** closes a popup and does nothing else: a button there isn't clicked.
- **A popup from a popup**: both are usable, and a click in the first closes the second. One opened beside a widget
  closes the popups above the layer that widget is in.
- **The widget of a popup**: the popup goes where it goes, and closes when it is out of view, hidden or removed.
- **A modal dialog** takes all input; a click outside doesn't close it. It is in the middle of the window, or of the area of
  `Hud::set_layer_area`, in which popups stay too. Set that in `on_resized`, `on_display_changed` and
  `on_keyboard_area_changed`, to keep clear of the safe area's edges and the on-screen keyboard.
- **The keyboard**: Tab stays in the top layer. When it closes, the focus goes back to who had it. With a dialog open the hud takes
  every key; with a popup, those it doesn't use are still shortcuts. Esc closes the top layer.
- **Refusing**: after `hud.set_ask_to_close(layer, true)`, Esc, `close_top` and a click outside only report
  `UiEvent::CloseAsked`. The app then closes the layer, or does what its "Cancel" does.
- **Closing** a layer closes the popups opened from it, but no dialog above it. The content stays in the hud, to be opened
  again or removed (`Hud::remove`, which closes the layer as well).
- **While something is open**, `mouse_move`, `mouse_down` and `mouse_wheel` return `true` wherever the pointer is. A press or a
  key the app had taken before it opened is still the app's to end: the hud's `mouse_up` and `key_released` return `false`.
- **Opening or closing** cancels a press and stops what scrolls, also by itself.

Depths: each layer is 20 units in front of the one below, so nodes of your own widgets should stay within 9 units of their
anchor.

Demo 39 shows all of it. On Android the test app's activity still ends the app on back, as an app can't be asked yet.

#### Menus

A menu is described once, kept by the hud, and shown as a popup, as a panel at a side edge, or as a menu bar:

```rust
let file = Menu::new()
    .row(MenuRow::new(OPEN, "Open...").icon("📂").shortcut("Ctrl + O"))  // the ids are yours
    .separator()
    .row(MenuRow::new(REPEAT, "Repeat").checked(true))
    .submenu(MenuRow::new(SECTIONS, "Sections"), sections);
let menu = hud.add_menu(Menu::new().submenu(MenuRow::new(FILE, "File"), file));

let look = MenuLook::new(font, text_material)
    .icons(signs.clone(), sign_material)
    .check(signs.clone(), sign_material, "✓")
    .arrows(signs, sign_material, "▸", "◂")
    .background(dark).lit_material(blue).separator(line, 11.0, 1.0)
    .row_height(32.0).width(180.0, 420.0).scrollbar(track, knob, 14.0);

let bar = hud.add_menu_bar(menu, &look)?;                       // a widget for your layout; the rows are its titles
hud.open_menu(menu, &look, PopupPlace::At(x, y))?;              // or Below a button, ...
hud.open_menu_panel(menu, &look.row_height(dp48), MenuSide::Left)?;

hud.set_menu_checked(menu, REPEAT, false);                      // also set_menu_enabled, _text, _icon; any time
// in take_events: UiEvent::MenuChosen { menu, row: OPEN }
```

- **Choosing** a row closes the whole menu, gives the focus back, and then reports `MenuChosen`. Before it comes `LayerClosed`
  for a menu opened with `open_menu` or `open_menu_panel`. One menu is open at a time.
- **Ids** are unique in a menu, its submenus included. A shortcut's text is only shown; the key is the app's.
- **Changes** show at once, also in an open menu, and cost nothing when nothing changes, so they can be set in every frame.
  `Hud::menu_mut` changes anything, e.g. fills a submenu again. A submenu closes when its row goes or is disabled.
- **Long menus** scroll, without a size set, and open with the checked row in the middle. Only the rows in view are drawn. Under
  or over a widget a menu scrolls rather than covers it.
- **A popup's** submenu opens beside its row at a click, or after the pointer was on it for a quarter of a second. The hud needs
  frames for that time (`needs_frame`, `advance`), and `set_pointer_kind`, as a finger doesn't hover.
- **A panel** is as high as the area of `set_layer_area`. Where that leaves room at the side, as at a camera's cutout, the panel's
  background is there too, its rows aren't. A submenu takes the place of the rows, below a row that goes back.
- **A bar**: a click on a title opens its menu, then the pointer opens the others by going over them. A click on the open one
  closes it. A title without a submenu is chosen like a row. `Hud::open_bar_menu` opens the first, for F10 or Alt, and
  `Hud::close_menu` closes any.
- **The keyboard**: Up, Down, Home and End go through the rows that can be chosen, Enter chooses, Right and Enter open a submenu,
  Left and Esc go back. In a bar Left and Right go on to the next menu. The first row lit is the first one, or the checked one
  where every row can be checked. Other keys are still shortcuts; an app that uses the arrows passes them to
  `Hud::key_pressed` first, as always.
- **Back on Android**: `Hud::close_top` goes back one level.

Not supported: underlined letters for Alt, menus that can be torn off, the system's own menus. Demo 40 shows all of it.

#### Buttons

A `Button` shows a text, an icon or both, and looks different while it is under the pointer, pressed,
on or disabled.

```rust
let repeat = hud.add(
    Button::new()
        .material(normal).hover_material(hover).pressed_material(pressed)
        .material_for(ButtonLook::On, on)
        .color_for(ButtonLook::On, orange)
        .color_for(ButtonLook::Disabled, grey)
        .icon(Label::new(icons, icon_material, "🔁"))          // a font of icons
        .label(Label::new(text, text_material, "Repeat"))
        .gap(8.0).padding(12.0, 6.0),
)?;

// In every frame, from what the app knows; nothing happens when nothing changed.
hud.set_button_enabled(repeat, song.is_some())?;
hud.set_button_on(repeat, player.repeats())?;
hud.set_button_text(repeat, tr("Repeat"));                     // also set_button_icon
```

- **Disabled**, a button doesn't light up and is never clicked, but takes the press, so that it doesn't
  go to what is behind. A finger that starts on it still scrolls the area it is in. Disabled while it is
  pressed, the press ends without a click, also if it is enabled again before the release. Enabled under
  a pointer that stands still, it lights up at once.
- **On or off** is up to the app. A click only reports `Clicked`.
- **Looks** (`ButtonLook`): each can have a material for the background (`material_for`), a colour for
  the text and the icon (`color_for`), and another one for the icon (`icon_color_for`). Where a look has
  none, the next in its row that has one counts, for background, text and icon each on its own:

  | Look | Else as |
  |------|---------|
  | `Hover`, `Pressed`, `On`, `Disabled` | `Normal` |
  | `OnHover` | `On`, `Hover`, `Normal` |
  | `OnPressed` | `Pressed`, `On`, `Normal` |
  | `OnDisabled` | `Disabled`, `On`, `Normal` |

  A disabled button that was given nothing for it looks like any other. The colour is the uniform `color`
  of the text's shader, set on the text's node, and the material's when no look gives one. So all texts
  have one material and are drawn together, whatever their states, if they have a node per glyph and the
  shader an [instance block](#instancing). Backgrounds are drawn together from one button to the next
  with the same material.
- **Setting states**: `Hud::set_button_enabled` and `set_button_on` need no layout, ever;
  `set_button_text` and `set_button_icon` need one when the text is another. `Hud::get_mut` lays
  everything out each time it is called, whatever is then done.
- **The icon** is a `Label` too. It is before the text, or above it with `icon_above()`; one with an empty
  text is like none. `icon_width(w)` keeps the same room before the text with and without an icon, so that
  the texts of a menu's rows are in line.
- **Placing**: `content_align(Align::Start)`, `Center` (the default) or `End`, inside the `padding`.
- **Its preferred size** is that of the contents with the padding, and follows a new text. `with_size`
  sets another one; `with_width` and `with_height` set one direction and leave the other to the contents.
- **What doesn't fit** is cut at the padding, at the end of the text. Each text cut is drawn on its own.

#### Stacks

A `Stack` places any number of widgets in order: in a `row`, in a `column`, or in a `wrapping_row`,
which goes on in the next line.

```rust
let bar = hud.add(Stack::row().gap(8.0).with(back).with_weight(title, 1.0).with(menu))?;
let cards = hud.add(Stack::wrapping_row().gap(12.0))?;
let list = hud.add(ScrollArea::vertical(cards))?;
let page = hud.add(Stack::column().with(bar).with_weight(list, 1.0))?;

hud.get_mut(cards).unwrap().add(card);      // also insert, remove, move_to, set_weight, clear
```

- **Along the stack** a widget has its preferred size, with its margin. Those with a weight share what
  the others and the gaps leave, by their weights; their own size doesn't count then. Neighbours meet
  exactly. A `Spacer` with a weight pushes what follows to the end.
- **Across it** a widget is placed by its alignment in the whole stack, or in its line: `Fill` makes it
  as high as the row.
- **`Gone`** takes neither space nor gap; `Invisible` keeps both. A widget removed from the hud is
  skipped.
- **Too little space**: widgets keep their size and go past the end, and those with a weight get
  nothing. `with_clips(true)` cuts them at the stack's edge.
- **A wrapping row** puts as many in a line as fit at their preferred width; one wider than the line
  has its own. `line_gap` is the space between the lines, if it isn't `gap`. Each line is a row of its
  own: widgets with a weight share what is left in it.
- **Its own size** comes from what it holds, so `with_size` has no effect on a stack. To give a widget a
  space of a fixed size, put it in a `LayoutNswe` `with_size`.

**Height from width.** A wrapping row prefers to be one line. How high it is when it is narrower is
asked when its width is known: by stacks, by `LayoutNswe` for north and south, by `ScrollArea`, and by
the hud for a widget that doesn't fill its height. So in a column it just takes the lines it needs, and
what is below moves. In a *row* give it a weight: otherwise it gets the width of its one line.

Widgets of an app's own go on working: `Widget::height_at(width, cx)` gives the preferred height unless
they say otherwise. One that holds a wrapping row and is to grow with it passes the question on:

```rust
fn height_at(&self, width: f32, cx: &LayoutContext) -> f32 {
    cx.outer_height_at(self.content, width)
}
```

#### Scrolling

A `ScrollArea` shows a part of one widget, which may hold others, and moves it: `vertical`,
`horizontal` or `both`.

```rust
let list = hud.add(
    ScrollArea::vertical(content)
        .vertical_bar(Scrollbar::vertical().track_material(track).knob_material(knob)
            .with_size(16.0, 16.0)),
)?;
```

- **By finger**: the content follows the finger, and goes on ever slower when it lets go while
  moving (a fling). A touch stops a fling and clicks nothing. This needs `Hud::advance(time)` every
  frame, with the time of `on_update`, in place of `Hud::update`; a fling is a formula of that time,
  so it goes as far at any frame rate. Without `advance` the content stops with the finger.
- **A press or a scroll**: a button in the area is pressed at once, as anywhere. When the finger has
  moved more than 12 units (`Scroll::set_drag_distance`), its press is cancelled (`mouse_cancel`, no
  click) and the area scrolls from there, without a jump. A widget that is dragged itself, as
  `Scrollbar` is, calls `EventContext::keep_press` in its `mouse_down` and keeps the press.
- **By mouse**: the wheel anywhere over the area, and the scrollbars, which hide when everything
  fits. Dragging the content with the mouse is off; `DragScroll::Always` turns it on, `Never` turns
  it off for fingers too. So that the hud can tell them apart, pass `on_pointer_kind` on to
  `Hud::set_pointer_kind`.
- **Areas in areas**: the innermost one that can still move that way takes the drag or the wheel.
- **The position**: `area.scroll()` and `scroll_mut()`, of both widgets, give a `Scroll`:
  `position`, `set_position`, `max_position`, `show` (a rectangle of the content, scrolled into view
  just so far). `UiEvent::Scrolled` tells of a new position, unless the app set it.
- **Cancelling**: pass `on_mouse_cancelled` on (`Hud::mouse_cancel`): a second finger then ends
  scrolling without a fling.

A `ScrollArea` lays out everything it holds. For long lists of items of one size there is
`ScrollGrid`: the app says how many items there are and how large one is, and makes widgets only for
those in view and a row above and below. As many stand in a row as have room
(`ScrollGrid::rows` for one in a row), and they share the row's width.

```rust
let grid = hud.add(ScrollGrid::new(songs.len(), 220.0, 96.0).gap(10.0).vertical_bar(bar))?;

// Every frame:
hud.advance(time)?;
for event in hud.take_events() {
    if let UiEvent::Clicked { widget } = event {
        if let Some(song) = hud.item_of(grid, widget) { /* a button on that song's card */ }
    }
}
hud.fill(grid, |hud, item, used| {
    // `used`: the widget of an item that left the view, to be set up for this one, if there is one.
    let card = match used { Some(card) => card, None => new_card(hud)? };
    set_up(hud, card, &songs[item])?;
    Ok(card)
})?;
```

- `Hud::fill` asks only for items that came into view. At rest it does nothing.
- Take the events before `fill`, as above: afterwards a widget may show another item.
- A widget used again isn't hovered or pressed from before.
- When songs come and go, say where: `insert_items`, `remove_items`. What was at the top of the view
  then stays there, as it does when the width changes. An item added above the top one is therefore
  out of view, also when the list stood at its very beginning. `reset` begins again at the top, for
  other contents; `refresh_item` asks for an item that changed.
- `show_item` scrolls an item into view.

Measured in demo 33 (`scrolling_benchmark`, release, Windows, 1600 × 900, without drawing): an update
takes 0.2 µs at rest; while scrolling 25 µs with 100 cards and 23 µs with 1000 or 100,000 (median),
and 82 to 88 µs at the 95th percentile, mostly when a row comes into view.

### Sound

`feather-audio` (crate `feather_audio`) plays any number of sounds at once (64 by default) through
a mixer. It doesn't depend on the engine: a sound is made of a file's bytes.

```rust
let mut audio = Audio::new(AudioSettings::default());
let click = Sound::decode(&assets.get_asset("click.wav")?)?;   // WAV or MP3
let song = Sound::decode(&assets.get_asset("song.mp3")?)?;

audio.play(&click, PlayOptions::default())?;   // each `play` is another voice

let speed = Param::new(0.5);
let voice = audio.play(&song, PlayOptions {
    region: Some(12.0..18.5),                  // seconds, played over and over
    volume: 0.8,
    effects: vec![Box::new(TimeStretch::new(speed.clone()))],
    ..Default::default()
})?;
speed.set(0.7);                                // while it plays
voice.seek(14.0);
voice.position();                              // seconds in the sound, what is heard now
voice.position_at(moment);                     // at a frame's moment: see "Frame pacing"

// on_update: audio.update();   on_suspended: audio.suspend();   on_resumed: audio.resume();
```

- **`Sound`** is decoded whole, into 16-bit samples in memory (a stereo song of 4 minutes takes
  about 42 MB), and shared: cloning it is free, and many voices can play it. Decoding a song takes a
  while; it can be done on another thread.
- **`Voice`** is the handle to one playing: volume, pan, pause, stop, seek, the region to loop.
  Changes fade over a few milliseconds, so they don't click. Dropping it leaves the sound playing
  to its end, so a click needs no bookkeeping; a looped or paused voice stops with it.
- **Effects** belong to a voice and run in the order they are given, before the mixer.
  `TimeStretch` (20 to 200 % of the speed, at the same pitch) and `LowPass` come with the crate.
  A `Param` is a number the app changes while the effect uses it; one can drive several voices.
- **The mixer** works at 48 kHz in stereo and converts every sound to that. What is louder than
  the output can take is clipped, and counted in `Audio::stats`.
- **`Audio::update`**, called every frame, frees finished voices and opens the output again when
  it failed or went away. With no output at all everything works, silently.
- **In the background** the app decides: without `suspend` the sound goes on on Android.
- **Tests** should use `Audio::silent`, which never opens an output; `Audio::render` gives the
  samples.

An effect of the app's own implements `Effect`. It asks its input for as many samples as it needs,
so it can take fewer or more than it gives. This one makes a tremolo:

```rust
struct Tremolo { rate: f32, time: f32 }

impl Effect for Tremolo {
    fn prepare(&mut self, sample_rate: u32) {
        self.rate = 1.0 / sample_rate as f32;
    }

    fn process(&mut self, input: &mut dyn Input, out: &mut [Frame]) -> usize {
        let frames = input.read(out);
        for frame in &mut out[..frames] {
            let volume = 0.7 + 0.3 * (self.time * 6.0 * std::f32::consts::TAU).sin();
            self.time = (self.time + self.rate) % 1.0;
            *frame = frame.map(|sample| sample * volume);
        }
        frames   // fewer than asked: the sound has ended
    }
}
```

`process` runs on the sound's thread, which must never wait: allocate in `prepare`, and take no
locks. An effect that changes the time also tells its `rate` and what is `pending`, so that
`Voice::position` stays right; one that remembers samples forgets them in `reset`, called when the
voice moves. How it all works: [doc/archive/done-audio-plan.md](doc/archive/done-audio-plan.md).

### Files the user chooses

`feather-files` (crate `feather_files`) shows the system's file dialogs, on Windows and Android, and
gives lasting access to the files and folders chosen in them. It doesn't depend on the engine, nor
the engine on it. The app's own files don't need it: see [Storage](#storage).

```rust
let mut dialogs = Dialogs::new();               // on Android: Dialogs::android(&app)

let question = dialogs.open_file(&[
    FileFilter::new("Songs", &["gpd"]),
    FileFilter::new("Tabs", &["gp3", "gp4", "gp5", "gpx", "gp"]),
]);
dialogs.save_file("My song", &FileFilter::new("Songs", &["gpd"]));   // suggests "My song.gpd"
dialogs.choose_folder();

// on_update, every frame:
while let Some((id, answer)) = dialogs.take_answer() {
    match answer {
        Answer::File(file) => ...,              // opened or saved: `id` tells which
        Answer::Folder(folder) => ...,
        Answer::WrongKind { name } => ...,      // a file, but none of the filters matches
        Answer::Cancelled => ...,
        Answer::Failed(error) => ...,
    }
}

// On a worker thread:
let bytes = file.read()?;
file.write(&bytes)?;                            // replaces the contents
let listing = folder.list()?;                   // files (name, size, time) and folders
let new = folder.create_file("My song.gpd")?;   // never replaces one: ask it for its name

// In the app's settings:
let text = file.to_string();                    // or with serde
let file: UserFile = text.parse()?;             // opens, reads and writes after a restart too
```

- **Asking returns at once** and the app goes on. On Windows the dialog is on a thread of its own:
  frames and sound go on, while the window it belongs to, in full screen too, takes no input. On
  Android the picker is another activity, and the app is in the background meanwhile; the answer
  waits until it draws again.
- **One dialog at a time.** A question asked while one is open is answered
  `Failed(DialogError::AlreadyOpen)`; the open dialog isn't disturbed. `is_open` tells.
- **The wrong kind.** Android's picker shows every file, and on Windows any name can be typed. The app
  gets `WrongKind` with the file's name, to say so and ask again, and no access to the file.
- **Saving** gives a file that is there: a new, empty one, or the one the user agreed to replace, still
  with its contents. The user may have changed the name: ask the file.
- **`UserFile` and `UserFolder`** are the same types on both systems, and can be sent to other threads.
  Reading, writing and listing wait for the disk or the cloud, so call them on a worker thread. A
  folder is listed with one question to the system; its `folders` are listed one by one.
- **Errors** (`FileError`): `Gone`, the file was deleted, moved or its drive isn't connected: show it
  as missing. `NoAccess`, the app may not use it: ask the user to choose it again. `Other`, the rest.
  Writing a file that is gone doesn't make it again.
- **Writing** on Windows leaves the old contents or the new ones, whatever happens. **On Android a
  crash in the middle leaves the file empty or cut short.** Keep a copy in the app's own storage until
  `write` returns, if that matters.
- **`give_up_access`**, for what the app forgets: Android keeps at most 512 lasting accesses for an
  app, and drops the oldest without a word. A folder is one, whatever is in it.
- **From a path**: `UserFile::from_path`, e.g. for a file given on the command line.

On Android the activity has to pass the picker's answer on: a few lines in each app, in
[doc/android.md](doc/android.md#file-dialogs). How it all works:
[doc/archive/done-file-dialogs-plan.md](doc/archive/done-file-dialogs-plan.md).

### Uniforms

Materials and nodes each have a list of named uniforms. Before rendering, the engine computes each
node's final (dynamic) uniforms in three layers, each overriding the previous one by name:

1. the uniforms of the node's material,
2. the uniforms inherited from its ancestor nodes,
3. the node's own uniforms.

A node's own uniforms are passed down to its children; its material's uniforms are not.

`Scene::update_nodes` (run by the engine every frame) recomputes a node's uniforms only when
they may have changed: its own (`Node::uniforms_mut` was called), its material's
(`Material::uniforms_mut`), or what its parent passes down; or it has a new parent or material.
A change reaches the node's subtree, and stops where what a node passes down stays the same
(setting a value to what it already was costs the node alone). So a value changed every frame
is cheapest on the nodes that use it, or their nearest common ancestor: set on a root, it makes
every node below recompute. The HUD shows how many nodes were recomputed
(`SceneStats::nodes_updated`).

Uniform names are interned: each name gets a small id (`UniformName`) the first time it is
used, and uniform lists, shader layouts and draw packing compare ids, not strings. Set and look
up uniforms by `&str` as usual (`uniforms_mut().set("tint", 0.5)`); code that sets the same
uniforms often, like a text's glyph nodes, can keep `UniformName::new("tint")` and pass that
instead.

### Textures

An atlas is an image with optional metadata (a `.atlas` file) naming rectangles of it. A
`Texture` is a plain value, not a scene object: get it from the atlas, by name or for the whole
atlas, and give it to a material. A material has four texture slots (`MAX_MATERIAL_TEXTURES`):

```rust
let atlas = scene.get_atlas(atlas_handle).unwrap();
let texture = atlas.get_texture("plate_01").unwrap(); // or atlas.get_full_texture()
scene.material_set_texture(material, Some(texture))?; // slot 0
scene.material_set_texture_at(material, 1, Some(normal_map))?;
```

The shader names its **texture samplers** in slot order: the first samples slot 0, the next
slot 1, and so on. Every sampler of the shader must be one of them, or the shadow map sampler.
Shaders always sample the whole atlas; to use only a texture's rectangle, declare `float`
uniforms for its edges, name them with the sampler and map the texture coordinates with them:

```rust
let names = ShaderUniformNames::matrices("model", "view", "proj")
    .with_texture_sampler("atlas", Some(TextureRectNames::new("umin", "umax", "vmin", "vmax")))
    .with_texture_sampler("normalMap", None); // slot 1, whole image
```

```glsl
layout(binding = 1) uniform sampler2D atlas;
layout(binding = 2) uniform TextureRect { float umin; float umax; float vmin; float vmax; } rect;
...
outColor = texture(atlas, mix(vec2(rect.umin, rect.vmin), vec2(rect.umax, rect.vmax), uv));
```

`v` is 0 at the top row of the atlas image. A sampler whose slot of the material is empty
shows magenta, and a warning is logged.

A normal map goes in its own slot, from a `Linear` atlas. Meshes have no tangents: the shader
builds the tangent frame from screen-space derivatives (see
[doc/scene-format.md](doc/scene-format.md#normal-maps) and demo 22).

#### Cube maps

A cube map is an atlas of six square pictures of one size, the inside of a cube's faces
(`"cube_map"` in a scene file, or `Atlas::new_cube_map` and `Atlas::cube_map_from_rgba`). The
shader declares a `samplerCube` and samples it with a direction, for a [sky](#sky) or for
something that reflects one:

```glsl
layout(binding = 1) uniform samplerCube sky;
...
vec3 reflected = texture(sky, reflect(incoming, normal).xzy).rgb;
```

- **Directions**: seen from the inside, `front` is +Y, `right` +X and `up` +Z. The lower edge of
  `up` and the upper one of `down` are at `front`. Cube maps themselves have Y up and are
  left-handed, so with Z up the shader swaps `y` and `z` (`.xzy`); with Y up (front -Z) it takes
  `vec3(d.x, d.y, -d.z)`.
- It is used whole: no `metadata`.
- An atlas that isn't a cube map in the slot of a `samplerCube`, or a cube map in that of a
  `sampler2D`, shows magenta, and a warning is logged.
- With a 60° field of view on 1080 pixels, one pixel of a face falls on one of the screen at a
  size of about 1870. On the GPU, with mipmaps, faces of 512 take 8 MB, 1024 32 MB, 2048 128 MB.

Demo 38's pictures are made by a script, which runs in Blender (5.3 was used) for its numpy and
JPEG writer, and takes under a minute:

```powershell
& "C:\Program Files\Blender Foundation\Blender 5.3\blender.exe" --background --python tools\scripts\make_sky.py -- apps\testapp\resources
```

With `--labels` at the end it makes faces with letters on them instead, to check which is where;
give it another directory then.

When drawing, the engine adds the node's global transform, the camera's view and projection and
the edges of each of the material's textures under the names given to `create_shader`, then writes every value into the shader's uniform
blocks and push constants by name, at the offsets read from the shader's SPIR-V. A uniform with
no value, a value of the wrong type, or a value the shader doesn't use is logged once as a
warning.

## Scene files

`Scene::load(assets, "name.scene.json")` builds a scene from a JSON file. The full format is
described in [doc/scene-format.md](doc/scene-format.md). The file lists the
atlases, meshes, shaders and materials, and describes the node tree from the root.
Objects refer to each other by name; files are asset names read through the `AssetsProvider`,
so the scene file holds no binary data. The viking room:

```json
{
  "atlases":  [{ "name": "Room atlas", "bitmap": "viking_room.jpg" }],
  "meshes":   [{ "name": "Room", "file": "viking_room.obj" }],
  "shaders":  [{
    "name": "Basic",
    "vertex": "demo_000_viking_room_shader.vert.spv", "fragment": "demo_000_viking_room_shader.frag.spv",
    "model_uniform": "model", "view_uniform": "view", "projection_uniform": "proj",
    "texture_samplers": ["texSampler"]
  }],
  "materials": [{ "name": "Room", "shader": "Basic", "texture": { "atlas": "Room atlas" } }],
  "root": {
    "name": "Scene root",
    "children": [{ "name": "Room", "mesh": "Room", "material": "Room" }]
  }
}
```

| Item | Fields |
| ---- | ------ |
| atlas | `name`, and `cube_map` (six images, see [Cube maps](#cube-maps)), `scene_texture` (see [Scenes in textures](#scenes-in-textures)) or `bitmap` (PNG or JPEG) with optional `metadata` (`.atlas`), optional `color_space` (`"srgb"`, the default, or `"linear"`) |
| mesh | `name`, and one of `file` (OBJ), `cuboid` (optional `x`, `y`, `z` as `[min, max]`; `{}` is a 1×1×1 cube), `plane` (optional `x`, `y` as `[min, max]` and `segments` `[columns, rows]`), `sphere` (optional `radius`, `segments`, `rings`; `{}` is a ball of diameter 1) or `ribbon` (an array of pairs of points, each with `left`, `right`, `left_uv`, `right_uv`) |
| shader | `name`, `vertex`, `fragment` (SPIR-V), optional `model_uniform`, `view_uniform`, `projection_uniform`, `texture_samplers` (required when the shader samples textures: sampler names in slot order, or `{ "sampler", "umin", "umax", "vmin", "vmax" }` objects) |
| material | `name`, `shader`, optional `texture` (`{ "atlas": ..., "name": ... }`; without `name` the whole atlas) or `textures` (up to four, slot by slot, `null` for an empty slot), optional `uniforms` |
| node | all optional: `name`, `mesh`, `material`, `transform`, `visible`, `transparent`, `sky`, `uniforms`, `children` |

- Names must be unique within each list. Nodes are found with `Scene::find_node(name)`.
- Uniform values are written as `{ "<glsl type>": value }`: `float`, `int`, `uint`, `bool`,
  `vec2`–`vec4`, `ivec2`–`ivec4`, `uvec2`–`uvec4` (arrays) or `mat2`–`mat4` (column-major arrays).
- `transform` is either `matrix` (16 numbers, column-major) or any of `translation` `[x, y, z]`,
  `rotation` `[x, y, z]` in degrees (around X, then Y, then Z) and `scale` (a number or
  `[x, y, z]`).
- Unknown fields, duplicate names and unknown names are errors; the message says where, e.g.
  ``node `Scene root`: node `Room`: unknown mesh `Rom` ``.

## Roadmap

- Render more than one scene
- Android support (including an Android `AssetsProvider`)
- Separate the engine into a library crate
