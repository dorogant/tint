//! Windows has no way to silence a program and still hear it. So the player is turned down to a
//! thousandth, which nobody hears (-60 dB), and what is recorded of it is made a thousand times
//! louder again. The sound is in floating point all the way, so nothing of it is lost: measured on
//! a PC, what comes out differs from what went in by -148 dB.
//!
//! It takes 40 to 52 ms until a change of the volume is in the recording, and the player may be up
//! again at any time: it opens a new stream, or another program sets its volume. A thousandfold of
//! that would be a blast, and at a low volume of the player's own much of its music is as quiet as one
//! turned down: no sound says that it is. So it is waited for from the moment the player was turned
//! down, and nothing passes here that is louder than a player turned down can be;
//! and as a quiet beginning doesn't tell, whoever keeps the player quiet is asked after every pause.

use std::sync::atomic::{AtomicU32, Ordering};

/// What the player is turned down to.
pub const QUIET: f32 = 0.001;

/// The loudest that passes, as it will be played. A player's own peaks can lie a little over 1.
const CEILING: f32 = 2.0;
/// How long it stays shut once the player was heard to come down, and how long it takes to open, in seconds.
const DOWN: f64 = 0.01;
const OPENING: f64 = 0.005;
/// A silence as long as this may be the end of one stream and the start of another.
const PAUSE: f64 = 0.2;

/// Whether the player is turned down, asked by the thread that records it and answered by the one that sees to it.
#[derive(Default)]
pub struct Guard {
    asked: AtomicU32,
    /// The last question answered, and in the lowest bit whether the player had to be turned down.
    answered: AtomicU32,
}

impl Guard {
    /// To be taken before the player is looked at: a look that had begun already says nothing.
    pub fn question(&self) -> u32 {
        self.asked.load(Ordering::Acquire)
    }

    pub fn answer(&self, question: u32, turned: bool) {
        self.answered.store(question << 1 | u32::from(turned), Ordering::Release);
    }

    pub fn ask(&self) -> u32 {
        self.asked.fetch_add(1, Ordering::AcqRel) + 1
    }

    fn answer_to(&self, question: u32) -> Option<bool> {
        let answer = self.answered.load(Ordering::Acquire);
        (answer >> 1 == question).then_some(answer & 1 == 1)
    }
}

#[derive(Clone, Copy)]
enum Way {
    /// Waits for what was asked before the first sound came.
    Begins,
    Open,
    /// Waits for the answer to this question.
    Asked(u32),
    /// Opens after so many frames.
    Down(usize),
}

pub struct Gate {
    way: Way,
    /// Frames until a player that was just turned down is heard to be. A quiet moment before
    /// that may as well be the music's own.
    settles: usize,
    /// Frames of silence so far.
    silent: usize,
    /// Frames since it opened, up to all it takes.
    open: usize,
    settling: usize,
    down: usize,
    opening: usize,
    pause: usize,
}

impl Gate {
    /// For a player that takes up to `settling` seconds to be heard turned down. It is by now, or
    /// else the guard was asked already and the gate `waits` for its answer.
    pub fn new(rate: f64, settling: f64, waits: bool) -> Gate {
        let frames = |seconds: f64| ((seconds * rate) as usize).max(1);
        let settling = frames(settling);
        let way = if waits { Way::Begins } else { Way::Down(settling) };
        Gate { way, settles: settling, silent: 0, open: 0, settling, down: frames(DOWN), opening: frames(OPENING), pause: frames(PAUSE) }
    }

    /// Nothing was delivered for a while.
    pub fn paused(&mut self) {
        self.silent = self.pause;
    }

    /// Makes a delivery of interleaved stereo as loud as it left the player, or silent. True when
    /// `guard` has a new question to answer.
    pub fn pass(&mut self, sound: &mut [f32], guard: &Guard) -> bool {
        let frames = sound.len() / 2;
        let asks = self.judge(sound, frames, guard);
        self.settles = self.settles.saturating_sub(frames);
        asks
    }

    fn judge(&mut self, sound: &mut [f32], frames: usize, guard: &Guard) -> bool {
        if let Way::Begins = self.way {
            self.way = Way::Asked(guard.question());
        }
        if let Way::Asked(question) = self.way
            && let Some(turned) = guard.answer_to(question)
        {
            if turned {
                self.settles = self.settling;
            }
            self.way = Way::Down(self.settles.max(self.down));
        }
        // Not a number is no sound either.
        if !sound.iter().all(|sample| sample.abs() <= CEILING * QUIET) {
            sound.fill(0.0);
            self.silent = 0;
            // One that was turned down a moment ago is heard as it was before.
            if matches!(self.way, Way::Down(_)) && self.settles > frames {
                self.way = Way::Down((self.settles - frames).max(self.down));
                return false;
            }
            return self.ask(guard);
        }
        if sound.iter().all(|sample| *sample == 0.0) {
            self.silent = (self.silent + frames).min(self.pause);
        } else if std::mem::take(&mut self.silent) >= self.pause && matches!(self.way, Way::Open | Way::Down(_)) {
            sound.fill(0.0);
            return self.ask(guard);
        }
        for frame in sound.as_chunks_mut::<2>().0 {
            let level = match self.way {
                Way::Begins | Way::Asked(_) => 0.0,
                Way::Down(left) => {
                    self.way = if left > 1 { Way::Down(left - 1) } else { Way::Open };
                    0.0
                }
                Way::Open => {
                    self.open = (self.open + 1).min(self.opening);
                    self.open as f32 / self.opening as f32
                }
            };
            *frame = frame.map(|sample| sample / QUIET * level);
        }
        false
    }

    /// Shuts it until a question is answered. One is enough at a time.
    fn ask(&mut self, guard: &Guard) -> bool {
        self.open = 0;
        if matches!(self.way, Way::Asked(_)) {
            return false;
        }
        self.way = Way::Asked(guard.ask());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48_000.0;
    /// Deliveries of 10 ms, as Windows makes them.
    const FRAMES: usize = 480;
    const SETTLING: f64 = 0.08;

    /// A player with a volume, one that sees to it, and the gate in between.
    struct Bench {
        gate: Gate,
        guard: Guard,
        at: usize,
    }

    impl Bench {
        fn new() -> Bench {
            Bench { gate: Gate::new(RATE, SETTLING, false), guard: Guard::default(), at: 0 }
        }

        fn opened() -> Bench {
            let mut bench = Bench::new();
            (0..12).for_each(|_| assert!(!bench.play(QUIET).1));
            bench
        }

        fn tone(&mut self, level: f32) -> Vec<f32> {
            let from = self.at;
            self.at += FRAMES;
            (from..from + FRAMES).flat_map(|n| [level * (n as f32 * 0.13).sin(), level * (n as f32 * 0.07).cos()]).collect()
        }

        /// A delivery at this level: the loudest of what comes out, and whether something was asked.
        fn play(&mut self, level: f32) -> (f32, bool) {
            let mut sound = self.tone(level);
            let asks = self.gate.pass(&mut sound, &self.guard);
            (peak(&sound), asks)
        }

        fn answer(&self, turned: bool) {
            self.guard.answer(self.guard.question(), turned);
        }
    }

    fn peak(sound: &[f32]) -> f32 {
        sound.iter().fold(0.0, |peak, sample| peak.max(sample.abs()))
    }

    #[test]
    fn a_player_turned_down_comes_out_as_it_went_in() {
        let mut bench = Bench::opened();
        let mut sound = bench.tone(0.9 * QUIET);
        bench.at -= FRAMES;
        let whole = bench.tone(0.9);
        assert!(!bench.gate.pass(&mut sound, &bench.guard));
        let off = sound.iter().zip(&whole).fold(0.0f32, |off, (a, b)| off.max((a - b).abs()));
        assert!(off < 1e-6, "{off}");
    }

    #[test]
    fn whatever_the_player_does_nothing_comes_out_louder_than_music() {
        for level in [1.0, 0.3, 0.01, 2.5 * QUIET, f32::NAN, f32::INFINITY] {
            let mut bench = Bench::opened();
            let mut sound = bench.tone(QUIET);
            sound[300] = level;
            assert!(bench.gate.pass(&mut sound, &bench.guard), "{level}");
            assert_eq!(peak(&sound), 0.0, "{level}");
        }
    }

    #[test]
    fn it_opens_soon_after_the_player_came_down_and_without_a_click() {
        let mut bench = Bench::new();
        // Up still, as it is for 50 ms after it was turned down, and nobody has to be asked about that.
        (0..5).for_each(|_| assert_eq!(bench.play(0.8), (0.0, false)));
        (0..3).for_each(|_| assert_eq!(bench.play(QUIET), (0.0, false)));
        assert!(bench.play(QUIET).0 > 0.9);
        // Later it is asked about, one question at a time.
        assert_eq!(bench.play(0.8), (0.0, true));
        assert_eq!(bench.play(0.8), (0.0, false));
        bench.answer(false);
        assert_eq!(bench.play(0.8), (0.0, true));
        bench.answer(false);
        let mut sound = Vec::new();
        for _ in 0..4 {
            let mut part = vec![0.5 * QUIET; FRAMES * 2];
            assert!(!bench.gate.pass(&mut part, &bench.guard));
            sound.extend(part);
        }
        let shut = (DOWN * RATE) as usize;
        assert_eq!(peak(&sound[..shut * 2]), 0.0);
        let steepest = sound.windows(3).fold(0.0f32, |most, w| most.max((w[2] - w[0]).abs()));
        assert!(steepest < 0.004, "{steepest}");
        assert!((sound[sound.len() - 1] - 0.5).abs() < 1e-6);
    }

    /// The beginning of a song that fades in is as quiet as a player turned down.
    #[test]
    fn a_quiet_beginning_isnt_taken_for_a_player_turned_down() {
        // It was told to be quiet a moment ago.
        let mut bench = Bench::new();
        for turn in 0..8 {
            assert_eq!(bench.play(QUIET), (0.0, false), "{turn}");
        }
        assert!(bench.play(QUIET).0 > 0.9);
        // Another stream begins after a pause, whether silence was delivered meanwhile or nothing.
        for pause in [true, false] {
            for turned in [true, false] {
                let mut bench = Bench::opened();
                if pause { bench.gate.paused() } else { (0..20).for_each(|_| assert_eq!(bench.play(0.0), (0.0, false))) }
                assert_eq!(bench.play(QUIET), (0.0, true));
                assert_eq!(bench.play(QUIET), (0.0, false), "nobody has answered yet");
                bench.answer(turned);
                let shut = (0..20).take_while(|_| bench.play(QUIET).0 == 0.0).count();
                assert_eq!(shut, if turned { 8 } else { 1 });
            }
        }
        // A rest in the music is none.
        let mut bench = Bench::opened();
        (0..19).for_each(|_| assert_eq!(bench.play(0.0), (0.0, false)));
        assert!(bench.play(QUIET).0 > 0.9);
    }

    #[test]
    fn an_answer_to_an_earlier_question_doesnt_count() {
        let mut bench = Bench::opened();
        let before = bench.guard.question();
        assert!(bench.play(1.0).1);
        bench.guard.answer(before, false);
        (0..10).for_each(|_| assert_eq!(bench.play(QUIET), (0.0, false)));
        bench.answer(true);
        assert_eq!((0..20).take_while(|_| bench.play(QUIET).0 == 0.0).count(), 8);
    }

    /// Loud and then quiet is what music does, and not only a player that comes down.
    #[test]
    fn a_player_still_up_doesnt_pass_for_one_turned_down_by_a_quiet_moment() {
        let mut bench = Bench::new();
        for level in [0.8, 0.8, QUIET, QUIET, QUIET, 0.8, QUIET, QUIET] {
            assert_eq!(bench.play(level), (0.0, false), "as it begins");
        }
        assert_eq!(bench.play(0.8), (0.0, true));
        bench.answer(true);
        for level in [0.8, QUIET, QUIET, QUIET, 0.8, QUIET, QUIET, QUIET] {
            assert_eq!(bench.play(level), (0.0, false), "found to be up and turned down");
        }
        assert!(bench.play(QUIET).0 > 0.9);
    }

    /// The lower a player's own volume, the more of its music is as quiet as one turned down.
    #[test]
    fn a_takeover_is_never_heard_louder_than_the_player() {
        // Music as deliveries: any mixture of loud and quiet ones, the same at every run.
        let mut seed = 1u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as f32 / 65_536.0
        };
        let mut opened = 0;
        for volume in [1.0, 0.7, 0.5, 0.3, 0.15, 0.05f32].map(|slider| slider.powi(3)) {
            for (waits, late) in [(false, 0), (true, 0), (true, 15), (true, 60)].repeat(12) {
                let mut bench = Bench { gate: Gate::new(RATE, SETTLING, waits), guard: Guard::default(), at: 0 };
                bench.guard.ask();
                // It is turned down after `late` deliveries, and heard to be 52 ms after that.
                for turn in 0..late + 30 {
                    let music = volume * 10f32.powf(-3.0 * next());
                    let level = if turn < late + 6 { music } else { music * QUIET };
                    let (heard, asks) = bench.play(level);
                    assert!(heard <= volume * 1.001, "{heard} at {volume}, {turn} of {late}");
                    opened += u32::from(turn == late + 29 && heard > 0.0);
                    if turn == late || asks {
                        bench.answer(turn == late);
                    }
                }
            }
        }
        assert_eq!(opened, 288, "and it is heard in the end");
    }

    /// The page is told by the window's thread and has to find the time itself.
    #[test]
    fn a_page_is_waited_for_however_long_it_takes_to_come_down() {
        let mut bench = Bench { gate: Gate::new(RATE, SETTLING, true), guard: Guard::default(), at: 0 };
        // An answer to somebody before it.
        bench.guard.ask();
        bench.answer(false);
        bench.guard.ask();
        for level in [QUIET, 0.8, QUIET, 0.0].repeat(50) {
            assert_eq!(bench.play(level), (0.0, false));
        }
        (0..30).for_each(|_| assert_eq!(bench.play(0.0), (0.0, false)));
        assert_eq!(bench.play(QUIET), (0.0, false));
        bench.answer(true);
        assert_eq!((0..20).take_while(|_| bench.play(QUIET).0 == 0.0).count(), 8);
    }
}
