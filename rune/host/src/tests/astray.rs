//! Nobody's plan, over a whole session: the hands of the study's walks at the window the app opens, with a Spotify behind it
//! that remembers what it was told, takes its time, refuses, forgets to answer, and is changed from a phone meanwhile.
//!
//! The other tests ask what comes of one thing. This one asks what holds after all of them: the window goes on, a page that
//! is opened has its songs in the end, what is shown is what Spotify has, and nobody asks it for much while nothing happens.
//! `TINT_ASTRAY=17..18 cargo test astray` goes through a walk again, though its answers don't come in the same moments.

use super::*;
use hands::{Dice, FRAME, Hands, note, through};
use rune::Env;
use std::cell::Cell;
use tint_ui::app::{self, Tint};
use world::{World, over, soloist, song_at};

mod both;
#[path = "../../../../prototypes/rune/src/tests/hands.rs"]
mod hands;
mod world;

type Shared = Arc<Mutex<World>>;

thread_local! {
    /// The window's state, handed to a window that opens now.
    static HANDED: Cell<Option<Tint>> = const { Cell::new(None) };
}

/// Somebody at the window of an account that opens now, on a computer that plays for it or not.
fn somebody(seed: u64, world: &Shared) -> Hands {
    let mut dice = Dice::new(seed);
    let (size, scale) = Hands::window(&mut dice);
    let mut state = State::default();
    state.settings.plays_here = dice.one_in(2);
    note(format!("{size:?} at {scale}, plays here {}, {} of 100 come to nothing", state.settings.plays_here, world.lock().unwrap().trouble));
    let finder: Finder = if state.settings.plays_here { soloist(world.clone()) } else { Arc::new(|_, _, _| Err(Missing::Engine)) };
    let mut host = Host::allowed(&format!("{SCOPE} user-follow-read user-follow-modify"), over(world.clone()), state, finder, Vault::default());
    let state = std::mem::take(&mut host.state);
    let mut app = Tint::new(host);
    *app = state;
    Hands::settle_in(&mut app, &mut dice);
    HANDED.set(Some(app));
    let window = app::window("Astray", || HANDED.take().expect("a state for the window"), &[]);
    let told = world.clone();
    Hands::at(window.headless_runtime(size, Env { system_dark: true, scale }), dice, size, move |now| {
        told.lock().unwrap().passes(now);
        // The answers come on threads of their own, which frames with nothing to draw would outrun by seconds.
        std::thread::sleep(Duration::from_micros(250));
    })
}

fn host(hands: &mut Hands) -> &mut Host {
    hands.runtime.state.backend::<Host>().expect("the session")
}

/// Every answer is here, and nothing more was asked for in the four seconds since.
fn settles(hands: &mut Hands) {
    let (mut still, deadline) = (0, Instant::now() + Duration::from_secs(60));
    while still < 80 {
        hands.after(0.05);
        let session = &host(hands).session;
        still = if session.rests() && !session.is_reading() { still + 1 } else { 0 };
        assert!(Instant::now() < deadline, "never settled, and asked last: {:#?}", latest(hands));
    }
}

fn latest(hands: &mut Hands) -> Vec<String> {
    let lines = host(hands).lines();
    lines[lines.len().saturating_sub(25)..].to_vec()
}

/// Something the window's controls ask for, on what there is to ask it of now. Pressed at random, most of them would
/// hardly ever be met.
fn orders(hands: &mut Hands) {
    let (dice, state) = (&mut hands.dice, &hands.runtime.state);
    let lists: Vec<String> = state.library.playlists.ready().into_iter().flatten().map(|card| card.uri.clone()).collect();
    let mine: Vec<String> = lists.iter().filter(|uri| state.library.editable.contains(uri)).cloned().collect();
    let mut pages: Vec<&Collection> = state.library.collections.values().filter_map(Loadable::ready).filter(|page| !page.entries.is_empty()).collect();
    pages.sort_by(|a, b| a.uri.cmp(&b.uri));
    let page = (!pages.is_empty()).then(|| pages[dice.below(pages.len())]);
    // Mostly one near the top, as those are in sight.
    let far = dice.one_in(4);
    let row = page.map(|page| dice.below(if far { page.entries.len() } else { page.entries.len().min(8) }));
    let entry = page.zip(row).map(|(page, row)| &page.entries[row]);
    let (track, uri) = (entry.map(|entry| entry.track.clone()), entry.map_or(song_at(3), |entry| entry.track.uri.clone()));
    let (album, artist) = (format!("spotify:album:{}", id(&format!("L{}", dice.below(8)))), format!("spotify:artist:{}", id(&format!("A{}", dice.below(9)))));
    let (yes, list) = (dice.one_in(2), |dice: &mut Dice, lists: &[String]| (!lists.is_empty()).then(|| lists[dice.below(lists.len())].clone()));
    let routes = [Route::Home, Route::Songs, Route::Albums, Route::Artists, Route::Stats, Route::Search];
    let commands = [Command::Shuffle, Command::Previous, Command::TogglePlayPause, Command::Next, Command::Next, Command::CycleRepeat];
    let library = |action| Some(Intent::Library(action));
    let intent = match dice.below(30) {
        0..4 => {
            let route = match dice.below(3) {
                0 => routes[dice.below(routes.len())].clone(),
                1 => list(dice, &lists).and_then(|uri| Some(Route::of(&uri)?.1)).unwrap_or(Route::Songs),
                _ => Route::of(if yes { &album } else { &artist }).unwrap().1,
            };
            note(format!("go to {route:?}"));
            hands.runtime.update(move |app, _| if yes { app.nav.push(route) } else { app.nav.select(route) });
            None
        }
        4 | 5 => track.zip(page).map(|(track, page)| Intent::Play(Play::InContext { context: page.uri.clone(), track, index: row })),
        6 => Some(Intent::Play(Play::Context { uri: list(dice, &lists).filter(|_| yes).unwrap_or(album), shuffled: dice.one_in(2) })),
        7 => track.zip(page).zip(row).map(|((track, page), row)| {
            let songs: Vec<String> = page.entries.iter().rev().map(|entry| entry.track.uri.clone()).collect();
            Intent::Play(Play::Among { page: page.uri.clone(), at: songs.len() - 1 - row, songs, track })
        }),
        8 => track.map(|track| Intent::Play(Play::Track(track))),
        9..13 => Some(Intent::Transport(commands[dice.below(commands.len())])),
        13 => Some(Intent::Seek { generation: state.player.generation, position_ms: f64::from(dice.between(0.0, 214_000.0)) }),
        14 => Some(Intent::Volume(dice.between(0.0, 1.0))),
        15 | 16 => Some(Intent::SetLiked { uri, liked: yes }),
        17 => library(Action::Queue { song: uri }),
        18 => library(Action::Save { album, saved: yes }),
        19 => library(Action::Follow { artist, followed: yes }),
        20 | 21 => list(dice, &mine).and_then(|playlist| library(Action::Add { playlist, song: uri })),
        22 | 23 => page.filter(|page| page.editable).and_then(|page| {
            let playlist = page.uri.clone();
            if yes { library(Action::Remove { playlist, song: uri }) } else { library(Action::Move { playlist, id: entry?.id, gap: dice.below(page.entries.len() + 1) }) }
        }),
        24 => library(Action::Create { name: format!("New {}", dice.below(4)), song: yes.then_some(uri) }),
        25 => Some(Intent::RefreshConnect(if yes { ConnectSection::Queue } else { ConnectSection::Devices })),
        26 => (0..state.connect.queue.len().min(4)).rfind(|place| state.can_play_queued(*place)).map(|position| Intent::PlayQueued { position }),
        27 => state.connect.devices.iter().find(|device| state.connect.can_transfer(device)).map(|device| Intent::Transfer { device: device.id.clone() }),
        28 => Some(if yes { Intent::LoadLibrary } else { Intent::PlayHere(dice.one_in(2)) }),
        _ => list(dice, &lists).and_then(|uri| library(Action::More { list: uri, all: yes })),
    };
    if let Some(intent) = intent {
        note(format!("ask {intent:?}").replace("0000", ""));
        host_sends(hands, intent);
    }
    let after = hands.dice.below(12);
    hands.frames(after);
}

/// The window is hidden for so long, and in front again.
fn away(hands: &mut Hands, seconds: f64) {
    note(format!("away for {seconds}"));
    hands.runtime.window_focus(false);
    hands.runtime.update(|app, tx| app::on_visibility(app, false, tx));
    hands.frames(2);
    hands.after(seconds);
    hands.runtime.update(|app, tx| app::on_visibility(app, true, tx));
    hands.runtime.window_focus(true);
    hands.frames(1);
}

/// `route` with everything on it. A page that failed is asked for again, as its button does.
fn opened(hands: &mut Hands, route: Route, uri: &str) -> Result<Vec<String>, String> {
    note(format!("open {route:?}"));
    let to = route.clone();
    hands.runtime.update(move |app, _| app.nav.select(to));
    settles(hands);
    if matches!(hands.runtime.state.library.collection(uri), Loadable::Failed(_)) {
        host_sends(hands, Intent::Show { service: Service::Spotify, route: route.clone() });
        settles(hands);
    }
    // An artist's songs are looked for ten by ten, and nobody says how many there are.
    for _ in 0..4 {
        host_sends(hands, Intent::Library(Action::More { list: uri.into(), all: true }));
        settles(hands);
        if hands.runtime.state.library.collection(uri).ready().is_none_or(|page| !page.more) {
            break;
        }
    }
    match hands.runtime.state.library.collection(uri) {
        Loadable::Ready(page) if page.more => Err(format!("{route:?} has {} songs and says there are more: {:?}", page.entries.len(), page.note)),
        Loadable::Ready(page) => Ok(page.entries.iter().map(|entry| entry.track.uri.clone()).collect()),
        Loadable::Idle => Err(format!("{route:?} was never asked for")),
        Loadable::Loading => Err(format!("{route:?} loads for ever")),
        Loadable::Failed(message) => Err(format!("{route:?} fails for ever: {message}")),
    }
}

fn host_sends(hands: &mut Hands, intent: Intent) {
    hands.runtime.update(move |app, tx| app.send(tx, intent));
}

/// What the bar says of the music, where that isn't so.
fn bar(state: &State, world: &World) -> Vec<String> {
    let mut odd = Vec::new();
    let Some((song, runs, ms, device)) = world.on() else { return odd };
    let player = &state.player;
    let shown = player.track.as_ref().map(|track| track.uri.clone());
    if shown != Some(song_at(song)) {
        odd.push(format!("the bar has {shown:?}, and S{song} is on, on the {device}"));
        return odd;
    }
    // One that takes no commands says no more than that.
    if device == "tv" {
        return odd;
    }
    if (player.transport.playback == Playback::Playing) != runs {
        odd.push(format!("the bar says {:?}, and it {} on the {device}", player.transport.playback, if runs { "plays" } else { "is paused" }));
    }
    let at = player.position_ms(state.now);
    if (at - ms).abs() > 3_000.0 {
        odd.push(format!("the bar is at {at:.0} ms, and the song at {ms:.0} on the {device}"));
    }
    if player.transport.shuffle != Some(world.shuffle) || player.transport.repeat != world.repeat {
        odd.push(format!("the bar says {:?}, and shuffle is {} and repeat {:?}", player.transport, world.shuffle, world.repeat));
    }
    if (player.volume * 100.0).round() as u32 != world.volume() {
        odd.push(format!("the volume is {} on the bar and {} on the {device}", player.volume, world.volume()));
    }
    odd
}

/// Whatever is shown and isn't so.
fn untrue(hands: &mut Hands, world: &Shared) -> Vec<String> {
    let mut odd = Vec::new();
    let (lists, liked, saved, followed) = {
        let world = world.lock().unwrap();
        let lists: Vec<(String, String, bool, Vec<String>)> =
            world.lists.iter().map(|list| (list.name.clone(), list.id.clone(), list.mine, list.songs.iter().map(|song| song_at(*song)).collect())).collect();
        (lists, world.liked.clone(), world.saved.clone(), world.followed.clone())
    };
    let liked: Vec<String> = liked.into_iter().map(song_at).collect();
    let short = |songs: &[String]| songs.iter().map(|uri| uri.rsplit(':').next().unwrap().trim_start_matches('0').to_owned()).collect::<Vec<_>>().join(" ");
    let sorted = |mut names: Vec<String>| {
        names.sort();
        names
    };
    for (name, id, mine, songs) in lists.iter().rev() {
        match opened(hands, Route::Playlist(id.clone()), &format!("spotify:playlist:{id}")) {
            Ok(rows) if *mine && rows != *songs => odd.push(format!("{name} shows {}, and has {}", short(&rows), short(songs))),
            Err(what) => odd.push(what),
            Ok(_) => {}
        }
    }
    match opened(hands, Route::Songs, Library::SONGS) {
        // One whose heart was pressed twice stays where it was. Spotify has it in front.
        Ok(rows) if sorted(rows.clone()) != sorted(liked.clone()) => odd.push(format!("Liked Songs shows {}, and has {}", short(&rows), short(&liked))),
        Err(what) => odd.push(what),
        Ok(_) => {}
    }
    for (route, uri, count) in [(Route::Album(id("L5")), format!("spotify:album:{}", id("L5")), 8), (Route::Artist(id("A2")), format!("spotify:artist:{}", id("A2")), 32)] {
        match opened(hands, route.clone(), &uri) {
            Ok(rows) if rows.len() != count => odd.push(format!("{route:?} shows {} songs", rows.len())),
            Err(what) => odd.push(what),
            Ok(_) => {}
        }
    }
    for route in [Route::Albums, Route::Artists, Route::Home] {
        note(format!("open {route:?}"));
        hands.runtime.update(move |app, _| app.nav.select(route));
        settles(hands);
    }
    // A song that comes on by itself is looked for half a second later.
    if world.lock().unwrap().on().is_some_and(|(_, runs, ms, _)| runs && ms < 1_000.0) {
        settles(hands);
    }
    let library = &hands.runtime.state.library;
    // Which stands first is the window's own to say: the one used last.
    let all = [
        ("playlists", &library.playlists, lists.iter().map(|(name, ..)| name.clone()).collect::<Vec<_>>()),
        ("albums", &library.albums, saved.iter().map(|number| format!("L{number}")).collect()),
        ("artists", &library.artists, followed.iter().map(|number| format!("A{number}")).collect()),
    ];
    for (what, cards, has) in all {
        let shown = cards.ready().map(|cards| sorted(cards.iter().map(|card| card.title.clone()).collect()));
        if shown != Some(sorted(has.clone())) {
            odd.push(format!("the {what} are {shown:?}, and there are {:?}", sorted(has)));
        }
    }
    if !matches!(library.home, Loadable::Ready(_)) {
        odd.push("Home isn't there".into());
    }
    for number in 0..288 {
        let uri = song_at(number);
        if let Some(kept) = hands.runtime.state.saved.get(&uri).filter(|kept| (*kept == Kept::Liked) != liked.contains(&uri)) {
            odd.push(format!("S{number} is said to be {kept:?}, and is {} among the liked", if liked.contains(&uri) { "" } else { "not" }));
        }
    }
    odd.extend(bar(&hands.runtime.state, &world.lock().unwrap()));
    odd
}

/// How often Spotify is asked in an hour in which nothing happens.
fn an_hour(hands: &mut Hands, seen: bool) -> usize {
    note(format!("an hour {}", if seen { "in view" } else { "out of view" }));
    if !seen {
        hands.runtime.window_focus(false);
        hands.runtime.update(|app, tx| app::on_visibility(app, false, tx));
        hands.frames(2);
    }
    let before = host(hands).lines().len();
    let end = hands.runtime.clock() + 3600.0;
    while hands.runtime.clock() < end {
        let wake = hands.runtime.next_wake().map_or(60.0, |wake| wake.as_secs_f64()).clamp(FRAME, 60.0);
        hands.after(wake);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !host(hands).session.rests() || host(hands).session.is_reading() {
            assert!(Instant::now() < deadline, "no answer in an hour of rest: {:#?}", latest(hands));
            std::thread::sleep(Duration::from_millis(1));
            hands.after(0.0);
        }
    }
    host(hands).lines().len() - before
}

fn walk(seed: u64, steps: usize) {
    let world = Arc::new(Mutex::new(World::new(seed)));
    let mut hands = somebody(seed, &world);
    for _ in 0..steps {
        match hands.dice.below(14) {
            0 => {
                note(world.lock().unwrap().elsewhere());
                hands.frames(1);
            }
            1..7 => orders(&mut hands),
            _ => hands.step(),
        }
    }
    // Spotify is well again, and whoever was asked to wait has waited.
    let busy = {
        let mut world = world.lock().unwrap();
        (world.trouble, world.trails) = (0, false);
        world.busy
    };
    std::thread::sleep(busy.saturating_duration_since(Instant::now()) + Duration::from_millis(50));
    hands.goes_home();
    // The pages looked at from here on are Spotify's, and the walk may have ended on YouTube Music.
    hands.runtime.update(|app, _| app.nav.show_service(Service::Spotify));
    settles(&mut hands);
    away(&mut hands, 7_200.0);
    settles(&mut hands);
    let odd = untrue(&mut hands, &world);
    assert!(odd.is_empty(), "{} things aren't so: {odd:#?}\nasked last: {:#?}", odd.len(), latest(&mut hands));

    // With nothing on, only the player of another device is looked at, every ten seconds.
    world.lock().unwrap().rests();
    settles(&mut hands);
    let asked = [true, false].map(|seen| an_hour(&mut hands, seen));
    assert!(asked[0] <= 420 && asked[1] <= 3, "asked {asked:?} times: {:#?}", latest(&mut hands));
}

#[test]
fn whatever_is_done_the_window_shows_what_spotify_has_in_the_end() {
    through(0..4, 40, walk);
}
