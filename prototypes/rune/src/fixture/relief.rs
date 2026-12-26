//! How loud the parts of the study's songs are: what Tint would have written down of them.

use super::Fixture;
use tint_ui::app::State;
use tint_ui::relief::{Levels, Relief, STEPS};

/// Where a part of a song begins, in seconds, how loud it is, and how much of that is drums and voice.
const PARTS: [[f32; 4]; 18] = [
    [0.0, 0.26, 0.0, 0.0],
    [9.0, 0.40, 0.35, 0.0],
    [19.0, 0.52, 0.62, 1.0],
    [43.0, 0.66, 0.70, 1.0],
    [62.0, 0.97, 1.0, 1.0],
    [91.0, 0.44, 0.30, 0.0],
    [100.0, 0.58, 0.66, 1.0],
    [124.0, 0.74, 0.72, 1.0],
    [138.0, 1.0, 1.0, 1.0],
    [167.0, 0.30, 0.0, 0.6],
    [182.0, 0.52, 0.35, 0.5],
    [191.0, 0.76, 0.60, 0.4],
    [197.5, 0.14, 0.0, 0.0],
    [201.0, 1.0, 1.0, 1.0],
    [230.0, 0.66, 0.50, 0.3],
    [241.0, 0.34, 0.12, 0.0],
    [248.0, 0.10, 0.0, 0.0],
    [252.0, 0.0, 0.0, 0.0],
];
const LONG: f32 = PARTS[PARTS.len() - 1][0];

/// Seconds to a beat.
const BEAT: f32 = 0.6;

fn between(from: f32, to: f32, share: f32) -> f32 {
    from + (to - from) * share
}

fn eased(share: f32) -> f32 {
    let share = share.clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

/// A number from 0 to 1 that is always the same for the same `at` of a `song`.
fn dice(song: usize, at: f32) -> f32 {
    let mut bits = (at as i64 as u64 ^ (song as u64) << 32).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    bits ^= bits >> 29;
    bits = bits.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    (bits >> 40) as f32 / (1u32 << 24) as f32
}

/// One that goes from each of them to the next.
fn slow(song: usize, at: f32) -> f32 {
    between(dice(song, at.floor()), dice(song, at.floor() + 1.0), eased(at.fract()))
}

/// How loud a step of a song is. They are all put together from the same parts, and begin with different ones.
fn levels(song: usize, step: usize) -> Levels {
    let at = ((step as f32 + 0.5) / STEPS as f32 + song as f32 * 0.38).fract() * LONG;
    let part = PARTS.iter().rposition(|part| part[0] <= at).unwrap_or(0).min(PARTS.len() - 2);
    let ([_, loud, drums, voice], [next, louder, harder, higher]) = (PARTS[part], PARTS[part + 1]);
    // The next part is heard coming for a second.
    let coming = eased(at - next + 1.1);
    let (loud, drums, voice) = (between(loud, louder, coming * 0.85), between(drums, harder, coming * 0.5), between(voice, higher, coming * 0.5));
    let beat = at / BEAT;
    let bar = (beat / 4.0).floor();
    let hit = 0.80 + 0.20 * dice(song, beat.floor() + 5_000.0);
    // The drums stop for the last beat of every fourth bar.
    let fill = if bar % 4.0 == 3.0 && beat % 4.0 > 3.0 { 0.74 } else { 1.0 };
    let bass = loud * (0.30 + 0.66 * drums + 0.12 * dice(song, bar + 9_000.0)) * hit * fill;
    let voices = loud * (0.34 + 0.60 * voice * (0.62 + 0.38 * slow(song, at * 0.9))) * (0.82 + 0.18 * slow(song, at * 0.5 + 40.0));
    let treble = loud * (0.22 + 0.74 * drums * (0.72 + 0.28 * dice(song, (beat * 2.0).floor() + 20_000.0))) * hit;
    [(bass, -12.0), (voices, -14.0), (treble, -28.0)].map(|(share, most)| most + 20.0 * share.max(1e-4).log10())
}

/// What there is to know of a song once so much of it was heard, 0 to 1.
pub fn heard(song: usize, until: f32) -> Relief {
    Relief::of(|step| ((step as f32) < until * STEPS as f32).then(|| levels(song, step)))
}

/// Which of the study's songs an address is of.
fn number(uri: &str) -> Option<usize> {
    uri.rsplit(':').next()?.parse().ok()
}

/// Has the playing song be one that was heard so much of.
pub fn known(state: &State, until: f32) {
    let song = state.player.track.as_ref().map(|track| track.uri.clone());
    let relief = song.as_deref().and_then(number).map(|song| heard(song, until)).unwrap_or_default();
    state.relief.open(song, relief);
}

/// The same but for what lies between two places of it, 0 to 1.
pub fn skipped(state: &State, from: f32, to: f32) {
    let Some(track) = &state.player.track else { return };
    let song = number(&track.uri).unwrap_or(0);
    let there = |step: usize| !(from..to).contains(&(step as f32 / STEPS as f32));
    state.relief.open(Some(track.uri.clone()), Relief::of(|step| there(step).then(|| levels(song, step))));
}

/// The other way round: nothing of it was heard but these parts, from one second to another.
pub fn only(state: &State, parts: &[[f32; 2]]) {
    let Some(track) = &state.player.track else { return };
    let song = number(&track.uri).unwrap_or(0);
    let there = |step: usize| parts.iter().any(|[from, to]| (*from..*to).contains(&((step as f32 + 0.5) / STEPS as f32 * LONG)));
    state.relief.open(Some(track.uri.clone()), Relief::of(|step| there(step).then(|| levels(song, step))));
}

impl Fixture {
    /// The listener's part, for a song that nobody has heard all of: a step of it as soon as it is over.
    pub(super) fn listen(&mut self, state: &State) {
        let (player, song) = (&state.player, state.player.track.as_ref());
        let Some((uri, song)) = song.and_then(|track| Some((track.uri.as_str(), number(&track.uri)?))) else { return };
        let step = (player.position_ms(state.now) / player.duration_ms().max(1.0) * STEPS as f64) as usize;
        if step > 0 && std::mem::replace(&mut self.written, step) != step {
            state.relief.add(uri, |relief| relief.write(step - 1, levels(song, step - 1)));
        }
    }
}
