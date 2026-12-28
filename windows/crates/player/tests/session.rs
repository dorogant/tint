//! Signing in, losing the session and getting it back. The Swift transport tests
//! reach little of this, because their fake core refuses to start Soloist; here
//! the fake engine records the starts, so the back-off is checked to the second.

mod common;

use std::time::Duration;

use common::Command::Pause;
use common::{Scene, connected, context, playing, track};
use tint_player::{Changes, CoreEvent, PlayRequest, RepeatMode, Session};

fn failed(message: &str) -> CoreEvent {
    CoreEvent::LoginFailed { message: message.into(), refused: false }
}

#[test]
fn the_saved_key_is_looked_for_once_at_launch() {
    let mut scene = Scene::new();
    assert!(!scene.player.state().has_checked_stored_session);
    let changes = scene.player.restore_session(None);
    assert_eq!(changes, Changes::SESSION, "the sign-in card may show now");
    assert!(scene.player.state().has_checked_stored_session);
    assert_eq!(scene.player.state().session, Session::LoggedOut);
    assert!(scene.starts().is_empty());
    assert_eq!(scene.player.restore_session(None), Changes::NONE);

    let mut scene = Scene::new();
    let changes = scene.player.restore_session(Some("  synthetic-key\n"));
    assert_eq!(changes, Changes::SESSION);
    assert_eq!(scene.player.state().session, Session::Connecting);
    assert_eq!(scene.starts(), [("synthetic-key".to_owned(), 45875)], "trimmed, at the saved volume");
    scene.player.restore_session(Some("synthetic-key"));
    assert_eq!(scene.starts().len(), 1, "A session on its way must not be started twice");

    let mut scene = Scene::new();
    scene.player.restore_session(Some("   "));
    assert!(scene.starts().is_empty() && scene.player.state().session == Session::LoggedOut);
    assert!(scene.player.state().has_checked_stored_session);
}

#[test]
fn an_entered_key_is_trimmed_and_a_blank_one_does_nothing() {
    let mut scene = Scene::new();
    assert_eq!(scene.player.connect_soloist(" \n", scene.now), Changes::NONE);
    assert!(scene.starts().is_empty());
    scene.player.set_volume(0.5);
    assert_eq!(scene.player.connect_soloist(" synthetic-key ", scene.now), Changes::SESSION);
    assert_eq!(scene.starts(), [("synthetic-key".to_owned(), 32768)]);
    assert_eq!(scene.player.state().session, Session::Connecting);
}

#[test]
fn the_session_follows_the_engine() {
    let mut scene = Scene::new();
    scene.player.connect_soloist("synthetic-key", scene.now);
    assert_eq!(scene.deliver(CoreEvent::Connecting), Changes::NONE);
    assert_eq!(scene.deliver(CoreEvent::AwaitingPairing { device_name: "Tint".into() }), Changes::SESSION);
    assert_eq!(scene.player.state().session, Session::AwaitingPairing { device_name: "Tint".into() });
    assert_eq!(scene.deliver(CoreEvent::AwaitingPairing { device_name: "Tint".into() }), Changes::NONE);
    assert!(!scene.player.state().has_connected);

    assert_eq!(scene.deliver(connected()), Changes::SESSION);
    assert!(scene.player.state().is_connected() && scene.player.state().has_connected);
    assert_eq!(scene.player.state().session, Session::Connected { username: "Synthetic listener".into() });
    assert_eq!(scene.deliver(connected()), Changes::NONE, "Soloist says so again with every auth_state");
    assert_eq!(scene.deliver(CoreEvent::Connecting), Changes::NONE, "A session that is up is not hidden");
    assert!(scene.player.state().is_connected());
}

#[test]
fn a_first_sign_in_that_fails_is_shown_and_not_tried_again() {
    let mut scene = Scene::new();
    scene.player.connect_soloist("synthetic-key", scene.now);
    scene.deliver(CoreEvent::Connecting);
    let changes = scene.deliver(failed("Soloist didn't open its port"));
    assert_eq!(changes, Changes::SESSION);
    assert_eq!(scene.player.state().session, Session::Failed("Soloist didn't open its port".into()));
    assert_eq!(scene.player.next_deadline(), None);

    // "Sign in again" tries the same key.
    scene.player.log_in(scene.now);
    assert_eq!(scene.starts().len(), 2);
    assert_eq!(scene.player.state().session, Session::Connecting);
}

#[test]
fn a_dropped_session_is_tried_again_after_2_4_8_16_30_30_seconds() {
    let mut scene = Scene::connected();
    assert_eq!(scene.player.next_deadline(), None, "A session that is up needs no timer");
    assert_eq!(scene.starts().len(), 1);

    let changes = scene.deliver(CoreEvent::Disconnected);
    assert_eq!(changes, Changes::SESSION | Changes::DEADLINE);
    assert_eq!(scene.player.state().session, Session::Connecting);
    assert!(scene.player.state().has_connected, "Reconnecting keeps the main interface");

    for (attempt, seconds) in [2, 4, 8, 16, 30, 30].into_iter().enumerate() {
        assert_eq!(scene.player.next_deadline(), Some(scene.now + Duration::from_secs(seconds)), "attempt {attempt}");
        scene.advance(seconds * 1000 - 1);
        assert_eq!(scene.player.tick(scene.now), Changes::NONE, "a tick ahead of its time does nothing");
        assert_eq!(scene.starts().len(), attempt + 1);
        scene.advance(1);
        assert_eq!(scene.player.tick(scene.now), Changes::DEADLINE);
        assert_eq!(scene.starts().len(), attempt + 2);
        assert_eq!(scene.starts()[attempt + 1], ("synthetic-key".to_owned(), 45875));
        assert_eq!(scene.player.next_deadline(), None);
        assert_eq!(scene.player.tick(scene.now), Changes::NONE);

        scene.deliver(CoreEvent::Connecting);
        scene.advance(700);
        let changes = scene.deliver(failed("still offline"));
        assert_eq!(changes, Changes::DEADLINE, "the session reads Connecting throughout");
        assert_eq!(scene.player.state().session, Session::Connecting);
    }

    // Once it is back, the next drop starts from two seconds again.
    scene.deliver(connected());
    scene.deliver(CoreEvent::Disconnected);
    assert_eq!(scene.player.next_deadline(), Some(scene.now + Duration::from_secs(2)));
}

#[test]
fn a_reconnect_nobody_waits_for_any_more_starts_nothing() {
    // The engine came back by itself and is waiting to be paired.
    let mut scene = Scene::connected();
    scene.deliver(CoreEvent::Disconnected);
    scene.deliver(CoreEvent::AwaitingPairing { device_name: "Tint".into() });
    scene.advance(2000);
    assert_eq!(scene.player.tick(scene.now), Changes::DEADLINE);
    assert_eq!(scene.starts().len(), 1);
    assert_eq!(scene.player.next_deadline(), None);

    // The listener signed out while it waited.
    let mut scene = Scene::connected();
    scene.deliver(CoreEvent::Disconnected);
    assert_eq!(scene.player.log_out(), Changes::DEADLINE);
    assert_eq!(scene.player.next_deadline(), None);
    scene.advance(60_000);
    scene.player.tick(scene.now);
    assert_eq!(scene.starts().len(), 1);

    // The listener entered a key while it waited: that start is the only one.
    let mut scene = Scene::connected();
    scene.deliver(CoreEvent::Disconnected);
    scene.player.connect_soloist("another-key", scene.now);
    assert_eq!(scene.player.next_deadline(), None);
    assert_eq!(scene.starts().len(), 2);
}

#[test]
fn a_drop_without_a_key_asks_for_one() {
    // The Swift tests' model is in this state: connected, and no key ever entered.
    let mut scene = Scene::playing(&track("first"), 800.0);
    scene.deliver(CoreEvent::Disconnected);
    assert_eq!(scene.player.state().session, Session::LoggedOut);
    assert_eq!(scene.player.next_deadline(), None);
}

#[test]
fn a_drop_remembers_what_was_playing_and_starts_it_again() {
    let first = track("first");
    let mut scene = Scene::connected();
    scene.player.set_shuffle(true);
    scene.player.set_repeat(RepeatMode::Context);
    let request = PlayRequest { start_index: Some(3), ..context("spotify:playlist:synthetic") };
    scene.player.play(request, Some(first.clone()), scene.now);
    scene.deliver(CoreEvent::Track(first.clone()));
    scene.deliver(playing(5000.0));
    scene.advance(1000);

    scene.deliver(CoreEvent::Navigation { uri: first.uri.clone(), has_previous: false });
    let changes = scene.deliver(CoreEvent::Disconnected);
    assert!(changes.contains(Changes::PLAYING | Changes::POSITION | Changes::SESSION | Changes::DEADLINE));
    assert!(changes.contains(Changes::HISTORY) && scene.player.state().has_previous_track().is_none());
    assert!(!scene.is_playing() && !scene.is_loading());
    assert_eq!(scene.position_in(5000), 6000.0, "The clock stops where the sound did");
    assert_eq!(scene.display_track(), Some(&first), "The song stays on show while Tint reconnects");

    scene.advance(2000);
    scene.player.tick(scene.now);
    scene.deliver(CoreEvent::Connecting);
    let changes = scene.deliver(connected());
    assert!(changes.contains(Changes::SESSION | Changes::LOADING));
    let loads = scene.loads();
    assert_eq!(loads.len(), 2);
    let resumed = &loads[1];
    assert_eq!(resumed.context_uri.as_deref(), Some("spotify:playlist:synthetic"));
    assert_eq!(resumed.start_uri.as_ref(), Some(&first.uri));
    assert_eq!(resumed.position_ms, Some(6000));
    assert!(resumed.start_playing && resumed.shuffle);
    assert_eq!(resumed.repeat_mode, 1);
    assert!(scene.is_loading());
    assert_eq!(scene.position(), 6000.0);

    // Only once: a second `Connected` has nothing left to start.
    scene.deliver(connected());
    assert_eq!(scene.loads().len(), 2);
}

/// The place that was asked for is the first song's. Another has come since, and is told by its address alone.
#[test]
fn after_a_drop_the_song_that_played_is_not_looked_for_at_the_place_of_the_one_before() {
    for (plays, place) in [("first", Some(3)), ("second", None)] {
        let mut scene = Scene::connected();
        let request = PlayRequest { start_uri: Some(track("first").uri), start_index: Some(3), ..context("spotify:playlist:synthetic") };
        scene.player.play(request, Some(track("first")), scene.now);
        scene.deliver(CoreEvent::Track(track(plays)));
        scene.deliver(playing(5000.0));
        scene.deliver(CoreEvent::Disconnected);
        scene.deliver(connected());
        let resumed = &scene.loads()[1];
        assert_eq!((resumed.start_uri.as_ref(), resumed.start_index), (Some(&track(plays).uri), place));
    }
}

#[test]
fn what_was_paused_comes_back_paused() {
    let first = track("first");
    let mut scene = Scene::connected();
    scene.deliver(CoreEvent::Track(first.clone()));
    scene.deliver(playing(5000.0));
    scene.advance(250);
    scene.player.pause(scene.now);
    scene.deliver(CoreEvent::Disconnected);
    scene.deliver(connected());
    let loads = scene.loads();
    assert_eq!(loads.len(), 1);
    assert_eq!(loads[0].tracks.as_deref(), Some(&[first.uri.clone()][..]), "Tint didn't start it, so the song alone");
    assert_eq!(loads[0].position_ms, Some(5250));
    assert!(!loads[0].start_playing);
}

#[test]
fn a_song_paused_while_it_loaded_comes_back_paused() {
    let mut scene = Scene::connected();
    scene.player.play(context("spotify:album:synthetic"), Some(track("first")), scene.now);
    assert!(scene.is_loading());
    scene.player.pause(scene.now);
    scene.deliver(CoreEvent::Disconnected);
    scene.deliver(connected());
    let loads = scene.loads();
    assert_eq!(loads.len(), 2);
    assert!(loads[0].start_playing && !loads[1].start_playing);
    assert_eq!(loads[1].start_uri.as_deref(), Some("spotify:track:first"), "the chosen row, though it never loaded");
}

#[test]
fn a_song_still_loading_when_the_session_drops_comes_back_playing() {
    let mut scene = Scene::connected();
    scene.player.play(context("spotify:album:synthetic"), Some(track("first")), scene.now);
    assert!(scene.is_loading() && !scene.is_playing());
    scene.deliver(CoreEvent::Disconnected);
    scene.deliver(connected());
    assert!(scene.loads()[1].start_playing, "A stopped clock while loading is not a pause");
}

#[test]
fn what_the_phone_plays_stays_there_when_the_session_comes_back() {
    let on_the_phone = || {
        let mut scene = Scene::connected();
        // What the engine says of a song another device plays: all of it, and then whose it is.
        scene.deliver(CoreEvent::Track(track("first")));
        scene.deliver(playing(5000.0));
        scene.deliver(CoreEvent::DeviceInactive);
        assert!(scene.is_playing());
        scene
    };

    let mut scene = on_the_phone();
    scene.deliver(CoreEvent::Disconnected);
    scene.advance(2000);
    scene.player.tick(scene.now);
    scene.deliver(connected());
    assert_eq!(scene.starts().len(), 2);
    assert!(scene.loads().is_empty(), "A dropped session took the music from the phone");

    let mut scene = on_the_phone();
    scene.player.reconnect_playback(scene.now);
    scene.deliver(connected());
    assert_eq!(scene.starts().len(), 2);
    assert!(scene.loads().is_empty(), "Reconnecting took the music from the phone");
}

/// The state shows how loud the phone is while that plays, and Soloist was started again as loud as that.
#[test]
fn an_engine_started_again_is_as_loud_as_this_computer_was() {
    let mut scene = Scene::connected();
    scene.player.keep_volume(0.5);
    scene.deliver(CoreEvent::Volume { volume: 65535 });
    scene.deliver(CoreEvent::DeviceInactive);
    scene.player.reconnect_playback(scene.now);
    assert_eq!((scene.player.state().volume, scene.starts()[1].1), (1.0, 32768));
}

#[test]
fn logging_out_forgets_the_key_and_empties_the_state() {
    let first = track("first");
    let mut scene = Scene::connected();
    scene.player.play(context("spotify:album:synthetic"), None, scene.now);
    scene.deliver(CoreEvent::Track(first));
    scene.deliver(playing(5000.0));

    scene.player.log_out();
    assert_eq!(scene.player.engine().logouts.get(), 1);
    assert!(scene.is_playing(), "The state empties when the engine has gone, not before");
    let changes = scene.deliver(CoreEvent::LoggedOut);
    assert_eq!(changes, Changes::SESSION | Changes::TRACK | Changes::PLAYING | Changes::POSITION | Changes::CONTEXT);
    let state = scene.player.state();
    assert_eq!(state.session, Session::LoggedOut);
    assert!(!state.has_connected && state.track.is_none() && state.context_uri.is_none() && !state.is_playing);
    assert_eq!(scene.position_in(1000), 0.0);

    // The key went with it: there is nothing to sign in with or to reconnect.
    scene.player.log_in(scene.now);
    scene.player.reconnect_playback(scene.now);
    assert_eq!(scene.starts().len(), 1);
    assert_eq!(scene.player.state().session, Session::LoggedOut);
    scene.deliver(connected());
    assert!(scene.loads().len() == 1, "Nothing remembered may start for the next account");
}

#[test]
fn an_expired_soloist_is_final() {
    let mut scene = Scene::connected();
    scene.deliver(CoreEvent::Disconnected);
    let changes = scene.deliver(CoreEvent::SoloistExpired);
    assert_eq!(changes, Changes::SESSION | Changes::DEADLINE);
    assert_eq!(scene.player.state().session, Session::SoloistExpired);
    assert_eq!(scene.player.next_deadline(), None, "The same build won't start in 30 seconds either");
    scene.advance(60_000);
    scene.player.tick(scene.now);
    assert_eq!(scene.starts().len(), 1);
}

#[test]
fn reconnecting_by_hand_restarts_the_engine_and_keeps_the_place() {
    let first = track("first");
    let mut scene = Scene::connected();
    scene.deliver(CoreEvent::Track(first.clone()));
    scene.deliver(playing(5000.0));
    scene.advance(500);
    let changes = scene.player.reconnect_playback(scene.now);
    assert_eq!(changes, Changes::SESSION | Changes::PLAYING | Changes::POSITION);
    assert_eq!(scene.commands(), [Pause]);
    assert_eq!(scene.starts().len(), 2);
    assert_eq!(scene.player.state().session, Session::Connecting);
    assert!(!scene.is_playing());
    assert_eq!(scene.position_in(3000), 5500.0);

    scene.deliver(CoreEvent::Connecting);
    scene.deliver(connected());
    let loads = scene.loads();
    assert_eq!(loads.len(), 1);
    assert_eq!(loads[0].start_uri.as_ref(), Some(&first.uri));
    assert_eq!(loads[0].position_ms, Some(5500));
    assert!(loads[0].start_playing);
}
