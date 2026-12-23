# Tint: one Rune UI on Mac and Windows

**Working branch:** `liquid-look`, started at `87b3304` (main), never pushed; there is no pull request. It carries on from
`codex/rune-migration`, which stopped at `8d6cc68`. What follows was checked against `a20d8d3` (2026-12-22).

Tint is a Spotify player. The Mac app people use is SwiftUI (`Sources/Floe`), the Windows one is drawn in Slint on the
`windows` branch. This port puts one interface in the place of both, in Rust on the UI framework Rune. Keep the Swift app
and Windows app buildable and available for comparison. This is a staged replacement, not a reskin or a flag day. Do not
remove a working feature to get a green build.

- **Where it is.** Every page of the Mac app has moved, and a program of its own signs in, plays and saves. About 880 tests
  pass on made-up data, on a Mac and on Windows. On the owner's Mac and on their Windows PC it is signed in, plays, and was
  used by hand on 2026-12-22, page by page and background by background. On the Mac nobody has heard it yet: it was muted,
  and macOS' question about the sound is the owner's to answer.
- **To read this in an hour:** read to the end of the safety rules, then "The code" and "How the shared interface is built"
  with `rune/src/app.rs` open beside them. Build the study, photograph a few scenes, and read the section on what you came
  to change. Nearly every source file starts with a `//!` paragraph on what it is for: trust that over this.
- **Before you stop:** tick what you finished and correct what this says of the code you changed. Write down here only what
  the code can't say. Look at `git status --short --branch`, new files included; don't assume the author before you
  committed everything. A red test with a way to reproduce it is worth more than a deleted assertion.

## The destination

One Rust/Rune window tree, one set of navigation and interaction rules, one shared application model where possible. Retain small native hosts for things that actually belong to an OS. The same source should build twice; there is no universal executable. Replacing SwiftUI **does not** replace AppKit, AVAudioEngine, MediaPlayer, WebKit, the Metal effects or signing. It also does not port Windows' WASAPI, DPAPI, SMTC, or installer to macOS.

| Boundary | Owns | Must not own |
|---|---|---|
| `rune/` | Typed routes, shell, reusable Rune views, input, layout and presentation state | Login tokens, network clients in views, PCM, another playback state machine |
| Domain | Library, playback decisions, history, lyrics, artwork limits, settings validation, ordered events and commands | Rune elements, window handles, display clocks |
| Platform | Window lifecycle, audio output/tap, media keys, secure storage, browser integration, power/motion settings, update/install | A second set of pages or business rules |
| Study/example + tests | Invented content, fixed clock/time zone, deterministic interactions and screenshots | Default launch, real logins, network, real players or writes to user state |

Use the Swift app at this branch's base as the behavior oracle. Start from `docs/REFERENCE.md` and `Sources/Floe/App/FloeApp.swift`, not just the screenshots. Read the corresponding Rust implementation at `git show windows:windows/...` or `git show a05b777:windows/...`. That branch has a **Slint** shell, not Rune. Reuse its headless crates, not its global UI bindings. Never depend on a sibling checkout, symlink or absolute path. Initially pin proven crates to exact revisions; consolidate into a common local workspace when both consumers can follow it. Do not import unrelated Windows branch history, its patched graphics stack or a second copy of the Swift tree.

### Non-negotiable safety rules

1. Never launch, install, replace or self-test the owner's live app. No Soloist, real browser sign-in, audio device, taps, stream changes or reading the user's library to make screenshots. Use offline harnesses. Do not push, release, sign or change version without explicit approval. Keep the existing default build intact.
2. Display name **Tint**. Preserve `Floe`, `com.antonchurchyn.floe`, `floe_core`, `-Floe…`, `FLOE_…`, existing URLs, preference keys, `Application Support/Floe` and credentials. Do not store API keys, client IDs, personal data, update keys, dumps, real logs or history fixtures in Git. Never redistribute a Soloist binary.
3. Keep a single writer per store. A reader must not compact or upgrade the live file. Test round trips with throwaway directories and a prior-version reader; never silently start a second account store. Make migrations reversible before enabling writes. Don't expose credentials, token-bearing events or arbitrary URLs in view state, the Rune tree or logs.
4. No real-time work in the UI reducer. No image decode, network, blocking waits, graph edits, filesystem operations or scans of a 20,000-play history in a view. Effects report typed results, not closures retaining windows. Reject stale replies by account/session generation **and** query/request/track identity (A → B → A matters). On sign-out invalidate, cancel and clear before repainting. Keep user commands ordered; coalesce only replaceable measurements such as position or the latest analysis frame.
5. No second application event loop on the Mac main thread. Prove any native bridge in isolation with teardown, callback threading and lifetime tests first. If calling Swift from Rust, marshal model access to the main actor, construct framework callbacks off that actor, use opaque handles with one destroy path and never unwind across the ABI. If a capability cannot be reached safely, stop at a disabled control and record the gap.

**What those rules come to today.** The study (`tint-rune-study`) is the offline harness. The real host (`tint-rune`) is
started by the owner, or by an agent when the owner asked for a test of it and is away: muted first, signed in nowhere, and
what was changed (a like, the volume, a setting) put back. Its own tests talk to a stand-in for Spotify on 127.0.0.1 and to a
made-up computer. The
port is a second Tint beside the first, on purpose: `com.antonchurchyn.floe.rune` is its bundle and single-instance ID,
`Application Support/Floe/Rune` its folder, and its Spotify sign-in and Soloist profile are its own, since two programs with
one refresh token would sign each other out. It reads the other Tint's Soloist key and history and never writes them. Don't
open, list or print `Application Support/Floe` or `~/.config/tint`: credentials, real history, the update key. Rune owns the
main thread's one event loop, and no Swift is called: what belongs to the system is Rust in `rune/host`.

## The sequence, and what is left of it

`[x]` done and tested on made-up data, `[~]` partly, `[ ]` not started. Complete means behaviour tests, a real data
boundary, both target checks and a comparison with the reference, not a convincing picture.

1. **Seed the shared interface, prove a real data path without accounts**
   - [x] Rune and the lockfile pinned; navigation as on the Mac; sample data in the study only; the listener's own Stats,
     compared with the Swift models' numbers (`rune/tests/swift.rs`).
2. **Native hosts and playback**
   - [x] The bar, scrubbing, volume, notices, Queue and Devices. The Windows player crate behind `rune/src/spotify.rs`,
     running Soloist; librespot is left out on purpose. A trace runner for both apps was planned and never made:
     `rune/tests/spotify.rs` replays the cases against the real crate instead.
   - [~] One window on each system, with its frame, buttons, menus, keys, remembered place, sleep and quit. Left, on a Mac:
     a night's sleep with it open, a display of another density.
   - [~] Sound: the tap, the analysis, the equalizer, media keys and the system's panel. Left: a run on a Mac that is heard.
3. **The shell and the real library**
   - [x] Toolbar, sidebar, sizes, welcome page, expired sessions, toasts, menus, shortcuts, links dropped and copied.
   - [x] A sign-in kept between runs, paging, Spotify's limits, edits put back when Spotify refuses them.
   - [x] Every library page, search, covers and their colours, Stats with Spotify's ranking, Mix.
   - [~] Accessibility: controls have a role and a name; less transparency, more contrast and less motion are honoured
     where the system asks for them. Left: somebody with VoiceOver or Narrator, input methods, Windows' contrast themes
     in their own colours.
4. **Player surfaces and live rendering**
   - [x] Now Playing, lyrics, TV mode, the visualizer; eight backgrounds, their knobs, and the look that picks itself.
   - [~] The graphics path, measured on an M3 and on the Intel chip of a laptop with Windows, and what a made-up evening
     leaves in memory. Left: other graphics cards, a driver or a display that goes while it runs.
   - [x] Motion only while it is seen, and no more pictures of it than a page needs ("How often it draws").
5. **The rest of the platform, and the change-over**
   - [~] YouTube Music: the site in a web view, heard and steered. Left: a person signing in there, its sound, its keyboard.
   - [~] Settings, both languages, updates, the Mac bundle and its release script. Left: somebody's own update, after 0.5.0.
   - [~] A Windows job on GitHub. Left: running it, a Mac job; install, upgrade and rollback on throwaway profiles.
   - [ ] Switch the defaults only after the owner has seen results side by side, the differences that remain and a tested
     way back. Remove old modules only in reviewed changes of their own, once nothing imports them. Until then the way back
     is the existing app and its build script, not a data migration.

## The code

One workspace, `rune/Cargo.toml`, with four packages. Rune is pinned at `ab5a2f6`. The shared crates (`tint-player`,
`tint-web`, `tint-artwork`, `tint-audio` and four more) come from GitHub, from this repository's `windows` branch at
`a05b777`.

```
rune/  tint-ui, the interface: no account, address, file path or sample data in it
  src/app.rs                    State, Tint, Backend, Intent; window(), poll, on_key, the window's view
  src/{model,settings,navigation}.rs   what pages show; what the listener can set; Navigator, Route, Surface, Service
  src/theme.rs, icons.rs        colours, springs, Scale (the ruler) and its panes; glyphs
  src/motion.rs                 the small motions a press is answered with, and another song's names
  src/words.rs, words/          both languages: t, fill, relay, plurals; the Ukrainian tables
  src/components.rs, controls.rs, form.rs   cover, coin, pill; segmented, toggle, slider; a form's rows
  src/fx.rs                     the materials, and what they stand on; fx/compositor.rs has Gfx, which draws them
  src/pace.rs                   how often the window is drawn while only the music moves it
  src/backdrop.rs, backdrop/    live backgrounds, one file each, and making (their shaders, on a thread); what the window has
                                much of: frost (the one blur), pane, clear, band, depth, coin; the pointer's lamp: wake, gloss;
                                gpu (passes and pictures)
  src/visualizer.rs, looks.rs, looks/   rays, bars, wave; the look that picks itself, by genre or by sound
  src/toolbar.rs, menus.rs      the toolbar, which is the title bar; the one table of shortcuts
  src/library.rs, library/      waiting, failed pages; home, sidebar, collection (any list), order (find, sort), song, sheet;
                                releases (what an artist put out: the shelf and the page of all of it); gleam (what the pointer
                                does to a page's heading)
  src/{search,stats,mix,youtube,connect,welcome,updates,preferences,visuals,appearance}.rs   the other pages and panels
  src/preferences/              the pages of Settings; equalizer has its points and lines in equalizer/chart
  src/search/history.rs         what was searched for before
  src/player.rs, player/        Player and its clock, Notice; bar, progress, wave (Now Playing's playhead), volume, notice
  src/transport.rs, said.rs     the five buttons; what is said in passing
  src/playing.rs, playing/      Now Playing; cover, lyrics, tv
  src/spotify.rs                feature `spotify`: tint-player as a Backend
  tests/                        the bar and the site's bar over a recording backend, the bar over the real player crate
rune/song/  tint-song: how a song is heard and what the live backgrounds make of it, the Mac's own arithmetic and shaders
  src/{analyzer,pitch,memory}.rs   sound to a SpectrumFrame; the melody's line; the phrases that come back
  src/{beat,animator,beams,rain}.rs, shaders/   what moves with it, and the shaders
  tests/swift.rs                compiles the Mac app's files as they are and holds every number to theirs
rune/host/  tint-rune, the program, for both systems
  src/account.rs                Live, the window's Backend: sign-in, settings, who has the sound, quitting
  src/session.rs, session/      one signed-in account: pages, releases, editing, mix
  src/connect.rs, remote.rs     sends commands to Spotify's player, in order; that player as the bar shows it
  src/{catalog,search,artwork,lyrics,history,looks}.rs   what is loaded, and from where
  src/engine.rs, computer.rs    Soloist; the computer as a trait, so tests get a made-up one
  src/sound.rs, sound/          the tap, the analysis; the equalizer's bands and limiter (filter), what else it does (effects)
  src/media.rs, media/          Control Center, Windows' panel, media keys
  src/youtube.rs, youtube/      the site's web view, the script in it (page.js), which pages may open (address)
  src/vault.rs, place.rs        what is kept between runs; the window where it was left
  src/updates.rs, updates/      looking for a newer Tint, proving it, putting it in place
  src/tests.rs, src/tests/      the host against a stand-in for Spotify
  tests/youtube.rs              the Mac's web view, on the main thread, which a #[test] never gets
prototypes/rune/  tint-rune-study: the interface over a made-up session
  src/main.rs, board.rs         the scenes; the materials on one page, a background alone
  src/fixture.rs, catalog.rs    the made-up Backend; its songs and photos
  src/tests.rs, src/tests/      what happens when things are pressed; backdrop draws on the GPU and reads it back
```

## How the shared interface is built

**One state, one way out.** The window's state is `tint_ui::app::Tint`: a `State` that every view reads, and a boxed
`Backend`. A view is `fn(&Tint, …) -> El` and only reads. A handler either changes what is the interface's own (`app.nav`,
`app.toolbar`, `app.settings`, a scrub in progress) or calls `app.send(tx, Intent::…)`, and the backend changes `State` then
or in a later `poll`. A view never decides that a command worked. Every frame begins with `Tint::poll`: it takes in what the
backend has, sends `Intent::Show` when another page is in sight, and has Rune animate what nobody pressed for, such as a
song that ends or a list that arrives.

**A new intent** has to be answered in three places that name every intent, so the build stops until it is: `Spotify::send`
(`rune/src/spotify.rs`), `Session::send` (`rune/host/src/session.rs`) and `Fixture::send`
(`prototypes/rune/src/fixture.rs`). `Live::send` (`rune/host/src/account.rs`) names only what works with nobody signed in
and passes the rest to the session. What the session then ignores is lost without a word.

**Loading.** `Loadable` is `Idle`, `Loading`, `Ready` or `Failed`, and a page draws all four: empty is not loading, and
failed is not empty. Pages are asked for by `Intent::Show { service, route }`, sent from `poll` however the page was reached
(a press, Back, a key, a scene), never by a press handler. A page that waits shows plates where things will be (`waiting`,
`ghost`), one with nothing to list says so (`standin`), one that failed says why and offers another try (`failed`), and a
list that is only short keeps its heading and gets a `remark`; all in `rune/src/library.rs`. `State::say` puts a line over
the bar that goes by itself, so it is never the only place trouble is told.

**Rules that keep it correct.** Each was a bug or nearly one.

- Every handler that sends takes the `Tx`: `.on_press(|app: &mut Tint, tx: &mut Tx| app.send(tx, …))`. `send` stamps
  `state.now`; the last one can be minutes old in a window that rested, and a clock anchored there makes the playhead jump.
- A backend that changes `State` outside `send` returns true from `poll`, or nothing is drawn.
- Rows are keyed by `Entry.id`, not by address or place: a playlist can hold a song twice. A row's handler looks its entry
  up again by that. `Play::InContext` carries the row's place, so the second copy starts where it is.
- `Player.generation` goes up with every start, the same song again included. A seek carries the one it was aimed at;
  scrubs, lyrics and answers for another are dropped (`a_scrub_let_go_on_another_song_is_dropped`).
- A handler asks again what its view assumed. A song can start loading between a press and its release.
- What shows the playing cover asks `State::cover`, and what is lit by it `State::colours`, never `player.track.art`: a cover
  is only asked for as its song begins, and until it has come the last one stands, with its colours (`playing/cover.rs`).
- A control that can't be used is `disabled(true)` and has no handler. Never a button that pretends.

**A playing song costs no view build**, the Swift app's first rule, held by
`a_playing_song_moves_the_bar_without_building_the_view` in `rune/tests/player.rs`. The playhead is a `Tween` the renderer
advances, its two times are `LiveText` set by one wake a second, the compositor moves the visualizer and the materials, and
a lyric asks for a wake at the next line. A drag sets `Live` values and calls `tx.live_only()`; one `Intent::Seek` goes out
on release. Paused, hidden, or with nothing in sight that moves, nothing asks for a wake
(`a_paused_song_and_a_hidden_window_ask_for_nothing`), and every new clock needs the same gates. After a hidden spell
`Tint::set_visible` starts fresh tweens, because the app clock may have stood still.

**Wakes** have keys, `0x7469_6e74_…`: 0001 to 000c are the interface's (0009 is the window's pace), 0101 the host's. A wake
replaces the earlier one under its key, so grep for the prefix before you take one.

**Sizes.** Every length, type size and glyph goes through `app.scale()`: `px`, `label`, `digits`, `symbol`, `headline`.
Literals are the Mac's Compact points, times 1, 1.12 (Standard, the default) or 1.25. Windows' point is larger, so each is a
step smaller there and its Compact is 0.89. A bare literal ignores the setting (hairlines, on purpose). Never multiply by
the display's density as well.

**Words.** Every sentence on screen goes through `words::t`, or `fill` when it has `%@` or `%lld` in it; figures through
`count`, `number` and `length`. The English sentence is the key. Its Ukrainian is in the Mac's table
(`Support/Localizations/uk.lproj/Localizable.strings`) or in `rune/src/words/*.uk.strings`. A backend writes English,
translated when it is drawn (`relay`). Tests in `words.rs` name what is missing or no longer used.

## Changing or adding a view

1. **Read the Swift view and its model, whole.** Write down every number, every state it draws (empty, loading, failed,
   disabled, current, hovered, pressed) and every action. `docs/REFERENCE.md` often says why a number is what it is.
2. **Decide whose state it is.** What is shown goes in `State`, `Loadable` if it loads. What the listener asks for is an
   `Intent`. Changing `state.player` or `state.library` in a handler is the backend's work: stop.
3. **Teach the fixture** to fill the state and answer the intent, at once and simply. Then answer it in the host, with a
   test in `rune/host/src/tests.rs` if it reaches Spotify.
4. **Write the view.** What can be pressed gets a `.key(…)` unique in the window (never the visible words), a `.role(…)`, a
   `.label(…)` and `.focusable(true)`. Handler closures need their types written out. Try long titles and Ukrainian.
5. **What moves by itself gets no view build**: a `Live`, `LiveText` or `Tween`, a hover group, or the compositor. Move and
   fade things; don't lay them out again. The plans beside this one are on the Mac's motion.
6. **Test what it does, not how it looks**: what a press sends, what a late or failed answer shows, a row that is there
   twice, `MIN_SIZE` and `SIZE`. A flow in `prototypes/rune/src/tests`, one part alone in `rune/tests`.
7. **Photograph it** at 1360x860 and 940x600, in Ukrainian and at Large, with a scene for each state. A picture can't show
   motion or cost: say so instead of calling them right.
8. **Run the four checks** under "Build", correct this document, commit with one plain sentence. Don't push.

Don't add a timer or a `poll` that is true every frame (in the Swift app a playhead moved that way took about 15 % of a
core), and don't make the views generic over the state (every call grew two closures). Don't move the Rune pin, run
`cargo update`, edit a Swift file or a `scripts/test-*.sh` for the port's sake, rename anything called `Floe`, or run
`rustfmt`: lines are kept under about 125 columns by hand.

## Rune, as it turned out

Rune is not released yet and its API moves. The checkout cargo made is its documentation,
`~/.cargo/git/checkouts/rune-*/ab5a2f6`: `crates/rune/README.md` first, then `docs/api-index.md`, a line for each function
of `El`, `Cx`, `Tx` and `App`. Grep that narrowly (`grep -n '^- .El::group_' docs/api-index.md | cut -c1-200`). `Live` and
`Compositor` are in `crates/rune-core/src/live.rs` and `crates/rune-host/src/compose.rs`. Rune resembles SwiftUI, GPUI and
CSS and matches none of them: don't write it from memory.

- **The app** is plain `fn` pointers, so its state is one type and the backend boxed. `Cx` has no clock: read `state.now`.
- **Identity.** An element without a key is known by its place among its siblings without one, so when one comes or goes the
  rest are taken for each other. Key whatever has siblings that come and go. A debug build warns, but only of what can be
  pressed: nobody was told that the bars of one period in Stats flew across the lists to become the next one's. Two elements
  with one key make `find` ambiguous. A removed keyed element fades out and stays presented for some frames.
- **Motion.** A change no input caused lands at once unless `tx.animated()` was called, and what was picked in a menu is one
  of those. A later builder call overrides an earlier one. Back, search, sorting and filtering land at once.
- **Bound values.** `live_w_frac` scales the element and not its children, so a thumb is the fill's sibling, bound with
  `live_offset`. `live_text` paints in the box its first text was laid out in: give times a fixed width.
- **Hover and press** without a view build: `hover_group()` on the parent, `group_opacity`, `group_fill` and `group_scale`
  on what is in it; `hover_fill` and `press_scale` on the element itself. Neither hovering nor focusing may move a row.
- **Keys.** Space is `Key::Text(" ")`. `cx.keyboard_focus_only()` in the root view keeps a press from taking the keyboard:
  without it Space after Next pressed Next again. Rune hands a held press to the newest handler at the same path.
- **Layout.** `virtual_rows` builds only the rows in view, and its closures must stand an index that is gone. Nothing
  shrinks unless told (`.shrink()`, `.truncate()`). `center_y()` on a `col()` centres across. Text needs `.wrap()`, and in a
  box of its own `.align(…)` and `.align_y(…)`: `.center()` is for children.
- **An effect slot in what fades** is drawn in a layer of its own with nothing behind it. Glass there needs its picture from
  elsewhere, or it jumps when the page lands: a frosted pane is given the last one it had (`Frost::apart`), a lens the
  window's background, laid under Rune's copy of the layer (`lay_below`). Only `EffectSite.scissor` of such a copy is fresh.
  And what a press brings in fades unless told otherwise (`.transition(Transition::none())`).
- **What leaves is drawn last**, over what takes its place, until it is gone. Two bars, two pages or two panels in the same
  place are both seen for a quarter of a second: only one of them may have controls there, and two texts can't be read. Pages
  turn as `app.rs` has it, what is exchanged within a panel goes through `components::swapped`. A still picture shows none of
  this: draw the first twenty pictures after a press and look at them side by side.
- **Flights** (`.matched(name)`) join any two elements of one name, so the name says which page the cover opens. Without it an
  artist's cover on Home flew to a list of Stats that happened to have the same artist.
- **Two clocks.** `rt.clock`, `tx.clock()` and `poll`'s `now` are the seconds since the window opened. `rt.t`, which things
  move by, goes on by a quarter of a second at most while the window rests. Whatever is noted by one must be read by the
  same one: the wave from Play, noted by the first and drawn by the second, was over before anybody saw it.
  `runtime.frame(dt)` moves both alike, so a test of a window that rested needs `runtime.frame_after_gap(rest)`.
- **Frames.** While `Compositor::animating` is true the display keeps asking for them. One that only a timer asked for isn't
  drawn if nothing painted has changed. A Mac draws a window that is woken with the display's next refresh, Windows at once
  and in the middle of one: pictures asked for by the time that passed come unevenly there, so `Pace` counts refreshes,
  which the host tells it of (`host/src/display.rs`). A wake that is due before the next refresh comes with that refresh
  there, wherever between the two it was set for (`poll_pace.rs` in `rune-host`), so one that is a millisecond early still
  asks for the picture (`EARLY`): told to wait, it came back a refresh late, and so did the next few. `App::ambient_fps`,
  which caps motion no input steers, waits a number of milliseconds there and spoils that; only a Mac has it.
  `App::unfocused_fps` is for a visible window without the keyboard. On Windows `App::on_focus` says false while the web
  view has the keyboard. A `Live` set while the compositor draws, or a smoothed one set again before it rests, has every
  refresh drawn: `runtime.core().animating` and `anim_sources()` say who asks.
- **A covered window.** Windows doesn't say when the last window over ours goes. Rune looks, drawing nothing, but only while
  an element loops: `pace::lookout` is one, invisible, for as long as a song plays. Without it the lyrics stood still until
  the pointer came. Nobody on a Mac needs it.
- **One rhythm.** What goes on with the music goes on in the picture that is due: `Pace::tick` says whether one is. The
  elapsed time had a wake of its own, and the playhead took a step whenever Spotify's answer woke the window. Either brought
  one more picture, and the one before it was seen for half as long as the rest. A resting window that is woken asks `poll`
  first and is drawn if anything changed, a line of text set without a view as well. `frame_after_gap` says false for that:
  a test of how often the window is drawn takes its wakes as `Window::wake` does (`tests/pace.rs`).
- **Layers.** `.opacity()` and `.blur()` on something large, and `.mask_linear()`, are drawn apart, in a layer as large as the
  window, every frame. `El::clip_fade_linear` fades each thing as it is drawn and costs nothing.
- **How a window opens on Windows.** The processor paints its first picture, a few tenths of a second before the graphics chip
  is ready. If anything in that picture needs the chip, Rune hides the window for a second and shows it white after that. Our
  slots don't: `Gfx::render_cpu` has their `effect_fallback` plates painted, so give a new material one. A blur, a mask or a
  turned layer on a page the window opens with does (`tests/opening.rs`). `RUNE_CPU_FIRST=only` with `--snap` shows the picture
  on a Mac. Then the chip draws the same flat plates until a thread has made the glass (`fx::Warming`), which comes out from
  under a picture of them (`fx::Dawn`). What a new material needs belongs in `Cache::new`: made in a frame, a shader holds the
  window up for as long as Direct3D takes over it. What Direct3D made of one is kept for the next start (`host/src/shaders.rs`),
  under the text it was made from, so a changed shader needs nothing done about it. Direct3D makes one pipeline at a time,
  and Rune has ten of its own to make as the window opens: ask for all of a thing's at once (`gpu::at_once`), and they wait
  for that once and not one after the other. Its compiler goes through the whole of an array for each read whose place it
  can't know: over the wake's 1,980 vectors it took 0.9 s, and 0.06 with a texture in their stead (`band.wgsl`).
- **Two shaders paint the window.** One is for plain boxes, words and pictures, the other for everything, at about three times
  the price of a pixel (0.37 against 1.07 ms for a window of an M3 at 2x). Rune takes the first for a whole window or not at
  all, and one scrolling list with round corners or a faded edge is enough to lose it. So nothing that scrolls is cut round:
  the list goes to the panel's straight edges and the panel's own corners lie round it.
- **A shape is shaded as a box.** A triangle or a slanted line costs all of the rectangle it lies in, and a gradient of many
  colours one whole layer for each pair of them. The light on the playing card is a small picture for that reason, and the
  wave round the cover bands that follow it. `Shape::stroke_with` also looks for places where the line crosses itself, in every
  frame: three outlines were 3 to 4 % of a core. `visualizer.rs` lays its own quads (`closed_line`).
- **An outline filled with a gradient** is cut into strips of triangles, and each softens its own edges only: where the corner
  of another meets the outline a pixel is too bright, which is a row of dots along a level line, and now and then two pixels
  are missing. A line in many colours is short strokes with butt ends, each in one of them and a quarter of a point under the
  next, and a `rect_gradient` where it is level (`glowing` in `equalizer/chart.rs`). A faint light may stay an outline.
- **Order.** `.paint_order(n)` is the order among siblings as they are painted, and leaves layout, Tab and what is read aloud
  alone. A state changed by a test outside a handler isn't drawn by `settle`.
- **The wheel** is `.on_wheel(…)`, asked before a list behind it scrolls. The mouse's side buttons reach no view at this pin,
  so they can't be Back.
- **Tests without a window.** `app::window(…).headless_runtime(size, env)` runs the real `poll` and keys; `Runtime::new`
  runs no `poll`, so pages never load in it. `frame(dt)` moves a made-up clock, `presented(key)` is where a thing is drawn,
  `find(key)` where it is laid out, `wake_deadline()` whether a wake is armed. State changed from outside isn't drawn until
  a `poll` says so: use the helpers `arrive` and `arrives`. A right click is `secondary_down`, `secondary_up` and a frame,
  then `popup_menu()`. Effect slots are dropped unless `track_marks` is set.

## Page by page against the Mac app

"The same" means that a difference there is a mistake. Everything else is meant.

| Page | On the Mac | Here |
|---|---|---|
| Welcome, sign-in | `OnboardingView`, `Auth/` | one page of two steps: the library first, playing on this computer second and optional |
| Toolbar | `RootView` | it is the title bar; a small loupe lies on the chosen surface. Queue and Devices aren't in it: with Lyrics they stand beside the volume, in the bar and on Now Playing, and have keys and places in the menus |
| Sidebar, Home, bar | `Sidebar`, `DiscoverPages`, `MiniPlayer` | the same; the wheel over the speaker or its slider turns the volume |
| Playlists, albums, artists, Liked Songs | `CollectionPages`, `TrackList` | a page stands in the light of its cover, and the pointer carries a lamp over that; a list loads as far as it is looked at, and finding or sorting loads all of it |
| An artist's Discography | `DiscoverPages`: one shelf, thirty releases at most | as in Spotify's own app, asked for on 2026-12-22: Popular releases, Albums, Singles and EPs and Compilations to choose from over the shelf, and behind "Show all" a page of every release, the newest first, each with its cover, its songs and Play, or as covers alone; narrowed to a kind, sorted by day or title, searched by name (`library/releases.rs`). Spotify's Plays column can't be had: no answer of its Web API has the number |
| Editing, Queue and Devices | `AddToPlaylistSheet`, `PlaylistEditing`, `ConnectViews` | the same |
| Search | `SearchView` | what was found stays, dimmed, until the next answer is in |
| Mix | `MixView` | Mood and Energy are pickers, not steps called Sadder, Happier, Calmer and More energy |
| Stats | `StatsView` | the same numbers; the chart is a board of dots, a row of them a round length of time |
| Lyrics, TV mode | `LyricsView`, `TVMode` | the same; the words have five faces (`faces.rs`), Rounded unless another is picked in Settings, Appearance. The line being sung rests in the middle of its panel, and in TV mode the cover stays as large as it was: the owner's word on 2026-12-23 |
| Now Playing | `NowPlayingView`, `DiscCover` | laid out for a desk, where the Mac's is a column: the cover, a disc or a card, has the upper part of the page (beside the words if they are shown), and along the foot of the window goes the playhead, a glass caret on a line of live bars, over one row with the song, the transport, and Queue, Devices and the volume. All of it grows with the window (`playing::Plan`). A visualizer that is a strip is the playhead's line |
| YouTube Music | `YouTube/` | the same: the real site, under its own bar on its page and Tint's elsewhere |
| Settings | `SettingsView` | a sheet over the window. No Downloads page, no "Cover backdrop", nothing for librespot. The equalizer has a page of its own and is another one ("The equalizer", below) |
| Visuals, Appearance | `VisualOptions` | Mercury (the default) and Prism are new, and so is the metal of the trim, chrome or gunmetal. The accent comes from the cover from the start. A background is picked by a mark and its name: no pictures of them that move, and no words about them, which are kept for those the picker is read out to |
| Menus, shortcuts, media keys | `FloeApp`, `NowPlaying` | the same, and Up opens Now Playing from the library, as Down leaves it; Windows has no menu bar, keys of its own (`menus.rs`) and its own panel |
| Updates | `Updates/` | a build that wasn't told where releases are says nothing of them. On Windows Tint.exe puts the next one in its own place, since 0.5.3 |

Also left out on purpose: the equalizer on Windows, where nothing can keep the player quiet while Tint plays its sound
instead; "Retry audio effects", since a tap that failed is made anew by itself; "Live background is unavailable".

**Known, and left for now.** Each was looked at and costs more to mend than it hurts:

- An edit that Spotify hasn't answered yet is lost when the listener signs out; at Quit it gets 2.5 seconds.
- Soloist that is started and then loses its Tint before its first event plays on: the guard over it needs its process ID.
- A computer whose clock is put forward while a song plays counts the jump as listening.
- A window in sight with nothing playing still asks Spotify every 10 seconds, or a phone's Play would show late.
- Beams' strobe, off unless asked for, lifts a window over a pale cover to 0.65 of white for a moment.
- `a_change_of_plate_strews_fresh_sand_and_a_change_of_window_keeps_it` fails now and then on the Intel chip while other tests
  run beside it (4 of 26, never alone, never on a Mac): one step of the sand is lost or done twice for the grains that were on
  the chip together. Nobody can see it. The test is right, so it stays.

## The liquid look

The owner asked on 2026-12-20 for the interface in the materials of Rune's "Liquid Lab" demo, all but fire and lightning.
`rune-fx` shades them, and only `rune/src/fx.rs` and `fx/compositor.rs` talk to it. A view places an *effect slot*: an element
without paint whose rectangle and corners the material takes. Rune lays it out, clips, springs and fades it like any other,
and the compositor (`fx::Gfx`) draws it, with no view build. `fx::under(material, radius)` is one to put under a box.

**What a piece of glass stands on** is said by `On`, and decides what it costs. `On::BACKGROUND` is the window's background
as it is, `On::MIST` that background blurred, and `.sheet(veil)` or `.film(veil)` say that such glass lies in between. None
of these needs the window itself: the background is blurred once, small, for all of them (`backdrop/frost.rs`: three passes,
at most 30 times a second). Words are read on a pane half as frosted, where what moves keeps its shapes (`.sheer(veil)`, and
one more small picture while there is one). `On::DRAWN` is whatever is drawn there, and is dear: the window is drawn up to it and copied.
Only the bar over a page that scrolls, the loupe on the surface switch, the playhead's caret, and what stands on Now Playing
and Lyrics over the gradient do that. Two that lie apart share one copy if nothing drawn between them lies under either
(`fx::over`), and for that the page is painted before the toolbar: the loupe costs 0.3 ms of the Intel chip alone, and next
to nothing beside the bar.

| Call | Use it for |
|---|---|
| `s.panel()`, `s.bare()`, `s.reading()` | a page; one with nothing but its place; one of words over a live background |
| `s.floating(on)`, `s.popover()` | the bar; what a button opens, a plain plate |
| `pill(on, height)`, `fx::quiet` | a small control or a group of them, barely lit |
| `segmented(…)` | a choice: `fx::glass_blob`, lit and swelling, for the surface switch, with a loupe over the chosen word (`backdrop/lens.rs`); `fx::film_blob` for every other. `with_coin` and `set_in` show the metal or the face a name stands for |
| `fx::sheet`, `fx::film`, `fx::haze` | frosted; only darker; a sheet's colours over something already soft |
| `fx::sheer` | the pane the lyrics are read on, half as frosted: the owner chose it between the old one and one nearly clear |
| `fx::crystal` | the bar of clear glass round the line being sung: the background sharp, bent at its rim, lit at two corners only (`backdrop/crystal.rs`) |
| `fx::fluted` | ribbed glass over colour, with at most a large title on it: the band behind a page's heading |
| `fx::gloss(cover)` | the pointer's lamp on the cover that heads a page: brighter near it, in the picture's own colours (`backdrop/gloss.rs`) |
| `coin(…)`, `fx::metal_own` | liquid metal: Play and the few buttons that matter most, knobs |
| `fx::mesh_of(colors, seed)` | a cover for what has no picture; Stats' tiles |
| `fx::aura`, `fx::glow` | what is playing, one in a place; a mode that is on |
| `fx::radar`, `waits(app)` | something was asked for and hasn't come |
| `app.ripple(tx, key)` | one shockwave across the window, from the press that starts music |
| `.help(name)`, `.help_above()` | what a button is for: the Mac's own little window there, `s.hint()` on Windows; upwards in the bar |

Blob ids are 1 to 255 for the whole window: 1 the surface switch, 2 and 3 Stats, 20 to 27 the settings, 31 to 38 Mix.

**The owner's rules.** A lit or silver edge is for the surface switch and the playhead only ("the silver rims everywhere in
library doesn't look nice"): small controls faintly, panels, bar and popovers not at all. No metal tubes. What is in the
library lies on plain translucent fills. `radar` only while something is waited for, one at a time. Never fire or lightning,
no scalloped covers. Motion has a cause, and nothing moves under Reduce Motion. White text is readable over every
background, at every size, in both languages. Words on ribbed glass can't be read: it was tried for lyrics.

**For the eyes.** When the system asks every app for less transparency, all glass is a plate (`theme::Eyes`, `fx::solid`):
the Mac app gets that from its glass, which is the system's. More contrast, or one of Windows' contrast themes, has plain
edges as well, and quiet words nearly as strong as the rest. So a view gives words and glyphs through `label`, `digits`,
`symbol` or `ink`, an edge through `hairline`, and glass only through `fx`. To see them: `RUNE_REDUCE_TRANSPARENCY=1` or
`RUNE_INCREASE_CONTRAST=1` before a `--snap`.

**How often it draws.** Materials move only while a song plays in a window that is seen with motion allowed; otherwise no
picture is drawn. What only the music moves gets thirty pictures a second (`pace.rs`): the window is woken for each and rests
in between. Now Playing is drawn as often as the display refreshes, unless the graphics are slow (`fx::is_slow`: those in a
processor, under Windows), and a live background's own picture is made at the refresh nearest to its rate (`backdrop::is_due`).
What a hand moves is drawn at the display's rate on every page. The music's next picture isn't counted from one of those:
under a pointer that moves there is one with every refresh, and the wave and the visualizer stood still for as long. "Second
monitor mode" (`State::front`) has all of it go on while another program is in front; a covered window rests all the same.

**The pointer's lamp** is one light for the whole heading of a list's page (`library/gleam.rs`). The ribs of the glass light up
round it, each in the colour behind it, and swing when it passes: a wave that runs from rib to rib and dies down in a second
or so (`backdrop/wake.rs`). The cover takes the light over as the pointer nears it, and leans to a pointer that is on it, 7° at
most. The handlers only set bound values, and the compositor reads where the lamp is off an element that shows nothing, so
no view is built for any of it. With the ribs at rest nothing asks for a picture. There is no lamp with motion off, nor while
the system asks for more contrast, and where words stand the light has a ceiling (`FULL`). An M3 took 1.10 ms a picture at 2x
with the pointer away, 1.33 with it on the glass and 1.44 on the cover. White laid over a cover is a haze on a dark one and
nothing on a pale one, so what is drawn there multiplies (`Blit::doubling`). Rune's own `.plus_lighter()` and masks have the
driver make its largest shader twice more, on the first picture that has them: the first hover held the window for 0.7 s.
What draws a layer that leans is asked for ahead (`app::AHEAD`), or it would for 43 ms.

**What a picture costs** the graphics chip, in milliseconds, over Mercury in a window of 1374x811 at 1.25x, on 2026-12-22:

| | Home | A playlist | Now Playing | Lyrics |
|---|---|---|---|---|
| Intel UHD at about 1000 MHz | 4.3 | 4.7 | 6.9 | 3.6 |
| M3, whose clock is low for so little | 0.92 | 0.92 | 1.2 | 0.74 |

Now Playing took the Intel chip half a millisecond less before it was laid out for a desk, measured in turn with this one:
its cover, the ring round it and Play are larger. Over Prism, Home takes it 4.6 and Now Playing 7.0. The clear glass round the
sung line, with a shader of its own, costs no more than the frosted one before it did.

Glass is for a handful of places, never a row, a tile or a card. Those four took the Intel chip 6.9, 11.5, 9.1 and 6.1 ms in
the first version that ran there. What made the difference, and is easily undone:

- A pane as large as a page is a `Pane`: one look at a picture that is blurred already. `rune-fx`'s lens works out how glass
  bends, splits and is lit for every pixel, also where it isn't. It is for small things with a lit edge.
- What can't be seen isn't drawn. The background isn't laid where a pane hides it, and has half a pixel a point behind panes.
- What doesn't change is made once: the soft copy of a cover behind a heading (`band`) and behind a page (`depth`).
- No page has a layer of its own ("Layers", above), and no cover on Home a shadow: nobody can see it on pages this dark.
- A small face of metal is a `coin`. `rune-fx` looks at a pixel once, and the horizon reflected in it is a staircase there.
- Clear glass is given the background just as the window shows it (`clear.rs`): a lens writes the pixels along its edge whole,
  mixed with what it was given for them, and any difference is a ring round it. A page without a pane darkens the window's
  background itself (`dusk`), for the same reason. On a frosted page there is a difference: the bar round the sung line has a
  shader of its own, which mixes nothing in at its edge.

**To weigh a picture**, take an optimised build of the test and run it by turns with the build before, nothing else running:
`cargo test --release --locked -p tint-rune-study a_picture_costs_the_chip -- --ignored --nocapture` (`TINT_ONLY=home`).
Unoptimised it measures the processor. A chip with little to do turns its clock down, so neither a percentage in Task Manager
nor milliseconds say much without the clock beside them. Milliseconds times the clock are the chip's steps, which differ far
less from run to run: Mercury looked dearer once when only the clock was lower. `every_scene_costs_the_chip` (`TINT_SCALE=2`)
does the same for every scene of the study, in a minute and a half: compare two runs of it before and after a change to
anything many pages have. A real window takes its scene from `TINT_SCENE`, for the processor's share.

## Live backgrounds

`fx::backdrop(kind)` is a slot like the others, and the window has one: Visuals had a small live picture of each kind and was
the dearest page there was. The stage (`backdrop::Stage`) moves each kind that has a slot, draws it once into a picture of
its own and lays that into the slot. A slot fills the window everywhere in the app, and the shader that lays a picture there
does nothing else (`whole_fragment` in `place.wgsl`): with the corners, the noise and the blending that a smaller slot needs,
laying it took the Intel chip a fifth of all that Mercury costs. Each has a pace and a budget of pixels, so a larger window
hardly costs more. Behind frosted panes it gets half a pixel a point thirty times a second, on slow graphics a third of the
pixels everywhere (`allowance`). Where clear glass on such a pane shows stripes, drops, lamps or sand, quick graphics give
them more: 0.1 to 0.3 ms of an M3. One that nobody shows gives its picture back, and so does a window that is hidden. Their
shaders are made on a thread (`making.rs`), for Direct3D takes seconds over some, and a new kind fades in over the one before.

They hear `Hearing`: the host's sound thread calls `hear` 30 times a second, and a kick in a frame the window skipped is folded
into the next. A frame with `cut` is the first after a pause, a jump or a change of song; the phrases heard so far outlast only
the first of those. A song that nobody here can hear, on a phone or in a player the system won't let Tint listen to, moves them
in a time of their own (`murmur.rs`). The study makes up a groove of 120 beats a minute, with a verse and a chorus that come back.

| Alone, in the same window | Mercury | Prism | Fluid | Beams | Rain | Highway | Chladni | Gradient |
|---|---|---|---|---|---|---|---|---|
| Intel UHD, ms a picture | 2.0 | 2.4 | 2.6 | 2.8 | 2.8 | 3.2 | 6.2 | 1.1 |
| M3, ms a picture | 0.44 | 0.48 | 0.30 | 1.24 | 0.78 | 0.76 | 0.97 | 0.14 |
| Pictures a second | 60 | 60 | 30 | 60 | 60 | 60 | 60 | every frame |
| Million pixels at most | 1.6 | 1.0 | 0.6 | 1.6 | 1.0 | 0.75 | 1.5 | the window's |

- **Mercury** (new, the default) is a tray of liquid metal with a wave equation on it. Once in a bar or two, on a beat, a
  broad low wave runs out from the cover, and is seen by how it bends the lights it passes under (`apart`, `WIDE`). Thrown
  away on the way: a ring at every kick and snare, drawn in lines of light (4.5 a second in a club song, up to fifteen in
  the window at once: the owner found it irritating), lights with flat faces (camouflage), thin tubes (outlines), waves
  sent back by the walls or started in several places (a net), lights further out than the swell leans (a dim wash),
  16-bit heights (grain).
- **Prism** (new, after a wallpaper the owner sent) is a lamp behind slanted glass. Each slat bends it into a ribbon of the
  cover's colours and has a part of the sound for itself, the lowest at the lower left. The slats slide along themselves, one
  up and the next down, each at a speed of its own that rises with its part of the sound (the owner's idea); a kick knocks on
  the middle one and runs outwards. Along a slat the lamp comes again every 1.3 window heights, so that it can slide for ever,
  and as a section begins they slide into line and the lamp is whole for a moment. On Now Playing the lamp stands behind the
  cover. Its light falls off around it: without that a pale cover's chorus was too bright for white text (0.24 on average).
  - The glass is rough, as in that wallpaper (the owner asked for as much of it): in the window's own pixels `rough.wgsl` has
    each grain show the light of another place, up to 0.09 window heights along its slat, so that the edges of the light
    break up into single white specks. A grain never looks over a seam, and those stay sharp. The grain before this one
    threw a third as far and only along the slat, and was seen as a haze. What a grain does is worked out once, for 256 by
    256 of them that lie side by side over the window (`rough.rs`), and nobody can see that they repeat. Worked out for
    every pixel of every picture it took the Intel chip 1.3 ms to lay Prism, and 0.6 to lay a smooth picture.
  - At its seams the glass takes white light apart, whatever the cover's colours are (the owner's next wish): blue is lost
    first and red last, so a slat ends in mint and wine red, and the seam is a thin line from violet to cyan. With the split
    alone made wider, the colours were those of a rainbow and only a few pixels wide. All of it takes a chip a fifth longer
    for a pixel, so Prism has a million of them at most and not 1.3 as before: under the grain nobody can tell.
- **The Mac's five** move by the melody, the chords, the instruments and the phrases that come back, as they do there. All
  of that is `tint-song`: `tests/swift.rs` compiles the Mac's own files and holds each number to theirs, so change the two
  together. **Fluid, Beams and Rain** are drawn by `ported.rs`, **Highway** in passes of its own, and **Chladni** has its
  plates' motion and shaders in its folder. What the Mac does and this doesn't: it folds up to four unread frames into one,
  and each is heard here, up to six.
- **No lightning**, by the owner's rule: Rain and Highway are never told of `settings.background.strobe`, which is Beams' alone.
- **What was mended in the Mac's shaders.** Fluid's noise is worked out in whole numbers (with `fract(sin(…))` its cells had
  straight, hard edges), and a raindrop reads the night as softly as it packs it: a small one was a mosaic. How much it
  packs is worked out with the drop (`drop_packs`), and its rim is a pixel wide at the least. On Highway a lamp is a thousand
  times its wall, and the plain mean of the two is still a lamp: each pixel of a drop looks at four places and weighs them by
  what the eye makes of them (`dulled`), or the lamps in it have stairs for edges wherever the picture is a small one.

`prototypes/rune/src/tests/backdrop.rs` draws them on this computer's GPU, in a window that is never shown, and holds the
rules: they move only while a song plays in a window that is seen with motion allowed, and are one still picture under
Reduce Motion; white text stays readable; at most three flashes of the window a second; nothing is kept for one that isn't
shown. **With no GPU these tests check nothing and pass.**

Three things were wrong and looked right: `place.wgsl` drew every background at half strength, the study worked out a
cover's colours in its own way and was lit dimmer than the program, and a test without `track_marks` looked at an empty
window. And `sin` differs between makers of graphics cards, so noise made with `fract(sin(…))` does too: use tables. A sum
differs as well: Intel's driver works `(i + 1) * k` out as `i * k + k`, but only where the sum is used once, so two cells that
share a corner had it two ways and Fluid's ink had hard edges. Shared corners go through `corners` in `prelude.wgsl`.

## The real host

`account::Live` is the window's `Backend`. It holds the session, the sound, the site, the media keys and the updates.

- **Signing in** is `tint-web`'s, in the listener's browser, with `http://127.0.0.1:8898/callback` as the way back and every
  permission asked for at once. The client ID is the environment's `FLOE_SPOTIFY_CLIENT_ID`, else the listener's own from
  Settings, else the one built in, else a `.spotify-client-id` beside the program. Giving up in the browser goes back to the
  sign-in that was kept. A refused sign-in anywhere ends the session and says so. Soloist's pairing is apart from it.
- **Leaving** is two things. Disconnect Library forgets the library's sign-in, and ends what plays here, which the Mac's
  doesn't. Log Out of Spotify forgets that, Soloist's key and Soloist's own sign-in, and turns playing here off.
- **What is kept** is in one folder with one writer (`vault.rs`): `Application Support/Floe/Rune`, its owner's alone and out
  of backups, or `%APPDATA%\Tint\Rune`, the two secrets sealed by Windows. The secrets are `spotify-grant` and
  `soloist-api-key`; plain are `settings.json`, `window.json`, `sound.json`, `library.json` (pins, hidden artists),
  `recents.json`, `searches.json`, `looks.json`, `genres.json`, `updates.json`, `youtube.json`, and `plays.jsonl` with
  `plays-copied.json`; Soloist has a folder of its own in it. A file that can't be read counts as absent. The other Tint's
  history is copied over with `stats::read`, which only reads: opened as a `History`, a live file could be rewritten.
- **A new default** reaches nobody who has a `settings.json`, which holds every setting, also those nobody touched. For one
  that should, `Settings::DEFAULTS` goes up by one and `held` moves whoever still stands at the old one, once.
- **One session** (`session.rs`) answers for one account. Each load has a thread of its own and comes back through `poll`;
  an answer for a page, a search or a song that is gone is dropped. Commands go out one after the other, in order.
- **Another device plays:** the bar is what Spotify last said, plus what was just asked. It is looked at every 5 s while a
  song plays and every 10 s otherwise, as long as the window is seen. Spotify answers a command before its player has caught
  up, so the next look waits 0.8 s and another follows within 2.5 s; one already on its way is dropped. A song that was
  picked stays on the bar for up to 6 s while Spotify still names the one before. A window that nobody sees asks for
  nothing, but for once a minute while a mix plays there, which would run dry after the two songs Spotify was given.
- **Ten minutes after a pause Spotify forgets the device.** It then names none that is active, while the app that was paused
  is open and has its song. The song stays on the bar, and Play, a song picked on a page and one pressed in the queue wake the
  device that was active last. Until 2026-12-22 the bar was emptied, Space did nothing, and a pick was answered with "No
  Spotify device is active". The same goes for a Tint that has just been opened with nothing active.
- **This computer plays:** Soloist, through `rune/src/spotify.rs`. Never convert a time between the player's `Instant`s and
  Rune's clock: read both at every `send` and `poll`, and anchor there. The engine naming the song just picked confirms the
  pick and is not another start. Never start a second engine, or drain one's events in two places. When it comes up it is
  given what the account has on, and says little of it until it plays: song, artist and place are Spotify's answer to one
  question asked then (`Job::Left`). While another device is the active one, Soloist reports that one's song and volume. The
  bar shows both, and the volume isn't kept for this computer's next start. A song that is stopped while it loads is stopped
  once more if it begins all the same (`hushed`): Spotify says yes to the pause, and its app forgets it now and then.
- **When Spotify refuses the account** (Risks, below), it refuses some questions for hours and answers others. A client of
  `tint-web` that was told to wait asks nothing more until then, so each kind of question has a client of its own
  (`connect::apart`): with one for all, Space couldn't wake a device because the library was refused. Home has the songs
  this computer remembers playing, from `plays.jsonl` through `catalog::played`, under the reason (`Home::note`), and a
  press plays them: that asks Soloist and not the Web API. With no device awake the first of them is the song on the bar
  (`last_played`). A long wait is said as the time it ends.
- **Lists** load as far as they are looked at: all of one took over sixty requests for three thousand liked songs. Edits
  show at once and are put back if refused. A playlist somebody else changed is read again before anything is moved in it.
- **Where a row starts:** a playlist at Spotify's own position, since songs it can't play are left out here. Liked Songs and
  an artist's songs have no list to start in, so the rows round the pressed one are sent. A playlist Spotify won't list for
  a developer app has its heading, a note why, and a Play that works.
- **After an artist's songs** come more of theirs. The page has about ten at first, and Spotify stops after the last of a
  list or begins it again. A song pressed there with fewer than twenty after it is shown at once and waits for one round
  of questions, two pages of search and two albums side by side, at most two seconds: then the list has the next popular
  songs and what only the albums have, and the queue shows them. That is asked once for an artist. Should nothing come, it
  plays with what is here (`runs_out`, `find_company`).
- **What an artist put out** (`session/releases.rs`). Asked for albums and singles together, Spotify tells all the albums
  before the first single, ten at a time to a developer app. Thirty were asked for, as the Swift app still does: of an artist
  with thirty albums no single ever came, and of others only the newest. Now each kind is asked for by itself, the first ten
  with the page (six questions, as many as before), further tens as far as they are looked at. The page of all of them puts
  the kinds together by their day, and ends where one that is still to come may be newer. A release's songs are a question
  too: asked once it has been in sight for 0.2 s, two at a time, by a client of their own, so that a refusal there never holds
  up Play. Finding by name and sorting by it need all, and get ten at a time of each kind; after three hundred of a kind
  (`TENS`) the page says how many it has looked through and asks whether to go on. A refusal of up to 15 s is waited out
  twice, a longer one is said where the list ends, with "Try again".
- **What was searched for** (`search/history.rs`) is the Search page until something is typed: the 24 latest, each once. What
  was picked from the results stands there with its cover, not the half word it was found by. Words are kept when Return was
  pressed on them, or when what they found (or a refusal) was left with nothing picked. It costs Spotify no question until
  one is pressed; a song goes on with its album. The list is changed by the interface and kept by the host on this computer
  alone; signing out empties it. The field's cross stays on Search, where the Mac app leaves it: Escape does that.
- **Sound** (`sound.rs`) is a tap on the player's process, on one thread that sleeps unless a song plays on this computer
  and something needs it. Spotify's own app is only listened to. With the Mac's equalizer on, the tap keeps Tint's player
  quiet and Tint plays its sound instead, about 32 ms later; the quiet ends with the tap, so a crash gives the player its
  voice back. macOS can't be asked whether it gave the permission: after some seconds of silence the listener is told, and
  the next song gets a new tap. In an audio callback there is no allocation, lock, log or call to the interface.
- **The equalizer** is Rustify's (github.com/Davidonchik/rustify), which the owner asked for on 2026-12-22 with a picture of
  it: its six or twelve bands of 6 dB either way, its ready-made curves, effects and limiter, and how its page looks and is
  used. The code is MIT, and Rustify is named in the files it came to, in About and by `scripts/third-party-licenses.sh`. What
  is ours: each output of the computer keeps a sound of its own (`Equalizer::go_to`), the bars behind the bands show the
  song as it leaves the equalizer, though the tap hears it before, and a volume or an effect that is changed glides. The
  sound is taken over only while something of it can be heard (`Voice::shapes`). The ten bands of 12 dB that this app had up
  to 0.5.1, and the Swift app has, are read once from an older `settings.json` (`Tone::from_octaves`): a ready-made curve
  becomes the one of its name, one made by hand is fitted to the twelve. In the thread that plays it takes 0.12 % of an M3's
  core with six bands, and with twelve and an effect 0.4 % at most. Nobody has heard any of it: the tests measure it.
- **YouTube Music** (`youtube.rs`) is the real site in WebKit or WebView2, made when it is first opened. `page.js` reports
  the player and presses the site's buttons, `address.rs` lists the pages that may open. The service started last is heard.
- **Updates** (`updates.rs`) are looked for once a day while the window is seen, only in a build given `TINT_UPDATE_FEED`;
  one built for yourself gets none. The Mac takes `Tint.zip` with `Tint.zip.sig`: signature, bundle ID, a newer version and
  Apple's own check, then the two apps change places in one step. Windows takes `Tint-Windows.zip` with its signature
  (`updates/program.rs`): nobody may write over a program that runs there, but it may be renamed, so Tint.exe steps aside, the
  new one takes its name, and the next start clears the old one away. A copy opened from inside its zip, or in a folder that
  isn't the listener's, says so before anything is fetched.
- **Quitting** gives the player its voice back first, writes what is left, and waits a few seconds for edits and the engine.

## Build, test, photograph, measure

From `rune/`. Add `--offline` once everything has been fetched.

```sh
cargo test   --locked --workspace --all-features                    # everything, the Mac's web view on a made-up page too
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo check  --locked --workspace --target x86_64-pc-windows-msvc   # types only: nothing is linked or run
cargo check  --locked -p tint-ui -p tint-rune-study --all-targets   # without `spotify`, which the workspace turns on

cargo build --locked -p tint-rune-study
S=target/debug/tint-rune-study                                      # never start it bare: it opens a window
$S --list-scenes
$S --scene home --snap home.png --at 1.6 --size 1360x860 --scale 2
TINT_LANGUAGE=uk TINT_SIZE=large $S --scene settings --snap settings.png --at 1.6 --size 940x600
TINT_BACKDROP=mercury TINT_SONG=3 $S --snap mercury.png --at 4      # a background alone; TINT_STILL=1 is Reduce Motion
TINT_BOARD=1 $S --snap board.png                                    # every material

cargo test  --locked -p tint-rune-study a_frame_costs -- --ignored --nocapture   # what a background's frame costs
cargo test  --locked --release -p tint-rune-study an_evening -- --ignored --nocapture   # what 240 pages and 60 songs leave
cargo build --locked --release -p tint-rune-study --features rune/tooling        # without that it opens its window
/usr/bin/time -l target/release/tint-rune-study --scene home-playing --frames 270 --fps 60 --realtime --scale 2
```

The last prints the instructions a run took and the memory it reached; take a run of 30 frames from it to leave the start
out. `--script steps.json` presses, types and drags at set times, `--tree tree.json` writes the layout down: Rune's README
has both. The study is Compact and in English unless told otherwise. In a picture only Now Playing goes on by itself: what
the music moves on another page (`pace.rs`) stands there as it began, so the scenes of the equalizer lie over Now Playing.
Prove a cost before you claim it: the same computer, size, scene and build, one after the other, with nothing compiling. A
debug picture is not a measurement.

`scripts/build-rune-app.sh [--debug] [--public] [--sign]` makes `build/rune/Tint Rune.app` for Apple Silicon. It installs,
opens and publishes nothing, and its header lists its settings. It uses the Rust `core/rust-toolchain.toml` names; a plain `cargo` in
`rune/` uses yours. `rune/target` grows to many gigabytes: look at `df -h` before you debug an odd build failure.
`.github/workflows/rune-windows.yml` builds one `Tint.exe`, tests and photographs at GitHub, since 2026-12-22.

**A release, for both systems.** Raise `rune/VERSION`, commit, push those files to `tint-rune`, and run
`scripts/release-rune.sh --publish --notes <file>`. It makes the Mac's public build, with no client ID in it, waits for the
`Tint.exe` GitHub builds from the same files, a quarter of an hour after the push, zips and signs both, and puts them on GitHub
as the pre-release `v<rune/VERSION>`. Nobody is offered it yet, so have the app's own code take it from there and put it in
throwaway copies' places, the Mac's and Windows': `the_release_that_is_out`, the two tests that ask anybody outside this
computer; the script says how. Then commit the `rune/latest.json` it wrote and push that commit to the branch `rune-next`:
`.github/workflows/rune-update.yml` opens an older `Tint.exe` on a Windows machine of GitHub's, which has to find the release,
install it from its own button and open again as the new one. Look at its pictures. Then push the same commit to `tint-rune` and
delete `rune-next`. The copies in use ask that file once a day, at the address `RELEASES` names in the build script, so it has
to stay where it is. A pre-release, because every copy of the Swift app installs what GitHub calls the latest release and would
refuse this one for its bundle ID. Windows copies up to 0.5.2 were never told where the releases are: theirs is replaced by
hand once.

**On a real Windows PC.** Since 2026-12-22 each version is built, tested and used on the owner's laptop: Windows 10, an Intel
UHD beside an NVIDIA MX350, 1920x1080 at 125 %. What a type check couldn't tell, for whoever writes the next test: Windows'
Compact is a ninth smaller than the Mac's and its Large smaller too; Back stands where the Mac has its traffic lights, and
Windows' own buttons take the end of the toolbar; the usual window is taller than such a screen has room for; Direct3D takes
a second over shaders that Metal makes at once, and gives four pixels one derivative unless it is asked for the fine one. In
front with music on, in a window of 1700x1005 pixels, over the eight backgrounds: Home 9–12 % of a core and 111–149 MB, Now
Playing 8–11 % and 111–148 MB, and of the Intel chip, which stands at 450 of its 1150 MHz there, 24–43 % and 39–61 %. Paused,
nothing and 118 MB.

**The real app on a Mac** (M3, 1360x860 points at 2x, in front, a song on, 2026-12-22), as a share of one core over the eight
backgrounds: Home 17–23 %, Now Playing 25–29 %, TV mode and Lyrics 19–22 %, paused nothing; 290–360 MB, up to 410 with
Chladni. The Swift app takes about half of that (`docs/REFERENCE.md`: 7 % and 13.5 %, about 160 MB).

**The page of all of an artist's releases** costs what a playlist does, however many there are: every song is a row of one list,
and only those in sight are made. With the wheel turning at 1440 points a second, on the M3 (2026-12-22,
`what_the_long_page_costs`): a playlist of a thousand songs 0.37 ms of the processor a picture and 1.06 ms of the chip, 64
releases with their songs 0.46 and 1.09, 900 releases 0.32 and 1.01, 900 as covers 0.33 and 1.58.

The Swift app's own offline checks say what "as on the Mac" means. From the root, `scripts/test-….sh`: `stats`, `history`,
`library`, `mix`; `transport`, `credentials`, `phase5`, `equalizer`, `youtube`, `updates`; `layout`, `artwork`, `palette`;
`phase3`, `lyrics-follow`, `layers`, `background`, `autopreset`, `presence`, `tvmode`.

## Risks

- **It has met one account.** The answers in its tests come from documentation and `tint-web`'s types, and one Premium account
  has had them for real, for a day, on each system.
- **Rune is not released**, and is pinned to one revision. Moving the pin is a piece of work of its own.
- **Spotify's limits.** While another device plays, looking every 5 s is 720 requests an hour on top of the pages, and
  Spotify names no number. `tint-web` waits out a short 429 and reports a long one. The numbers to change are
  `PLAYING_EVERY` and `RESTING_EVERY` in `session.rs`. The limit is the developer app's, so both Tints and both computers
  share it. **On 2026-12-22 testing used it up:** more than a hundred starts of the real program, eight to ten
  questions each, and pages in between. At 15:22 every question about the library was refused for the next ten hours. Test
  against the stand-in and the study; start the real program a few times, for what only it can show, and count.
- **The look was judged on pictures** and a made-up beat. The first minutes with real music may ask for other numbers.

## What only the owner can check

Both builds have been used by hand on the owner's computers, the Mac's with its sound off. What is left:

- [ ] How it moves: the liquid, the springs, the backgrounds and the light on the covers, with music one can hear.
- [ ] The pointer over a list's heading: how bright its light is (`FULL` in `band.rs`, `near` in `gloss.wgsl`), how far the
  ribs swing (`PUSH` in `wake.rs`) and the cover leans (`LEAN` in `gleam.rs`). Nobody has seen it on Windows yet.
- [ ] On the Mac, macOS' question about the sound (every build with a new seal asks once more), visuals that follow the song
  after that, media keys, a night's sleep.
- [ ] The equalizer: the bands, each of the effects, whether anything clicks as it goes on and off, and whether headphones and
  speakers each come back with their own sound.
- [ ] A phone playing: how soon Pause, a seek and the volume show, and whether anything jumps back.
- [ ] Adding, removing and moving songs, then the same playlist in Spotify's own app.
- [ ] An artist with many singles: whether everything Spotify's own app lists under Discography is here, and how soon the songs
  of a release show when the page is scrolled. It has only met a stand-in: Spotify refused the account that evening.
- [ ] YouTube Music: Google's question about cookies, signing in, its sound under the visuals, typing in its search.
- [ ] Activity Monitor and Task Manager over an evening: playing, paused and hidden.

Decided on 2026-12-22: Highway has no lightning, and releases are on GitHub. The first, 0.5.0, is a pre-release that stands
beside the Swift app and is installed by hand once.

## Next, smallest first

1. What is on GitHub is the branch `tint-rune`: one commit for each push, with the files of `liquid-look` in it. Never push
   `liquid-look` itself: five sample photos that showed a recognisable face are gone from `prototypes/rune/assets`, but not
   from its history, and what was pushed once stays.
2. What the owner's first days with it turn up. For each, first a test in `rune/host/src/tests` with the shape Spotify really
   answered, without real names, IDs or tokens, then the fix.
3. The change-over. A Swift copy refuses an app with another bundle ID, and so does a copy of this one: either this app takes
   the old ID, or a last Swift version lets the new one through. Its users sign in once more either way.
4. Keep the library's last answers on disk. The pages would be there at once, also offline and while Spotify refuses, and a
   start would ask for less. `LibraryLoaded` has private fields, so it begins in `tint-web`.
5. One local workspace for the shared crates in place of revisions from GitHub. `tint-audio` still brings the analysis from
   before `tint-song`, unused.
6. The last box of step 5.
