# JPEG images: plan

> Archived on 2026-12-31: done, but for the phone, which is in the open Android items
> ([../todo/android-plan.md](../todo/android-plan.md)). See [Result](#result).

Goal: **the engine loads JPEG images**, each used whole as a texture: an asset, a scene file's
`bitmap`, or bytes in memory. Also what GuitarPrompter needs to port its cover images: decode a
JPEG (or PNG) from memory into RGBA pixels.

**Packed atlases stay PNG only**: the atlas creator, `.atlist` lists and font atlases don't
change. (In the code every texture belongs to an `Atlas`, so a whole JPEG is an `Atlas` object
too, one without metadata.)

Covered item 17 of [missing-features-vs-cpp.md](../todo/missing-features-vs-cpp.md) (JPEG loading), now
in [done-missing-features-vs-cpp.md](done-missing-features-vs-cpp.md).

## What the C++ engine does

`feather::jpeg::read_from_memory(bytes, &width, &height, &pixels)` (`feather-jpeg.h`): decodes a
JPEG in memory into 8-bit RGBA pixels, alpha 255. Returns `false` on failure. Two
implementations, chosen at compile time:

- **Windows** (`feather-jpeg.cpp`, when `FEATHER_HAS_LJPEG`): **libjpeg**, found by CMake
  (`find_package(JPEG REQUIRED)`, from vcpkg). Errors go through `setjmp` / `longjmp`, because
  throwing from libjpeg's error callback crashed release builds on broken files. Rows are read
  one scanline at a time and expanded from RGB to RGBA.
- **Android** (`feather-jpeg-android.cpp` → `feather-image-android.cpp`): the NDK's
  **`AImageDecoder`** (API 30+), asked for `RGBA_8888`. The same function decodes PNGs on
  Android (`feather-png-android.cpp`), so Android doesn't link libpng nor libjpeg.

Limits and bugs:
- The libjpeg path assumes 3 components per pixel: a **grayscale JPEG** (1 component) is read
  past its row buffer, giving garbage or a crash. CMYK JPEGs fail the same way.
- Windows and Android decode with different libraries, so pixels can differ slightly between
  platforms (IDCT and upsampling differ).
- The engine itself never uses JPEG: atlases are PNG only (`Atlas::CreateFromPngFile`, and
  materials append `.png` to atlas names). JPEG decoding is only a utility for the app.
- EXIF orientation and ICC colour profiles are ignored (by both paths).

## What GuitarPrompter does with it

Song **cover images**, the only use:

- `CoverImageLoader` loads a cover from a file (`.png`, `.jpg`, `.jpeg`), from a song document
  (stored with its type, `"png"` or `"jpeg"`), or from an MP3's ID3v2 picture frame (by MIME
  type, `image/jpeg` or `image/png`). It checks each file by decoding it, trying the format the
  extension suggests first, then the other one.
- `GenericBitmap::CreateFromJpeg` / `CreateFromPng` decode it to RGBA; the library scales it to
  256 × 256 (`BitmapTools::scaleTo`, GuitarPrompter's own) and makes an atlas from the pixels
  (`Atlas::Create(w, h, RGBA, data)`) to show it.
- The Windows file dialog offers `*.png;*.jpg`.

So a port needs: decoding PNG or JPEG **from memory** to RGBA, telling the formats apart by
content, and an atlas from RGBA pixels (feather.rs already has `Atlas::from_rgba`). Scaling
stays the app's business.

## What feather.rs does today

- The engine decodes PNG only (`atlas.rs`, `read_png_rgba`, with the `png` crate): any colour
  type and bit depth, converted to 8-bit RGBA.
- The atlas creator has a PNG reader of its own (`images.rs`); this plan leaves it alone.

## Proposal

### Decoder: `zune-jpeg`, on every platform

A pure-Rust JPEG decoder (MIT / Apache-2.0 / Zlib), maintained, used by the `image` crate. It
handles baseline and progressive JPEGs, grey, YCbCr, CMYK and YCCK, restart markers, and
outputs RGBA directly; SIMD on x86 and ARM (NEON). Nothing to set up for Android, as with
`png` and `miniz_oxide`.

Rather than the C++ split (libjpeg / `AImageDecoder`), the same decoder everywhere gives the
same pixels on Windows and Android, and keeps the Rust code free of platform `cfg`s.
Alternatives considered: `jpeg-decoder` (in maintenance mode, its authors point to
`zune-jpeg`); the whole `image` crate (many formats and dependencies not needed);
`AImageDecoder` on Android (platform code, and pixels differing from Windows).

Checked in its documentation and source (0.5.19, December 2026), and by the tests:

- Grey, YCbCr, CMYK and YCCK can all be output as RGBA.
- **A truncated file isn't an error** by default: the missing part comes out grey. Strict mode
  makes it one, but also refuses other slightly broken files. We keep the default, as an app
  showing covers would rather show most of a picture.
- The size can be read before the pixels are decoded.
- Arithmetic-coded JPEGs are an error unless its `arith` feature is on; we leave it off. 12-bit
  JPEGs are an error too. JPEG 2000 and JPEG XL are other formats.

### A module in the engine, `imagedecoder.rs`

No separate crate: the engine is the only user. It is public, for apps that want the pixels:

```rust
pub enum ImageFormat { Png, Jpeg }
pub struct RgbaImage { pub width: u32, pub height: u32, pub pixels: Vec<u8> }
pub fn detect_format(bytes: &[u8]) -> Option<ImageFormat>;  // by the first bytes
pub fn decode_rgba(bytes: &[u8]) -> Result<RgbaImage>;      // PNG or JPEG
```

- **Format by content, not by extension**: PNG starts with `89 50 4E 47 0D 0A 1A 0A`, JPEG with
  `FF D8 FF`. A `.jpg` that's really a PNG still loads (GuitarPrompter meets such covers). An
  unknown format is an error naming both.
- PNG decoding is `read_png_rgba`, moved from `atlas.rs` unchanged.
- JPEG: grey becomes R = G = B, every pixel gets alpha 255.
- **Limit**: an image wider or higher than 16384 is rejected before its pixels are decoded, for
  both formats, so a damaged header can't ask for more than 1 GiB.
- **EXIF orientation and ICC profiles are ignored**, as in C++ (see [Decisions](#decisions)).
- `zune-jpeg` and `zune-core` get `opt-level = 3` in the dev profile, like the other decoders.

### Engine

- `Atlas::new_from_image(assets, bitmap, metadata, name, color_space)`,
  `Atlas::new_from_image_bytes(bytes, name, color_space)` and
  `Scene::create_atlas_from_image(assets, bitmap, metadata, name, color_space)`: PNG or JPEG.
  The `_png` functions stay, calling them, deprecated in their documentation; the workspace's
  callers switch.
- Scene files: `bitmap` may be a PNG or a JPEG.
- `metadata` isn't refused with a JPEG (the code is shared), but the documentation describes it
  for PNG atlases only: JPEG has no alpha, and its 8 x 8 blocks smear colours across the borders
  of packed images.
- The documentation advises PNG for normal maps too: JPEG's losses show in the lighting.
- Errors name the asset and the format found: "Cannot read image asset x.jpg (JPEG): ...".

### Test app

`viking_room.png` (1.0 MB, a photo-like texture) becomes `viking_room.jpg` (quality 90), in the
two scene files that name it: demo 0's and demo 11's. Demo 23 shows it too: its cinema screen
plays demo 0's scene.

## Steps

1. **`imagedecoder.rs`**: detecting, PNG moved, JPEG with `zune-jpeg`, the limit, errors. Tests on
   small files in `testdata/` made with Pillow: baseline, progressive, grey, CMYK (Adobe's are
   stored inverted), 4:2:0 and 4:4:4, restart markers, a PNG named `.jpg`, compared with Pillow's
   pixels (a few levels of difference are allowed: IDCTs differ); a truncated file loads; a
   damaged header, a too large size and an unknown format fail.
2. **Loading**: the `_image` functions, the `_png` names calling them, scene files. Tests: a JPEG
   from an asset, from bytes and from a scene file.
3. **Test app**: the room as JPEG; demos 0, 11 and 23 checked on Windows and on the S25; file
   sizes and decode times, PNG against JPEG, recorded.
4. **Docs**: README (features, loading, the scene file table),
   `doc/scene-format.md` (`bitmap`, errors, examples naming `viking_room.png`), the comments
   naming it, `missing-features-vs-cpp.md` (item 17 removed, items renumbered), `doc/android.md`
   if the APK's size changes noticeably. The plan moves to `doc/archive`.

## Decisions

Agreed on 2026-11-12:

- **Names**: `Atlas::new_from_image`, `Atlas::new_from_image_bytes` and
  `Scene::create_atlas_from_image` are added; the `_png` names stay as deprecated aliases
  (accepting JPEG too), and the workspace's callers switch to the new names.
- **Demo assets**: demo 0's room texture becomes a JPEG.
- **EXIF orientation**: out of scope. Pixels come as stored; applying the orientation may be a
  later feature.

Changed on 2026-12-31:

- **Engine only, not packed atlases.** Dropped: JPEG in `.atlist` lists, the JPEG image in demo
  2's atlas, and the shared crate `feather-image`, which was only there for the atlas creator.
  The atlas creator's own faults (it panics on 16-bit and indexed PNGs, and reads each image
  twice) are left as they are.

## Result

Done on 2026-12-31, as planned.

- The six test JPEGs (`crates/feather/testdata/jpeg`, made by
  `tools/scripts/make_jpeg_testdata.py`) differ from Pillow's pixels by at most 3 levels.
- `viking_room`, 1024 x 1024, decoded on Windows (release build, median of 20):

  | File | Size | Decoding |
  | ---- | ---- | -------- |
  | PNG  | 1061 kB | 12.8 ms |
  | JPEG, quality 90 | 188 kB | 3.7 ms |

  Measured by the ignored test `decoding_time` in `imagedecoder.rs`.
- Demos 0, 11 and 23 were looked at on Windows: the room is as it should be.
