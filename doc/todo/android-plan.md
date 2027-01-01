# Android: open items

The test app runs on Android (see [../android.md](../android.md)); the plan it followed and its
steps are in [../archive/done-android-plan.md](../archive/done-android-plan.md).

## Not checked yet

- The other landscape side (`sensorLandscape`): needs the phone turned by hand (a forced
  rotation through `adb` changed nothing visible).
- Locking and unlocking the screen (goes through the same `suspended` / `resumed` as
  background and back).
- **Back** still ends the app: `request_exit` wakes the event loop since 99c28fe.
- **The display's rate**: a run of demo 26 stays at 60 fps though the display can do 120, probably
  because the engine doesn't ask for a rate.
- **Frame pacing**: the engine waits for the display before `on_update` now, not after it (`FIFO` as
  before): that the time between updates is steady, and background and back, and rotating.
- **The mouse**: steps 4 and 5 of [android-mouse-plan.md](android-mouse-plan.md).
- **The pinch**: on demo 25's map, starting on a HUD button (no click) and on demo 21's scrollbar (the
  knob stays) ([done-zoom-plan.md](../archive/done-zoom-plan.md)).
- **Clicks** by finger: whether the times and distances feel right; demo 26's menu by a long press, and
  not after a slow drag, a pinch or a swipe from the edge; a double tap on demo 25's map; holding a
  scrollbar's knob (demo 21) before dragging it; a button held for more than 0.5 s (no click)
  ([done-click-plan.md](../archive/done-click-plan.md)).
- **Clipping**, in demo 21: lines cut at the view's edges, also after rotating the phone; a `Mark`
  button cut in half, by finger; scrolling by the knobs; the frame rate
  ([done-clipping-plan.md](../archive/done-clipping-plan.md)).
- **Scrolling**, in demos 33 and 21, nothing of which has been tried by finger: how dragging and
  flinging feel (the speed it begins with, how long it goes on), and whether 12 units are the right
  distance; a tap on a card's button, and a drag that begins on one (no click, nothing stays lit); a
  touch that stops a fling; the board in both directions; a pinch while scrolling; a gesture the
  system takes over (from the screen's edge); rotating; the frame rate
  ([done-scroll-area-plan.md](../archive/done-scroll-area-plan.md)).
- **Stacks**, in demo 34: the cards wrap again after rotating the phone, the list scrolls to the last
  one, by finger; a tap on a card's button; demo 33's buttons and demo 26's menu, which are stacks
  now ([done-stacks-plan.md](../archive/done-stacks-plan.md)).
- **Buttons**, in demo 35: taps in the toolbar and the menu; no click on a disabled one; scrolling the
  menu with a finger that starts on a disabled row; a finger held still on a button, on and off (its
  look afterwards, no click); nothing stays lit after a tap; the icons, which are in an atlas of their
  own; the states in demo 26's menu and demos 30, 32 and 33
  ([done-buttons-plan.md](../archive/done-buttons-plan.md)).
- **Demo 26**: the free camera by drag and pinch; the pictures on the
  billboards, the vehicles' interiors, the rooms behind the windows and the people, up close.
- **Demo 28** (mirrors): runs, and the pass's GPU and CPU time.
- **Demo 29** (picking): by finger, and how long a click takes in a large scene.
- **JPEG**: the viking room, a JPEG now, in demos 0, 11 and 23, and how long it takes to decode
  ([done-jpeg-plan.md](../archive/done-jpeg-plan.md)).
- **Demo 30** (sound), which hasn't been run on a phone at all: that it is heard; the time from a
  touch to its sound; whether the line on the waveform agrees with what is heard; the longest mix
  and underruns with the phrase slowed down; silence in the background and going on after it;
  headphones plugged in and out, also Bluetooth
  ([done-audio-plan.md](../archive/done-audio-plan.md)).
- **Demo 31** (ribbons): runs, with the pennant's mesh built again every frame
  ([done-ribbon-mesh-builder-plan.md](../archive/done-ribbon-mesh-builder-plan.md)).
- **Demo 32** (file dialogs), the rest of what
  [done-file-dialogs-plan.md](../archive/done-file-dialogs-plan.md) lists as checked: the three choices
  after restarting the phone; rotating in the picker; a cloud provider whose folders can be chosen.
- **Measurements** in demo 26, the builds or switches in turn: levels of detail, reusing the last
  node's packing (6601a6e), and the GPU's time part by part. Frustum culling and the pipeline cache:
  *Still to measure* in [engine-performance-improvements.md](engine-performance-improvements.md).
- Following `doc/android.md`'s *Setup* on a clean user account or a second machine.

## Ideas

- **Pre-rotation**: pass `current_transform` as `pre_transform` and rotate the projection in the
  engine, avoiding the compositor's rotation pass (Android's recommended Vulkan practice).
- **Validation layers in debug APKs**: put `libVkLayer_khronos_validation.so` from the
  Vulkan-ValidationLayers releases into `jniLibs/arm64-v8a`.
- **`x86_64` for the emulator**: second ABI; the emulator's Vulkan support varies, so a real
  device stays the reference.
- **Density-aware HUD scale**: size the HUD from the screen's DPI (`AConfiguration_getDensity`)
  instead of its height, so buttons are finger-sized on small screens.
- **Release signing** in Gradle, app name per demo.
- **Stale assets**: `build.rs` copies into `assets/` but never removes, so assets deleted or
  renamed in the sources stay there (19 such files in `target/debug/assets` today) and would
  be packed into the APK. Clear the directory first, or copy to a fresh one.
- **Asset enumeration** on Android (`AAssetManager_openDir`; *Asset enumeration* in the missing features note), once the desktop has it.
