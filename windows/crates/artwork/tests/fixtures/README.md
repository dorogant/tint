# What the Mac gave

Everything here was written on a Mac by the Mac app's own cover-colour code, so that
the Rust port can be held to it without a Mac: `harness/Harness.swift`, compiled with
`Sources/Floe/Images/CoverPalette.swift` as `scripts/test-palette.sh` compiles it
(`harness/build.sh`), on an Apple M3 with macOS 27 and Swift 6.4. Written 2026-12-02.

No file here is a real cover. The covers are drawn by `tests/common/mod.rs` (flat
colours, gradients, greys, mostly black with one accent, noise, a field of coloured
discs) or by the harness's copy of the drawing code in `Tests/PaletteTests.swift`.

File | Holds | Read by
---|---|---
`palette.json`, `covers` | For each drawn cover: a hash of its bytes, the 32x32 pixels Core Graphics drew for the extractor (`cg32`, hex RGBA), and Swift's accent, five colours, neutral verdict, source and highlight | `tests/palette.rs`
`palette.json`, `shades` | For 22 fixed colours: `shades(of:)`, `highlight(of:)`, luminance, dark-text verdict, HSV, OKLab and the colour back from OKLab | `tests/palette.rs`
`palette.json`, `synthetic` | The same as `covers` for the seventeen covers of `Tests/PaletteTests.swift`, with what each was drawn to show | `tests/palette.rs`
`palette.json`, `decoded` | For each file in `encoded/`: ImageIO's 96-pixel thumbnail (ArtworkCache's options) read by Swift | `tests/decode.rs`
`palette.json`, `thumbnailSizes` | The size ImageIO makes a thumbnail, for shapes and limits | `tests/decode.rs`
`synthetic/*.png` | Those seventeen covers at 192 pixels, as the Mac drew them | `tests/palette.rs`
`encoded/*` | Drawn covers encoded by ImageIO: a baseline, a progressive and a one-channel JPEG, a PNG, an interlaced PNG and a half-transparent PNG | `tests/decode.rs`, `examples/measure.rs`
`imageio/blobs-640.96.png` | ImageIO's own 96-pixel thumbnail of `encoded/blobs-640.jpg` | `tests/decode.rs`

Numbers are written as the shortest text that reads back as the same `Double`.

## Writing them again

When `CoverPalette.swift` changes, port the change, then on a Mac:

```sh
cargo run -p tint-artwork --example covers -- /tmp/artwork-covers
harness/build.sh <repository root> /tmp/artwork-harness
/tmp/artwork-harness/harness /tmp/artwork-covers <this folder>
cargo test -p tint-artwork
```

The harness reads the covers as raw bytes, so both languages start from the same
pixels. It opens no window, plays nothing, uses no network and never starts Tint.
