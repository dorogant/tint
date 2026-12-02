# What the Mac drew

Everything here was written by the Mac app's own code, so that the Rust port can be
held to it without a Mac: `harness/Harness.swift`, compiled with the sources that
`scripts/test-background.sh` compiles (`harness/build.sh`), running Swift's
`BackgroundAnimator` and the production Metal renderer offscreen on an Apple M3.
Written 2026-12-02; the same bytes come out of the Mac sources on this branch.

File | Holds | Read by
---|---|---
`state-<n>-<name>.png` | Fluid at 973x616 as Metal drew it: the texture's bytes as they were (premultiplied by the alpha of 229/255, so a viewer shows them a little dark) | `tests/metal_reference.rs`, `examples/render_png.rs`
`state-<n>-<name>.txt` | The `FluidUniforms` that picture was drawn from, and a hash of its bytes | the same
`sequence.txt` | A scripted run of the animator (playing, a cover change, a pause to rest, playing again, every setting, clamped steps) with Swift's uniforms after every step | `tests/animator.rs`
`frames-<track>.txt` | The Mac analyzer's frames for the synthetic tracks of `Tests/BackgroundTests.swift` | `tests/animator.rs`, `tests/fluid.rs`
`palettes.txt` | The palettes those tests use, as `CoverColorExtractor` gave them | all of them

The four pictures:

1. `quiet-ocean`: default settings, three seconds of a soft pad. No energy, no glow.
2. `loud-sunset`: default settings, a groove, three display frames after a kick: glow 0.56, breath 0.69.
3. `clear-neutral`: blur 0 (the shader's extra fine current), glow, punch and speed at 2, ten seconds of loud music: flow clock 15.6, glow 2.05.
4. `winddown-navy`: blur 2, 0.7 s into the wind-down after a pause (momentum 0.25) and 0.7 s into a palette crossfade.

Numbers are printed with nine significant digits, which gives back the same `Float`.

## When the Mac's Fluid changes

Port the change, then write the fixtures again on a Mac and run the tests:

```sh
harness/build.sh <repository root> /tmp/backdrop-harness
/tmp/backdrop-harness/harness <this folder>
cargo test -p tint-backdrop
```

The harness draws offscreen: it opens no window, plays nothing and never starts Tint.
