# Tint: one Rune UI on Mac and Windows

Tint is a Spotify player. It began as a SwiftUI app for the Mac and one drawn in Slint for Windows, on the `windows`
branch. This port put one interface in the place of both, in Rust on the UI framework Rune.

**The Swift app was taken out on 2026-12-26.** All of it, with its tests, its reference and its librespot core, is at tag
`v0.4.13`: whatever is named here or in a comment under `Sources/`, `Tests/`, `core/` or `docs/REFERENCE.md` and isn't there
any more, look up with `git show v0.4.13:<path>`. What stayed is read by something: the models and the analysis that
`rune/tests/swift.rs` and `rune/song/tests/swift.rs` compile and compare with, the updater of the 0.4 copies
(`scripts/try-swift-update.sh`), `Tests/StemScore.swift` (`scripts/score-layers.sh`), `Support/` and the pinned Rust.

- **Where it is.** Every page of the Swift app has moved, and this is the app the README downloads, for both systems. About
  1,450 tests pass on made-up data.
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

Use the Swift app at tag `v0.4.13` as the behavior oracle. Start from its `docs/REFERENCE.md` and `Sources/Floe/App/FloeApp.swift`, not just the screenshots. Never depend on a sibling checkout, symlink or absolute path.

### Non-negotiable safety rules

1. Never launch, install, replace or self-test the owner's live app. No Soloist, real browser sign-in, audio device, taps, stream changes or reading the user's library to make screenshots. Use offline harnesses. Do not push, release, sign or change version without explicit approval.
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
   - [x] Every library page, search, covers and their colours, Stats with Spotify's ranking.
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
   - [~] The change-over: the Swift app's copies update to this one ("A release, for both systems"). Left: removing old
     modules, only in reviewed changes of their own, once nothing imports them.

## The code

One workspace, `rune/Cargo.toml`, with four packages. Rune is pinned at `ab5a2f6`. The shared crates (`tint-player`,
`tint-web`, `tint-artwork`, `tint-audio` and four more) come from GitHub, from this repository's `windows` branch at
`380de5e`.

```
rune/  tint-ui, the interface: no account, address, file path or sample data in it
  src/app.rs                    State, Tint, Backend, Intent; window(), poll, on_key, the window's view
  src/{model,settings,navigation}.rs   what pages show; what the listener can set; Navigator, Route, Surface, Service
  src/theme.rs, icons.rs        colours, springs, Scale (the ruler) and its panes; glyphs
  src/motion.rs                 how pages turn, and what goes from the bar to the player; the small motions a press is answered
                                with; another song's names
  src/words.rs, words/          both languages: t, fill, relay, plurals; the Ukrainian tables
  src/components.rs, controls.rs, form.rs   cover, coin, pill; segmented, toggle, slider; a form's rows
  src/fx.rs                     the materials, and what they stand on; fx/compositor.rs has Gfx, which draws them
  src/pace.rs                   how often the window is drawn while only the music moves it
  src/backdrop.rs, backdrop/    live backgrounds, one file each, and making (shaders, on a thread of their own); what the window
                                has much of: frost (the one blur), pane, clear, band, depth, coin; the pointer's lamp: behind
                                (what it does to the glass, a file and a shader for each version), gloss, tiles (Home's);
                                flip and shed, the disc that turns over and the saved song's drop; playhead, the line on Now
                                Playing, a shader for each design; gpu (passes and pictures)
  src/relief.rs                 how loud the parts of the playing song are, as far as it was heard: shared by who hears it, who
                                keeps it and who draws it
  src/visualizer.rs, looks.rs, looks/   rays, bars, wave; the look that picks itself, by genre or by sound
  src/toolbar.rs, menus.rs      the toolbar, which is the title bar; the one table of shortcuts
  src/library.rs, library/      waiting, failed pages; home, sidebar, collection (any list), order (find, sort), song, sheet;
                                releases (what an artist put out: the shelf and the page of all of it); gleam (what the pointer
                                does to a page's heading and Home's tiles); shed (a saved song on its way to Songs)
  src/{search,stats,youtube,connect,welcome,updates,preferences,visuals,appearance}.rs   the other pages and panels
  src/preferences/              the pages of Settings; equalizer has its points and lines in equalizer/chart; playheads, the
                                tiles that show the playhead's designs
  src/search/history.rs         what was searched for before
  src/player.rs, player/        Player and its clock, Notice; bar, progress, wave (Now Playing's playhead), volume, notice
  src/transport.rs, said.rs     the five buttons; what is said in passing
  src/playing.rs, playing/      Now Playing; cover, lyrics, tv
  src/spotify.rs                feature `spotify`: tint-player as a Backend
  tests/                        the bar and the site's bar over a recording backend, the bar over the real player crate
rune/song/  tint-song: how a song is heard and what the live backgrounds make of it, the Mac's own arithmetic and shaders
  src/{analyzer,pitch,memory}.rs   sound to a SpectrumFrame; the melody's line; the phrases that come back
  src/relief.rs                 how loud each part of a song was, found out by listening, and the line that is drawn from it
  src/{beat,animator,beams}.rs, shaders/   what moves with it, and the shaders
  src/{train,car}.rs, {train,car}/   the ride past the evening's land, and the drive down a street at night
  tests/swift.rs                compiles the Mac app's files as they are and holds every number to theirs
rune/host/  tint-rune, the program, for both systems
  src/account.rs                Live, the window's Backend: sign-in, settings, who has the sound, quitting
  src/session.rs, session/      one signed-in account: pages, releases, editing
  src/alike.rs                  who else an artist's listeners play, from ListenBrainz, Wikidata and MusicBrainz
  src/connect.rs, remote.rs     sends commands to Spotify's player, in order; that player as the bar shows it
  src/{catalog,search,artwork,lyrics,history,looks}.rs   what is loaded, and from where
  src/engine.rs, engine/        Soloist: its process; supply, how it is downloaded and renewed; signed, whether it is Spotify's
  src/computer.rs               the computer as a trait, so tests get a made-up one
  src/sound.rs, sound/          the tap, the analysis; the equalizer's bands and limiter (filter), what else it does (effects)
  src/media.rs, media/          Control Center, Windows' panel, media keys
  src/youtube.rs, youtube/      the site's web view, the script in it (page.js), which pages may open (address)
  src/vault.rs, place.rs        what is kept between runs; the window where it was left
  src/relief.rs                 how loud the songs heard here were, a file for each, read and written on a thread of its own
  src/updates.rs, updates/      looking for a newer Tint, proving it, putting it in place
  src/tests.rs, src/tests/      the host against a stand-in for Spotify
  tests/youtube.rs              the Mac's web view, on the main thread, which a #[test] never gets
prototypes/rune/  tint-rune-study: the interface over a made-up session
  src/main.rs, board.rs         the scenes; the materials on one page, a background alone
  src/fixture.rs, catalog.rs    the made-up Backend; its songs and photos
  src/tests.rs, src/tests/      what happens when things are pressed; backdrop draws on the GPU and reads it back
  src/tests/{hands,astray}.rs   hands that press, type, drag and turn the wheel at random. The host's tests/astray.rs has the
                                same hands at a real session, over a Spotify that remembers, refuses and forgets to answer
  walks/, src/walked.rs         e2e's way through it in a real window; how that window stays out of sight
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
`a_playing_song_moves_the_bar_without_building_the_view` in `rune/tests/player.rs`. The playhead's two times are `LiveText`,
set once a second, what is played of the bar is a shape drawn from the song's place (`progress::Played`), the compositor draws
Now Playing's caret and moves the visualizer and the materials, and a lyric asks for a wake at the next line. A drag sets
`Live` values and calls `tx.live_only()`; one `Intent::Seek` goes out on release. Paused, hidden, or with nothing in sight
that moves, nothing asks for a wake (`a_paused_song_and_a_hidden_window_ask_for_nothing`), and every new clock needs the same
gates. What VoiceOver or Narrator says of a control is written as the view is built, so only while one of them listens is it
built each second (`tx.assistive_technology()`, `Progress::tick`): the time it read out was the one of the last build.

**Nor does it cost a walk over the page.** Rune has three kinds of picture. If nothing on the page changed, the compositor's
part alone is drawn anew. If shapes did (`canvas_with_live`, told by `LiveRev::bump`), those are put in their places and
nothing else is looked at, as long as each has as many parts as before (`Shape::hidden` stands for one that isn't there), is in
no layer, fade or turned box and has no opacity of its own. If anything bound did, an offset, a width, an opacity, a line of
text, Rune goes over all of the page: 1.8 ms on an M3's small cores. So what goes on with the song is a shape or the
compositor's, and only the times are bound (`what_the_music_moves_is_drawn_without_going_over_the_page`; it asks
`core().last_frame_paint_passes()`, 0 for the first two kinds). `live_range_value` doesn't count as a change.

**Wakes** have keys, `0x7469_6e74_…`: 0001 to 000f, 0011 and 0012 are the interface's (0009 is the window's pace), 0101 the host's. A wake
replaces the earlier one under its key, so grep for the prefix before you take one.

**Sizes.** Every length, type size and glyph goes through `app.scale()`: `px`, `label`, `digits`, `symbol`, `headline`.
Literals are the Mac's Compact points. There are six sizes, by the names 80 % to 150 % (`Size`; the three in the middle were
Compact, Standard and Large, and are stored by those names still): on the Mac times 0.89, 1, 1.12 (100 %, the default), 1.25, 1.4
and 1.68; Windows' point is larger, so each is a step smaller there, 0.8 to 1.5. The two largest need a window with room for them:
in a smaller one `Growth::drawn` takes the largest that fits, and Settings says so. A test measures with `runtime.state.scale()`,
what is drawn, and not with `Size::scale()`. A bare literal ignores the setting (hairlines, on purpose). Never multiply by
the display's density as well.

**Words.** Every sentence on screen goes through `words::t`, or `fill` when it has `%@` or `%lld` in it; figures through
`count`, `number` and `length`. The English sentence is the key. Its Ukrainian is in the Mac's table
(`Support/Localizations/uk.lproj/Localizable.strings`) or in `rune/src/words/*.uk.strings`. A backend writes English,
translated when it is drawn (`relay`). Tests in `words.rs` name what is missing, but not what is no longer used.

## Changing or adding a view

1. **Read the Swift view and its model, whole.** Write down every number, every state it draws (empty, loading, failed,
   disabled, current, hovered, pressed) and every action. Its `docs/REFERENCE.md` often says why a number is what it is.
2. **Decide whose state it is.** What is shown goes in `State`, `Loadable` if it loads. What the listener asks for is an
   `Intent`. Changing `state.player` or `state.library` in a handler is the backend's work: stop.
3. **Teach the fixture** to fill the state and answer the intent, at once and simply. Then answer it in the host, with a
   test in `rune/host/src/tests.rs` if it reaches Spotify.
4. **Write the view.** What can be pressed gets a `.key(…)` unique in the window (never the visible words), a `.role(…)`, a
   `.label(…)` and `.focusable(true)`. Handler closures need their types written out. Try long titles and Ukrainian.
5. **What moves by itself gets no view build**: a `Live` or `LiveText`, a hover group, a shape or the compositor, and one of
   the last two if it moves many times a second. Move and fade things; don't lay them out again. The plans beside this one are on the Mac's motion.
6. **Test what it does, not how it looks**: what a press sends, what a late or failed answer shows, a row that is there
   twice, `MIN_SIZE` and `SIZE`. A flow in `prototypes/rune/src/tests`, one part alone in `rune/tests`, a way through
   several pages in `prototypes/rune/walks` as well.
7. **Photograph it** at 1360x860 and 940x600, in Ukrainian and at Large, with a scene for each state. A picture can't show
   motion or cost: say so instead of calling them right.
8. **Run the five checks** under "Build", correct this document, commit with one plain sentence. Don't push.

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
- **Identity.** An element without a key is known by its place among all its siblings, those with one too. When something
  comes or goes, whatever stands after it without a key becomes another element. Where that has the number of one that was
  there it is taken for it: the bars of one period in Stats flew across the lists to become the next one's. Otherwise it
  vanishes, fades in at its place over a quarter of a second, and has lost the keyboard and how far it was scrolled or
  had moved: picking Train took all the presets away for that long. A key on what comes and goes helps none of that: key
  what stands after it. A debug build warns only of some of it, never of what follows something with a key; the two walkers
  (`Hands::look`) fall over the rest. Two elements with one key make `find` ambiguous. A removed keyed element fades out and
  stays presented for some frames.
- **Motion.** A change no input caused lands at once unless `tx.animated()` was called, and what was picked in a menu is one
  of those. A later builder call overrides an earlier one. Back, search, sorting and filtering land at once.
  A click opens Appearance and Visuals from the top edge under the tool (97% to full size in 180 ms, back in 120 ms).
  In Settings one highlight travels between the visible tabs on `snappy()`. Keys skip both motions. Devices keeps its rows
  while switching: only the active flag in the answer changes the highlight, fading it over 180 ms. With motion reduced
  all three use a short fade instead of travel or scale. The same spring carries the ring between fixed accents, never
  from the cover. Copy in Account shows a check for 1.5 seconds without changing width. The buttons on the way into
  YouTube Music shrink to 97% while held. With motion reduced the ring, check and buttons change opacity instead.
  A playlist loses its outline at once when a drag leaves, but fades it over 180 ms on a drop. In Add to playlist,
  Cancel keeps its place as Done appears (97% to full size in 160 ms, back in 100 ms). Follow keeps the wider of
  its two widths; the words fade over 100 ms and the check grows from 94% in 140 ms. Keys skip the button motions.
  With motion reduced all three use a 100 ms fade. "Show more" in Search has the wider width of its two words from the
  start and fades between them in 100 ms. A press on a song in the queue shrinks its cover to 96% and leaves the row
  still. In a Discography one plate travels between the two ways to look through it, on `snappy()`; keys skip that.
- **Bound values.** `live_w_frac` scales the element and not its children, so a thumb is the fill's sibling, bound with
  `live_offset`. `live_text` paints in the box its first text was laid out in: give times a fixed width.
- **Hover and press** without a view build: `hover_group()` on the parent, `group_opacity`, `group_fill` and `group_scale`
  on what is in it; `hover_fill` and `press_scale` on the element itself. Neither hovering nor focusing may move a row.
  A press goes to the topmost element alone and is never handed up. `on_background_press` is for a surface that is no control
  itself, and `hover_alone()` keeps the surface dark while something on it is pointed at.
- **Keys.** Space is `Key::Text(" ")`. `cx.keyboard_focus_only()` in the root view keeps a press from taking the keyboard:
  without it Space after Next pressed Next again. Rune hands a held press to the newest handler at the same path.
  It holds the keyboard by path as well: of a control that is elsewhere on the next page, under the same key, it knows nothing,
  and gives the keyboard to the next stop of Tab in what is left. Say where it is to go (`tx.focus`). A field that has left
  the window is never told that the keyboard has gone, and `tx.blur` takes it from whoever has it by then (`search::sync`).
  A `modal` that closes hands it back to what had it before, whatever `tx.blur` says: only a `tx.focus` in the same change
  keeps it elsewhere (`song::leave`). What isn't built can't be given it, and nothing says so (`library::note_the_keyboard`).
  A key that is let go of before the next picture has the window built anew in between, before `poll` hears of the press.
  So has the next key of a computer that is busy: a field that is to have it is asked for in the handler (`search::begin`).
  A menu bar's item runs over an open modal, with `keys_first` too: the window's own `on_key` isn't asked then (`menus::items`).
  A Mac's hosted view gets no key back from the menus by itself: Rune's view claims every order that comes up from it, Undo
  among them, and WebKit takes the key for used (`youtube::mac::Between`).
- **Layout.** `virtual_rows` builds only the rows in view, and its closures must stand an index that is gone. Nothing
  shrinks unless told (`.shrink()`, `.truncate()`). `center_y()` on a `col()` centres across. Text needs `.wrap()`, and in a
  box of its own `.align(…)` and `.align_y(…)`: `.center()` is for children.
- **An effect slot in what fades** is drawn in a layer of its own with nothing behind it. Glass there needs its picture from
  elsewhere, or it jumps when the page lands: a frosted pane is given the last one it had (`Frost::apart`). And what a press
  brings in fades unless told otherwise (`.transition(Transition::none())`).
- **What leaves is drawn last**, over what takes its place, until it is gone. Two bars, two pages or two panels in the same
  place are both seen for a quarter of a second: only one of them may have controls there, and two texts can't be read. Pages
  turn as `motion::turns` has it, what is exchanged within a panel goes through `components::swapped`. What is in something that
  fades has no fade of its own as it goes: two that go at different times are siblings. A still picture shows none of this: draw
  the first twenty pictures after a press and look at them side by side.
- **Flights** (`.matched(name)`) join any two elements of one name, so the name says which page the cover opens. Without it an
  artist's cover on Home flew to a list of Stats that happened to have the same artist. What flies is drawn over the whole
  window and can be pressed there, for up to a second; `.raise()` lays something over that.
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
  can't know: over the wake's 1,980 vectors it took 0.9 s, and 0.06 with a texture in their stead (`behind/wave.wgsl`).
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
  then `popup_menu()`. Effect slots are dropped unless `track_marks` is set. `set_chrome_insets`, the room for the window's own
  buttons, is forgotten when the title bar's height changes: set it after the interface's size.

## Page by page against the Mac app

"The same" means that a difference there is a mistake. Everything else is meant.

| Page | On the Mac | Here |
|---|---|---|
| Welcome, sign-in | `OnboardingView`, `Auth/` | one page of two steps: the library first, playing on this computer second and optional |
| Toolbar | `RootView` | it is the title bar, and has no switch for Library, Now Playing and Lyrics: the bar opens into the player, and Back says where it leads ("The bar opens", below). Search stands in its middle, over the library only; the player has TV mode and Lyrics before the tools. Queue and Devices aren't in it: with Lyrics they stand beside the volume, in the bar and on Now Playing, and have keys and places in the menus |
| Sidebar | `Sidebar` | since 2026-12-26 as Spotify's own library ("make like this"): playlists and saved albums in one list, the one used last on top (or by name, or by whose they are), each with a cover and a second line, what is pinned first; chips for one kind alone, a field to look through it, and a plus that makes a playlist. It folds to a strip of covers, which stay in their column while the edge moves; `Settings::sidebar_folded` keeps that. Folded, nothing is left out of the list, whatever the chips and the field say, and a hint has the name (`library/sidebar.rs`) |
| Home, bar | `DiscoverPages`, `MiniPlayer` | the same; a press on the bar that is on none of its controls opens Now Playing, and the wheel over the speaker or its slider turns the volume |
| Playlists, albums, artists, Liked Songs | `CollectionPages`, `TrackList` | a page stands in the light of its cover, and the pointer carries a lamp over that; a list loads as far as it is looked at, and finding or sorting loads all of it |
| An artist's Discography | `DiscoverPages`: one shelf, thirty releases at most | as in Spotify's own app, asked for on 2026-12-22: Popular releases, Albums, Singles and EPs and Compilations to choose from over the shelf, and behind "Show all" a page of every release, the newest first, each with its cover, its songs and Play, or as covers alone; narrowed to a kind, sorted by day or title, searched by name (`library/releases.rs`). Spotify's Plays column can't be had: no answer of its Web API has the number |
| Followed artists | not there | since 2026-12-26: "Artists" in the sidebar, laid out as Albums is, and Follow, in words, on an artist's page |
| A playlist's cover | not there | since 2026-12-31: whoever owns the playlist presses its cover, or drops a JPEG or PNG on it, places the square and saves (`library/cover_edit.rs`) |
| Editing, Queue and Devices | `AddToPlaylistSheet`, `PlaylistEditing`, `ConnectViews` | the same |
| Search | `SearchView` | what was found stays, dimmed, until the next answer is in |
| Stats | `StatsView` | the same numbers; the chart is a board of dots, a row of them a round length of time |
| Lyrics, TV mode | `LyricsView`, `TVMode` | the same; the words have five faces (`faces.rs`), Rounded unless another is picked in Settings, Appearance. The line being sung rests in the middle of its panel, and of the window in TV mode, where the cover stays as large as it was: the owner's word on 2026-12-23 |
| Now Playing | `NowPlayingView`, `DiscCover` | laid out for a desk, where the Mac's is a column: the cover, a disc or a card, has the upper part of the page (beside the words if they are shown), and along the foot of the window goes the playhead, in one of six designs ("The playhead", below), over one row with the song, the transport, and Queue, Devices and the volume. All of it grows with the window (`playing::Plan`). A visualizer that is a strip is the playhead's line |
| YouTube Music | `YouTube/` | the same: the real site, under its own bar on its page and Tint's elsewhere. While the bar is the site's, the line above the site has a button for Now Playing |
| Settings | `SettingsView` | a sheet over the window. No Downloads page, no "Cover backdrop", nothing for librespot. The equalizer has a page of its own and is another one ("The equalizer", below) |
| Visuals, Appearance | `VisualOptions` | Mercury (the default) and Prism are new, and so is the metal of the trim, chrome or gunmetal. The accent comes from the cover from the start. A background is picked by a mark and its name: no pictures of them that move, and no words about them, which are kept for those the picker is read out to |
| Menus, shortcuts, media keys | `FloeApp`, `NowPlaying` | the same, and Up goes from the library to Now Playing and on to TV mode, as Down comes back, a step at a press; Windows has no menu bar, keys of its own (`menus.rs`) and its own panel |
| Updates | `Updates/` | a build that wasn't told where releases are says nothing of them. On Windows Tint.exe puts the next one in its own place, since 0.5.3 |

Also left out on purpose: "Retry audio effects", since a tap that failed is made anew by itself; "Live background is unavailable".

**Known, and left for now.** Each was looked at and costs more to mend than it hurts:

- An edit that Spotify hasn't answered yet is lost when the listener signs out; at Quit it gets 2.5 seconds.
- Soloist that is started and then loses its Tint before its first event plays on: the guard over it needs its process ID.
- A computer whose clock is put forward while a song plays counts the jump as listening.
- A window in sight with nothing playing still asks Spotify every 10 seconds, or a phone's Play would show late.
- Beams' strobe, off unless asked for, lifts a window over a pale cover to 0.65 of white for a moment.
- `a_change_of_plate_strews_fresh_sand_and_a_change_of_window_keeps_it` fails now and then on the Intel chip while other tests
  run beside it (4 of 26, never alone, never on a Mac): one step of the sand is lost or done twice for the grains that were on
  the chip together. Nobody can see it. The test is right, so it stays.

## The bar opens

The Mac app has a switch for Library, Now Playing and Lyrics in the middle of its toolbar. Here it was of lit glass, with a
loupe over the chosen word, until the owner wrote on 2026-12-23: "this doesnt look well, maybe we should try another
navigational approach". Of four ways about the window they picked this one. The song's bar is the player folded up.

| To | By mouse | By key, with Ctrl for ⌘ on Windows |
|---|---|---|
| Now Playing | the bar, wherever it has no control; its cover; the arrow at its end; "Now Playing" over YouTube Music's site | Up, ⌘3 |
| the words beside it | Lyrics in the toolbar | ⇧⌘L |
| the words alone | the speech bubble on the bar; from the player only the menu | ⌘4 |
| back from there | Back, which says where to: `‹ Night Drive` (`library::called`) | Escape, ⌘[, and Down from Now Playing |

- **What both have goes from the one to the other**: the cover, the five buttons, Queue, Devices and the volume
  (`motion::moves`). Faded into each other they were two coins of Play and two volumes.
- **The bar is two elements**, its glass (`turns_first`) and what is on it (`turns_last`). The glass is there before the words
  and goes after them, or the songs under it are read among them. The song's name is gone before the buttons cross it.
- **A press right beside a control** was meant for that: 7 points round each, 4 among the song's own, do nothing (`bar::apart`).
- **The pointer that opened it** lies on some control of the player's then. A second click, which is a habit, skipped the song
  or turned the volume all the way up, and a hint nobody had asked for came up. Until it moves on, a small square lies under
  it, over what flies there too, and takes both (`bar::resting`). The rest of the player can be used at once.
- **The keyboard** stays with what the next page has as well. From anything else it goes to Back, and from there to the arrow on
  the bar (`Tint::hand_on`). It had gone on to Settings, which the next Return opened.
- **Right is the next song and Left the one before** on every page, as the owner asked on 2026-12-23 (`menus::skips`), and
  with the keyboard in YouTube Music's page too (`page.js`). A field and a slider keep their own arrows.

## The liquid look

The owner asked on 2026-12-20 for the interface in the materials of Rune's "Liquid Lab" demo, all but fire and lightning.
`rune-fx` shades them, and only `rune/src/fx.rs` and `fx/compositor.rs` talk to it. A view places an *effect slot*: an element
without paint whose rectangle and corners the material takes. Rune lays it out, clips, springs and fades it like any other,
and the compositor (`fx::Gfx`) draws it, with no view build. `fx::under(material, radius)` is one to put under a box.

**What a piece of glass stands on** is said by `On`, and decides what it costs. `On::BACKGROUND` is the window's background
as it is, and `.sheer(veil)` says that a pane for words lies in between. Neither
of these needs the window itself: the background is blurred once, small, for all of them (`backdrop/frost.rs`: three passes,
at most 30 times a second). Words are read on a pane half as frosted, where what moves keeps its shapes (`.sheer(veil)`, and
one more small picture while there is one). `On::SOFT` is something soft already, the copy of the cover that lies on Now
Playing and Lyrics without a live background: it is darkened and not looked at. `On::DRAWN` is whatever is drawn there, and
is dear: the window is drawn up to it and copied. Only the bar over a page that scrolls does that, and the wave of a press
for as long as it runs. Keep it to one at a time: a second place that looks at the window has it copied twice. The copy is
Rune's, 29 MB at 3420x2146, made anew after every rest of two seconds: what has read it lets go of it in `trim_caches`.

| Call | Use it for |
|---|---|
| `s.panel()`, `s.bare()`, `s.reading()` | a page; one with nothing but its place; one of words over a live background |
| `s.floating(on)`, `s.popover()` | the bar; what a button opens, a plain plate |
| `pill(on, height)`, `fx::quiet` | a small control or a group of them, barely lit |
| `segmented(…)` | a choice among a few, in one pill of glass that swells round the chosen one (`fx::film_blob`). `with_coin` and `set_in` show the metal or the face a name stands for |
| `fx::sheet`, `fx::film`, `fx::haze` | frosted; only darker; a sheet's colours over something already soft |
| `fx::sheer` | the pane the lyrics are read on, half as frosted: the owner chose it between the old one and one nearly clear |
| `fx::crystal` | the bar of clear glass round the line being sung: the background sharp, bent at its rim, lit at two corners only (`backdrop/crystal.rs`) |
| `fx::gloss(cover)` | the pointer's lamp on the cover that heads a page: brighter near it, in the picture's own colours (`backdrop/gloss.rs`) |
| `coin(…)`, `fx::metal_own` | liquid metal: Play and the few buttons that matter most, knobs |
| `fx::mesh_of(colors, seed)` | a cover for what has no picture; Stats' tiles |
| `fx::aura`, `fx::glow` | what is playing, one in a place; a mode that is on |
| `fx::radar`, `waits(app)` | something was asked for and hasn't come |
| `app.ripple(tx, key)` | one shockwave across the window, from the press that starts music |
| `.help(name)`, `.help_above()` | what a button is for: the Mac's own little window there, `s.hint()` on Windows; upwards in the bar |

Blob ids are 1 to 255 for the whole window: 2 and 3 Stats, 20 to 27 the settings, 41 and 42 an artist's
releases.

**The playhead** on Now Playing has six designs, picked in Settings, Visualizer (`settings::Playhead`,
`preferences/playheads.rs`). A row of live bars, pinched into beads under a glass caret, was there before ("this looks bad").
On 2026-12-23 the owner took Ridge out of six drawn in its place, and then asked for all six to choose from, with Dots for
whoever chooses none.

| | What is seen of the song | The caret |
|---|---|---|
| Dots | bars round the caret as tall as what sounds, the bass beside it and the treble at either end; every other place is a dot | slim, 28 points tall |
| Sand | the song pours it as it plays, more of it where it is louder, and what fell so far lies there | slim, 31 |
| String | a string from the song's beginning to the caret, which swings in the four loudest tones; paused it is straight | slim, 17 |
| Prism | white light runs up to it and comes out as a ray for each part of what sounds, the bass red, the treble violet | a prism, 19 |
| Ridge | its bass, voices and treble one before the other, as tall as they were loud all through the song | slim, 31 |
| Mercury | the metal of the Play button, drawn into a thread; a kick sends a ripple back along it | a drop, 14 |

- `backdrop/playhead.rs` draws them, over the window and looking at none of it: the caret before them was a lens, and had the
  window copied. All are lit in the cover's colours up to the caret and pale after it, except that light is white and metal is
  metal. The caret is drawn there too, where the song is in that very picture. The element it is drawn for shows nothing, and
  is up to a second behind while a song plays. With a strip for the line the caret is all there is to draw, and the tiles in
  Settings are dim, with a word on why.
- Each has a shader of its own. The window opens with the chosen one's alone. Another is made on a thread when it is chosen or
  shown (`making.rs`), and what was there stays until it can come in over that: the last design, or a plain line (`plain.wgsl`),
  which is also what a card gets that can't draw one.
- The tiles in Settings are the designs themselves, on a song that was made up, and move with the music (`Of::Sample`). While
  that page is open the sound is listened to for them, as it is on Now Playing for the line.
- A line 1,180 points long on a Retina display takes an M3's chip 0.13 ms a picture as Dots, 0.11 as Sand or String, 0.13 as
  Prism, 0.19 as Ridge and 0.21 as Mercury (`a_line_costs_the_chip`). With Ridge, a picture of all of Now Playing took 2.29
  and 2.44 ms where it had taken 2.37 and 2.63 with the glass caret, by turns. On the PC's two chips there was no difference
  between those two. The others weren't measured there.

**How loud a song was.** Sand and Ridge show that, and no service says it of its songs, so Tint writes it down as it hears them
(`tint_song::relief`), 640 steps to a song.

- Of what nobody has heard there is a thin line alone. A song played for the first time grows up to its caret, and a part that
  was skipped lies flat until it is heard. What is known stays as it is. It is written down with every design whenever the
  sound is read at all, so that a song isn't new to these two when one of them is picked.
- Only Tint's own players are listened to for it. Spotify's app and other devices say where they are over the network and
  late: a song there shows what was heard of it here, or the thin line.
- A step is about as long as a beat. Drawn as loud as each was, a steady kick drum was a row of beads once more, and with the
  sound measured in moments of 40 ms, which drift against the beat, a row of slow waves. The listener takes in a tenth of a
  second at once, as an ear does, and what was loud stays for half a second (`Ear`): a beat that never changes is a level line.
- Songs of today are as loud in a verse as in a chorus, within a few decibels, and were a slab. A song gets as much contrast
  as it takes to have its quieter half stand at 0.42 of its loudest, its parts all of that and the beats in them its square
  root (`heights`). This was set by eye on songs put together from Apple's loops, and on nobody's own music.
- To listen takes 0.04 % of a core, beside the tap itself, and 0.09 ms a step to draw the line anew.

**The owner's rules.** No lit or silver edges ("the silver rims everywhere in library doesn't look nice"): small controls
faintly, panels, bar and popovers not at all. The two that were lit are gone, the playhead's caret and the switch in the
toolbar, whose words a loupe pressed together. No metal tubes, no line of beads. What is in the library lies on plain
translucent fills. `radar` only while something is waited for, one at a time. Never fire or lightning, no scalloped covers.
Motion has a cause, and nothing moves under Reduce Motion. White text is readable over every background, at every size, in
both languages. Words on ribbed glass can't be read: it was tried for lyrics.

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
or so (`backdrop/behind/wave.rs`). The cover takes the light over as the pointer nears it, and leans to a pointer that is on it, 7° at
most. The handlers only set bound values, and the compositor reads where the lamp is off an element that shows nothing, so
no view is built for any of it. With the ribs at rest nothing asks for a picture. There is no lamp with motion off, nor while
the system asks for more contrast, and where words stand the light has a ceiling (`FULL`). An M3 took 1.10 ms a picture at 2x
with the pointer away, 1.33 with it on the glass and 1.44 on the cover. White laid over a cover is a haze on a dark one and
nothing on a pale one, so what is drawn there multiplies (`Blit::doubling`). Rune's own `.plus_lighter()` and masks have the
driver make its largest shader twice more, on the first picture that has them: the first hover held the window for 0.7 s.
What draws a layer that leans is asked for ahead (`app::AHEAD`), or it would for 43 ms.

**What the pointer does to that glass** is the listener's choice of six (`settings::Behind`, Settings › Behind an album), each
with knobs of its own, beside the ones they share. Wave is the default: the owner finds it the most fitting. The others are
the ones they kept or picked from sketches on 2026-12-23; who had Ribbons, Sand, Liquid, Needles or Breath, which went, has Wave.
A version is a play the processor works out while something of it moves (`backdrop/behind.rs`, `Play`) and a small shader, which is made
when it is first chosen. It comes to rest under a hand that rests, and then nothing asks for a picture. What is bright holds
back where the heading's words stand (`words.wgsl`). A picture takes the processor of an M3, on a page 1300 points wide:
Prism and Record nothing, Koi 2 µs, Blocks 13, Wave 39, Strings 113.

**Five more motions, each with one cause,** all chosen by the owner on 2026-12-23. None builds a view for a picture: the
compositor moves it on, and it is over at once with motion off.

- Another song turns the disc over like a coin, with the next cover on its other side (`playing/turn.rs`, `backdrop/flip.*`).
  The ring of sound lies down and leaps up as it lands.
- A card is dealt off the window instead (`playing/deal.rs`): Next sends it off to the left, turning over on its way, while
  the next one comes forward from under it. Previous is that played backwards: the card comes back from the left and lands
  on the one that lies there, which sinks into its shadow, so one still in the air can turn back. The page keeps the last
  cover until then. It is Rune's own drawing, in a layer over the whole window, for the page cuts off what leaves it. Rune
  shows nothing of what is turned away, so its back is a second card.
- A saved song's plus lets go a drop of the cover's colour, which runs to Songs in the sidebar; the row swallows it and its star
  jumps (`library/shed.rs`, `backdrop/shed.*`). With that row out of sight there is none.
- Home's tiles have the ribs of the headings, lit from the cover round the pointer (`backdrop/tiles.*`).
- The dots of Stats walk to where the next period has them (`stats/walk.rs`).

**What the pointer lights up,** beside the headings: the owner's picks of 2026-12-26 from sketches, after they liked the ribs on
Home's tiles. One lamp for the whole library (`gleam::followed`), one shader (`backdrop/tiles.*`) and a `Cast` for each place,
which says where the light starts, how strong it is and how fast it comes and goes. The names on it stand out 4.6 to 1 or
more, which a test holds for every `Cast`. There is no light with motion off nor with more contrast: rows and cards have
their plain plate then.

- A song's row and a row of the sidebar have the ribs of the tiles, lit from the row's own cover. Not on an album's page, where
  every row has the same cover, nor on a song that can't be played.
- A cover on a shelf or in a grid spills its light round itself and under its name, in place of the plate. It ends before the
  next cover.
- The ring of sound round the disc swells towards the hand, and the light on its rim gathers there (`Meter::leans`). It does so
  while nothing plays as well.
- The four numbers of Stats have ribs whose colours lean away from the hand. Over the days the hand is a lamp: the dots near it
  grow and brighten (`stats/walk.rs`, `lights`).
- Of the two services at the first start, the one the pointer is on opens to 56 % of the width with its colour behind ribs, and
  the other steps back (`welcome.rs`, `Doors`).

Each has a switch of its own in Settings, Appearance, Under the pointer, all of them on (`settings::Pointer`, asked for on
2026-12-26): Home's tiles, songs, the sidebar, covers, the ring and Stats. `gleam::lights` is the one place that asks. The two
services had one for a day: the owner wanted it gone, and they always open. What is off has the plain plate that it has with
motion off, and a new `Cast` needs a switch as well. The group is under Language: over it, that was pushed out of sight.

The song's bar was to have one and stays as it is, by the owner's word.

None of it costs a picture anything while the pointer is elsewhere. With the hand moving there an M3 takes up to 0.1 ms more
for one, in a window of 1360x860 at 2x (a list of songs 1.03 for 0.94), and the processor 0.05 to 0.25 ms to tell it. The ring
is the processor's work: 2.0 ms a picture for 1.6 while nothing plays (`what_lights_up_costs`, 2026-12-26). Not measured on a PC.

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
After Gradient, which keeps none of them, it comes out of the last picture of that (`Feed::gradient`). Each of the two is
laid straight into the window (`effect_applies_opacity`): Rune would give it a layer, 29 MB at 3420x2146. And each by its
part of what there is of both (`Plan::stand`): at its own share, a quarter of the window's dark shows half way.

They hear `Hearing`: the host's sound thread calls `hear` 30 times a second, and a kick in a frame the window skipped is folded
into the next. A frame with `cut` is the first after a pause, a jump or a change of song; the phrases heard so far outlast only
the first of those. A song that nobody here can hear, on a phone or in a player the system won't let Tint listen to, moves them
in a time of their own (`murmur.rs`). The study makes up a groove of 120 beats a minute, with a verse and a chorus that come back.

| Alone, in the same window | Mercury | Prism | Fluid | Beams | Side window | Train | Chladni | Gradient |
|---|---|---|---|---|---|---|---|---|
| Intel UHD, ms a picture | 2.0 | 2.4 | 2.6 | 2.8 | not yet | not yet | 6.2 | 1.1 |
| M3, ms a picture | 0.44 | 0.48 | 0.30 | 1.24 | 1.7 | 1.58 | 0.97 | 0.14 |
| Pictures a second | 60 | 60 | 30 | 60 | 60 | 60 | 60 | every frame |
| Million pixels at most | 1.6 | 1.0 | 0.6 | 1.6 | 1.2 | 1.2 | 1.5 | the window's |

- **Mercury** (new, the default) is a tray of liquid metal with a wave equation on it. Once in a bar or two, on a beat, a
  broad low wave runs out from the cover, and is seen by how it bends the lights it passes under (`apart`, `WIDE`). Thrown
  away on the way: a ring at every kick and snare, drawn in lines of light (4.5 a second in a club song, up to fifteen in
  the window at once: the owner found it irritating), lights with flat faces (camouflage), thin tubes (outlines), waves
  sent back by the walls or started in several places (a net), lights further out than the swell leans (a dim wash),
  16-bit heights (grain).
- **Prism** (new, after pictures of Raycast's the owner sent) is slats of slanted glass with a lamp behind them and light on
  them from above. Each has a part of the sound for itself, the lowest at the lower left. They slide along themselves, one
  up and the next down, each at a speed of its own that rises with its part of the sound (the owner's idea); a kick knocks on
  the middle one and runs outwards. Along a slat the lamp comes again every 1.3 window heights, so that it can slide for ever,
  and as a section begins they slide into line and the lamp is whole for a moment. On Now Playing the lamp stands behind the
  cover, and its ring is a little wider there, or its crest lay under the cover's edge.
  - The light from above was the owner's wish of 2026-12-23 ("we lack a bit of illumination from above … some stripes are a bit
    bent upwards"). It begins near the window's upper edge. Two or three slats are turned up into it, and more as their part
    of the sound gets louder: it runs far down those, and they bend what they show more. The top fifth of the window is about
    two and a half times as bright as the lowest, where both were alike.
  - Either light is a crest with a fall behind it. The crest is pale by its place and not by its strength, as Raycast's are: pale
    only where it was bright, a weak one was a smear of the cover's colour. Behind it comes the cover's colour, deepened.
  - A slat is flat in its middle and curls at its seams, so light climbs the lower one with blue ahead and falls back at the
    upper one with red ahead. Up to then a slat was a rib, and its seams lost blue, green and red one after the other. Shown
    pictures of it the owner asked for "just a bit more light on the edges of highlight and a bit more rainbow": a crest has
    about half as much light again as what is behind it, more at a seam, and there the colours split further and are fuller.
  - A colour shows less of its light the brighter it is to the eye, so all covers are between 0.14 and 0.17 bright on average, and
    a grey one is black satin. In the made-up song the most was 0.18 in any shape of window; white text needs it under 0.2.
  - The glass is rough (the owner asked for as much of it): in the window's own pixels `rough.wgsl` has each grain show the light
    of another place, up to 0.055 window heights along its slat, so that a crest breaks up into pale dust. A grain never looks
    over a seam, and those stay sharp. What a grain does is worked out once, for 256 by 256 of them that lie side by side over
    the window (`rough.rs`), and nobody can see that they repeat. Worked out for every pixel of every picture it took the
    Intel chip 1.3 ms to lay Prism, and 0.6 to lay a smooth picture. Grains of two pixels lie where they fell: in rows they
    made squares of the light.
  - It draws a million pixels at most: under the grain nobody can tell. The table has the figures of the glass before this one.
    Taken in turns on a busy M3 the two cost the same, 0.96 and 0.97 ms, before the crests and
    seams had their last bit of light; on the Intel chip the new one is still to be measured.
- **Train** (new, in the place of the Mac's Highway since 2026-12-24) is the window of a compartment, an hour after sunset. The
  owner chose it from eight sketches ("evening train is great") and turned its first night down: cars drove into a river and
  were gone, and houses were boxes. So nothing here stands in water, no car comes within 12 m of it (a test rides 60 km to see
  that), and every road and river comes out of the woods at the end of the land and goes back there. The night is back as a
  choice in the Live background panel and in Settings.
  - `tint_song::train` is the ride: which land comes next (`country.rs`: calm songs get woods, fields and lakes, loud ones
    villages and a town at the water), what stands on it (`town.rs`), the trees, each grown limb by limb and then kept as a
    picture (`trees.rs`), the masts, which go by on the beat (`masts.rs`), and the water on the pane, a simulation (`water.rs`).
    None of it needs a graphics chip, and so its tests don't. `backdrop/train.rs` draws it.
  - The land is drawn three times a picture: as the glass shows it, wide for the drops, each of which holds all of it upside
    down, and as still water has it. What never changes is drawn once and kept: the trees, the clouds, the marks and the
    breath's grain on the glass. With clouds and grain worked out anew for every picture it took the M3 a fifth longer, and
    the two were 0.1 of 255 apart on average. The compartment's reflection was traced once, on a Mac (`compartment.png`).
  - All covers come to between 0.15 and 0.21 bright: the brighter their hues, the later the evening (`DUSK`).
  - What never changes takes 24 MB, and a picture in the usual window 35 more on its way. Those go as soon as nothing shows
    it, and the 24 once another background has been there for 25 seconds (`FORGOTTEN`). The study holds 199 MB with it, 110 with
    the Mac's Rain, which is gone. It was 269 while a tree's leaves were drawn in one pass, up to 22 000 sprays of them: what a
    Mac's chip files a pass away in it gives back only after some seconds with nothing to do. So look at the footprint, and not
    at the sum of the textures.
  - No frame of a window is drawn round it, as the sketch had one: the app's own panels lie there.
- **Side window** (new, in the place of the Mac's Rain since 2026-12-24) is a car's door on a rainy night: the other side of the
  street out of focus behind a wet pane, and a wing mirror low on the right with the street that lies behind. The owner liked
  it best of the sketches for the car, and asked to have what looks like cardboard masked with blur. So the eye is on the
  drops, and the street is mostly the light of its shops, in the cover's colours, on dark walls and a wet road.
  - `tint_song::car` is the drive: `car/street.rs` has the blocks, the lights, the cars and the people, and `car/houses.rs` the
    fronts, put together from the parts of the train's towns. While a song is calm the car goes from one red light to the next
    and others cross before it; once it has opened up (`OPEN`) every light is green.
  - Tests drive for twenty minutes to see that nobody drives or walks through anything, and for eight that nothing comes or
    goes where one could see it. They found a car that drove through another as the light changed, and people who walked
    through steps and leapt round corners. In pictures nobody had noticed.
  - `backdrop/car.rs` draws it, on the bench it shares with the train (`outside.rs`): drops, lamps, houses and wet ground have the
    same shaders in both. After a change to one of those compare the train's pictures from before it byte by byte.
  - The street is drawn three times a picture, as the train's land is, and twice more for the mirror, 200 and 120 pixels high.
    The study holds 150 MB with it and 191 with the train, weighed at the same time. The figure in the table is reckoned from the
    train's: by turns in an unoptimised build a picture took the M3 2.2 ms and the train's 2.1. It was a third more than the
    train's while the glass and the drops had a finer street, and one smeared by the drive: as all of it is out of focus, the
    pictures look the same.
  - A drop of a pixel or two shows the mean of its dark rim and its light (`both` in `pane.wgsl`). In a small picture one pixel was
    black and the next one bright, 874 times where the same picture drawn larger had 209. The train's few drops do without.
  - All covers come to between 0.16 and 0.20 bright, and a grey one is the brightest. Walls and what is painted are darker than
    in the train's towns (`nightly`), for they stand thirteen metres off under street lamps and not thirty: with the train's own
    paint the houses were the light.
  - The preset Rainy has it, and whoever had Rain finds it in its place: a setting that says `rain` is read as `car`.
- **The Mac's other three** move by the melody, the chords, the instruments and the phrases that come back, as they do there. All
  of that is `tint-song`: `tests/swift.rs` compiles the Mac's own files and holds each number to theirs, so change the two
  together. **Fluid and Beams** are drawn by `ported.rs`, and **Chladni** has its plates' motion and shaders in its
  folder. What the Mac does and this doesn't: it folds up to four unread frames into one, and each is heard here, up to six.
- **No lightning**, by the owner's rule: neither window is ever told of `settings.background.strobe`, which is Beams' alone.
- **What was mended in the Mac's shaders.** Fluid's noise is worked out in whole numbers (with `fract(sin(…))` its cells had
  straight, hard edges). In both windows a raindrop reads what is beyond it as softly as it packs it: a small one was a mosaic.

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
  permission but the one for covers asked for at once. The client ID is the environment's `FLOE_SPOTIFY_CLIENT_ID`, else the listener's own from
  Settings, else the one built in, else a `.spotify-client-id` beside the program. Giving up in the browser goes back to the
  sign-in that was kept. A refused sign-in anywhere ends the session and says so. Soloist's pairing is apart from it.
- **Leaving** is two things. Disconnect Library forgets the library's sign-in, and ends what plays here, which the Mac's
  doesn't. Log Out of Spotify forgets that, Soloist's key and Soloist's own sign-in, and turns playing here off. The
  player itself stays.
- **What is kept** is in one folder with one writer (`vault.rs`): `Application Support/Floe/Rune`, its owner's alone and out
  of backups, or `%APPDATA%\Tint\Rune`, the two secrets sealed by Windows. The secrets are `spotify-grant` and
  `soloist-api-key`; plain are `settings.json`, `window.json`, `sound.json`, `library.json` (pins, hidden artists),
  `recents.json`, `searches.json`, `looks.json`, `genres.json`, `updates.json`, `youtube.json`, `plays.jsonl` with
  `plays-copied.json`, and `reliefs/`, two kilobytes for each of the last 4,000 songs that were heard here, named by a number
  made of the song's address; Soloist has a folder of its own in it, for its sign-in and what it keeps of songs. A file that
  can't be read counts as absent. The other Tint's history is copied over with `stats::read`, which only reads: opened as a
  `History`, a live file could be rewritten.
- **What can be asked for again** is in the system's own folder for that, `Library/Caches/<bundle ID>` or
  `%LOCALAPPDATA%\Tint\Rune` (`Vault::cache`). `Answers` holds what Spotify said (`shelf.rs`), 64 MB of it, one file to an
  address, for the listener's eyes alone and gone when they sign out: the library, a page that was open before and the first
  screen of a playlist or of Liked Songs are there before Spotify has said a word, and are asked for once for what has
  changed. What doesn't change, an album's songs, isn't asked for again for a while, and of the saved albums, some 3 MB for
  each fifty, only the first page is while that is as it was, but all of them after a day, a change made here or
  "Reload Library". What was searched for and what plays where is never kept there. `Covers` holds 150 MB of pictures. Which
  of them Home was drawn with, and how large, is noted among the answers (`shelf::first_page`): the next start decodes them
  while the window is made, so they are in its first picture and don't come after it. `Soloist` holds the player, 25 MB, and
  `soloist.json`: which one it is and when Spotify was last asked.
- **A page is asked for as the press begins** (`leads` in `library.rs`, `Intent::Expect`), not when it ends: that is about a
  tenth of a second of the two or three an answer takes. A press that ends elsewhere has asked for a page that is only kept.
- **A new default** reaches nobody who has a `settings.json`, which holds every setting, also those nobody touched. For one
  that should, `Settings::DEFAULTS` goes up by one and `held` moves whoever still stands at the old one, once.
- **One session** (`session.rs`) answers for one account. Each load has a thread of its own and comes back through `poll`;
  an answer for a page, a search or a song that is gone is dropped. Commands go out one after the other, in order.
- **Similar artists** (`alike.rs`, `session/alike.rs`) aren't Spotify's: it keeps them from an app like this one. ListenBrainz
  names them by MusicBrainz's IDs, and Wikidata, or MusicBrainz where that knows too few, says which artists of Spotify's they
  are. Wikidata takes its time over whoever nobody asked about lately: all hundred at once took it 9 to 18 s on 2026-12-27, and
  it turns away whoever keeps it busy for more than a minute in one. So the first twelve are asked about by themselves and
  shown, which took 2 to 4 s for five artists, and the rest follow for "Show all", after 3 to 16 s in all. MusicBrainz alone
  took 7 to 52 s. Whoever turns Tint away is left alone for as long as they say.
- **Another device plays:** the bar is what Spotify last said, plus what was just asked. It is looked at every 5 s while a
  song plays and every 10 s otherwise, as long as the window is seen. Spotify answers a command before its player has caught
  up, so the next look waits 0.8 s and another follows within 2.5 s; one already on its way is dropped. A song that was
  picked stays on the bar for up to 6 s while Spotify still names the one before. A window that nobody sees asks for
  nothing.
- **What is started there names no device** (`begin_there` in `connect.rs`): Spotify plays it where the music is, and one
  request is enough. Asking for the devices first made it two, and three for a list with its shuffle, over a connection that
  had been closed since. It is told how to shuffle only when the last look says otherwise. When it answers that no device is
  active, one is looked for and woken as before.
- **The next song is known ahead** (`session/ahead.rs`). While a song plays and the window is seen, Spotify's queue is asked
  what comes after it: once for some twenty songs, and again when another song comes than the next of them, when shuffle,
  repeat or the queue change, or when fewer than two are left. The next one's cover, colours and words are fetched while
  this one plays, so all of it is there as it begins. On another device Next and Previous show their song as they are
  pressed, where it took the 0.8 s until the next look and the look itself. That is a guess: the first song Spotify names
  that wasn't on before the press is the one that is on. Nothing is guessed while a song repeats itself, for the same song
  twice, or for this computer, where Soloist knows better.
- **Ten minutes after a pause Spotify forgets the device.** It then names none that is active, while the app that was paused
  is open and has its song. The song stays on the bar, and Play, a song picked on a page and one pressed in the queue wake the
  device that was active last. Until 2026-12-22 the bar was emptied, Space did nothing, and a pick was answered with "No
  Spotify device is active". The same goes for a Tint that has just been opened with nothing active.
- **To move the music** Spotify says yes in 0.2 s, and its list names the device it came from for about a second more. The
  Devices panel says "Switching" and asks again until the one that was picked is the active one. Of a computer that was on
  and in that list Spotify said 500 once, and yes half an hour later: the panel says over its list that the switch didn't
  come about, and Play, with that one as the last device, asks where. Two computers with Tint are two devices called "Tint".
- **This computer plays:** Soloist, through `rune/src/spotify.rs`. Never convert a time between the player's `Instant`s and
  Rune's clock: read both at every `send` and `poll`, and anchor there. The engine naming the song just picked confirms the
  pick and is not another start. Never start a second engine, or drain one's events in two places. When it comes up it is
  given what the account has on, and says little of it until it plays: song, artist and place are Spotify's answer to one
  question asked then (`Job::Left`). While another device is the active one, Soloist reports that one's song and volume. The
  bar shows both, and the volume isn't kept for this computer's next start. It never says from what list: a song that isn't
  one of those started here puts out the light on theirs (`strayed`). A song that is stopped while it loads is stopped
  once more if it begins all the same (`hushed`): Spotify says yes to the pause, and its app forgets it now and then.
- **Soloist comes by itself** (`engine/supply.rs`): nobody is asked to find, install or renew it. It isn't in Tint's archive,
  since Spotify lets nobody hand it on (Risks). Each copy of Tint downloads it from the address Spotify's own instructions
  use, which is always the newest build's: as the page that sets up playing here opens, or before a start where there is none.
  Once a day, for whoever plays here, it asks for a newer one, and an hour later where no answer came. A build stops with exit
  code 10 when it is 90 days old; then the newer one is had and started, and what was pressed meanwhile plays in it. Spotify's
  server names no version, only an `ETag`, and sends all of the file whatever `If-None-Match` says: so the head of one answer
  is read, and its body only where the tag is another. On 2026-12-28 a new one (11 MB) was here, unpacked and proven in 1.4 s
  on the Mac, and nothing new was told in 14 ms. The PC took 5 to 8 s with Defender on, 4 of them for the zip's checksum in a
  build for tests; a release build does that in 13 ms. It is let in when it carries Spotify's signature (`signed.rs`) and
  answers `--version`; anything else is thrown away, and the one that is here goes on. A newer one waits beside it as
  `soloist-next` until the next start, for Windows lets nobody replace a program that runs. Its path never changes: Windows'
  firewall asks once for each. A start whose download failed is the only thing a listener ever sees of it
  (`Stage::NoEngine`, with why).
- **When Spotify refuses the account** (Risks, below), it refuses some questions for hours and answers others. A client of
  `tint-web` that was told to wait asks nothing more until then, so each kind of question has a client of its own
  (`connect::apart`): with one for all, Space couldn't wake a device because the library was refused. Home has the songs
  this computer remembers playing, from `plays.jsonl` through `catalog::played`, under the reason (`Home::note`), and a
  press plays them: that asks Soloist and not the Web API. With no device awake the first of them is the song on the bar
  (`last_played`). A long wait is said as the time it ends.
- **Lists** load as far as they are looked at: all of one took over sixty requests for three thousand liked songs. Edits
  show at once and are put back if refused. Where the answer to one was lost, Spotify is asked whether it was made, and of
  a like once more when the next page is opened, for the connection may have gone with the answer. A playlist somebody else
  changed is read again before anything is moved in it. One that is opened while a change to it is on its way is read once
  that is made.
- **A playlist's version** begins with the number of changes there have been (`remote::changes`). After a change Spotify goes
  on naming the one from before it, for up to four minutes on 2026-12-28, though the songs and the change's own answer are
  right at once: an older version than the one that is known is no news, and an answer two changes on says that somebody
  else's came in between, whether Spotify would name a version before or not. A move counts its places in the songs there are,
  whatever version is sent with it.
- **Where a row starts:** a playlist at Spotify's own position, since songs it can't play are left out here. Liked Songs and
  an artist's songs have no list to start in, so the rows round the pressed one are sent, as are those of a list that was
  sorted or searched. Spotify then names nothing they play from. Tint remembers the page they were pressed on
  (`Player::origin`), and by that it is lit and Play goes on in it. A playlist Spotify won't list for
  a developer app has its heading, a note why, and a Play that works. Ask for the songs even when the playlist belongs
  to someone else: since December 2026 ownership and collaboration govern editing, not whether Spotify lists the songs.
- **A playlist's name is changed on its page**, by its owner alone (`library/rename.rs`, `rename` in `session/editing.rs`). It
  shows everywhere at once. A library that was being read meanwhile may have the old name, and is given the new one again; a
  name Spotify refuses gives way to the last one it took.
- **Shuffle has the whole list to choose from** (`session/mixing.rs`). Spotify mixes only what it is started with, and until
  2026-12-31 a song pressed in Queue was started with the twenty songs that Queue shows: whatever came after it was one of
  those. It is started in the list it comes from now, and Queue's songs go along for when Spotify refuses that. A song that
  was put in the queue by hand, or isn't in the list, goes on with Queue as before. Where a list of songs has to be sent (Liked
  Songs, a page that is sorted or searched) it is 200 from all over it while shuffle is on, and not the ones round the pressed
  one. Liked Songs reads four more pages from anywhere for that at each such start, which waits 2 s for them at most.
  Shuffle turned on at the bar while such a list plays in order (`widen`) starts the song again where it is with those 200,
  once and only where more is known than was sent: a short gap in the sound, and a paused song waits for that until it plays.
- **A page's Shuffle is for that page's list** (`Player::shuffles`). What is started anywhere else goes in order again, in the
  next run too, and pressed again the button ends it: it is lit while its list plays shuffled. Turned on at the bar, by its
  keys or on another device shuffle is the listener's own and stays. Until 2026-12-28 an album that was shuffled on its page
  left it on for every list after it, whose pages said nothing of it.
- **A list that Spotify wouldn't start** on this computer, without a connection or after too many questions: Soloist plays the
  pressed song by itself, and what Spotify has after such a song is its own recommendations. To the listener that was a
  shuffle that couldn't be turned off. The player goes through the list instead (`carried.rs` in `tint-player`), as do Next
  and Previous: it queues the next song 20 s before the end of the one that is on, and no sooner, for nothing takes a song out
  of Soloist's queue. An album or a playlist is sent with the rows round the pressed song for that (`request_here`). The song
  still stays alone where the page of its list has never been here, and for the second copy of a song in a playlist.
- **After an artist's songs** come more of theirs. The page has about ten at first, and Spotify stops after the last of a
  list or begins it again. A song pressed there with fewer than twenty after it is shown at once and waits for one round
  of questions, two pages of search and two albums side by side, at most two seconds: then the list has the next popular
  songs and what only the albums have, and the queue shows them. That is asked once for an artist. Should nothing come, it
  plays with what is here (`runs_out`, `find_company`).
- **What an artist put out** (`session/releases.rs`). Asked for albums and singles together, Spotify tells all the albums
  before the first single, ten at a time to a developer app. Thirty were asked for, as the Swift app still does: of an artist
  with thirty albums no single ever came, and of others only the newest. Now each kind is asked for by itself, the first ten
  with the page (six questions, as many as before, or five for one of Home's top artists), further tens as far as
  they are looked at. The page of all of them puts the kinds together by their day, and ends where one that is still to come
  may be newer. A release's songs are a question
  too: asked once it has been in sight for 0.2 s, two at a time, by a client of their own, so that a refusal there never holds
  up Play. Finding by name and sorting by it need all, and get ten at a time of each kind; after three hundred of a kind
  (`TENS`) the page says how many it has looked through and asks whether to go on. A refusal of up to 15 s is waited out
  twice, a longer one is said where the list ends, with "Try again".
- **Followed artists** (`session/following.rs`), which the Mac app hasn't: a page of them in the sidebar, by name, and Follow on
  an artist's page. Nothing is asked about them at the start, on Home or for a song. The page reads the list when it is opened,
  fifty to a request, and it is kept and good for an hour; it has no order that would tell from the first fifty what changed.
  Forty requests are the most it may cost: a longer list, or one whose pages lead to nobody new, is shown as far as it was read
  and never says that somebody isn't followed. One that failed is left alone for ten minutes, unless the listener presses "Try
  again" or "Reload Library". An artist's page asks about the one artist, once in a run, where no good list says it, and rests
  as long after a refusal unless it is opened again. A follow is one request on the thread of the other changes; where its
  answer is lost, the next look asks how it came out. It needs `user-follow-modify`, which no sign-in from before December 2026
  has: Follow then sends nothing and offers to ask Spotify. That is a second sign-in beside the one in use (`Tokens::another`),
  which takes its place only once it has come, is the same account's and allows no less (`go_on_with`), so breaking it off costs
  nothing. Everybody pressed meanwhile is followed after it. None of this has met the real Spotify yet.
- **A playlist's cover** (`session/covers.rs`) is its owner's to change, not a collaborator's. It needs `ugc-image-upload`, which
  signing in doesn't ask for: the first Save does, as a second sign-in beside the one in use, the way Follow's does. What is
  shown and what is sent are cut by one sum (`Crop::frame`), at most 640 px a side and 256 KB as Base64. The picture that was
  sent stands in the list until Spotify lists another address for it, or Tint is closed. It hasn't met the real Spotify yet.
- **What was searched for** (`search/history.rs`) is the Search page until something is typed: the 24 latest, each once. What
  was picked from the results stands there with its cover, not the half word it was found by. Words are kept when Return was
  pressed on them, or when what they found (or a refusal) was left with nothing picked. It costs Spotify no question until
  one is pressed; a song goes on with its album. The list is changed by the interface and kept by the host on this computer
  alone; signing out empties it. The field's cross stays on Search, where the Mac app leaves it: Escape does that.
- **Sound** (`sound.rs`) is a tap on the player's process, on one thread that sleeps unless a song plays on this computer
  and something needs it: something in sight that moves with it, the equalizer, or a playhead that shows how loud the song was
  (Sand and Ridge, `State::remembers_songs`), for as long as there is a part ahead that was never heard. That one also while
  nobody looks at the window, or a song would have to be watched to be known. Once it is, or with any other playhead, a hidden
  window has no tap. Spotify's own app is only listened to, and not for that line. With the Mac's equalizer on, the tap keeps
  Tint's player quiet and Tint plays its sound instead, about 32 ms later; the quiet ends with the tap, so a crash gives the
  player its voice back. macOS can't be asked whether it gave the permission: after some seconds of silence the listener is
  told, unless that is in the middle of a song, and the next song gets a new tap. In an audio callback there is no
  allocation, lock, log or call to the interface.
- **The equalizer** is Rustify's (github.com/Davidonchik/rustify), which the owner asked for on 2026-12-22 with a picture of
  it: its six or twelve bands of 6 dB either way, its ready-made curves, effects and limiter, and how its page looks and is
  used. The code is MIT, and Rustify is named in the files it came to, in About and by `scripts/third-party-licenses.sh`. What
  is ours: each output of the computer keeps a sound of its own (`Equalizer::go_to`), the bars behind the bands show the
  song as it leaves the equalizer, though the tap hears it before, and a volume or an effect that is changed glides. The
  sound is taken over only while something of it can be heard (`Voice::shapes`). The ten bands of 12 dB that this app had up
  to 0.5.1, and the Swift app has, are read once from an older `settings.json` (`Tone::from_octaves`): a ready-made curve
  becomes the one of its name, one made by hand is fitted to the twelve. In the thread that plays it takes 0.12 % of an M3's
  core with six bands, and with twelve and an effect 0.4 % at most. Nobody has heard any of it: the tests measure it.
- **On Windows** nothing silences a program that is still recorded. So the player is turned down to a thousandth (-60 dB),
  and what process loopback hears of it is made as loud again (`sound/gate.rs`, `sound/windows/equalizer.rs`). Measured on the
  PC on 2026-12-23 with a tone: the recording holds a thousandth of it with nothing else above -148 dB, and played again 0.9995
  of it, never dry in 32 s; a change of the volume is heard 40 to 52 ms after it was made. Soloist is turned down by the
  channels of its session, which the mixer doesn't show. Windows notes them as a program ends, by its file, so a Soloist that
  a crashed Tint left behind would be nearly silent from then on: `Desk::mend` looks as each song starts. All web views share
  one file, so there `page.js` turns the site's player down itself (`hush`), which ends with the page. The gate lets nothing
  through that is louder than a player turned down can be, or a new stream at its full volume would come out a thousandfold.
  That alone isn't enough: at half its volume much of a player's music is under that. So it opens only 80 ms after Soloist was
  turned down, or 0.3 s after the page has said that it has done it (`hushed`, by the number of the gate's question), however
  long that takes. A first gate that also opened as soon as the sound went quiet would have been up to 57 dB too loud in 3 to
  6 of 100 takeovers, and with a slow page in most. While somebody is on a call Windows turns all else down
  by 18 dB, the player and then Tint's own sound: with the equalizer on, the music is 18 dB quieter still than without.
  `SetDuckingPreference` answers Ok and changes nothing about it (Windows 10 22H2).
- **YouTube Music** (`youtube.rs`) is the real site in WebKit or WebView2, made when it is first opened. `page.js` reports
  the player and presses the site's buttons, `address.rs` lists the pages that may open. The service started last is heard.
  A phone's Spotify isn't: its song leaves the site alone, and as the engine says last whose song it is, a start here stops
  the site a tenth of a second later (`Aside::unsure`).
  With Settings > Appearance > "Use YouTube's original look" off (it is on, and then the page is left alone), the site wears
  Tint's look: `look.css`, hung on the mark `tint-look` that `page.js` puts on the page. Its menu and player bar give way to
  Tint's sidebar (`Action::Go` presses the site's own menu, so the music goes on) and Tint's bar, and on the Mac the live
  background shows through (`see_through`, by a name WebKit keeps private); Windows' web view can't be seen through and
  gets a dark ground. **YouTube's terms** forbid altering "any part of the Service", so this is a grey area and each
  listener's own choice. Its limits: advertisements, their links and the bar they come with stay (`advert`), as do the
  site's name, its search and its sign-in; nothing is read off the pages but the song that plays; nothing is pressed that
  the listener didn't press. A missing menu, search field or content area gives the site its own look back (`strange`).
  Until the look is on, a second after the page has come, nothing of it is to be seen, and Tint says that it is opening (`bare`).
  Playback never changes the look: a bar without Next stays visible until its controls arrive (`site_bar`), with Now Playing
  in the sidebar. **The site has two bars**: since December 2026 some accounts get `ytmusic-miniplayer` in the place of
  `ytmusic-player-bar`, by the flag `music_web_enable_wiz_miniplayer`, and Tint's Next pressed nothing there. `page.js`
  knows both, finds the newer one's buttons by the site's own numbers (`client-ve-type`), and has its advertisements from
  the player (`ad-showing`). Any other bar in that place stays visible. Set in `ytcfg` before the site's script runs, the
  flag brings the newer bar up signed out as well. A sheet for a new part of the site is tried on the real one signed out, muted, in a web view that
  keeps nothing: on a playlist's page there is no player bar until something plays, which no made-up page had shown.
  **There is one volume, Tint's.** The site gives its player its own again with every song, up to a second into it, and
  played the second song at full volume whatever Tint's was. So `page.js` moves the site's slider along with Tint's and
  holds the exact level on the player; what the listener does on the site's bar it reads off the player, for neither bar's
  numbers are its volume. The site itself turns down only what was recorded louder than -7 LUFS, next to nothing, and that
  is given up for it.
  **The site stops when nobody is there**: once its page has gone 40 minutes without a key or the mouse (signed out,
  2026-12-27), it stops every other song as it begins and asks "Video paused. Continue watching?". Tint's buttons are
  neither, so `page.js` tells each press as a key let go (`here`). Without any press the question comes as YouTube means it
  to, and Play goes on from it.
  **Signing in** is one press: `Action::SignIn` goes to Google's own page (`address::sign_in`), which leads on to the site.
  A strip above the page asks for one thing at a time (`step`): to sign in, and then, once, whether Tint shall redraw the
  site; whoever has chosen a look isn't asked (`youtube_look_asked`). The site comes by itself on later runs only after it
  was reached. macOS gives passkeys to browsers alone, so `signin.js` takes them out of Google's sign-in pages there and
  Google asks for the password; if it waits for one all the same (`address::passkey`), the strip says what to press.
- **Updates** (`updates.rs`) are looked for once a day while the window is seen, only in a build given `TINT_UPDATE_FEED`;
  one built for yourself gets none. The Mac takes `Tint.zip` with `Tint.zip.sig`: signature, bundle ID, a newer version and
  Apple's own check, then the two apps change places in one step. Windows takes `Tint-Windows.zip` with its signature
  (`updates/program.rs`): nobody may write over a program that runs there, but it may be renamed, so Tint.exe steps aside, the
  new one takes its name, and the next start clears the old one away. A copy opened from inside its zip, or in a folder that
  isn't the listener's, says so before anything is fetched.
- **Quitting** gives the player its voice back first, writes what is left, and waits a few seconds for edits, the engine and
  a new copy that is just being put in place.

## Build, test, photograph, measure

From `rune/`. Add `--offline` once everything has been fetched.

```sh
cargo test   --locked --workspace --all-features                    # everything, the Mac's web view on a made-up page too
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo check  --locked --workspace --target x86_64-pc-windows-msvc   # types only: nothing is linked or run
cargo check  --locked -p tint-ui -p tint-rune-study --all-targets   # without `spotify`, which the workspace turns on
../scripts/walk-rune.sh                                             # the study in a real window, unseen; Mac only, 35 s
../scripts/walk-rune.sh --explore player                            # an AI looks for faults there; up to ten minutes of your Claude plan
TINT_ASTRAY=0..500 cargo test --locked -p tint-rune-study astray    # walks at random, of which a few always run; -p tint-rune: at a session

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
`.github/workflows/rune-windows.yml` builds one `Tint.exe` at GitHub from each push to `tint-rune`. Its tests and
pictures take one to two hours without a graphics card and run only when asked for, since the evening of 2026-12-23:
`gh workflow run rune-windows.yml --ref tint-rune`. The owner's PC runs the same tests.

**A release, for both systems.** Raise `rune/VERSION`, commit, push those files to `tint-rune`, and run
`scripts/release-rune.sh --publish --notes <file>`. It makes the Mac's public build, with no client ID in it, waits for the
`Tint.exe` GitHub builds from the same files, a quarter of an hour after the push, zips and signs them, and puts them on GitHub
as the pre-release `v<rune/VERSION>`. Nobody is offered it yet. The Mac's is there twice, the same program by two bundle IDs:
`Tint.zip` by the Swift app's, whose copies take nothing else, and `Tint-Rune.zip` by the one this app had alone up to 0.5.5.
From 0.5.6 on a copy takes either (`bundle::NAMES`). Then commit the `rune/latest.json` it wrote and push that commit to the
branch `rune-next`: `.github/workflows/rune-update.yml` has an older `Tint.exe` install it from its own button on a Windows
machine of GitHub's, and a Swift Tint 0.4.13 become it on a Mac there. Look at the pictures. Run the two tests that ask
anybody outside this computer, `the_release_that_is_out`, and `scripts/try-swift-update.sh`; the script says how. Then push the
same commit to `tint-rune` and delete `rune-next`. The copies in use ask that file once a day, at the address `RELEASES` names
in the build script, so it has to stay where it is. Last, `gh release edit v<version> --prerelease=false --latest` offers it to the
Swift app's copies and makes it what the README downloads. Every release build knows that address, the owner's own too: the
public copy that takes its place has no client ID and takes over the one of the sign-in (`Vault::client_id`). Windows copies up to
0.5.2 were never told where the releases are: theirs is replaced by hand once.

**On a real Windows PC.** Since 2026-12-22 each version is built, tested and used on the owner's laptop: Windows 10, an Intel
UHD beside an NVIDIA MX350, 1920x1080 at 125 %. What a type check couldn't tell, for whoever writes the next test: Windows'
Compact is a ninth smaller than the Mac's and its Large smaller too; Back stands where the Mac has its traffic lights, and
Windows' own buttons take the end of the toolbar; the usual window is taller than such a screen has room for; Direct3D takes
a second over shaders that Metal makes at once, and gives four pixels one derivative unless it is asked for the fine one. In
front with music on, in a window of 1700x1005 pixels, over the eight backgrounds: Home 9–12 % of a core and 111–149 MB, Now
Playing 8–11 % and 111–148 MB, and of the Intel chip, which stands at 450 of its 1150 MHz there, 24–43 % and 39–61 %. Paused,
nothing and 118 MB. A picture only the compositor drew had no covers in it after Rune tidied up its memory on the chip, two
seconds after the last picture and every thirty while they keep coming, so the window is built once more after each
(`Tidied` in `app.rs`).

**Full screen on Windows** (F11) is Rune's borderless window. Rune keeps the window hidden until its first picture in the new
size, so the desktop flashed up in its place, and the taskbar lay over it for another 46 to 109 ms (the owner, about 0.5.8:
"glitchy, unpleasant"). `rune/host/src/curtain.rs` lays a picture of the screen over all of it and fades that in 0.18 s once the
window is whole and nothing stands over its edges. The study has no such curtain: film the program itself, picture by picture.

**The real app on a Mac** (M3, 1360x860 points at 2x, in front, a song on, 2026-12-22), as a share of one core over the eight
backgrounds: Home 17–23 %, Now Playing 25–29 %, TV mode and Lyrics 19–22 %, paused nothing; 290–360 MB, up to 410 with
Chladni. The Swift app takes about half of that (`docs/REFERENCE.md`: 7 % and 13.5 %, about 160 MB). A day later, with the
study's session in the same window and by turns with what it was that evening, in millions of instructions a second and the
share of a small core at the clock it chose: Home 166 and 16 % before, 135 and 13 % after; Lyrics 152 and 16 %, 96 and 12 %;
Now Playing with a ring 203 and 20 %, 134 and 15 %; with the wave for a strip 370 and 24 %, 238 and 17 %. Of Home's, a quarter
is one call that hands the picture's sixteen passes to the chip. `TINT_FRONT=1` keeps the study's window above the others for
this: a covered one draws nothing. The same window sent through its pages by a script (`--window-script`, with
`--features rune/tooling`), each picture's time taken from the display: of the thirty in the half second after a press at most
one is a refresh late, and most changes have none. The one that opens a page takes the app 9 to 18 ms, the next 4 to 10.

**The page of all of an artist's releases** costs what a playlist does, however many there are: every song is a row of one list,
and only those in sight are made. With the wheel turning at 1440 points a second, on the M3 (2026-12-22,
`what_the_long_page_costs`): a playlist of a thousand songs 0.37 ms of the processor a picture and 1.06 ms of the chip, 64
releases with their songs 0.46 and 1.09, 900 releases 0.32 and 1.01, 900 as covers 0.33 and 1.58.

The Swift app's own offline checks say what "as on the Mac" means. In a checkout of tag `v0.4.13`, `scripts/test-….sh`: `stats`, `history`,
`library`; `transport`, `credentials`, `phase5`, `equalizer`, `youtube`, `updates`; `layout`, `artwork`, `palette`;
`phase3`, `lyrics-follow`, `layers`, `background`, `autopreset`, `presence`, `tvmode`.

## Risks

- **It has met one account.** The answers in its tests come from documentation and `tint-web`'s types, and one Premium account
  has had them for real, for a day, on each system.
- **Rune is not released**, and is pinned to one revision. Moving the pin is a piece of work of its own.
- **What Spotify answers an app in Development Mode** (2026). A playlist the listener doesn't own has its heading and can be
  played, but no list of songs; Spotify's own playlists are 404, and Play still works. An artist's top tracks are 403, so what
  search ranks first for `artist:"<name>"` stands in for them. Search and an artist's albums give at most 10 a request, and a
  search's `next` and `total` can say there is no more when there is. `market=from_token` needs a scope Tint doesn't ask for.
- **Spotify's limits.** While another device plays, looking every 5 s is 720 requests an hour on top of the pages, and
  Spotify names no number. What comes next is one question more for every twenty songs or so. `tint-web` waits out a short
  429 and reports a long one. The numbers to change are `PLAYING_EVERY` and `RESTING_EVERY` in `session.rs`. The limit is the developer app's, so both Tints and both computers
  share it. **On 2026-12-22 testing used it up:** more than a hundred starts of the real program, eight to ten
  questions each, and pages in between. At 15:22 every question about the library was refused for the next ten hours. Test
  against the stand-in and the study; start the real program a few times, for what only it can show, and count.
- **What Spotify allows with Soloist.** "Do not redistribute Spotify Soloist archives or binaries directly. Link other users to
  Downloads and updates instead" (its documentation, read on 2026-12-28). So no file of it is ever in Tint's archive or on
  GitHub. The same page has a script fetch the newest build from its address, and says to install a newer one before the 90
  days are over. Whether an app may do that for its listener it doesn't say. Everybody's key is their own, and never in Tint.
  A build of Spotify's that is signed, starts and doesn't play would reach everyone within a day.
- **The look was judged on pictures** and a made-up beat. The first minutes with real music may ask for other numbers.

## What only the owner can check

Both builds have been used by hand on the owner's computers, the Mac's with its sound off. What is left:

- [ ] How it moves: the liquid, the springs, the backgrounds and the light on the covers, with music one can hear.
- [ ] The bar as it opens and folds up, by hand: whether the flight of the cover and the buttons is quick enough, and whether a
  press on the bar ever opens it when something else was meant.
- [ ] The pointer over a list's heading, with each of the six versions: how bright it is, how far things go, and how far the
  cover leans (`LEAN` in `gleam.rs`). Most of it is a knob in Settings.
- [ ] The light under the pointer on rows, the sidebar, covers, Stats and the first start, and the ring that reaches for the
  hand: how strong it is, and whether it comes and goes quickly enough when one runs down a long list.
- [ ] The sidebar folded for an evening: whether the covers are enough to know what is what, and whether the button that folds it
  is found. The sizes 80 %, 125 % and 150 %.
- [ ] The coin, the card that is dealt off, the drop, the ribs on Home and the walking dots: whether they are quick enough for every day.
- [ ] On the Mac, macOS' question about the sound (every build with a new seal asks once more), visuals that follow the song
  after that, media keys, a night's sleep.
- [ ] The equalizer: the bands, each of the effects, whether anything clicks as it goes on and off, and whether headphones and
  speakers each come back with their own sound.
- [ ] Playing on this computer, set up from nothing with a real account: the key, the player that comes by itself, Tint picked in
  Spotify, and on Windows the firewall's question about the player's new place.
- [ ] A phone playing: how soon Pause, a seek and the volume show, and whether anything jumps back.
- [ ] Adding, removing and moving songs, then the same playlist in Spotify's own app.
- [ ] An artist with many singles: whether everything Spotify's own app lists under Discography is here, and how soon the songs
  of a release show when the page is scrolled. It has only met a stand-in: Spotify refused the account that evening.
- [ ] YouTube Music: Google's question about cookies, signing in, its sound under the visuals, typing in its search.
- [ ] YouTube Music in Tint's look, signed in: the sidebar's Library, a song with its video, an advertisement, the queue button
  that puts the song's page away again, the live background behind a page that scrolls. On Windows: the dark ground.
- [ ] Activity Monitor and Task Manager over an evening: playing, paused and hidden.

## Next, smallest first

1. What is on GitHub is the branch `tint-rune`: one commit for each push, with the files of `liquid-look` in it. Never push
   `liquid-look` itself: five sample photos that showed a recognisable face are gone from `prototypes/rune/assets`, but not
   from its history, and what was pushed once stays.
2. What the owner's first days with it turn up. For each, first a test in `rune/host/src/tests` with the shape Spotify really
   answered, without real names, IDs or tokens, then the fix.
3. One local workspace for the shared crates in place of revisions from GitHub. `tint-audio` still brings the analysis from
   before `tint-song`, unused.
4. The last box of step 5.
