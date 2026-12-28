//! Nobody's plan: presses, drags, keys, words, news and a window that is pulled about, in any order and from any scene.
//!
//! The other tests know what they look for. This one finds what nobody thought of: a window that stops, that can't be
//! left, that goes on drawing with nothing to show, or that looks another way for having been through much. A walk is
//! told by its number, so one that fails can be gone through again: `TINT_ASTRAY=17..18 cargo test astray`.

use super::hands::{Dice, Hands, note, through};
use super::*;
use tint_ui::app::Keyboard;
use tint_ui::backdrop::Backdrop;
use tint_ui::model::{Account, AlbumRef, ArtistRef, Line, Lyrics, Stage, Track};
use tint_ui::player::{Clock, Disconnect, Notice};
use tint_ui::settings::{CoverShape, Language, Playhead, Shape, Size, Style};
use tint_ui::youtube;

thread_local! {
    /// The window's state, handed to a window that opens now.
    static HANDED: Cell<Option<Tint>> = const { Cell::new(None) };
}

/// The study's window, counting its view builds, with the state it is given.
fn window_of(app: Tint, size: (f32, f32), scale: f32) -> Runtime<Tint> {
    fn view(app: &Tint, cx: &mut Cx<Tint>) -> El {
        built();
        app::view(app, cx)
    }
    HANDED.set(Some(app));
    let init = || HANDED.take().expect("a state for the window");
    let window = app::window_with(view, "test", init, crate::SCENES);
    let mut runtime = window.headless_runtime(size, Env { system_dark: true, scale });
    runtime.set_strict_keys(true);
    runtime
}

/// Somebody at the study's window, in any of its scenes.
fn somebody(seed: u64) -> Hands {
    let mut dice = Dice::new(seed);
    let (size, scale) = Hands::window(&mut dice);
    let (name, scene) = dice.of(crate::SCENES);
    note(format!("{name}, {size:?} at {scale}"));
    let mut app = crate::dressed();
    Hands::settle_in(&mut app, &mut dice);
    let mut hands = Hands::at(window_of(app, size, scale), dice, size, |_| {});
    hands.runtime.update(move |app, _| scene(app));
    hands.frames(1);
    hands
}

/// Something is chosen, as in Settings: whatever is behind and around the song.
fn choose(hands: &mut Hands) {
    let dice = &mut hands.dice;
    let (kind, cover, playhead) = (dice.of(&Backdrop::ALL), dice.of(CoverShape::ALL), dice.of(Playhead::ALL));
    let (style, shape, size) = (dice.of(Style::ALL), dice.of(Shape::ALL), dice.of(Size::ALL));
    let (language, at) = (dice.of(&[Language::English, Language::Ukrainian]), dice.below(8));
    note(format!("choose {}", ["background", "cover", "playhead", "visualizer", "size", "language", "split", "motion"][at]));
    hands.runtime.update(move |app, _| match at {
        0 => app.settings.background.now.kind = kind,
        1 => app.settings.cover = cover,
        2 => app.settings.playhead = playhead,
        3 => (app.settings.visualizer.shown, app.settings.visualizer.style, app.settings.visualizer.shape) = (true, style, shape),
        4 => app.settings.size = size,
        5 => app.settings.language = language,
        6 => app.settings.split_lyrics ^= true,
        _ => app.settings.reduce_motion ^= true,
    });
    hands.frames(1);
}

/// What comes by itself, whatever somebody is doing.
fn news(hands: &mut Hands) {
    let (at, other) = (hands.dice.below(NEWS.len()), hands.dice.next());
    let (name, news) = NEWS[at];
    note(format!("news: {name}"));
    arrives(&mut hands.runtime, move |state| news(state, other));
    hands.frames(1);
}

/// Nothing plays and nobody touches anything: it comes to rest, and stays there.
fn rests(hands: &mut Hands) {
    note("rest");
    hands.runtime.pointer_leave();
    arrives(&mut hands.runtime, |state| {
        let position_ms = state.player.position_ms(state.now);
        state.player.clock = Clock { position_ms, at: state.now, running: false };
        if state.player.transport.playback != Playback::Unavailable {
            state.player.transport.playback = Playback::Paused;
        }
        // What is on its way for ever in the study would come, or give up.
        state.updates.activity = Default::default();
        state.connect.loading = false;
        state.engine.installing = false;
        state.engine.stage = Stage::Ready;
        if state.library.account == Some(Account::Authorizing) || state.library.account == Some(Account::Restoring) {
            state.library.account = Some(Account::Connected);
        }
    });
    let mut quiet = 0;
    for _ in 0..2_400 {
        quiet = if hands.after(FRAME) { 0 } else { quiet + 1 };
        if quiet == 12 {
            break;
        }
    }
    let runtime = &mut hands.runtime;
    if quiet < 12 {
        let moving: Vec<String> = runtime.elements().into_iter().filter(|element| element.moving).map(|element| element.path).take(6).collect();
        panic!("never came to rest: {moving:?}, next wake {:?}, route {:?}", runtime.next_wake(), runtime.state.nav.current());
    }
    // The clocks that still tick are few, and slow. The caret of a field that has the keyboard blinks twice a second.
    if runtime.elements().iter().any(|element| element.caret.is_some()) {
        return;
    }
    let (mut wakes, mut passed, before) = (0, 0.0, builds());
    while let Some(wake) = runtime.next_wake().map(|wake| wake.as_secs_f64()).filter(|wake| passed + wake < 60.0) {
        passed += wake;
        wakes += 1;
        runtime.frame(wake.max(0.001));
        assert!(wakes < 40, "{wakes} wakes in {passed:.1} s at rest");
    }
    assert!(builds() - before < 40, "{} builds in a minute of rest", builds() - before);
}

/// A window that opens now, with all that is known here, looks the same as this one: nothing of what has been is left
/// in it.
fn looks_new(mut hands: Hands) {
    note("a new window");
    hands.frames(120);
    let old = seen(&hands.runtime);
    let (now, size, scale) = (hands.runtime.clock(), hands.size, hands.runtime.env().scale);
    let app = std::mem::replace(&mut hands.runtime.state, Tint::new(Fixture::default()));
    let mut fresh = window_of(app, size, scale);
    fresh.frame(now);
    for _ in 0..240 {
        fresh.frame(FRAME);
    }
    let new = seen(&fresh);
    let mut odd = Vec::new();
    for (path, is) in &old {
        match new.iter().find(|(other, _)| other == path) {
            None => odd.push(format!("{path} is only in the old one: {is:?}")),
            Some((_, other)) if !is.like(other) => odd.push(format!("{path}: {is:?}, and in a new window {other:?}")),
            Some(_) => {}
        }
    }
    for (path, is) in new.iter().filter(|(path, _)| !old.iter().any(|(other, _)| other == path)) {
        odd.push(format!("{path} is only in the new one: {is:?}"));
    }
    assert!(odd.is_empty(), "{} differ: {:#?}", odd.len(), &odd[..odd.len().min(5)]);
}

/// How something is drawn, as far as anybody would see.
#[derive(Debug)]
struct Drawn {
    rect: [f32; 4],
    opacity: f32,
    text: Option<String>,
    colors: [Option<rune::Color>; 3],
}

impl Drawn {
    fn like(&self, other: &Drawn) -> bool {
        self.rect.iter().zip(&other.rect).all(|(a, b)| (a - b).abs() < 1.5) && (self.opacity - other.opacity).abs() < 0.05 && self.text == other.text
            && self.colors.iter().zip(&other.colors).all(|(a, b)| format!("{a:?}") == format!("{b:?}"))
    }
}

/// Everything in sight, by its path. What a list was scrolled to is the window's own to remember, so nothing in one counts.
fn seen(runtime: &Runtime<Tint>) -> Vec<(String, Drawn)> {
    let there = runtime.elements().into_iter().filter(|element| {
        element.visible[2] > 1.0 && element.visible[3] > 1.0 && element.opacity > 0.05 && element.scrolled == [0.0; 2] && !element.virtual_extent
            && !element.path.contains("/lyrics-words/")
    });
    there.map(|element| {
        let colors = [element.effective_fill, element.border_color, element.text_color];
        (element.path, Drawn { rect: element.rect, opacity: element.opacity, text: element.text, colors })
    }).collect()
}

/// A song with whatever a service might say of it.
fn odd(other: u64) -> Track {
    let long = "Supercalifragilisticexpialidocious ".repeat(9);
    let names = ["", " ", "👩‍👩‍👧‍👦", "مرحبا بالعالم، أغنية طويلة جدا", "Щ".repeat(120).as_str(), long.as_str(), "a\nb\tc", "🇺🇦".repeat(40).as_str()].map(str::to_owned);
    let name = |shift: u64| names[((other >> shift) % names.len() as u64) as usize].clone();
    let artist = |shift| ArtistRef { name: name(shift), uri: (other >> shift & 1 == 0).then(|| format!("spotify:artist:{}", other % 7)) };
    Track {
        uri: format!("spotify:track:odd-{}", other % 5),
        name: name(0),
        artists: (0..other % 12).map(|at| artist(at * 3 + 4)).collect(),
        album: (other & 64 == 0).then(|| AlbumRef { name: name(9), uri: None }),
        duration_ms: [0.0, 1.0, 240_000.0, 86_400_000.0, f64::NAN, -5.0][(other >> 12) as usize % 6],
        explicit: other & 128 == 0,
        art: None,
        playable: other & 256 == 0,
    }
}

type News = (&'static str, fn(&mut State, u64));

const NEWS: &[News] = &[
    ("another song", |state, other| {
        state.player.generation += 1;
        state.player.track = Some(crate::fixture::track(other as usize % 12));
        state.player.clock = Clock { position_ms: 0.0, at: state.now, running: true };
        state.player.transport.playback = Playback::Playing;
    }),
    ("an odd song", |state, other| {
        state.player.generation += 1;
        state.player.track = Some(odd(other));
        state.player.clock = Clock { position_ms: (other % 300_000) as f64, at: state.now, running: other & 1 == 0 };
        state.player.transport.playback = if other & 1 == 0 { Playback::Playing } else { Playback::Paused };
    }),
    ("no song", |state, _| state.player.clear()),
    ("playback", |state, other| {
        let playback = [Playback::Unavailable, Playback::Paused, Playback::Loading, Playback::Playing][other as usize % 4];
        state.player.transport.playback = playback;
        state.player.clock.running = playback == Playback::Playing;
    }),
    ("a notice", |state, other| {
        state.player.notice = match other % 6 {
            0 => Some(Notice::Disconnected { reason: Disconnect::Lost }),
            1 => Some(Notice::Disconnected { reason: Disconnect::Expired }),
            2 => Some(Notice::Disconnected { reason: Disconnect::Pairing { device: "Tint on a computer with a very long name indeed".into() } }),
            3 => Some(Notice::Error("This song can't be played here. ".repeat(12))),
            4 => Some(Notice::Message("Spotify asks to wait a while.".into())),
            _ => None,
        }
    }),
    ("words", |state, other| {
        state.player.lyrics = match other % 7 {
            0 => Lyrics::None,
            1 => Lyrics::Loading,
            2 => Lyrics::Missing,
            3 => Lyrics::Failed("No answer.".into()),
            4 => Lyrics::Instrumental,
            5 => Lyrics::Plain((0..other % 300).map(|line| format!("line {line} {}", "word ".repeat(line as usize % 40))).collect()),
            _ => Lyrics::Synced((0..other % 200).map(|line| Line { at_ms: line as f64 * 900.0, text: if line % 5 == 0 { String::new() } else { "la ".repeat(line as usize % 50) } }).collect()),
        }
    }),
    ("Home", |state, other| match other % 4 {
        0 => state.library.home = Loadable::Loading,
        1 => state.library.home = Loadable::Failed("Spotify didn't answer.".into()),
        2 => state.library.home = Loadable::Idle,
        _ => state.library.home = Loadable::Ready(Default::default()),
    }),
    ("the playlists", |state, other| match other % 4 {
        0 => state.library.playlists = Loadable::Loading,
        1 => state.library.playlists = Loadable::Failed("Spotify didn't answer.".into()),
        2 => state.library.playlists = Loadable::Ready(Vec::new()),
        _ => state.library.albums = Loadable::Ready(Vec::new()),
    }),
    ("the pages are gone", |state, _| state.library.collections.clear()),
    ("a page that failed", |state, other| {
        let uris: Vec<String> = state.library.collections.keys().cloned().collect();
        for uri in uris {
            state.library.collections.insert(uri, if other & 1 == 0 { Loadable::Loading } else { Loadable::Failed("Not now.".into()) });
        }
    }),
    ("the devices", |state, other| {
        state.connect.remote = other & 1 == 0;
        state.connect.loading = other & 2 == 0;
        state.connect.error = (other & 12 == 0).then(|| "Spotify didn't answer.".into());
        state.connect.transferring = (other & 48 == 0).then(|| "phone".into());
        if other & 64 == 0 {
            state.connect.devices.clear();
            state.connect.queue.clear();
        }
        state.connect.available = other & 3_840 != 0;
    }),
    ("the account", |state, other| {
        state.library.account = match other % 5 {
            0 => Some(Account::SignedOut(None)),
            1 => Some(Account::SignedOut(Some("Spotify refused the sign-in.".into()))),
            2 => Some(Account::Restoring),
            3 => None,
            _ => Some(Account::Connected),
        }
    }),
    ("the player here", |state, other| {
        state.engine.stage = match other % 9 {
            0 => Stage::Unsupported,
            1 => Stage::Off,
            2 => Stage::Starting,
            3 => Stage::NoEngine,
            4 => Stage::NoKey,
            5 => Stage::Pairing("Tint on a computer with a very long name indeed".into()),
            6 => Stage::Ready,
            7 => Stage::Failed("It stopped. ".repeat(10)),
            _ => Stage::Expired,
        }
    }),
    ("the site", |state, other| {
        let site = &mut state.youtube;
        site.stage = [youtube::Stage::Unopened, youtube::Stage::Clearing, youtube::Stage::NoWebView, youtube::Stage::Loading, youtube::Stage::Ready, youtube::Stage::Failed][other as usize % 6];
        site.advert = other & 64 == 0;
        site.site_bar = other & 128 == 0;
        site.strange = other & 256 == 0;
        site.bare = other & 512 == 0;
        site.signed_in = [None, Some(false), Some(true)][(other >> 10) as usize % 3];
        site.host = [None, Some("music.youtube.com"), Some("accounts.google.com"), Some("consent.youtube.com")][(other >> 12) as usize % 4].map(str::to_owned);
    }),
    ("a song on the site", |state, other| {
        state.player.generation += 1;
        state.player.service = Service::YouTubeMusic;
        state.player.track = Some(Track { uri: "ytmusic:track:one".into(), album: None, ..crate::fixture::track(other as usize % 12) });
        state.player.transport.playback = Playback::Playing;
        state.player.clock = Clock { position_ms: 0.0, at: state.now, running: true };
        state.player.liked = [None, Some(true), Some(false)][other as usize % 3];
    }),
    ("a newer Tint", |state, _| crate::fixture::release(&mut state.updates)),
    ("the hour and the keyboard", |state, other| {
        state.hour = (other % 24) as u8;
        state.keyboard = [Keyboard::Dark, Keyboard::Unknown, Keyboard::Missing, Keyboard::UnknownToOpenRgb, Keyboard::Windows, Keyboard::OpenRgb][(other >> 8) as usize % 6];
    }),
];

/// One walk of `steps`, from its first window to the comparison with a new one.
fn walk(seed: u64, steps: usize) {
    let mut hands = somebody(seed);
    for _ in 0..steps {
        match hands.dice.below(10) {
            0 if hands.dice.one_in(3) => choose(&mut hands),
            0 => news(&mut hands),
            _ => hands.step(),
        }
        hands.look();
    }
    rests(&mut hands);
    hands.goes_home();
    rests(&mut hands);
    looks_new(hands);
}

#[test]
fn nothing_that_is_done_to_the_window_breaks_it() {
    through(0..12, 40, walk);
}
