//! When a tap runs, when it takes the sound over, and every way it must give it
//! back. The computer's sound is made up: no test makes a tap, opens an output
//! or plays anything.

use super::*;
use crate::tests::tune as song;
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::mpsc;
use tint_ui::relief::Relief;
use tint_ui::settings::{Effect, Tone};

/// What the made-up computer does, and what was asked of it.
#[derive(Default)]
struct Room {
    /// "listen 7", "take 7", "play", "end" as a tap is dropped, and before that "quiet" when
    /// what Tint plays instead of the player has gone silent.
    log: Mutex<Vec<String>>,
    /// An output of Tint's is open, and the player is kept quiet. The second must never be
    /// without the first, however long the system takes over either: that would be silence.
    open: AtomicBool,
    muted: AtomicBool,
    /// The process has no sound to tap yet, or the system refuses.
    not_yet: AtomicBool,
    refuses: AtomicBool,
    /// A tap can be made, and doesn't start.
    stuck: AtomicBool,
    /// No output will open.
    no_output: AtomicBool,
    /// Deliveries with sound in them.
    heard: AtomicU64,
    ended: AtomicBool,
    place: AtomicU64,
    /// Other headphones come while the next tap is being made.
    moves: AtomicBool,
    /// Who plays for the web view, and Spotify's own app while it plays. How often either was asked.
    web: Mutex<Option<u32>>,
    app: Mutex<Option<u32>>,
    asked: AtomicU64,
    /// The end of the last output, to ask for its sound as the system would.
    speaker: Mutex<Option<Reader>>,
    /// The name of the output in use, and how often it was asked for.
    output: Mutex<Option<&'static str>>,
    looks: AtomicU64,
    /// An earlier Tint may have left the player turned down here, and how often that was put right.
    leaves: AtomicBool,
    mends: AtomicU64,
}

#[derive(Clone, Default)]
struct Made(Arc<Room>);

impl Room {
    fn mute(&self) {
        assert!(self.open.load(Ordering::Relaxed), "the player is kept quiet with nothing open to play its sound");
        self.muted.store(true, Ordering::Relaxed);
    }
}

struct Listening(Arc<Room>, Option<Arc<Ring>>);
struct Playing(Arc<Room>);

impl Desk for Made {
    fn tap(&self, process: u32, _: &Arc<Feed>, taken: Option<&Arc<Ring>>) -> Result<Box<dyn Tap>, Refused> {
        if self.0.not_yet.load(Ordering::Relaxed) {
            return Err(Refused::NotYet);
        }
        if self.0.refuses.load(Ordering::Relaxed) {
            return Err(Refused::Failed);
        }
        self.0.log.lock().unwrap().push(format!("{} {process}", if taken.is_some() { "take" } else { "listen" }));
        if self.0.moves.swap(false, Ordering::Relaxed) {
            self.0.place.fetch_add(1, Ordering::Relaxed);
        }
        Ok(Box::new(Listening(self.0.clone(), taken.cloned())))
    }

    fn takes_over(&self) -> bool {
        true
    }

    fn play(&self, sound: Reader, _: Filter, _: f64) -> Option<Box<dyn Any>> {
        if self.0.no_output.load(Ordering::Relaxed) {
            return None;
        }
        *self.0.speaker.lock().unwrap() = Some(sound);
        self.0.open.store(true, Ordering::Relaxed);
        self.0.log.lock().unwrap().push("play".into());
        Some(Box::new(Playing(self.0.clone())))
    }

    fn mend(&self, _: u32) -> bool {
        assert!(!self.0.muted.load(Ordering::Relaxed), "the player is to be quiet now");
        self.0.mends.fetch_add(1, Ordering::Relaxed);
        self.0.leaves.load(Ordering::Relaxed)
    }

    fn place(&self) -> u64 {
        self.0.place.load(Ordering::Relaxed)
    }

    fn output(&self) -> Option<Output> {
        self.0.looks.fetch_add(1, Ordering::Relaxed);
        self.0.output.lock().unwrap().map(|name| Output { id: name.to_lowercase(), name: name.into() })
    }

    fn web_player(&self) -> Option<u32> {
        self.0.asked.fetch_add(1, Ordering::Relaxed);
        *self.0.web.lock().unwrap()
    }

    fn spotify(&self) -> Option<u32> {
        self.0.asked.fetch_add(1, Ordering::Relaxed);
        *self.0.app.lock().unwrap()
    }
}

impl Tap for Listening {
    fn start(&mut self) -> bool {
        if self.0.stuck.load(Ordering::Relaxed) {
            return false;
        }
        if self.1.is_some() {
            self.0.mute();
        }
        true
    }

    fn rate(&self) -> f64 {
        48_000.0
    }

    fn heard(&self) -> u64 {
        self.0.heard.load(Ordering::Relaxed)
    }

    fn runs(&self) -> bool {
        !self.0.ended.load(Ordering::Relaxed)
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        // The player is heard again from here on. What was taken of it must not be, a moment later.
        if self.0.muted.swap(false, Ordering::Relaxed)
            && let (Some(ring), Some(speaker)) = (&self.1, &mut *self.0.speaker.lock().unwrap())
        {
            (0..4).for_each(|_| ring.write(&[0.5; 2048]));
            speaker.read(&mut [0.0; 64]);
            let echoes = speaker.read(&mut [0.0; 64]);
            self.0.log.lock().unwrap().push(if echoes { "echo" } else { "quiet" }.into());
        }
        self.0.log.lock().unwrap().push("end".into());
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        assert!(!self.0.muted.load(Ordering::Relaxed), "the output closes with the player still kept quiet");
        self.0.open.store(false, Ordering::Relaxed);
    }
}

impl Keeper {
    /// There is sound to analyse and somebody to see it.
    fn analyses(&self) -> bool {
        self.reads() == Some(Pump::INTERVAL)
    }
}

/// The keeper with a clock of the test's own, called when it asked to be.
struct Bench {
    room: Arc<Room>,
    keeper: Keeper,
    began: Instant,
    now: f64,
    due: Option<Instant>,
    /// The player is making sound, and Tint's output asks for it.
    sounds: bool,
    asks: bool,
}

impl Bench {
    fn new(known: bool) -> Bench {
        let (made, began) = (Made::default(), Instant::now());
        Bench { room: made.0.clone(), keeper: Keeper::new(Box::new(made), known, began), began, now: 0.0, due: None, sounds: true, asks: true }
    }

    fn at(&self) -> Instant {
        self.began + Duration::from_secs_f64(self.now)
    }

    /// Says what is wanted, and gives what was done about it.
    fn want(&mut self, wants: &Wants) -> Vec<String> {
        self.due = self.keeper.attend(wants, self.at());
        std::mem::take(&mut self.room.log.lock().unwrap())
    }

    /// Lets `seconds` go by with the same wish.
    fn pass(&mut self, seconds: f64) -> Vec<String> {
        let (end, wants) = (self.now + seconds, self.keeper.wants.clone());
        while let Some(due) = self.due {
            let due = due.saturating_duration_since(self.began).as_secs_f64();
            assert!(due > self.now, "asked again at once");
            if due > end {
                break;
            }
            self.now = due;
            self.room.heard.fetch_add(u64::from(self.sounds), Ordering::Relaxed);
            if self.asks && let Some(speaker) = &mut *self.room.speaker.lock().unwrap() {
                speaker.read(&mut [0.0; 64]);
            }
            self.due = self.keeper.attend(&wants, self.at());
        }
        self.now = end;
        std::mem::take(&mut self.room.log.lock().unwrap())
    }
}

fn wants(playing: bool, seen: bool, equalizer: bool) -> Wants {
    let mut equalizer = Voice { on: equalizer, ..Voice::default() };
    equalizer.tone.set(5, 3.0);
    Wants { source: Some(Source::Process(7)), playing, sounding: playing, seen, song: 1, equalizer, ..Wants::default() }
}

#[test]
fn nothing_runs_unless_a_song_plays_here_and_something_moves_with_it() {
    let mut bench = Bench::new(true);
    for idle in [Wants::default(), wants(false, true, false), wants(true, false, false), Wants { source: None, ..wants(true, true, true) }] {
        assert_eq!((bench.want(&idle), bench.due), (vec![], None));
        assert!(!bench.keeper.analyses() && !bench.keeper.feed.is_enabled());
    }
    assert_eq!(bench.want(&wants(true, true, false)), ["listen 7"]);
    assert!(bench.keeper.analyses() && bench.keeper.feed.is_enabled());
    assert!(bench.pass(60.0).is_empty(), "one tap lasts");
    // Paused, or the window out of sight: at once nothing.
    assert_eq!((bench.want(&wants(true, false, false)), bench.due), (vec!["end".into()], None));
    assert_eq!(bench.want(&wants(true, true, false)), ["listen 7"]);
    assert_eq!((bench.want(&wants(false, true, false)), bench.due), (vec!["end".into()], None));
    assert_eq!(bench.keeper.standing, Shaping::Idle);
}

/// Nobody looks, and some of what comes in the song was never heard here: it is read half as often, for a playhead
/// that shows it. What the next song lacks is known a moment after it has begun, and until then the tap stays.
#[test]
fn a_song_with_a_part_nobody_heard_is_listened_to_out_of_sight() {
    let unseen = |song, lacks| Wants { song, lacks, remembers: true, ..wants(true, false, false) };
    let mut bench = Bench::new(true);
    assert_eq!((bench.want(&Wants { remembers: false, ..unseen(1, true) }), bench.due), (vec![], None), "nothing shows how loud it was");
    assert_eq!(bench.want(&unseen(1, true)), ["listen 7"]);
    assert!(bench.keeper.reads() == Some(Pump::UNSEEN) && bench.keeper.feed.is_enabled());
    assert!(bench.pass(200.0).is_empty(), "one tap lasts");
    // Somebody looks, and looks away again.
    assert!(bench.want(&Wants { seen: true, ..unseen(1, true) }).is_empty());
    assert!(bench.keeper.analyses());
    assert!(bench.want(&unseen(1, true)).is_empty());
    assert_eq!(bench.keeper.reads(), Some(Pump::UNSEEN));
    assert!(bench.want(&unseen(2, false)).is_empty() && bench.pass(0.5).is_empty());
    assert!(bench.keeper.reads().is_none() && !bench.keeper.feed.is_enabled());
    assert!(bench.want(&unseen(2, true)).is_empty(), "another tap for the same player");
    // A song that is known costs nothing, and neither does one that is paused.
    assert!(bench.want(&unseen(3, false)).is_empty());
    assert_eq!((bench.pass(4.0), bench.due), (vec!["end".to_owned()], None));
    bench.want(&unseen(4, true));
    assert_eq!((bench.want(&wants(false, false, false)), bench.due), (vec!["end".to_owned()], None));
    // It goes on at once with a song that is known. Nothing is made for the sake of the one before.
    assert_eq!((bench.want(&unseen(5, false)), bench.due), (vec![], None));
    // Nor is one that is known a reason to go on with a tap that is there for something else.
    bench.want(&wants(true, true, false));
    assert!(bench.pass(4.0).is_empty());
    assert_eq!((bench.want(&unseen(5, false)), bench.due), (vec!["end".to_owned()], None));
}

#[test]
fn a_player_with_no_sound_yet_is_asked_again_soon_and_one_refused_ever_more_seldom() {
    let mut bench = Bench::new(false);
    bench.room.not_yet.store(true, Ordering::Relaxed);
    assert!(bench.want(&wants(true, true, false)).is_empty());
    assert!(bench.pass(1.0).is_empty());
    bench.room.not_yet.store(false, Ordering::Relaxed);
    assert_eq!(bench.pass(0.3), ["listen 7"]);

    let mut bench = Bench::new(false);
    bench.room.refuses.store(true, Ordering::Relaxed);
    bench.want(&wants(true, true, false));
    bench.pass(300.0);
    let tries = bench.keeper.refusals;
    assert!((10..16).contains(&tries), "{tries} tries in five minutes");
    // The next song that starts gets a fresh try.
    bench.room.refuses.store(false, Ordering::Relaxed);
    bench.want(&wants(false, true, false));
    assert_eq!(bench.want(&wants(true, true, false)), ["listen 7"]);
}

#[test]
fn the_equalizer_takes_a_player_over_only_once_it_was_heard() {
    // Never heard on this computer: the player stays audible until it is.
    let mut bench = Bench::new(false);
    bench.sounds = false;
    assert_eq!(bench.want(&wants(true, false, true)), ["listen 7"]);
    assert_eq!(bench.keeper.standing, Shaping::Waiting);
    assert!(!bench.keeper.feed.is_enabled(), "nobody watches: nothing is analysed");
    assert!(bench.pass(20.0).is_empty());
    bench.sounds = true;
    assert_eq!(bench.pass(2.0), ["end", "take 7", "play"]);
    assert_eq!((bench.keeper.standing, bench.keeper.known), (Shaping::On, true));

    // Known from an earlier run: from the first moment. And a pause between
    // two songs doesn't hand the sound back and forth.
    let mut bench = Bench::new(true);
    assert_eq!(bench.want(&wants(true, true, true)), ["take 7", "play"]);
    assert!(bench.want(&wants(false, true, true)).is_empty());
    assert!(!bench.keeper.analyses());
    assert!(bench.pass(2.0).is_empty());
    assert!(bench.want(&wants(true, true, true)).is_empty());
    assert!(bench.want(&wants(false, true, true)).is_empty());
    // Tint's own output goes quiet before the player is heard again.
    assert_eq!((bench.pass(4.0), bench.due), (vec!["quiet".into(), "end".into()], None));
    assert_eq!(bench.keeper.standing, Shaping::Idle);

    // Switched off, the player has its voice back at once and is still listened to.
    assert_eq!(bench.want(&wants(true, true, true)), ["take 7", "play"]);
    assert_eq!(bench.want(&wants(true, true, false)), ["quiet", "end", "listen 7"]);
}

/// Where a crash can leave the player turned down, it is put right as it plays: a few times, as its
/// output may come late, with each song, and whether or not anything else is wanted of the sound.
#[test]
fn a_player_an_earlier_tint_left_turned_down_is_put_right_as_it_plays() {
    let mends = |bench: &Bench| bench.room.mends.swap(0, Ordering::Relaxed);
    let mut bench = Bench::new(true);
    bench.room.leaves.store(true, Ordering::Relaxed);
    assert_eq!((bench.want(&wants(false, false, false)), mends(&bench)), (vec![], 0));
    bench.want(&wants(true, false, false));
    assert_eq!(mends(&bench), 1, "at once");
    assert!(bench.pass(60.0).is_empty());
    assert_eq!((mends(&bench), bench.due), (2, None), "and then nothing runs any more");
    bench.want(&Wants { song: 2, ..wants(true, false, false) });
    bench.want(&wants(false, false, false));
    bench.pass(60.0);
    assert_eq!((mends(&bench), bench.due), (1, None), "a pause ends it");
    bench.want(&wants(true, false, false));
    assert_eq!(mends(&bench), 1);
    // The equalizer has it now, and turns it up again itself.
    bench.want(&wants(true, false, true));
    bench.pass(60.0);
    assert_eq!(mends(&bench), 0);
    // Where a tap's quiet ends with the tap there is nothing to put right.
    let mut bench = Bench::new(true);
    bench.want(&wants(true, false, false));
    assert_eq!((mends(&bench), bench.due), (1, None));
}

/// Every band at nothing changes nothing. The player keeps its voice, with no second output, no
/// delay and nothing to work out.
#[test]
fn a_flat_equalizer_leaves_the_player_alone() {
    let curve = |gain| {
        let mut wants = wants(true, false, true);
        wants.equalizer.tone = Tone::default();
        wants.equalizer.tone.set(3, gain);
        wants
    };
    let mut bench = Bench::new(true);
    assert_eq!((bench.want(&curve(0.0)), bench.due), (vec![], None));
    assert_eq!(bench.keeper.standing, Shaping::Idle, "there is nothing to wait for");
    // The first band that moves takes the sound over. A drag through nothing, or a look at how it
    // sounds without, doesn't hand it back.
    assert_eq!(bench.want(&curve(2.0)), ["take 7", "play"]);
    assert!(bench.want(&curve(0.0)).is_empty() && bench.pass(20.0).is_empty());
    assert!(bench.want(&curve(-2.0)).is_empty() && bench.pass(60.0).is_empty());
    assert!(bench.want(&curve(0.0)).is_empty() && bench.pass(29.0).is_empty());
    // Left there it does.
    assert_eq!(bench.pass(2.0), ["quiet", "end"]);
    assert_eq!((bench.keeper.standing, bench.due), (Shaping::Idle, None));
}

/// An effect is heard with every band in the middle, and so is a level set by hand. A band that only
/// Pro has isn't, while it is off.
#[test]
fn whatever_can_be_heard_of_it_takes_the_sound_over() {
    let flat = |change: fn(&mut Voice)| {
        let mut wants = wants(true, false, true);
        wants.equalizer.tone = Tone::default();
        change(&mut wants.equalizer);
        wants
    };
    let echo = flat(|voice| voice.effect = Effect::Echo);
    let quieter = flat(|voice| voice.tone.trim(-3.0));
    let pro = flat(|voice| (voice.tone.pro, voice.tone.gains[0]) = (true, 2.0));
    for heard in [echo, quieter, pro] {
        assert_eq!(Bench::new(true).want(&heard), ["take 7", "play"]);
        let off = Wants { equalizer: Voice { on: false, ..heard.equalizer }, ..heard };
        assert!(Bench::new(true).want(&off).is_empty());
    }
    assert!(Bench::new(true).want(&flat(|voice| voice.tone.gains[0] = 2.0)).is_empty());
    // It is taken off again, and the player soon has its own voice back.
    let mut bench = Bench::new(true);
    assert_eq!(bench.want(&flat(|voice| voice.effect = Effect::Telephone)), ["take 7", "play"]);
    assert!(bench.want(&flat(|_| {})).is_empty() && bench.pass(29.0).is_empty());
    assert_eq!(bench.pass(2.0), ["quiet", "end"]);
}

/// Each output keeps a sound of its own, so it has to be known which one is in use. Asking costs
/// little, and nobody asks when nothing depends on it.
#[test]
fn the_output_in_use_is_looked_at_only_while_it_matters() {
    let looks = |bench: &Bench| bench.room.looks.swap(0, Ordering::Relaxed);
    let uses = |bench: &Bench, output| *bench.room.output.lock().unwrap() = output;
    let id = |bench: &Bench| bench.keeper.output.as_ref().map(|output| output.id.clone());
    let mut bench = Bench::new(true);
    uses(&bench, Some("Speakers"));
    bench.want(&wants(true, true, true));
    bench.pass(20.0);
    assert_eq!((looks(&bench), id(&bench)), (0, None));
    // At once when it begins to matter, and then once a second.
    let matters = Wants { outputs: true, ..wants(true, true, true) };
    assert!(bench.want(&matters).is_empty(), "nothing is taken over anew for it");
    assert_eq!((looks(&bench), id(&bench).as_deref()), (1, Some("speakers")));
    bench.pass(10.0);
    assert!((9..=11).contains(&looks(&bench)));
    // Headphones that come are known within a second. Between the two there may be none.
    uses(&bench, None);
    bench.pass(1.5);
    assert_eq!(id(&bench).as_deref(), Some("speakers"));
    uses(&bench, Some("Headphones"));
    bench.pass(1.0);
    assert_eq!(id(&bench).as_deref(), Some("headphones"));
    // The page can be open with nothing playing at all.
    let rests = Wants { outputs: true, ..Wants::default() };
    bench.want(&rests);
    looks(&bench);
    assert!(bench.due.is_some());
    bench.pass(5.0);
    assert!((4..=6).contains(&looks(&bench)));
    // Neither a band that is dragged nor a song that changes asks more often.
    for step in 0..100 {
        bench.now += 0.001;
        bench.want(&Wants { song: step, ..rests.clone() });
    }
    assert!(looks(&bench) <= 1);
    assert_eq!((bench.want(&Wants::default()), bench.due), (vec![], None), "and then the thread sleeps");
    bench.pass(60.0);
    assert_eq!(looks(&bench), 0);
}

#[test]
fn a_player_kept_quiet_and_not_heard_gets_its_voice_back() {
    let mut bench = Bench::new(true);
    bench.want(&wants(true, false, true));
    assert!(bench.pass(30.0).is_empty());
    bench.sounds = false;
    assert!(bench.pass(8.0).is_empty(), "a song may be quiet for a while");
    assert_eq!(bench.pass(4.0), ["quiet", "end", "listen 7"]);
    assert_eq!((bench.keeper.standing, bench.keeper.known), (Shaping::Waiting, false));
    // It was heard in this very song, so the silence may be the song's own. One that is silent all through is told of.
    assert!(bench.pass(60.0).is_empty() && !bench.keeper.deaf());
    assert_eq!(bench.want(&Wants { song: 2, ..wants(true, false, true) }), ["end", "listen 7"]);
    assert!(bench.pass(8.0).is_empty() && !bench.keeper.deaf());
    assert!(bench.pass(4.0).is_empty() && bench.keeper.deaf());
    // The permission is back.
    bench.sounds = true;
    assert_eq!(bench.pass(2.0), ["end", "take 7", "play"]);
    assert!(!bench.keeper.deaf());
}

/// A song that takes long to load, or a volume of nothing, is no sign of a permission taken away.
#[test]
fn a_player_that_makes_no_sound_yet_keeps_the_equalizer() {
    let mut bench = Bench::new(true);
    let silent = Wants { sounding: false, ..wants(true, false, true) };
    assert_eq!(bench.want(&silent), ["take 7", "play"]);
    bench.sounds = false;
    assert!(bench.pass(60.0).is_empty());
    assert_eq!((bench.keeper.standing, bench.keeper.known), (Shaping::On, true));
}

/// What an earlier run learnt may have changed since: the permission goes with a copy of Tint
/// signed anew, and the listener can take it back.
#[test]
fn a_player_heard_in_an_earlier_run_and_not_in_this_one_is_soon_given_back_and_told_of() {
    let mut bench = Bench::new(true);
    bench.sounds = false;
    assert_eq!(bench.want(&wants(true, false, true)), ["take 7", "play"]);
    assert_eq!(bench.pass(5.0), ["quiet", "end", "listen 7"], "a song that is silent from its first second");
    assert!(!bench.keeper.known && !bench.keeper.deaf());
    assert!(bench.pass(7.0).is_empty() && bench.keeper.deaf());
    // With nothing but the visuals to hear it for, nothing is ever kept quiet, and it is told of as soon.
    let mut bench = Bench::new(true);
    bench.sounds = false;
    assert_eq!(bench.want(&wants(true, true, false)), ["listen 7"]);
    assert!(bench.pass(8.0).is_empty() && !bench.keeper.deaf());
    assert!(bench.pass(4.0).is_empty() && bench.keeper.deaf());
}

#[test]
fn a_player_never_heard_is_told_of_and_listened_to_afresh_with_each_song() {
    let mut bench = Bench::new(false);
    bench.sounds = false;
    let song = |song, sounding| Wants { song, sounding, ..wants(true, true, false) };
    assert_eq!(bench.want(&song(1, false)), ["listen 7"]);
    assert!(bench.pass(60.0).is_empty() && !bench.keeper.deaf(), "it loads, or is turned down to nothing");
    assert!(bench.want(&song(2, false)).is_empty(), "nothing was missed yet");
    bench.want(&song(2, true));
    assert!(bench.pass(8.0).is_empty() && !bench.keeper.deaf());
    assert!(bench.pass(4.0).is_empty() && bench.keeper.deaf());
    // The listener may have let Tint hear it meanwhile, which a tap from before doesn't show.
    assert_eq!(bench.want(&song(3, true)), ["end", "listen 7"]);
    // And where that is, is another program's window.
    let back = |returns| Wants { returns, ..song(3, true) };
    assert_eq!(bench.want(&back(1)), ["end", "listen 7"]);
    assert!(bench.keeper.deaf(), "nothing was heard yet");
    bench.sounds = true;
    assert!(bench.pass(2.0).is_empty() && !bench.keeper.deaf());
    assert!(bench.want(&back(2)).is_empty(), "it hears");
    // Heard once, one tap lasts, through other songs and through a long silence in one.
    bench.sounds = false;
    assert!(bench.pass(60.0).is_empty() && bench.want(&song(4, true)).is_empty());
    assert!(bench.pass(60.0).is_empty() && !bench.keeper.deaf());
    // The other service's player is another matter.
    *bench.room.web.lock().unwrap() = Some(9);
    let site = Wants { source: Some(Source::WebView), ..song(5, true) };
    assert_eq!(bench.want(&site), ["end", "listen 9"]);
    assert!(bench.pass(12.0).is_empty() && bench.keeper.deaf());
}

#[test]
fn an_output_that_stops_asking_is_made_anew_twice_and_then_left_alone() {
    let mut bench = Bench::new(true);
    bench.want(&wants(true, false, true));
    bench.pass(5.0);
    bench.asks = false;
    assert_eq!(bench.pass(2.5), ["quiet", "end", "take 7", "play"]);
    assert_eq!(bench.pass(2.0), ["quiet", "end", "take 7", "play"]);
    assert_eq!(bench.pass(2.0), ["quiet", "end", "listen 7"], "the player is heard, unshaped");
    assert!(bench.pass(120.0).is_empty());
    assert_eq!(bench.keeper.standing, Shaping::Waiting);
    // Other headphones: worth another try.
    bench.asks = true;
    bench.room.place.store(2, Ordering::Relaxed);
    assert_eq!(bench.pass(1.0), ["end", "take 7", "play"]);
    // And so is the switch.
    bench.room.no_output.store(true, Ordering::Relaxed);
    bench.want(&wants(true, false, false));
    assert_eq!(bench.want(&wants(true, false, true)), ["take 7", "end", "listen 7"], "no output to play it through");
    assert!(bench.pass(60.0).is_empty());
}

/// Songs that follow each other without a gap never stop playing, so one refusal would leave the
/// equalizer off for the evening.
#[test]
fn a_player_that_couldnt_be_taken_over_is_tried_again_with_the_next_song() {
    let song = |song| Wants { song, ..wants(true, false, true) };
    let mut bench = Bench::new(true);
    bench.room.no_output.store(true, Ordering::Relaxed);
    assert_eq!(bench.want(&song(1)), ["take 7", "end", "listen 7"]);
    assert!(bench.pass(60.0).is_empty());
    bench.room.no_output.store(false, Ordering::Relaxed);
    assert_eq!(bench.want(&song(2)), ["end", "take 7", "play"]);
    // A tap that is made and doesn't start leaves the player as it was, and is tried again too.
    bench.room.stuck.store(true, Ordering::Relaxed);
    bench.want(&Wants { playing: false, source: None, ..song(2) });
    assert_eq!(bench.want(&song(2)), ["take 7", "play", "end", "listen 7", "end"]);
    bench.room.stuck.store(false, Ordering::Relaxed);
    assert_eq!(bench.want(&song(3)), ["take 7", "play"]);
    // An output that opens and then asks for nothing is another matter: every try costs six
    // seconds of silence, so it isn't tried with each song, however long they play.
    bench.asks = false;
    assert_eq!(bench.pass(10.0).last().map(String::as_str), Some("listen 7"));
    for next in 4..7 {
        assert!(bench.pass(60.0).is_empty() && bench.want(&song(next)).is_empty(), "song {next}");
    }
}

/// The system takes its time to make a tap, and what the sound goes to may change meanwhile.
#[test]
fn headphones_that_come_while_a_tap_is_made_are_noticed() {
    let mut bench = Bench::new(true);
    bench.room.moves.store(true, Ordering::Relaxed);
    assert_eq!(bench.want(&wants(true, true, true)), ["take 7", "play"]);
    assert_eq!(bench.pass(1.0), ["quiet", "end", "take 7", "play"]);
    assert!(bench.pass(60.0).is_empty());
}

#[test]
fn a_tap_that_ended_or_whose_device_changed_starts_again() {
    let mut bench = Bench::new(true);
    bench.want(&wants(true, true, true));
    bench.room.place.store(9, Ordering::Relaxed);
    assert_eq!(bench.pass(1.0), ["quiet", "end", "take 7", "play"]);
    bench.want(&wants(true, true, false));
    bench.room.ended.store(true, Ordering::Relaxed);
    assert_eq!(bench.pass(1.0), ["end", "listen 7"]);
    // Another engine, another process.
    bench.room.ended.store(false, Ordering::Relaxed);
    assert_eq!(bench.want(&Wants { source: Some(Source::Process(8)), ..wants(true, true, false) }), ["end", "listen 8"]);
}

#[test]
fn the_web_view_is_looked_for_and_never_muted_on_trust() {
    let web = |playing| Wants { source: Some(Source::WebView), ..wants(playing, true, true) };
    let mut bench = Bench::new(true);
    assert!(bench.want(&web(true)).is_empty());
    assert_eq!(bench.keeper.standing, Shaping::Waiting);
    assert!(bench.pass(3.0).is_empty());
    *bench.room.web.lock().unwrap() = Some(40);
    assert_eq!(bench.pass(0.5), ["listen 40"], "heard on this computer before, but not this process");
    assert_eq!(bench.pass(2.0), ["end", "take 40", "play"]);
    bench.sounds = false;
    assert_eq!(bench.pass(5.0), ["quiet", "end", "listen 40"]);
    // What was learned of a guessed process says nothing about Soloist.
    assert!(bench.keeper.known);
    bench.sounds = true;
    assert_eq!(bench.pass(2.0), ["end", "take 40", "play"]);
    // WebKit started another one.
    *bench.room.web.lock().unwrap() = Some(41);
    assert_eq!(bench.pass(1.5), ["quiet", "end", "listen 41"]);
}

/// Each look goes through every program that plays.
#[test]
fn the_web_view_is_not_looked_for_more_often_than_it_needs() {
    let web = |gain| {
        let mut wants = Wants { source: Some(Source::WebView), ..wants(true, true, true) };
        wants.equalizer.tone.set(1, gain);
        wants
    };
    let asked = |bench: &Bench| bench.room.asked.swap(0, Ordering::Relaxed);
    let mut bench = Bench::new(true);
    bench.want(&web(0.0));
    bench.pass(4.0);
    assert_eq!(asked(&bench), 17, "a page says it plays before there is any sound");
    bench.pass(596.0);
    assert!((140..160).contains(&asked(&bench)), "it may never be told apart");
    // The next song that starts is worth looking for at once.
    bench.want(&Wants { playing: false, ..web(0.0) });
    bench.pass(10.0);
    asked(&bench);
    *bench.room.web.lock().unwrap() = Some(40);
    assert_eq!((bench.want(&web(0.0)), asked(&bench)), (vec!["listen 40".to_owned()], 1));
    bench.pass(60.0);
    assert!((59..=62).contains(&asked(&bench)), "once a second while it is heard");
    // A band that is dragged says something new all the way.
    for step in 0..100 {
        bench.now += 0.001;
        bench.want(&web(f32::from(step as u8) / 10.0 - 5.0));
    }
    assert!(asked(&bench) <= 1);
}

#[test]
fn what_one_player_plays_is_never_taken_for_the_others() {
    let spotify = wants(true, true, false);
    let site = Wants { source: Some(Source::WebView), song: 2, ..spotify.clone() };
    let mut bench = Bench::new(true);
    assert_eq!(bench.want(&spotify), ["listen 7"]);
    // The site has begun, and its page makes no sound yet.
    assert_eq!(bench.want(&site), ["end"]);
    assert!(!bench.keeper.analyses() && !bench.keeper.feed.is_enabled());
    assert!(bench.pass(1.0).is_empty());
    *bench.room.web.lock().unwrap() = Some(40);
    assert_eq!(bench.pass(0.3), ["listen 40"]);
    assert!(bench.keeper.analyses());
    assert_eq!(bench.want(&spotify), ["end", "listen 7"]);
    assert_eq!(bench.want(&site), ["end", "listen 40"]);
    // It goes quiet for good, and nobody else is listened to in its place.
    *bench.room.web.lock().unwrap() = None;
    assert_eq!(bench.pass(30.0), ["end"]);
    // A song on another device.
    *bench.room.web.lock().unwrap() = Some(40);
    assert_eq!(bench.pass(5.0), ["listen 40"]);
    assert_eq!((bench.want(&Wants { source: None, ..site }), bench.due), (vec!["end".to_owned()], None));
}

/// What plays on another device of Spotify's may be its own app on this computer.
#[test]
fn spotifys_own_app_is_heard_while_it_plays_here_and_never_taken_over() {
    let app = |seen, equalizer| Wants { source: Some(Source::Spotify), ..wants(true, seen, equalizer) };
    let plays = |bench: &Bench, process| *bench.room.app.lock().unwrap() = process;
    let asked = |bench: &Bench| bench.room.asked.swap(0, Ordering::Relaxed);
    let mut bench = Bench::new(true);
    // A phone plays, and the app only shows what: it is looked for soon at first, then seldom.
    assert!(bench.want(&app(true, true)).is_empty());
    assert!(!bench.keeper.analyses() && !bench.keeper.feed.is_enabled());
    bench.pass(5.0);
    assert!((18..=21).contains(&asked(&bench)));
    bench.pass(60.0);
    assert!((14..=16).contains(&asked(&bench)));
    // The song comes here, and goes back to the phone.
    plays(&bench, Some(50));
    assert_eq!(bench.pass(4.0), ["listen 50"]);
    assert!(bench.keeper.analyses() && bench.keeper.feed.is_enabled());
    assert!(bench.pass(60.0).is_empty(), "heard for a minute with the equalizer on, and its sound left alone");
    assert_eq!(bench.keeper.standing, Shaping::Idle, "and the equalizer waits for nothing");
    plays(&bench, None);
    assert_eq!(bench.pass(1.0), ["end"]);
    assert!(!bench.keeper.feed.is_enabled());
    plays(&bench, Some(50));
    assert_eq!(bench.pass(0.3), ["listen 50"]);
    // It was closed and opened again.
    plays(&bench, Some(51));
    assert_eq!(bench.pass(1.0), ["end", "listen 51"]);
    // Tint's own player starts, with the equalizer that is its due, and the app has the song again.
    assert_eq!(bench.want(&wants(true, true, true)), ["end", "take 7", "play"]);
    assert_eq!(bench.want(&app(true, true)), ["quiet", "end", "listen 51"]);
    // Paused, or with nobody to see anything move, it isn't even looked for.
    for idle in [app(false, true), Wants { playing: false, ..app(true, true) }] {
        bench.want(&app(true, true));
        asked(&bench);
        assert_eq!((bench.want(&idle), bench.due), (vec!["end".to_owned()], None));
        assert!(bench.pass(60.0).is_empty());
        assert_eq!(asked(&bench), 0);
    }
}

/// Only what plays on this computer can be kept from Tint. On a phone there is nothing to allow.
#[test]
fn spotifys_own_app_unheard_is_told_of_and_a_song_on_a_phone_is_not() {
    let mut bench = Bench::new(true);
    bench.sounds = false;
    bench.want(&Wants { source: Some(Source::Spotify), ..wants(true, true, false) });
    assert!(bench.pass(60.0).is_empty() && !bench.keeper.deaf(), "it is on a phone");
    *bench.room.app.lock().unwrap() = Some(50);
    assert_eq!(bench.pass(4.0), ["listen 50"]);
    assert!(bench.pass(12.0).is_empty() && bench.keeper.deaf());
    // It moves to a phone, and nothing on this computer is left to complain of.
    *bench.room.app.lock().unwrap() = None;
    assert_eq!(bench.pass(1.0), ["end"]);
    assert!(!bench.keeper.deaf());
    // Whether Soloist can be heard is another question, which this says nothing about.
    assert!(bench.keeper.known);
}

/// The equalizer waits for the web view as long as it would hold its sound, and no longer.
#[test]
fn a_site_that_is_paused_before_it_was_found_is_not_waited_for() {
    let web = |playing| Wants { source: Some(Source::WebView), ..wants(playing, false, true) };
    let mut bench = Bench::new(true);
    bench.want(&web(true));
    bench.pass(20.0);
    assert_eq!(bench.keeper.standing, Shaping::Waiting);
    bench.want(&web(false));
    assert_eq!(bench.keeper.standing, Shaping::Waiting);
    bench.pass(3.1);
    assert_eq!((bench.keeper.standing, bench.due), (Shaping::Idle, None));
}

/// How often the feed has started afresh.
fn heard(bench: &Bench) -> u64 {
    bench.keeper.feed.read_latest(&mut [0.0; 8], &mut [0.0; 8]).1
}

#[test]
fn what_sounded_before_another_song_or_a_jump_in_one_is_forgotten() {
    let mut bench = Bench::new(true);
    let first = wants(true, true, false);
    bench.want(&first);
    let before = heard(&bench);
    bench.pass(5.0);
    assert_eq!(heard(&bench), before);
    let next = Wants { song: 2, ..first };
    assert!(bench.want(&next).is_empty(), "the tap stays");
    assert_eq!(heard(&bench), before + 1);
    assert!(bench.want(&Wants { jumps: 1, ..next.clone() }).is_empty());
    assert_eq!(heard(&bench), before + 2);
    bench.pass(5.0);
    assert_eq!(heard(&bench), before + 2);
}

/// The sound from before a pause is stale, and so is that from before the window was hidden. But the song is the same
/// after it, and what was remembered of it holds. Another song and a jump begin another passage, in a pause too.
#[test]
fn a_pause_and_a_hidden_window_leave_the_passage_as_it_was() {
    for equalizer in [false, true] {
        let mut bench = Bench::new(true);
        let playing = wants(true, true, equalizer);
        bench.want(&playing);
        bench.pass(5.0);
        let passage = bench.keeper.passage;
        for away in [wants(false, true, equalizer), wants(true, false, equalizer)] {
            let before = heard(&bench);
            bench.want(&away);
            bench.pass(60.0);
            bench.want(&playing);
            assert!(heard(&bench) > before);
            assert_eq!(bench.keeper.passage, passage);
        }
        bench.want(&Wants { jumps: 1, ..playing.clone() });
        assert_eq!(bench.keeper.passage, passage + 1);
        bench.want(&Wants { jumps: 2, ..wants(false, true, equalizer) });
        bench.want(&Wants { jumps: 2, ..playing.clone() });
        assert_eq!(bench.keeper.passage, passage + 2);
        bench.want(&Wants { jumps: 2, song: 2, ..playing });
        assert_eq!(bench.keeper.passage, passage + 3);
    }
}

/// A tune, a louder one and the first again, with something between: a pause, or a jump in the song or another one.
#[test]
fn a_tune_is_known_again_after_a_pause_and_not_after_a_jump() {
    const VERSE: [f32; 12] = [440.0, 554.0, 659.0, 494.0, 554.0, 440.0, 659.0, 554.0, 494.0, 440.0, 554.0, 659.0];
    const HOOK: [f32; 12] = [784.0, 1047.0, 932.0, 698.0, 784.0, 932.0, 1047.0, 698.0, 932.0, 1047.0, 784.0, 698.0];
    // Twelve seconds back, in thirds of a second. The first block after it is thrown away with the old sound.
    for (passage, known) in [(1, 35..=36), (2, 0..=0)] {
        let (feed, mut pump, mut phase) = (Feed::new(), Pump::new(), 0.0_f32);
        feed.set_enabled(true);
        let mut play = |notes: [f32; 12], level: f32, passage: u64| {
            let tick = |tick: usize| {
                let sample = |_| {
                    phase = (phase + notes[tick / 15] / 44_100.0).fract();
                    [level * (TAU * phase).sin(); 2]
                };
                feed.capture_interleaved(&(0..1470).flat_map(sample).collect::<Vec<_>>());
                pump.read(&feed, passage);
                pump.frame()
            };
            (0..180).map(tick).collect::<Vec<_>>()
        };
        let cuts = |frames: &[SpectrumFrame]| (0..frames.len()).filter(|at| frames[*at].cut).collect::<Vec<_>>();
        assert_eq!(cuts(&[play(VERSE, 0.026, 1), play(HOOK, 0.32, 1)].concat()), [0], "one song from its beginning");
        feed.reset();
        let again = play(VERSE, 0.026, passage);
        assert_eq!(cuts(&again), [0], "the pictures are told once, whichever it was");
        assert!(known.contains(&again.last().unwrap().layers.theme.lag_blocks), "{:?}", again.last().unwrap().layers.theme);
        assert!(again[..100].iter().all(|frame| frame.layers.theme.lag_blocks == 0), "nothing reaches across it at once");
    }
}

/// A song of sixty-four seconds, a step of it a tenth of one, a quarter as loud before its middle as after it.
fn sings(at: f64) -> f32 {
    (if at < 32.0 { 0.05 } else { 0.2 }) * (std::f64::consts::TAU * 330.0 * at).sin() as f32
}

/// Plays the song from one second to another, read once every `every` seconds, and `also` with each read.
fn plays(pump: &mut Pump, feed: &Feed, relief: &mut Relief, song: u64, (from, to): (f64, f64), every: f64, mut also: impl FnMut(&mut Pump)) {
    let block = (every * 44_100.0) as usize;
    for read in 0..((to - from) / every) as usize {
        let at = |frame: usize| from + (read * block + frame) as f64 / 44_100.0;
        feed.capture_interleaved(&(0..block).flat_map(|frame| [sings(at(frame)); 2]).collect::<Vec<_>>());
        pump.read(feed, 1);
        pump.listen(song, Place { end_ms: at(block) * 1_000.0, length_ms: 64_000.0, volume: 80 }, relief);
        also(pump);
    }
}

/// A song that is heard from its beginning to its end with nobody looking leaves nothing out: neither the half second that
/// goes by before anything is written down, nor its last step, which is over only when the song is.
#[test]
fn a_song_heard_once_from_its_beginning_to_its_end_is_known_all_through() {
    let (feed, mut pump, mut relief) = (Feed::new(), Pump::new(), Relief::default());
    feed.set_enabled(true);
    plays(&mut pump, &feed, &mut relief, 1, (0.0, 64.0), Pump::UNSEEN.as_secs_f64(), |_| {});
    let shape = relief.shape(tint_song::relief::bridged(64_000.0));
    assert!(shape.iter().all(|step| step[3] > 0.0), "{:?} is missing", shape.iter().position(|step| step[3] == 0.0));
    assert!(!relief.lacks(0, tint_song::relief::bridged(64_000.0)), "it would be listened to once more");
}

/// What is heard is written down where it is in its song, as often as it is read and whether or not it is analysed.
#[test]
fn what_is_read_is_written_down_where_it_is_in_the_song() {
    for (every, seen) in [(Pump::INTERVAL, true), (Pump::UNSEEN, false)] {
        let (feed, mut pump, mut relief) = (Feed::new(), Pump::new(), Relief::default());
        feed.set_enabled(true);
        plays(&mut pump, &feed, &mut relief, 1, (20.0, 44.0), every.as_secs_f64(), |pump| {
            if seen {
                pump.frame();
            }
        });
        let shape = relief.shape(3);
        let voices = |second: f64| shape[(second * 10.0) as usize][1];
        // The first moment after a start may still be the last song's.
        assert!(shape[195][3] == 0.0 && shape[212][3] == 1.0 && shape[430][3] == 1.0 && shape[445][3] == 0.0, "every {every:?}");
        // The quieter half is drawn 0.42 as tall as the loudest, however much quieter it is.
        assert!((voices(25.0) - 0.42).abs() < 0.03 && (voices(40.0) - 1.0).abs() < 0.05, "{} and {}, every {every:?}", voices(25.0), voices(40.0));
        assert!(voices(31.5) < 0.5 && voices(32.5) > 0.8, "it gets loud at 32 s, every {every:?}");
    }
}

/// While nobody looks the sound is read and not analysed. What the analysis remembers holds, as it does over a pause.
#[test]
fn the_analysis_starts_afresh_when_somebody_looks_again() {
    let (feed, mut pump, mut relief) = (Feed::new(), Pump::new(), Relief::default());
    feed.set_enabled(true);
    let cuts = |pump: &mut Pump, relief: &mut Relief, seconds: (f64, f64)| {
        let mut cuts = Vec::new();
        plays(pump, &feed, relief, 1, seconds, Pump::INTERVAL.as_secs_f64(), |pump| cuts.push(pump.frame().cut));
        cuts.iter().filter(|cut| **cut).count()
    };
    assert_eq!(cuts(&mut pump, &mut relief, (0.0, 2.0)), 1, "one beginning");
    assert_eq!(cuts(&mut pump, &mut relief, (2.0, 4.0)), 0);
    plays(&mut pump, &feed, &mut relief, 1, (4.0, 8.0), Pump::UNSEEN.as_secs_f64(), |_| {});
    assert_eq!(cuts(&mut pump, &mut relief, (8.0, 10.0)), 1);
    assert!(!(10..95).any(|step| relief.shape(3)[step][3] < 1.0), "the playhead has missed some of it");
}

/// A song is written down by the clock of its player. That is set now and then, by a little or by a press, and what
/// is worked out from it is the same at every poll until then.
#[test]
fn the_sounds_thread_knows_where_in_the_song_the_player_is() {
    let mut course = Course::default();
    let mut player = Player { generation: 1, volume: 0.503, ..Player::default() };
    course.follow(&player, 0.0);
    assert_eq!(course.spot, None, "there is no song");
    player.track = Some(song("a"));
    player.clock = Clock { position_ms: 10_000.0, at: 5.0, running: true };
    course.follow(&player, 7.0);
    let spot = course.spot.clone().expect("a song that plays");
    assert_eq!((&*spot.uri, spot.volume), ("a", 50));
    let place = spot.place(spot.at + Duration::from_millis(2_500));
    assert!((place.end_ms - 14_500.0).abs() < 1.0 && place.length_ms == 200_000.0, "{place:?}");
    course.follow(&player, 9.0);
    assert_eq!(course.spot.as_ref(), Some(&spot), "another one at every poll");
    // Turned down, it is where it was.
    player.volume = 0.25;
    course.follow(&player, 9.1);
    assert_eq!(course.spot, Some(Spot { volume: 25, ..spot.clone() }));
    let begins = |course: &Course| course.spot.as_ref().map(|spot| spot.position_ms);
    player.clock = Clock { position_ms: 90_000.0, at: 9.2, running: true };
    course.follow(&player, 9.2);
    assert_eq!(begins(&course), Some(90_000.0));
    player.clock.running = false;
    course.follow(&player, 9.3);
    assert_eq!(course.spot, None, "a song that stands is nowhere to be written down");
    // Another song whose clock happens to be the last one's.
    player.clock = Clock { position_ms: 0.0, at: 20.0, running: true };
    course.follow(&player, 20.0);
    (player.generation, player.track) = (2, Some(song("b")));
    course.follow(&player, 21.0);
    assert_eq!((begins(&course), &*course.spot.as_ref().unwrap().uri), (Some(1_000.0), "b"));
}

#[test]
fn a_clock_set_elsewhere_in_the_same_song_is_a_jump() {
    let mut course = Course::default();
    let mut player = Player { generation: 1, ..Player::default() };
    let mut says = |player: &mut Player, now, position_ms, running| {
        player.clock = Clock { position_ms, at: now, running };
        course.follow(player, now)
    };
    assert_eq!(says(&mut player, 5.0, 10_000.0, true), 0);
    // What a player says of its place is never quite on time, and a pause holds it.
    assert_eq!(says(&mut player, 20.0, 24_600.0, true), 0);
    assert_eq!(says(&mut player, 30.0, 34_900.0, false), 0);
    assert_eq!(says(&mut player, 90.0, 34_900.0, true), 0);
    assert_eq!(says(&mut player, 91.0, 60_000.0, true), 1);
    assert_eq!(says(&mut player, 92.0, 0.0, true), 2);
    assert_eq!(says(&mut player, 93.0, 1_000.0, true), 2);
    // Another song begins where it begins, and one jump counts once however often it is asked.
    player.generation = 2;
    assert_eq!(says(&mut player, 94.0, 120_000.0, true), 2);
    assert_eq!((course.follow(&player, 94.5), course.follow(&player, 200.0)), (2, 2));
}

/// The thread itself, with a player that plays a kick twice a second.
#[test]
fn what_plays_is_analysed_until_it_stops() {
    struct Kicks(Arc<Room>);
    struct Kicking {
        stop: Arc<AtomicBool>,
        heard: Arc<AtomicU64>,
        room: Arc<Room>,
        player: Option<JoinHandle<()>>,
    }
    impl Desk for Kicks {
        fn tap(&self, _: u32, feed: &Arc<Feed>, _: Option<&Arc<Ring>>) -> Result<Box<dyn Tap>, Refused> {
            let (stop, heard, feed) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)), feed.clone());
            self.0.log.lock().unwrap().push("listen".into());
            let player = std::thread::spawn({
                let (stop, heard) = (stop.clone(), heard.clone());
                move || {
                    let (mut frame, began) = (0usize, Instant::now());
                    while !stop.load(Ordering::Relaxed) {
                        let sound: Vec<f32> = (frame..frame + 441)
                            .flat_map(|frame| {
                                let beat = (frame % 22_050) as f32 / 44_100.0;
                                [0.8 * (-beat * 18.0).exp() * (TAU * 58.0 * beat).sin(); 2]
                            })
                            .collect();
                        feed.capture_interleaved(&sound);
                        heard.fetch_add(1, Ordering::Relaxed);
                        frame += 441;
                        std::thread::sleep((began + Duration::from_secs_f64(frame as f64 / 44_100.0)).saturating_duration_since(Instant::now()));
                    }
                }
            });
            Ok(Box::new(Kicking { stop, heard, room: self.0.clone(), player: Some(player) }))
        }
    }
    impl Tap for Kicking {
        fn rate(&self) -> f64 {
            44_100.0
        }
        fn heard(&self) -> u64 {
            self.heard.load(Ordering::Relaxed)
        }
    }
    impl Drop for Kicking {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            self.player.take().unwrap().join().unwrap();
            self.room.log.lock().unwrap().push("end".into());
        }
    }

    let room = Arc::new(Room::default());
    let relief = SharedRelief::default();
    let (frames, heard) = mpsc::channel();
    let (known, remembered) = mpsc::channel();
    let mut sound = Sound::new(Box::new(Kicks(room.clone())), Ears {
        hear: Box::new(move |frame| {
            let _ = frames.send(frame);
        }),
        remember: Box::new(move |heard| {
            let _ = known.send(heard);
        }),
        relief: relief.clone(),
        known: false,
        wake: Arc::new(|| {}),
    });
    assert!(heard.recv_timeout(Duration::from_millis(100)).is_err(), "nothing plays");
    sound.want(wants(true, true, false));
    let began = Instant::now();
    let mut kicks = 0;
    let mut loudest = 0.0f32;
    for _ in 0..60 {
        let frame = heard.recv_timeout(Duration::from_secs(5)).expect("a frame");
        kicks += usize::from(frame.layers.kick > 0.0);
        loudest = loudest.max(frame.rms);
    }
    let took = began.elapsed().as_secs_f64();
    assert!((1.8..3.0).contains(&took), "sixty frames took {took:.2} s");
    assert!(kicks >= 2 && loudest > 0.05, "{kicks} kicks, {loudest} at the loudest");
    // A window out of sight wants none of it.
    sound.want(wants(true, false, false));
    let deadline = Instant::now() + Duration::from_secs(5);
    while room.log.lock().unwrap().len() < 2 {
        assert!(Instant::now() < deadline, "it still listens");
        std::thread::sleep(Duration::from_millis(5));
    }
    while heard.try_recv().is_ok() {}
    assert!(heard.recv_timeout(Duration::from_millis(150)).is_err());
    sound.want(wants(true, true, false));
    heard.recv_timeout(Duration::from_secs(5)).expect("and it goes on");
    // Nobody looks again, and the song is one that nobody knows: it is written down for the playhead that shows it,
    // and nothing is analysed.
    let spot = Spot { uri: "song".into(), at: Instant::now(), position_ms: 10_000.0, length_ms: 64_000.0, volume: 80 };
    relief.open(Some("song".into()), Relief::default());
    sound.want(Wants { spot: Some(spot), lacks: true, remembers: true, ..wants(true, false, false) });
    let deadline = Instant::now() + Duration::from_secs(5);
    let written = loop {
        if let Some((_, relief)) = relief.news() {
            break relief.shape(3);
        }
        assert!(Instant::now() < deadline, "nothing is written down");
        std::thread::sleep(Duration::from_millis(5));
    };
    // A step of it is a tenth of a second.
    let first = written.iter().position(|step| step[3] > 0.0);
    assert!(first.is_some_and(|step| (103..140).contains(&step)), "a song at its tenth second is written down from step {first:?} on");
    while heard.try_recv().is_ok() {}
    assert!(heard.recv_timeout(Duration::from_millis(100)).is_err(), "it is analysed for nobody");
    drop(sound);
    assert_eq!(*room.log.lock().unwrap(), ["listen", "end", "listen", "end"]);
    assert!(remembered.try_iter().all(|known| known), "it only ever heard sound");
}

/// The interface is told of an output once, and woken for it.
#[test]
fn the_interface_hears_of_another_output_once() {
    let room = Arc::new(Room::default());
    let (wakes, woken) = mpsc::channel();
    let wake = Mutex::new(wakes);
    let ears = Ears {
        hear: Box::new(|_| {}),
        remember: Box::new(|_| {}),
        relief: SharedRelief::default(),
        known: false,
        wake: Arc::new(move || {
            let _ = wake.lock().unwrap().send(());
        }),
    };
    let mut sound = Sound::new(Box::new(Made(room.clone())), ears);
    assert_eq!(sound.moved(), None);
    for name in ["Speakers", "Headphones"] {
        *room.output.lock().unwrap() = Some(name);
        sound.want(Wants { outputs: true, ..Wants::default() });
        woken.recv_timeout(Duration::from_secs(5)).expect("the interface is woken");
        assert_eq!(sound.moved(), Some(Output { id: name.to_lowercase(), name: name.into() }));
        assert_eq!(sound.moved(), None, "and told once");
    }
}

/// A call into the system's sound that never comes back doesn't keep the program from ending.
#[test]
fn the_program_ends_though_the_systems_sound_doesnt_answer() {
    struct Stuck(Mutex<mpsc::Receiver<()>>, mpsc::Sender<()>);
    impl Desk for Stuck {
        fn tap(&self, _: u32, _: &Arc<Feed>, _: Option<&Arc<Ring>>) -> Result<Box<dyn Tap>, Refused> {
            self.1.send(()).unwrap();
            let _ = self.0.lock().unwrap().recv();
            Err(Refused::Failed)
        }
    }
    let (answers, answer) = mpsc::channel();
    let (asks, asked) = mpsc::channel();
    let ears = Ears { hear: Box::new(|_| {}), remember: Box::new(|_| {}), relief: SharedRelief::default(), known: false, wake: Arc::new(|| {}) };
    let mut sound = Sound::new(Box::new(Stuck(Mutex::new(answer), asks)), ears);
    sound.want(wants(true, true, false));
    asked.recv_timeout(Duration::from_secs(5)).expect("the system asked for the player's sound");
    let began = Instant::now();
    drop(sound);
    assert!((ENDING..ENDING * 2).contains(&began.elapsed()), "it took {:?}", began.elapsed());
    drop(answers);
}
