//! An advertisement on YouTube Music plays to its end. What the player says of it on every page, what waits for as
//! long and what doesn't, and that nothing moves as it comes and goes.

use super::site::at_the_site;
use super::*;
use rune::KeyPlatform;
use tint_ui::model::ArtistRef;
use tint_ui::transport::{Command, Repeat, Transport};

const WHY: &str = "YouTube plays this one to its end. The music comes next.";
const NEXT: Intent = Intent::Transport(Command::Next);

/// The site's player on `page`, resting in the middle of a song.
fn on(page: Surface, size: (f32, f32)) -> Runtime<Tint> {
    let mut runtime = open(size, 1.0);
    runtime.set_key_platform(KeyPlatform::Mac);
    runtime.update(|app, _| {
        let player = &mut app.player;
        let track = player.track.as_mut().expect("a song");
        track.uri = "ytmusic:track:01234abc-_Z".into();
        track.artists = vec![ArtistRef { uri: None, name: "Singer".into() }];
        track.album = None;
        (player.service, player.context, player.liked) = (Service::YouTubeMusic, None, Some(false));
        player.transport = Transport { playback: Playback::Paused, shuffle: None, repeat: Repeat::Off };
        app.nav.show(page);
    });
    settle(&mut runtime);
    log(&mut runtime);
    runtime
}

/// What the host says as one begins and as it ends.
fn advert(runtime: &mut Runtime<Tint>, on: bool) {
    runtime.update(|app, _| app.youtube.advert = on);
    settle(runtime);
}

/// What was said over the bar since it was last asked, which is gone then.
fn said(runtime: &mut Runtime<Tint>) -> Option<String> {
    let said = runtime.state.saying().map(str::to_owned);
    runtime.frame(10.0);
    settle(runtime);
    assert_eq!(runtime.state.saying(), None, "it stays");
    said
}

fn press(runtime: &mut Runtime<Tint>, key: Key, mods: Mods) {
    runtime.key(KeyEvent { key, mods });
    runtime.frame(FRAME);
}

/// The page's own playhead.
fn playhead(page: Surface) -> &'static str {
    if page == Surface::NowPlaying { "progress-stage" } else { "progress" }
}

fn inside([x, y, w, h]: [f32; 4], [left, top, wide, tall]: [f32; 4]) -> bool {
    x >= left - 0.5 && y >= top - 0.5 && x + w <= left + wide + 0.5 && y + h <= top + tall + 0.5
}

#[test]
fn an_advertisement_says_that_it_is_one_and_nothing_moves_for_it() {
    for page in [Surface::Library, Surface::NowPlaying, Surface::Lyrics] {
        for size in [MIN_SIZE, SIZE] {
            let mut runtime = on(page, size);
            let on_stage = page == Surface::NowPlaying;
            let (mark, row, title) = if on_stage { ("stage-advert", "stage-song", "like") } else { ("bar-advert", "bar-song", "bar-title") };
            let stays = ["shuffle", "previous", "play", "next", "repeat", "like", "volume", row, playhead(page)];
            let places = |runtime: &Runtime<Tint>| stays.map(|key| rect(runtime, key));
            let before = places(&runtime);
            assert!(runtime.find(mark).is_none(), "{page:?}");
            // In none of the pictures on the way there and back either.
            let changes = |runtime: &mut Runtime<Tint>, on: bool| {
                runtime.update(|app, _| app.youtube.advert = on);
                for picture in 0..40 {
                    runtime.frame(FRAME);
                    assert_eq!(places(runtime), before, "{page:?} at {size:?}, picture {picture}");
                }
                settle(runtime);
            };
            changes(&mut runtime, true);
            let (word, name) = (rect(&runtime, mark), rect(&runtime, title));
            assert!(inside(word, before[7]), "{page:?} at {size:?}: {word:?} is out of {:?}", before[7]);
            // Beside the title in the bar, short of the heart, and under it on Now Playing.
            if on_stage {
                assert!(word[1] >= name[1] + name[3] - 8.0, "{word:?} {name:?}");
            } else {
                assert!(word[0] >= name[0] + name[2] && word[0] + word[2] <= before[5][0], "{word:?} {name:?} {:?}", before[5]);
            }
            assert_eq!(runtime.find("lyrics-advert").is_some(), page != Surface::Library, "{page:?}");
            changes(&mut runtime, false);
            assert!(runtime.find(mark).is_none() && runtime.find("lyrics-advert").is_none(), "{page:?}");
        }
    }
}

/// In large letters the smallest window has room for two of them beside the word, and "Br…" is no title.
#[test]
fn a_title_with_no_room_leaves_its_place_to_the_word() {
    let mut runtime = on(Surface::Library, MIN_SIZE);
    runtime.update(|app, _| app.settings.size = Size::Large);
    settle(&mut runtime);
    let (title, song) = (rect(&runtime, "bar-title"), rect(&runtime, "bar-song"));
    advert(&mut runtime, true);
    let word = rect(&runtime, "bar-advert");
    assert!(runtime.find("bar-title").is_none());
    assert!((word[0] - title[0]).abs() < 0.5 && inside(word, song), "{word:?} for {title:?} in {song:?}");
    advert(&mut runtime, false);
    assert_eq!(rect(&runtime, "bar-title"), title);
}

/// A listener took the button for broken: it did nothing, and said nothing.
#[test]
fn what_waits_for_its_end_sends_nothing_and_says_why() {
    for page in [Surface::Library, Surface::NowPlaying, Surface::Lyrics] {
        let mut runtime = on(page, SIZE);
        advert(&mut runtime, true);
        for button in ["next", "previous", "shuffle", "repeat", "like", playhead(page)] {
            tap(&mut runtime, button);
            assert_eq!(log(&mut runtime), [], "{button} on {page:?}");
            assert_eq!(said(&mut runtime).as_deref(), Some(WHY), "{button} on {page:?}");
            assert_eq!(runtime.state.nav.surface(), page, "{button} opened another page");
        }
        let with_alt = Mods { alt: true, ..Mods::CMD };
        for (key, mods) in [
            (Key::Right, Mods::NONE),
            (Key::Left, Mods::NONE),
            (Key::Right, Mods::CMD),
            (Key::Left, Mods::CMD),
            (Key::Command('s'), with_alt),
            (Key::Command('r'), with_alt),
        ] {
            press(&mut runtime, key.clone(), mods);
            assert_eq!(log(&mut runtime), [], "{key:?} on {page:?}");
            assert_eq!(said(&mut runtime).as_deref(), Some(WHY), "{key:?} on {page:?}");
        }
        // The sound is the listener's.
        for key in ["play", "mute"] {
            tap(&mut runtime, key);
        }
        press(&mut runtime, Key::Text(" ".into()), Mods::NONE);
        press(&mut runtime, Key::Up, Mods::CMD);
        let toggle = Intent::Transport(Command::TogglePlayPause);
        let sent = log(&mut runtime);
        assert!(matches!(&sent[..], [a, Intent::Volume(_), b, Intent::Volume(_)] if *a == toggle && *b == toggle), "{sent:?} on {page:?}");
        // Also with the keyboard on the playhead, which has no use for Space.
        runtime.update(|_, tx| tx.focus(playhead(page), true));
        runtime.frame(FRAME);
        press(&mut runtime, Key::Text(" ".into()), Mods::NONE);
        assert_eq!(log(&mut runtime), [toggle], "{page:?}");
        assert_eq!(runtime.state.saying(), None);
    }
}

#[test]
fn everything_answers_again_with_the_music() {
    let mut runtime = on(Surface::Library, SIZE);
    advert(&mut runtime, true);
    advert(&mut runtime, false);
    let uri = "ytmusic:track:01234abc-_Z".to_owned();
    for (button, sends) in [("like", Intent::SetLiked { uri, liked: true }), ("repeat", Intent::Transport(Command::CycleRepeat)), ("next", NEXT)] {
        tap(&mut runtime, button);
        assert_eq!(log(&mut runtime), [sends]);
        assert_eq!(runtime.state.saying(), None);
    }
}

/// The media keys come past the window, and whoever hands them on asks the same question.
#[test]
fn a_media_key_is_turned_down_in_the_same_words() {
    let mut runtime = on(Surface::Library, SIZE);
    let seek = Intent::Seek { generation: runtime.state.player.generation, position_ms: 0.0 };
    advert(&mut runtime, true);
    for waits in [NEXT, Intent::Transport(Command::Previous), seek.clone()] {
        assert!(!runtime.state.steered(&waits), "{waits:?}");
        assert_eq!(said(&mut runtime).as_deref(), Some(WHY), "{waits:?}");
    }
    for goes in [Command::TogglePlayPause, Command::Resume] {
        assert!(runtime.state.steered(&Intent::Transport(goes)), "{goes:?}");
    }
    assert_eq!(runtime.state.saying(), None);
    advert(&mut runtime, false);
    assert!(runtime.state.steered(&NEXT) && runtime.state.steered(&seek));
}

/// The site's last word stands after Spotify has taken the sound.
#[test]
fn a_song_of_spotifys_is_never_an_advertisement() {
    let mut runtime = open(SIZE, 1.0);
    advert(&mut runtime, true);
    assert!(!runtime.state.advert() && runtime.find("bar-advert").is_none());
    log(&mut runtime);
    tap(&mut runtime, "next");
    assert_eq!(log(&mut runtime), [NEXT]);
}

#[test]
fn what_is_dimmed_says_why_under_the_pointer_and_to_a_screen_reader() {
    for page in [Surface::Library, Surface::NowPlaying] {
        let mut runtime = on(page, SIZE);
        let hint = |runtime: &mut Runtime<Tint>, key: &str| {
            let [x, y, w, h] = rect(runtime, key);
            runtime.pointer_move(x + w / 2.0, y + h / 2.0);
            (0..60).for_each(|_| _ = runtime.frame(FRAME));
            runtime.core_mut().help_tooltip().map(|(words, _)| words.to_owned())
        };
        assert_eq!(hint(&mut runtime, "next").as_deref(), Some("Next song"));
        advert(&mut runtime, true);
        let mark = if page == Surface::NowPlaying { "stage-advert" } else { "bar-advert" };
        for key in [mark, "next", "previous", "shuffle", "repeat", "like", playhead(page)] {
            assert_eq!(hint(&mut runtime, key).as_deref(), Some(WHY), "{key} on {page:?}");
            let tree = runtime.accessibility_tree();
            let (_, node) = tree.nodes.iter().find(|(_, node)| node.author_id() == Some(key)).unwrap_or_else(|| panic!("{key} is hidden"));
            assert_eq!(node.description(), Some(WHY), "{key} on {page:?}");
            assert_eq!(node.is_disabled(), key != mark, "{key} on {page:?}");
            assert!(node.label().is_some_and(|name| !name.is_empty()), "{key} has no name");
        }
        assert_eq!(hint(&mut runtime, "play").as_deref(), Some("Play"));
        let ours = [mark, playhead(page), "next", "previous", "shuffle", "repeat", "like", "lyrics-advert"];
        let ours = |key: &str| ours.contains(&key);
        let issues: Vec<_> = runtime.a11y_audit().into_iter().filter(|issue| issue.key.as_deref().is_some_and(ours)).collect();
        assert!(issues.is_empty(), "{page:?}: {issues:#?}");
        advert(&mut runtime, false);
        assert_eq!(hint(&mut runtime, "next").as_deref(), Some("Next song"));
        let tree = runtime.accessibility_tree();
        assert!(!tree.nodes.iter().any(|(_, node)| node.description() == Some(WHY)));
    }
}

/// Dimmed as long as it lasts, the playhead goes on: its times say how long that still is.
#[test]
fn a_hand_on_the_playhead_lets_go_as_an_advertisement_begins() {
    let mut runtime = on(Surface::Library, SIZE);
    runtime.update(|app, tx| app.send(tx, Intent::Transport(Command::TogglePlayPause)));
    runtime.frame(FRAME);
    let [x, y, w, h] = rect(&runtime, "progress");
    runtime.pointer_down(x + w * 0.3, y + h / 2.0);
    runtime.pointer_move(x + w * 0.7, y + h / 2.0);
    runtime.frame(FRAME);
    let held = runtime.state.progress_times();
    log(&mut runtime);
    runtime.update(|app, _| app.youtube.advert = true);
    (0..2).for_each(|_| _ = runtime.frame(FRAME));
    let goes = runtime.state.progress_times();
    assert_ne!(goes, held, "it is still where the hand has it");
    (0..90).for_each(|_| _ = runtime.frame(FRAME));
    assert_ne!(runtime.state.progress_times(), goes, "it stands");
    // The hand goes on, and lifts later.
    runtime.pointer_move(x + w * 0.5, y + h / 2.0);
    runtime.frame(FRAME);
    runtime.pointer_up(x + w * 0.5, y + h / 2.0);
    (0..90).for_each(|_| _ = runtime.frame(FRAME));
    assert_eq!((log(&mut runtime), runtime.state.saying()), (vec![], None));
}

/// Those of the song that comes next may be known already. An advertisement's time has nothing to do with them.
#[test]
fn the_words_wait_for_their_song() {
    for page in [Surface::NowPlaying, Surface::Lyrics] {
        let mut runtime = on(page, SIZE);
        assert!(runtime.find("lyrics-list").is_some());
        advert(&mut runtime, true);
        assert!(runtime.find("lyrics-list").is_none() && runtime.find("stage-sung").is_none(), "{page:?}");
        advert(&mut runtime, false);
        let ([_, top, _, tall], [_, line, _, high]) = (rect(&runtime, "lyrics-window"), rect(&runtime, "stage-sung"));
        assert!(((top + tall / 2.0) - (line + high / 2.0)).abs() < 1.0, "{page:?}: the sung line isn't in the middle");
    }
}

/// With the controls away the cover's own words have it, and on Lyrics the page, which has nothing else.
#[test]
fn it_is_said_once_with_the_controls_away() {
    for page in [Surface::NowPlaying, Surface::Lyrics] {
        let mut runtime = on(page, SIZE);
        advert(&mut runtime, true);
        turn(&mut runtime, "tv-mode");
        settle(&mut runtime);
        let marks = ["bar-advert", "stage-advert", "lyrics-advert"].map(|key| runtime.find(key).is_some());
        assert_eq!(marks, [false, page == Surface::NowPlaying, page == Surface::Lyrics]);
        press(&mut runtime, Key::Right, Mods::NONE);
        assert_eq!((log(&mut runtime), said(&mut runtime).as_deref()), (vec![], Some(WHY)));
    }
}

/// The marks and the links of an advertisement are on the site's own bar, which nothing is to lie on.
#[test]
fn over_the_sites_page_it_is_said_clear_of_the_sites_bar() {
    for size in [MIN_SIZE, SIZE] {
        let mut runtime = at_the_site(size, false);
        runtime.update(|app, _| {
            app.player.track = Some(crate::fixture::track(0));
            app.player.service = Service::YouTubeMusic;
        });
        advert(&mut runtime, true);
        assert!(runtime.find("bar").is_none());
        press(&mut runtime, Key::Right, Mods::NONE);
        (0..30).for_each(|_| _ = runtime.frame(FRAME));
        let ([_, y, _, h], [_, top, _, tall]) = (rect(&runtime, "said"), rect(&runtime, "youtube-site"));
        assert!(y > top && y + h <= top + tall - 72.0, "{y} and {h} on a site of {top} and {tall}");
        assert_eq!((log(&mut runtime), said(&mut runtime).as_deref()), (vec![], Some(WHY)));
    }
}
