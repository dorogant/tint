//! What the listener's requests show at once, what waits for the engine, and
//! what each call reports as changed. `PlayerModel` has these rules without an
//! offline test of their own; the Mac checks them in its live self-test.

mod common;

use std::time::Duration;

use common::Command::{Pause, Play, Seek, Transfer};
use common::{Scene, connected, context, loading, navigation, paused, playing, position, stopped, track};
use tint_player::{Artist, Changes, CoreEvent, PlayRequest, PlayerError, RepeatMode, TrackInfo};

#[test]
fn pause_is_shown_at_once_and_the_engines_word_changes_nothing_more() {
    let mut scene = Scene::playing(&track("first"), 1000.0);
    scene.advance(500);
    let changes = scene.player.pause(scene.now);
    assert_eq!(changes, Changes::PLAYING | Changes::POSITION);
    assert_eq!(scene.commands(), [Pause]);
    assert!(!scene.is_playing());
    assert_eq!(scene.position_in(4000), 1500.0);

    scene.advance(40);
    assert_eq!(scene.deliver(paused(1500.0)), Changes::NONE, "What is already shown must not be drawn again");
    assert_eq!(scene.deliver(paused(1520.0)), Changes::POSITION, "The engine knows better where it stopped");
    assert_eq!(scene.position(), 1520.0);
}

#[test]
fn the_play_button_pauses_what_plays_or_loads_and_plays_what_is_paused() {
    let mut scene = Scene::playing(&track("first"), 1000.0);
    scene.player.toggle_play_pause(scene.now);
    assert_eq!(scene.commands(), [Pause]);
    assert!(!scene.is_playing());
    scene.player.toggle_play_pause(scene.now);
    assert_eq!(scene.commands(), [Pause, Play]);

    let mut scene = Scene::playing(&track("first"), 1000.0);
    scene.deliver(loading(0.0));
    assert!(scene.is_loading() && !scene.is_playing());
    scene.player.toggle_play_pause(scene.now);
    assert_eq!(scene.commands(), [Pause], "A song on its way is stopped, not asked for a second time");
}

#[test]
fn play_takes_playback_over_when_another_device_has_it() {
    let mut scene = Scene::playing(&track("first"), 1000.0);
    scene.deliver(CoreEvent::DeviceInactive);
    scene.deliver(paused(1000.0));
    scene.player.resume();
    assert_eq!(scene.commands(), [Transfer]);
    scene.player.resume();
    assert_eq!(scene.commands(), [Transfer, Play], "Tint took it over once; from then on it is a plain Play");

    // A fresh session has nothing loaded: Play picks up what the account was playing.
    let mut scene = Scene::connected();
    scene.player.resume();
    assert_eq!(scene.commands(), [Transfer]);
}

#[test]
fn transport_without_a_session_sends_nothing() {
    let mut scene = Scene::new();
    assert_eq!(scene.player.next(), Changes::NONE);
    assert_eq!(scene.player.previous(scene.now), Changes::NONE);
    assert_eq!(scene.player.toggle_play_pause(scene.now), Changes::NONE);
    assert!(scene.commands().is_empty());
}

#[test]
fn seek_is_shown_at_once_and_held_inside_the_song() {
    let mut scene = Scene::playing(&track("first"), 1000.0);
    assert_eq!(scene.player.seek(60_000.0, scene.now), Changes::POSITION);
    assert!(scene.is_playing());
    assert_eq!(scene.position_in(250), 60_250.0);
    scene.player.seek(-5.0, scene.now);
    assert_eq!(scene.position(), 0.0);
    scene.player.seek(999_999.0, scene.now);
    assert_eq!(scene.position(), 180_000.0);
    scene.player.seek(f64::NAN, scene.now);
    assert_eq!(scene.commands(), [Seek(60_000), Seek(0), Seek(180_000), Seek(0)]);

    // The engine's own word for where it landed moves the clock once more.
    scene.player.seek(30_000.0, scene.now);
    scene.advance(120);
    assert_eq!(scene.deliver(position(30_000.0)), Changes::POSITION);
    assert_eq!(scene.position(), 30_000.0);

    scene.deliver(paused(30_000.0));
    scene.player.seek(90_000.0, scene.now);
    assert!(!scene.is_playing(), "Seeking a paused song leaves it paused");
    assert_eq!(scene.position_in(5000), 90_000.0);
}

#[test]
fn the_position_runs_with_the_clock_and_stops_at_the_end_of_the_song() {
    let mut scene = Scene::playing(&track("first"), 179_000.0);
    assert_eq!(scene.position_in(400), 179_400.0);
    assert_eq!(scene.position_in(5000), 180_000.0);
    scene.advance(2000);
    assert_eq!(scene.player.position_ms(scene.now - Duration::from_millis(2500)), 178_500.0, "and back, before its anchor");
    assert_eq!(scene.player.state().anchor_ms, 179_000.0);
    assert_eq!(scene.player.state().anchor, scene.now - Duration::from_millis(2000));
}

#[test]
fn a_song_without_a_length_is_not_held_at_zero() {
    let unmeasured = TrackInfo { duration_ms: 0.0, ..track("first") };
    let mut scene = Scene::playing(&unmeasured, 1000.0);
    assert_eq!(scene.position_in(1000), 2000.0);
    scene.player.seek(5000.0, scene.now);
    assert_eq!(scene.commands(), [Seek(5000)]);
    assert_eq!(scene.position(), 5000.0);
}

#[test]
fn a_stop_keeps_the_place() {
    let first = track("first");
    let mut scene = Scene::playing(&first, 1000.0);
    scene.deliver(navigation(&first, false));
    scene.advance(500);
    let changes = scene.deliver(CoreEvent::Stopped { uri: None });
    assert_eq!(changes, Changes::PLAYING | Changes::POSITION | Changes::HISTORY);
    assert!(!scene.is_playing() && !scene.is_loading());
    assert_eq!(scene.position_in(900), 1500.0);
    assert_eq!(scene.player.state().has_previous_track(), None, "Whatever plays next has a history of its own");
}

#[test]
fn play_carries_shuffle_and_repeat_and_shows_the_chosen_row_until_the_engine_has_the_song() {
    let first = track("first");
    let row = TrackInfo {
        artists: vec![Artist { name: "Synthetic artist".into(), uri: Some("spotify:artist:synthetic".into()) }],
        cover_url: Some("https://example.invalid/cover".into()),
        ..track("row")
    };
    let mut scene = Scene::playing(&first, 1000.0);
    scene.player.set_shuffle(true);
    scene.player.set_repeat(RepeatMode::Track);

    let request = PlayRequest { start_uri: Some(row.uri.clone()), position_ms: Some(42_000), ..context("spotify:album:synthetic") };
    let changes = scene.player.play(request, Some(row.clone()), scene.now);
    assert_eq!(changes, Changes::CONTEXT | Changes::TRACK | Changes::LOADING | Changes::PLAYING | Changes::POSITION);
    let loads = scene.loads();
    assert!(loads[0].shuffle && loads[0].repeat_mode == 2, "The listener's settings ride on every request");
    let state = scene.player.state();
    assert_eq!(state.context_uri.as_deref(), Some("spotify:album:synthetic"));
    assert_eq!(state.display_track(), Some(&row));
    assert_eq!(state.track.as_ref(), Some(&first), "What the engine has loaded is still the old song");
    assert!(state.is_loading && !state.is_playing);
    assert_eq!(scene.position_in(700), 42_000.0);

    // Soloist's first word on a song can be sparse; the row knew more.
    let sparse = TrackInfo { artists: Vec::new(), album: Some(String::new()), duration_ms: 0.0, cover_url: None, ..row.clone() };
    assert_eq!(scene.deliver(CoreEvent::Track(sparse)), Changes::TRACK);
    let state = scene.player.state();
    assert_eq!(state.pending_track, None);
    assert_eq!(state.track.as_ref(), Some(&row), "A sparse update must keep the richer metadata");

    // And a fuller one replaces what it carries.
    let renamed = TrackInfo { name: "Synthetic row (Remastered)".into(), artists: Vec::new(), ..row.clone() };
    scene.deliver(CoreEvent::Track(renamed));
    let shown = scene.player.state().track.as_ref().unwrap();
    assert_eq!(shown.name, "Synthetic row (Remastered)");
    assert_eq!(shown.artists, row.artists);
}

/// Soloist says about once a second where the song is, and one such word may still be about the song before.
#[test]
fn a_chosen_row_stands_at_its_beginning_until_it_plays() {
    let mut scene = Scene::playing(&track("first"), 90_000.0);
    scene.player.play(context("spotify:album:synthetic"), Some(track("second")), scene.now);
    scene.deliver(position(91_000.0));
    assert_eq!((scene.position(), scene.is_loading()), (0.0, true));
    scene.deliver(CoreEvent::Track(track("second")));
    scene.deliver(playing(300.0));
    scene.deliver(position(1_200.0));
    assert_eq!(scene.position(), 1_200.0);
}

#[test]
fn a_chosen_row_gives_way_when_the_engine_starts_another_song() {
    let (first, other) = (track("first"), track("other"));
    let mut scene = Scene::playing(&first, 1000.0);
    scene.player.play(context("spotify:album:synthetic"), Some(track("row")), scene.now);
    scene.deliver(CoreEvent::Track(other.clone()));
    assert_eq!(scene.display_track().map(|shown| shown.uri.as_str()), Some("spotify:track:row"));
    assert_eq!(scene.deliver(playing(0.0)), Changes::TRACK | Changes::LOADING | Changes::PLAYING | Changes::POSITION);
    assert_eq!(scene.display_track(), Some(&other), "What plays is what shows");
}

#[test]
fn a_load_the_engine_refuses_is_an_error_and_changes_nothing_else() {
    let first = track("first");
    let mut scene = Scene::playing(&first, 1000.0);
    scene.player.engine().ready.set(false);
    let changes = scene.player.play(context("spotify:album:synthetic"), Some(track("row")), scene.now);
    assert_eq!(changes, Changes::ERROR);
    let state = scene.player.state();
    assert_eq!(state.last_error, Some(PlayerError::CouldntStartPlayback));
    assert!(state.is_playing && !state.is_loading && state.context_uri.is_none());
    assert_eq!(state.display_track(), Some(&first));

    // The next request that goes through takes the message down.
    scene.player.engine().ready.set(true);
    let changes = scene.player.play(context("spotify:album:synthetic"), None, scene.now);
    assert!(changes.contains(Changes::ERROR) && scene.player.state().last_error.is_none());

    // So does the sound of something playing.
    scene.player.engine().ready.set(false);
    scene.player.play(context("spotify:album:another"), None, scene.now);
    assert!(scene.player.state().last_error.is_some());
    assert!(scene.deliver(playing(0.0)).contains(Changes::ERROR));
    assert!(scene.player.state().last_error.is_none());
}

#[test]
fn a_page_starts_its_context_with_the_shuffle_it_asked_for() {
    let mut scene = Scene::connected();
    let changes = scene.player.play_context("spotify:playlist:synthetic", true, scene.now);
    assert!(changes.contains(Changes::SHUFFLE | Changes::CONTEXT | Changes::LOADING));
    assert_eq!(*scene.player.engine().shuffles.borrow(), [true]);
    assert!(scene.loads()[0].shuffle && scene.loads()[0].context_uri.as_deref() == Some("spotify:playlist:synthetic"));

    scene.player.play_context("spotify:playlist:synthetic", true, scene.now);
    assert_eq!(*scene.player.engine().shuffles.borrow(), [true], "Shuffle that is already on is not sent again");
    scene.player.play_context("spotify:playlist:synthetic", false, scene.now);
    assert_eq!(*scene.player.engine().shuffles.borrow(), [true, false]);
    assert!(!scene.loads()[2].shuffle);
}

#[test]
fn shuffle_and_repeat_are_shown_at_once_and_follow_other_devices() {
    let mut scene = Scene::connected();
    assert_eq!(scene.player.toggle_shuffle(), Changes::SHUFFLE);
    assert!(scene.player.state().shuffle);
    assert_eq!(scene.player.set_shuffle(true), Changes::NONE);
    assert_eq!(*scene.player.engine().shuffles.borrow(), [true]);
    assert_eq!(scene.deliver(CoreEvent::Shuffle { shuffle: true }), Changes::NONE, "its own echo");
    assert_eq!(scene.deliver(CoreEvent::Shuffle { shuffle: false }), Changes::SHUFFLE, "the phone turned it off");
    assert!(!scene.player.state().shuffle);

    for mode in [RepeatMode::Context, RepeatMode::Track, RepeatMode::Off] {
        assert_eq!(scene.player.cycle_repeat(), Changes::REPEAT);
        assert_eq!(scene.player.state().repeat_mode, mode);
    }
    assert_eq!(scene.player.set_repeat(RepeatMode::Off), Changes::NONE);
    assert_eq!(*scene.player.engine().repeats.borrow(), [RepeatMode::Context, RepeatMode::Track, RepeatMode::Off]);
    assert_eq!(scene.deliver(CoreEvent::RepeatMode { mode: RepeatMode::Track }), Changes::REPEAT);
    assert_eq!(scene.player.state().repeat_mode, RepeatMode::Track);
}

#[test]
fn a_late_volume_echo_does_not_pull_the_slider_back() {
    let mut scene = Scene::connected();
    assert_eq!(scene.player.set_volume(0.5), Changes::VOLUME);
    assert_eq!(*scene.player.engine().volumes.borrow(), [32768]);
    assert_eq!(scene.deliver(CoreEvent::Volume { volume: 32768 }), Changes::NONE);
    assert_eq!(scene.player.state().volume, 0.5);

    // A drag: three steps out before the first echo is back.
    for step in [0.1, 0.2, 0.3] {
        scene.player.set_volume(step);
    }
    assert_eq!(scene.deliver(CoreEvent::Volume { volume: 6554 }), Changes::NONE);
    assert_eq!(scene.deliver(CoreEvent::Volume { volume: 13107 }), Changes::NONE);
    assert_eq!(scene.player.state().volume, 0.3);
    assert_eq!(scene.deliver(CoreEvent::Volume { volume: 19661 }), Changes::NONE);

    // Every echo is in; this one is somebody else's.
    assert_eq!(scene.deliver(CoreEvent::Volume { volume: 13107 }), Changes::VOLUME);
    assert_eq!(scene.player.state().volume, 13107.0 / 65535.0);

    assert_eq!(scene.player.set_volume(1.7), Changes::VOLUME);
    assert_eq!(scene.player.state().volume, 1.0);
    scene.player.set_volume(-1.0);
    assert_eq!(scene.player.state().volume, 0.0);
    scene.player.set_volume(f64::NAN);
    assert_eq!(scene.player.state().volume, 0.0);
}

// A report of everything can leave Soloist before the new volume has reached it, and says the one before. The slider
// went back to that, and stayed: the echo that came next was only taken for heard.
#[test]
fn a_report_from_before_the_last_volume_leaves_the_slider_at_the_last() {
    let mut scene = Scene::connected();
    scene.player.engine().whole_percents.set(true);
    for (step, before, echo) in [(0.541, 45875, 35389), (0.872, 35389, 57015)] {
        scene.player.set_volume(step);
        scene.deliver(CoreEvent::Volume { volume: before });
        assert_eq!(scene.deliver(CoreEvent::Volume { volume: echo }), Changes::VOLUME);
        assert_eq!(scene.player.state().volume, f64::from(echo) / 65535.0);
    }

    // Moved on in the meantime: then the slider is where it belongs already.
    scene.player.set_volume(0.2);
    scene.deliver(CoreEvent::Volume { volume: 57015 });
    scene.player.set_volume(0.301);
    for echo in [13107, 19661] {
        assert_eq!(scene.deliver(CoreEvent::Volume { volume: echo }), Changes::NONE);
    }
    assert_eq!(scene.player.state().volume, 0.301);
}

// Soloist keeps whole percents: 70.5% goes out as 70 and comes back as 45875,
// not as the 46202 that was sent. Known by the number sent, as on the Mac, that
// echo would move the slider half a percent under the listener's finger.
#[test]
fn an_echo_in_whole_percents_is_still_known_for_an_echo() {
    let mut scene = Scene::connected();
    scene.player.engine().whole_percents.set(true);
    scene.player.set_volume(0.705);
    assert_eq!(*scene.player.engine().volumes.borrow(), [46202]);
    assert_eq!(scene.deliver(CoreEvent::Volume { volume: 45875 }), Changes::NONE);
    assert_eq!(scene.player.state().volume, 0.705);

    // Two steps inside one percent send the same volume twice, and Soloist
    // answers once. The one echo settles both.
    scene.player.set_volume(0.301);
    scene.player.set_volume(0.302);
    assert_eq!(scene.deliver(CoreEvent::Volume { volume: 19661 }), Changes::NONE);
    assert_eq!(scene.player.state().volume, 0.302);
    assert_eq!(scene.deliver(CoreEvent::Volume { volume: 32768 }), Changes::VOLUME);
    assert_eq!(scene.player.state().volume, 32768.0 / 65535.0);
}

// Soloist says nothing of a volume it already has. Waited for all the same, its
// echo would be taken for the phone setting that volume later.
#[test]
fn a_volume_that_brings_no_echo_doesnt_hide_the_same_one_set_on_a_phone() {
    let mut scene = Scene::connected();
    scene.player.engine().whole_percents.set(true);
    let phone = |scene: &mut Scene, volume| {
        assert_eq!(scene.deliver(CoreEvent::Volume { volume }), Changes::VOLUME);
        assert_eq!(scene.player.state().volume, f64::from(volume) / 65535.0);
    };
    // Two steps of a drag inside one percent.
    scene.player.set_volume(0.301);
    scene.player.set_volume(0.302);
    assert_eq!(scene.deliver(CoreEvent::Volume { volume: 19661 }), Changes::NONE);
    phone(&mut scene, 32768);
    phone(&mut scene, 19661);

    // The volume it has, set again.
    scene.player.set_volume(0.3);
    phone(&mut scene, 32768);
    phone(&mut scene, 19661);

    // One the engine went away with.
    scene.player.set_volume(0.7);
    scene.deliver(CoreEvent::Disconnected);
    scene.deliver(connected());
    phone(&mut scene, 32768);
    phone(&mut scene, 45875);
}

#[test]
fn a_song_that_cant_be_queued_is_an_error_until_dismissed() {
    let mut scene = Scene::connected();
    assert_eq!(scene.player.add_to_queue("spotify:track:first"), Changes::NONE);
    assert_eq!(*scene.player.engine().queued.borrow(), ["spotify:track:first"]);
    scene.player.engine().ready.set(false);
    assert_eq!(scene.player.add_to_queue("spotify:track:other"), Changes::ERROR);
    assert_eq!(scene.player.state().last_error, Some(PlayerError::CouldntAddToQueue));
    assert_eq!(scene.player.dismiss_error(), Changes::ERROR);
    assert_eq!(scene.player.state().last_error, None);
    assert_eq!(scene.player.dismiss_error(), Changes::NONE);
}

#[test]
fn each_event_reports_only_what_it_changed() {
    let (first, other) = (track("first"), track("other"));
    let mut scene = Scene::new();
    assert_eq!(scene.deliver(connected()), Changes::SESSION);
    assert_eq!(scene.deliver(CoreEvent::Track(first.clone())), Changes::TRACK);
    assert_eq!(scene.deliver(playing(1000.0)), Changes::PLAYING | Changes::POSITION);

    // Soloist sends the song and the status again with every state message.
    scene.advance(500);
    assert_eq!(scene.deliver(CoreEvent::Track(first.clone())), Changes::NONE);
    assert_eq!(scene.deliver(playing(1500.0)), Changes::NONE, "The clock already says so");
    assert_eq!(scene.deliver(position(1500.0)), Changes::NONE);
    assert_eq!(scene.deliver(position(1700.0)), Changes::POSITION);
    assert_eq!(scene.deliver(CoreEvent::DeviceInactive), Changes::NONE);

    assert_eq!(scene.deliver(navigation(&first, false)), Changes::HISTORY);
    assert_eq!(scene.player.state().has_previous_track(), Some(false));
    assert_eq!(scene.deliver(navigation(&first, false)), Changes::NONE);
    assert_eq!(scene.deliver(navigation(&first, true)), Changes::HISTORY);
    assert_eq!(scene.deliver(CoreEvent::Track(other.clone())), Changes::TRACK | Changes::HISTORY);
    assert_eq!(scene.player.state().has_previous_track(), None, "History is for the song it names");
    assert_eq!(scene.deliver(navigation(&other, true)), Changes::HISTORY);
    assert_eq!(scene.player.next(), Changes::HISTORY, "A skip leaves the new place in the queue unknown");

    assert_eq!(scene.deliver(loading(0.0)), Changes::LOADING | Changes::PLAYING | Changes::POSITION);
    assert_eq!(scene.deliver(loading(0.0)), Changes::NONE);
    assert_eq!(scene.deliver(paused(0.0)), Changes::LOADING);
    assert_eq!(scene.deliver(stopped(&other)), Changes::NONE);
}
