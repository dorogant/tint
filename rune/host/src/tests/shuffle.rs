//! What shuffle has to choose from. Spotify mixes what it was started with, so a start with a part of a list is a
//! shuffle of that part: a song pressed in Queue was once started with the twenty that Queue shows.

use super::ahead::look;
use super::here::{CONNECTED, started};
use super::*;
use std::collections::HashSet;
use tint_player::CoreEvent;
use tint_ui::model::ConnectSection;

const LONG: usize = 1_000;

fn name(place: usize) -> String {
    format!("T{place}")
}

/// Where in the list the song at `uri` is.
fn place(uri: &str) -> usize {
    uri.rsplit('T').next().unwrap().parse().unwrap()
}

fn song(place: usize) -> tint_ui::model::Track {
    tune(&song_uri(&name(place)))
}

/// A phone that plays `context` shuffled, a thousand liked songs, and a playlist of as many.
fn account(context: Option<String>, on: bool) -> impl Fn(&Request) -> Option<Reply> + Send + Sync + 'static {
    move |request| {
        let long = |place: usize| track(&name(place), "DaftPunk", "Discovery");
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/v1/me/tracks") => slice(request, LONG, 50, |place| format!(r#"{{"added_at":"2026-01-01T00:00:00Z","track":{}}}"#, long(place))),
            ("GET", path) if path == format!("/v1/playlists/{}/items", id("Mine")) => {
                slice(request, LONG, 100, |place| format!(r#"{{"added_at":"2026-01-01T00:00:00Z","item":{}}}"#, long(place)))
            }
            ("GET", "/v1/me/player") => {
                let reply = playing(&long(3), true, 12_000)?;
                let from = context.as_ref().map_or("null".into(), |uri| format!(r#"{{"type":"playlist","uri":"{uri}"}}"#));
                let body = reply.body.replace(r#""shuffle_state":false"#, &format!(r#""shuffle_state":{on},"context":{from}"#));
                Some(Reply { body, ..reply })
            }
            ("GET", "/v1/me/player/devices") => devices(&[device("desk", true, false)]),
            ("GET", "/v1/me/player/queue") => queue(&name(3), &["T700", "T40", "T901"]),
            _ => None,
        }
    }
}

fn mine() -> String {
    format!("spotify:playlist:{}", id("Mine"))
}

/// The start that `intent` leads to.
fn starts(host: &mut Host, intent: Intent) -> serde_json::Value {
    let before = host.to("PUT", "/v1/me/player/play").len();
    host.send(intent);
    host.until("it starts", |host| host.to("PUT", "/v1/me/player/play").len() > before && host.settled());
    host.to("PUT", "/v1/me/player/play")[before].json()
}

fn with_queue(context: Option<String>, on: bool) -> Host {
    let mut host = Host::start(account(context, on));
    host.until("the song", |host| host.state.player.track.is_some() && host.settled());
    host.state.toolbar.open = Some(ConnectSection::Queue);
    host.until("the queue", |host| host.state.connect.queue.len() == 3 && !host.state.connect.loading);
    host
}

/// The songs of a start, each once, and the first of them.
fn pool(start: &serde_json::Value) -> (Vec<usize>, usize) {
    let songs: Vec<usize> = start["uris"].as_array().expect("a list").iter().map(|uri| place(uri.as_str().unwrap())).collect();
    assert_eq!(songs.iter().collect::<HashSet<_>>().len(), songs.len(), "a song twice");
    let first = songs[start["offset"]["position"].as_u64().unwrap() as usize];
    (songs, first)
}

/// Of the songs from all over a list of a thousand, and not the ones round the first.
fn from_all_over(songs: &[usize]) {
    assert_eq!(songs.len(), 200);
    for part in 0..4 {
        let here = songs.iter().filter(|place| **place / 250 == part).count();
        assert!(here > 20, "{here} of the 200 are from part {part}: {songs:?}");
    }
}

#[test]
fn a_song_pressed_in_the_queue_goes_on_in_its_whole_playlist() {
    for on in [true, false] {
        let mut host = with_queue(Some(mine()), on);
        let start = starts(&mut host, Intent::PlayQueued { position: 0 });
        assert_eq!(start, serde_json::json!({ "context_uri": mine(), "offset": { "uri": song_uri("T700") } }), "shuffle: {on}");
    }
}

#[test]
fn it_does_on_this_computer_too() {
    let api = account(None, false);
    let (deck, mut host) = started(api);
    deck.says(CONNECTED);
    host.until("the bar is the engine's", |host| !host.state.connect.remote);
    host.send(Intent::Play(Play::Context { uri: mine(), shuffled: true }));
    deck.says(CoreEvent::Shuffle { shuffle: true });
    deck.plays("T3");
    host.until("it plays", |host| host.state.player.transport.playback == Playback::Playing);
    host.state.toolbar.open = Some(ConnectSection::Queue);
    host.until("the queue", |host| host.state.connect.queue.len() == 3 && !host.state.connect.loading);
    deck.told();
    // With the three of Queue, for should Spotify refuse the list.
    host.send(Intent::PlayQueued { position: 0 });
    assert_eq!(deck.told(), [format!("load {} 3 {} None", mine(), song_uri("T700"))]);
}

/// Somebody put it there by hand: its list doesn't have it, and Spotify couldn't start that at it.
#[test]
fn a_song_that_was_put_in_the_queue_starts_with_what_comes_after_it() {
    let mut host = with_queue(Some(mine()), true);
    host.act(Action::Queue { song: song_uri("T40") });
    let taken = |host: &Host| host.lines().iter().any(|line| line.starts_with("POST"));
    host.until("it is taken", |host| taken(host) && host.settled() && host.state.connect.queue.len() == 3 && !host.state.connect.loading);
    let start = starts(&mut host, Intent::PlayQueued { position: 1 });
    assert_eq!(start, serde_json::json!({ "uris": songs_of(&["T700", "T40", "T901"]), "offset": { "position": 1 } }));
}

/// Spotify goes on with songs of its own after a list, and names the list for them too.
#[test]
fn a_song_its_list_cant_be_started_at_goes_on_with_the_queue() {
    let api = account(Some(mine()), true);
    let mut host = Host::start(move |request| match (request.method.as_str(), request.path.as_str()) {
        ("PUT", "/v1/me/player/play") if request.json().get("context_uri").is_some() => Reply::status(404),
        _ => api(request),
    });
    host.until("the song", |host| host.state.player.track.is_some() && host.settled());
    host.state.toolbar.open = Some(ConnectSection::Queue);
    host.until("the queue", |host| host.state.connect.queue.len() == 3 && !host.state.connect.loading);
    host.send(Intent::PlayQueued { position: 1 });
    let queued = serde_json::json!({ "uris": songs_of(&["T700", "T40", "T901"]), "offset": { "position": 1 } });
    host.until("the queue is started", |host| host.to("PUT", "/v1/me/player/play").last().is_some_and(|start| start.json() == queued));
}

#[test]
fn a_liked_song_starts_with_what_is_here_when_no_more_can_be_read() {
    let api = account(None, true);
    let mut host = Host::start(move |request| match request.path.as_str() {
        "/v1/me/tracks" if request.param("offset").is_some_and(|offset| offset != "0") => Reply::status(500),
        _ => api(request),
    });
    host.until("the song", |host| host.state.player.track.is_some() && host.settled());
    // It can be pressed on Home before its page was ever open.
    let (songs, first) = pool(&starts(&mut host, Intent::Play(Play::InContext { context: Library::SONGS.into(), track: song(7), index: None })));
    assert_eq!((songs, first), ((0..50).collect(), 7));
}

#[test]
fn a_liked_song_picked_with_shuffle_on_is_mixed_with_all_of_them() {
    let mut host = Host::start(account(None, true));
    host.until("the song", |host| host.state.player.track.is_some() && host.settled());
    host.show(Route::Songs);
    host.rest();
    let play = || Intent::Play(Play::InContext { context: Library::SONGS.into(), track: song(7), index: Some(7) });
    let mut seen = HashSet::new();
    for _ in 0..6 {
        let (songs, first) = pool(&starts(&mut host, play()));
        assert_eq!((songs.len(), first), (200, 7));
        seen.extend(songs);
    }
    // Only the first fifty have been read for the page. Every start reads a little more, from anywhere.
    let far = (0..4).map(|part| seen.iter().filter(|place| **place / 250 == part).count()).collect::<Vec<_>>();
    assert!(seen.len() > 500 && far.iter().all(|part| *part > 50), "{far:?}");
    assert!(host.collection(Library::SONGS).unwrap().entries.len() < 200, "the page isn't read to its end for it");
}

#[test]
fn without_shuffle_a_liked_song_is_followed_by_the_next_ones() {
    let mut host = Host::start(account(None, false));
    host.until("the song", |host| host.state.player.track.is_some() && host.settled());
    host.show(Route::Songs);
    host.rest();
    let (songs, first) = pool(&starts(&mut host, Intent::Play(Play::InContext { context: Library::SONGS.into(), track: song(7), index: Some(7) })));
    assert_eq!((songs, first), ((0..50).collect(), 7));
}

#[test]
fn a_song_of_a_sorted_list_is_mixed_with_all_of_that() {
    for on in [true, false] {
        let mut host = Host::start(account(None, on));
        host.until("the song", |host| host.state.player.track.is_some() && host.settled());
        let songs = (0..LONG).map(|place| song_uri(&name(place))).collect();
        let (songs, first) = pool(&starts(&mut host, Intent::Play(Play::Among { page: mine(), songs, at: 500, track: song(500) })));
        assert_eq!(first, 500);
        // In the list's order, for when shuffle is turned off.
        assert!(songs.is_sorted());
        if on { from_all_over(&songs) } else { assert_eq!(songs, (450..650).collect::<Vec<_>>()) }
    }
}

/// A page's Shuffle ends with its list: a song picked elsewhere goes in order, with the ones after it.
#[test]
fn a_song_that_ends_a_pages_shuffle_isnt_picked_for_one() {
    let mut host = Host::start(account(None, false));
    host.until("the song", |host| host.state.player.track.is_some() && host.settled());
    host.send(Intent::Play(Play::Context { uri: mine(), shuffled: true }));
    assert_eq!(host.state.player.transport.shuffle, Some(true));
    let songs = (0..LONG).map(|place| song_uri(&name(place))).collect();
    host.until("it is sent", |host| host.to("PUT", "/v1/me/player/play").len() == 1);
    host.state.player.transport.shuffle = Some(true);
    host.send(Intent::Play(Play::Among { page: format!("spotify:playlist:{}", id("Radar")), songs, at: 500, track: song(500) }));
    host.until("the second", |host| host.to("PUT", "/v1/me/player/play").len() == 2);
    let (songs, _) = pool(&host.to("PUT", "/v1/me/player/play")[1].json());
    assert_eq!(songs, (450..650).collect::<Vec<_>>());
}

/// A phone that plays the song it was last started at, a minute in, and shuffles as it is told to. Spotify says
/// what an album or a playlist is called that plays, and of a list of songs nothing.
#[derive(Default)]
struct Phone {
    on: AtomicBool,
    paused: AtomicBool,
    song: Mutex<Option<(usize, Option<String>)>>,
}

impl Phone {
    fn host(self: &Arc<Phone>) -> Host {
        let (phone, lists) = (self.clone(), account(None, false));
        let mut host = Host::start(move |request| {
            let now = Ordering::SeqCst;
            match (request.method.as_str(), request.path.as_str()) {
                ("PUT", "/v1/me/player/shuffle") => phone.on.store(request.param("state") == Some("true"), now),
                ("PUT", "/v1/me/player/play") if !request.body.is_empty() => {
                    let start = request.json();
                    let context = start["context_uri"].as_str().map(str::to_owned);
                    let song = context.as_ref().map_or_else(|| pool(&start).1, |_| place(start["offset"]["uri"].as_str().unwrap()));
                    *phone.song.lock().unwrap() = Some((song, context));
                    phone.paused.store(false, now);
                }
                ("PUT", "/v1/me/player/play") => phone.paused.store(false, now),
                ("PUT", "/v1/me/player/pause") => phone.paused.store(true, now),
                ("GET", "/v1/me/player") => {
                    let (song, context) = phone.song.lock().unwrap().clone().unwrap_or((3, None));
                    let song = track(&name(song), "DaftPunk", "Discovery");
                    let mut body: Value = serde_json::from_str(&playing(&song, !phone.paused.load(now), 60_000)?.body).unwrap();
                    body["shuffle_state"] = phone.on.load(now).into();
                    body["context"] = context.map_or(Value::Null, |uri| serde_json::json!({ "type": "playlist", "uri": uri }));
                    return Reply::json(body.to_string());
                }
                _ => return lists(request),
            }
            None
        });
        host.until("the song", |host| host.state.player.track.is_some() && host.settled());
        host
    }
}

/// Starts it, and waits until the bar has it from Spotify.
fn picks(host: &mut Host, play: Play) {
    let song = play.song().unwrap().uri.clone();
    starts(host, Intent::Play(play));
    look(host);
    host.until("it plays", |host| host.state.player.transport.playback == Playback::Playing && host.settled());
    assert_eq!(host.state.player.track.as_ref().unwrap().uri, song);
}

fn liked(at: usize) -> Play {
    Play::InContext { context: Library::SONGS.into(), track: song(at), index: Some(at) }
}

fn press(host: &mut Host) {
    host.send(Intent::Transport(Command::Shuffle));
    host.rest();
    look(host);
    host.rest();
}

fn begun(host: &Host) -> Vec<Value> {
    host.to("PUT", "/v1/me/player/play").iter().filter(|start| !start.body.is_empty()).map(Request::json).collect()
}

/// What a friend of the owner's did: a song in Liked Songs, and then shuffle at the bar.
#[test]
fn shuffle_turned_on_while_liked_songs_play_mixes_all_of_them_and_the_song_goes_on() {
    let phone = Arc::new(Phone::default());
    let mut host = phone.host();
    host.show(Route::Songs);
    host.rest();
    picks(&mut host, liked(7));
    let generation = host.state.player.generation;
    press(&mut host);
    let starts = begun(&host);
    assert_eq!(starts.len(), 2);
    let (songs, first) = pool(&starts[1]);
    assert_eq!((songs.len(), first), (200, 7));
    assert!(songs.iter().filter(|place| **place >= 50).count() > 100, "{songs:?}");
    assert!((60_000..70_000).contains(&starts[1]["position_ms"].as_u64().unwrap()), "{}", starts[1]["position_ms"]);
    assert_eq!((host.state.player.generation, host.state.player.transport.shuffle), (generation, Some(true)), "it is the same song");
    // Off and on again there is nothing to send: those were from all of them.
    press(&mut host);
    press(&mut host);
    assert_eq!((host.state.player.transport.shuffle, begun(&host).len()), (Some(true), 2));
}

#[test]
fn shuffle_turned_on_while_a_sorted_list_plays_mixes_all_of_that() {
    let phone = Arc::new(Phone::default());
    let mut host = phone.host();
    let songs = (0..LONG).map(|place| song_uri(&name(place))).collect();
    picks(&mut host, Play::Among { page: mine(), songs, at: 500, track: song(500) });
    press(&mut host);
    let (songs, first) = pool(&begun(&host)[1]);
    assert_eq!(first, 500);
    from_all_over(&songs);
}

#[test]
fn a_playlist_that_plays_as_a_whole_isnt_started_again_for_shuffle() {
    let phone = Arc::new(Phone::default());
    let mut host = phone.host();
    picks(&mut host, Play::InContext { context: mine(), track: song(7), index: None });
    press(&mut host);
    assert_eq!((host.state.player.transport.shuffle, begun(&host).len()), (Some(true), 1));
}

/// A start plays, and a paused song isn't to sound because shuffle was pressed.
#[test]
fn a_paused_song_is_mixed_with_all_of_them_once_it_plays_again() {
    let phone = Arc::new(Phone::default());
    let mut host = phone.host();
    host.show(Route::Songs);
    host.rest();
    picks(&mut host, liked(7));
    host.send(Intent::Transport(Command::TogglePlayPause));
    host.rest();
    press(&mut host);
    assert_eq!((host.state.player.transport.playback, begun(&host).len()), (Playback::Paused, 1));
    host.send(Intent::Transport(Command::TogglePlayPause));
    host.until("it is mixed", |host| begun(host).len() == 2);
    assert_eq!(pool(&begun(&host)[1]).0.len(), 200);
}

#[test]
fn shuffle_mixes_all_of_liked_songs_on_this_computer_as_well() {
    let (deck, mut host) = started(account(None, false));
    deck.says(CONNECTED);
    host.until("the bar is the engine's", |host| !host.state.connect.remote);
    host.show(Route::Songs);
    host.rest();
    host.send(Intent::Play(liked(7)));
    deck.plays("T7");
    host.until("it plays", |host| host.state.player.transport.playback == Playback::Playing);
    let generation = host.state.player.generation;
    deck.told();
    host.send(Intent::Transport(Command::Shuffle));
    host.until("it is mixed", |_| deck.told.lock().unwrap().len() == 2);
    let told = deck.told();
    assert_eq!(told[0], "shuffle true");
    assert!(told[1].starts_with(&format!("load - 200 {}", song_uri("T7"))), "{told:?}");
    assert_eq!(host.state.player.generation, generation);
}
