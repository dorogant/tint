//! How soon a song's words are asked for: at once after a quiet second, and behind the usual rest
//! for whatever comes in a hurry, so that nothing is asked about songs that are only skipped past.

use super::*;
use crate::lyrics::Words;
use tint_ui::player::Player;

/// Longer than any of these tests waits: what rests first isn't asked for in them.
const FOR_EVER: Duration = Duration::from_secs(600);
/// What `Source::lrclib` rests.
const USUAL: Duration = Duration::from_millis(250);
/// Long enough for a request that didn't rest to arrive.
const MOMENT: Duration = Duration::from_millis(300);

/// LRCLIB, which knows words for every song, and a player whose songs they are looked up for.
struct Listener {
    service: Spotify,
    words: Words,
    player: Player,
    woken: Receiver<()>,
}

impl Listener {
    fn resting(pause: Duration) -> Listener {
        let service = Spotify::start(Arc::new(|request: &Request| match request.path.as_str() {
            "/api/get" => Reply::json(format!(r#"{{"syncedLyrics":"[00:02]{}"}}"#, request.param("track_name").unwrap())),
            _ => None,
        }));
        let (wake, woken) = waker();
        let words = Words::new(Source::local(service.port).resting(pause), wake);
        Listener { service, words, player: Player::default(), woken }
    }

    /// `song` comes on, with no length if `seconds` is 0.
    fn plays(&mut self, song: &str, seconds: f64) {
        self.player.generation += 1;
        self.player.track = Some(named(song, seconds));
        self.words.poll(&mut self.player);
    }

    fn sung(&self) -> Option<&str> {
        match &self.player.lyrics {
            Lyrics::Synced(lines) => lines.first().map(|line| line.text.as_str()),
            _ => None,
        }
    }

    /// Waits for the words of the song that is on.
    fn hears(&mut self, song: &str) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while self.sung() != Some(song) {
            assert!(Instant::now() < deadline, "no words for {song}: {:?}, asked: {:?}", self.player.lyrics, self.asked());
            let _ = self.woken.recv_timeout(Duration::from_millis(20));
            self.words.poll(&mut self.player);
        }
    }

    /// The songs asked for once every request that didn't rest had the time to arrive.
    fn asked_by_now(&mut self) -> Vec<String> {
        std::thread::sleep(MOMENT);
        self.words.poll(&mut self.player);
        self.asked()
    }

    fn asked(&self) -> Vec<String> {
        self.service.requests.lock().unwrap().iter().map(|request| request.param("track_name").unwrap().to_owned()).collect()
    }
}

fn named(song: &str, seconds: f64) -> tint_ui::model::Track {
    let song: tint_web::Track = serde_json::from_str(&track(song, "River", "Night")).unwrap();
    tint_ui::model::Track { duration_ms: seconds * 1000.0, ..catalog::track(&song) }
}

#[test]
fn a_song_that_comes_after_a_quiet_second_has_its_words_looked_up_at_once() {
    let mut listener = Listener::resting(FOR_EVER);
    listener.plays("Orbit", 215.0);
    assert_eq!(listener.player.lyrics, Lyrics::Loading);
    listener.hears("Orbit");
    std::thread::sleep(Duration::from_millis(1050));
    listener.plays("Comet", 215.0);
    listener.hears("Comet");
    assert_eq!(listener.asked(), ["Orbit", "Comet"]);
}

#[test]
fn a_song_straight_after_another_waits_its_turn() {
    let mut listener = Listener::resting(FOR_EVER);
    listener.plays("Orbit", 215.0);
    listener.plays("Comet", 215.0);
    // The first may have been let go before it was asked for.
    assert!(!listener.asked_by_now().contains(&"Comet".into()));
    assert_eq!(listener.player.lyrics, Lyrics::Loading);
}

/// One whose words are here already is skipped past like any other.
#[test]
fn a_song_whose_words_are_kept_ends_the_quiet_too() {
    let mut listener = Listener::resting(FOR_EVER);
    listener.plays("Orbit", 215.0);
    listener.hears("Orbit");
    std::thread::sleep(Duration::from_millis(1050));
    listener.plays("Orbit", 215.0);
    assert_eq!(listener.sung(), Some("Orbit"));
    listener.plays("Comet", 215.0);
    assert_eq!(listener.asked_by_now(), ["Orbit"]);
    assert_eq!(listener.player.lyrics, Lyrics::Loading);
}

#[test]
fn the_words_of_the_song_that_comes_next_are_in_no_hurry() {
    let mut listener = Listener::resting(FOR_EVER);
    listener.words.expect(Some(&named("Comet", 215.0)));
    assert!(listener.asked_by_now().is_empty());
}

/// YouTube Music's page names a song before it knows how long it is. Words found without the
/// length would be shown, taken away and shown again.
#[test]
fn a_song_without_a_length_is_not_asked_for_at_once() {
    let mut listener = Listener::resting(FOR_EVER);
    listener.plays("Orbit", 0.0);
    assert!(listener.asked_by_now().is_empty());
    assert_eq!(listener.player.lyrics, Lyrics::Loading);
}

/// The player names a picked song again once it has it, with its own idea of the length. Asked a
/// second time it would rest first, and the answer to the first question would be let go.
#[test]
fn a_length_told_a_moment_differently_asks_nothing_again() {
    let mut listener = Listener::resting(FOR_EVER);
    listener.plays("Orbit", 215.0);
    listener.plays("Orbit", 215.4);
    listener.hears("Orbit");
    assert_eq!(listener.asked_by_now(), ["Orbit"]);
}

#[test]
fn ten_songs_skipped_past_are_two_questions_at_most() {
    const SONGS: [&str; 10] = ["One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten"];
    for _ in 0..8 {
        let mut listener = Listener::resting(USUAL);
        let mut slowest = Duration::ZERO;
        for (place, song) in SONGS.into_iter().enumerate() {
            let since = Instant::now();
            if place > 0 {
                std::thread::sleep(Duration::from_millis(100));
            }
            listener.plays(song, 215.0);
            slowest = slowest.max(since.elapsed());
        }
        // A machine so busy that a song stayed for the whole rest skipped nothing: once more.
        if slowest >= USUAL {
            continue;
        }
        listener.hears("Ten");
        let asked = listener.asked();
        assert!(asked.len() <= 2 && asked.last().is_some_and(|song| song == "Ten"), "asked: {asked:?}");
        return;
    }
    panic!("this machine is too busy to skip a song in {USUAL:?}");
}

/// `cargo test -p tint-rune -- --ignored --nocapture until_the_words`
#[test]
#[ignore = "a measurement, printed and not judged"]
fn how_long_it_is_until_the_words_of_a_picked_song_are_there() {
    let mut times: Vec<f64> = (0..20).map(|_| {
        let mut listener = Listener::resting(USUAL);
        let since = Instant::now();
        listener.plays("Orbit", 215.0);
        listener.hears("Orbit");
        since.elapsed().as_secs_f64() * 1000.0
    }).collect();
    times.sort_by(f64::total_cmp);
    println!("until the words, in ms: median {:.1}, from {:.1} to {:.1}", times[10], times[0], times[19]);
}
