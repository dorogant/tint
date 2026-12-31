//! The study's backend: a made-up session that answers every `Intent` at once,
//! with no login, network, audio or disk. It is here so the shared views can be
//! clicked through and photographed. A real host implements `Backend` over the
//! player and the Web API instead, and none of this ships.

mod editing;
pub mod releases;
pub mod relief;
pub mod search;

use crate::catalog::{self, ARTISTS, LINES, PLAYLISTS, SONGS};
use rune::NativeView;
use std::collections::HashSet;
use tint_ui::app::{Backend, Intent, State, Tint};
use tint_ui::backdrop::{MusicLayers, MusicalTheme, Partials, Section, SpectrumFrame};
use tint_ui::library::order::natural;
use tint_ui::model::{
    Account, AlbumRef, ArtId, ArtistRef, Card, Collection, CollectionKind, Connect, ConnectSection, DeveloperApp, Device, Engine, Entry, HiddenArtist,
    Home, Library, Line, Loadable, Lyrics, Play, Profile, Recent, ReleaseKind, Shelf, ShelfKind, Stage, Track,
};
use tint_ui::navigation::{Route, Service};
use tint_ui::player::Clock;
use tint_ui::settings::{Language, Size};
use tint_ui::stats::{self, Calendar, FixedZone, Own, Ranking};
use tint_ui::transport::{Command, Playback, Repeat};
use tint_ui::updates::{Action, Activity, Offer, Updates};
use tint_ui::youtube::{self, YouTube};

/// What another thread would have brought: a change to what the window shows.
pub type Answer = Box<dyn FnOnce(&mut State)>;

/// The same, brought by the study itself at a time of its own.
type Later = Box<dyn FnOnce(&mut Fixture, &mut State)>;

/// The one of the `ARTISTS` the listener doesn't follow.
pub const STRANGER: usize = 3;

#[derive(Default)]
pub struct Fixture {
    /// The songs that follow one another, and which of them is on.
    queue: Vec<Track>,
    at: usize,
    devices: Vec<Device>,
    /// The songs in Liked Songs.
    saved: HashSet<String>,
    /// How many rows and playlists edits have made, for each to have an id of its own.
    made: u64,
    /// How many songs were put after the one that plays by hand.
    lined_up: usize,
    /// The artists taken off Home's shelf, to put back.
    hidden: Vec<Card>,
    /// Every intent in the order it came, for the tests.
    pub log: Vec<Intent>,
    /// The made-up session has already been allowed to read the queue, unless a
    /// test says it has not.
    pub connect_allowed: bool,
    /// When set, the next Connect load fails with this sentence and fills nothing.
    pub connect_error: Option<String>,
    /// The last analysis frame handed to the backgrounds, as a count of thirtieths into the song.
    heard: Option<(u64, u64)>,
    /// Nothing analyses the song, as when it plays on another device: the
    /// backgrounds are handed no frames and keep their own time.
    pub unheard: bool,
    /// Nobody would know a phrase of the song again, to see what knowing one does to a picture.
    pub tuneless: bool,
    /// The step of the song that was written down last, of those that make its line on Now Playing.
    written: usize,
    /// When the answer to what was typed in the search field comes, and what that was.
    finds: Option<f64>,
    sought: String,
    /// Spotify's player isn't on the made-up computer yet: it is downloaded before its first start.
    pub bare: bool,
    /// The library a made-up browser comes back with, and when it does.
    pub away: Option<(Library, Connect)>,
    browser: Option<f64>,
    /// What the next poll brings, for a test.
    pub arrives: Option<Answer>,
    /// What was asked for and comes in a while, each with when.
    due: Vec<(f64, Later)>,
    /// How many of an artist's releases are to be here.
    wanted: usize,
}

fn art(index: usize) -> ArtId {
    ArtId::from(format!("photo-{index}").as_str())
}

pub fn track(index: usize) -> Track {
    let song = &SONGS[index];
    Track {
        uri: format!("spotify:track:{index}"),
        name: song.title.into(),
        artists: vec![by(song.artist)],
        album: Some(AlbumRef { name: song.album.into(), uri: Some(format!("spotify:album:{index}")) }),
        duration_ms: song.seconds as f64 * 1000.0,
        explicit: index == 4,
        art: Some(art(song.art)),
        playable: true,
    }
}

fn by(name: &str) -> ArtistRef {
    let uri = ARTISTS.iter().position(|(artist, _)| *artist == name).map(|index| format!("spotify:artist:{index}"));
    ArtistRef { name: name.into(), uri }
}

/// When the study's window is open, in seconds since 1970.
const NOW: f64 = 1_797_789_600.0;

/// The songs as rows, each put in the list five days before the one over it.
fn entries(context: usize, songs: impl Iterator<Item = usize>) -> Vec<Entry> {
    let row = |(position, song): (usize, usize)| Entry {
        added: Some(NOW as i64 - position as i64 * 432_000),
        number: Some(position as u32 + 1),
        ..Entry::new((context * 100 + position) as u64, track(song))
    };
    songs.enumerate().map(row).collect()
}

/// The last playlist has no picture, as a new one has not.
fn playlist_card(index: usize) -> Card {
    let (name, cover) = PLAYLISTS[index];
    let art = (index + 1 < PLAYLISTS.len()).then(|| art(cover));
    Card { uri: format!("spotify:playlist:{index}"), title: name.into(), subtitle: Some(editing::owner(index).into()), art }
}

fn artist_card(index: usize) -> Card {
    let (name, photo) = ARTISTS[index];
    Card { uri: format!("spotify:artist:{index}"), title: name.into(), subtitle: None, art: Some(art(photo)) }
}

fn album_card(index: usize) -> Card {
    let song = &SONGS[index];
    Card { uri: format!("spotify:album:{index}"), title: song.album.into(), subtitle: Some(song.artist.into()), art: Some(art(song.art)) }
}

pub fn playlist(index: usize) -> Collection {
    editing::page(index, entries(index, editing::songs_of(index).into_iter()))
}

pub fn cover(playlist: String) -> tint_ui::model::CoverEdit {
    tint_ui::model::CoverEdit {
        playlist,
        image: Some(catalog::artwork()[22].0.clone()),
        crop: Default::default(),
        stage: tint_ui::model::CoverStage::Ready,
        needs_permission: true,
        error: None,
    }
}

fn liked_songs() -> Collection {
    Collection { entries: entries(50, LIKED.into_iter()), ..Collection::new(Library::SONGS, CollectionKind::Songs, "Liked Songs") }
}

/// The songs in Liked Songs, the last one liked first.
const LIKED: [usize; 7] = [10, 9, 7, 5, 4, 3, 1];

pub fn artist(index: usize) -> Collection {
    let (name, photo) = ARTISTS[index];
    let own = || (0..SONGS.len()).filter(move |&song| SONGS[song].artist == name);
    // Their own songs first, then enough of the others' for a list worth opening out.
    let songs = own().chain((0..SONGS.len()).filter(move |&song| SONGS[song].artist != name)).take(9);
    Collection {
        genres: ["dream pop", "indie", "shoegaze"].map(str::to_owned).into(),
        art: Some(art(photo)),
        entries: entries(60 + index, songs),
        releases: releases::discography(index, [10; 3]),
        ..Collection::new(format!("spotify:artist:{index}"), CollectionKind::Artist, name)
    }
}

/// Everybody else, those after the artist first.
pub fn alike(index: usize) -> Shelf {
    let cards = (1..ARTISTS.len()).map(|other| artist_card((index + other) % ARTISTS.len())).collect();
    Shelf { title: "Fans also like".into(), kind: ShelfKind::Artists, cards, more: Some(Route::Alike(index.to_string())) }
}

/// The album a song is on: that song, then the others by the same artist.
fn album(index: usize) -> Collection {
    let song = &SONGS[index];
    let rest = (0..SONGS.len()).filter(|&other| other != index && SONGS[other].artist == song.artist);
    Collection {
        artists: vec![by(song.artist)],
        year: Some((2016 + index % 9).to_string()),
        release: if index % 3 == 2 { ReleaseKind::Single } else { ReleaseKind::Album },
        art: Some(art(song.art)),
        entries: entries(PLAYLISTS.len() + index, std::iter::once(index).chain(rest)),
        ..Collection::new(format!("spotify:album:{index}"), CollectionKind::Album, song.album)
    }
}

/// What Spotify would rank, the same names in another order for each stretch.
fn ranking(turn: usize) -> Ranking {
    let artists = (0..ARTISTS.len()).map(|index| artist_card((index + turn) % ARTISTS.len()));
    Ranking {
        artists: Shelf { title: "Top artists".into(), kind: ShelfKind::Artists, cards: artists.collect(), more: None },
        songs: entries(900 + turn, (0..SONGS.len()).map(|position| (position * 5 + turn) % SONGS.len())),
    }
}

/// One invented lyric for every song, a line every eight and a half seconds. `TINT_LINES=file` has the
/// lines of a file instead, to see how other words and other languages are set.
fn lyrics() -> Lyrics {
    let other = std::env::var_os("TINT_LINES").and_then(|file| std::fs::read_to_string(file).ok());
    Lyrics::Synced(
        other
            .as_deref()
            .unwrap_or(LINES)
            .lines()
            .enumerate()
            .map(|(index, text)| Line { at_ms: 10_000.0 + 8_500.0 * index as f64, text: text.into() })
            .collect(),
    )
}

/// What an analyzer would make of a song `frame` thirtieths of a second in, if
/// the study had one: a made-up four-on-the-floor at 120 beats a minute, a snare
/// on two and four, hats between, a bassline under them and a voice that comes
/// and goes. Eight bars each of a verse, a chorus, the verse again and a
/// breakdown, and round once more: phrases that come back, for the backgrounds
/// that know one. It follows the song's position and nothing else, so a picture
/// taken at a time is the same on every run. The live backgrounds are looked at
/// and tested with it.
pub fn groove(frame: u64) -> SpectrumFrame {
    // 120 BPM at 30 frames a second: a beat is 15 frames, a bar 60.
    let (beat, within) = (frame / 15, frame % 15);
    let bar = beat / 4;
    let (chorus, breakdown) = (bar % 32 / 8 == 1, bar % 32 >= 24);
    let wave = |period: f32, shift: f32| 0.5 + 0.5 * (frame as f32 / 30.0 * std::f32::consts::TAU / period + shift).sin();
    let after_kick = (-(within as f32) / 5.0).exp();
    let kick = if within == 0 && !breakdown { 0.9 } else { 0.0 };
    let snare = if within == 0 && beat % 2 == 1 && !breakdown { 0.75 } else { 0.0 };
    let hat: f32 = if frame % 15 == 7 || (frame % 15 == 11 && bar % 2 == 1) { if breakdown { 0.3 } else { 0.6 } } else { 0.0 };
    let loud = if breakdown { 0.22 } else if chorus { 0.6 } else { 0.5 };
    let mid = loud * (0.6 + 0.5 * wave(5.0, 0.0));
    let mut layers = MusicLayers {
        bass: if breakdown { 0.12 } else { 0.25 + 0.6 * after_kick },
        low_mid: loud * (0.5 + 0.4 * wave(7.0, 1.0)),
        mid,
        high: loud * (0.4 + 0.4 * wave(3.0, 2.0)),
        lead: match bar % 8 {
            _ if chorus => 0.4 + 0.5 * wave(4.0, 0.5),
            0 | 1 => 0.1,
            _ => 0.25 + 0.6 * wave(4.0, 0.5) * wave(1.3, 0.0),
        },
        contour: mid * height(frame),
        // The chorus has more voices, spread wider.
        harmony: mid * if chorus { 0.9 } else { 0.35 },
        theme: theme(frame),
        edge: hat.max(snare),
        width: if chorus { 0.6 } else if breakdown { 0.4 } else { 0.25 },
        activity: 0.0,
        kick,
        snare,
        hat,
        beats: frame as f32 / 15.0,
        tempo: 120.0,
        confidence: if breakdown { 0.4 } else { 0.9 },
    };
    let mut bands = [0.0f32; 48];
    for (index, band) in bands.iter_mut().enumerate() {
        let layer = match index {
            0..11 => layers.bass,
            11..20 => layers.low_mid,
            20..37 => layers.mid,
            _ => layers.high,
        };
        *band = (0.25 * loud + 0.75 * layer).clamp(0.0, 1.0);
    }
    layers.activity = 0.8 * bands.iter().sum::<f32>() / bands.len() as f32;
    // What the visualizer draws is a spectrum, not four plateaus: the layers
    // blend into each other, and every band comes and goes at a pace of its own.
    let layers_at = [(3.0, layers.bass), (15.0, layers.low_mid), (28.0, layers.mid), (45.0, layers.high)];
    let levels = std::array::from_fn(|index| {
        let at = index as f32;
        let next = layers_at.iter().position(|(centre, _)| *centre > at).unwrap_or(layers_at.len() - 1).max(1);
        let ((left, low), (right, high)) = (layers_at[next - 1], layers_at[next]);
        let level = low + (high - low) * ((at - left) / (right - left)).clamp(0.0, 1.0);
        let own = wave(0.7 + 0.31 * ((index * 7) % 5) as f32, at * 2.4);
        (level * (0.5 + 0.7 * own)).clamp(0.0, 1.0)
    });
    SpectrumFrame { bands, levels, rms: loud, layers, partials: tune(frame, loud), cut: false }
}

/// Which note is sung at a frame, and what is held under it.
fn sung(frame: u64) -> (f32, [f32; 2]) {
    let (notes, held) = if frame / 480 % 4 == 1 { (CHORUS, [293.66, 369.99]) } else { (VERSE, [220.0, 329.63]) };
    (notes[(frame / 30 % 8) as usize], held)
}

/// How high the tune lies, as the analyzer says it: from -1 to 1 about 660 Hz, following each note in a few frames.
fn height(frame: u64) -> f32 {
    let of = |frame: u64| ((sung(frame).0 / 660.0).log2() * 0.65).clamp(-1.0, 1.0);
    let (last, now) = (of(frame.saturating_sub(30)), of(frame));
    now + (last - now) * 0.76f32.powi((frame % 30) as i32 + 1)
}

/// The phrase that is playing, as a song's memory knows it: about four seconds after a part began, and from the
/// second time on as the verse or the chorus, with how long ago it was heard. The breakdown sings the verse's tune.
fn theme(frame: u64) -> MusicalTheme {
    const KNOWN_AFTER: u64 = 130;
    let Some(heard) = frame.checked_sub(KNOWN_AFTER) else { return MusicalTheme::NONE };
    let (round, part) = (heard / 1920, heard / 480 % 4);
    let (motif, section, parts_ago) = match part {
        1 => (6, Section::Chorus, 4),
        3 => (1, Section::Verse, 1),
        _ => (1, Section::Verse, 2),
    };
    // What nobody has heard before is a phrase like any other.
    if round == 0 && part < 2 {
        return MusicalTheme { motif, ..MusicalTheme::NONE };
    }
    // Three blocks to a second, sixteen seconds to a part.
    MusicalTheme { motif, section, lag_blocks: 48 * parts_ago }
}

/// What is sung, a note a second: the verse's, and the chorus's, higher and over another chord.
const VERSE: [f32; 8] = [440.0, 523.25, 659.25, 587.33, 880.0, 783.99, 659.25, 523.25];
const CHORUS: [f32; 8] = [1108.73, 987.77, 1479.98, 1318.51, 1108.73, 1318.51, 987.77, 739.99];

/// The tones in it: a slow tune with its overtones, over a held fifth.
fn tune(frame: u64, loud: f32) -> Partials {
    let (note, held) = sung(frame);
    let mut tones = Partials { rest: 0.02 * loud, ..Partials::NONE };
    let sounding = [(note, 0.2), (note * 2.0, 0.1), (note * 3.0, 0.05), (held[0], 0.04), (held[1], 0.03)];
    for (slot, (pitch, level)) in sounding.into_iter().enumerate() {
        (tones.frequency[slot], tones.amplitude[slot]) = (pitch, level * loud);
    }
    tones
}

impl Fixture {
    fn start(&mut self, state: &mut State, at: usize) {
        let Some(track) = self.queue.get(at).cloned() else { return };
        // Those lined up that were passed are lined up no more.
        self.lined_up = self.lined_up.saturating_sub(at.saturating_sub(self.at));
        self.at = at;
        let now = state.now;
        let player = &mut state.player;
        player.generation += 1;
        player.track = Some(track);
        player.clock = Clock { position_ms: 0.0, at: now, running: true };
        player.transport.playback = Playback::Playing;
        player.lyrics = lyrics();
        relief::known(state, 1.0);
        self.activate(state, "tint");
        if state.toolbar.open == Some(ConnectSection::Queue) {
            self.load_connect(state, ConnectSection::Queue);
        }
    }

    fn step(&mut self, state: &mut State, by: usize) {
        if !self.queue.is_empty() {
            self.start(state, (self.at + by) % self.queue.len());
        }
    }

    fn transport(&mut self, state: &mut State, command: Command) {
        let now = state.now;
        let position_ms = state.player.position_ms(now);
        let transport = &mut state.player.transport;
        if transport.playback == Playback::Unavailable {
            return;
        }
        match command {
            Command::Shuffle => transport.shuffle = transport.shuffle.map(|on| !on),
            Command::CycleRepeat => {
                transport.repeat = match transport.repeat {
                    Repeat::Off => Repeat::Context,
                    Repeat::Context => Repeat::Track,
                    Repeat::Track => Repeat::Off,
                };
            }
            Command::TogglePlayPause | Command::Resume => {
                let running = command == Command::Resume || transport.playback == Playback::Paused;
                transport.playback = if running { Playback::Playing } else { Playback::Paused };
                state.player.clock = Clock { position_ms, at: now, running };
                if running {
                    self.activate(state, "tint");
                }
            }
            // Back goes to the start of a song that is under way, and to the one before from its start.
            Command::Previous if position_ms > 3_000.0 => {
                state.player.clock = Clock { position_ms: 0.0, at: now, ..state.player.clock };
            }
            Command::Previous => self.step(state, self.queue.len().saturating_sub(1)),
            Command::Next => self.step(state, 1),
        }
    }

    fn play(&mut self, state: &mut State, play: Play) {
        let songs = |state: &State, uri: &str| -> Vec<Track> {
            state.entries(uri).unwrap_or_default().iter().map(|entry| entry.track.clone()).collect()
        };
        self.lined_up = 0;
        if let Some(on) = state.player.shuffles(play.page(), play.shuffled()) {
            state.player.transport.shuffle = Some(on);
        }
        state.player.context = play.page().map(str::to_owned);
        match play {
            Play::Track(track) => {
                self.queue = vec![track];
                self.start(state, 0);
            }
            Play::Among { songs, at, .. } => {
                self.queue = songs.iter().filter_map(|uri| editing::song(uri)).collect();
                self.start(state, at);
            }
            Play::Context { uri, shuffled } => {
                // Play on a tile or a card starts what no page has loaded yet.
                Fixture::show(state, &if uri == Library::SONGS { Route::Songs } else { Route::of(&uri).map_or(Route::Home, |(_, route)| route) });
                self.queue = songs(state, &uri);
                self.start(state, if shuffled { self.queue.len() / 2 } else { 0 });
            }
            Play::InContext { context, track, index } => {
                self.queue = songs(state, &context);
                let at = index.or_else(|| self.queue.iter().position(|song| song.uri == track.uri)).filter(|&at| at < self.queue.len());
                if at.is_none() {
                    self.queue = vec![track];
                }
                self.start(state, at.unwrap_or(0));
            }
        }
    }

    fn show(state: &mut State, route: &Route) {
        let Some(uri) = route.source(Service::Spotify) else { return };
        if state.library.collections.contains_key(&uri) {
            return;
        }
        let number = |id: &str, count: usize| id.parse::<usize>().ok().filter(|&index| index < count);
        let loaded = match route {
            Route::Playlist(id) => number(id, PLAYLISTS.len()).map(playlist),
            Route::Album(id) => number(id, SONGS.len()).map(album).or_else(|| releases::album(id)),
            Route::Artist(id) | Route::Releases(id) | Route::Alike(id) => number(id, ARTISTS.len()).map(|index| {
                state.library.alike.insert(uri.clone(), Loadable::Ready(alike(index)));
                artist(index)
            }),
            Route::Songs => Some(liked_songs()),
            _ => return,
        };
        let loaded = loaded.map_or(Loadable::Failed("This one isn't in the study.".into()), Loadable::Ready);
        state.library.collections.insert(uri, loaded);
    }

    /// Moves an artist between Home's shelf and the hidden ones.
    fn hide(&mut self, state: &mut State, uri: &str, hidden: bool) {
        let library = &mut state.library;
        let Loadable::Ready(home) = &mut library.home else { return };
        let Some(shelf) = home.shelves.iter_mut().find(|shelf| shelf.kind == ShelfKind::Artists) else { return };
        if hidden {
            let Some(at) = shelf.cards.iter().position(|card| card.uri == uri) else { return };
            let card = shelf.cards.remove(at);
            library.hidden.push(HiddenArtist { uri: card.uri.clone(), name: card.title.clone() });
            self.hidden.push(card);
        } else if let Some(at) = self.hidden.iter().position(|card| card.uri == uri) {
            shelf.cards.push(self.hidden.remove(at));
            library.hidden.retain(|artist| artist.uri != uri);
        }
    }

    fn activate(&mut self, state: &mut State, id: &str) {
        for device in &mut self.devices {
            device.active = device.id == id;
        }
        if state.toolbar.open == Some(ConnectSection::Devices) && state.connect.permitted {
            state.connect.devices.clone_from(&self.devices);
        }
    }

    /// The library goes with the account, and waits for the browser to bring it back.
    fn leave(&mut self, state: &mut State) {
        if matches!(state.library.account, None | Some(Account::Connected)) {
            self.away = Some((std::mem::take(&mut state.library), std::mem::take(&mut state.connect)));
            state.player.clear();
            state.engine.stage = Stage::Off;
        }
        state.library.account = Some(Account::SignedOut(None));
        self.browser = None;
    }

    fn load_connect(&mut self, state: &mut State, section: ConnectSection) {
        let connect = &mut state.connect;
        connect.loading = false;
        connect.permitted = self.connect_allowed;
        connect.error = self.connect_error.take();
        if !connect.permitted || connect.error.is_some() {
            connect.current = None;
            connect.queue.clear();
            connect.devices.clear();
            return;
        }
        match section {
            ConnectSection::Queue => {
                connect.current.clone_from(&state.player.track);
                connect.queue = self.queue.iter().skip(self.at + 1).take(100).cloned().collect();
            }
            ConnectSection::Devices => connect.devices.clone_from(&self.devices),
        }
    }
}

/// How long the made-up browser has the listener, in seconds.
const BROWSER: f64 = 2.5;

/// How long the made-up player takes to be downloaded, to start, and to be picked in Spotify's menu.
const FETCHES: f64 = 1.5;
const STARTS: f64 = 1.5;
const PICKED: f64 = 3.0;

impl Fixture {
    fn starts(&mut self, state: &mut State) {
        if !std::mem::take(&mut self.bare) {
            return self.pairs(state.now);
        }
        state.engine.fetching = true;
        self.due.push((state.now + FETCHES, Box::new(|fixture, state| {
            (state.engine.fetching, state.engine.found) = (false, Some("1.4.2".into()));
            fixture.pairs(state.now);
        })));
    }

    /// A player with a key it hasn't had before. It goes on for as long as nobody calls it off.
    fn pairs(&mut self, now: f64) {
        self.due.push((now + STARTS, Box::new(|_, state| {
            if state.engine.stage == Stage::Starting {
                state.engine.stage = Stage::Pairing("Tint on Made-up Mac".into());
            }
        })));
        self.due.push((now + STARTS + PICKED, Box::new(|_, state| {
            if matches!(state.engine.stage, Stage::Pairing(_)) {
                state.engine.stage = Stage::Ready;
            }
        })));
    }
}

/// The study opened on its first run. Its session is otherwise one that needs no account.
fn nobody(state: &State) -> bool {
    matches!(state.library.account, Some(Account::SignedOut(_) | Account::Authorizing))
}

/// YouTube Music's site as far as Tint's window goes: every page is there at once, and its place stays
/// empty. Nobody can sign in to nothing, so the way in ends at Google's page.
fn site(state: &mut State, action: youtube::Action) {
    let there = |host: &str| YouTube { stage: youtube::Stage::Ready, slot: Some(NativeView::new()), host: Some(host.into()), ..YouTube::default() };
    match action {
        youtube::Action::SignIn => state.youtube = YouTube { signing_in: true, ..there("accounts.google.com") },
        youtube::Action::Open => state.youtube = YouTube { signed_in: Some(false), place: Some(youtube::Place::Home), ..there("music.youtube.com") },
        youtube::Action::Go(place) => {
            state.youtube.place = Some(place);
            if place == youtube::Place::Explore && state.player.track.is_none() {
                state.player.track = Some(Track { uri: "ytmusic:track:made-up-one".into(), album: None, ..track(0) });
                state.player.service = Service::YouTubeMusic;
                state.player.transport.playback = Playback::Playing;
                state.youtube.site_bar = true;
            }
        }
        youtube::Action::Leave | youtube::Action::SignOut => state.youtube = YouTube::default(),
        _ => {}
    }
}

impl Backend for Fixture {
    fn send(&mut self, state: &mut State, intent: Intent) {
        self.log.push(intent.clone());
        match intent {
            Intent::Transport(command) => self.transport(state, command),
            // A scrub let go after its song ended names a song that is gone.
            Intent::Seek { generation, position_ms } if generation == state.player.generation => {
                let position_ms = position_ms.clamp(0.0, state.player.duration_ms());
                state.player.clock = Clock { position_ms, at: state.now, ..state.player.clock };
            }
            Intent::Seek { .. } => {}
            Intent::Volume(level) => state.player.volume = level.clamp(0.0, 1.0),
            Intent::Play(play) => self.play(state, play),
            Intent::SetLiked { uri, liked } => self.like(state, &uri, liked),
            Intent::Library(action) => self.edit(state, action),
            Intent::Search(action) => self.search(state, action),
            Intent::Updates(action) => match action {
                Action::Check => state.updates.activity = Activity::Checking,
                // And no further: there is nothing made up to put in the study's place.
                Action::Install => state.updates.activity = Activity::Downloading,
                Action::Cancel => state.updates.activity = Activity::Idle,
                Action::Page => {}
                Action::Automatic(on) => state.updates.automatic = on,
            },
            Intent::YouTube(action) => site(state, action),
            Intent::OpenAlbumOf(_) | Intent::SignIn | Intent::LoadLibrary | Intent::LoadRanking | Intent::Sleep(_) => {}
            Intent::PlayHere(on) => {
                state.settings.plays_here = on;
                state.engine.stage = if on && !nobody(state) { Stage::Ready } else { Stage::Off };
            }
            Intent::SoloistKey(key) => {
                (state.engine.has_key, state.settings.plays_here) = (key.is_some(), key.is_some());
                state.engine.stage = if key.is_some() && !nobody(state) { Stage::Starting } else { Stage::Off };
                if state.engine.stage == Stage::Starting {
                    self.starts(state);
                }
            }
            Intent::HideArtist { uri, hidden } => self.hide(state, &uri, hidden),
            Intent::FindLyrics => state.player.lyrics = lyrics(),
            Intent::Open(_) => {}
            Intent::Genres(question) => {
                let number = question.artists.first().and_then(|uri| uri.rsplit(':').next()?.parse::<usize>().ok());
                let genres = number.and_then(|number| catalog::GENRES.get(number)).copied().unwrap_or_default();
                state.looks.answer(&question.song, genres.iter().map(|genre| (*genre).to_owned()).collect());
            }
            Intent::Show { service: Service::Spotify, route } => Self::show(state, &route),
            // Its pages are there at once.
            Intent::Show { .. } | Intent::Expect(_) => {}
            Intent::Reconnect => {
                state.player.notice = None;
                if state.player.transport.playback == Playback::Unavailable {
                    state.player.transport.playback = Playback::Paused;
                }
            }
            Intent::DismissNotice => state.player.notice = None,
            Intent::RefreshConnect(section) => self.load_connect(state, section),
            Intent::GrantConnect if nobody(state) => {
                state.library.account = Some(Account::Authorizing);
                self.browser = Some(state.now + BROWSER);
            }
            Intent::LogOut => {
                (state.settings.plays_here, state.engine.has_key) = (false, false);
                self.leave(state);
            }
            Intent::DisconnectAccount => self.leave(state),
            Intent::ClientId(id) if nobody(state) => (state.developer.id, state.settings.client_id) = (id.clone(), id),
            Intent::ClientId(_) => {}
            // The library's sign-in, which the queue and the devices come with.
            Intent::GrantConnect => {
                state.library.account = Some(Account::Connected);
                self.connect_allowed = true;
                self.connect_error = None;
                if let Some(section) = state.toolbar.open {
                    self.load_connect(state, section);
                }
            }
            Intent::PlayQueued { position } => {
                if self.connect_allowed && state.can_play_queued(position) {
                    self.start(state, self.at + 1 + position);
                }
            }
            Intent::Transfer { device } => {
                let Some(target) = self.devices.iter().find(|item| item.id == device) else { return };
                if !state.can_connect() || !self.connect_allowed || !state.connect.can_transfer(target) {
                    return;
                }
                self.activate(state, &device);
                if device != "tint" && state.player.transport.playback == Playback::Playing {
                    self.transport(state, Command::TogglePlayPause);
                }
            }
        }
        self.tell_saved(state);
    }

    /// The song's end. Nothing here keeps time: the progress bar's once-a-second
    /// wake is what brings a frame, so a hidden window stays on its last song.
    fn poll(&mut self, state: &mut State) -> bool {
        if let Some(arrives) = self.arrives.take() {
            arrives(state);
            return true;
        }
        if self.browser.is_some_and(|at| state.now >= at) {
            self.browser = None;
            if let Some((library, connect)) = self.away.take().filter(|_| nobody(state)) {
                (state.library, state.connect) = (library, connect);
                state.library.account = Some(Account::Connected);
                state.engine.stage = if state.settings.plays_here { Stage::Ready } else { Stage::Off };
                return true;
            }
        }
        let told = self.found(state) | self.answered(state) | self.tell_saved(state);
        let player = &state.player;
        let ended = player.clock.running && player.duration_ms() > 0.0 && player.position_ms(state.now) >= player.duration_ms();
        if ended {
            self.step(state, usize::from(state.player.transport.repeat != Repeat::Track));
        }
        // The analyzer's part: one frame for each thirtieth of the song gone by.
        // No clock of the study's own; the frames the window draws bring it here.
        let player = &state.player;
        if player.clock.running && !self.unheard {
            self.listen(state);
            let now = (player.generation, (player.position_ms(state.now) * 0.03).max(0.0) as u64);
            if self.heard != Some(now) {
                // The first of a song, after a pause and after a jump within the song.
                let goes_on = self.heard.is_some_and(|(song, frame)| song == now.0 && (frame..frame + 60).contains(&now.1));
                self.heard = Some(now);
                let mut frame = SpectrumFrame { cut: !goes_on, ..groove(now.1) };
                if self.tuneless {
                    frame.layers.theme = MusicalTheme::NONE;
                }
                state.hearing.hear(frame);
            }
        } else {
            self.heard = None;
        }
        ended | told
    }

    /// When something that was asked for comes, or the browser comes back, whichever is first.
    fn wake_at(&self) -> Option<f64> {
        [self.finds, self.browser].into_iter().flatten().chain(self.due.iter().map(|(at, _)| *at)).reduce(f64::min)
    }
}

/// Makes it a copy of Tint that knows of made-up releases and can move to the newest.
pub fn release(updates: &mut Updates) {
    (updates.on, updates.installs, updates.automatic) = (true, true, true);
    updates.offer = Some(Offer { version: "0.5.0".into(), installs: true });
    updates.checked = Some((NOW, Calendar::new(FixedZone(0), 0)));
}

/// The study's window state: a library, a history, and a song paused at 1:04,
/// where the Mac screenshots it is compared with were taken.
pub fn app() -> Tint {
    let mut queue: Vec<_> = (0..SONGS.len()).map(track).collect();
    queue.insert(2, track(1));
    let devices = vec![
        Device { id: "tint".into(), name: "Tint".into(), kind: "computer".into(), active: true, restricted: false },
        Device { id: "phone".into(), name: "Phone".into(), kind: "smartphone".into(), active: false, restricted: false },
        Device { id: "car".into(), name: "Car".into(), kind: "automobile".into(), active: false, restricted: true },
    ];
    let saved = LIKED.map(|index| format!("spotify:track:{index}")).into();
    let mut app = Tint::new(Fixture { queue, devices, saved, connect_allowed: true, ..Fixture::default() });
    // The pages are measured at the Mac's Compact, which is what Windows calls Standard.
    app.settings.size = if cfg!(windows) { Size::Standard } else { Size::Compact };
    app.settings.language = Language::English;
    // Its own scene has it: put away, Home's first line is the greeting alone.
    app.settings.offers_here = false;
    app.connect.available = true;
    let output = Some("Made-up Headphones".into());
    app.engine = Engine { stage: Stage::Off, equalizer: true, output, ..Engine::default() };
    app.developer = DeveloperApp { id: Some("0123456789abcdef0123456789abcdef".into()), built_in: true, redirect: "http://127.0.0.1:8898/callback".into() };
    app.version = "0.0.0".into();
    for (index, (pixels, colors)) in catalog::artwork().iter().cloned().enumerate() {
        app.art.insert(art(index), pixels);
        app.art.set_palette(art(index), colors);
    }
    let mut history = stats::read(&include_bytes!("../plays.jsonl")[..], NOW).expect("valid study history");
    for play in &mut history {
        // The study's covers have no addresses to keep in a file, and its songs have one, by their place.
        let Some(index) = SONGS.iter().position(|song| song.title == play.name) else { continue };
        play.uri = track(index).uri;
        play.cover = Some(art(SONGS[index].art).0.to_string());
    }
    app.stats.own = Some(Own::new(&history, NOW, Calendar::new(FixedZone(0), 0)));
    app.stats.rankings = [0, 3, 5].map(|turn| Loadable::Ready(ranking(turn)));
    let playlists: Vec<Card> = (0..PLAYLISTS.len()).map(playlist_card).collect();
    let liked = Card { uri: Library::SONGS.into(), title: "Liked Songs".into(), subtitle: None, art: None };
    let artists: Vec<Card> = (0..ARTISTS.len()).map(artist_card).collect();
    let albums: Vec<Card> = (0..SONGS.len()).map(album_card).collect();
    app.library.account = Some(Account::Connected);
    app.library.profile = Some(Profile { name: "Alex".into(), art: Some(art(ARTISTS[0].1)) });
    app.library.home = Loadable::Ready(Home {
        shortcuts: playlists[..6].iter().cloned().chain([liked, playlists[PLAYLISTS.len() - 1].clone()]).collect(),
        recent: (0..SONGS.len()).map(|index| Recent { track: track(index), context: Some("spotify:playlist:0".into()) }).collect(),
        shelves: vec![
            Shelf { title: "Your top artists".into(), kind: ShelfKind::Artists, cards: artists.clone(), more: None },
            Shelf { title: "Saved albums".into(), kind: ShelfKind::Covers, cards: albums.clone(), more: Some(Route::Albums) },
        ],
        note: None,
    });
    // A few albums were played between the playlists, and the others were saved long ago.
    let playlist = |index: usize| playlists[index].uri.clone();
    let order = [playlist(0), playlist(1), albums[2].uri.clone(), playlist(2), playlist(3), playlist(4), albums[5].uri.clone(), playlist(5)];
    let rest = (6..playlists.len()).map(playlist).chain(albums.iter().map(|album| album.uri.clone()).filter(|uri| !order.contains(uri)));
    app.library.used = order.iter().cloned().chain(rest).zip((0..1_000).rev()).collect();
    app.library.albums = Loadable::Ready(albums);
    app.library.following = artists.iter().enumerate().map(|(index, card)| (card.uri.clone(), index != STRANGER)).collect();
    let mut followed: Vec<Card> = artists.into_iter().enumerate().filter(|(index, _)| *index != STRANGER).map(|(_, card)| card).collect();
    followed.sort_by(|a, b| natural(&a.title, &b.title));
    app.library.artists = Loadable::Ready(followed);
    app.library.playlists = Loadable::Ready(playlists);
    app.library.editable = editing::OWN.map(|index| format!("spotify:playlist:{index}")).into();
    // An address nobody has, so a link copied here leads nowhere.
    app.web_address = |uri| uri.strip_prefix("spotify:track:").map(|id| format!("https://example.invalid/track/{id}"));
    let player = &mut app.player;
    player.track = Some(track(0));
    player.generation = 1;
    player.clock = Clock { position_ms: 64_000.0, at: 0.0, running: false };
    player.transport.playback = Playback::Paused;
    player.context = Some("spotify:playlist:0".into());
    player.lyrics = lyrics();
    relief::known(&app, 1.0);
    app
}
