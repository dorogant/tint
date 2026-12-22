//! What Stats is told: Spotify's ranking of the account, and what was played in
//! Tint on this computer.

use super::here::{CONNECTED, Deck, chosen, finds, open_gate, shown, song};
use super::*;
use crate::account::Live;
use tint_ui::app::Backend;
use tint_ui::settings::Range;
use tint_ui::stats::{Calendar, FixedZone, Own, Period, Stats};

/// Two artists and three songs, the last of them one the account's market lacks.
fn ranked(request: &Request) -> Option<Reply> {
    match request.path.as_str() {
        "/v1/me/top/artists" if request.param("limit") == Some("50") => Reply::json(page(&[artist("AphexTwin"), artist("DaftPunk")], 2, 0, false)),
        "/v1/me/top/tracks" => {
            let missing = track("Gone", "DaftPunk", "Discovery").replacen(r#""is_local":false"#, r#""is_local":false,"is_playable":false"#, 1);
            Reply::json(page(&[track("Windowlicker", "AphexTwin", "WindowlickerEP"), track("Voyager", "DaftPunk", "Discovery"), missing], 3, 0, false))
        }
        _ => None,
    }
}

/// The stretches the two rankings were asked for, artists before songs.
fn asked(host: &Host) -> Vec<String> {
    let ranking = |request: &&Request| request.path == "/v1/me/top/tracks" || request.path == "/v1/me/top/artists" && request.param("limit") == Some("50");
    let requests = host.spotify.requests.lock().unwrap();
    requests.iter().filter(ranking).map(|request| request.param("time_range").unwrap_or_default().to_owned()).collect()
}

fn songs(host: &Host, range: Range) -> Vec<&str> {
    host.state.stats.ranking(range).ready().map_or(Vec::new(), |ranking| ranking.songs.iter().map(|entry| entry.track.name.as_str()).collect())
}

#[test]
fn spotifys_ranking_is_loaded_when_stats_opens_and_again_once_it_is_old() {
    let mut host = Host::start(ranked);
    host.until("the library", |host| host.state.library.home.ready().is_some());
    assert_eq!(asked(&host), Vec::<String>::new(), "nobody has opened Stats");
    host.show(Route::Stats);
    assert_eq!(host.state.stats.ranking(Range::Weeks), &Loadable::Loading);
    host.until("the ranking", |host| host.state.stats.ranking(Range::Weeks).ready().is_some());
    assert_eq!(asked(&host), ["short_term"; 2]);
    let ranking = host.state.stats.ranking(Range::Weeks).ready().unwrap();
    assert_eq!(titles(&ranking.artists.cards), ["AphexTwin", "DaftPunk"]);
    assert_eq!(songs(&host, Range::Weeks), ["Windowlicker", "Voyager", "Gone"]);
    assert_eq!(ranking.songs.iter().map(|entry| (entry.id, entry.track.playable)).collect::<Vec<_>>(), [(0, true), (1, true), (2, false)]);

    // Opened again within the hour it is there; another stretch is asked for once however often it is pressed.
    host.show(Route::Home);
    host.show(Route::Stats);
    host.state.settings.stats_range = Range::Year;
    host.send(Intent::LoadRanking);
    host.send(Intent::LoadRanking);
    host.until("the year", |host| host.state.stats.ranking(Range::Year).ready().is_some());
    assert_eq!(asked(&host), ["short_term", "short_term", "long_term", "long_term"]);

    // The old one stays in view while a new one is on its way.
    host.state.now += 3601.0;
    host.show(Route::Stats);
    assert_eq!(songs(&host, Range::Year).len(), 3);
    host.until("the year again", |host| asked(host).len() == 6);
    assert_eq!(asked(&host)[4..], ["long_term"; 2]);
}

#[test]
fn a_ranking_spotify_refuses_says_so_until_it_is_tried_again_and_never_takes_one_away() {
    let refuses = Arc::new(AtomicBool::new(true));
    let refusing = refuses.clone();
    let mut host = Host::start(move |request| match request.path.as_str() {
        "/v1/me/top/tracks" if refusing.load(Ordering::SeqCst) => Reply::status(500),
        _ => ranked(request),
    });
    host.show(Route::Stats);
    host.until("the refusal", |host| matches!(host.state.stats.ranking(Range::Weeks), Loadable::Failed(_)));
    assert_eq!(host.state.stats.ranking(Range::Weeks), &Loadable::Failed("Spotify returned HTTP 500. Try again.".into()));
    refuses.store(false, Ordering::SeqCst);
    host.send(Intent::LoadRanking);
    assert_eq!(host.state.stats.ranking(Range::Weeks), &Loadable::Loading);
    host.until("the ranking", |host| songs(host, Range::Weeks).len() == 3);

    refuses.store(true, Ordering::SeqCst);
    host.state.now += 3601.0;
    let taken = host.session.taken();
    host.show(Route::Stats);
    host.until("the refusal of a newer one", |host| host.session.taken() > taken);
    assert_eq!(songs(&host, Range::Weeks).len(), 3);
    // And that one is tried again the next time.
    refuses.store(false, Ordering::SeqCst);
    let before = asked(&host).len();
    host.show(Route::Stats);
    host.until("another try", |host| asked(host).len() == before + 2);
}

#[test]
fn a_song_pressed_in_either_list_goes_on_through_the_list() {
    let mut host = Host::start(move |request| match request.path.as_str() {
        "/v1/me/player/devices" => devices(&[device("desk", true, false)]),
        _ => ranked(request),
    });
    host.show(Route::Stats);
    host.until("the ranking", |host| songs(host, Range::Weeks).len() == 3);
    host.send(Intent::Play(Play::InContext { context: Stats::SPOTIFY.into(), track: song("Voyager"), index: Some(1) }));
    host.until("the start", |host| host.to("PUT", "/v1/me/player/play").len() == 1);
    let start = host.to("PUT", "/v1/me/player/play")[0].json();
    // Without the one that can't be played here.
    assert_eq!((&start["uris"], &start["offset"]["position"]), (&serde_json::json!([song_uri("Windowlicker"), song_uri("Voyager")]), &1.into()));

    // One song on YouTube Music's page among those played most: it stays out as well.
    let now = 1_797_789_600.0;
    let play = |uri: String, plays: usize| {
        let line = serde_json::json!({ "uri": uri, "name": "Song", "artists": [], "artistURIs": [], "durationMs": 200_000, "playedAt": now - 60.0 * plays as f64, "listenedSeconds": 100 * plays });
        serde_json::from_value::<tint_ui::stats::Play>(line).unwrap()
    };
    let plays = [play(song_uri("Voyager"), 3), play("ytmusic:track:made-up".into(), 2), play(song_uri("Teardrop"), 1)];
    host.state.stats.own = Some(Own::new(&plays, now, Calendar::new(FixedZone(0), 0)));
    assert_eq!(host.state.entries(Stats::OWN).unwrap().len(), 3);
    host.send(Intent::Play(Play::InContext { context: Stats::OWN.into(), track: song("Teardrop"), index: Some(2) }));
    host.until("the start", |host| host.to("PUT", "/v1/me/player/play").len() == 2);
    let start = host.to("PUT", "/v1/me/player/play")[1].json();
    assert_eq!((&start["uris"], &start["offset"]["position"]), (&serde_json::json!([song_uri("Voyager"), song_uri("Teardrop")]), &1.into()));
}

/// Polls the whole backend, as the window's frames do.
pub(super) fn poll(live: &mut Live, state: &mut State, what: &str, done: impl Fn(&State) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(state) {
        assert!(Instant::now() < deadline, "never happened: {what}");
        live.poll(state);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn plays(state: &State) -> Option<usize> {
    state.stats.own.as_ref().map(|own| own.numbers(Period::All).plays as usize)
}

#[test]
fn a_song_played_here_is_kept_and_counted_and_a_night_asleep_is_not() {
    let folder = std::env::temp_dir().join(format!("tint-rune-plays-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let vault = Vault::at(folder.clone());
    let deck = Arc::new(Deck::default());
    let mut host = Host::open(ranked, chosen(), finds(&deck, Some("a-key"), Vault::default(), open_gate()), vault.clone());
    host.until("the engine is started", |_| !deck.told().is_empty());
    deck.says(CONNECTED);
    host.until("the bar is the engine's", |host| host.session.plays_here());
    let Host { spotify: _spotify, session, mut state, .. } = host;
    let mut live = Live::over(session, vault.clone(), waker().0);
    state.nav.push(Route::Stats);
    live.send(&mut state, Intent::Show { service: Service::Spotify, route: Route::Stats });
    poll(&mut live, &mut state, "a history with nothing in it", |state| plays(state) == Some(0));
    assert!(state.stats.own.as_ref().unwrap().since().is_none());

    deck.plays("Voyager");
    poll(&mut live, &mut state, "it plays here", |state| state.player.transport.playback == Playback::Playing);
    assert!(live.wake_at().is_some_and(|at| at <= state.now + 30.0), "the window is woken for the song to count");
    assert!(!folder.join("plays.jsonl").exists());
    // Thirty seconds of it are a play, and the page in view counts it at once.
    let began = tint_history::now();
    live.record(&state, began + 35.0);
    poll(&mut live, &mut state, "the song counts", |state| plays(state) == Some(1));
    live.send(&mut state, Intent::Sleep(true));
    live.record(&state, began + 30_000.0);
    live.send(&mut state, Intent::Sleep(false));
    live.quit(&mut state);
    let kept = std::fs::read(folder.join("plays.jsonl")).unwrap();
    let kept = tint_ui::stats::read(&kept[..], f64::INFINITY).unwrap().plays;
    assert_eq!(kept.iter().map(|play| (play.uri.as_str(), play.cover.as_deref())).collect::<Vec<_>>(), [(song_uri("Voyager").as_str(), None)]);
    assert!((35..60).contains(&kept[0].listened_seconds), "{}", kept[0].listened_seconds);

    // Signing out forgets what Spotify ranked and keeps what was played here.
    poll(&mut live, &mut state, "the ranking", |state| state.stats.ranking(Range::Weeks).ready().is_some());
    live.send(&mut state, Intent::DisconnectAccount);
    assert_eq!((state.stats.ranking(Range::Weeks), plays(&state)), (&Loadable::Idle, Some(1)));
    vault.flush();
    drop(live);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn numbers_left_open_past_midnight_are_counted_again() {
    let Host { spotify: _spotify, session, mut state, .. } = Host::start(ranked);
    let mut live = Live::over(session, Vault::default(), waker().0);
    let show = |live: &mut Live, state: &mut State, route: Route| {
        state.nav.select(route.clone());
        live.send(state, Intent::Show { service: Service::Spotify, route });
    };
    show(&mut live, &mut state, Route::Stats);
    poll(&mut live, &mut state, "the numbers", |state| plays(state) == Some(0));
    state.stats.own = None;
    live.poll(&mut state);
    let within = live.wake_at().expect("the window is woken when the day ends") - state.now;
    assert!(within > 0.0 && within <= 25.0 * 3600.0, "in {within} s");
    // Another day, whether the window saw it come or the computer slept through it.
    state.now += 25.0 * 3600.0;
    poll(&mut live, &mut state, "the new day's", |state| plays(state) == Some(0));
    state.stats.own = None;
    live.send(&mut state, Intent::Sleep(true));
    live.send(&mut state, Intent::Sleep(false));
    poll(&mut live, &mut state, "the numbers after a sleep", |state| plays(state) == Some(0));
    // On another page nobody looks at them.
    show(&mut live, &mut state, Route::Home);
    state.stats.own = None;
    state.now += 25.0 * 3600.0;
    live.poll(&mut state);
    live.send(&mut state, Intent::Sleep(true));
    live.send(&mut state, Intent::Sleep(false));
    for _ in 0..20 {
        live.poll(&mut state);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(plays(&state), None);
}

#[test]
fn a_song_on_another_device_is_not_one_tint_played() {
    let folder = std::env::temp_dir().join(format!("tint-rune-elsewhere-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let vault = Vault::at(folder.clone());
    let nobody: Finder = Arc::new(|_, _, _| Err(Missing::Engine));
    let teardrop = |request: &Request| if request.is("GET", "/v1/me/player") { playing(&track("Teardrop", "MassiveAttack", "Mezzanine"), true, 5_000) } else { None };
    let mut host = Host::open(teardrop, State::default(), nobody, vault.clone());
    host.until("what the desk plays", |host| shown(host) == Some("Teardrop") && host.state.player.transport.playback == Playback::Playing);
    let Host { spotify: _spotify, session, mut state, .. } = host;
    let mut live = Live::over(session, vault, waker().0);
    let began = tint_history::now() - 40.0;
    live.record(&state, began);
    live.record(&state, began + 35.0);
    live.quit(&mut state);
    assert!(!folder.join("plays.jsonl").exists());
    drop(live);
    let _ = std::fs::remove_dir_all(&folder);
}
