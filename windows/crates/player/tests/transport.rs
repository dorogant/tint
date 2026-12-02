//! The checks of Tests/PlaybackTransportTests.swift that concern the state
//! machine, one test for each of its PASS lines and named after it. Where Swift
//! had to wait or allow a second of slack for the real clock, time here is exact.
//!
//! Not here, because they are checked where the code is: the wire decoding of
//! events (tint-soloist, src/event.rs) and Soloist's protocol (src/protocol.rs).
//! The three audio-engine checks keep what they say about the state; the engine
//! they start and stop is librespot's sound output, which Windows doesn't have.

mod common;

use common::Command::{Next, Play, Previous, Seek};
use common::{Scene, connected, context, loading, navigation, paused, playing, position, stopped, track};
use tint_player::{CoreEvent, PlayRequest, Session};

// At the beginning of a context, the engine can accept Previous without
// emitting a load or state event. Repeating the command must not stop
// the interface's playback clock or leave a permanent loading spinner.
#[test]
fn double_previous_at_the_first_track_boundary() {
    let first = track("first");
    let mut scene = Scene::playing(&first, 800.0);
    let before = scene.position_in(1000);
    scene.player.previous(scene.now);
    scene.player.previous(scene.now);
    assert_eq!(scene.commands(), [Previous, Previous]);
    assert!(scene.is_playing() && !scene.is_loading(), "Double Previous at a context boundary must keep playback running");
    assert_eq!(scene.display_track(), Some(&first));
    assert_eq!(
        (scene.position_in(1000), before),
        (1800.0, 1800.0),
        "A transport command without an engine transition must preserve track and clock"
    );
}

// The first press restarts a song beyond three seconds. A rapid second
// press reaches Previous's boundary path before a seek event arrives.
#[test]
fn restart_followed_immediately_by_previous() {
    let mut scene = Scene::playing(&track("first"), 7500.0);
    scene.player.previous(scene.now);
    assert_eq!(scene.commands(), [Seek(0)]);
    assert!(scene.is_playing() && !scene.is_loading());
    assert_eq!(scene.position(), 0.0);
    scene.advance(150);
    scene.player.previous(scene.now);
    assert_eq!(scene.commands(), [Seek(0), Previous]);
    assert!(scene.is_playing() && !scene.is_loading(), "Seek then Previous must not stall when there is no preceding track");
    scene.advance(50);
    scene.deliver(position(0.0));
    assert!(scene.is_playing() && !scene.is_loading(), "A delayed seek position must preserve running playback");
    assert_eq!(scene.position_in(400), 400.0);
}

#[test]
fn paused_previous_boundary() {
    let mut scene = Scene::playing(&track("first"), 0.0);
    scene.deliver(paused(1234.0));
    scene.player.previous(scene.now);
    scene.player.previous(scene.now);
    assert_eq!(scene.commands(), [Previous, Previous]);
    assert!(!scene.is_playing() && !scene.is_loading());
    assert_eq!(scene.position_in(10_000), 1234.0, "Previous at a paused boundary must preserve the paused position");
}

// Next has the same event-driven boundary behavior at a context end.
#[test]
fn next_preserves_playback_until_an_engine_transition() {
    let mut scene = Scene::playing(&track("first"), 12000.0);
    scene.player.next();
    assert_eq!(scene.commands(), [Next]);
    assert!(scene.is_playing() && !scene.is_loading());
    assert_eq!(scene.position_in(1000), 13000.0, "Next without an engine transition must not reset or stop playback");
}

// A genuine skip still enters loading on the real event, publishes the
// new track, then starts its clock at the engine-confirmed position.
#[test]
fn real_previous_loading_metadata_and_playback_events() {
    let preceding = track("preceding");
    let mut scene = Scene::playing(&track("first"), 1500.0);
    scene.player.previous(scene.now);
    scene.advance(80);
    scene.deliver(loading(0.0));
    assert!(scene.is_loading() && !scene.is_playing(), "A real load must show loading and pause interpolation");
    assert_eq!(scene.position_in(500), 0.0);
    scene.deliver(CoreEvent::Track(preceding.clone()));
    assert!(scene.display_track() == Some(&preceding) && scene.is_loading());
    scene.deliver(playing(250.0));
    assert!(!scene.is_loading() && scene.is_playing() && scene.display_track() == Some(&preceding));
    assert_eq!(scene.position(), 250.0);
    assert_eq!(scene.position_in(100), 350.0);
}

// A paused engine result also clears loading rather than leaving the
// button waiting for a Playing event which will never arrive.
#[test]
fn paused_engine_result_clears_loading() {
    let preceding = track("preceding");
    let mut scene = Scene::playing(&track("first"), 1500.0);
    scene.player.next();
    scene.deliver(loading(0.0));
    scene.deliver(CoreEvent::Track(preceding.clone()));
    scene.deliver(paused(400.0));
    assert!(!scene.is_loading() && !scene.is_playing() && scene.display_track() == Some(&preceding));
    assert_eq!(scene.position_in(10_000), 400.0);
}

// Queue metadata identifies a first song without relying on the visible
// playlist order (which can differ under shuffle or a Connect transfer).
#[test]
fn confirmed_first_track_restart_preserves_playing_and_paused_states() {
    let first = track("first");
    let mut scene = Scene::playing(&first, 800.0);
    scene.deliver(navigation(&first, false));
    scene.player.previous(scene.now);
    scene.player.previous(scene.now);
    assert_eq!(scene.commands(), [Seek(0), Seek(0)], "A confirmed first song must restart without issuing a Previous command");
    assert!(scene.is_playing() && !scene.is_loading());
    assert_eq!(scene.position_in(300), 300.0);

    let mut scene = Scene::playing(&first, 0.0);
    scene.deliver(paused(1234.0));
    scene.deliver(navigation(&first, false));
    scene.player.previous(scene.now);
    scene.player.previous(scene.now);
    assert_eq!(scene.commands(), [Seek(0), Seek(0)]);
    assert!(!scene.is_playing() && !scene.is_loading(), "Restarting a confirmed first song must preserve paused playback");
    assert_eq!(scene.position_in(300), 0.0);
}

#[test]
fn stale_navigation_metadata_does_not_block_previous() {
    let mut scene = Scene::playing(&track("preceding"), 800.0);
    scene.deliver(navigation(&track("first"), false));
    scene.player.previous(scene.now);
    assert_eq!(scene.commands(), [Previous], "Queue metadata for an older song must not suppress Previous on the current one");
    assert!(scene.is_playing() && !scene.is_loading());
}

#[test]
fn known_queue_history_allows_previous() {
    let first = track("first");
    let mut scene = Scene::playing(&first, 800.0);
    scene.deliver(navigation(&first, true));
    scene.player.previous(scene.now);
    assert_eq!(scene.commands(), [Previous], "Previous must reach the engine when queue history exists");
    assert!(scene.is_playing() && !scene.is_loading());
}

#[test]
fn disconnect_and_logout_discard_navigation_metadata() {
    let first = track("first");
    let mut scene = Scene::playing(&first, 800.0);
    scene.deliver(navigation(&first, false));
    scene.deliver(CoreEvent::Disconnected);
    scene.deliver(connected());
    scene.deliver(playing(800.0));
    scene.player.previous(scene.now);
    assert_eq!(scene.commands(), [Previous], "Disconnected sessions must discard their earlier queue metadata");

    let mut scene = Scene::playing(&first, 800.0);
    scene.deliver(navigation(&first, false));
    scene.deliver(CoreEvent::LoggedOut);
    scene.deliver(connected());
    scene.deliver(CoreEvent::Track(first.clone()));
    scene.deliver(playing(800.0));
    scene.player.previous(scene.now);
    assert_eq!(scene.commands(), [Previous], "Logged-out sessions must discard their earlier queue metadata");
}

#[test]
fn changing_context_discards_navigation_metadata() {
    let first = track("first");
    let mut scene = Scene::playing(&first, 800.0);
    scene.deliver(navigation(&first, false));
    let request = PlayRequest { start_uri: Some(first.uri.clone()), ..context("spotify:playlist:another") };
    scene.player.play(request, None, scene.now);
    scene.deliver(playing(800.0));
    scene.player.previous(scene.now);
    assert_eq!(scene.commands(), [Previous], "A different context must discard old queue metadata even on the same song");
}

// Duplicate entries may carry the same URI at different queue positions.
// Until new navigation metadata arrives, the earlier occurrence's
// first-track status must not cause Previous to restart the duplicate.
#[test]
fn next_invalidates_navigation_for_duplicate_song_entries() {
    let first = track("first");
    let mut scene = Scene::playing(&first, 800.0);
    scene.deliver(navigation(&first, false));
    scene.player.next();
    scene.deliver(CoreEvent::Track(first.clone()));
    scene.deliver(playing(800.0));
    scene.player.previous(scene.now);
    assert_eq!(scene.commands(), [Next, Previous], "Next into a duplicate URI must not reuse the earlier occurrence's boundary");
    assert!(scene.is_playing() && !scene.is_loading());
}

#[test]
fn previous_invalidates_navigation_for_duplicate_song_entries() {
    let first = track("first");
    let mut scene = Scene::playing(&first, 800.0);
    scene.deliver(navigation(&first, true));
    scene.player.previous(scene.now);
    scene.deliver(CoreEvent::Track(first.clone()));
    scene.deliver(playing(800.0));
    assert_eq!(
        scene.player.state().has_previous_track(),
        None,
        "Previous must leave the new queue position unknown until its metadata arrives"
    );
    scene.deliver(navigation(&first, false));
    scene.player.previous(scene.now);
    assert_eq!(
        scene.commands(),
        [Previous, Seek(0)],
        "The new occurrence's boundary must replace the older history information"
    );
}

#[test]
fn connect_takeover_discards_navigation_metadata() {
    let first = track("first");
    let mut scene = Scene::playing(&first, 800.0);
    scene.deliver(navigation(&first, false));
    scene.deliver(CoreEvent::DeviceInactive);
    scene.deliver(stopped(&first));
    scene.deliver(playing(800.0));
    scene.player.previous(scene.now);
    assert_eq!(
        scene.commands(),
        [Previous],
        "A Connect takeover must discard queue history even when the song URI is unchanged"
    );
    assert!(scene.is_playing() && !scene.is_loading());
}

// The engine sometimes discovers a first-track boundary only after handling
// Previous and stopping the same song. This local outcome can be repaired
// by restarting the current context, once, without losing its settings.
#[test]
fn local_boundary_stop_restarts_the_current_context_once() {
    let first = track("first");
    let mut scene = Scene::playing(&first, 800.0);
    let request = PlayRequest { start_index: Some(7), ..context("spotify:playlist:synthetic") };
    scene.player.play(request, None, scene.now);
    scene.deliver(playing(800.0));
    scene.player.previous(scene.now);
    scene.advance(300);
    scene.deliver(stopped(&first));
    let loads = scene.loads();
    assert_eq!(loads.len(), 2, "A matching local boundary stop must reload the current song once");
    let restarted = &loads[1];
    assert_eq!(restarted.context_uri.as_deref(), Some("spotify:playlist:synthetic"));
    assert_eq!(restarted.start_uri.as_ref(), Some(&first.uri));
    assert_eq!(restarted.start_index, None);
    assert_eq!(restarted.position_ms, Some(0));
    assert!(restarted.start_playing, "Boundary recovery must preserve the selected context and running state");
    assert!(scene.is_loading() && !scene.is_playing());
    scene.deliver(loading(0.0));
    scene.deliver(playing(0.0));
    assert!(scene.is_playing() && !scene.is_loading());
    assert_eq!(scene.position(), 0.0);
    scene.deliver(stopped(&first));
    assert_eq!(scene.loads().len(), 2, "One local Previous must never cause repeated recovery loads");
}

#[test]
fn paused_local_boundary_recovery_remains_paused() {
    let first = track("first");
    let mut scene = Scene::playing(&first, 800.0);
    let request =
        PlayRequest { start_uri: Some(first.uri.clone()), start_playing: false, ..context("spotify:playlist:synthetic") };
    scene.player.play(request, None, scene.now);
    scene.deliver(paused(800.0));
    scene.player.previous(scene.now);
    scene.deliver(stopped(&first));
    let loads = scene.loads();
    assert_eq!(loads.len(), 2);
    assert!(!loads[1].start_playing, "A paused boundary recovery must restart at zero without starting playback");
    assert_eq!(loads[1].position_ms, Some(0));
    scene.deliver(paused(0.0));
    assert!(!scene.is_playing() && !scene.is_loading());
    assert_eq!(scene.position_in(500), 0.0);
}

#[test]
fn remote_takeover_cancels_local_boundary_recovery() {
    let first = track("first");
    let mut scene = Scene::playing(&first, 800.0);
    scene.player.previous(scene.now);
    scene.deliver(CoreEvent::DeviceInactive);
    scene.deliver(stopped(&first));
    assert!(scene.loads().is_empty(), "An inactive Connect device must not restart playback after a remote takeover");
    assert!(!scene.is_playing() && !scene.is_loading());
}

#[test]
fn mismatched_track_stop_does_not_restart_playback() {
    let mut scene = Scene::playing(&track("first"), 800.0);
    scene.player.previous(scene.now);
    scene.deliver(stopped(&track("preceding")));
    assert!(scene.loads().is_empty(), "A stop for a different song must not trigger Previous boundary recovery");

    // Nor one that doesn't say which song stopped.
    let mut scene = Scene::playing(&track("first"), 800.0);
    scene.player.previous(scene.now);
    scene.deliver(CoreEvent::Stopped { uri: None });
    assert!(scene.loads().is_empty());
}

#[test]
fn next_cancels_local_previous_recovery() {
    let first = track("first");
    let mut scene = Scene::playing(&first, 800.0);
    scene.player.previous(scene.now);
    scene.player.next();
    scene.deliver(stopped(&first));
    assert_eq!(scene.commands(), [Previous, Next]);
    assert!(scene.loads().is_empty(), "Next must cancel a pending Previous boundary recovery");
}

// A seek acknowledgement can arrive after the second Previous press.
// It belongs to the earlier restart and must not erase the newer
// boundary recovery intent before the engine reports its matching stop.
#[test]
fn delayed_seek_acknowledgement_preserves_later_previous_recovery() {
    let first = track("first");
    let mut scene = Scene::playing(&first, 7500.0);
    scene.player.previous(scene.now);
    scene.player.previous(scene.now);
    scene.deliver(position(0.0));
    scene.deliver(stopped(&first));
    assert_eq!(scene.commands(), [Seek(0), Previous]);
    let loads = scene.loads();
    assert_eq!(loads.len(), 1, "A delayed seek acknowledgement must not cancel the later Previous recovery");
    assert_eq!(loads[0].tracks.as_deref(), Some(&[first.uri.clone()][..]));
    assert_eq!(loads[0].start_uri.as_ref(), Some(&first.uri));
    assert_eq!(loads[0].position_ms, Some(0));
    assert!(loads[0].start_playing);
    scene.deliver(playing(0.0));
    assert!(scene.is_playing() && !scene.is_loading());
}

#[test]
fn position_correction_preserves_pending_previous_recovery() {
    let first = track("first");
    let mut scene = Scene::playing(&first, 800.0);
    scene.player.previous(scene.now);
    scene.deliver(position(1500.0));
    scene.deliver(stopped(&first));
    let loads = scene.loads();
    assert_eq!(loads.len(), 1, "An ordinary position correction must not cancel pending Previous recovery");
    assert_eq!(loads[0].start_uri.as_ref(), Some(&first.uri));
    assert_eq!(loads[0].position_ms, Some(0));
    assert!(loads[0].start_playing);
}

#[test]
fn expired_previous_does_not_restart_a_later_stop() {
    let first = track("first");
    let mut scene = Scene::playing(&first, 800.0);
    scene.player.previous(scene.now);
    scene.advance(2100);
    scene.deliver(stopped(&first));
    assert!(scene.loads().is_empty(), "An expired local Previous must not restart a later unrelated stop");

    // The window is two seconds, to the millisecond.
    let mut scene = Scene::playing(&first, 800.0);
    scene.player.previous(scene.now);
    scene.advance(1999);
    scene.deliver(stopped(&first));
    assert_eq!(scene.loads().len(), 1);
    let mut scene = Scene::playing(&first, 800.0);
    scene.player.previous(scene.now);
    scene.advance(2000);
    scene.deliver(stopped(&first));
    assert!(scene.loads().is_empty());
}

// Swift: "Play without a session leaves the audio engine stopped".
#[test]
fn play_without_a_session_sends_nothing() {
    let mut scene = Scene::new();
    let changes = scene.player.resume();
    assert!(scene.commands().is_empty(), "Play without a session must not reach the engine");
    assert!(changes.is_empty() && !scene.is_playing());
    assert_eq!(scene.player.next_deadline(), None);
}

// Swift: "an unanswered Play gives the audio engine back; an answered one keeps
// it". Play shows nothing by itself, so a Play the engine ignores leaves nothing
// to take back, however long it stays unanswered.
#[test]
fn an_unanswered_play_changes_nothing_and_an_answered_one_starts_the_clock() {
    let mut scene = Scene::playing(&track("first"), 800.0);
    scene.deliver(paused(900.0));
    let changes = scene.player.resume();
    assert_eq!(scene.commands(), [Play]);
    assert!(changes.is_empty());
    scene.advance(400);
    scene.player.tick(scene.now);
    assert!(!scene.is_playing() && !scene.is_loading(), "A Play the engine ignores must leave playback as it was");
    assert_eq!(scene.position(), 900.0);
    assert_eq!(scene.player.next_deadline(), None, "Waiting for the engine must not ask for a timer");

    scene.player.resume();
    scene.deliver(playing(900.0));
    scene.advance(400);
    assert!(scene.is_playing(), "An answered Play must start the clock");
    assert_eq!(scene.position(), 1300.0);
    assert_eq!(scene.commands(), [Play, Play]);
}

// Swift: "an unanswered load gives the audio engine back until playback starts".
#[test]
fn an_unanswered_load_stays_loading_until_playback_starts() {
    let preceding = track("preceding");
    let mut scene = Scene::playing(&track("first"), 800.0);
    scene.deliver(paused(900.0));
    let request = PlayRequest { tracks: Some(vec![preceding.uri.clone()]), ..PlayRequest::default() };
    scene.player.play(request, None, scene.now);
    assert!(scene.is_loading() && !scene.is_playing());
    scene.advance(400);
    scene.player.tick(scene.now);
    assert!(scene.is_loading(), "A slow load is still a load");
    assert_eq!(scene.position(), 0.0);
    assert_eq!(scene.player.next_deadline(), None);
    scene.deliver(playing(0.0));
    assert!(scene.is_playing() && !scene.is_loading(), "A slow load must start the clock when playback begins");
    assert!(scene.commands().is_empty(), "Loading must not send transport commands of its own");
}

// A saved login Spotify turns down must not be tried again on a timer.
#[test]
fn a_refused_saved_login_stops_reconnecting() {
    let mut scene = Scene::connected();
    scene.deliver(CoreEvent::Track(track("first")));
    scene.deliver(playing(800.0));
    scene.deliver(CoreEvent::Disconnected);
    assert!(scene.player.next_deadline().is_some(), "A dropped session is tried again");
    scene.deliver(CoreEvent::LoginFailed { message: "refused by Spotify".into(), refused: true });
    assert_eq!(scene.player.state().session, Session::Failed("refused by Spotify".into()));
    assert!(
        scene.player.state().has_connected,
        "A refused saved login must stop the reconnect loop and ask for a new sign-in"
    );
    assert_eq!(scene.player.next_deadline(), None);
    let starts = scene.starts().len();
    scene.advance(60_000);
    scene.player.tick(scene.now);
    assert_eq!(scene.starts().len(), starts, "Nothing may start the engine again by itself");
}
