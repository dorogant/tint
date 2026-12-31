//! A Spotify that remembers what it is told, for the walks with no plan: a few hundred songs, an account's library, and one
//! player that goes from song to song by the window's clock, on one of the account's devices or on this computer.

use super::hands::Dice;
use crate::engine::{Found, Process};
use crate::tests::pages::version;
use crate::tests::*;
use std::collections::VecDeque;
use std::sync::mpsc::Sender;
use tint_player::{Artist, CoreEvent, Engine, PlayRequest, RepeatMode, TrackInfo};
use tint_ui::transport::Repeat;

/// Song 17 is on album 2, and that is by artist 2: whose is told by the number alone.
const ON_ALBUM: usize = 8;
const ALBUMS: usize = 36;
const ARTISTS: usize = 9;
const LASTS: f64 = 215_000.0;
/// This computer's own device.
pub const HERE: &str = "tint";
/// The ones there are besides, and whether each takes commands.
const ELSEWHERE: [(&str, bool); 3] = [("desk", true), ("phone", true), ("tv", false)];

fn song(number: usize) -> String {
    let album = number / ON_ALBUM;
    track(&format!("S{number}"), &format!("A{}", album % ARTISTS), &format!("L{album}"))
}

fn album(number: usize) -> String {
    album_ref(&format!("L{number}"), &format!("A{}", number % ARTISTS))
}

fn uri(kind: &str, letter: char, number: usize) -> String {
    format!("spotify:{kind}:{}", id(&format!("{letter}{number}")))
}

pub fn song_at(number: usize) -> String {
    uri("track", 'S', number)
}

/// The number in an address or an ID of this kind.
fn number(letter: char, address: &str) -> Option<usize> {
    address.rsplit(':').next()?.trim_start_matches('0').strip_prefix(letter)?.parse().ok()
}

pub struct List {
    pub name: String,
    pub id: String,
    pub mine: bool,
    pub songs: Vec<usize>,
    /// How many changes there have been.
    version: u32,
    /// The version that is named to whoever asks, which can be one from some changes ago for a while.
    named: u32,
}

impl List {
    fn told(&self) -> String {
        let (id, name, owner) = (&self.id, serde_json::to_string(&self.name).unwrap(), if self.mine { "me" } else { "spotify" });
        format!(
            r#"{{"collaborative":false,"id":"{id}","images":{IMAGES},"name":{name},"owner":{{"display_name":"{owner}","id":"{owner}"}},"snapshot_id":"{}","items":{{"total":{}}},"type":"playlist","uri":"spotify:playlist:{id}"}}"#,
            version(self.named),
            self.songs.len()
        )
    }

    fn change(&mut self, change: impl FnOnce(&mut Vec<usize>)) -> Option<Reply> {
        change(&mut self.songs);
        self.version += 1;
        snapshot(self.version)
    }
}

fn snapshot(changes: u32) -> Option<Reply> {
    Reply::json(format!(r#"{{"snapshot_id":"{}"}}"#, version(changes)))
}

/// What is on, or was when it was paused.
#[derive(Clone)]
struct Music {
    device: &'static str,
    context: Option<String>,
    songs: Vec<usize>,
    at: usize,
    /// Put in front of the others by hand, the next first.
    ahead: VecDeque<usize>,
    /// The song that is on: one of `songs`, or one that was `ahead`.
    song: usize,
    runs: bool,
    ms: f64,
    since: f64,
}

/// What the engine here last said of it.
#[derive(Default, PartialEq)]
struct Told {
    song: Option<usize>,
    runs: Option<bool>,
    here: Option<bool>,
    volume: Option<u32>,
    shuffle: Option<bool>,
    repeat: Option<Repeat>,
    /// Goes up with every place gone to.
    jumps: usize,
}

pub struct World {
    pub now: f64,
    dice: Dice,
    /// How many of a hundred requests come to nothing, one way or another.
    pub trouble: usize,
    /// It may name a version of a playlist that others have followed since.
    pub trails: bool,
    /// An answer takes a moment.
    slow: bool,
    /// Until when somebody was asked to wait.
    pub busy: Instant,
    pub lists: Vec<List>,
    pub liked: Vec<usize>,
    pub saved: Vec<usize>,
    pub followed: Vec<usize>,
    made: usize,
    music: Option<Music>,
    volumes: [(&'static str, u32); 4],
    pub shuffle: bool,
    pub repeat: Repeat,
    jumps: usize,
    engine: Option<Sender<CoreEvent>>,
    /// What the engine will say, and when.
    says: VecDeque<(f64, CoreEvent)>,
    told: Told,
}

/// How a request comes to nothing.
enum Trouble {
    Refused(u16),
    Busy,
    /// It never arrives.
    Lost,
    /// It is done, and nobody hears of it.
    Unheard,
}

impl World {
    pub fn new(seed: u64) -> World {
        let mut dice = Dice::new(seed ^ 0x5eed);
        let any = |dice: &mut Dice, count: usize| -> Vec<usize> { (0..count).map(|_| dice.below(ALBUMS * ON_ALBUM)).collect() };
        let list = |name: &str, mine: bool, songs: Vec<usize>| List { name: name.into(), id: id(name), mine, songs, version: 0, named: 0 };
        let lists = vec![
            list("Mine", true, any(&mut dice, 12)),
            list("Long", true, any(&mut dice, 230)),
            list("Empty", true, Vec::new()),
            list("Radar", false, any(&mut dice, 30)),
            list("Twice", true, [3, 4, 3, 5, 3].into()),
        ];
        let mut liked = any(&mut dice, 120);
        liked.sort();
        liked.dedup();
        World {
            now: 0.0,
            trouble: dice.of(&[0, 4, 15, 40]),
            trails: true,
            slow: true,
            busy: Instant::now(),
            lists,
            liked,
            saved: (0..14).map(|album| album * 2).collect(),
            followed: vec![1, 4, 6],
            made: 0,
            music: None,
            volumes: [(HERE, 50), ("desk", 40), ("phone", 100), ("tv", 20)],
            shuffle: false,
            repeat: Repeat::Off,
            jumps: 0,
            engine: None,
            says: VecDeque::new(),
            told: Told::default(),
            dice,
        }
    }

    // MARK: What is on

    /// The song that is on, whether it runs, where it is, and on which device.
    pub fn on(&self) -> Option<(usize, bool, f64, &'static str)> {
        self.music.as_ref().map(|music| (music.song, music.runs, self.place(music), music.device))
    }

    pub fn volume(&self) -> u32 {
        let device = self.music.as_ref().map_or(HERE, |music| music.device);
        self.volumes.iter().find(|(name, _)| *name == device).unwrap().1
    }

    fn place(&self, music: &Music) -> f64 {
        music.ms + if music.runs { (self.now - music.since) * 1000.0 } else { 0.0 }
    }

    /// The window's clock goes on, and the music with it.
    pub fn passes(&mut self, now: f64) {
        self.now = now;
        while let Some(music) = self.music.as_ref().filter(|music| music.runs && self.place(music) >= LASTS) {
            // It ended back then, however long ago that is.
            let ended = music.since + (LASTS - music.ms) / 1000.0;
            let more = self.next(true);
            let music = self.music.as_mut().unwrap();
            (music.ms, music.since, music.runs) = (0.0, ended, more);
        }
        self.tells();
        while let Some((_, event)) = self.says.pop_front_if(|(due, _)| *due <= now) {
            // Nobody listens to an engine that was let go.
            if let Some(engine) = &self.engine {
                let _ = engine.send(event);
            }
        }
    }

    /// Goes to the next song. False where there is none, which leaves the list at its start.
    fn next(&mut self, by_itself: bool) -> bool {
        let repeat = self.repeat;
        let Some(music) = self.music.as_mut() else { return false };
        self.jumps += 1;
        if by_itself && repeat == Repeat::Track {
            return true;
        }
        if let Some(song) = music.ahead.pop_front() {
            music.song = song;
            return true;
        }
        let more = music.at + 1 < music.songs.len();
        music.at = if more { music.at + 1 } else { 0 };
        music.song = music.songs[music.at];
        more || repeat != Repeat::Off
    }

    fn starts(&mut self, device: &'static str, context: Option<String>, mut songs: Vec<usize>, at: Option<usize>, ms: f64) -> Option<Reply> {
        if songs.is_empty() || at.is_some_and(|at| at >= songs.len()) {
            return Reply::status(404);
        }
        let first = at.unwrap_or(if self.shuffle { self.dice.below(songs.len()) } else { 0 });
        let song = songs[first];
        let mut at = first;
        if self.shuffle {
            songs.remove(first);
            self.mix(&mut songs);
            songs.insert(0, song);
            at = 0;
        }
        self.jumps += 1;
        let ahead = self.music.take().map_or_else(VecDeque::new, |music| music.ahead);
        self.music = Some(Music { device, context, songs, at, ahead, song, runs: true, ms, since: self.now });
        Reply::empty()
    }

    fn mix(&mut self, songs: &mut [usize]) {
        for last in (1..songs.len()).rev() {
            songs.swap(last, self.dice.below(last + 1));
        }
    }

    /// The songs of what an address stands for.
    fn songs(&self, context: &str) -> Option<Vec<usize>> {
        let (all, by) = (0..ALBUMS * ON_ALBUM, |artist: usize| move |song: &usize| song / ON_ALBUM % ARTISTS == artist);
        match context.split(':').collect::<Vec<_>>().as_slice() {
            ["spotify", "playlist", id] => self.lists.iter().find(|list| list.id == *id).map(|list| list.songs.clone()),
            ["spotify", "album", id] => number('L', id).filter(|album| *album < ALBUMS).map(|album| all.skip(album * ON_ALBUM).take(ON_ALBUM).collect()),
            ["spotify", "artist", id] => number('A', id).filter(|artist| *artist < ARTISTS).map(|artist| all.filter(by(artist)).take(10).collect()),
            ["spotify", "user", "me", "collection"] => Some(self.liked.clone()),
            _ => None,
        }
    }

    fn runs(&mut self, runs: bool) {
        let now = self.now;
        if let Some(place) = self.music.as_ref().map(|music| self.place(music)) {
            let music = self.music.as_mut().unwrap();
            (music.ms, music.since, music.runs) = (place, now, runs);
        }
    }

    fn goes_to(&mut self, ms: f64) {
        self.jumps += 1;
        let now = self.now;
        if let Some(music) = self.music.as_mut() {
            (music.ms, music.since) = (ms.min(LASTS), now);
        }
    }

    fn skips(&mut self, back: bool) {
        self.jumps += 1;
        let now = self.now;
        if back {
            let Some(music) = self.music.as_mut() else { return };
            music.at = music.at.saturating_sub(1);
            music.song = music.songs[music.at];
        } else {
            self.next(false);
        }
        if let Some(music) = self.music.as_mut() {
            (music.ms, music.since, music.runs) = (0.0, now, true);
        }
    }

    fn shuffles(&mut self, on: bool) {
        self.shuffle = on;
        let Some(mut music) = self.music.take() else { return };
        let mut rest = music.songs.split_off(music.at + 1);
        if on { self.mix(&mut rest) } else { rest.sort() }
        music.songs.extend(rest);
        self.music = Some(music);
    }

    /// Nothing is on, and every answer is there at once.
    pub fn rests(&mut self) {
        self.slow = false;
        self.runs(false);
    }

    /// Somebody has the phone in their hand.
    pub fn elsewhere(&mut self) -> String {
        let (which, mine) = (self.dice.below(9), self.dice.of(&[0, 1, 2, 4]));
        match which {
            0 | 1 => {
                let album = self.dice.below(ALBUMS);
                let context = self.dice.of(&["Mine", "Long", "Radar", ""]);
                let context = if context.is_empty() { uri("album", 'L', album) } else { format!("spotify:playlist:{}", id(context)) };
                let device = self.dice.of(&["desk", "phone", "tv"]);
                let songs = self.songs(&context).unwrap_or_default();
                self.starts(device, Some(context.clone()), songs, None, 0.0);
                format!("{context} starts on the {device}")
            }
            2 => {
                let runs = self.music.as_ref().is_some_and(|music| music.runs);
                self.runs(!runs);
                format!("elsewhere it is {}", if runs { "paused" } else { "played" })
            }
            3 => {
                self.skips(false);
                "elsewhere it is skipped".into()
            }
            4 => {
                let volume = self.dice.below(101) as u32;
                self.volumes[1 + self.dice.below(3)].1 = volume;
                format!("a device is turned to {volume}")
            }
            5 | 6 => {
                let song = self.dice.below(ALBUMS * ON_ALBUM);
                let list = &mut self.lists[mine];
                list.change(|songs| songs.insert(0, song));
                format!("S{song} comes to the front of {} elsewhere", list.name)
            }
            7 => {
                let list = &mut self.lists[mine];
                list.change(|songs| songs.truncate(songs.len().saturating_sub(1)));
                format!("the last song of {} is taken out elsewhere", list.name)
            }
            _ => {
                self.lists[mine].name.push('\'');
                format!("{} has another name", self.lists[mine].name)
            }
        }
    }

    /// The phone hands its music over to this computer, or starts some here.
    pub fn comes_here(&mut self) -> String {
        if self.music.is_none() {
            self.starts(HERE, None, vec![7, 8, 9], None, 0.0);
        }
        self.music.as_mut().unwrap().device = HERE;
        self.runs(true);
        "a phone hands its music over to this computer".into()
    }

    // MARK: The engine on this computer

    /// What the engine would say of what has changed since it last said anything, a moment later.
    fn tells(&mut self) {
        let Some(music) = self.music.as_ref().filter(|_| self.engine.is_some()) else { return };
        let (here, song, runs, place) = (music.device == HERE, music.song, music.runs, self.place(music));
        let is = Told {
            song: Some(song),
            runs: Some(runs),
            here: Some(here),
            volume: Some(self.volume()),
            shuffle: Some(self.shuffle),
            repeat: Some(self.repeat),
            jumps: self.jumps,
        };
        if is == self.told {
            return;
        }
        let was = std::mem::replace(&mut self.told, is);
        let mut says = Vec::new();
        if was.song != Some(song) {
            let album = song / ON_ALBUM;
            says.push(CoreEvent::Track(TrackInfo {
                uri: song_at(song),
                name: format!("S{song}"),
                artists: vec![Artist { name: format!("A{}", album % ARTISTS), uri: Some(uri("artist", 'A', album % ARTISTS)) }],
                album: Some(format!("L{album}")),
                duration_ms: LASTS,
                explicit: false,
                cover_url: None,
            }));
        }
        if was.runs != Some(runs) || was.song != Some(song) || was.jumps != self.jumps {
            says.push(if runs { CoreEvent::Playing { position_ms: place } } else { CoreEvent::Paused { position_ms: place } });
        }
        says.push(CoreEvent::Volume { volume: tint_soloist::protocol::spotify_volume(f64::from(self.volume())) });
        says.push(CoreEvent::Shuffle { shuffle: self.shuffle });
        says.push(CoreEvent::RepeatMode { mode: match self.repeat {
            Repeat::Off => RepeatMode::Off,
            Repeat::Context => RepeatMode::Context,
            Repeat::Track => RepeatMode::Track,
        } });
        if was.here != Some(here) {
            says.push(if here { CoreEvent::DeviceActive } else { CoreEvent::DeviceInactive });
        }
        let due = self.now + f64::from(self.dice.between(0.0, 0.25));
        // It never says one thing before another that came first.
        let due = self.says.back().map_or(due, |(last, _)| due.max(*last));
        self.says.extend(says.into_iter().map(|event| (due, event)));
    }

    fn says(&mut self, event: CoreEvent) {
        let due = self.now + f64::from(self.dice.between(0.0, 0.4));
        self.says.push_back((due, event));
    }

    // MARK: Over the wire

    fn trouble(&mut self) -> Option<Trouble> {
        if self.dice.below(100) >= self.trouble {
            return None;
        }
        Some(match self.dice.below(12) {
            0..5 => Trouble::Refused(self.dice.of(&[500, 502, 503])),
            5 => {
                self.busy = Instant::now() + Duration::from_secs(1);
                Trouble::Busy
            }
            6..9 => Trouble::Lost,
            _ => Trouble::Unheard,
        })
    }

    fn device(&self, request: &Request) -> Result<&'static str, Option<Reply>> {
        let named = request.param("device_id").map(|named| ELSEWHERE.iter().map(|(name, _)| *name).chain([HERE]).find(|name| *name == named));
        let device = named.unwrap_or(self.music.as_ref().map(|music| music.device)).ok_or_else(|| Reply::status(404))?;
        if ELSEWHERE.contains(&(device, false)) { Err(refused()) } else { Ok(device) }
    }

    /// None for what this one has no part in: `anything` answers it.
    fn answer(&mut self, request: &Request) -> Option<Reply> {
        let path = request.path.strip_prefix("/v1/")?;
        let parts: Vec<&str> = path.split('/').collect();
        if !self.trails || self.dice.below(8) == 0 {
            self.lists.iter_mut().for_each(|list| list.named = list.version);
        }
        let limit = request.param("limit").and_then(|limit| limit.parse().ok()).unwrap_or(50);
        let paged = |all: &[usize], told: &dyn Fn(usize) -> String| slice(request, all.len(), limit, |place| told(all[place]));
        let songs = |key: &str, all: &[usize]| {
            let told = |number| format!(r#"{{"added_at":"2026-01-01T00:00:00Z","{key}":{}}}"#, if key == "album" { album(number) } else { song(number) });
            slice(request, all.len(), limit, |place| told(all[place]))
        };
        match (request.method.as_str(), parts.as_slice()) {
            ("GET", ["me", "playlists"]) => slice(request, self.lists.len(), limit, |place| self.lists[place].told()),
            ("POST", ["me", "playlists"]) => {
                self.made += 1;
                let name = request.json()["name"].as_str().unwrap().to_owned();
                let list = List { name, id: id(&format!("Made{}", self.made)), mine: true, songs: Vec::new(), version: 0, named: 0 };
                let told = list.told();
                self.lists.insert(0, list);
                Reply::json(told)
            }
            (method, ["playlists", list, rest @ ..]) => {
                let Some(list) = self.lists.iter_mut().find(|held| held.id == *list && held.mine) else { return Reply::status(404) };
                match (method, rest) {
                    ("GET", []) if request.param("fields") == Some("snapshot_id") => snapshot(list.named),
                    ("GET", []) => Reply::json(list.told()),
                    ("GET", _) => songs("item", &list.songs),
                    _ => changed(list, request),
                }
            }
            ("GET", ["me", "tracks"]) => songs("track", &self.liked),
            ("GET", ["me", "albums"]) => songs("album", &self.saved),
            ("GET", ["me", "top", "tracks"]) => paged(&(5..45).collect::<Vec<_>>(), &song),
            ("GET", ["me", "top", "artists"]) => paged(&(0..ARTISTS).collect::<Vec<_>>(), &|number| artist(&format!("A{number}"))),
            ("GET", ["me", "following"]) => {
                let from = request.param("after").and_then(|after| number('A', after)).map_or(0, |after| self.followed.iter().take_while(|artist| **artist <= after).count());
                let items: Vec<String> = self.followed[from..].iter().map(|number| artist(&format!("A{number}"))).collect();
                Reply::json(format!(r#"{{"artists":{{"items":[{}],"next":null,"cursors":{{"after":null}},"total":{},"limit":50}}}}"#, items.join(","), self.followed.len()))
            }
            ("GET", ["search"]) => self.found(request),
            ("GET", ["albums", id, rest @ ..]) => {
                let Some(album_number) = number('L', id).filter(|album| *album < ALBUMS) else { return Reply::status(404) };
                let on = |place: usize| album_track(&format!("S{}", album_number * ON_ALBUM + place), &format!("A{}", album_number % ARTISTS));
                if !rest.is_empty() {
                    return slice(request, ON_ALBUM, limit, on);
                }
                let (about, tracks) = (album(album_number), page(&(0..ON_ALBUM).map(on).collect::<Vec<_>>(), ON_ALBUM, 0, false));
                Reply::json(format!(r#"{{{},"tracks":{tracks}}}"#, &about[1..about.len() - 1]))
            }
            ("GET", ["tracks", id]) => number('S', id).map_or_else(|| Reply::status(404), |number| Reply::json(song(number))),
            ("GET", ["artists"]) => {
                let named: Vec<String> = request.param("ids")?.split(',').filter_map(|id| number('A', id)).map(|number| artist(&format!("A{number}"))).collect();
                Reply::json(format!(r#"{{"artists":[{}]}}"#, named.join(",")))
            }
            ("GET", ["artists", id, rest @ ..]) => {
                let Some(whose) = number('A', id).filter(|artist| *artist < ARTISTS) else { return Reply::status(404) };
                if rest.is_empty() {
                    return Reply::json(artist(&format!("A{whose}")));
                }
                let theirs: Vec<usize> = (0..ALBUMS).filter(|album| album % ARTISTS == whose && request.param("include_groups").unwrap_or("").contains("album")).collect();
                paged(&theirs, &album)
            }
            (method, ["me", "library", ..]) => {
                let kept = |world: &mut World, uri: &str| {
                    let lists: Vec<usize> = Vec::new();
                    match uri.split(':').nth(1).unwrap_or("") {
                        "track" => (number('S', uri), std::mem::take(&mut world.liked)),
                        "album" => (number('L', uri), std::mem::take(&mut world.saved)),
                        "artist" => (number('A', uri), std::mem::take(&mut world.followed)),
                        _ => (None, lists),
                    }
                };
                let mut there = Vec::new();
                for uri in request.param("uris")?.split(',') {
                    let (named, mut all) = kept(self, uri);
                    let named = named.unwrap_or(usize::MAX);
                    there.push(all.contains(&named).to_string());
                    if method != "GET" {
                        all.retain(|number| *number != named);
                    }
                    if method == "PUT" {
                        all.insert(0, named);
                    }
                    match uri.split(':').nth(1).unwrap_or("") {
                        "track" => self.liked = all,
                        "album" => self.saved = all,
                        "artist" => {
                            all.sort();
                            self.followed = all;
                        }
                        _ => {}
                    }
                }
                if method == "GET" { Reply::json(format!("[{}]", there.join(","))) } else { Reply::empty() }
            }
            (_, ["me", "player", ..]) => self.player(request, &parts[2..]),
            _ => None,
        }
    }

    fn found(&mut self, request: &Request) -> Option<Reply> {
        let (words, offset) = (request.param("q")?, request.offset());
        if words.trim().is_empty() {
            return Reply::status(400);
        }
        let by = words.strip_prefix("artist:\"").and_then(|words| number('A', words.trim_end_matches('"')));
        let songs: Vec<usize> = (0..ALBUMS * ON_ALBUM)
            .filter(|song| by.map_or(song % 7 == words.len() % 7, |artist| song / ON_ALBUM % ARTISTS == artist))
            .collect();
        let ten = |all: Vec<String>| page(&all.iter().skip(offset).take(10).cloned().collect::<Vec<_>>(), all.len(), offset, offset + 10 < all.len());
        let tracks = ten(songs.into_iter().map(song).collect());
        if by.is_some() {
            return Reply::json(format!(r#"{{"tracks":{tracks}}}"#));
        }
        let artists = ten((0..4).map(|number| artist(&format!("A{number}"))).collect());
        let (albums, lists) = (ten((0..ALBUMS).map(album).collect()), ten(self.lists.iter().map(List::told).collect()));
        Reply::json(format!(r#"{{"tracks":{tracks},"artists":{artists},"albums":{albums},"playlists":{lists}}}"#))
    }

    fn player(&mut self, request: &Request, what: &[&str]) -> Option<Reply> {
        let of = |name: &str| request.param(name).and_then(|value| value.parse::<f64>().ok());
        let runs = self.music.as_ref().is_some_and(|music| music.runs);
        match (request.method.as_str(), what) {
            ("GET", ["recently-played"]) => Reply::json(page(&(0..20).map(|number| played(&song(number * 3), None)).collect::<Vec<_>>(), 20, 0, false)),
            ("GET", []) => {
                let Some(music) = &self.music else { return Reply::empty() };
                let (name, volume) = (music.device, self.volume());
                let context = music.context.as_ref().map_or("null".into(), |uri| format!(r#"{{"type":"{}","uri":"{uri}"}}"#, uri.split(':').nth(1).unwrap()));
                Reply::json(format!(
                    r#"{{"device":{{"id":"{name}","name":"{name}","type":"Computer","is_active":true,"is_restricted":{},"volume_percent":{volume},"supports_volume":true}},"is_playing":{},"shuffle_state":{},"repeat_state":"{}","progress_ms":{},"context":{context},"item":{}}}"#,
                    name == "tv",
                    music.runs,
                    self.shuffle,
                    ["off", "context", "track"][self.repeat as usize],
                    self.place(music) as u32,
                    song(music.song)
                ))
            }
            ("GET", ["devices"]) => {
                let active = self.music.as_ref().map(|music| music.device);
                let mut all: Vec<String> = ELSEWHERE.iter().map(|(name, takes)| device(name, active == Some(name), !takes)).collect();
                if self.engine.is_some() {
                    all.push(device(HERE, active == Some(HERE), false));
                }
                devices(&all)
            }
            ("GET", ["queue"]) => {
                let Some(music) = &self.music else { return Reply::json(r#"{"currently_playing":null,"queue":[]}"#) };
                let next = music.ahead.iter().chain(&music.songs[music.at + 1..]).take(20).map(|number| song(*number)).collect::<Vec<_>>();
                Reply::json(format!(r#"{{"currently_playing":{},"queue":[{}]}}"#, song(music.song), next.join(",")))
            }
            ("PUT", []) => {
                let named = request.json()["device_ids"][0].as_str().unwrap().to_owned();
                let Some((device, _)) = ELSEWHERE.iter().chain([&(HERE, true)]).find(|(name, takes)| *name == named && *takes) else { return refused() };
                let Some(music) = self.music.as_mut() else { return Reply::status(404) };
                music.device = device;
                Reply::empty()
            }
            _ => {
                let device = match self.device(request) {
                    Ok(device) => device,
                    Err(reply) => return reply,
                };
                match what {
                    ["play"] if !request.body.is_empty() => {
                        let body = request.json();
                        let ms = body["position_ms"].as_f64().unwrap_or(0.0);
                        let named: Option<Vec<usize>> = body["uris"].as_array().map(|uris| uris.iter().filter_map(|uri| number('S', uri.as_str()?)).collect());
                        let context = body["context_uri"].as_str().map(str::to_owned);
                        let Some(songs) = named.or_else(|| self.songs(context.as_deref()?)) else { return Reply::status(404) };
                        let song = body["offset"]["uri"].as_str().and_then(|uri| number('S', uri)).and_then(|song| songs.iter().position(|other| *other == song));
                        let at = body["offset"]["position"].as_u64().map(|at| at as usize).or(song);
                        self.starts(device, context, songs, at, ms)
                    }
                    ["play" | "pause"] if self.music.is_none() || runs == (what == ["play"]) => refused(),
                    ["play" | "pause"] => {
                        self.music.as_mut().unwrap().device = device;
                        self.runs(!runs);
                        Reply::empty()
                    }
                    ["next" | "previous"] => {
                        self.skips(what == ["previous"]);
                        Reply::empty()
                    }
                    ["seek"] => {
                        self.goes_to(of("position_ms")?);
                        Reply::empty()
                    }
                    ["shuffle"] => {
                        self.shuffles(request.param("state") == Some("true"));
                        Reply::empty()
                    }
                    ["repeat"] => {
                        self.repeat = match request.param("state") {
                            Some("track") => Repeat::Track,
                            Some("context") => Repeat::Context,
                            _ => Repeat::Off,
                        };
                        Reply::empty()
                    }
                    ["volume"] => {
                        self.volumes.iter_mut().find(|(name, _)| *name == device).unwrap().1 = of("volume_percent")? as u32;
                        Reply::empty()
                    }
                    ["queue"] => {
                        let song = number('S', request.param("uri")?)?;
                        self.music.as_mut()?.ahead.push_back(song);
                        Reply::empty()
                    }
                    _ => None,
                }
            }
        }
    }
}

fn refused() -> Option<Reply> {
    Some(Reply { status: 403, body: r#"{"error":{"status":403,"message":"Player command failed: Restriction violated"}}"#.into(), wait: 0 })
}

/// A playlist's songs are changed as `request` says.
fn changed(list: &mut List, request: &Request) -> Option<Reply> {
    let body = request.json();
    let named = |uris: &Value| -> Vec<usize> {
        uris.as_array().unwrap().iter().filter_map(|uri| number('S', uri.as_str().or_else(|| uri["uri"].as_str())?)).collect()
    };
    match request.method.as_str() {
        "POST" => {
            let (new, at) = (named(&body["uris"]), body["position"].as_u64().map_or(list.songs.len(), |at| at as usize));
            list.change(|songs| drop(songs.splice(at..at, new)))
        }
        "DELETE" => {
            let out = named(&body["items"]);
            list.change(|songs| songs.retain(|song| !out.contains(song)))
        }
        // The places are those of the songs it has now, whatever version comes with them.
        _ => {
            let place = |name: &str| body[name].as_u64().unwrap() as usize;
            let (from, to) = (place("range_start"), place("insert_before"));
            list.change(|songs| {
                let song = songs.remove(from);
                songs.insert(if to > from { to - 1 } else { to }, song);
            })
        }
    }
}

/// How the made-up Spotify answers for `world`: after a moment, and not always.
pub fn over(world: Arc<Mutex<World>>) -> impl Fn(&Request) -> Option<Reply> + Send + Sync + 'static {
    move |request| {
        let (moment, trouble) = {
            let mut world = world.lock().unwrap();
            let slowest = if world.slow { world.dice.of(&[2, 10, 10, 60]) } else { 1 };
            (world.dice.below(slowest) as u64, world.trouble())
        };
        std::thread::sleep(Duration::from_millis(moment));
        match trouble {
            Some(Trouble::Refused(status)) => return Reply::status(status),
            Some(Trouble::Busy) => return Reply::status(429).map(|reply| Reply { wait: 1, ..reply }),
            Some(Trouble::Lost) => return Reply::lost(),
            _ => {}
        }
        let answer = world.lock().unwrap().answer(request);
        if matches!(trouble, Some(Trouble::Unheard)) { Reply::lost() } else { answer }
    }
}

/// The engine of the same account: what it is told is done at once and said a moment later.
struct Soloist(Arc<Mutex<World>>);

impl Soloist {
    fn told(&self, what: impl FnOnce(&mut World)) {
        let mut world = self.0.lock().unwrap();
        what(&mut world);
        world.tells();
    }
}

impl Engine for Soloist {
    fn start(&self, _: &str, _: u16) {
        self.told(|world| {
            world.told = Told::default();
            world.says(CoreEvent::Connected { username: "Tint".into() });
        });
    }

    fn log_out(&self) {}

    fn load(&self, request: &PlayRequest) -> bool {
        self.told(|world| {
            let named = request.tracks.as_ref().map(|uris| uris.iter().filter_map(|uri| number('S', uri)).collect());
            let first = request.start_uri.as_ref().and_then(|uri| number('S', uri));
            let Some(songs) = named.or_else(|| world.songs(request.context_uri.as_deref()?)).or(first.map(|song| vec![song])) else { return };
            let at = request.start_index.map(|at| at as usize).or_else(|| songs.iter().position(|song| Some(*song) == first));
            world.starts(HERE, request.context_uri.clone(), songs, at, request.position_ms.map_or(0.0, f64::from));
        });
        true
    }

    fn play(&self) {
        self.told(|world| world.runs(true));
    }

    fn pause(&self) {
        self.told(|world| world.runs(false));
    }

    fn next(&self) {
        self.told(|world| world.skips(false));
    }

    fn previous(&self) {
        self.told(|world| world.skips(true));
    }

    fn seek(&self, position_ms: u32) {
        self.told(|world| world.goes_to(f64::from(position_ms)));
    }

    fn set_shuffle(&self, on: bool) {
        self.told(|world| world.shuffles(on));
    }

    fn set_repeat(&self, mode: RepeatMode) {
        self.told(|world| world.repeat = [Repeat::Off, Repeat::Context, Repeat::Track][mode as usize]);
    }

    fn set_volume(&self, volume: u16) -> u16 {
        let percent = u32::from(tint_soloist::protocol::percent(volume));
        self.told(|world| {
            let device = world.music.as_ref().map_or(HERE, |music| music.device);
            world.volumes.iter_mut().find(|(name, _)| *name == device).unwrap().1 = percent;
        });
        tint_soloist::protocol::spotify_volume(f64::from(percent))
    }

    fn transfer_playback(&self) {
        self.told(|world| {
            if let Some(music) = world.music.as_mut() {
                music.device = HERE;
            }
            world.runs(true);
        });
    }

    fn add_to_queue(&self, uri: &str) -> bool {
        self.told(|world| {
            if let (Some(music), Some(song)) = (world.music.as_mut(), number('S', uri)) {
                music.ahead.push_back(song);
            }
        });
        true
    }
}

impl Process for Soloist {
    fn id(&self) -> Option<u32> {
        None
    }

    fn end(&self, _: Duration) {
        let mut world = self.0.lock().unwrap();
        world.engine = None;
        // What it played stops with it.
        if world.music.as_ref().is_some_and(|music| music.device == HERE) {
            world.runs(false);
        }
    }
}

/// Finds the engine of `world`.
pub fn soloist(world: Arc<Mutex<World>>) -> Finder {
    Arc::new(move |_, _, wake| {
        let (sender, events) = mpsc::channel();
        world.lock().unwrap().engine = Some(sender);
        wake();
        Ok(Found { engine: Arc::new(Soloist(world.clone())), events, key: "a-key".into() })
    })
}
