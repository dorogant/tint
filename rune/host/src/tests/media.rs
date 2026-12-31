//! The keyboard's media keys, over a player that plays nothing and a panel that
//! writes down what it is told.

use super::here::{CONNECTED, Deck, chosen, finds, open_gate};
use super::stats::poll;
use super::*;
use crate::account::Live;
use crate::media::Key;
use crate::media::tests::Paper;
use std::path::Path;
use tint_player::{CoreEvent, TrackInfo};
use tint_ui::app::Backend;

#[test]
fn the_keys_steer_the_song_here_and_signing_out_takes_it_off_the_panel() {
    let deck = Arc::new(Deck::default());
    let mut host = Host::open(|_| None, chosen(), finds(&deck, Some("a-key"), Vault::default(), open_gate()), Vault::default());
    host.until("the engine is started", |_| !deck.told().is_empty());
    deck.says(CONNECTED);
    host.until("the bar is the engine's", |host| host.session.plays_here());
    let Host { spotify: _spotify, session, mut state, .. } = host;
    let paper = Paper::default();
    let mut live = Live::on(Arc::new(paper.clone()), session, Vault::default(), waker().0);
    live.poll(&mut state);
    assert_eq!(paper.told(), Vec::<String>::new(), "no song, no panel");

    deck.plays("Voyager");
    poll(&mut live, &mut state, "it plays here", |state| state.player.transport.playback == Playback::Playing);
    let told = paper.told();
    assert!(told[0].starts_with("Voyager by "), "{told:?}");
    // From its start, give or take what a busy computer takes to get here.
    let from = told.last().and_then(|line| line.strip_prefix("plays at ")).and_then(|at| at.parse::<f64>().ok());
    assert!(from.is_some_and(|ms| ms < 1000.0), "{told:?}");

    deck.told();
    // The cover goes back for Previous here too.
    for (key, back) in [(Key::Pause, false), (Key::Next, false), (Key::Previous, true), (Key::Seek(61_000.0), true), (Key::Next, false)] {
        paper.press(key);
        live.poll(&mut state);
        assert_eq!(state.goes_back(), back, "after {key:?}");
    }
    let told = deck.told();
    assert!(told.starts_with(&["pause".into()]), "{told:?}");
    assert!(told.contains(&"next".into()) && told.contains(&"previous".into()) && told.contains(&"seek 61000".into()), "{told:?}");

    // Asleep, the system's playhead went on without the song.
    paper.told();
    live.send(&mut state, Intent::Sleep(true));
    live.send(&mut state, Intent::Sleep(false));
    live.poll(&mut state);
    assert_eq!(paper.told().len(), 1, "it isn't told again where the song is");

    live.send(&mut state, Intent::DisconnectAccount);
    live.poll(&mut state);
    assert_eq!(paper.told(), ["nothing"]);
}

/// The stand-ins hold it back until they are told to let it go.
const COVER: &str = "https://covers.test/slow";

/// A window that has just been hidden, with Voyager and its cover starting on this computer. The
/// window's covers come from `pictures` and are kept in `folder`, as the app keeps them.
fn hidden(pictures: &Pictures, folder: &Path, paper: &Paper) -> (Spotify, Live, State) {
    let deck = Arc::new(Deck::default());
    let finder = finds(&deck, Some("a-key"), Vault::default(), open_gate());
    let covers = DiskCache::new(pictures.clone(), folder);
    let spotify = Spotify::start(Arc::new(|_: &Request| None));
    let mut host = Host::covered(covers, spotify, SCOPE, chosen(), finder, Vault::default());
    host.until("the engine is started", |_| !deck.told().is_empty());
    deck.says(CONNECTED);
    host.until("the bar is the engine's", |host| host.session.plays_here());
    let Host { spotify, session, mut state, .. } = host;
    let mut live = Live::on(Arc::new(paper.clone()), session, Vault::default(), waker().0);
    state.visible = false;
    live.poll(&mut state);
    deck.says(CoreEvent::Track(TrackInfo {
        uri: song_uri("Voyager"),
        name: "Voyager".into(),
        artists: Vec::new(),
        album: None,
        duration_ms: 200_000.0,
        explicit: false,
        cover_url: Some(COVER.into()),
    }));
    deck.says(CoreEvent::Playing { position_ms: 0.0 });
    poll(&mut live, &mut state, "it plays here", |state| state.player.transport.playback == Playback::Playing);
    (spotify, live, state)
}

/// The window reads the colours of every song's cover, hidden or not, and the panel wants the same file.
#[test]
fn the_panels_cover_is_the_one_the_window_downloads_or_has_kept() {
    let folder = std::env::temp_dir().join(format!("tint-rune-panel-cover-{}", std::process::id()));
    let mut downloads = Vec::new();
    for kept in [false, true] {
        let _ = std::fs::remove_dir_all(&folder);
        let (pictures, paper) = (Pictures::default(), Paper::default());
        if kept {
            let before = Pictures::default();
            before.hold.open();
            DiskCache::new(before, &folder).fetch(COVER).unwrap();
        }
        let (_spotify, mut live, mut state) = hidden(&pictures, &folder, &paper);
        // Time for a second download to begin as well.
        std::thread::sleep(Duration::from_millis(200));
        let mut told = paper.told();
        if !kept {
            // Its name and its place don't wait for the picture, which is still held back.
            assert!(told[0].starts_with("Voyager by ") && told[1].starts_with("plays at "), "{told:?}");
        }
        pictures.hold.open();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !told.iter().any(|line| line.starts_with("the picture")) {
            assert!(Instant::now() < deadline, "the panel never had its cover: {told:?}");
            std::thread::sleep(Duration::from_millis(5));
            live.poll(&mut state);
            told.append(&mut paper.told());
        }
        poll(&mut live, &mut state, "its colours", |state| state.art.palette(&ArtId::from(COVER)).is_some());
        downloads.push(pictures.asked().iter().filter(|address| *address == COVER).count());
    }
    let _ = std::fs::remove_dir_all(&folder);
    assert_eq!(downloads, [1, 0], "downloads of a new cover, and of one on the disk");
}
