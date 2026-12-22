//! Looks that pick themselves: the live background's preset for each song, while
//! the listener has that on (`AutoPresetController.swift` on the Mac).
//!
//! Three things may decide, and the first that can does. A look the listener put in
//! place of a picked one is that song's from then on. Then the genres Spotify has
//! for the song's artists (`genre`), which a backend looks up when it is sent
//! `Intent::Genres`: once for a song at the most, and never for one that has a look
//! already or that nobody sees. Then the sound itself (`sound`), ten seconds of the
//! frames the backgrounds get anyway.
//!
//! Choosing a look or moving a knob by hand ends all of it, as on the Mac, so the
//! switch always says whether the next song may change the look.

mod genre;
#[cfg(test)]
pub(crate) mod songs;
pub(crate) mod sound;

use crate::app::{Intent, State, Tint};
use crate::settings::{Background, Playing, Preset, known};
use crate::transport::Playback;
use crate::words::{fill, t};
use rune::{Tx, WakeKey};
use serde::{Deserialize, Serialize};
use sound::Features;

const WAKE: WakeKey = WakeKey::new(0x7469_6e74_0007);

/// How long Spotify's answer is waited for before the song is listened to instead, in seconds.
const PATIENCE: f64 = 8.0;
/// A song that plays and isn't heard for this long won't be: it plays on another device,
/// or the system doesn't let Tint hear it.
const DEAF: f64 = 6.0;
/// After the first ten seconds as many more are heard before a calm song is taken for
/// one that stays calm. A minute in all, as on the Mac.
const WINDOWS: u8 = 5;

/// What Spotify is to be asked for: the genres of a song's artists. The answer goes to `Looks::answer`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// The song's address. An answer that comes after it has ended is dropped by it.
    pub song: String,
    /// Its artists' addresses, the one credited first in front.
    pub artists: Vec<String>,
}

/// What the switch says of the song that is on.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Status {
    Choosing,
    /// The listener once chose this one for the song.
    Chosen(Preset),
    /// From this genre, as Spotify writes it.
    Genre(Preset, String),
    Sound(Preset),
    /// Nobody could say, so the look stays as it was.
    Unknown(Preset),
}

impl Status {
    pub fn caption(&self) -> String {
        match self {
            Status::Choosing => t("Choosing a preset for this song…").to_owned(),
            Status::Chosen(preset) => fill("%@ · your choice for this song", &[t(preset.label())]),
            Status::Genre(preset, genre) => fill("%@ · from genre: %@", &[t(preset.label()), genre]),
            Status::Sound(preset) => fill("%@ · from the sound", &[t(preset.label())]),
            Status::Unknown(preset) => fill("%@ · no genre found", &[t(preset.label())]),
        }
    }
}

/// The looks the listener chose for songs, the latest choice last.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Kept(Vec<Choice>);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Choice {
    song: String,
    #[serde(deserialize_with = "known")]
    preset: Preset,
    /// The look itself, if it was tuned by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tuned: Option<Playing>,
}

impl Kept {
    /// Songs a look is remembered for. The oldest choice makes room for a new one.
    const MOST: usize = 500;

    fn of(&self, song: &str) -> Option<&Choice> {
        self.0.iter().find(|choice| choice.song == song)
    }

    /// True when that changed anything.
    fn keep(&mut self, choice: Choice) -> bool {
        if self.0.last() == Some(&choice) {
            return false;
        }
        self.0.retain(|known| known.song != choice.song);
        self.0.push(choice);
        let over = self.0.len().saturating_sub(Self::MOST);
        self.0.drain(..over);
        true
    }

    fn forget(&mut self, song: &str) -> bool {
        let before = self.0.len();
        self.0.retain(|known| known.song != song);
        self.0.len() != before
    }
}

/// How far finding a look for the song has come.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Stage {
    /// It has one, or there is nothing to find one by.
    #[default]
    Settled,
    /// Spotify was asked at this app-clock time.
    Asked(f64),
    /// It is listened to, from this time on. Its genre may have said something already, but only "mainstream".
    Listening { since: f64, mainstream: bool },
    /// The first ten seconds have decided. A calm start may be the way to a drop, which is what
    /// the next ones listen for: a beat has to hold for two windows in a row.
    Watching { windows: u8, beat: Option<Preset> },
}

/// What the look that picks itself knows of the song that is on, and of the ones before.
#[derive(Default)]
pub struct Looks {
    pub(crate) status: Option<Status>,
    kept: Kept,
    changed: bool,
    /// The song a look is picked for, while that is on.
    song: Option<String>,
    stage: Stage,
    genres: Option<Vec<String>>,
    /// The song whose picked look the listener has just put their own in place of.
    own: Option<String>,
}

impl Looks {
    /// Spotify's answer to a `Question`: every genre of the first artist that has any. Dropped
    /// when the song has changed since, or has its look already.
    pub fn answer(&mut self, song: &str, genres: Vec<String>) {
        if self.song.as_deref() == Some(song) && self.stage != Stage::Settled {
            self.genres = Some(genres);
        }
    }

    /// What a host kept of an earlier run.
    pub fn restore(&mut self, kept: Kept) {
        self.kept = kept;
    }

    pub fn kept(&self) -> &Kept {
        &self.kept
    }

    /// Whether there is something to keep since this was last asked.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// The song is being listened to for its look.
    pub fn listens(&self) -> bool {
        matches!(self.stage, Stage::Listening { .. } | Stage::Watching { .. })
    }
}

impl State {
    /// Changes the look by hand, which ends the automatic one (`Background::choose`, `tune`). Put in
    /// place of a look that was picked, it is that song's from then on, with all that is done to it
    /// while the song lasts. A look chosen with nothing picked is for every song and for none in particular.
    pub fn look_by_hand(&mut self, change: impl FnOnce(&mut Background)) {
        let picked = self.settings.background.automatic;
        change(&mut self.settings.background);
        let background = &self.settings.background;
        let Some(track) = self.player.track.as_ref().filter(|_| !background.automatic) else { return };
        if picked {
            self.looks.own = Some(track.uri.clone());
        }
        if self.looks.own.as_deref() == Some(track.uri.as_str()) {
            let tuned = (background.preset == Preset::Custom).then_some(background.now);
            self.looks.changed |= self.looks.kept.keep(Choice { song: track.uri.clone(), preset: background.preset, tuned });
        }
    }

    /// Forgets the listener's own choice for the song that is on. The next frame picks for it again.
    pub(crate) fn forget_look(&mut self) {
        if let Some(song) = self.looks.song.take() {
            self.looks.changed |= self.looks.kept.forget(&song);
        }
    }

    /// Puts a picked look on. The switch says where it is from.
    fn wear(&mut self, preset: Preset, status: Status) {
        self.settings.background.apply(preset);
        self.looks.status = Some(status);
    }

    /// Ends the search, with whatever look there is.
    fn settle(&mut self) {
        if self.looks.listens() {
            self.hearing.listen(false);
        }
        self.looks.stage = Stage::Settled;
        self.looks.genres = None;
    }

    /// Starts on the song that is on: with the look it has, or with what may tell. What to ask
    /// Spotify, when that is the next thing to do.
    fn look_for(&mut self, song: String) -> Option<Question> {
        self.settle();
        self.looks.song = Some(song.clone());
        if let Some(choice) = self.looks.kept.of(&song) {
            let (preset, tuned) = (choice.preset, choice.tuned);
            self.settings.background.wear(preset, tuned);
            self.looks.status = Some(Status::Chosen(preset));
            return None;
        }
        self.looks.status = Some(Status::Choosing);
        let artists = self.player.track.as_ref().map(|track| track.artists.iter().filter_map(|artist| artist.uri.clone()).collect());
        let artists: Vec<String> = artists.unwrap_or_default();
        if artists.is_empty() {
            // A local file, or a song of the other service: nobody to ask.
            self.listen(false);
            return None;
        }
        self.looks.stage = Stage::Asked(self.now);
        Some(Question { song, artists })
    }

    /// Goes by the sound. With motion off nothing analyses it, and the look stays as it is.
    fn listen(&mut self, mainstream: bool) {
        if self.settings.reduce_motion || self.still.get() {
            self.give_up();
            return;
        }
        self.hearing.listen(true);
        self.looks.stage = Stage::Listening { since: self.now, mainstream };
    }

    /// Nothing more will be known. True when the switch now says so.
    fn give_up(&mut self) -> bool {
        self.settle();
        let undecided = self.looks.status == Some(Status::Choosing);
        if undecided {
            self.looks.status = Some(Status::Unknown(self.settings.background.preset));
        }
        undecided
    }

    /// What Spotify says. It may come late, with the song being listened to already: then a
    /// genre that says enough still counts for more than the ear, and one that doesn't, or none,
    /// neither undoes what was heard nor sends the ear back to the start.
    fn told(&mut self, genres: &[String]) {
        let found = genre::suits(genres);
        let (known, specific) = (found.is_some(), found.as_ref().is_some_and(|found| found.specific));
        if matches!(self.looks.stage, Stage::Watching { .. }) && !specific {
            return;
        }
        if let Some(found) = found {
            self.wear(found.preset, Status::Genre(found.preset, found.genre));
        }
        match &mut self.looks.stage {
            _ if specific => self.settle(),
            Stage::Listening { mainstream, .. } => *mainstream |= known,
            _ => self.listen(known),
        }
    }

    /// Ten seconds of it were heard. True when they changed the look.
    fn heard(&mut self, sounds: Features) -> bool {
        let preset = sounds.preset();
        match self.looks.stage {
            Stage::Listening { mainstream, .. } => {
                self.looks.stage = Stage::Watching { windows: 0, beat: None };
                // Balanced is what the ear says when it isn't sure, and the genre's word is better than that.
                if mainstream && preset == Preset::Balanced {
                    return false;
                }
                self.wear(preset, Status::Sound(preset));
                true
            }
            Stage::Watching { windows, beat } => {
                let calm = matches!(self.settings.background.preset, Preset::Chill | Preset::Acoustic | Preset::Balanced | Preset::Subtle);
                let beats = matches!(preset, Preset::Club | Preset::HipHop | Preset::Rock);
                if calm && beats && beat == Some(preset) {
                    self.wear(preset, Status::Sound(preset));
                    self.settle();
                    return true;
                }
                if windows + 1 < WINDOWS {
                    self.looks.stage = Stage::Watching { windows: windows + 1, beat: beats.then_some(preset) };
                } else {
                    self.settle();
                }
                false
            }
            Stage::Settled | Stage::Asked(_) => false,
        }
    }

    /// Takes in what has come of the search since the last frame. True when a view reads something new.
    fn look_on(&mut self, tx: &mut Tx) -> bool {
        let now = self.now;
        if let Some(genres) = self.looks.genres.take() {
            self.told(&genres);
            return true;
        }
        match self.looks.stage {
            Stage::Settled => false,
            Stage::Asked(since) if now - since < PATIENCE => {
                tx.wake_at_key(WAKE, since + PATIENCE);
                false
            }
            Stage::Asked(_) => {
                self.told(&[]);
                true
            }
            Stage::Listening { .. } | Stage::Watching { .. } if self.settings.reduce_motion || self.still.get() => self.give_up(),
            Stage::Listening { .. } | Stage::Watching { .. } if let Some(sounds) = self.hearing.found() => self.heard(sounds),
            Stage::Listening { since, mainstream } if self.looks.status == Some(Status::Choosing) && !self.hearing.hears() => {
                if self.player.transport.playback != Playback::Playing {
                    // It can't be heard yet, and may be once it plays.
                    self.looks.stage = Stage::Listening { since: now, mainstream };
                    return false;
                }
                if now - since < DEAF {
                    tx.wake_at_key(WAKE, since + DEAF);
                    return false;
                }
                // It is listened to all the same: a player may take its time to open its sound.
                self.looks.status = Some(Status::Unknown(self.settings.background.preset));
                true
            }
            Stage::Listening { .. } | Stage::Watching { .. } => false,
        }
    }
}

/// The start of a frame, after the backend's part: gives a song that has just started its look, and
/// the one that is on a better one as more is known of it. True when a view reads something new.
pub(crate) fn follow(app: &mut Tint, tx: &mut Tx) -> bool {
    let song = app.player.track.as_ref().map(|track| track.uri.clone());
    if app.looks.own.is_some() && app.looks.own != song {
        app.looks.own = None;
    }
    let Some(song) = song.filter(|_| app.settings.background.automatic) else {
        app.settle();
        app.looks.song = None;
        return app.looks.status.take().is_some();
    };
    if !(app.visible && app.front()) {
        // Nobody sees the look, or the song isn't listened to. It gets one when the window is
        // back, unless it had one before.
        if app.looks.stage != Stage::Settled {
            let undecided = !matches!(app.looks.stage, Stage::Watching { .. });
            app.settle();
            app.looks.song = app.looks.song.take().filter(|_| !undecided);
        }
        return false;
    }
    let mut changed = false;
    if app.looks.song.as_ref() != Some(&song) {
        if let Some(question) = app.look_for(song) {
            let now = app.now;
            app.send_at(now, Intent::Genres(question));
        }
        changed = true;
    }
    changed |= app.look_on(tx);
    if changed {
        // Nobody pressed anything, and the new look is meant to be seen coming.
        tx.animated();
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::songs::{Kind, frames};
    use super::*;
    use crate::app::{self, Backend};
    use crate::backdrop::Backdrop;
    use crate::model::{ArtistRef, Track};
    use crate::settings::Settings;
    use rune::{App, AppSpec, Env, Runtime, col};
    use tint_song::SpectrumFrame;

    /// Writes down what Spotify would be asked.
    #[derive(Default)]
    struct Asked(Vec<Question>);

    impl Backend for Asked {
        fn send(&mut self, _: &mut State, intent: Intent) {
            if let Intent::Genres(question) = intent {
                self.0.push(question);
            }
        }
    }

    /// The app without its views, a window that is open, and the automatic look switched on.
    struct Rig(Runtime<Tint>);

    impl Rig {
        fn new() -> Rig {
            let spec = AppSpec { poll: Some(app::poll), ..AppSpec::new("test", app::SIZE, || Tint::new(Asked::default()), |_, _| col()) };
            let mut rig = Rig(App::new(spec).headless_runtime(app::SIZE, Env { system_dark: true, scale: 1.0 }));
            rig.0.state.settings.background.automatic = true;
            rig.wait(0.1);
            rig
        }

        fn wait(&mut self, seconds: f64) {
            for _ in 0..(seconds * 30.0).ceil() as usize {
                self.0.frame(1.0 / 30.0);
            }
        }

        /// This song starts, by these artists.
        fn song(&mut self, name: &str, artists: &[&str]) {
            let credit = |id: &&str| ArtistRef { uri: Some(format!("spotify:artist:{id}")), name: (*id).to_owned() };
            self.0.state.player.track = Some(Track {
                uri: format!("spotify:track:{name}"),
                name: name.into(),
                artists: artists.iter().map(credit).collect(),
                album: None,
                duration_ms: 200_000.0,
                explicit: false,
                art: None,
                playable: true,
            });
            self.0.state.player.transport.playback = Playback::Playing;
            self.wait(0.1);
        }

        fn says(&mut self, song: &str, genres: &[&str]) {
            let genres = genres.iter().map(|genre| (*genre).to_owned()).collect();
            self.0.state.looks.answer(&format!("spotify:track:{song}"), genres);
            self.wait(0.1);
        }

        /// It sounds like this from here on. Every look that made of it, in order.
        fn sounds(&mut self, songs: &[(Kind, f32)]) -> Vec<Preset> {
            self.hears(frames(songs))
        }

        fn hears(&mut self, frames: impl IntoIterator<Item = SpectrumFrame>) -> Vec<Preset> {
            let mut looks = Vec::new();
            let mut last = self.look().preset;
            for frame in frames {
                self.0.state.hearing.hear(frame);
                self.0.frame(1.0 / 30.0);
                if self.look().preset != last {
                    last = self.look().preset;
                    looks.push(last);
                }
            }
            looks
        }

        fn look(&self) -> &Background {
            &self.0.state.settings.background
        }

        fn status(&self) -> Option<&Status> {
            self.0.state.looks.status.as_ref()
        }

        fn listens(&self) -> bool {
            self.0.state.looks.listens()
        }

        fn by_hand(&mut self, change: impl FnOnce(&mut Background)) {
            self.0.state.look_by_hand(change);
            self.wait(0.1);
        }

        fn automatic(&mut self, on: bool) {
            self.0.state.settings.background.automatic = on;
            self.wait(0.1);
        }

        /// The songs Spotify was asked about since this was last called.
        fn asked(&mut self) -> Vec<String> {
            let asked = std::mem::take(&mut self.0.state.backend::<Asked>().expect("the backend").0);
            asked.into_iter().map(|question| question.song.replace("spotify:track:", "")).collect()
        }
    }

    #[test]
    fn a_genre_that_says_enough_picks_the_look_and_nothing_is_listened_to() {
        let mut rig = Rig::new();
        rig.song("one", &["house", "guest"]);
        let asked = std::mem::take(&mut rig.0.state.backend::<Asked>().expect("the backend").0);
        let artists = vec!["spotify:artist:house".to_owned(), "spotify:artist:guest".to_owned()];
        assert_eq!(asked, [Question { song: "spotify:track:one".into(), artists }]);
        assert_eq!((rig.status(), rig.look().preset), (Some(&Status::Choosing), Preset::default()), "it changed before anybody answered");
        rig.says("one", &["french house", "electro"]);
        assert_eq!(rig.status(), Some(&Status::Genre(Preset::Club, "french house".into())));
        assert_eq!((rig.look().preset, rig.look().automatic, rig.look().strobe), (Preset::Club, true, false));
        assert!(!rig.listens());
        // Nothing of it is asked again while the song lasts, whatever it sounds like.
        assert!(rig.sounds(&[(Kind::Pad, 12.0)]).is_empty());
        assert!(rig.asked().is_empty());
    }

    #[test]
    fn a_song_without_a_genre_gets_the_look_it_sounds_like() {
        let mut rig = Rig::new();
        rig.song("one", &["house"]);
        rig.says("one", &["deep house"]);
        rig.song("two", &["nobody"]);
        rig.says("two", &[]);
        assert_eq!((rig.status(), rig.look().preset), (Some(&Status::Choosing), Preset::Club), "the look stays while it listens");
        assert!(rig.listens() && rig.0.state.moves_with_music());
        assert_eq!(rig.sounds(&[(Kind::Pad, 11.0)]), [Preset::Chill]);
        assert_eq!(rig.status(), Some(&Status::Sound(Preset::Chill)));
    }

    #[test]
    fn pop_is_balanced_until_the_ear_knows_better() {
        let mut rig = Rig::new();
        rig.by_hand(|background| background.choose(Preset::Rock));
        rig.automatic(true);
        rig.song("one", &["star"]);
        rig.says("one", &["pop"]);
        assert_eq!((rig.look().preset, rig.status()), (Preset::Balanced, Some(&Status::Genre(Preset::Balanced, "pop".into()))));
        assert_eq!(rig.sounds(&[(Kind::Club, 11.0)]), [Preset::Club]);
        assert_eq!(rig.status(), Some(&Status::Sound(Preset::Club)));
    }

    #[test]
    fn switched_off_it_asks_nothing_and_changes_nothing() {
        let mut rig = Rig::new();
        rig.song("one", &["nobody"]);
        rig.says("one", &[]);
        assert!(rig.listens());
        rig.automatic(false);
        assert_eq!((rig.listens(), rig.status()), (false, None));
        rig.by_hand(|background| background.choose(Preset::Rock));
        rig.asked();
        rig.song("two", &["house"]);
        rig.says("two", &["deep house"]);
        assert!(rig.sounds(&[(Kind::Club, 11.0)]).is_empty());
        assert_eq!((rig.look().preset, rig.status()), (Preset::Rock, None));
        assert!(rig.asked().is_empty());
        // And nothing is kept of a look chosen while none was picked.
        assert_eq!(rig.0.state.looks.kept(), &Kept::default());
    }

    #[test]
    fn what_spotify_says_of_a_skipped_song_lands_on_no_other() {
        let mut rig = Rig::new();
        rig.song("one", &["house"]);
        rig.song("two", &["star"]);
        rig.says("one", &["deep house"]);
        assert_eq!((rig.look().preset, rig.status()), (Preset::default(), Some(&Status::Choosing)));
        rig.says("two", &["pop"]);
        assert_eq!(rig.status(), Some(&Status::Genre(Preset::Balanced, "pop".into())));
        // Nor does the ear mix the end of one song with the start of the next.
        rig.song("three", &[]);
        assert!(rig.sounds(&[(Kind::Club, 9.0)]).is_empty());
        rig.song("four", &[]);
        assert_eq!(rig.sounds(&[(Kind::Pad, 11.0)]), [Preset::Chill]);
    }

    #[test]
    fn a_song_nobody_knows_and_nobody_hears_keeps_the_look_and_says_so() {
        // With motion off nothing analyses the sound.
        let mut still = Rig::new();
        still.0.state.settings.reduce_motion = true;
        still.song("one", &["nobody"]);
        still.says("one", &[]);
        assert_eq!((still.status(), still.listens()), (Some(&Status::Unknown(Preset::Balanced)), false));
        // It plays on another device: listened to for as long as it lasts, in case.
        let mut rig = Rig::new();
        rig.song("one", &["nobody"]);
        rig.says("one", &[]);
        rig.wait(DEAF - 1.0);
        assert_eq!(rig.status(), Some(&Status::Choosing));
        rig.wait(1.5);
        assert_eq!((rig.status(), rig.listens()), (Some(&Status::Unknown(Preset::Balanced)), true));
        assert_eq!(rig.sounds(&[(Kind::Rock, 11.0)]), [Preset::Rock]);
        // Paused before it could be heard, it isn't given up on.
        rig.song("two", &[]);
        rig.0.state.player.transport.playback = Playback::Paused;
        rig.wait(DEAF * 3.0);
        assert_eq!(rig.status(), Some(&Status::Choosing));
        // And motion switched off while it listens ends that.
        rig.0.state.settings.reduce_motion = true;
        rig.wait(0.1);
        assert_eq!((rig.status(), rig.listens()), (Some(&Status::Unknown(Preset::Rock)), false));
    }

    #[test]
    fn spotify_is_not_waited_for_for_ever() {
        let mut rig = Rig::new();
        rig.song("one", &["slow"]);
        rig.wait(PATIENCE - 1.0);
        assert!(!rig.listens());
        rig.wait(1.5);
        assert!(rig.listens());
        // The answer still counts when it comes at last, and is worth more than the ear's.
        assert_eq!(rig.sounds(&[(Kind::Pad, 11.0)]), [Preset::Chill]);
        rig.says("one", &["indie rock"]);
        assert_eq!((rig.look().preset, rig.listens()), (Preset::Rock, false));
        assert_eq!(rig.asked(), ["one"]);
    }

    /// A rate limit is waited out before the answer comes, which may then be that there is none.
    #[test]
    fn a_late_answer_that_says_little_leaves_the_song_to_the_ear() {
        for little in [&[][..], &["pop"]] {
            let mut rig = Rig::new();
            rig.song("one", &["slow"]);
            rig.wait(PATIENCE + 0.5);
            assert_eq!(rig.sounds(&[(Kind::Club, 11.0)]), [Preset::Club]);
            rig.says("one", little);
            assert_eq!((rig.look().preset, rig.status()), (Preset::Club, Some(&Status::Sound(Preset::Club))), "{little:?}");
            // Nor is it decided anew by whatever comes next in the song.
            assert!(rig.sounds(&[(Kind::Pad, 25.0)]).is_empty(), "{little:?}");
        }
        // What was heard before it came still counts, and a mainstream genre is worth
        // something until the ear knows better.
        for (song, kind, little, until, heard) in [
            ("two", Kind::Club, &[][..], Preset::Subtle, Preset::Club),
            ("three", Kind::Rock, &["pop"], Preset::Balanced, Preset::Rock),
        ] {
            let mut rig = Rig::new();
            rig.by_hand(|background| background.choose(Preset::Subtle));
            rig.automatic(true);
            rig.song(song, &["slow"]);
            rig.wait(PATIENCE + 0.5);
            let mut start = frames(&[(kind, 11.0)]);
            let rest = start.split_off(6 * 30);
            assert!(rig.hears(start).is_empty());
            rig.says(song, little);
            assert_eq!(rig.look().preset, until, "{song}");
            assert_eq!(rig.hears(rest), [heard], "{song}");
        }
    }

    #[test]
    fn the_sound_decides_once_and_again_only_when_a_calm_song_drops() {
        let mut rig = Rig::new();
        rig.song("steady", &[]);
        assert_eq!(rig.sounds(&[(Kind::Club, 58.0)]), [Preset::Club]);
        assert!(rig.listens());
        assert!(rig.sounds(&[(Kind::Club, 12.0)]).is_empty());
        assert!(!rig.listens(), "a minute is enough");
        // Calm, then a beat that holds for two windows, and never again after that.
        rig.song("drop", &[]);
        assert_eq!(rig.sounds(&[(Kind::Pad, 12.0), (Kind::Club, 40.0), (Kind::Pad, 20.0), (Kind::Rock, 30.0)]), [Preset::Chill, Preset::Club]);
        assert_eq!((rig.status(), rig.listens()), (Some(&Status::Sound(Preset::Club)), false));
        // One busy window in a calm song is no drop.
        rig.song("fill", &[]);
        assert_eq!(rig.sounds(&[(Kind::Acoustic, 11.0), (Kind::Club, 8.0), (Kind::Acoustic, 45.0)]), [Preset::Acoustic]);
        assert!(rig.asked().is_empty());
    }

    #[test]
    fn a_hidden_window_asks_nothing_and_catches_up_when_it_is_back() {
        let mut rig = Rig::new();
        rig.song("one", &["house"]);
        rig.says("one", &["deep house"]);
        rig.asked();
        rig.0.state.set_visible(false, 0.0);
        for name in ["two", "three", "four"] {
            rig.song(name, &["star"]);
        }
        assert!(rig.asked().is_empty());
        assert_eq!(rig.look().preset, Preset::Club);
        rig.0.state.set_visible(true, 0.0);
        rig.wait(0.1);
        assert_eq!(rig.asked(), ["four"], "only the one that is on");
        // Hidden before the answer came, it is asked for again, and one that has its look isn't.
        rig.0.state.set_visible(false, 0.0);
        rig.wait(0.1);
        rig.says("four", &["pop"]);
        rig.0.state.set_visible(true, 0.0);
        rig.wait(0.1);
        assert_eq!(rig.asked(), ["four"]);
        rig.says("four", &["dance pop"]);
        rig.0.state.set_visible(false, 0.0);
        rig.wait(0.1);
        rig.0.state.set_visible(true, 0.0);
        rig.wait(0.1);
        assert!(rig.asked().is_empty());
        assert_eq!(rig.look().preset, Preset::Club);
    }

    #[test]
    fn choosing_by_hand_ends_it_and_a_picked_look_never_touches_the_strobe() {
        let by_hand: [fn(&mut Background); 5] = [
            |background| background.choose(Preset::Rock),
            // The one that is on already.
            |background| background.choose(Preset::Club),
            |background| background.tune(|look| look.tuning.glow = 1.7),
            |background| background.show(Backdrop::Beams),
            |background| background.show(Backdrop::Fluid),
        ];
        for (index, change) in by_hand.into_iter().enumerate() {
            let mut rig = Rig::new();
            rig.song("one", &["house"]);
            rig.says("one", &["deep house"]);
            rig.by_hand(change);
            assert_eq!((rig.look().automatic, rig.status()), (false, None), "change {index}");
        }
        for strobe in [false, true] {
            let mut rig = Rig::new();
            rig.0.state.settings.background.strobe = strobe;
            for (genre, wanted) in [("techno", Preset::Club), ("rap", Preset::HipHop), ("metal", Preset::Rock), ("ambient", Preset::Chill)] {
                rig.song(genre, &["somebody"]);
                rig.says(genre, &[genre]);
                assert_eq!((rig.look().preset, rig.look().automatic, rig.look().strobe), (wanted, true, strobe));
            }
        }
    }

    #[test]
    fn a_look_put_in_place_of_a_picked_one_is_that_songs_from_then_on() {
        let mut rig = Rig::new();
        rig.song("one", &["house"]);
        rig.says("one", &["deep house"]);
        rig.by_hand(|background| background.choose(Preset::Rock));
        assert!(rig.0.state.looks.take_changed());
        // Everything done to it while the song lasts is part of it.
        rig.by_hand(|background| background.tune(|look| look.tuning.glow = 1.7));
        let tuned = rig.look().now;
        // The next song's look is chosen with nothing picked, so it is that song's no more than any other's.
        rig.song("two", &["house"]);
        rig.by_hand(|background| background.choose(Preset::Chill));
        assert_eq!(rig.0.state.looks.kept().0.len(), 1);
        rig.asked();

        rig.automatic(true);
        rig.says("two", &["deep house"]);
        assert_eq!((rig.asked(), rig.look().preset), (vec!["two".to_owned()], Preset::Club));
        rig.song("one", &["house"]);
        assert_eq!((rig.status(), rig.look().now), (Some(&Status::Chosen(Preset::Custom)), tuned));
        assert!(rig.asked().is_empty() && !rig.listens(), "its look is known, and it was looked for");
        // It ends with the song.
        rig.song("two", &["house"]);
        rig.says("two", &["deep house"]);
        assert_eq!((rig.look().preset, rig.look().automatic), (Preset::Club, true));
        // Forgotten, the song is one like any other.
        rig.song("one", &["house"]);
        rig.asked();
        rig.0.state.forget_look();
        rig.wait(0.1);
        assert_eq!((rig.asked(), rig.status()), (vec!["one".to_owned()], Some(&Status::Choosing)));
        assert_eq!(rig.0.state.looks.kept(), &Kept::default());
        assert!(rig.0.state.looks.take_changed());
    }

    #[test]
    fn a_songs_own_knobs_are_not_what_custom_brings_back() {
        let mut rig = Rig::new();
        rig.song("one", &["house"]);
        rig.by_hand(|background| background.tune(|look| look.tuning.glow = 0.4));
        let song = rig.look().now;
        rig.song("two", &["house"]);
        rig.by_hand(|background| background.tune(|look| look.tuning.glow = 1.9));
        let last = rig.look().now;
        rig.automatic(true);
        rig.song("one", &["house"]);
        assert_eq!((rig.look().preset, rig.look().now), (Preset::Custom, song));
        rig.by_hand(|background| background.choose(Preset::Rock));
        rig.by_hand(|background| background.choose(Preset::Custom));
        assert_eq!(rig.look().now, last);
    }

    #[test]
    fn five_hundred_choices_are_kept_and_the_oldest_makes_room() {
        let choice = |index: usize| Choice { song: format!("spotify:track:{index}"), preset: Preset::Rock, tuned: None };
        let mut kept = Kept::default();
        for index in 0..Kept::MOST + 3 {
            assert!(kept.keep(choice(index)));
        }
        assert_eq!((kept.0.len(), kept.of("spotify:track:2"), kept.of("spotify:track:3")), (Kept::MOST, None, Some(&choice(3))));
        // Chosen again it is the latest, and stays a while longer.
        assert!(kept.keep(choice(3)) && !kept.keep(choice(3)));
        assert!(kept.keep(choice(9_000)) && kept.of("spotify:track:3").is_some() && kept.of("spotify:track:4").is_none());
    }

    #[test]
    fn choices_and_the_switch_outlive_the_program() {
        assert!(!Settings::default().background.automatic, "it is off until the listener wants it");
        let mut rig = Rig::new();
        rig.song("one", &["house"]);
        rig.by_hand(|background| background.choose(Preset::Rock));
        rig.automatic(true);
        rig.song("two", &["house"]);
        rig.by_hand(|background| background.tune(|look| look.tuning.glow = 1.7));
        let tuned = rig.look().now;
        rig.automatic(true);
        let file = serde_json::to_string(rig.0.state.looks.kept()).expect("the choices");
        let settings = serde_json::to_string(&rig.0.state.settings).expect("the settings");

        let mut next = Rig::new();
        next.0.state.settings = serde_json::from_str(&settings).expect("the settings");
        next.0.state.looks.restore(serde_json::from_str(&file).expect("the choices"));
        assert!(next.look().automatic && next.status().is_none());
        next.song("one", &["house"]);
        assert_eq!(next.status(), Some(&Status::Chosen(Preset::Rock)));
        next.song("two", &["house"]);
        assert_eq!((next.status(), next.look().now), (Some(&Status::Chosen(Preset::Custom)), tuned));
        assert!(next.asked().is_empty() && !next.0.state.looks.take_changed());
        // A preset of a later version is no reason to lose the others.
        let later: Kept = serde_json::from_str(r#"[{"song":"a","preset":"lava"},{"song":"b","preset":"rock"}]"#).expect("the choices");
        assert_eq!((later.of("a").map(|choice| choice.preset), later.of("b").map(|choice| choice.preset)), (Some(Preset::default()), Some(Preset::Rock)));
    }
}
