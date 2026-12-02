//! The real `SoloistBackend` as the player's engine. Soloist itself is never
//! started here: a backend that hasn't been started is a socket that isn't there,
//! which is enough to see that the adapter passes calls through and answers.
//!
//! Nothing in this file may call `connect_soloist`, `restore_session` with a key,
//! `log_in`, `reconnect_playback`, `tick` or `log_out` on a player over a real
//! backend: the first five launch Soloist, the last deletes its data folder.

use std::sync::Arc;
use std::time::Instant;

use tint_player::{Changes, CoreEvent, DEFAULT_VOLUME, Engine, PlayRequest, Player, PlayerError, soloist_echo};
use tint_soloist::protocol::{self, State};
use tint_soloist::{SoloistBackend, SoloistConfig};

// `soloist_echo` repeats arithmetic that is private to tint-soloist. This holds
// it to the real thing: the volume Soloist is sent, read back as Soloist says it.
#[test]
fn the_echo_is_what_soloists_protocol_reports_back() {
    let reported: Vec<u16> = (0..=100)
        .map(|percent| {
            let message = format!(r#"{{"type":"volume_changed","volume":{percent}}}"#);
            let decoded = protocol::decode(message.as_bytes(), &mut State::default(), 0.0);
            match decoded.events.as_slice() {
                [CoreEvent::Volume { volume }] => *volume,
                other => panic!("volume_changed must decode to one volume event, not {other:?}"),
            }
        })
        .collect();
    for volume in 0..=u16::MAX {
        assert_eq!(soloist_echo(volume), reported[usize::from(protocol::percent(volume))], "sent {volume}");
    }
    assert_eq!(soloist_echo(46202), 45875);
}

#[test]
fn a_backend_without_soloist_takes_no_load_and_keeps_its_echo() {
    let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let (backend, _events) = SoloistBackend::with_runtime(SoloistConfig::default(), runtime.handle().clone());
    let backend = Arc::new(backend);
    let now = Instant::now();
    // Shared, as the app shares it with the audio tap.
    let mut player = Player::new(backend.clone(), DEFAULT_VOLUME, now);
    assert_eq!(backend.process_id(), None);

    // The player believes in a session the backend doesn't have.
    player.apply(CoreEvent::Connected { username: "Synthetic listener".into() }, now);
    let request = PlayRequest { context_uri: Some("spotify:album:synthetic".into()), ..PlayRequest::default() };
    assert_eq!(player.play(request, None, now), Changes::ERROR);
    assert_eq!(player.state().last_error, Some(PlayerError::CouldntStartPlayback));
    player.dismiss_error();
    assert_eq!(player.add_to_queue("spotify:track:synthetic"), Changes::ERROR);
    assert_eq!(player.state().last_error, Some(PlayerError::CouldntAddToQueue));

    // Commands with nobody to hear them are dropped, as on the Mac.
    player.resume();
    player.pause(now);
    player.next();
    player.previous(now);
    player.seek(1000.0, now);
    player.toggle_shuffle();
    player.cycle_repeat();

    player.set_volume(0.705);
    assert_eq!(player.apply(CoreEvent::Volume { volume: 45875 }, now), Changes::NONE);
    assert_eq!(player.state().volume, 0.705);
}

#[test]
fn borrowed_and_shared_engines_are_engines() {
    fn engine<E: Engine>() {}
    engine::<SoloistBackend>();
    engine::<&SoloistBackend>();
    engine::<Arc<SoloistBackend>>();
    engine::<Arc<dyn Engine>>();
    engine::<&dyn Engine>();
}
