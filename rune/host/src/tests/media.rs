//! The keyboard's media keys, over a player that plays nothing and a panel that
//! writes down what it is told.

use super::here::{CONNECTED, Deck, chosen, finds, open_gate};
use super::stats::poll;
use super::*;
use crate::account::Live;
use crate::media::Key;
use crate::media::tests::Paper;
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

    paper.told();
    live.send(&mut state, Intent::DisconnectAccount);
    live.poll(&mut state);
    assert_eq!(paper.told(), ["nothing"]);
}
