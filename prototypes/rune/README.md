# The study: Tint's Rune interface over a made-up session

The shared interface (`../../rune`, crate `tint-ui`) with nobody signed in and nothing real behind it: no login, sound, browser or network. `src/fixture.rs` is a `Backend` that answers every command at once from sample songs, so pages and controls can be tried and photographed. Nothing here ships. The program that signs in to a real account is `../../rune/host` (crate `tint-rune`), and `../../plans/rune-migration.md` says where the whole port stands.

From `../../rune`, `cargo run --locked -p tint-rune-study` opens it in a window. The visualizer and the live backgrounds move to a made-up beat.

## Without a window

```sh
cargo test --locked -p tint-rune-study
cargo build --locked -p tint-rune-study
target/debug/tint-rune-study --list-scenes
target/debug/tint-rune-study --scene home --snap home.png --at 1.6 --size 1360x860 --scale 2
```

A scene is the window in one state; `src/main.rs` lists them. `--at` is the second the picture is taken at, `--size 940x600` the smallest window, and `--tree tree.json` writes down where everything was laid out. These flags work in debug builds. A release ignores them and opens its window, unless it is built with `--features rune/tooling`.

| Environment | What it does |
|---|---|
| `TINT_SIZE=standard` or `large` | the interface's size, which is Compact otherwise |
| `TINT_LANGUAGE=uk` | Ukrainian instead of English |
| `TINT_BOARD=1` | every material on one page instead of Tint |
| `TINT_FACE=serif`, `TINT_LINES=words.txt` | what the lyrics are set in (also `classic`, `rounded` and `wide`), and other words for them |
| `TINT_BACKDROP=mercury` | one background alone: also `prism`, `fluid`, `beams`, `rain`, `highway`, `chladni` and `gradient` |
| `TINT_SONG=3`, `TINT_STILL=1` | with `TINT_BACKDROP`: the colours of the fourth song's cover, and Reduce Motion |

A picture has glass, metal and backgrounds in it as this computer's GPU draws them. It can't show motion, what that costs, the window's frame, or what Windows makes of any of it.

The photos stand for covers and faces that don't exist: [where they come from](assets/README.md).
