//! Water on the pane. Every drop that can move is a body with a volume: it lands, sticks, grows by what
//! hits it, lets go once its weight or the wind of the ride beats the grip of the glass, runs in jerks,
//! swallows what it meets and leaves beads behind. Those too small ever to move only sit there and dry.
//!
//! Places are in heights of the window, x to the right from its middle and y down from its middle.
//! Nothing of it is kept in a picture: each is drawn anew from what is here, so a window that was away
//! for a while shows the same pane again.

use super::dice::{Dice, ease, mix, wander};

/// A point of a window 860 high, in which the sizes are told.
const POINT: f64 = 1.0 / 860.0;
/// How wide a pane it rains on even if the window is narrower: one that is made wider finds drops there.
const WIDE: f64 = 2.4;
/// After how much of the time in which a small drop comes down to a third of it (`Habits::dries`) it is gone.
const DRY: f64 = 1.175;
/// How far a drop's field goes, in sizes of it, and the field at its rim (shaders/train/drops.wgsl and glass.wgsl).
const REACH: f64 = 1.5;
const EDGE: f64 = 0.30864;
/// The same for the mark a running drop leaves in the breath on the pane.
const MISTS: f64 = 7.0;
const MISTED: f64 = 20.0;
/// How many places of its way a running drop is drawn along.
const JOINTS: usize = 8;

/// What water does on one kind of pane.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Habits {
    /// How much larger everything on it is than on a window one stands away from: this glass is by our heads.
    pub scale: f64,
    /// How large a drop is that lets go of it upright by its weight alone, in points.
    pub lets_go: f64,
    /// How many small and how many larger drops land in a second of the hardest rain, on a window 1.58 heights wide.
    pub small: f64,
    pub large: f64,
    /// How large the small ones get, in points.
    pub coarsest: f64,
    /// How fast they run, how freely they leave beads, and in how much of their way they leave none.
    pub pace: f64,
    pub beads: f64,
    pub gaps: f64,
    /// How wide a track is against the drop that made it.
    pub track: f64,
    /// The seconds after which a small drop is a third of what it was.
    pub dries: f64,
}

impl Habits {
    /// The window of a train's compartment.
    pub const TRAIN: Habits =
        Habits { scale: 2.1, lets_go: 5.0, small: 46.0, large: 7.0, coarsest: 3.4, pace: 0.30, beads: 0.7, gaps: 0.46, track: 0.62, dries: 24.0 };
    /// The door of a car: the rain stands on it, for it is seldom as fast as a train.
    pub const CAR: Habits =
        Habits { scale: 2.6, lets_go: 5.8, small: 80.0, large: 13.0, coarsest: 3.6, pace: 0.24, beads: 1.2, gaps: 0.30, track: 0.60, dries: 26.0 };

    fn letting_go(&self) -> f64 {
        self.lets_go * self.scale * POINT
    }

    fn dry(&self) -> f64 {
        self.dries * DRY
    }

    fn small(&self, dice: &mut Dice) -> f64 {
        mix(0.7, self.coarsest, dice.next().powi(3)) * POINT * self.scale
    }

    fn large(&self, dice: &mut Dice) -> f64 {
        (2.4 + 4.6 * dice.next().powf(2.4)) * POINT * self.scale
    }

    /// How wide a small drop still is after so long, as a share. It draws in from its rim: one whose face only
    /// sank would be nothing but rim before it is gone, which is a black dot on the sky.
    fn left(&self, age: f64) -> f64 {
        REACH * (1.0 - (EDGE * (age / self.dries).exp()).sqrt()).max(0.0).sqrt()
    }
}

/// What the drops are up against.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Weather {
    /// How hard it rains, from 0 to 1.
    pub rain: f64,
    /// What gravity and the wind do to a drop that just lets go, against the grip of the glass.
    pub weight: f64,
    pub wind: [f64; 2],
    /// A jolt that sets the drops trembling.
    pub shake: f64,
}

/// One that will never move.
#[derive(Clone, Copy, Debug)]
struct Small {
    at: [f64; 2],
    size: f64,
    own: f64,
    /// Below 0 it is still held together with the drop that is drawing it out.
    age: f64,
}

#[derive(Clone, Debug)]
struct Drop {
    id: u32,
    at: [f64; 2],
    size: f64,
    /// How large it is drawn, which follows its size.
    shown: f64,
    speed: [f64; 2],
    own: f64,
    /// How well it holds on to the glass, by itself and where it is.
    hold: f64,
    grip: f64,
    run: Option<Run>,
    /// How far it is out of its shape, and how fast that changes.
    wobble: f64,
    tremble: f64,
    age: f64,
    gone: bool,
}

#[derive(Clone, Debug, Default)]
struct Run {
    /// How far it has come, how far it still goes until it leaves a bead, and which way it leans.
    far: f64,
    bead: f64,
    lean: f64,
    /// Where it has been, the latest first.
    path: Vec<[f64; 2]>,
    /// Where the last piece of its track ends.
    marked: [f64; 2],
}

/// One that was swallowed, on its way into the other.
#[derive(Clone, Copy, Debug)]
struct Ghost {
    at: [f64; 2],
    size: f64,
    own: f64,
    into: u32,
    /// From 0 to 1.
    done: f64,
}

/// A piece of the way a drop ran.
#[derive(Clone, Copy, Debug)]
struct Track {
    from: [f64; 2],
    to: [f64; 2],
    size: f64,
    age: f64,
}

/// What a picture of the water is drawn from, as the shader reads it (shaders/train/drops.wgsl).
#[derive(Clone, Debug, Default)]
pub struct Wet {
    /// Drops that sit: x, y, size, own number; wobble, unevenness, how far they sag, and one to spare. First
    /// the small ones, which don't flow together with others, and from `still` on those that do.
    pub drops: Vec<[f32; 8]>,
    pub still: usize,
    /// Drops that run: x, y, size and own number, at eight places of their way.
    pub runners: Vec<[f32; 4 * JOINTS]>,
    /// The marks they leave: from x, y to x, y; size, strength, and two to spare.
    pub tracks: Vec<[f32; 8]>,
}

const GRID: [usize; 2] = [96, 60];

pub(crate) struct Water {
    habits: Habits,
    dice: Dice,
    next: u32,
    /// How wide the pane is it rains on.
    wide: f64,
    small: Vec<Small>,
    drops: Vec<Drop>,
    ghosts: Vec<Ghost>,
    tracks: Vec<Track>,
    /// Where water ran lately: how much of it, by cells of the pane, and when that was. Water goes where water went.
    ran: Vec<[f64; 2]>,
    time: f64,
    owed: [f64; 2],
    turn: usize,
}

fn length([x, y]: [f64; 2]) -> f64 {
    x.hypot(y)
}

fn apart(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// How far a place is from the line between two others.
fn aside(at: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let along = [b[0] - a[0], b[1] - a[1]];
    let share = ((at[0] - a[0]) * along[0] + (at[1] - a[1]) * along[1]) / (along[0] * along[0] + along[1] * along[1]).max(1e-12);
    let share = share.max(0.0).min(1.0);
    apart(at, [a[0] + along[0] * share, a[1] + along[1] * share])
}

/// How much closer something comes in so many seconds, if it does two thirds of it in `takes`.
fn rate(dt: f64, takes: f64) -> f64 {
    1.0 - (-dt / takes).exp()
}

impl Water {
    /// A pane it has rained on for a while.
    pub fn new(habits: Habits, weather: &Weather) -> Water {
        let mut water = Water {
            habits,
            dice: Dice::new(31),
            next: 0,
            wide: 0.0,
            small: Vec::new(),
            drops: Vec::new(),
            ghosts: Vec::new(),
            tracks: Vec::new(),
            ran: vec![[0.0; 2]; GRID[0] * GRID[1]],
            time: 0.0,
            owed: [0.0; 2],
            turn: 0,
        };
        water.widen(WIDE, weather);
        for _ in 0..150 {
            water.step(1.0 / 30.0, weather);
        }
        water
    }

    /// The window is so many of its heights wide now.
    pub fn widen(&mut self, wide: f64, weather: &Weather) {
        let was = self.wide;
        if wide <= was {
            return;
        }
        self.wide = wide;
        // What would sit on the new part by now: small ones of every age, and some of the others.
        let share = (wide - was) / 1.58;
        let beside = |dice: &mut Dice| {
            let x = dice.range(-0.5, 0.5) * (wide - was);
            [x + x.signum() * was / 2.0, dice.range(-0.5, 0.5)]
        };
        let habits = self.habits;
        for _ in 0..(habits.small * weather.rain * habits.dry() * share) as usize {
            let (at, age) = (beside(&mut self.dice), self.dice.range(0.0, habits.dry()));
            let size = habits.small(&mut self.dice);
            self.sit(at, size, age);
        }
        for _ in 0..(habits.large * weather.rain * STAYS * share) as usize {
            let (at, size) = (beside(&mut self.dice), habits.large(&mut self.dice) * self.dice.range(0.55, 1.0));
            self.land(at, size);
        }
    }

    fn sit(&mut self, at: [f64; 2], size: f64, age: f64) {
        let own = self.dice.next();
        self.small.push(Small { at, size, own, age });
    }

    /// A drop hits the glass. On another one it only makes that larger.
    fn land(&mut self, at: [f64; 2], size: f64) {
        if let Some(under) = self.drops.iter_mut().find(|drop| !drop.gone && apart(drop.at, at) < drop.size + size * 0.55) {
            under.tremble += 2.2 * size / under.size;
            under.size = fed(under.size, size.powi(3));
            return;
        }
        self.next += 1;
        self.drops.push(Drop {
            id: self.next,
            at,
            size,
            shown: size * 0.55,
            speed: [0.0; 2],
            own: self.dice.next(),
            hold: self.dice.range(0.72, 1.4),
            grip: grip(at),
            run: None,
            wobble: 0.22,
            tremble: 0.0,
            age: 0.0,
            gone: false,
        });
    }

    fn cell(&self, at: [f64; 2]) -> usize {
        let of = |x: f64, many: usize| ((x * many as f64).max(0.0) as usize).min(many - 1);
        of(at[1] + 0.5, GRID[1]) * GRID[0] + of(at[0] / self.wide + 0.5, GRID[0])
    }

    /// How much water ran there lately.
    fn ran(&self, at: [f64; 2]) -> f64 {
        let [much, when] = self.ran[self.cell(at)];
        much * ((when - self.time) / 5.0).exp()
    }

    pub fn step(&mut self, seconds: f64, weather: &Weather) {
        // A drop trembles up to twenty times a second: in steps longer than this one it would never calm down.
        let steps = (seconds * 60.0).ceil().max(1.0);
        for _ in 0..steps as usize {
            self.go(seconds / steps, weather);
        }
    }

    fn go(&mut self, dt: f64, weather: &Weather) {
        let (habits, area) = (self.habits, self.wide / 1.58);
        self.time += dt;
        self.turn = (self.turn + 1) % 12;
        // Most of a rain is fine; one drop in seven is large enough to matter by itself.
        self.owed[0] += dt * habits.small * weather.rain * area;
        while self.owed[0] > 1.0 {
            self.owed[0] -= 1.0;
            let at = [self.dice.range(-0.5, 0.5) * self.wide, self.dice.range(-0.5, 0.5)];
            let size = habits.small(&mut self.dice);
            if let Some(under) = self.drops.iter_mut().find(|drop| apart(drop.at, at) < drop.size * 0.8) {
                under.size = fed(under.size, size.powi(3));
            } else {
                self.sit(at, size, 0.0);
            }
        }
        self.owed[1] += dt * habits.large * weather.rain * area;
        while self.owed[1] > 1.0 {
            self.owed[1] -= 1.0;
            let at = [self.dice.range(-0.5, 0.5) * self.wide, self.dice.range(-0.5, 0.5)];
            let size = habits.large(&mut self.dice);
            self.land(at, size);
        }
        self.small.iter_mut().for_each(|drop| drop.age += dt);
        self.small.retain(|drop| drop.age < habits.dry());
        self.tracks.iter_mut().for_each(|track| track.age += dt);
        self.tracks.retain(|track| track.age < MISTED);

        for i in 0..self.drops.len() {
            if !self.drops[i].gone {
                self.one(i, dt, weather);
            }
        }
        let drops = &self.drops;
        self.ghosts.iter_mut().for_each(|ghost| ghost.done += dt / 0.11);
        self.ghosts.retain(|ghost| ghost.done < 1.0 && drops.iter().any(|drop| drop.id == ghost.into && !drop.gone));
        self.drops.retain(|drop| !drop.gone);
    }

    fn one(&mut self, i: usize, dt: f64, weather: &Weather) {
        let habits = self.habits;
        let turn = i % 12 == self.turn;
        let drop = &mut self.drops[i];
        drop.age += dt;
        // It grows by the mist that settles on it.
        drop.size = fed(drop.size, dt * weather.rain * 0.9 * POINT * (drop.size / 4.0).powi(2));
        if drop.size < 0.7 * POINT {
            drop.gone = true;
            return;
        }
        let share = drop.size / habits.letting_go();
        let pull = [weather.wind[0] * share, weather.weight * share * share + weather.wind[1] * share];
        let strength = length(pull);
        if turn || drop.run.is_some() {
            drop.grip = grip(drop.at);
        }
        let hold = drop.hold * drop.grip;
        if drop.run.is_none() && strength > hold && drop.age > 0.12 {
            let bead = drop.size * self.dice.range(1.0, 2.0);
            drop.run = Some(Run { bead, path: vec![drop.at], marked: drop.at, ..Run::default() });
        } else if drop.run.is_some() && strength < hold * 0.46 {
            drop.speed = [0.0; 2];
            drop.hold = self.dice.range(0.85, 1.45);
            let (run, size) = (drop.run.take().unwrap_or_default(), drop.track(0.0, &habits));
            self.tracks.push(Track { from: run.marked, to: drop.at, size, age: 0.0 });
        }
        if self.drops[i].run.is_some() {
            self.run(i, dt, pull, strength, hold);
            self.meet(i);
        } else if turn {
            self.touch(i);
        }
        let drop = &mut self.drops[i];
        if drop.at[0].abs() > self.wide / 2.0 + 0.06 || drop.at[1].abs() > 0.57 {
            drop.gone = true;
        }
        drop.shown += (drop.size - drop.shown) * rate(dt, if drop.age < 0.25 { 0.035 } else { 0.06 });
        // A blow sets it trembling, the small ones faster.
        let pace = 52.0 * (5.0 * POINT * habits.scale / drop.size).sqrt();
        let kick = weather.shake * (0.5 + drop.own) * share;
        drop.tremble += (-pace * pace * drop.wobble - 9.0 * drop.tremble) * dt + kick * pace * dt * 6.0;
        drop.wobble = (drop.wobble + drop.tremble * dt).max(-0.3).min(0.3);
    }

    /// It never glides: the glass is not the same twice, and a drop hangs, gives way and hangs again.
    fn run(&mut self, i: usize, dt: f64, pull: [f64; 2], strength: f64, hold: f64) {
        let habits = self.habits;
        let drop = &self.drops[i];
        let Some(run) = &drop.run else { return };
        let (own, far, was) = (drop.own, run.far, drop.at);
        let jerk = 0.28 + 1.35 * wander(far * 38.0 + own * 90.0, 9) * wander(far * 9.0 + own * 31.0, 11) * 1.6;
        let fast = habits.pace * (strength - 0.36 * hold).max(0.02) * jerk;
        let [ux, uy] = pull.map(|p| p / strength.max(1e-9));
        // Water goes where water went; and now and then it takes a short step aside.
        let ahead = 1.5 * drop.size + 4.0 * POINT;
        let left = self.ran([was[0] + (ux + uy) * ahead, was[1] + (uy - ux) * ahead]);
        let right = self.ran([was[0] + (ux - uy) * ahead, was[1] + (uy + ux) * ahead]);
        let u = wander(far * 8.0 + own * 57.0, 13) * 1.2 + wander(far * 29.0 + own * 23.0, 15) * 0.8 - 1.0;
        let lean = u * 0.20 + u * u * u * 2.1 + ((right - left) * 0.30).max(-0.16).min(0.16);

        let track = drop.track(far, &habits);
        let drop = &mut self.drops[i];
        let Some(run) = &mut drop.run else { return };
        run.lean += (lean - run.lean) * rate(dt, 0.07);
        let (sin, cos) = run.lean.sin_cos();
        let wanted = [(ux * cos - uy * sin) * fast, (ux * sin + uy * cos) * fast];
        let share = rate(dt, if fast > length(drop.speed) { 0.10 } else { 0.05 });
        for (k, wanted) in wanted.into_iter().enumerate() {
            drop.speed[k] += (wanted - drop.speed[k]) * share;
            drop.at[k] += drop.speed[k] * dt;
        }
        let went = apart(drop.at, was);
        if went <= 0.0 {
            return;
        }
        run.far += went;
        run.bead -= went;
        // What it has run over is part of it.
        let (at, mut volume) = (drop.at, 0.0);
        self.small.retain(|small| {
            let met = small.age >= 0.4 && aside(small.at, was, at) < track + small.size * 0.4;
            if met {
                volume += small.size.powi(3) * (-small.age / habits.dries).exp() * 0.8;
            }
            !met
        });
        drop.size = fed(drop.size, volume);
        // The thread it draws out behind it holds together for a moment, and then it is beads.
        while run.bead < 0.0 {
            let size = drop.size * mix(0.10, 0.56, self.dice.next().powi(3)) * habits.beads.sqrt();
            run.bead += drop.size * self.dice.range(0.25, 1.0).powi(2) * 1.5 / habits.beads;
            if size < 0.55 * POINT || wander(run.far * 13.0 + own * 77.0, 21) < habits.gaps {
                continue;
            }
            let (back, side) = (drop.size * self.dice.range(1.15, 1.85), self.dice.range(-0.5, 0.5) * 0.75 * drop.size);
            let speed = length(drop.speed).max(1e-9);
            let [vx, vy] = drop.speed.map(|v| v / speed);
            let place = [drop.at[0] - vx * back - vy * side, drop.at[1] - vy * back + vx * side];
            self.small.push(Small { at: place, size, own: self.dice.next(), age: -self.dice.range(0.03, 0.13) });
            drop.size = (drop.size.powi(3) - size.powi(3) * 0.9).max(0.0).cbrt();
        }
        drop.size *= 1.0 - 0.22 * went;
        if apart(drop.at, run.path[0]) > drop.size * 0.42 {
            run.path.insert(0, drop.at);
            run.path.truncate(12);
        }
        if apart(drop.at, run.marked) > drop.size * 1.8 {
            self.tracks.push(Track { from: run.marked, to: drop.at, size: track, age: 0.0 });
            run.marked = drop.at;
        }
        let size = drop.size;
        let (cell, much) = (self.cell(at), self.ran(at));
        self.ran[cell] = [(much + went / size * 0.5).min(1.4), self.time];
    }

    /// A drop that runs swallows what it meets, or is swallowed by it.
    fn meet(&mut self, i: usize) {
        for k in 0..self.drops.len() {
            let (drop, other) = (&self.drops[i], &self.drops[k]);
            if k == i || other.gone || apart(drop.at, other.at) >= drop.size + other.size * 0.72 {
                continue;
            }
            if other.size > drop.size {
                return self.swallow(k, i);
            }
            self.swallow(i, k);
        }
    }

    /// Two that sit flow together once they have grown into each other.
    fn touch(&mut self, i: usize) {
        let drop = &self.drops[i];
        let other = |(k, other): (usize, &Drop)| k != i && !other.gone && other.run.is_none() && apart(drop.at, other.at) < (drop.size + other.size) * 0.82;
        if let Some(k) = self.drops.iter().enumerate().position(other) {
            let first = self.drops[i].size >= self.drops[k].size;
            self.swallow(if first { i } else { k }, if first { k } else { i });
        }
    }

    fn swallow(&mut self, big: usize, small: usize) {
        let Drop { at, size, shown, own, .. } = self.drops[small];
        self.drops[small].gone = true;
        let big = &mut self.drops[big];
        let volume = size.powi(3);
        let share = volume / (big.size.powi(3) + volume);
        big.size = fed(big.size, volume);
        big.tremble += 9.0 * share;
        big.wobble += 0.12 * share;
        self.ghosts.push(Ghost { at, size: shown, own, into: big.id, done: 0.0 });
        if big.run.is_none() {
            for (side, small) in big.at.iter_mut().zip(at) {
                *side += (small - *side) * share * 0.5;
            }
        }
    }

    /// All of it as it is drawn on a window so many of its heights wide.
    pub fn tell(&self, wide: f64, wet: &mut Wet) {
        let habits = &self.habits;
        wet.drops.clear();
        wet.runners.clear();
        wet.tracks.clear();
        let shows = |at: [f64; 2], reach: f64| at[0].abs() < wide / 2.0 + reach;
        let told = |at: [f64; 2], size: f64, own: f64, shape: [f64; 3]| [at[0], at[1], size, own, shape[0], shape[1], shape[2], 0.0].map(|x| x as f32);
        for drop in self.small.iter().filter(|drop| drop.age >= 0.0 && shows(drop.at, drop.size * 2.0)) {
            wet.drops.push(told(drop.at, drop.size * habits.left(drop.age), drop.own, [0.0, 0.06, 0.0]));
        }
        wet.still = wet.drops.len();
        for drop in self.drops.iter().filter(|drop| shows(drop.at, 0.12)) {
            match drop.joints() {
                Some(joints) => {
                    let mut run = [0.0; 4 * JOINTS];
                    for (place, [x, y, size]) in run.as_chunks_mut().0.iter_mut().zip(joints) {
                        *place = [x, y, size, drop.own].map(|x| x as f32);
                    }
                    wet.runners.push(run);
                }
                None => {
                    let sag = (drop.shown / POINT / habits.scale / 9.0).max(0.0).min(1.0);
                    wet.drops.push(told(drop.at, drop.shown, drop.own, [drop.wobble, 0.10 + 0.22 * sag, sag]));
                }
            }
            if let Some(run) = &drop.run {
                wet.tracks.push([run.marked[0], run.marked[1], drop.at[0], drop.at[1], drop.track(run.far, habits), 1.0, 0.0, 0.0].map(|x| x as f32));
            }
        }
        for ghost in &self.ghosts {
            let Some(into) = self.drops.iter().find(|drop| drop.id == ghost.into) else { continue };
            let share = ease(0.0, 1.0, ghost.done);
            let at = [mix(ghost.at[0], into.at[0], share), mix(ghost.at[1], into.at[1], share)];
            wet.drops.push(told(at, ghost.size * (1.0 - share).cbrt(), ghost.own, [0.0; 3]));
        }
        for track in self.tracks.iter().filter(|track| shows(track.to, 0.1)) {
            let strength = (-track.age / MISTS).exp();
            wet.tracks.push([track.from[0], track.from[1], track.to[0], track.to[1], track.size, strength, 0.0, 0.0].map(|x| x as f32));
        }
    }
}

/// About how many seconds a larger one stays where it landed.
const STAYS: f64 = 60.0;

/// How well the glass holds what is on it there.
fn grip([x, y]: [f64; 2]) -> f64 {
    0.72 + 0.62 * wander(x * 23.0 + 40.0 * wander(y * 17.0, 3), 5)
}

/// The size of a drop that got so much more water.
fn fed(size: f64, volume: f64) -> f64 {
    (size.powi(3) + volume).cbrt()
}

impl Drop {
    /// How wide the track is that it leaves after so much of its way.
    fn track(&self, far: f64, habits: &Habits) -> f64 {
        self.shown * habits.track * (0.78 + 0.44 * wander(far * 34.0 + self.own * 19.0, 17))
    }

    /// The body of one that runs: as long as it is fast, thinner towards its end. What lies further back
    /// has let go already.
    fn joints(&self) -> Option<[[f64; 3]; JOINTS]> {
        let (run, fast) = (self.run.as_ref()?, length(self.speed));
        if run.path.len() < 2 || fast <= 0.012 {
            return None;
        }
        let reach = self.shown * (1.5 + fast * 9.0 * 1.2).max(1.5).min(5.0);
        let mut joints = [[self.at[0], self.at[1], self.shown]; JOINTS];
        let (mut at, mut gone, mut next) = (self.at, 0.0, 0);
        for (k, joint) in joints.iter_mut().enumerate().skip(1) {
            let share = k as f64 / (JOINTS - 1) as f64;
            let wanted = reach * share;
            while next < run.path.len() && gone + apart(run.path[next], at) < wanted {
                gone += apart(run.path[next], at);
                at = run.path[next];
                next += 1;
            }
            let mut end = at;
            if let Some(ahead) = run.path.get(next) {
                let part = (wanted - gone) / apart(*ahead, at).max(1e-9);
                end = [mix(at[0], ahead[0], part), mix(at[1], ahead[1], part)];
            }
            let thin = if share < 0.42 { mix(1.0, 0.33, ease(0.0, 1.0, share / 0.42)) } else { mix(0.33, 0.10, (share - 0.42) / 0.58) };
            *joint = [end[0], end[1], self.shown * thin];
        }
        Some(joints)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a song of middling loudness does to the pane at full pace.
    const RIDE: Weather = Weather { rain: 0.175, weight: 0.8, wind: [-1.9, 0.13], shake: 0.0 };

    fn rains(water: &mut Water, seconds: f64, pictures: f64) {
        for _ in 0..(seconds * pictures) as usize {
            water.step(1.0 / pictures, &RIDE);
        }
    }

    fn told(water: &Water, wide: f64) -> Wet {
        let mut wet = Wet::default();
        water.tell(wide, &mut wet);
        wet
    }

    #[test]
    fn as_much_water_is_on_the_pane_however_long_it_rains_and_however_fast_the_screen_is() {
        for pictures in [30.0, 60.0, 120.0] {
            let mut water = Water::new(Habits::TRAIN, &RIDE);
            for minute in 0..4 {
                let wet = told(&water, 1.58);
                let (drops, tracks) = (wet.drops.len() - wet.still + wet.runners.len(), wet.tracks.len());
                assert!((500..3000).contains(&wet.still), "{pictures} a second, minute {minute}: {} small drops", wet.still);
                assert!((15..140).contains(&drops), "{pictures} a second, minute {minute}: {drops} drops");
                assert!(tracks < 3000, "{pictures} a second, minute {minute}: {tracks} pieces of tracks");
                let all = wet.drops.iter().flatten().chain(wet.runners.iter().flatten()).chain(wet.tracks.iter().flatten());
                assert!(all.clone().all(|x| x.is_finite()));
                let largest = wet.drops.iter().map(|drop| drop[2]).fold(0.0, f32::max);
                assert!(largest < 0.045, "a drop of {largest} of the window");
                rains(&mut water, 40.0, pictures);
            }
        }
    }

    #[test]
    fn some_run_and_none_of_them_leaps() {
        let mut water = Water::new(Habits::TRAIN, &RIDE);
        let mut ran = 0;
        for _ in 0..60 * 60 {
            let was: Vec<_> = water.drops.iter().map(|drop| (drop.id, drop.at)).collect();
            water.step(1.0 / 60.0, &RIDE);
            for (id, at) in was {
                let Some(drop) = water.drops.iter().find(|drop| drop.id == id) else { continue };
                assert!(apart(drop.at, at) < 0.03, "{} of the window at once", apart(drop.at, at));
            }
            ran += water.drops.iter().filter(|drop| drop.run.is_some()).count();
        }
        let ran = ran as f64 / 3600.0;
        assert!((2.0..20.0).contains(&ran), "{ran} run at a time");
        // The wind of the ride drives them along the window, against the way it goes.
        assert!(water.tracks.iter().map(|track| track.to[0] - track.from[0]).sum::<f64>() < 0.0);
    }

    #[test]
    fn a_window_made_wider_finds_drops_on_its_new_part() {
        let mut water = Water::new(Habits::TRAIN, &RIDE);
        water.widen(3.6, &RIDE);
        let wet = told(&water, 3.6);
        let on = |side: std::ops::Range<f32>| wet.drops[..wet.still].iter().filter(|drop| side.contains(&drop[0].abs())).count() as f64;
        // The old part keeps the beads of its tracks as well: the new one has the rain alone.
        let (old, new) = (on(0.0..1.2) / 1.2, on(1.2..1.8) / 0.6);
        assert!(new > 0.02 * old && new > 40.0, "{old} drops in each height of the old part, {new} in the new");
        rains(&mut water, 1.0, 60.0);
        assert!(told(&water, 1.58).drops.len() < told(&water, 3.6).drops.len());
    }
}
