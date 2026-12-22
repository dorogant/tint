//! A mix, over a made-up service that suggests its songs: what it starts from,
//! what it asks of whatever plays, and what its page shows.

use super::here::{CONNECTED, Deck, chosen, finds, open_gate, shown, song};
use super::*;
use crate::account::Live;
use std::collections::HashMap;
use tint_mix::{Catalog, Failure, Features, Song};
use tint_player::CoreEvent;
use tint_ui::app::Backend;
use tint_ui::mix::{Action, Ending, Length, Mix, Mood, Origin, Problem, Recipe, SHOWN, Source, Stage};
use tint_ui::model::Track;

/// Suggests ninety songs at a time, named after the request and their place in
/// its answer. Every second one is sad and the rest are happy.
#[derive(Default)]
pub(super) struct Neighbours {
    /// The songs each request was made from.
    asked: Mutex<Vec<Vec<String>>>,
    /// Answers are held back until this is opened.
    hold: Option<Gate>,
}

const LONG: i64 = 200_000;

impl Catalog for Neighbours {
    fn recommendations(&self, seeds: &[String], _: Option<f64>, _: Option<f64>) -> Result<Vec<Song>, Failure> {
        let batch = {
            let mut asked = self.asked.lock().unwrap();
            asked.push(seeds.to_vec());
            asked.len()
        };
        if let Some(hold) = &self.hold {
            hold.wait();
        }
        Ok((0..90)
            .map(|place| {
                let title = format!("Near{batch}x{place:02}");
                Song { id: id(&title), artists: vec![format!("By{title}")], title, duration_ms: LONG }
            })
            .collect())
    }

    fn features(&self, ids: &[String]) -> Result<HashMap<String, Features>, Failure> {
        Ok(ids.iter().map(|id| (id.clone(), Features::new(if happy(id) { 0.9 } else { 0.1 }, 0.5))).collect())
    }
}

fn happy(id: &str) -> bool {
    id.ends_with(['1', '3', '5', '7', '9'])
}

fn names(tracks: &[Track]) -> Vec<&str> {
    tracks.iter().map(|track| track.name.as_str()).collect()
}

fn queued(host: &Host) -> Vec<String> {
    host.state.mix.queued.iter().map(|track| format!("queue {}", track.uri)).collect()
}

/// A session that plays on this computer.
fn here(neighbours: Arc<Neighbours>, api: impl Fn(&Request) -> Option<Reply> + Send + Sync + 'static, vault: Vault) -> (Host, Arc<Deck>) {
    let deck = Arc::new(Deck::default());
    let mut host = Host::among(neighbours, api, chosen(), finds(&deck, Some("a-key"), Vault::default(), open_gate()), vault);
    host.until("the engine is started", |_| !deck.told().is_empty());
    deck.says(CONNECTED);
    host.until("the bar is the engine's", |host| host.session.plays_here());
    deck.told();
    (host, deck)
}

/// Makes a mix and lets the engine play its first song.
fn running(host: &mut Host, deck: &Deck) {
    host.send(Intent::Mix(Action::Create));
    host.until("the first song is sent", |host| host.state.mix.stage == Stage::Starting);
    deck.plays(shown(host).unwrap());
    host.until("it plays", |host| host.state.mix.stage == Stage::Running);
}

#[test]
fn a_mix_plays_here_with_two_songs_in_the_queue_and_its_page_closed() {
    let gate = Gate::default();
    let neighbours = Arc::new(Neighbours { hold: Some(gate.clone()), ..Neighbours::default() });
    let (mut host, deck) = here(neighbours.clone(), |_| None, Vault::default());
    deck.plays("Voyager");
    host.until("the song before it", |host| shown(host) == Some("Voyager"));
    host.send(Intent::Mix(Action::Create));
    assert_eq!(host.state.mix.stage, Stage::Choosing);
    gate.open();
    host.until("the first song is sent", |host| host.state.mix.stage == Stage::Starting);
    // Nothing was ever played in Tint here, so it starts from what Spotify says was.
    assert_eq!(host.state.mix.origin, Some(Origin::RecentlyPlayed));
    assert!(neighbours.asked.lock().unwrap()[0].contains(&id("Aerodynamic")));
    let first = shown(&host).unwrap().to_owned();
    assert_eq!(deck.told(), [format!("load - 1 {} None", song_uri(&first))]);

    // The song from before is still the one that plays, and that doesn't end it.
    host.until("another look", |_| true);
    assert_eq!(host.state.mix.stage, Stage::Starting);
    deck.plays(&first);
    host.until("it plays", |host| host.state.mix.stage == Stage::Running);
    let mix = &host.state.mix;
    assert_eq!((names(mix.current.as_slice()), mix.queued.len()), (vec![first.as_str()], 2));
    assert!(!mix.upcoming.is_empty());
    assert_eq!(deck.told(), queued(&host));

    let next = mix.queued[0].name.clone();
    deck.plays(&next);
    host.until("the next one", |host| shown(host) == Some(next.as_str()));
    let mix = &host.state.mix;
    assert_eq!((names(mix.current.as_slice()), mix.queued.len(), mix.played_ms), (vec![next.as_str()], 2, LONG as f64));
    assert_eq!(deck.told(), queued(&host)[1..]);
    // Nobody looks, so no song was looked up for its cover.
    assert!(!host.lines().iter().any(|line| line.starts_with("GET /v1/tracks/")));
}

#[test]
fn something_else_that_plays_ends_a_mix_and_stopping_one_leaves_the_music() {
    let (mut host, deck) = here(Arc::default(), |_| None, Vault::default());
    running(&mut host, &deck);
    host.send(Intent::Play(Play::Track(song("Voyager"))));
    assert_eq!(host.state.mix.stage, Stage::Running, "until it is heard, it is only asked for");
    deck.told();
    deck.plays("Voyager");
    host.until("the mix lets go", |host| host.state.mix.stage == Stage::Idle);
    assert_eq!(host.state.mix, Mix { ending: Some(Ending::Replaced), ..Mix::default() });

    running(&mut host, &deck);
    assert_eq!(host.state.mix.ending, None);
    let on = shown(&host).unwrap().to_owned();
    deck.told();
    host.send(Intent::Mix(Action::Stop));
    assert_eq!(host.state.mix, Mix::default());
    assert_eq!((shown(&host), host.state.player.transport.playback), (Some(on.as_str()), Playback::Playing));
    deck.plays("Aerodynamic");
    host.until("what comes after", |host| shown(host) == Some("Aerodynamic"));
    assert_eq!(deck.told(), Vec::<String>::new(), "a mix that is over queues nothing");
}

/// Only what Spotify doesn't hold can change.
#[test]
fn a_change_of_mind_and_a_song_taken_out_change_what_comes_next() {
    let (mut host, deck) = here(Arc::default(), |_| None, Vault::default());
    running(&mut host, &deck);
    let held = host.state.mix.queued.clone();
    let recipe = Recipe { mood: Mood::Happy, ..Recipe::default() };
    host.send(Intent::Mix(Action::Steer(recipe)));
    assert_eq!(host.state.mix.recipe, recipe);
    host.until("only happy songs", |host| {
        let mix = &host.state.mix;
        !mix.searching && !mix.upcoming.is_empty() && mix.upcoming.iter().all(|track| happy(&track.uri))
    });
    assert_eq!(host.state.mix.queued, held);
    assert_eq!(host.state.settings.mix, Recipe::default(), "the questions keep their answers");
    let out = host.state.mix.upcoming[1].uri.clone();
    host.send(Intent::Mix(Action::Remove(out.clone())));
    assert!(host.state.mix.upcoming.iter().all(|track| track.uri != out));
}

/// The songs a mix finds are known by name alone. Spotify is asked for the rest
/// of the ones in sight, and of no others.
#[test]
fn the_songs_in_sight_are_looked_up_for_their_covers() {
    let (mut host, deck) = here(
        Arc::default(),
        |request| request.path.strip_prefix("/v1/tracks/").and_then(|id| Reply::json(track(id.trim_start_matches('0'), "Somebody", "Somewhere"))),
        Vault::default(),
    );
    running(&mut host, &deck);
    assert_eq!(host.state.mix.current.as_ref().unwrap().art, None);
    host.state.nav.push(Route::Mix);
    host.show(Route::Mix);
    let sight = 1 + 2 + SHOWN;
    let covered = |mix: &Mix| mix.current.iter().chain(&mix.queued).chain(&mix.upcoming).filter(|track| track.art.is_some()).count();
    host.until("their covers", |host| covered(&host.state.mix) == sight);
    let current = host.state.mix.current.as_ref().unwrap();
    assert_eq!((current.name.as_str(), current.artist_line().as_str()), (shown(&host).unwrap(), "Somebody"));
    assert_eq!(host.lines().iter().filter(|line| line.starts_with("GET /v1/tracks/")).count(), sight);
}

#[test]
fn a_mix_starts_from_what_was_played_here_and_leaves_out_what_was_heard() {
    let folder = std::env::temp_dir().join(format!("tint-rune-mix-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let vault = Vault::at(folder.clone());
    let history = Keeper::new(vault.clone());
    let now = tint_history::now();
    let play = |name: &str, ago: f64| tint_history::Play {
        uri: song_uri(name),
        name: name.into(),
        artists: vec!["Somebody".into()],
        artist_uris: Vec::new(),
        album: None,
        cover: None,
        duration_ms: LONG,
        played_at: now - ago,
        listened_seconds: 100,
    };
    // The first ninety suggestions were all heard some time last year.
    (0..90).for_each(|place| history.keep(play(&format!("Near1x{place:02}"), 300.0 * 86_400.0)));
    let days = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday"];
    days.iter().enumerate().for_each(|(ago, name)| history.keep(play(name, (ago + 1) as f64 * 86_400.0)));
    history.flush();

    let neighbours = Arc::new(Neighbours::default());
    let (mut host, _deck) = here(neighbours.clone(), |_| None, vault);
    host.state.settings.mix.source = Source::Week;
    host.send(Intent::Mix(Action::Create));
    host.until("the first song is sent", |host| host.state.mix.stage == Stage::Starting);
    assert_eq!(host.state.mix.origin, None, "it started from what it was asked to");
    assert!(neighbours.asked.lock().unwrap()[0].iter().all(|seed| days.iter().any(|day| *seed == id(day))));
    assert!(shown(&host).unwrap().starts_with("Near2x"), "{:?}", shown(&host));
    assert!(names(&host.state.mix.upcoming).iter().all(|name| !name.starts_with("Near1x")));
    drop(host);
    let _ = std::fs::remove_dir_all(&folder);
}

/// What the desk plays, as Spotify would say it.
#[derive(Clone, Default)]
struct Desk {
    /// The song it was told to play, and whether that has ended.
    on: Arc<Mutex<(Option<String>, bool)>>,
    refuses: Arc<AtomicBool>,
    /// How many more songs for its queue Spotify is too busy to take.
    busy: Arc<AtomicUsize>,
}

impl Desk {
    fn answer(&self, request: &Request) -> Option<Reply> {
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/v1/me/player/devices") => devices(&[device("desk", true, false)]),
            ("PUT", "/v1/me/player/play") if self.refuses.load(Ordering::SeqCst) => Reply::status(403),
            ("PUT", "/v1/me/player/play") => {
                self.on.lock().unwrap().0 = request.json()["uris"][0].as_str().map(str::to_owned);
                Reply::empty()
            }
            ("POST", "/v1/me/player/queue") if self.busy.load(Ordering::SeqCst) > 0 => {
                self.busy.fetch_sub(1, Ordering::SeqCst);
                Reply::status(503)
            }
            ("GET", "/v1/me/player") => {
                let (on, ended) = self.on.lock().unwrap().clone();
                let name = on?.rsplit(':').next().unwrap().trim_start_matches('0').to_owned();
                // One that has ended stands at its start, paused.
                playing(&track(&name, "Somebody", "Somewhere").replace("215000", "200000"), !ended, if ended { 0 } else { 1_000 })
            }
            _ => None,
        }
    }

    fn plays(&self, uri: &str) {
        self.on.lock().unwrap().0 = Some(uri.to_owned());
    }
}

fn elsewhere(desk: &Desk) -> Host {
    let desk = desk.clone();
    Host::open(move |request| desk.answer(request), State::default(), Arc::new(|_, _, _| Err(Missing::Engine)), Vault::default())
}

#[test]
fn a_mix_plays_on_another_device_to_its_end() {
    let desk = Desk::default();
    let mut host = elsewhere(&desk);
    host.state.settings.mix.length = Length::HalfHour;
    host.send(Intent::Mix(Action::Create));
    host.until("the first song is sent", |host| host.to("PUT", "/v1/me/player/play").len() == 1);
    host.until("Spotify has taken it", Host::settled);
    assert_eq!(host.state.mix.stage, Stage::Starting);
    host.state.now += 1.0;
    host.until("it plays", |host| host.state.mix.stage == Stage::Running);
    let first = song_uri(shown(&host).unwrap());
    assert_eq!(host.to("PUT", "/v1/me/player/play")[0].json()["uris"], serde_json::json!([first]));
    host.until("two songs are in its queue", |host| host.to("POST", "/v1/me/player/queue").len() == 2);
    let ahead: Vec<_> = host.to("POST", "/v1/me/player/queue").iter().map(|sent| (sent.param("device_id").unwrap().to_owned(), sent.param("uri").unwrap().to_owned())).collect();
    assert_eq!(ahead, host.state.mix.queued.iter().map(|track| ("desk".to_owned(), track.uri.clone())).collect::<Vec<_>>());

    // Half an hour of songs of three minutes and twenty seconds.
    let mut played = 1;
    while let Some(next) = host.state.mix.queued.first().map(|track| track.uri.clone()) {
        host.until("the queue is sent", Host::settled);
        desk.plays(&next);
        host.state.now += 200.0;
        host.until("the next song", |host| host.state.mix.current.as_ref().is_some_and(|track| track.uri == next));
        played += 1;
    }
    assert_eq!(played, 9);
    assert!(host.state.mix.whole);
    host.until("nothing is on its way", Host::settled);
    desk.on.lock().unwrap().1 = true;
    host.state.now += 200.0;
    host.until("the end", |host| host.state.mix.stage == Stage::Idle);
    assert_eq!(host.state.mix.ending, Some(Ending::Complete));
}

/// Spotify holds two songs of a mix and gets the next as each one starts. Only a look at
/// the player says that one has, whether or not anybody sees the window.
#[test]
fn a_mix_on_another_device_goes_on_with_the_window_out_of_view() {
    let desk = Desk::default();
    let mut host = elsewhere(&desk);
    host.send(Intent::Mix(Action::Create));
    host.until("the first song is sent", |host| host.to("PUT", "/v1/me/player/play").len() == 1);
    host.until("Spotify has taken it", Host::settled);
    host.state.now += 1.0;
    host.until("it plays", |host| host.state.mix.stage == Stage::Running);
    host.until("two songs are in its queue", |host| host.to("POST", "/v1/me/player/queue").len() == 2 && host.settled());

    host.state.visible = false;
    for played in 1..=4 {
        let next = host.state.mix.queued[0].uri.clone();
        desk.plays(&next);
        host.session.poll(&mut host.state);
        host.state.now = host.session.wake_at().expect("a look at what plays");
        host.until("the next song", |host| host.state.mix.current.as_ref().is_some_and(|track| track.uri == next));
        host.until("another in the queue", |host| host.to("POST", "/v1/me/player/queue").len() == 2 + played && host.settled());
    }
    // Nobody watches the seconds go by: past the two looks that follow a command there is one a minute.
    let mut looks = host.to("GET", "/v1/me/player").len();
    for _ in 0..2 {
        looks += 1;
        host.state.now = host.session.wake_at().unwrap();
        host.until("a look", |host| host.to("GET", "/v1/me/player").len() == looks && host.settled());
    }
    assert_eq!(host.session.wake_at(), Some(host.state.now + 60.0));
    // Whoever comes back sees what plays now, and a mix that is over needs no looks.
    host.state.visible = true;
    host.until("a look on return", |host| host.to("GET", "/v1/me/player").len() == looks + 1 && host.settled());
    host.state.visible = false;
    host.send(Intent::Mix(Action::Stop));
    host.session.poll(&mut host.state);
    assert_eq!(host.session.wake_at(), None);
}

/// What the desk's queue was sent.
fn queue(host: &Host) -> Vec<String> {
    host.to("POST", "/v1/me/player/queue").iter().map(|sent| sent.param("uri").unwrap().to_owned()).collect()
}

/// A mix that begins on the desk while Spotify is too busy for so many songs of its queue.
/// The first two go out together: without them the desk would stop after the one it plays.
fn turned_away(desk: &Desk, times: usize) -> Host {
    desk.busy.store(times, Ordering::SeqCst);
    let mut host = elsewhere(desk);
    host.send(Intent::Mix(Action::Create));
    host.until("the first song is sent", |host| host.to("PUT", "/v1/me/player/play").len() == 1);
    host.until("Spotify has taken it", Host::settled);
    host.state.now += 1.0;
    host.until("two songs are refused", |host| queue(host).len() == 2 && host.settled());
    host
}

#[test]
fn a_mix_sends_the_songs_again_that_spotify_was_too_busy_to_queue() {
    let mut host = turned_away(&Desk::default(), 3);
    host.state.now += 5.0;
    host.until("both are sent again", |host| queue(host).len() == 4 && host.settled());
    host.state.now += 5.0;
    host.until("the one that was refused again", |host| queue(host).len() == 5 && host.settled());
    let [first, second] = [0, 1].map(|at| host.state.mix.queued[at].uri.clone());
    assert_eq!(queue(&host), [&first, &second, &first, &second, &first].map(String::clone));
    assert_eq!(host.message(), None, "there is nothing the listener could do about it");
    // It has both now, and isn't sent them once more.
    let looks = host.to("GET", "/v1/me/player").len();
    host.state.now = host.session.wake_at().unwrap();
    host.until("a look", |host| host.to("GET", "/v1/me/player").len() == looks + 1 && host.settled());
    assert_eq!(queue(&host).len(), 5);
}

#[test]
fn a_song_the_mix_still_owes_a_device_isnt_put_behind_what_the_listener_plays_there_next() {
    let desk = Desk::default();
    let mut host = turned_away(&desk, 2);
    desk.plays(&song_uri("Another"));
    host.state.now += 5.0;
    host.until("the mix is over", |host| host.state.mix.stage == Stage::Idle && host.settled());
    assert_eq!((host.state.mix.ending, queue(&host).len()), (Some(Ending::Replaced), 2));
}

#[test]
fn a_first_song_that_is_refused_ends_the_mix_and_says_so_until_the_next() {
    let desk = Desk::default();
    desk.refuses.store(true, Ordering::SeqCst);
    let mut host = elsewhere(&desk);
    host.send(Intent::Mix(Action::Create));
    host.until("the refusal", |host| host.state.mix.problem.is_some());
    assert_eq!(host.state.mix, Mix { problem: Some(Problem::CannotPlay), ..Mix::default() });
    assert!(host.message().is_some_and(|words| words.contains("Premium")), "{:?}", host.message());
    desk.refuses.store(false, Ordering::SeqCst);
    host.send(Intent::Mix(Action::Create));
    assert_eq!((host.state.mix.stage, host.state.mix.problem), (Stage::Choosing, None));
}

#[test]
fn a_mix_that_played_here_to_its_end_says_so_and_signing_out_forgets_it() {
    let (mut host, deck) = here(Arc::default(), |_| None, Vault::default());
    host.state.settings.mix.length = Length::HalfHour;
    running(&mut host, &deck);
    while let Some(next) = host.state.mix.queued.first().map(|track| track.name.clone()) {
        deck.plays(&next);
        host.until("the next song", |host| host.state.mix.current.as_ref().is_some_and(|track| track.name == next));
    }
    deck.says(CoreEvent::Paused { position_ms: LONG as f64 - 400.0 });
    host.until("the end", |host| host.state.mix.stage == Stage::Idle);
    assert_eq!(host.state.mix.ending, Some(Ending::Complete));

    let Host { spotify: _spotify, session, mut state, .. } = host;
    let mut live = Live::over(session, Vault::default(), waker().0);
    live.send(&mut state, Intent::DisconnectAccount);
    assert_eq!(state.mix, Mix::default());
}
