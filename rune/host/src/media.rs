//! What the system shows of the song that is on, and the keys it hands back:
//! Control Center, the lock screen and headphones on a Mac; the panel beside the
//! volume, the lock screen and the keyboard's media keys on Windows, which reach
//! Tint this way while a game has the keyboard.
//!
//! Only a song this computer plays is shown. One on a phone is the phone's to
//! show, and its keys are the phone's. Nothing here keeps time: the system is
//! told when the song, the playing or the position changes, and moves its own
//! playhead on from there.

#[cfg(target_os = "macos")]
mod mac;
#[cfg(windows)]
mod windows;

use crate::catalog;
use crate::computer::Computer;
use rune::Waker;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use tint_artwork::Fetch;
use tint_ui::app::{Intent, State};
use tint_ui::model::Track;
use tint_ui::transport::{Command, Playback};

/// A media key, a button on headphones or in the system's panel, or the panel's
/// playhead let go of, in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    Play,
    Pause,
    /// A Mac's. Windows says which of the two it means.
    #[cfg_attr(windows, allow(dead_code))]
    Toggle,
    Next,
    Previous,
    Seek(f64),
}

/// Where the system leaves what was pressed, from whichever thread it is on.
#[derive(Clone)]
pub struct Keys {
    sender: Sender<Key>,
    wake: Waker,
}

impl Keys {
    pub fn press(&self, key: Key) {
        if self.sender.send(key).is_ok() {
            (self.wake)();
        }
    }
}

/// What the system shows of a song.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub title: String,
    pub artists: String,
    pub album: String,
    /// The address of its cover.
    pub cover: Option<String>,
    pub length_ms: f64,
}

/// The cover's side, in pixels. The largest place the system has for it is the
/// lock screen, about a hundred and fifty points.
const COVER: u32 = 300;

impl From<&Track> for Song {
    fn from(track: &Track) -> Song {
        Song {
            title: track.name.clone(),
            artists: track.artist_line(),
            album: track.album.as_ref().map(|album| album.name.clone()).unwrap_or_default(),
            cover: track.art.as_ref().and_then(|art| catalog::source(art, COVER)).map(str::to_owned),
            length_ms: track.duration_ms,
        }
    }
}

/// The system's side of it. Everything is called on the interface's thread.
pub trait Panel {
    /// The song to show, with `moved` right after it. The cover handed over before
    /// is still its own while the address is the same. Or none: what the system
    /// shows of Tint then goes away.
    fn song(&mut self, song: Option<&Song>);
    /// Whether it plays, and how far into it that is.
    fn moved(&mut self, playing: bool, position_ms: f64);
    /// True for a system that has to be handed the cover's file.
    fn wants_covers(&self) -> bool {
        false
    }
    /// The file of the cover of the song shown, with `moved` right after it.
    fn cover(&mut self, _file: Vec<u8>) {}
}

/// A position the system can't have worked out by itself: the song was seeked.
const JUMP_MS: f64 = 1000.0;

/// Whether the song played when the system was last told, how far into it that
/// was, and when, on the app clock.
#[derive(Clone, Copy)]
struct Told {
    playing: bool,
    position_ms: f64,
    at: f64,
}

pub struct Media {
    computer: Arc<dyn Computer>,
    keys: Keys,
    pressed: Receiver<Key>,
    /// The system's panel, joined with the first song: before that Tint has
    /// nothing to do with the keys. None for a computer without one.
    panel: Option<Box<dyn Panel>>,
    shown: Option<Track>,
    told: Option<Told>,
    /// The cover of the song shown, on its way.
    cover: Option<Receiver<Vec<u8>>>,
    /// Where that one is from, or the one the panel has.
    address: Option<String>,
}

impl Media {
    pub fn new(computer: Arc<dyn Computer>, wake: Waker) -> Media {
        let (sender, pressed) = mpsc::channel();
        let keys = Keys { sender, wake };
        Media { computer, keys, pressed, panel: None, shown: None, told: None, cover: None, address: None }
    }

    /// With no window to have a cover from.
    #[cfg(test)]
    pub fn follow(&mut self, state: &State, here: bool) {
        self.follow_from(state, here, None);
    }

    /// The computer slept. The system reckons by the time of day, and moved its playhead on meanwhile.
    pub fn woke(&mut self) {
        self.told = None;
    }

    /// Tells the system of what has changed. `here` is whether the song on the
    /// player is one that this computer plays. `covers` is where the window has its
    /// cover from, and so the panel too: the window asks for the same address in the
    /// same poll, and what it has kept needn't be downloaded.
    pub fn follow_from(&mut self, state: &State, here: bool, covers: Option<Arc<dyn Fetch>>) {
        let player = &state.player;
        let track = player.track.as_ref().filter(|_| here);
        if self.shown.as_ref() != track {
            self.shown = track.cloned();
            self.told = None;
            if self.panel.is_none() && self.shown.is_some() {
                self.panel = self.computer.panel(self.keys.clone());
            }
            if let Some(panel) = &mut self.panel {
                let song = track.map(Song::from);
                panel.song(song.as_ref());
                let address = song.and_then(|song| song.cover).filter(|_| panel.wants_covers());
                // The rest of a song may become known after its cover, and the next one may share it.
                if self.address != address {
                    self.cover = address.clone().map(|address| self.fetch(address, covers));
                    self.address = address;
                }
            }
        }
        let (Some(panel), Some(_)) = (&mut self.panel, &self.shown) else { return };
        match self.cover.as_ref().map(Receiver::try_recv) {
            None | Some(Err(TryRecvError::Empty)) => {}
            Some(Ok(file)) => {
                panel.cover(file);
                (self.cover, self.told) = (None, None);
            }
            // It couldn't be had, and is asked for again with the next thing that is known.
            Some(Err(TryRecvError::Disconnected)) => (self.cover, self.address) = (None, None),
        }
        let (playing, position_ms) = (player.clock.running, player.position_ms(state.now));
        let known = self.told.is_some_and(|told| {
            let passed = if told.playing { (state.now - told.at) * 1000.0 } else { 0.0 };
            told.playing == playing && (told.position_ms + passed - position_ms).abs() < JUMP_MS
        });
        if !known {
            panel.moved(playing, position_ms);
            self.told = Some(Told { playing, position_ms, at: state.now });
        }
    }

    fn fetch(&self, address: String, covers: Option<Arc<dyn Fetch>>) -> Receiver<Vec<u8>> {
        let (sender, cover) = mpsc::channel();
        let wake = self.keys.wake.clone();
        thread::spawn(move || {
            let file = covers.and_then(|covers| covers.fetch(&address).ok());
            if file.is_some_and(|file| sender.send(file).is_ok()) {
                wake();
            }
        });
        cover
    }

    /// The next key that was pressed, as what the listener asked for. One for a
    /// song that has gone since is dropped.
    pub fn pressed(&mut self, state: &State) -> Option<Intent> {
        loop {
            let key = self.pressed.try_recv().ok()?;
            if self.shown.is_none() {
                continue;
            }
            let playing = state.player.clock.running;
            // One that still loads plays in a moment, and can be told not to.
            let loading = state.player.transport.playback == Playback::Loading;
            return Some(match key {
                Key::Play if playing => continue,
                Key::Pause if !playing && !loading => continue,
                Key::Play => Intent::Transport(Command::Resume),
                Key::Pause | Key::Toggle => Intent::Transport(Command::TogglePlayPause),
                Key::Next => Intent::Transport(Command::Next),
                Key::Previous => Intent::Transport(Command::Previous),
                Key::Seek(position_ms) => Intent::Seek { generation: state.player.generation, position_ms },
            });
        }
    }
}

/// The panel of the computer Tint runs on.
pub fn this_computer(keys: Keys) -> Option<Box<dyn Panel>> {
    #[cfg(target_os = "macos")]
    return Some(Box::new(mac::Center::join(keys)));
    #[cfg(windows)]
    return windows::Controls::join(keys).ok().map(|controls| Box::new(controls) as Box<dyn Panel>);
}

/// The window the songs belong to, for a system whose panel belongs to one.
pub fn window(window: &rune::WindowHandle) {
    #[cfg(windows)]
    windows::remember(window);
    #[cfg(not(windows))]
    let _ = window;
}

/// The handle of Tint's window, once it is up, on the thread it belongs to.
#[cfg(windows)]
pub fn window_handle() -> Option<isize> {
    windows::handle()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use tint_artwork::FetchError;
    use tint_ui::model::{AlbumRef, ArtId, ArtistRef};
    use tint_ui::player::Clock;

    /// A panel that writes down what it is told, on a computer that has it.
    #[derive(Clone, Default)]
    pub struct Paper {
        told: Arc<Mutex<Vec<String>>>,
        /// The covers asked for.
        asked: Arc<Mutex<Vec<String>>>,
        keys: Arc<Mutex<Option<Keys>>>,
        /// Held by a test, no cover comes until it lets go.
        slow: Arc<Mutex<()>>,
    }

    impl Paper {
        pub fn told(&self) -> Vec<String> {
            std::mem::take(&mut self.told.lock().unwrap())
        }
        pub fn press(&self, key: Key) {
            self.keys.lock().unwrap().as_ref().expect("a panel that was joined").press(key);
        }
    }

    impl Panel for Paper {
        fn song(&mut self, song: Option<&Song>) {
            let line = song.map_or("nothing".into(), |song| format!("{} by {} on {}, {}", song.title, song.artists, song.album, song.cover.as_deref().unwrap_or("no cover")));
            self.told.lock().unwrap().push(line);
        }
        fn moved(&mut self, playing: bool, position_ms: f64) {
            self.told.lock().unwrap().push(format!("{} at {position_ms:.0}", if playing { "plays" } else { "paused" }));
        }
        fn wants_covers(&self) -> bool {
            true
        }
        fn cover(&mut self, file: Vec<u8>) {
            // Its own are a line of words. The window's source brings pictures.
            let line = String::from_utf8(file).unwrap_or_else(|file| format!("the picture, {} bytes", file.as_bytes().len()));
            self.told.lock().unwrap().push(line);
        }
    }

    impl Computer for Paper {
        fn panel(&self, keys: Keys) -> Option<Box<dyn Panel>> {
            *self.keys.lock().unwrap() = Some(keys);
            Some(Box::new(self.clone()))
        }
    }

    /// Covers for the tests that have no window to share them with.
    impl Fetch for Paper {
        fn fetch(&self, address: &str) -> Result<Vec<u8>, FetchError> {
            self.asked.lock().unwrap().push(address.to_owned());
            drop(self.slow.lock());
            if address.ends_with("none") { Err(FetchError::Status(404)) } else { Ok(format!("the picture at {address}").into_bytes()) }
        }
    }

    fn song(name: &str) -> Track {
        let artist = |name: &str| ArtistRef { name: name.into(), uri: None };
        Track {
            uri: format!("spotify:track:{name}"),
            name: name.into(),
            artists: vec![artist("One"), artist("Two")],
            album: Some(AlbumRef { name: "Album".into(), uri: None }),
            duration_ms: 200_000.0,
            explicit: false,
            art: Some(ArtId::from("640 https://covers.test/640\n300 https://covers.test/300\n64 https://covers.test/64")),
            playable: true,
        }
    }

    fn bench() -> (Paper, Media, State) {
        let paper = Paper::default();
        let media = Media::new(Arc::new(paper.clone()), Arc::new(|| {}));
        (paper, media, State::default())
    }

    fn start(state: &mut State, name: &str) {
        state.player.track = Some(song(name));
        state.player.generation += 1;
        state.player.clock = Clock { position_ms: 0.0, at: state.now, running: true };
    }

    #[test]
    fn the_system_is_told_of_a_song_once_and_of_what_it_couldnt_know() {
        let (paper, mut media, mut state) = bench();
        media.follow(&state, true);
        assert!(paper.keys.lock().unwrap().is_none(), "with no song there is nothing to join for");
        start(&mut state, "Rain");
        let slow = paper.slow.clone();
        let slow = slow.lock().unwrap();
        media.follow_from(&state, true, Some(Arc::new(paper.clone())));
        assert_eq!(paper.told(), ["Rain by One, Two on Album, https://covers.test/300", "plays at 0"]);
        drop(slow);

        // The cover comes when it comes, and a minute of playing says nothing new.
        let until = Instant::now() + Duration::from_secs(5);
        let mut heard = Vec::new();
        while heard.is_empty() && Instant::now() < until {
            media.follow(&state, true);
            heard = paper.told();
        }
        assert_eq!(heard, ["the picture at https://covers.test/300", "plays at 0"]);
        for frame in 0..3600 {
            state.now = f64::from(frame) / 60.0;
            media.follow(&state, true);
        }
        assert_eq!(paper.told(), Vec::<String>::new());

        // A seek, a pause, and a pause that goes on.
        state.player.clock = Clock { position_ms: 150_000.0, at: state.now, running: true };
        media.follow(&state, true);
        state.now += 2.0;
        state.player.clock = Clock { position_ms: 152_000.0, at: state.now, running: false };
        media.follow(&state, true);
        state.now += 500.0;
        media.follow(&state, true);
        assert_eq!(paper.told(), ["plays at 150000", "paused at 152000"]);
    }

    #[test]
    fn a_song_on_another_device_isnt_shown_and_one_that_moves_there_goes_away() {
        let (paper, mut media, mut state) = bench();
        start(&mut state, "Rain");
        media.follow(&state, false);
        assert!(paper.keys.lock().unwrap().is_none());
        media.follow(&state, true);
        paper.told();
        media.follow(&state, false);
        media.follow(&state, false);
        assert_eq!(paper.told(), ["nothing"]);
        // A key that was on its way when it went away is nobody's.
        paper.press(Key::Next);
        assert_eq!(media.pressed(&state), None);
    }

    /// Headphones send Play and Pause, a keyboard's one key either. A press for
    /// the state the song is in already changes nothing.
    #[test]
    fn a_key_asks_for_what_it_says() {
        let (paper, mut media, mut state) = bench();
        start(&mut state, "Rain");
        media.follow(&state, true);
        let mut answer = |state: &State, key| {
            paper.press(key);
            media.pressed(state)
        };
        let toggle = Some(Intent::Transport(Command::TogglePlayPause));
        assert_eq!(answer(&state, Key::Play), None);
        assert_eq!(answer(&state, Key::Pause), toggle);
        assert_eq!(answer(&state, Key::Toggle), toggle);
        assert_eq!(answer(&state, Key::Next), Some(Intent::Transport(Command::Next)));
        assert_eq!(answer(&state, Key::Previous), Some(Intent::Transport(Command::Previous)));
        assert_eq!(answer(&state, Key::Seek(61_000.0)), Some(Intent::Seek { generation: 1, position_ms: 61_000.0 }));
        state.player.clock.running = false;
        assert_eq!(answer(&state, Key::Pause), None);
        assert_eq!(answer(&state, Key::Play), Some(Intent::Transport(Command::Resume)));
    }

    /// Or it starts all the same, a moment after its listener wanted quiet.
    #[test]
    fn a_pause_reaches_a_song_that_still_loads() {
        let (paper, mut media, mut state) = bench();
        start(&mut state, "Rain");
        state.player.clock.running = false;
        state.player.transport.playback = Playback::Loading;
        media.follow(&state, true);
        paper.press(Key::Pause);
        assert_eq!(media.pressed(&state), Some(Intent::Transport(Command::TogglePlayPause)));
    }

    /// YouTube Music's page names the album and the length a while after the song.
    #[test]
    fn a_cover_is_asked_for_once_while_the_rest_of_the_song_becomes_known() {
        let (paper, mut media, mut state) = bench();
        // Every cover asked for until nothing more is on its way.
        let mut asked = |state: &State| {
            let until = Instant::now() + Duration::from_secs(5);
            media.follow_from(state, true, Some(Arc::new(paper.clone())));
            while media.cover.is_some() && Instant::now() < until {
                media.follow(state, true);
            }
            std::mem::take(&mut *paper.asked.lock().unwrap())
        };
        start(&mut state, "Rain");
        state.player.track.as_mut().unwrap().album = None;
        assert_eq!(asked(&state), ["https://covers.test/300"]);
        paper.told();
        state.player.track = Some(song("Rain"));
        assert!(asked(&state).is_empty());
        assert_eq!(paper.told(), ["Rain by One, Two on Album, https://covers.test/300", "plays at 0"]);
        // Another one is, and one that couldn't be had is asked for again.
        for name in ["Snow", "Hail"] {
            start(&mut state, name);
            state.player.track.as_mut().unwrap().art = Some(ArtId::from("300 https://covers.test/none"));
            assert_eq!(asked(&state), ["https://covers.test/none"], "{name}");
        }
    }

    /// A cover still on its way when the next song starts isn't shown over it.
    #[test]
    fn a_late_cover_is_dropped_with_its_song() {
        let (paper, mut media, mut state) = bench();
        start(&mut state, "Rain");
        media.follow(&state, true);
        let (_late, never) = mpsc::channel();
        media.cover = Some(never);
        start(&mut state, "Snow");
        state.player.track.as_mut().unwrap().art = None;
        media.follow(&state, true);
        assert!(media.cover.is_none());
        assert_eq!(paper.told().last().map(String::as_str), Some("plays at 0"));
    }
}
