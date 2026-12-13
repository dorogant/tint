# Tint reference

How Tint is built, what was measured and how each part is tested. The short
introduction is the [README](../README.md); [PLAN.md](../PLAN.md) is the original plan.

Internal names keep the project's earlier name, Floe: the Swift module, the Rust
`floe_core` crate, the `FLOE_…` build variables and the `-Floe…` development flags.

**Status:** Phase 5 settings and polish implemented. The gear button or **⌘,**
opens a native settings window with Visualizer, Background, Playback, Downloads,
Appearance, Account and About. English and Ukrainian interface text is bundled; choose a
language in Appearance. Queue and Devices have dedicated toolbar panels and an
opt-in Spotify permission flow. Playback quality, normalization and gapless
settings now reach librespot, and reconnecting preserves the song, position and
pause state. Tint's icon is its scalloped cover shape holding bands of indigo sound,
on a pale body.
A design pass adds a standard macOS toolbar and Settings window, Liquid Glass
controls, smooth transitions, redesigned lyrics and reference-style visualizers
(see [Design and motion](#design-and-motion)).

Limitations: the pinned engine has no crossfade support, so Settings labels it
unavailable. Offline downloads remain unavailable. Queue/device requests need
additional Spotify consent. Live queue and device-list requests pass with that
permission; response decoding, access gating and transfer requests also pass
offline tests. Device transfer has not been exercised against another live device.

Measured on a MacBook Air (M3) on 2026-10-08 with the release build, playing music
in a visible window. Each figure is Tint's own CPU over 10–30 s, from the
`-FloeSelfTestPerf` mode described under [Design and motion](#design-and-motion):

| Scenario | CPU before → after | Footprint |
|---|---|---|
| Library, effects off | 2.2% → 2.4% | ~90–110 MiB |
| Now Playing, effects off | 16–20% → 2.4–2.6% | ~95–115 MiB |
| Now Playing, circular bars | ~18% → 4.5% (one run) | ~100–110 MiB |
| Library, live background | 14–16.5% → 7.2% | ~155–165 MiB |
| Now Playing, bars and live background | 22–25% → 13.5% | ~160–175 MiB |
| Lyrics view | ~2.2% | ~105–110 MiB |
| Paused, effects on | 0–0.7% | ~95–110 MiB |

Most of the saving comes from moving continuous motion out of SwiftUI. Each SwiftUI
update re-lays out the whole window (~1.5 ms on the main thread), so animating the
cover and progress wave through SwiftUI cost ~15% of a core. The crawling cover rim,
the progress playhead's glide and the visualizer now run on Core Animation layers, and the live
background reads analysis frames itself. Lyric line changes still animate through
SwiftUI with a short spring; in a dense section they add a few percent while they run.
The live background defaults off.

## Requirements

- A Mac with Apple Silicon and macOS 26 or later. Intel Macs aren't supported.
- Xcode **Command Line Tools** with Swift 6.2+ and the macOS 26 SDK. Full Xcode is not
  needed. Install them with `xcode-select --install`; Software Update keeps them current.
- Rust via [rustup](https://rustup.rs). The first build installs the Rust release pinned
  in `core/rust-toolchain.toml` by itself.
- **Spotify Premium**, and a free Spotify developer app for your library (see below).

`scripts/build-app.sh` checks the tools first and says what's missing.

## Build and run

```sh
scripts/build-app.sh            # -> build/Tint.app (release)
scripts/build-app.sh --open     # build, then launch
scripts/build-app.sh --install  # also copy it to ~/Applications/Tint.app
scripts/build-app.sh --zip      # also pack build/Tint-<version>.zip to share
```

The script runs `cargo build --release` for the Rust core, `swift build` for the app,
assembles the bundle (Info.plist, generated native icon) and signs it (see
[Signing](#signing)). The first build fetches librespot and takes a few minutes.
`scripts/build-app.sh --help` lists the options and settings.

Universal builds aren't supported: `swift build` needs full Xcode for more than one
`--arch`, and the Rust core would need a second target and `lipo`.

### Spotify developer app

Tint reads your library (playlists, saved music, history) through the Spotify Web API,
which needs a developer app. Spotify only lets the app's owner and the accounts they
add sign in to it, so everyone uses their own. It's free and takes a minute:

1. Open [developer.spotify.com/dashboard](https://developer.spotify.com/dashboard) and
   choose **Create app**. Any name and description will do.
2. Under **Redirect URIs**, add exactly `http://127.0.0.1:8898/callback`.
3. Tick **Web API**, accept the terms and save.
4. Copy the **Client ID** from the app's Basic Information. Tint never needs the
   Client secret.

Paste the Client ID into Tint on first launch, in step 2. To change it later, open
Settings → Account; that disconnects the library until you connect it again.

To build your Client ID into the app instead, put it in a git-ignored
`.spotify-client-id` file at the repo root (or set `FLOE_SPOTIFY_CLIENT_ID`). Onboarding
then folds the field away. A Client ID is public, not a secret. The one Tint uses is
the one pasted in the app, then the built-in one.

### First launch

Tint asks for two approvals in the browser: **Playback** (librespot, with Spotify's own
client ID, nothing to set up) and **Library** (the Web API, through your developer app).
If the browser shows `INVALID_CLIENT`, the Client ID or the redirect URI doesn't match
the dashboard. Press **Cancel** in Tint, fix it and connect again.

Tint keeps both logins in private files (see *Credentials* under How it works), not
the Keychain, so rebuilds and changing signatures never ask for your password. Builds
before that used the Keychain: the first launch after updating may ask once for each
of the two saved logins while Tint moves them out. Choose **Allow**; it doesn't ask
again.

### Install

`scripts/build-app.sh --install` copies the app to `~/Applications/Tint.app`;
`scripts/install-app.sh` does the same for an already-built app. The installer verifies
the signature before replacing an existing Tint bundle and does not overwrite unrelated
items with the same name. `scripts/install-app.sh --desktop-icon` also puts a Tint icon
on the Desktop that keeps pointing at the installed app after updates. The installer
does not read or change credentials.

### Signing

Without a certificate the script signs ad-hoc, which is fine on your own Mac. An ad-hoc
signature changes on every build; Tint's logins don't depend on it.

A local certificate keeps the same code identity across builds, and lets Tint delete
the Keychain items of builds from before the files without asking. Create it once:

1. Open **Keychain Access** (Spotlight, or `/System/Library/CoreServices/Applications/`).
2. Menu **Keychain Access → Certificate Assistant → Create a Certificate…**
3. Any name, Identity Type **Self-Signed Root**, Certificate Type **Code Signing** →
   **Create**. It is stored in your login keychain.
4. Put its name or SHA-1 (from `security find-identity -p codesigning`) in a git-ignored
   `.signing-identity` file at the repo root, or set `FLOE_SIGN_IDENTITY`.

The first build after that asks whether `codesign` may use the key (choose **Always
Allow**). If the certificate isn't in the keychain, the script says so and signs ad-hoc.

With a paid Apple Developer account, the build can be signed with Developer ID and
notarized, so it opens on other Macs without a warning. Both steps are skipped unless
their variables are set:

```sh
xcrun notarytool store-credentials tint-notary --apple-id you@example.com --team-id TEAMID
FLOE_DEVELOPER_ID="Developer ID Application: Your Name (TEAMID)" \
FLOE_NOTARY_PROFILE=tint-notary scripts/build-app.sh --zip
```

That signs with the hardened runtime, sends the zip to Apple, staples the ticket to
the app and packs the zip again.

### Sharing a build

`scripts/build-app.sh --zip` packs `build/Tint-<version>.zip` (`scripts/package-app.sh`
does it for an already-built app). Send that file. (The public release is made with
`scripts/release.sh` instead; see Updates and releasing.) The other person needs an Apple
Silicon Mac with macOS 26 and Spotify Premium.

For anyone you don't know personally, share a build **without** a Client ID built in
(no `.spotify-client-id` file and no `FLOE_SPOTIFY_CLIENT_ID`). They paste their own in
onboarding; the setup screen walks them through creating one. Spotify's Developer Terms
don't allow handing out your Client ID, so never publish a build that contains yours.

A build with your Client ID is only for people you add to your developer app: put their
Spotify account's email in the dashboard under **User Management**. Development Mode
allows at most 5 users per app. They can still choose **Use your own Spotify developer
app** in onboarding instead.

A build that isn't notarized is blocked the first time it opens. To open it anyway:

1. Unzip it, move **Tint** to Applications and double-click it. macOS says it can't
   verify the app; choose **Done**.
2. Open **System Settings → Privacy & Security**, scroll to **Security** and click
   **Open Anyway** next to the message about Tint. Confirm with your password.

That's needed once per copy. Control-click → Open no longer skips the check on macOS 15
and later. As a last resort, `xattr -dr com.apple.quarantine /Applications/Tint.app` in
Terminal removes the download mark.

### Updates and releasing

A copy made for others (`scripts/build-app.sh --public`) updates itself; one built
from source for this Mac doesn't, since the public build would replace it without its
client ID and under another signature. **Settings → About** says which kind a copy is.

- **Checking.** Once a day, when Tint comes to the front, it asks GitHub for the
  repository's latest release (`api.github.com/repos/dorogant/tint/releases/latest`).
  The request names Tint and its version and nothing else. No timer runs for it; a
  failed check is tried again an hour later at the earliest. **Check Now** and the app
  menu's **Check for Updates…** ask at once, and the daily check can be switched off.
- **Offering.** A release with a higher version shows in Settings and as a row above
  the account in the sidebar. Nothing is downloaded until **Install and Reopen**.
- **Installing.** Tint downloads `Tint.zip` and `Tint.zip.sig` from the release and
  installs only if the signature fits the update key built into it
  (`UpdateInstaller.publicKey`, Ed25519), the unpacked bundle is Tint, is newer than the
  running copy and passes `codesign --verify`. Then the old copy is renamed aside, the
  new one takes its place, and a shell waits for Tint to quit, removes the old copy and
  opens the new one. Any failure leaves the installed copy as it was and says why.
  A release without a signature (0.4.0 and earlier) is offered with a link only.
- **Where it can't.** A copy opened straight from Downloads runs from a hidden
  read-only folder (App Translocation) and asks to be moved to Applications first. A
  folder the user can't change, or macOS refusing the swap (**Privacy & Security → App
  Management**), is reported in the same place.

To release:

```sh
# raise CFBundleShortVersionString in Support/Info.plist, commit, push
scripts/release.sh            # build/release/Tint.zip and Tint.zip.sig; publishes nothing
scripts/release.sh --publish  # the same, then the GitHub release v<version> with both files
                              # (--notes <file> gives it its text, which "What's New" opens)
```

Each release needs a version no release has had: installed copies compare version
numbers, so replacing the zip of an existing release reaches nobody. The update key's
private half is the file `FLOE_UPDATE_KEY` names, else `~/.config/tint/update-key`
(`swift scripts/update-signature.swift generate <file>` makes one). It is not in the
repository and must not be: whoever holds it can publish what installed copies will
run. Keep a copy somewhere safe; with the key lost, a new one has to be built into Tint
and everyone has to download that build by hand once.

`scripts/test-updates.sh` covers versions, GitHub's answers, signatures and the whole
install on stand-in app bundles in a temporary folder: every way an archive can be
wrong must leave the installed copy untouched. Not covered, because it needs a real
installed copy and two real releases: macOS letting an ad-hoc-signed Tint replace
itself (App Management), and the new copy opening without a Gatekeeper prompt.

### Build settings

All optional. Each is an environment variable; the first two can also live in a
git-ignored one-line file at the repo root.

| Variable | File | What it does |
|---|---|---|
| `FLOE_SPOTIFY_CLIENT_ID` | `.spotify-client-id` | Client ID built into the app; without one, Tint asks |
| `FLOE_SIGN_IDENTITY` | `.signing-identity` | local signing certificate (name or SHA-1); else ad-hoc |
| `FLOE_DEVELOPER_ID` | | Developer ID identity; signs with the hardened runtime |
| `FLOE_NOTARY_PROFILE` | | `notarytool` keychain profile; notarizes with `--zip` |
| `FLOE_BUNDLE_ID` | | bundle ID, default `com.antonchurchyn.floe` |
| `FLOE_UPDATE_KEY` | | the update key's file for `scripts/release.sh`, default `~/.config/tint/update-key` |

The default bundle ID is the original one, so existing settings carry over. With
another bundle ID Tint starts with fresh settings; saved logins in
`~/Library/Application Support/Floe` are shared.

`.github/workflows/build.yml` builds the app on GitHub Actions (ad-hoc signed) and runs
the offline tests: no Spotify account, network login or audio device involved.

### Self-test

Plays music, so don't touch playback while it runs. It checks the library API, search,
Liked Songs context playback, next/previous, audio flow and Now Playing, and logs to stdout:

```sh
build/Tint.app/Contents/MacOS/Tint -FloeSelfTest YES
```

Options: `-FloeSelfTestWrites YES` likes and then unlikes one song (no net change);
`-FloeSelfTestTour YES` visits every page (`-FloeSelfTestTourRounds N` repeats it, to
watch memory); `-FloeSnapshotDir <dir>` saves PNGs of each page (and on
`notifyutil -p com.antonchurchyn.floe.snapshot`), since Screen Recording isn't needed for that.
Window capture can't draw Liquid Glass, so snapshot runs draw glass controls as flat
tints and composite the toolbar on top; check the real window for the glass itself.

### Now Playing and lyrics

Use **Now Playing** or **Lyrics** in the toolbar's centre switcher. Timed lyrics follow playback;
click a line to seek to it. Scrolling manually stops automatic following until you
click **Follow lyrics**. Untimed lyrics, instrumental songs, missing lyrics and
request failures have separate states.

LRCLIB matches the track title, first artist, album and duration in seconds, with a
±2-second duration tolerance. Tint preserves version names to avoid syncing a live,
remixed or slowed recording to another version. Lyrics have a bounded, expiring
memory cache and never go to disk, logs or snapshots. The newer `hasWordSync` and
`lyricsfile` fields are ignored; this phase uses line timing from `syncedLyrics`.
Requests are serialized, spaced, and respect `Retry-After`. See [LRCLIB docs](https://lrclib.net/docs).

Run the synthetic parser, response, caching, rate-limit and cover-color tests:

```sh
scripts/test-phase3.sh
```

The live Phase 3 self-test plays a Daft Punk track, waits for its cover and synced
lyrics, checks seeking, plays for 20 seconds and pauses. It reports counts and
memory only, never lyric text:

```sh
build/Tint.app/Contents/MacOS/Tint -FloeSelfTest YES -FloeSelfTestPhase3 YES
```

For visual QA, add `-FloeVisualTest YES -FloeSnapshotDir /tmp/floe-shots` after creating
the output directory. Only synthetic lyrics are captured. Snapshot capture refuses
real-lyrics views even when triggered manually. These tests need only Command Line
Tools; XCTest is unavailable in the CLT-only installation.

### Visualizers and live background

The visualizer and the cover are set where they are seen: click the cover on Now
Playing and a panel opens beside it (a badge under the pointer says so). The
default is a circular bar visualizer around the cover; **Normal** places it across
the bottom. Both styles support **Bars** and **Wave**. Sensitivity changes only the
visual response. The **Live background** has the toolbar's panel (the waves icon)
to itself: its switch, the five kinds as tiles, the preset menu and **Auto preset**.
The sliders a preset sets, Blur, Chladni's plate controls, the beam count, the strobe
and lightning wait under **Fine-tune**, which opens as it was left. Settings shows all of it in full. The live
background turns the backdrop into a light show that plays along in layers.
When a tune comes back after contrasting music, its first gesture returns more
clearly. In **Fluid** the pools lean back into an arrangement, and in **Beams**
the pairs aim toward a familiar pose without restarting their sweep. In **Rain**,
**Highway** and **Musical Chladni** a blend of the cover colours returns to the
lamps, signs or sand. The Physical plate follows its vibration alone.

**Beams**: bass lights, widens and punches the outer
beams on each kick; hi-hats light the middle beams and glint in the haze; snares
flick the middle pairs across; the voice or lead instrument tints the smoke.
As a sustained melody rises, the inner pairs tilt outward; as it falls, they
tilt inward. This leaves the bass heads and the beat clock alone. Uplights stand in
two wings along the floor: the corner pair shines through a loud passage, the next
pairs join as the song builds, and a drop lights all of them. The rig is mirrored
about the centre line, so a beam and its twin on the other side always point
opposite ways in the same light. Beams move on damped springs, turn on the beat,
and change look on a drop or a lasting change of instrumentation. A steady
passage still gets a new look every 32 beats. They settle in silence. The opt-in
strobe follows the song's beat clock, so it flashes evenly on the beat while the
drums play (every other beat above 165 BPM, never more than three times a second)
and falls back to the kicks only when no tempo can be found. **Fluid** swirls the cover's colours and breathes with the
bass. The pitch of a sustained line bends opposing currents, and supporting
tones widen the pools. In the equal-level C5–C6 test, the currents reach half
their new bend in six analysis frames (200 ms) in either direction, including
pitch tracking but excluding device and display latency.
**Rain** is a window at night: the cover's colours hang beyond the glass as
a slow haze with tall smears of lamplight, and drops on the pane show the same view
sharper and upside down. It rains harder and the drops run faster as the song gets
louder (it never quite stops, so a quiet song still has its rain). Treble texture
thickens the rain, each kick lands a few heavy drops and shivers the pane,
the melody shifts light between near and distant lamps and the hats
glint on the drops. Nothing in it flashes unless **Lightning** is on (the strobe's
setting, under its other name for this kind): far off, lighting the mist and not
the street, at once where the song steps up, and otherwise every ten seconds or
so (sooner through a loud passage), on a kick or a snare if one comes within three
seconds and without one if not, so a song with no drums has its storm too; never
two strikes within five seconds. **Highway** is the
same wet pane with a road beyond it: four lanes of cars, vans and lorries under
the road's lamps, a town and its masts behind, a hoarding in the cover's colours.
It is drawn as a camera would take it: the street sharp, in light far above white;
that picture out of focus, so lamps spread and bloom; then the pane, whose mist
shows the soft picture and whose drops show the sharp one upside down. Traffic
thickens and speeds up with the song's energy and rhythmic density, every tail
lamp flares on a kick, the road's lamps rise with the lead and harmony and
the masts' red lamps blink on every other beat. Head
lamps stay white and tail lamps red; the road's lamps are sodium turned a third of
the way to the cover's colour. Its lamps are small, so they may pass the brightness
that keeps text readable, as Beams' cores do; anything broad is held under it.
Lightning and Blur work on it as on Rain. The **Rainy**
preset uses Rain, and the auto preset picks Rainy for genres that name the mood
("sad", "slowcore", "melancholia").

**Chladni** shows sand on a square plate seen from above. Choose **Live background →
Chladni → Fine-tune → Plate mode**, or use the same controls in Settings. **Musical**
is the default. **Physical** responds to the pitches themselves, so a sustained
note near a resonance can move more sand than a loud drum hit. Plate mode, drive
position and figure size survive a preset change and a restart.

**Musical** shakes the plate from the middle. It uses standing waves tuned for
the picture: figures of p by q waves, each ringing at a pitch
of 50 Hz × size² × (p² + q²), from 225 Hz to 7.2 kHz, and as sharp as steel rings (a Q of
150). Raising **Figure size** (75% to 200%) makes the simulated plate smaller,
so the same note draws fewer, larger cells: a 1 kHz note draws 3 by 5 at
75%, 2 by 4 as designed and 1 by 2 at 200%. At large sizes, where resonances
are far apart, the picture also uses a weaker drive at three times the note's
frequency. At 200%, for example, a 600 Hz tone between the 400 and 800 Hz
resonances draws the 1,800 Hz figure. This extra drive fades out for high
notes and never changes the audio. Grains travel farther between the wider
lines to keep them from collecting in a few bright spots.

The analyzer finds the six strongest pitches in the music (within 3 Hz for a
steady note). The plate tracks them across frames even when their order changes.
If a note and two different overtones agree, most of the overtones' power
goes to the note. An octave on its own keeps both pitches. The plate favours
sustained tones over momentary peaks, follows up to four at once, and each shakes the figures tuned
near it, harder the nearer, in step above its pitch and against it below, so the
lines bend as a note slides and snap to a new figure as it crosses one. About
90,000 grains in a 1500×950 window, moved on the GPU, are thrown about wherever
the plate moves and lie still where it doesn't, so they gather on the nodal lines:
a held note draws a clean figure in a second or two, a chord draws the figure of its
strongest note with the rest as a tremble. Heavy grains hold the lines, ordinary
ones follow the changing figure and fine ones fly furthest. The lead brings out
one cover colour in the heavier grains and supporting tones another in the fine sand.
Louder music moves the sand faster and silence leaves it where it was.

Bass flexes the field, kicks make every grain hop, a snare scatters a travelling
ring, hats glint and a sustained noisy high end lifts the fine grains. A build
tightens the lines while the grains tremble. A returning kick with a strong enough
rise in energy throws them outward to gather again, at most once in six seconds.
These are responses to sound, not instrument labels or a prediction of the next beat.
**Blur** melts the grains into lines of light; **Glow** sets the haze
round them. It has no strobe. **Bass punch** scales the kick response;
black-and-white covers draw clean white light. Colours always come from the cover.

**Physical** starts with evenly scattered sand. It models a thin aluminum square
with simply supported edges, not a free plate clamped at the centre. At 100%
figure size it is 40 cm across and 0.8 mm thick. Its sides scale inversely with
figure size; doubling the setting raises each resonance fourfold. A central point
drive cannot excite a mode that has a node at the centre. **Off-center drive**
moves it to 37% across and 43% up the plate, bringing out asymmetric figures.
**Reactivity** scales the force and **Speed** scales grain travel time. **Bass
punch** is disabled: there are no added kicks, flashes or drops.

`PhysicalPlate.swift` uses a density of 2,700 kg/m³, Young's modulus of 69 GPa,
Poisson ratio 0.33 and Q of 60. For side L, thickness h and bending stiffness
`D = E h³ / (12 (1 − ν²))`, a mode with m and n half-waves rings at
`π/(2 L²) × √(D/(ρ h)) × (m² + n²)` Hz. Up to six measured tones (150–7,000 Hz)
drive the plate, undoing the analyzer's treble tilt and mapping full scale to 12 N
at 100% reactivity. For each tone the three strongest pairs of sine modes retain
both spatial orders and the in-phase and quadrature response. The strongest
mode sets the time to build up and ring down. Phase is integrated from pitch,
not measured from the waveform; only tones within 30 Hz contribute beat terms.

The Metal kernel launches resting grains only where the estimated acceleration
exceeds gravity. It tracks height and velocity through flights and inelastic
landings. Random scatter and a drift toward lower vibration energy approximate
surface contact. A rotating 192×192 density grid spreads crowded grains rather
than resolving individual collisions. The window shows the middle of the square,
with a soft boundary to keep sand in view. This is a reduced model, not a
calibrated prediction for a particular plate or shaker.

`FLOE_BACKGROUND_ONLY=chladni,physical scripts/test-background.sh` checks both
modes, including harmonic handover, grain positions, silence, seek and rendered
lines. Physical also checks driver position, phase, damping and the lift threshold.
Set `FLOE_BACKGROUND_PREVIEWS` to a temporary directory and `FLOE_CHLADNI_AUDIO`
to local 44.1 kHz files (commas mix parts, semicolons separate examples) to
compare ten-second Musical strips and three passes through each clip in Physical.
Pitch changes and contrast describe the picture, not note accuracy. On an M3 at
1500×950 pt, an earlier back-to-back check of Musical's response changes measured
1.6 µs of motion and uniforms per display frame with no heap allocations both
before and after; GPU time was 0.71 and 0.69 ms respectively. Renderer CPU was
8.0% and 8.6% of one core. A single pair doesn't establish a speed difference.

Adding Physical on the same M3 at 1500×950 pt: Musical measured 0.68 ms of GPU
time per frame before and 0.64 ms after, Physical 0.75 ms. Motion and uniforms
took 1.8 µs before, 1.7 µs for Musical and 2.8 µs for Physical after, with no
heap allocations in either path. Physical used 1.5 MiB more GPU memory while
selected; neither mode grew its GPU allocation over 3,000 frames.

**Blur** sets how soft the live light is, and it is drawn that way rather than
blurred afterwards: 100% is each kind as designed. Toward 0% Fluid's colours keep to
their own ink with an edge where two meet, a finer current draws threads out of it
and the ink ends at an edge against the dark water; Beams narrow to half their width
and brighten. Toward 200% Fluid's current barely stirs, its threads even out and its
colours run together into round blobs; Beams widen to 2.2 times, dim to match and
lose their motes. For Rain it is the mist on the pane: at 0% there is almost none,
so the lamps stand clear and the drops are at their sharpest; at 200% the pane is
all but fogged over and the drops are a faint grain in it. It is a taste like the strobe, so no preset sets it and moving it
leaves the preset alone. The default look costs the GPU nothing extra; at the ends
(M3, 1500x950 pt window) Fluid takes 0.57 ms a frame at 0% against 0.41, and Beams
1.13 ms at 200% against 0.87; Rain costs the same at either end. The Blur under Settings ▸ Cover backdrop is a
different thing: it blurs the still cover picture behind the light.

Analysis runs at 30 Hz while Tint is active and a visible effect needs it.
The analyzer uses the sum and difference of the stereo channels over a rolling
2,048-sample Hann window (46 ms at 44.1 kHz). The two power spectra add even if
the channels are in opposite phase. Four ranges cover bass, low mids, mids and
highs. A recent RMS peak sets extra gain for quiet musical cues, capped at 30 dB
and tapered back to zero near silence. This never changes the sound, absolute
band levels or the pitches and amplitudes sent to the plate.

- The **lead** estimates sustained, centred midrange tones. A soft mask reduces
  bins with strong side energy. The level between peaks helps reject broadband
  noise. Where a single centred peak fills a three-bin band, its two flanks
  count less toward the lead's noise estimate. This keeps notes around B4
  audible to the lead detector without changing the drum detector's floor.
  A trailing seven-frame median favours notes over attacks. A second
  cue tracks the strongest sustained pitch among the six peaks, grouping
  likely overtones as on the plate. This lets a prominent panned solo through
  even when it fails the centre test. A central piano chord may register
  as a lead and a wide lead may fall into the backing. These are visual features.
  Tint does not isolate a singer or produce separate audio tracks.
- **Stereo width** measures side power relative to total midrange power. It opens
  the mirrored beam rig, moves Fluid’s pools apart and lights Rain’s distant lamps.
  A panned mono source and a wide recording can both excite this cue.
- **Attacks** come from rises in the peaks and the floor between them. The
  floor carries more weight for snares and hats so a chord can’t easily mask a
  drum. Short slices (about 11 ms) measure sudden rises in high-frequency energy
  in both channels. A sharp edge can confirm a hat buried under the bass; it
  cannot trigger a hit by itself. A bass note and a kick, or a snare and hat
  together, can still be confused.
- **Groove and phrasing** use separate signals for expressive hits and the
  beat grid. A strong offbeat kick moves the picture without taking the next
  beat's flash. The detector compares roughly a beat of spectral balance, width,
  pitched backing, energy and treble texture with several seconds of context.
  A buildup opens the rig, a break in the rhythm pulls it in, and the return
  or a sustained change of texture can cue a new look even at equal volume.
  These fast cues operate independently of longer musical memory.
- **Returning phrases** use the six strongest peaks after persistence and
  overtone grouping. A note shared by both channels carries more weight than
  a wide accompaniment. Every ten analysis ticks, `SongMemory` normalizes a
  pitch-class profile, folding octaves together. It compares four seconds of
  profiles in order, not just their average. The two passages must be at least
  eight seconds apart. A repeated match at a consistent delay, several pitch
  changes and contrasting music in between are required. A continuous loop or
  a volume change by itself shouldn't count. The first gesture follows the
  pitch material; a return uses the stored gesture, not a new random choice.
  The gesture eases in with a 0.85 s time constant and doesn't trigger flashes.
- A return that's fuller than the intervening music on both hearings suggests
  a **chorus**; a quieter one suggests a **verse**. Ambiguous returns can still
  have a gesture. These are guesses for the picture, not a song map, source
  separation or lyric analysis. A shared backing can fool the matcher, and a
  key change, a buried tune or a substantially different performance can defeat it.
  The 2,048-block ring holds about 11 minutes of heard music, in memory only.
  Pauses, hidden windows, rate changes and extended silence break the current
  phrase without deleting completed ones. A track change or seek reported to
  the analysis tap clears the history, even while the tap is disabled.

`FLOE_BACKGROUND_ONLY=themes scripts/test-background.sh` checks synthetic returns,
same-key passages, different overtone balances, level and timing shifts, negative
controls, interruptions, the history limit and the five offscreen Metal outputs.
`FLOE_STEMS_THEMES=1 scripts/score-layers.sh` replays each mix's first six seconds
20 dB quieter after six seconds of drums and bass. It also tries quieter drums,
removing the lead and playing drums alone. A hit requires at least 20 frames
matched at the correct 12-second delay. These are arranged repeats, not annotated
choruses from complete songs. Across 14 families, the four cases matched in
10 / 9 / 3 / 0 families with centred leads and 8 / 7 / 2 / 0 with original
stereo placement. The lead-removed matches are a reminder that the backing is
still audible to the detector. On the M3, the steady-tone analyzer measured
8.3 µs/frame before and 8.5 after. A separate 12-minute random-note test with
the history already full spent 4.14 µs/tick on the memory search on average
(55.7 µs slowest tick), with no false returns. The repeating-phrase test
measured zero per-frame allocations across a ring wrap.

`FLOE_STEMS_DETAILS=1 scripts/score-layers.sh` mixes families of GarageBand
Apple Loops. Across 14 families, the lead averaged 0.362 with the lead over
drums and bass, 0.178 with the backing instead and 0.062 with neither. With
the lead folded to mono it won by at least 25% in 12 of 14 families. With its
original stereo effects (`FLOE_STEMS_NATIVE=1`) it won in 7. Mixed detections
matched the same detector on the isolated drums within one frame with F1
0.798 / 0.884 / 0.964 for kicks, snares and hats. That measures consistency
with the drum part, not accuracy against human annotations. On mixes attenuated
by 26 dB, 2,190 of 2,291 attacks remained within a frame and 67 were extra.
The optional recordings need the corresponding loops installed locally.
To keep drum event times fixed across revisions, run the scorer with
`FLOE_STEMS_SAVE_REFERENCE=/path/to/new.json` on the first revision and
`FLOE_STEMS_REFERENCE=/path/to/new.json` on the second. Use the same loops,
filter, stereo setting and scorer for both. The file contains event indices
grouped by family. Existing files are never overwritten.

With the earlier isolated detections held fixed, native stereo hat agreement
rose from 0.870 to 0.943 (231 to 63 missed, 21 to 62 extra); kicks went from
0.797 to 0.801 and snares stayed at 0.880. The stereo lead won in 7 families
instead of 5, but backing alone also rose from 0.138 to 0.172. These are
tuning loops, not independent annotations. Mixed stereo analysis including
input copying took 18.1 and 18.9 µs/frame before and after in individual M3
runs; the retained-frame analyzer and all five motion paths still measured
zero heap allocations per frame.

The Metal background draws at about one pixel per point
on the display's refresh (Beams, Rain, Highway and Chladni 60 Hz, Fluid 30 Hz; in a 1500×950 window on an M3, Rain takes 0.64 ms of GPU a frame, Highway averages 0.58 ms and Chladni's two modes take 0.64–0.75 ms with the sand moving; a new Musical plate settles its sand in about 12 ms, once; encoding a frame takes the render thread 36 µs, as Highway's does), with the haze at quarter
resolution, on a thread of its own so the interface can't hold up its frames. Both clocks stop on pause, when effects are disabled, or with app/system
Reduce Motion. A background paused in view doesn't stop where it stands: it keeps its light and loses its pace over 1.4 s
(the ink, the rain and the traffic glide to a halt, the sand hops less and less and lies where it is, the beams' heads swing in on their
springs, a flash fades out), and its clock stops 2.2 s after the pause, 66 frames later for Fluid. Covered, minimised or with
Reduce Motion it stops at once, as before. The wind-down is ended by a timer on the main thread, every play starts a new clock, and a running clock
that has tried no frame in two seconds is started again: a display link can stop firing unannounced, and in 0.4.7 one that did so during a wind-down
left the background standing still until Tint was restarted. A kind's textures are let go when another kind is chosen (they used to stay: 9.9 MB of street after
Highway and 11.4 MB of sand after Chladni in a 1539×975 drawable); the suite's `memory` part checks that, and that frames, resizes and renderers made and let go leave nothing behind. Hidden visualizers stop analysis unless the live background needs
it. Self-tests temporarily bypass the foreground requirement.

```sh
scripts/test-phase4.sh
build/Tint.app/Contents/MacOS/Tint -FloeSelfTest YES -FloeSelfTestPhase4 YES
```

The offline checks cover the bounded stereo tap, FFT frequency response, silence,
antiphase/right-only stereo, rolling windows, reset/decay and Metal compilation.
The live check measures real PCM, cadence and audio underruns, exercises every
style/shape, and verifies pause, hiding, disabled effects and Reduce Motion. Add
`-FloeVisualTest YES -FloeSnapshotDir /tmp/floe-shots` for synthetic-only visual QA.
The live test restores visual preferences afterward and leaves playback paused.

### Equalizer

**Settings ▸ Playback ▸ Equalizer** has ten bands an octave apart (32 Hz to 16 kHz,
±12 dB each) and presets; moving a band makes the preset Custom. It is for Spotify
Soloist, which plays its own sound and has no equalizer. While the equalizer is on
and a song plays, the Core Audio tap that feeds the visuals also mutes Soloist's
output (`mutedWhenTapped`: the mute ends with the tap, so Soloist is heard again if
Tint quits or crashes) and hands every frame to Tint's own `AVAudioEngine`, which
runs it through `AVAudioUnitEQ` and plays it. That adds about 30 ms: one tap
delivery plus 1024 frames, the cushion that keeps the two audio threads from running
each other dry. The visuals still analyse the sound as it left Soloist.

- **Level.** Boosts are paid for in headroom: the whole signal is turned down by the
  largest gain the bands add up to (Bass boost: 7.1 dB), so a song mastered to full
  scale doesn't clip. Cuts cost nothing.
- **When it holds the sound.** From just before Tint tells Soloist to play until three
  seconds after it pauses, so the engine and the tap rest while nothing plays. A song
  started from another device is taken over when Soloist reports playing, a moment in.
- **Never silence.** A tap without the System Audio Recording permission starts
  normally and delivers silence, and macOS offers no way to ask. So Tint mutes Soloist
  only after the tap has delivered sound once (remembered across launches), and hands
  the sound back if the tap goes silent for ten seconds of playing, or if its own output
  stops asking for sound for two seconds and two fresh starts don't revive it.

```sh
scripts/test-equalizer.sh
```

checks the settings and presets, the ring between the two audio threads (every order
of turns, then two real threads racing), and the production audio graph rendered
offline at 44.1, 48 and 96 kHz: flat changes nothing, the audio unit measures within
0.01 dB of the formula the headroom is computed from, and no setting raises any tone
above the level it came in at. How it sounds through Soloist needs a listen.

### Listening history

Tint keeps its own record of what it plays, in
`~/Library/Application Support/Floe/History/plays.jsonl`, on this Mac only: Spotify's
history holds fifty songs and doesn't say how long each was listened to, and a mix can
only leave out what you've heard if something remembers it. A song counts once thirty
seconds of it have played (half of it, if it's under a minute), so skipping through a
list leaves no trace; time paused isn't counted. One JSON line per play, appended as
songs play and written again when a play goes on (the later line wins); the newest
20,000 are kept. Nothing in it leaves the Mac except the Spotify IDs a mix starts from
(below). `scripts/test-history.sh` checks what counts and what survives a restart.

### Mix

The **Mix** page makes a mix to order and steers it while it plays. Spotify gives
Development Mode apps no recommendations and no measure of mood, so the songs come from
[ReccoBeats](https://reccobeats.com), an independent service that needs no key: given up
to five Spotify track IDs it answers with a hundred neighbours, and for any track it
knows, how cheerful (valence) and how driving (energy) it is. Tint talks to it only
after the button that creates or steers a mix is pressed, and sends only track IDs: the
songs the mix starts from and the candidates it asks about. Nothing about the account.

- **The questionnaire**: where to start from (today's listening, this week's, liked
  songs; a history too thin falls back to Spotify's recently played, then to liked
  songs, and the page says which was used), whether liked songs may appear (leave out,
  allow, only liked), whether songs already heard in Tint may, the mood (Sad, Mellow,
  Any, Bright, Happy), the energy (Calm, Any, Energetic) and the length (30 minutes,
  1 hour, 2 hours, keep going). Answers are remembered.
- **Choosing**: a batch is a hundred candidates and their valence and energy. Seeds,
  songs already in the mix, liked songs and heard songs are left out as asked; the rest
  are ranked by distance from the mood and energy. Sad and Happy also refuse songs on
  the wrong side (valence above 0.40, below 0.60); the stops between only rank. No more
  than two songs by one artist per batch, never two in a row. Each batch starts from a
  different subset of the seeds, and another is fetched when fewer than ten chosen
  songs remain. "Only liked" takes the liked songs themselves and picks among them.
- **Steering**: Spotify's queue can be added to but not cleared, so Tint hands it only
  the song playing and the next two. Everything further ahead lives in the mix, and
  Sadder, Happier, Calmer, More energy and the two switches choose it again at once. A
  change is therefore heard after two songs at most. Songs still the mix's own can be
  taken out one by one.
- **Letting go**: the mix follows the player's song changes and runs no timer. When a
  song plays that it didn't hand out, the user has chosen something else: it stops
  adding and returns to the questionnaire. It never takes playback back.

`scripts/test-mix.sh` checks the answers' parsing against captured ones, the seeds and
their rotation, every filter, the ranking, refills, the length, steering and letting go,
with a stand-in service and player. What the mix sounds like, and whether ReccoBeats'
neighbours suit a given taste, needs listening.

### Stats

**Stats** shows listening in numbers from two sources kept apart. *In Tint* comes from
the listening history: for today, 7 days, 30 days and all time, the time listened,
plays, different songs and artists, top artists by time and top songs by plays, and a
bar chart of listening by hour, day, week or month. It starts counting the day the
history starts and says so. *On Spotify* is Spotify's own ranking of the account's top
artists and songs over about four weeks, six months and a year (`me/top`), which covers
every device and goes back further. Disconnecting or reconnecting the library clears
Spotify's cached rankings, not the listening history on this Mac. Pending playlist
and Like edits stop; this can't undo a change Spotify has already accepted.
`scripts/test-library.sh` checks delayed replies across two synthetic accounts.
`scripts/test-stats.sh` checks every number against hand-made histories, at local
day boundaries.

`scripts/render-pages.sh` draws the Mix and Stats pages offscreen in their states, in English
and Ukrainian.

### YouTube Music

⌘2 opens the site's library, search, queue and streaming player in a persistent `WKWebView`.
⌘1 returns to Spotify. Browsing alone doesn't change the audio source. The player has its
own WebKit profile; signing out from Tint clears that profile, not Safari. What 0.4.11's
own player kept (a copy of the browser's cookies, a Python environment, the played songs) is
deleted at launch (`YouTubePage.removeLeftovers`). If Google
declines embedded sign-in, the browser button opens the site separately, not a way to sign
Tint in. No passwords, cookies or media URLs pass through the playback bridge.

The web view names itself as the installed Safari (`YouTubePage.browserName`). Under its own
name, which gives only the engine, the site answers "not optimized for your browser" with a
link to Chrome. A sign-in's redirects may pass through any of Google's own hosts
(`YouTubePage.google`); a link that leaves the site opens in the browser.

An isolated script on the Music origin reports media events, timing and public track metadata
to `YouTubePlayback`. Play/pause, skip, volume and seek use the page. Shuffle, repeat, the like
and the song's page (video, queue) are the site's: Tint's controls press them on the site's bar
and show what it reports (`repeat-mode`, `like-status`, `player-page-open`). These, next/previous
and the metadata fallbacks depend on the site's markup. While an advertisement plays, seek and
skip from Tint do nothing.

On the site's page its own bar is the only one: Tint's bar leaves (`MainView`), unless a
Spotify song is the one shown, which the site's bar can't control. Tint's controls stay on Now
Playing, Lyrics and Spotify's pages.

The page reports its position once a second, and Tint is corrected only when the two are more
than 0.4 s apart or after a seek (`YouTubePage.Session.drift`): every correction restarts the
progress bar's and the lyrics' clocks. On the real site Tint's clock stayed within 0.2 s of the
song through play, pause, resume and a seek, with one event for each.
For live effects Tint requires one active WebKit output attributed to its own PID. The macOS
responsible-PID lookup is an optional, non-public system symbol. If unavailable, ambiguous or
silent, Tint leaves playback alone rather than capturing other apps. EQ only takes over after
the tap has heard sound. Retry from the player bar after granting System Audio Recording.
`scripts/test-youtube.sh` uses offline HTML in a temporary WebKit store. Real sign-in, audio
permissions, sound quality and visual timing need a listening check on the Mac.

### Design and motion

Tint follows macOS conventions where they fit. The window has a standard unified
toolbar beside the window controls: Back, a Library / Now Playing / Lyrics switcher,
and one group of Live background, Queue, Devices, Appearance and Settings buttons, all in
the system's Liquid Glass. Settings is a standard tabbed window with grouped forms.
The Play buttons use interactive glass, search lives in the toolbar
(⌘F), and SF Symbols morph
or bounce for play/pause, like, repeat, transport presses and the volume level.
Shuffle has a half-second crossover twist, elastic squeeze and fading accent
ripple on each press. It dispatches playback immediately, adds no idle animation,
and falls back to a quiet state change with app or system Reduce Motion enabled.
Large panels stay tinted rather than live-blurred, which keeps GPU and memory use down.

Motion is short and event-driven, and app or system Reduce Motion turns it off.
Going from Library to Now Playing, the cover flies out of the mini player into place
(and back again). Library recedes and softens while Now Playing and Lyrics rise
over it, and the visualizer ring fades in once the cover lands. Clicking the mini
player's cover also opens Now Playing, and the chevron at Now Playing's top left
(or Escape) goes back to where that was done. On a new song the title and mini-player
details roll up into place and the cover dips and springs back. Shelves ease cards
in at their edges as they scroll, artwork lifts on hover, and the playing indicators
in the sidebar and track lists animate. Volume and the mini player's progress are
soft capsules that thicken under the pointer.

Going back (the toolbar's Back or **⌘[**) and searching from the keyboard show the
page at once: no crossfade, and its sections don't make their entrance again. A
track row lights up once the pointer has stayed on it for 30 ms, so dragging the
pointer down a playlist costs nothing: before, each row crossed took about 4 ms of
main thread to light and its fade redrew the row's gradient wash and text on the
CPU every frame (15 ms a frame in `scripts/benchmark-scroll.sh`'s `sweep` run, with
the live background, which then drew on the main thread, dropping frames). Rows now
fade through opacity and transforms only, and the live background draws on a thread
of its own: with the main thread blocked for half a second it still shows all 30 of
its frames (none before). At launch the window fades in; on first
run the sign-in card stays up through both steps.

The quote button at the top right of Now Playing (**⇧⌘L**) hides the lyrics; the
cover and visualizer slide to the centre and grow.

The screen button beside it (**⇧⌘H**) puts the controls away: the toolbar, the
progress bar, transport, volume and the panel's tint go, the cover grows, and the
cover, the song's name, the lyrics and the background are all that's left. Moving
the pointer shows a **Show controls** button and the window's buttons for 2.5 s;
once it rests they go again, and the pointer with them. Escape, ⇧⌘H or any other
surface brings the controls back. Lyrics has the same button at its top right;
there the bottom bar goes with the toolbar. The star beside the song's name on
Now Playing saves it to Liked Songs.

In full screen macOS moves the toolbar into a window of its own and gives it an
opaque grey background. Tint hides that background, so the toolbar sits on the
backdrop as it does in a window.

On Now Playing the cover is a plain disc with a pale hairline rim in the cover's
colour; it doesn't move. Its panel (a click on the cover) swaps it for a **Card**: a rounded
square standing in perspective over its reflection, swaying 19° to each side every
11 seconds and stopping on pause. Core Animation runs the sway, and **Cover motion**
turns it off (the card then holds a 12° turn). The card is glossy: a wide, soft
diagonal wash of light lies on it like a lamp's reflection in a film, and crosses
toward whichever edge turns nearer, on the sway's own clock. A band with a bright
core read as a stripe painted on the cover, so the wash has no edge in it.
Nothing can ring the card, so its
visualizer is always the strip along the bottom. The circular visualizer scales with
the cover. **Rays**, the default, are 168 hairlines that brighten as they grow, so a
quiet passage leaves a faint rim; **Bars** are mirrored radial bars with bass at the
top; **Wave** is a filled halo whose lobes follow the spectrum. Along the bottom,
**Rays** grow both ways from the middle line and **Bars** stand on the floor, both
mirrored around the middle (bass at the centre). **Wave** is a twisted ribbon of round beads
that drifts sideways; each bead swells with the part of the spectrum it passes.
Colors run from pale at the top to the cover accent at the bottom, and all motion
freezes with the analysis on pause.

The visualizers and the live background draw adaptive levels rather than raw
loudness. Each band is measured against its own last couple of seconds, so kicks,
snares and hi-hats each flare their own part of the ring. A band that's simply
always loud, like the bass in most songs, settles mid-way instead of pinning the
top, so each song gets its own shape. The bead ribbon drifts faster when the music
is louder.

In synced lyrics the current line sits on a frosted pill that glides to the next
line and glows softly, tinted toward the cover. Upcoming lines settle one after
another with a short easing curve; lines further away dim, shrink and soften. The line
clock wakes only when the next line is due, about 150 ms early so the motion lands
with the vocal. The first line after an intro fades and glides into focus, just
like neighbouring lines, while opening the view or a long seek
jumps straight there. Hover highlights a line, and clicking it seeks. After a manual
scroll, a glass **Follow lyrics** button resumes following.

`-FloeSelfTest YES -FloeSelfTestDesign YES` plays a liked song and runs the
real-audio effect checks; add `-FloeVisualTest YES -FloeSnapshotDir <dir>` for
synthetic-only snapshots of every visualizer style and the lyrics view.
`-FloeSelfTest YES -FloeSelfTestPerf YES` holds each visual scenario for 10 s and
logs CPU, analysis and background frame rates, and footprint. It also checks that
the cover rim and progress playhead move while playing and stop on pause, and compares
raw and adaptive equalizer shapes on two of your liked songs.
`-FloeSelfTestPerfOnly <name>` holds matching scenarios instead, for 30 s when only
one matches (useful with `sample`). It restores every preference afterwards.

Window snapshots can't show Core Animation masks or motion, so `scripts/test-layers.sh`
renders the real cover, visualizer and progress-track layers offscreen with
`CARenderer`, inside a top-down parent as SwiftUI hosts them. It checks pixels: the
disc is upright and round under its rim and shows a new image at once without a fade, bass sits at the top of the
ring, bottom bars stand on the floor, the halo is pale on top, and the progress fill covers only
the elapsed part. Additional checks cover height-only progress resizing, the track
thickening with a thumb only under the pointer (and with Reduce Motion), the playhead
gliding only while playing, and the bead ribbon's overlap. The card must be upright
and in perspective over a reflection that fades out, its light must lie
where the turn puts it, and a short ray must be fainter than a long one
(`FLOE_LAYER_PREVIEWS=<dir>` writes them as PNGs, with the card at five turns on the
picture `FLOE_LAYER_COVER` names). Its dim rear ribbon is now clipped by Core Animation rather
than a polygon subtraction on every frame. Synthetic path-generation time fell
from 0.411–0.433 ms to 0.051 ms/frame (~88%); this excludes compositor/GPU work and
is not a new whole-app CPU measurement.

`scripts/test-background.sh` exercises the production Metal renderer with synthetic
colors and spectrum data, including GPU pixel readback. Paused cover/accent changes
and window resizing redraw one static frame; unchanged settings stay idle. Changes
that arrive during GPU work coalesce into the latest replacement frame. It also feeds
synthetic songs (kicks, snares, hats, vocals, drops, silence) through the real
analyzer and checks the layer mapping, motion limits, crisp edges and flash rate.
For Chladni it plays pure tones and checks that the sand gathers on the predicted
nodal lines. In Musical (on the plate that rings
from 30 Hz: 390 Hz on 2 by 3, 1020 Hz on 3 by 5, 2160 Hz on 6 by 6, 3180 Hz on 5 by
9, with 5 to 14 times the light there; 1 kHz on 2 by 4 as designed and on 1 by 2
at the coarsest), it also checks that louder moves it faster, silence leaves it
still and a kick makes it hop. In Physical the centred drive draws (1,5), (3,5)
and (5,7) at 315.7, 412.8 and 898.5 Hz. The offset drive draws (2,5) at 352.1 Hz.
Across these four renders the nodal regions were 10.6–18.5 times as bright as
the most strongly vibrating regions.
`FLOE_CHLADNI_AUDIO=a.caf,b.caf` with `FLOE_BACKGROUND_PREVIEWS` writes strips of
the plate under recorded music.

Highway renders the street and its two blurs at 30 Hz while its wet pane runs at
60 Hz. The street and near blur use half-resolution textures, and the bloom uses
quarter resolution. In consecutive offline runs on the M3 (2026-11-29), this and
fewer pane samples reduced GPU time from 0.91 to 0.58 ms per frame at 1088×689
pixels (the drawable for a 1500×950 pt window), about 36%. These are GPU timings,
not whole-app CPU measurements. The pane now uploads only its shared rain state,
without calculating Rain's unused lamp positions and colours. Street reuse is
invalidated by settings changes, still frames and even one-pixel resizes; the suite
also checks that disabling flashing removes a flash from an already paused frame.

**Auto preset** (off by default) picks the live-background preset for each song: from
the artist's Spotify genres when available (cached per artist), otherwise from about
10 s of the sound (tempo, steady kick, bass weight, hats). Choosing a preset or moving
a slider turns it off; it never enables the strobe. `scripts/test-autopreset.sh` checks
the genre table, the sound classifier and the cache; `-FloeSelfTestAutoPreset YES` logs
what Spotify returned for each playing song and the preset chosen, without playing
anything itself.

`scripts/test-palette.sh` runs cover colour extraction on drawn covers (black and
white, sepia, dark red, navy, pastel, neon specks) and checks that neutral covers
stay neutral, dark ones keep their hue and nothing turns green that isn't.
`scripts/test-layout.sh` renders the real window offscreen with a fake library at
three sizes and checks alignment guides, scroll resting positions and search focus;
PNGs go to /tmp/tint-layout.

`scripts/benchmark-lyrics.sh` renders lyrics offscreen with synthetic timed lines
(steady, changing, a playing instrumental gap, paused) and measures CPU, window
layouts and line-clock wakeups; `FLOE_LYRICS_LOOK_DIR=<dir>` saves the gap's look. It needs neither Spotify nor saved credentials. An optional first
argument selects another `LyricsView.swift` to benchmark against the same fixture.
The production lyric clock now sleeps until the next line, and stops waking after
the final line or during pauses. Progress motion also stops while Tint is inactive
and with Reduce Motion. Now Playing bounds the cover and visualizer by the available
column width so they fit in tall, narrow windows.

The lyric blur/glow treatment is retained: removing it alone did not reduce CPU in
the isolated test. Bounded 0.35 s scrolling and 0.3 s row transitions settle before
the next dense line change. With synthetic changes every 1.25 s, the final view
measured 31.7–33.1% CPU; the old view measured 35.6% after warmup and 66.6% in a
changing-only run. Warmup variance is substantial, and these figures describe the
isolated lyric window, not whole-app playback. Final steady/paused samples were
0.02%, with no clock reads. Changing lines required 16 reads over 20 s, versus 32
before the clock change.

### Settings and recovery

The native Settings window shares the same visual preferences as the toolbar's
and the cover's panels. Background blur is computed from a tiny cover thumbnail, with slider
changes coalesced; glass intensity and four fixed accent colors apply immediately.
English/Ukrainian switching changes interface text, including count plurals;
catalogue metadata and lyrics retain their original language.

Streaming quality (96/160/320 kbps), normalization and gapless playback take effect
on the next playback session. **Apply and reconnect** preserves the current song,
position and whether it was paused, and reloads Tint's context. Manually queued
songs may be reset. Session loss stops the UI clock and retries with backoff (a saved login that
Spotify refuses isn't retried; the banner asks to sign in again);
**Reconnect now** and **Sign in again** provide recovery. Unavailable tracks show a
human-readable, dismissible error with **Next song**. Expired/revoked library tokens
lead back to library authorization; stale refreshes cannot reinstall signed-out
credentials.

Queue/Devices fetch only when opened, on track changes in Queue, or on **Refresh**.
Queue shows songs (episode/local entries without usable song metadata are skipped),
retaining duplicate entries. Restricted devices cannot receive transfers. Transfers
preserve the current play/pause state. The volume control applies to Tint; use macOS
Control Center to choose the Mac's audio output.

Use **Connect Queue and Devices** once to grant `user-read-playback-state`,
`user-read-currently-playing` and `user-modify-playback-state` with the existing
PKCE client. Restoring an existing library session never opens a new consent flow.
These are the documented scopes for [queue access](https://developer.spotify.com/documentation/web-api/reference/get-queue),
[devices](https://developer.spotify.com/documentation/web-api/reference/get-a-users-available-devices)
and [transfer](https://developer.spotify.com/documentation/web-api/reference/transfer-a-users-playback).

```sh
scripts/test-phase5.sh
scripts/test-artwork.sh
build/Tint.app/Contents/MacOS/Tint -FloeSelfTest YES -FloeSelfTestPhase5 YES
```

Offline checks use synthetic tokens, devices and metadata: configuration and paused
reload, 401 refresh/repeated rejection, Retry-After, transfer JSON, mixed queue
entries, access gating, restricted devices, cancellation/stale responses and
Ukrainian plural forms. The live check exercises a connection-loss event, applies
160 kbps with normalization, restores the original playback preferences and
verifies resume/position/pause and real audio flow. It leaves playback paused.
On the same Mac, its paused sample was ~133 MiB physical footprint; CPU settled to 0%.
The queue/device live checks run only after permission is granted.

Song selection updates the title, row highlight and loading indicator from the
clicked row immediately. Cover/lyrics loading starts at selection time; the full
cover can appear before its blurred backdrop is ready. The playback clock stays
stopped until the engine confirms playback. The core prepares a known selected
track while Spirc resolves its context, silences old audio on manual switches,
and preserves buffered audio for automatic gapless transitions.

Previous and Next wait for actual engine events before showing loading or stopping
the clock. A seek-only or ignored command therefore cannot leave a permanent
spinner or close audio output. Manual skips flush the old audio at the confirmed
track change, including ready preloads which omit a loading event. At the first
song, Previous restarts at zero and preserves play/pause. If history is temporarily
unknown and the engine stops at that boundary, Tint reloads the same song once;
an intervening Connect takeover cancels that recovery.

The audio engine runs only while there is something to play: it stops 2 s after
playback does, and a Play or a load that the engine never answers (no session, or
nothing to take over) gives it back after 10 s or 30 s instead of leaving it
rendering silence, which also kept the Mac from idle sleep. Play without a session
does nothing.

Liking or unliking a song while Liked Songs is open updates the list where it
stands (the row leaves, new songs join at the top) instead of loading it again from
the first page. Liked-state checks for rows run one request at a time, newest rows
first, and drop rows flung past long ago.

```sh
scripts/test-transport.sh
build/Tint.app/Contents/MacOS/Tint -FloeSelfTest YES -FloeSelfTestTransport YES
```

The offline suite exercises the production playback model using synthetic events,
including rapid Previous, paused boundaries, stale history, duplicate song URIs
and takeover-safe recovery. The opt-in live check uses the first two songs of a
playable playlist, verifies audio after double Previous and a forward/back round
trip, then leaves playback paused. It does not edit the library or capture lyrics.

```sh
build/Tint.app/Contents/MacOS/Tint -FloeSelfTest YES -FloeSelfTestSwitching YES
```

This opt-in live check plays four liked songs, checks rapid selections and monitors
30 seconds of audio flow and underruns, leaving playback paused. On 2026-10-08,
the pre-tuning baseline started the first song in 1,106 ms and subsequent songs in
740/739/839 ms. After tuning, these measured 1,391 ms and 628/622/520 ms respectively
(100 ms polling resolution, four samples per run). Later switches averaged 24% less
time; the first song was slower, so these network-dependent samples are not a
latency guarantee. Selection state updated in 0.1–10 ms in the tuned run. Rapid
selection and the 30-second audio checks passed with no new underruns, including
additional manual song changes during the monitoring period. Steady playback RSS
was ~115 MiB before those extra interactions; footprint after browsing/switching
was ~221 MiB. Earlier rapid stress tests logged temporary Connect state-update 429s.

The pinned librespot player waits for its **during-playback** read-ahead window
before starting audio. Tint reduces this window from five seconds to one, which
fits inside the initial 64 KiB compressed-data request at 320 kbps. Adaptive
prefetch, decoder block size and network timeouts retain upstream defaults. This
also reduces the explicit read-ahead during playback; congested networks have not
been benchmarked. For a diagnostic comparison with upstream buffering, launch with
`FLOE_AUDIO_READ_AHEAD_MS=5000` (valid range 1000–5000; normal launches use 1000).

Artwork sizes now share one in-flight HTTP download per URL; decoded variants
remain in the existing bounded cache, and raw bytes are not kept after processing.
The playing song's 640 px covers (1.6 MB each) have a small cache of their own, four
at most, so a long listening session no longer fills the 48 MB browsing cache with
them; and once no Tint window has been visible for 30 s the browsing covers are let
go (views on screen keep theirs, the rest decode again from disk when scrolled to).
Control Center retains a pending artwork task across metadata updates and shows
the 720 px cover Now Playing already decoded. Covers decode in parallel, off the
cache's actor. Synthetic tests verify concurrent sizes, memory hits, failed-request
recovery and cancelled callers. Seventeen Rust tests cover configuration, analysis,
transport events, stereo copying and switch/gapless buffering; offline API checks
and all 12 synthetic lyric regressions pass.

`scripts/benchmark-core.sh` times the non-visual hot spots offline: the Rust audio
path (render callback and sink), decoding a page of covers, the per-song cover work
(backdrop blur and palette) and core-event decoding. On the same M3 (2026-10-09),
before → after the round-3 refactor: push+render of 512 frames 1270 → 254 ns, a
4096-sample sink write 6.0 → 1.5 µs with no allocation per packet, 32 covers
21–50 → 7–11 ms, the cover work 14–16 → 1–3 ms per song (one blur context instead
of one per song). The audio graph is built on the first play rather than at launch
(~50 ms of main thread).

## Layout

```
core/                 Rust staticlib: librespot session + Spirc + player, C ABI (src/lib.rs);
                      vendor/ is librespot's player crate with Tint's one change
Sources/CFloeCore/    C header + modulemap for the Rust library
Sources/Floe/         SwiftUI app
  App/                app entry, self-test, snapshot hook
  Core/               Swift wrapper over the C ABI, event decoding
  Playback/           PlayerModel, AVAudioEngine output, Now Playing + media keys
  API/                Web API client and models
  Auth/               OAuth PKCE (loopback redirect), token provider, credential store
  Library/            library state (playlists, pins, liked songs), navigation
  Images/             artwork cache, cover palette and pre-blurred backdrop
  Lyrics/             LRCLIB service, memory cache, LRC parser and view state
  Visualization/      vDSP FFT, bounded PCM sampling, visual preferences, Metal shader
  Settings/           persisted playback/appearance preferences and native settings window
  Updates/            the release feed, the signed install and the daily check
  Views/              UI
Support/Localizations/ English/Ukrainian interface strings and plural rules
Support/Info.plist    bundle metadata
scripts/              build-app.sh, package-app.sh, install-app.sh, release.sh, make-icon.swift, test-*.sh
.github/workflows/    CI: build and offline tests
```

## How it works

- **Spotify Soloist playback backend (default since 0.4.0).** `SoloistBackend` spawns
  the user-installed `soloist` binary with `--ws 127.0.0.1:0` and its own private data
  and cache directories, discovers `ws.addr`/`ws.port`, and speaks Soloist's JSON
  WebSocket protocol (`SoloistProtocol`) translated directly into `CoreEvent`s.
  `SoloistAudioTap` uses macOS's Core Audio Process Tap (`CATapDescription` +
  `AudioHardwareCreateProcessTap`) to tap Soloist's child PID and feed stereo float32
  PCM into `floe_push_analysis` only while visual effects are active. The tap delivers at
  the rate of the device Soloist plays to (48 kHz on a MacBook's speakers and on AirPods)
  and the analysis is tuned to 44.1 kHz, so the tap says its rate (`AnalysisInput`) and
  the analysis queue brings the sound to 44.1 kHz first (`AnalysisResampler`, a
  windowed-sinc filter, 19 µs a 30 Hz tick beside the analysis's 15). Before 0.4.9 the
  48 kHz samples were read as 44.1 kHz: every pitch 8.1% low, a 440 Hz tone as 404 Hz.
  The Soloist API key
  is stored in `CredentialStore` (`soloist-api-key`, 0600). `librespot` remains available
  as an opt-in legacy engine in Onboarding and Settings → Playback.
- **Starting a list with Soloist.** Soloist's `play` takes one URI and its queue can only
  be added to, so it can't start a playlist at a chosen song or play a list of songs.
  Those requests go through the Web API instead (`PUT me/player/play` on Tint's own
  Connect device, `PlaybackStart` / `PlaybackStarter`): an album or playlist with an
  offset, anything else (Liked Songs, search results, a filtered or sorted list) as up to
  200 URIs around the chosen song. This needs the playback permission that Queue and
  Devices asks for; without it, or if Spotify refuses, Soloist plays the chosen song alone.
  0.4.0 added the following songs to the queue instead, where they stayed ahead of
  everything played later (search results cut into Liked Songs).
- **Audio path (librespot).** librespot decodes on its own thread into a custom `Sink`, which writes
  interleaved f32 PCM into a lock-free ring buffer. An `AVAudioSourceNode` pulls from it
  on the render thread (`floe_render`). Pause closes a gate so audio stops immediately
  rather than after the buffer drains; seek and load flush the buffer. Volume lives
  in Swift. A separate 32 KiB stereo tap copies rendered samples before mixer volume
  without allocating or waiting on the render thread. A utility queue reads the
  newest samples into a rolling 2048-frame Hann window, computes stereo FFT power
  using vDSP, and publishes 48 log-spaced bands, 96 waveform points and RMS. A full
  analysis ring drops visual samples without disrupting playback. Seek, track,
  pause and enable changes reset the analysis generation; PCM never goes to disk.
- **Audio cache.** A song that has downloaded completely (in practice, one played to
  the end) is kept, still encrypted as it arrived, in
  `~/Library/Caches/com.antonchurchyn.floe/Audio`. The cache holds 1 GiB, about a
  hundred songs at 320 kbps; past that librespot deletes the ones played longest ago.
  The next play reads the file from disk: no CDN lookup, no download, and seeking never
  waits for the network. Spotify is still asked for the track and its key, so this is
  not offline playback. Deleting the folder is safe.
- **Playing context.** Tint runs librespot's Spirc, so it is a Spotify Connect device
  ("Tint"): playlists, albums, artists and Liked Songs play as *contexts*, and Spotify's
  own logic handles queue, shuffle, repeat and autoplay, exactly as in the official apps.
  It can be controlled from the phone, and Play takes over from another device. Chosen
  over an own queue in Swift, which would re-implement all of that and still not be a
  Connect device.
- **Bridge.** A plain C ABI (`Sources/CFloeCore/floe_core.h`) of about twenty functions.
  Results come back as JSON events through one callback. UniFFI would add a code
  generator for no real gain at this size.
- **Login.** librespot's session must be authorised with *Spotify's own* client ID
  (`streaming` scope): Spotify rejects third-party client IDs there. Tint runs the PKCE
  flow in the browser with a one-shot listener on `127.0.0.1:5588/login`, gets
  reusable credentials back from librespot, and stores only those. The Web API uses
  the client ID of your own developer app (pasted in the app, else built in) with PKCE
  on `127.0.0.1:8898/callback`; its refresh token is stored too, with the client ID that
  issued it. No client secret is used or stored anywhere.
- **Credentials.** Both logins are files in `~/Library/Application Support/Floe/Credentials`
  (folder 0700, files 0600, written atomically, excluded from backups). Any process
  running as you can read them, as with Spotify's own desktop client; FileVault
  protects them at rest. The Keychain would be stricter, but without a developer
  Team ID macOS ties its items to each build's code hash, so it asked for your
  password after every rebuild. Builds before this kept both logins in the Keychain;
  Tint moves each one into its file on first read and deletes the old item, once.
  `scripts/test-credentials.sh` checks this offline, with a temporary folder and a
  fake Keychain.
- **Web API limits (Development Mode, 2026).** Tint uses only endpoints still open to
  Development Mode apps. Consequences: playlists you don't own show their header and
  Play but no track list; Spotify-made playlists 404 (Play still works); no artist top
  tracks (403), so an artist's **Popular** list is what search ranks first for
  `artist:"<name>"`: close to Spotify's top songs, not the same list, five at first and
  up to fifty through Show more; search and artist albums return at most 10 per request
  (a song search asked for ten answers with about five, and its `next` and `total`
  say there are no more when there are); `market=from_token`
  needs a scope Tint doesn't request (and isn't needed with a user token).
  PLAN.md's fallback of Web API tokens from the librespot session no longer works
  (tested 2026-10-08): keymaster answers 403, and api.spotify.com throttles login5
  tokens (429, `Retry-After` up to 86400 s). Tint doesn't send them.
- **librespot version.** Pinned to a commit on `dev` (see `core/Cargo.toml`): the 0.8.0
  release doesn't build from crates.io (librespot-org/librespot#1760). Bump it on purpose.
  The player crate alone is built from `core/vendor/librespot-playback`, that same commit
  with one change: the audio key is requested together with the file, not after it has
  opened, so a song that isn't preloaded starts one round trip sooner
  (`core/vendor/README.md`). Its effect on start time is not measured yet;
  `-FloeSelfTestSwitching YES` prints the start times to compare.
- **0.3.0 performance pass (2026-11-25, Apple M3, offline suites).**
  - Live background Metal shaders (`scripts/test-background.sh`): hoisted Fluid blob
    orbits and Beams head directions to CPU uniforms, switched color/blending paths to
    `half` + `exp2`, added early-outs for beam cores/motes and off-region lens flares,
    and switched the main render pass to `loadAction = .dontCare`. Fluid GPU fell from
    0.53 ms → 0.40 ms (−25% at 1500×950); Beams GPU fell from 0.68 ms → 0.59 ms (−13% at
    1500×950) and 3.25 ms → 2.79 ms (−14% at full Retina 3456×2234).
  - Lyrics (`scripts/benchmark-lyrics.sh`): switched `LyricRow` to opaque white + layer
    `.opacity` (adjusting `ListLayout.glides` start offset to 1 frame) and added
    `ListMotion` hover dwell/scroll suppression; per-layout time fell from 3.09 ms →
    1.82 ms (−41%).
  - Surface transitions (`NowPlaying → Library`): layered `NowPlayingView` over the
    fixed-size Library + MiniPlayer stack, kept `MiniPlayerView` mounted, and replaced
    8-piece `PanelEdge.fill(LinearGradient)` with a Core Animation `strokeBorder` + 1 pt
    GPU sheen; main-thread CPU per transition layout fell from 2.23–3.11 ms → 0.78 ms
    (~3.5× faster), peak layout from 16–37 ms → 5.5–7.3 ms.
  - Idle gating & memory bounds: propagated `windowVisible` (`WindowPresence`) to pause
    `ProgressBar`, `CrawlingCover`, `LoopingSymbol` and `SyncedLyricsView` when occluded;
    stopped 30 Hz main-thread analysis dispatches when only the live background runs;
    skipped downsampling for cancelled fast-scroll artwork tasks; capped `LibraryModel.liked`
    (4,000) and `Navigator.stack` (64); aborted timed-out `spirc_task` on teardown.
  - In front and visible, from AppKit: `WindowPresence` reads both from `NSApp` on every
    notification that could change them. "In front" used to be SwiftUI's `scenePhase`, which
    stayed inactive after a few quick switches between apps and left the tap, the visualizer
    and the live background off until a restart. `scripts/test-presence.sh` holds it to
    AppKit's answer through 2000 quick switches and through notifications that never came.

### Command Line Tools quirks

- In the current SDK, `@State` is a macro whose compiler plugin ships only with Xcode.
  Use `@ViewState` instead (an alias for the same property wrapper, in
  `Sources/Floe/Support/ViewState.swift`). `#Preview`, `@Entry` and `@Animatable`
  are unavailable for the same reason.
- `core/.cargo/config.toml` makes cargo fetch git dependencies with the git CLI, so
  a global `https://github.com/` → SSH rewrite works.
