//! A list that Spotify wouldn't start. Its song then plays by itself, and what Spotify has come after such a song is its
//! own recommendations. To the listener that is a shuffle that can't be switched off.

mod common;

use common::Command::{Next, Pause, Seek};
use common::{Scene, connected, playing, track};
use std::time::Duration;
use tint_player::{CoreEvent, PlayRequest, RepeatMode};

const LIST: [&str; 5] = ["one", "two", "three", "four", "five"];

fn uri(name: &str) -> String {
    format!("spotify:track:{name}")
}

/// `LIST` from `start`, as a page asks for it.
fn list(start: &str) -> PlayRequest {
    PlayRequest { tracks: Some(LIST.map(uri).to_vec()), start_uri: Some(uri(start)), ..PlayRequest::default() }
}

/// `request` was refused, and the song it was to start at plays by itself.
fn refused(request: PlayRequest) -> Scene {
    let mut scene = Scene::new();
    scene.deliver(connected());
    // Another song was on until then, and Soloist may say so once more.
    scene.deliver(CoreEvent::Track(track("before")));
    scene.deliver(playing(90_000.0));
    let start = request.start_uri.clone().expect("a song to start at");
    scene.player.play(request, None, scene.now);
    scene.deliver(CoreEvent::Alone { uri: start.clone() });
    scene.deliver(CoreEvent::Track(track("before")));
    comes(&mut scene, start.strip_prefix("spotify:track:").unwrap());
    scene
}

/// Soloist says that `name` is on. Each of these songs is three minutes long.
fn comes(scene: &mut Scene, name: &str) {
    scene.deliver(CoreEvent::Track(track(name)));
    scene.deliver(playing(0.0));
}

fn queued(scene: &Scene) -> Vec<String> {
    scene.player.engine().queued.borrow().clone()
}

/// The song that is on runs to its end, with the app awake only when it asked to be.
fn runs_out(scene: &mut Scene) {
    let end = scene.now + Duration::from_secs(180);
    while let Some(due) = scene.player.next_deadline().filter(|due| *due < end) {
        assert!(due >= scene.now, "due in the past, for ever");
        scene.now = due;
        scene.player.tick(scene.now);
    }
    scene.now = end;
}

#[test]
fn the_rest_of_the_list_comes_after_a_song_that_was_started_alone() {
    let mut scene = refused(list("two"));
    // Soloist gives nothing back that is queued: it isn't before it has to be.
    let due = scene.player.next_deadline().expect("something to do before the song is over");
    assert!((Duration::from_secs(150)..Duration::from_secs(175)).contains(&(due - scene.now)), "in {:?}", due - scene.now);
    for (at, name) in ["three", "four", "five"].into_iter().enumerate() {
        runs_out(&mut scene);
        assert_eq!(queued(&scene).last(), Some(&uri(name)));
        assert_eq!(queued(&scene).len(), at + 1, "each of them once");
        comes(&mut scene, name);
    }
    // That was the last one.
    runs_out(&mut scene);
    assert_eq!(queued(&scene).len(), 3);
    assert!(scene.loads().len() == 1 && scene.commands().is_empty());
}

#[test]
fn an_album_or_a_playlist_goes_on_with_the_rows_of_its_page() {
    let request = PlayRequest { context_uri: Some("spotify:album:made-up".into()), ..list("one") };
    let mut scene = refused(request);
    runs_out(&mut scene);
    assert_eq!(queued(&scene), [uri("two")]);
    // Nobody knows what else is on it: the song stays alone.
    let bare = PlayRequest { tracks: None, context_uri: Some("spotify:album:made-up".into()), ..list("one") };
    assert_eq!(refused(bare).player.next_deadline(), None);
}

#[test]
fn a_list_that_spotify_started_is_spotifys_to_go_through() {
    let mut scene = refused(list("one"));
    scene.player.play(list("three"), None, scene.now);
    // The song before sounds until that one comes, and what is queued by then would come up in the middle of it.
    scene.deliver(playing(170_000.0));
    assert_eq!(scene.player.next_deadline(), None);
    comes(&mut scene, "three");
    assert_eq!(scene.player.next_deadline(), None);
    scene.player.next();
    assert!(queued(&scene).is_empty() && scene.commands() == [Next]);
    // Word of the older start may come after the newer one was asked for.
    scene.deliver(CoreEvent::Alone { uri: uri("one") });
    scene.deliver(playing(1000.0));
    assert_eq!(scene.player.next_deadline(), None);
}

/// Nothing is queued then, and a skip alone would go to a recommendation.
#[test]
fn next_and_previous_stay_in_the_list() {
    let mut scene = refused(list("two"));
    scene.advance(1000);
    scene.player.next();
    assert_eq!((queued(&scene), scene.commands()), (vec![uri("three")], vec![Next]));
    comes(&mut scene, "three");
    // Pressed again before Soloist has said that the first press was heard.
    scene.player.next();
    scene.player.next();
    assert_eq!((queued(&scene), scene.commands().len()), (["three", "four", "five"].map(uri).to_vec(), 3));
    comes(&mut scene, "four");
    comes(&mut scene, "five");
    // Back through the ones that were on, and from there to the ones above.
    for name in ["four", "three", "two", "one"] {
        scene.player.previous(scene.now);
        assert_eq!((queued(&scene).last(), scene.commands().last()), (Some(&uri(name)), Some(&Next)));
        comes(&mut scene, name);
    }
    scene.player.previous(scene.now);
    assert_eq!(scene.commands().last(), Some(&Seek(0)), "the first song of the list has none before it");
    // Onward again from there.
    runs_out(&mut scene);
    assert_eq!(queued(&scene).last(), Some(&uri("two")));
    // It is in the queue by now, and once is enough.
    let before = queued(&scene).len();
    scene.player.next();
    assert_eq!((queued(&scene).len(), scene.commands().last()), (before, Some(&Next)));
    // With the next one in the queue, the one before would come after it.
    comes(&mut scene, "two");
    runs_out(&mut scene);
    scene.player.seek(0.0, scene.now);
    scene.player.previous(scene.now);
    assert_eq!((queued(&scene).last(), scene.commands().last()), (Some(&uri("three")), Some(&Seek(0))));
}

#[test]
fn a_song_that_repeats_or_rests_brings_no_other() {
    let mut scene = refused(list("one"));
    scene.player.set_repeat(RepeatMode::Track);
    assert_eq!(scene.player.next_deadline(), None);
    scene.player.set_repeat(RepeatMode::Off);
    assert!(scene.player.next_deadline().is_some());
    scene.player.pause(scene.now);
    assert_eq!((scene.player.next_deadline(), scene.commands()), (None, vec![Pause]));
    // Moved close to its end the next one is due at once.
    scene.deliver(playing(0.0));
    scene.player.seek(178_000.0, scene.now);
    assert_eq!(scene.player.next_deadline(), Some(scene.now));
    scene.player.tick(scene.now);
    assert_eq!((queued(&scene), scene.player.next_deadline()), (vec![uri("two")], None));
}

#[test]
fn shuffled_each_of_the_others_comes_once_and_repeated_all_of_them_again() {
    let mut scene = refused(list("three"));
    scene.player.set_shuffle(true);
    let mut came = vec![uri("three")];
    for _ in 1..LIST.len() {
        runs_out(&mut scene);
        let next = queued(&scene).last().unwrap().clone();
        comes(&mut scene, next.strip_prefix("spotify:track:").unwrap());
        came.push(next);
    }
    let mut all = came.clone();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), LIST.len(), "{came:?}");
    runs_out(&mut scene);
    assert_eq!(queued(&scene).len(), LIST.len() - 1, "all of them have been");

    let mut scene = refused(list("five"));
    scene.player.set_repeat(RepeatMode::Context);
    runs_out(&mut scene);
    assert_eq!(queued(&scene), [uri("one")], "from the top again");
}

/// Where a song isn't offered Spotify plays it from another of its addresses, and names that.
#[test]
fn a_song_by_another_address_is_still_the_lists() {
    let mut scene = refused(list("one"));
    runs_out(&mut scene);
    comes(&mut scene, "two-elsewhere");
    runs_out(&mut scene);
    assert_eq!(queued(&scene), ["two", "three"].map(uri));

    let mut scene = Scene::new();
    scene.deliver(connected());
    scene.player.play(list("one"), None, scene.now);
    scene.deliver(CoreEvent::Alone { uri: uri("one") });
    comes(&mut scene, "one-elsewhere");
    runs_out(&mut scene);
    assert_eq!(queued(&scene), [uri("two")]);
}

/// A phone steers this computer as well, and starts something of its own on it.
#[test]
fn what_somebody_else_starts_is_the_end_of_it() {
    let mut scene = refused(list("one"));
    scene.advance(30_000);
    comes(&mut scene, "of-the-phones");
    assert_eq!(scene.player.next_deadline(), None);
    scene.player.next();
    assert_eq!((queued(&scene), scene.commands()), (Vec::<String>::new(), vec![Next]));

    // While another device plays there is nobody here to queue for.
    let mut scene = refused(list("one"));
    scene.deliver(CoreEvent::DeviceInactive);
    assert_eq!(scene.player.next_deadline(), None);
}
