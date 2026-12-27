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
| `TINT_SIZE=standard` | the interface's size: also `small`, `large`, `larger` and `huge`, and Compact otherwise |
| `TINT_LANGUAGE=uk` | Ukrainian instead of English |
| `TINT_BOARD=1` | every material on one page instead of Tint |
| `TINT_FACE=serif`, `TINT_LINES=words.txt` | what the lyrics are set in (also `modern`, `classic` and `wide`, and rounded otherwise), and other words for them |
| `TINT_PLAYHEAD=ridge` | what the song's line on Now Playing is: also `sand`, `string`, `prism` and `mercury`, and `dots` otherwise |
| `TINT_BACKDROP=mercury` | one background alone: also `prism`, `fluid`, `beams`, `side-window`, `train`, `chladni` and `gradient` |
| `TINT_SONG=3`, `TINT_STILL=1` | with `TINT_BACKDROP`: the colours of the fourth song's cover, and Reduce Motion |

A picture has glass, metal and backgrounds in it as this computer's GPU draws them. It can't show motion, what that costs, the window's frame, or what Windows makes of any of it.

The photos stand for covers and faces that don't exist: [where they come from](assets/README.md).

## Walks through a real window

```sh
scripts/walk-rune.sh                                    # from the repository's root: all of them, in half a minute
scripts/walk-rune.sh --grep 'the player'                # some of them
scripts/walk-rune.sh tests/library.e2e.ts --repeat-each 5
```

[e2e](https://e2e.com), an open-source test runner, starts the study afresh for each walk, presses what a listener would press and looks where it leads. It finds things by their names, the same ones VoiceOver reads out, or by their keys in the views (`getByTestId('bar-open')`). The walks are in `walks/tests`, a few lines of TypeScript each. The window stays out of sight and leaves the focus alone (`src/walked.rs`), so somebody can work at the Mac meanwhile.

They go through what the tests above leave out: a window of the system's own, its keys, and what macOS tells assistive tools. They can't hover or drag, or say how anything looks or moves. A menu opens in the window instead of the Mac's own, what is copied goes to a clipboard of its own, and Tab reaches every control whatever the Mac is set to: by itself it only goes from field to field, unless "Keyboard navigation" is on in the system's settings. e2e reads desktop apps on a Mac only so far, and that part of it is young, so its version is pinned. It wants Node 24.8 or later, and Accessibility and Screen Recording for whatever starts it.

### An AI that looks around by itself

```sh
scripts/walk-rune.sh --explore                          # every goal of walks/goals.txt, four at a time
scripts/walk-rune.sh --explore player numbers           # some of them
```

`e2e explore` hands the same window to the Claude Code of whoever starts it, with one goal and nothing else: no files and no terminal. It tries things for up to ten minutes and writes down what seems wrong, with the steps and a picture, in `walks/.e2e/explore/<goal>/summary.md`. A goal uses about $1 to $3.30 of the plan's allowance at the prices of the API. So it is for once in a while, after a large change, and the walks are for every time.

What it finds is a claim. Of the first 49 about half were right, most of them small; the others were the study's own making or e2e's, and the explorers are told of those now (`walks/explore.config.ts`). Read the source, see it fail in a test, and only then mend it. The best of them no test had looked for: every cover in the window went once it had stood still twice for ten seconds.

Never point either at `tint-rune`: each walk starts the program again, and Spotify counts every sign-in.
