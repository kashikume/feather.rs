# Android: open items

The test app runs on Android (see [../android.md](../android.md)); the plan it followed and its
steps are in [../archive/done-android-plan.md](../archive/done-android-plan.md).

## Checked on 2027-01-01

On the Galaxy S25 (Android 17), the debug APK of 9addc90. Touches and the mouse were injected through
Android's input API (what `adb shell input` uses), with several fingers and all the mouse's buttons, not made by
hand: so this says what the app does with a gesture, not how it feels.

- **Runs at 120 fps, drawn right**: demos 0, 11 and 23 (the JPEG), 21, 25, 28 to 35. Demo 28: 4.3 ms of
  the GPU, 2.0 of them the mirrors' passes, and 1.0 ms to collect.
- **Back** ends the app and its process.
- **The display's rate**: a run of demo 26 at Light is at 119 fps, not held at 60 any more.
- **Frame pacing**: demo 33 is shown every 8.33 ms (126 frames: 8.29 to 8.38), also after the background
  and back; one frame of 125 was late during a fling.
- **The pinch**: on demo 25's map, in and out; with a finger on a HUD button, no click; with a finger on demo
  21's knob, the knob stays.
- **Clicks**: a double tap on demo 25's map; demo 26's menu by a long press, and not after a slow drag, a
  pinch or a swipe from the edge; demo 21's knob held for 0.7 s and then dragged; a button held for
  0.9 s isn't clicked.
- **Clipping**, demo 21: lines cut at the edges; a `Mark` button cut in half is clicked where it is seen and not
  above that; both knobs.
- **Scrolling**, demo 33: a drag that begins on a button (no click, nothing stays lit), a fling, a
  touch that stops it (the list stands still, no click), the board in both directions, a pinch while
  scrolling, a touch the system cancels.
- **Stacks**, demo 34: a tap on a card's button; with 40 cards, flung to the last one.
- **Buttons**, demo 35: toolbar, menu, both languages, icons; disabled ones aren't clicked; nothing stays lit.
- **Demo 26**: the free camera by drag and pinch;
  billboards, rooms and people up close.
- **Demo 29**: a tap picks, a drag turns, a tap beside everything clears.
- **Demo 30**: plays, and its player is gone in the background and back after it. No underruns, but the longest
  mix took 102 % of its time (2 ms) at half speed and 98 % at 20 %; 44 % in the first seconds at full
  speed: see below.
- **The mouse**, injected: hover, the left and the right button (6 of 6 each), the wheel (scrolling and zoom).
- **The screen** (`on_display_changed`), demo 36, later the same day with the next version: at rest, turned
  from one landscape side to the other and back (left 103, the others 30 pixels; then right 103), density 420
  and back (2.625, 3), each of the three also changed in the background; no processor time at rest. Turned by
  `adb shell cmd window fixed-to-user-rotation enabled` and `user-rotation lock 1` or `3`, not by hand
  (afterwards `default`, `user-rotation free`, and `user_rotation` in the system settings as it was).

## Not checked yet

- **The screen** (`on_display_changed`): an external screen and a DeX window (size, density, insets and the
  caption bar together); Android 11, without rounded corners; whether the squares of demo 36 look clear of the
  glass's corners, as screenshots don't show them.
- **Text input** ([text-input-plan.md](text-input-plan.md)), demo 37, was checked with injected taps and keys. Left: suggestions,
  autocorrection, swiping and composing; a real keyboard; a floating on-screen one.
- **Keyboard focus and the text field** ([keyboard-focus-plan.md](keyboard-focus-plan.md)), demos 33 and 37, only build so far.
  Left: all of it on the phone.
- **Menus** ([menus-plan.md](menus-plan.md)), demo 40, only built so far. Left: the panel by finger, its rows of 48 dp, dragging
  the long list, the panel beside the cutout, and back (as for popups).
- **Popups and dialogs** ([popups-plan.md](popups-plan.md)), demo 39, only build so far. Left: all of it on the phone. Back
  doesn't reach apps yet: the activity ends the app, also with a dialog open.
- **Resting** ([resting-plan.md](resting-plan.md)), demos 33 and 35 were checked with injected touches. Left: rotating
  while at rest; whether the first touch after a long rest feels late; the battery and the temperature over 10
  minutes, at rest and not, without the charger.
- **By hand**: how dragging and flinging feel, whether 12 units and the clicks' times and distances are right.
- The other landscape side (`sensorLandscape`): works in demo 36, turned through `adb` (above). Left: turned by
  hand, and demos 21, 33 and 34 after rotating.
- Locking and unlocking the screen (goes through the same `suspended` / `resumed` as
  background and back): needs the phone's PIN.
- **The mouse**: step 5 of [android-mouse-plan.md](android-mouse-plan.md), a real one.
- **Scrolling demo 35's menu** from a disabled row: the whole menu fits on the S25, so there is nothing to scroll.
- **Demo 26**: the vehicles' interiors up close.
- **Demo 29**: how long a click takes in a large scene.
- **JPEG**: how long the viking room takes to decode (nothing logs it)
  ([done-jpeg-plan.md](../archive/done-jpeg-plan.md)).
- **Demo 30**, by ear: that it is heard; the time from a touch to its sound; whether the line on the
  waveform agrees with what is heard; headphones plugged in and out, also Bluetooth
  ([done-audio-plan.md](../archive/done-audio-plan.md)).
- **Demo 30's longest mix** at the limit of its time: how often, and whether it can be heard.
- **Demo 32** (file dialogs), the rest of what
  [done-file-dialogs-plan.md](../archive/done-file-dialogs-plan.md) lists as checked: the three choices
  after restarting the phone; rotating in the picker; a cloud provider whose folders can be chosen.
- **Measurements** in demo 26: levels of detail, with pauses to cool down (the phone's warming up hid the
  difference: [2027-01-01_1716_9addc90](../perf/2027-01-01_1716_9addc90.md)); reusing the last node's packing (6601a6e). Frustum culling and the
  pipeline cache: *Still to measure* in
  [engine-performance-improvements.md](engine-performance-improvements.md).
- Following `doc/android.md`'s *Setup* on a clean user account or a second machine.

## Ideas

- **Pre-rotation**: pass `current_transform` as `pre_transform` and rotate the projection in the
  engine, avoiding the compositor's rotation pass (Android's recommended Vulkan practice).
- **Validation layers in debug APKs**: put `libVkLayer_khronos_validation.so` from the
  Vulkan-ValidationLayers releases into `jniLibs/arm64-v8a`.
- **`x86_64` for the emulator**: second ABI; the emulator's Vulkan support varies, so a real
  device stays the reference.
- **Density-aware HUD scale**: size the HUD from the screen's scale factor instead of its height, so buttons
  are finger-sized on small screens, and keep it inside the safe area. The engine tells both now
  (`FeatherApp::on_display_changed`), and demo 36 lays itself out that way. Left: the test app's own HUD and the
  demos' (`set_scale(height / 768)` today), which then have to fit 360 dp of height on a phone.
- **Rounded corners with a changed density**: windows are told a radius of 0 then (Galaxy S25). `Display.getRoundedCorner`
  may still have it; it would be right only for a window that fills the screen.
- **Release signing** in Gradle, app name per demo.
- **Stale assets**: `build.rs` copies into `assets/` but never removes, so assets deleted or
  renamed in the sources stay there (19 such files in `target/debug/assets` today) and would
  be packed into the APK. Clear the directory first, or copy to a fresh one.
- **Asset enumeration** on Android (`AAssetManager_openDir`; *Asset enumeration* in the missing features note), once the desktop has it.
