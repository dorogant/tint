//! The other side of a street in the rain, and what goes on there: rows of houses from one side street to the
//! next, cars that stand, come towards us or cross, people under umbrellas, and the lights that hold us up. A
//! block is laid out once, long before it comes by, and from then on it only passes.
//!
//! `x` is to the right, so that all we look at has one below 0; `y` is up, and `z` the way we go, in metres.

use std::collections::VecDeque;
use std::f64::consts::PI;

use super::houses::{self, ROW};
use crate::train::country::{Deck, Look, Sight};
use crate::train::dice::{Dice, chance};
use crate::train::town::{self, LAMPS, LOT, Lot, PAINTS, POST, kind, tint};
use crate::train::{Lamp, Thing};

/// How far off the middle of the street is, its other kerb, and the houses there (shaders/car/street.wgsl has the same).
const MIDDLE: f64 = 1.87;
const KERB: f64 = 9.3;
const FRONTS: f64 = 13.5;
/// Where cars stand, and where those are that come towards us.
const PARKED: f64 = 8.2;
const ONCOMING: f64 = 4.9;
/// How wide a side street is from house to house, and how far from its middle one drives.
const MOUTH: f64 = 13.0;
const LANE: f64 = 1.9;
/// Street lamps stand as far from one another all the way, opposite each other. A block is two to four of them long,
/// and begins where the side streets find no lamp in their mouths.
const EACH: f64 = 27.0;
const BEGINS: f64 = 20.0;
/// Where a lamp hangs: how far off, and how high.
const LAMP: [f64; 2] = [8.7, 7.6];
/// How far before the end of a row we wait, with the side street in the right of the window.
const WAITS: f64 = 8.0;

/// How far behind us there still is a street, for the wing mirror, and how far ahead it is laid out.
const BEHIND: f64 = 210.0;
const AHEAD: f64 = 120.0;
/// Half a car's length.
const HALF: f64 = 2.2;
/// A lamp one may come so close to that it is more than a point of light (shaders/train/lamps.wgsl).
const GLASS: f32 = 3.0;

/// How we brake for a light, how we pull away, and how long we wait at one while a song stays calm.
const BRAKES: f64 = 1.5;
const PULLS: f64 = 1.5;
const LONGEST: f64 = 17.0;

/// Somebody who drives: how far along the lane the middle of the car is, how fast it goes and would like to go.
#[derive(Clone, Copy, Debug)]
struct Car {
    at: f64,
    speed: f64,
    fast: f64,
    own: i64,
}

impl Car {
    /// Whether it is over a line, or so close that it can't stop there any more.
    fn is_through(&self, line: f64) -> bool {
        line - self.at - HALF <= self.speed * self.speed / 9.0
    }
}

/// Cars one behind the other, the one in front first.
#[derive(Clone, Debug, Default)]
struct Lane(VecDeque<Car>);

/// How hard one pulls or brakes with so much room ahead, and something there that goes so fast: the
/// intelligent driver model, which never runs into anything and never stops with a jerk.
fn pulls(car: &Car, room: f64, ahead: f64) -> f64 {
    const STANDS: f64 = 2.2;
    let keeps = STANDS + (car.speed * 1.1 + car.speed * (car.speed - ahead) / (2.0 * f64::sqrt(1.7 * 2.2))).max(0.0);
    1.7 * (1.0 - (car.speed / car.fast).powi(4) - (keeps / room.max(0.1)).powi(2))
}

impl Lane {
    /// `first`: where whatever goes before the first of them ends, and how fast that is; `line`: where the light is red.
    fn go(&mut self, dt: f64, first: Option<[f64; 2]>, line: Option<f64>) {
        let mut ahead = first;
        for car in &mut self.0 {
            let nose = car.at + HALF;
            let mut pull = pulls(car, f64::INFINITY, 0.0);
            if let Some([tail, speed]) = ahead {
                pull = pull.min(pulls(car, tail - nose, speed));
            }
            if let Some(line) = line.filter(|line| !car.is_through(*line)) {
                pull = pull.min(pulls(car, line - nose + 1.8, 0.0));
            }
            car.speed = (car.speed + pull.max(-7.0) * dt).max(0.0);
            car.at += car.speed * dt;
            ahead = Some([car.at - HALF, car.speed]);
        }
    }

    /// Where the last of them ends.
    fn tail(&self) -> f64 {
        self.0.back().map_or(f64::INFINITY, |car| car.at - HALF)
    }
}

/// The way through a side street, told from where our street crosses it: round the corner at its far end, behind the
/// last house, then down to us and over. Where one is after so many metres, and which way one looks: x and z each.
fn out_of(along: f64) -> [[f64; 2]; 2] {
    let left = along - LEAD;
    if left < 0.0 {
        return [[-CORNER - TURN, left - TURN - LANE], [0.0, 1.0]];
    }
    let bend = TURN * PI / 2.0;
    if left < bend {
        let (sin, cos) = (left / TURN).sin_cos();
        return [[-CORNER - TURN * cos, TURN * sin - TURN - LANE], [sin, cos]];
    }
    [[left - bend - CORNER, -LANE], [1.0, 0.0]]
}

/// The same way back, on the other side of the street.
fn into(along: f64) -> [[f64; 2]; 2] {
    let [[x, z], [dx, dz]] = out_of(OUT - along);
    [[x, -z], [-dx, dz]]
}

const LEAD: f64 = 24.0;
const TURN: f64 = 5.0;
/// How far off that corner is, and where on the way out the street in front of us is reached: x is 0 there.
const CORNER: f64 = FRONTS + 71.0;
const OURS: f64 = LEAD + TURN * PI / 2.0 + CORNER;
/// How long all of it is: thirty metres over, where nobody sees it.
const OUT: f64 = OURS + 30.0;

/// Two lanes of a side street, and when the next car comes in each.
#[derive(Clone, Debug)]
struct Crossing {
    out: Lane,
    into: Lane,
    due: [f64; 2],
}

impl Crossing {
    /// Where the light holds up those who come out of it, and those who come from our side.
    const LINES: [f64; 2] = [OURS - KERB - 6.0, OUT - OURS - 13.0];

    fn new(number: i64) -> Crossing {
        let mut crossing = Crossing { out: Lane::default(), into: Lane::default(), due: [4.0, 1.0] };
        // One or two have been waiting there.
        for nth in 0..(chance(number, 71) * 2.6) as i64 {
            crossing.out.0.push_back(Car { at: Crossing::LINES[0] - HALF - 0.4 - 6.6 * nth as f64, speed: 0.0, fast: 9.0, own: number * 100 + nth });
        }
        crossing
    }

    fn go(&mut self, dt: f64, open: bool, dice: &mut Dice) {
        let lines = if open { [None; 2] } else { Crossing::LINES.map(Some) };
        self.out.go(dt, None, lines[0]);
        self.into.go(dt, None, lines[1]);
        self.due.iter_mut().for_each(|due| *due -= dt);
        if self.due[0] <= 0.0 && self.out.0.len() < 4 && self.out.tail() > 9.0 {
            self.out.0.push_back(Car { at: 0.0, speed: 7.0, fast: dice.range(8.0, 9.5), own: (dice.next() * 1e6) as i64 });
            self.due[0] = dice.range(3.0, 13.0);
        }
        if self.due[1] <= 0.0 && open && self.into.0.len() < 4 && self.into.tail() > 9.0 {
            self.into.0.push_back(Car { at: 0.0, speed: 8.0, fast: dice.range(8.0, 9.5), own: (dice.next() * 1e6) as i64 });
            self.due[1] = dice.range(2.5, 9.0);
        }
        for lane in [&mut self.out, &mut self.into] {
            lane.0.retain(|car| car.at < OUT + if open { 0.0 } else { 6.0 });
        }
    }

    /// Whether nobody is on our street any more, or can't help driving onto it.
    fn is_clear(&self) -> bool {
        let over = |lane: &Lane, line: f64| lane.0.iter().any(|car| car.is_through(line) && car.at < line + 32.0);
        !over(&self.out, Crossing::LINES[0]) && !over(&self.into, Crossing::LINES[1])
    }
}

/// A row of houses with the side street after it, laid out from where its first house begins.
struct Block {
    number: i64,
    from: f64,
    /// How long the row is, and how far it is to where the next one begins.
    row: f64,
    long: f64,
    solid: Vec<Thing>,
    cut: Vec<Thing>,
    lamps: Vec<Lamp>,
    crossing: Crossing,
}

impl Block {
    fn lay(number: i64, from: f64, lamps: i64, deck: &mut Deck, dice: &mut Dice) -> Block {
        let long = lamps as f64 * EACH;
        let row = long - MOUTH;
        let mut lot = Lot::new(number * 57 + 12_007, FRONTS);
        let set = |lot: &mut Lot, middle: f64| lot.at(middle - LOT / 2.0, 0.0);

        // The houses at its ends, and between them as many as fit: each may be a little narrower or wider than it is.
        let ends = [lot.between(10.5, 13.0), lot.between(10.5, 13.0)];
        let room = row - ends[0] - ends[1];
        let mut houses = Vec::new();
        let mut wide = 0.0;
        while wide < room {
            let house = &ROW[deck.deal(ROW.len(), dice)];
            let own = lot.between(house.wide[0], house.wide[1]);
            if !houses.is_empty() && wide + own * 0.5 > room {
                break;
            }
            houses.push((house, own));
            wide += own;
        }
        set(&mut lot, ends[0] / 2.0);
        houses::corner(&mut lot, ends[0], 13.0);
        let mut at = ends[0];
        for (house, own) in houses {
            let own = own * room / wide;
            set(&mut lot, at + own / 2.0);
            (house.plan)(&mut lot, own);
            at += own;
        }
        set(&mut lot, row - ends[1] / 2.0);
        houses::corner(&mut lot, ends[1], 13.0);

        set(&mut lot, row + MOUTH / 2.0);
        houses::side_street(&mut lot, number, MOUTH);
        houses::nightly(&mut lot);

        let mut block = Block { number, from, row, long, solid: lot.solid, cut: lot.cut, lamps: lot.lamps, crossing: Crossing::new(number) };
        let own = |which: i64| chance(number, 300 + which);
        // They stand with their noses the way that side goes, and none near a crossing.
        for nth in 0..((row - 17.0) / 5.9) as i64 {
            if own(nth) < 0.62 {
                let paint = PAINTS[(own(100 + nth) * PAINTS.len() as f64) as usize % PAINTS.len()];
                let z = 8.0 + 5.9 * nth as f64 + 0.5 * own(200 + nth);
                let mut car = town::car([-PARKED - 0.12 * own(300 + nth), z], [0.0, -1.0], paint);
                car.made[2] = 1.0;
                block.cut.push(car);
            }
        }
        block
    }

    /// Where the side street after it begins and ends.
    fn mouth(&self) -> [f64; 2] {
        [self.from + self.row, self.from + self.long]
    }

    /// Where we stand when the light there is red.
    fn line(&self) -> f64 {
        self.from + self.row - WAITS
    }
}

/// What the light ahead shows us.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Light {
    Green,
    /// For so long, and for how much of that we have stood there.
    Red(f64, f64),
    /// Nobody may go, until the crossing is clear.
    Clearing,
}

pub(crate) struct Street {
    /// How far we have come, how fast we go, how hard we pull, and how fast the song would have it.
    gone: f64,
    speed: f64,
    pull: f64,
    wanted: f64,
    /// For how many seconds all of it has been going on.
    time: f64,
    blocks: VecDeque<Block>,
    deck: Deck,
    dice: Dice,
    light: Light,
    /// The last block whose light let us through.
    through: i64,
    /// Those that come towards us (they go the other way, so theirs is counted down the street), and those behind us.
    towards: Lane,
    after: Lane,
    gaps: [f64; 2],
}

impl Street {
    pub fn new() -> Street {
        let mut street = Street {
            gone: 0.0,
            speed: 0.0,
            pull: 0.0,
            wanted: 6.0,
            time: 0.0,
            blocks: VecDeque::new(),
            deck: Deck::default(),
            dice: Dice::new(23),
            light: Light::Green,
            through: i64::MIN,
            towards: Lane::default(),
            after: Lane::default(),
            gaps: [30.0, 60.0],
        };
        street.come();
        // It begins at a red light, with those who came before it on their way.
        let first = street.blocks.iter().find(|block| block.line() > 0.0).map(|block| (block.line(), block.number));
        let (line, number) = first.expect("a crossing ahead");
        street.gone = line;
        street.through = number - 1;
        street.light = Light::Red(6.0, 6.0);
        street.come();
        for (nth, z) in [-150.0, -118.0, -61.0, -39.0].into_iter().enumerate() {
            street.towards.0.push_back(Car { at: -(line + z), speed: 10.0, fast: 10.5, own: 900 + nth as i64 });
        }
        street.after.0.push_back(Car { at: line - 2.4 - 2.6 - HALF, speed: 0.0, fast: 11.0, own: 941 });
        street
    }

    pub fn gone(&self) -> f64 {
        self.gone
    }

    pub fn speed(&self) -> f64 {
        self.speed
    }

    pub fn time(&self) -> f64 {
        self.time
    }

    /// So many seconds on, at the pace the song has; `open`: whether it has opened up, and every light with it.
    pub fn go(&mut self, dt: f64, pace: f64, open: bool) {
        self.time += dt;
        self.wanted += (pace - self.wanted) * (1.0 - (-dt / 3.0).exp());
        self.lights(dt, open);
        let line = self.next().map(|block| block.line());
        let mut limit = f64::INFINITY;
        if let Some(line) = line.filter(|_| self.light != Light::Green) {
            let room = (line - self.gone).max(0.0);
            limit = (2.0 * BRAKES * room).sqrt().min(1.1 * room);
        }
        let pull = ((self.wanted.min(limit) - self.speed) / 0.9).max(-2.2).min(PULLS);
        self.pull += (pull - self.pull) * (1.0 - (-dt / 0.35).exp());
        self.speed = (self.speed + self.pull * dt).max(0.0).min(limit);
        if self.speed < 0.02 && limit < 0.02 {
            (self.speed, self.pull) = (0.0, 0.0);
        }
        self.gone += self.speed * dt;
        self.traffic(dt);
        self.come();
    }

    /// The block whose crossing is the next.
    fn next(&self) -> Option<&Block> {
        self.blocks.iter().find(|block| block.number > self.through && block.line() > self.gone - 1.0)
    }

    fn lights(&mut self, dt: f64, open: bool) {
        let Some((number, line, clear)) = self.next().map(|block| (block.number, block.line(), block.crossing.is_clear())) else { return };
        let room = line - self.gone;
        self.light = match self.light {
            // It turns while one can still stop without anybody noticing.
            Light::Green if !open && room < 45.0 && room > self.speed * self.speed / (2.0 * BRAKES) + 1.0 => Light::Red(0.0, 0.0),
            Light::Green => Light::Green,
            Light::Red(_, stood) if open || stood > LONGEST => Light::Clearing,
            Light::Red(since, stood) => Light::Red(since + dt, if self.speed < 0.2 { stood + dt } else { stood }),
            Light::Clearing if clear => {
                self.through = number;
                Light::Green
            }
            Light::Clearing => Light::Clearing,
        };
        if self.light == Light::Green && room < 0.0 {
            self.through = number;
        }
    }

    fn traffic(&mut self, dt: f64) {
        let held = self.next().filter(|_| self.light != Light::Green).map(|block| (block.number, block.mouth()));
        // Those who came towards us as it turned have to be over before anybody crosses.
        let busy = held.is_some_and(|(_, [from, to])| self.towards.0.iter().any(|car| car.is_through(-(to + 5.0)) && car.at < HALF + 1.0 - from));
        let open = !busy && matches!(self.light, Light::Red(since, _) if since > 2.0);
        for block in &mut self.blocks {
            block.crossing.go(dt, open && held.is_some_and(|(number, _)| number == block.number), &mut self.dice);
        }
        self.towards.go(dt, None, held.map(|(_, [_, to])| -(to + 5.0)));
        self.after.go(dt, Some([self.gone - 2.4, self.speed]), None);
        // The next ones come out of what isn't laid out yet.
        let from = -(self.gone + 95.0);
        if self.towards.tail() - from > self.gaps[0] {
            self.towards.0.push_back(Car { at: from, speed: 10.0, fast: 10.5, own: (self.dice.next() * 1e6) as i64 });
            self.gaps[0] = 9.0 + 70.0 * self.dice.next().powi(2);
        }
        let from = self.gone - BEHIND + 10.0;
        if self.after.0.len() < 2 && self.after.tail() - from > self.gaps[1] {
            // As much faster than us at a high speed as at the plain one, or nobody would keep up.
            let fast = self.dice.range(9.6, 12.0) * (self.wanted / 9.5).max(1.0);
            self.after.0.push_back(Car { at: from, speed: self.speed.max(10.0), fast, own: (self.dice.next() * 1e6) as i64 });
            self.gaps[1] = self.dice.range(30.0, 120.0);
        }
        let last = -(self.gone - BEHIND);
        self.towards.0.retain(|car| car.at < last);
        // One that fell behind would keep the next ones from coming.
        self.after.0.retain(|car| car.at > self.gone - BEHIND);
    }

    /// Lays out what comes and forgets what has gone.
    fn come(&mut self) {
        loop {
            let (number, from) = self.blocks.back().map_or((0, BEGINS - 9.0 * EACH), |last| (last.number + 1, last.from + last.long));
            if from > self.gone + AHEAD {
                break;
            }
            let lamps = [3, 2, 3, 4, 3, 2, 4][(chance(number, 5) * 7.0) as usize % 7];
            self.blocks.push_back(Block::lay(number, from, lamps, &mut self.deck, &mut self.dice));
        }
        while self.blocks.front().is_some_and(|block| block.from + block.long < self.gone - BEHIND) {
            self.blocks.pop_front();
        }
    }

    /// Everything that can be seen out of the window, on it, or in the mirror: `looks` are those two ways.
    pub fn gather(&self, looks: &[Look; 2], sight: &mut Sight) {
        sight.clear();
        let sees = |x: f32, z: f32, wide: f32| looks.iter().any(|look| look.sees(x, z, wide));
        let seen = |thing: &Thing| sees(thing.at[0], thing.at[2], thing.half[0].hypot(thing.half[2]));
        for block in &self.blocks {
            let from = (block.from - self.gone) as f32;
            let moved = |thing: &Thing| Thing { at: [thing.at[0], thing.at[1], thing.at[2] + from], ..*thing };
            sight.solid.extend(block.solid.iter().map(moved).filter(seen));
            sight.cut.extend(block.cut.iter().map(moved).filter(seen));
            for lamp in &block.lamps {
                let at = [lamp.at[0], lamp.at[1], lamp.at[2] + from];
                if sees(at[0], at[2], lamp.radius) {
                    sight.light(Lamp { at, ..*lamp });
                }
            }
            // Our own side of the street is only ever seen far back in the mirror, and there it is as good as the other one.
            let own = |thing: &Thing| Thing { at: [-2.0 * MIDDLE as f32 - thing.at[0], thing.at[1], thing.at[2] + from], ..*thing };
            let far = |thing: &Thing| thing.at[2] < -45.0 && thing.at[0] < 40.0 && looks[1].sees(thing.at[0], thing.at[2], thing.half[0].hypot(thing.half[2]));
            sight.solid.extend(block.solid.iter().map(own).filter(far));
            self.walkers(block, &sees, sight);
            self.crossing(block, &sees, sight);
        }
        self.street_lamps(&sees, sight);
        for car in &self.towards.0 {
            drives(sight, &sees, [-ONCOMING, -car.at - self.gone], [0.0, -1.0], car);
        }
        for car in &self.after.0 {
            drives(sight, &sees, [0.2, car.at - self.gone], [0.0, 1.0], car);
        }
        sight.sort();
    }

    fn street_lamps(&self, sees: &impl Fn(f32, f32, f32) -> bool, sight: &mut Sight) {
        let mut z = ((self.gone - BEHIND) / EACH).ceil() * EACH - self.gone;
        while z < AHEAD {
            for side in [-1.0, 1.0] {
                let off = |x: f64| (side * (x - MIDDLE) - MIDDLE) as f32;
                let (at, y) = (off(LAMP[0]), LAMP[1] as f32);
                if sees(at, z as f32, 1.5) {
                    let (post, iron) = (off(KERB + 0.55), POST.map(|c| c as f32));
                    sight.block([post, y / 2.0, z as f32], [0.07, y / 2.0, 0.07], iron);
                    sight.block([(post + at) / 2.0, y, z as f32], [(post - at).abs() / 2.0 + 0.05, 0.05, 0.05], iron);
                    sight.block([at, y + 0.03, z as f32], [0.30, 0.05, 0.11], iron);
                    let mut light = |y: f32, radius: f32, strength: f64, kind: f32| {
                        sight.light(Lamp { at: [at, y, z as f32], radius, color: tint(LAMPS, strength, 0.0).map(|c| c as f32), kind });
                    };
                    light(y - 0.06, 0.14, 60.0, 0.0);
                    light(y, 2.4, 0.020, 1.0);
                }
            }
            z += EACH;
        }
    }

    /// The people of a block. They come round the corner at the far end of the side street before it, go along its fronts and
    /// leave by the one after it, or the other way. Each way has a side of the pavement and a pace of its own, so that nobody
    /// walks into anybody, and nobody ever crosses a street, where a car would go through them.
    fn walkers(&self, block: &Block, sees: &impl Fn(f32, f32, f32) -> bool, sight: &mut Sight) {
        /// How far into a side street they are behind its last house, how far round the corner, and how far apart they walk.
        const DEEP: f64 = FRONTS + 72.5;
        const ROUND: f64 = 2.5;
        const APART: f64 = 8.5;
        let way = |off: f64| {
            let aside = 0.35 + 0.6 * (FRONTS - off);
            let [near, far] = [-aside, block.row + aside];
            [[-DEEP, ROUND], [-DEEP, near], [-off, near], [-off, far], [-DEEP, far], [-DEEP, block.row - ROUND]]
        };
        let long = |way: &[[f64; 2]; 6]| way.windows(2).map(|leg| (leg[1][0] - leg[0][0]).abs() + (leg[1][1] - leg[0][1]).abs()).sum::<f64>();
        for nth in 0..(long(&way(FRONTS - 3.0)) / APART) as i64 {
            let own = |which: i64| chance(block.number, 700 + which + nth * 8);
            if own(0) > 0.70 {
                continue;
            }
            let (ahead, off) = if own(1) > 0.5 { (1.0, KERB + 0.95 + 0.2 * own(4)) } else { (-1.0, KERB + 1.80 + 0.2 * own(4)) };
            let fast = 1.1 + 0.35 * chance(block.number, 690 + ahead as i64);
            let way = way(off);
            let along = ((nth as f64 + 0.15 + 0.7 * own(3)) * APART + ahead * fast * self.time).rem_euclid(long(&way));
            let ([x, z], [dx, dz]) = on_foot(&way, along);
            let z = z + block.from - self.gone;
            if !sees(x as f32, z as f32, 0.7) {
                continue;
            }
            let umbrella = own(5) < 0.72;
            let color = if own(6) > 0.62 { tint((own(7) * 4.0).floor(), 0.30, 0.0) } else { [0.030, 0.031, 0.036] };
            sight.cut.push(Thing {
                at: [x, 1.08, z].map(|x| x as f32),
                kind: kind::WALKER as f32,
                half: [0.62, 1.08, 0.62],
                seed: own(6) as f32,
                color: color.map(|c| c as f32),
                shine: f32::from(u8::from(umbrella)),
                made: [(along / 1.42 * 2.0 * PI).rem_euclid(2.0 * PI), fast, dx * ahead, dz * ahead].map(|x| x as f32),
            });
        }
    }

    /// The cars in a side street, and the light for those who want to walk over ours there.
    fn crossing(&self, block: &Block, sees: &impl Fn(f32, f32, f32) -> bool, sight: &mut Sight) {
        let [from, to] = block.mouth().map(|z| z - self.gone);
        let middle = (from + to) / 2.0;
        for (lane, way) in [(&block.crossing.out, out_of as fn(f64) -> [[f64; 2]; 2]), (&block.crossing.into, into)] {
            for car in &lane.0 {
                let [[x, z], heading] = way(car.at);
                if x < 1.0 {
                    drives(sight, sees, [x, z + middle], heading, car);
                }
            }
        }
        // While we wait they may walk, and so its man is green.
        let walk = self.next().is_some_and(|next| next.number == block.number) && matches!(self.light, Light::Red(since, _) if since > 1.0);
        let color = if walk { [0.10, 1.0, 0.42] } else { [1.0, 0.09, 0.04] };
        let [x, z] = [(-KERB - 0.45) as f32, (from - 5.6) as f32];
        if sees(x, z, 0.5) {
            sight.block([x, 1.3, z], [0.05, 1.3, 0.05], POST.map(|c| c as f32));
            sight.block([x, 2.35, z], [0.10, 0.30, 0.13], [0.012; 3]);
            sight.light(Lamp { at: [x + 0.12, if walk { 2.22 } else { 2.48 }, z], radius: 0.085, color: color.map(|c: f32| c * 5.0), kind: 0.0 });
        }
    }

    /// The nearest mouths of side streets for the ground's shader: from where to where each is.
    pub fn mouths(&self) -> [[f32; 4]; 4] {
        let mut mouths: Vec<[f64; 2]> = self.blocks.iter().map(|block| block.mouth().map(|z| z - self.gone)).collect();
        mouths.sort_by(|a, b| a[0].abs().total_cmp(&b[0].abs()));
        let mut told = [[0.0; 4]; 4];
        for (told, [from, to]) in told.iter_mut().zip(mouths) {
            *told = [from as f32, to as f32, 0.0, 1.0];
        }
        told
    }

    /// The street's lamps as the light on everything is worked out from them: how far off a row of them is, how high, how far
    /// apart, and where one of them stands; and from where to where, and how strong.
    pub fn lamps(&self, strength: f32) -> [[[f32; 4]; 4]; 2] {
        let one = -self.gone.rem_euclid(EACH);
        let row = |x: f64| [x, LAMP[1], EACH, one].map(|x| x as f32);
        let lit = [-1000.0, 1000.0, strength, 0.0];
        [[row(-LAMP[0]), row(LAMP[0] - 2.0 * MIDDLE), [0.0; 4], [0.0; 4]], [lit, lit, [0.0; 4], [0.0; 4]]]
    }
}

/// Where one is on a way from corner to corner after so many metres, and which way it goes there.
fn on_foot(way: &[[f64; 2]], along: f64) -> ([f64; 2], [f64; 2]) {
    let (mut left, mut at) = (along, (way[0], [0.0, 1.0]));
    for leg in way.windows(2) {
        let [dx, dz] = [leg[1][0] - leg[0][0], leg[1][1] - leg[0][1]];
        let long = dx.abs() + dz.abs();
        let heading = [dx / long, dz / long];
        at = ([leg[0][0] + heading[0] * left.min(long), leg[0][1] + heading[1] * left.min(long)], heading);
        if left < long {
            break;
        }
        left -= long;
    }
    at
}

/// A car on its way, with its lamps, and the light of those on the road. They are the brighter the more one looks into them.
fn drives(sight: &mut Sight, sees: &impl Fn(f32, f32, f32) -> bool, [x, z]: [f64; 2], [dx, dz]: [f64; 2], car: &Car) {
    if !sees(x as f32, z as f32, 9.0) {
        return;
    }
    let own = |which: i64| chance(car.own, 40 + which);
    if sees(x as f32, z as f32, 2.6) {
        let mut thing = town::car([x, z], [dx, dz], PAINTS[(own(0) * PAINTS.len() as f64) as usize % PAINTS.len()]);
        // Their glasses only gleam: up close they would be flat patches of light, and the lamps in them are what shines.
        thing.made[2] = 0.88;
        sight.cut.push(thing);
    }
    let lamps = if own(1) > 0.45 { [0.80, 0.90, 1.0] } else { [1.0, 0.90, 0.72] };
    let at = |front: f64, side: f64, y: f64| [x + dx * front + dz * side, y, z + dz * front - dx * side];
    let mut light = |at: [f64; 3], radius: f32, color: [f64; 3], strength: f64, kind: f32| {
        if sees(at[0] as f32, at[2] as f32, radius) {
            sight.light(Lamp { at: at.map(|x| x as f32), radius, color: color.map(|c| (c * strength) as f32), kind });
        }
    };
    // How much of the way from the lamp to us is the way the car looks.
    let towards = |at: [f64; 3]| -(at[0] * dx + at[2] * dz) / at[0].hypot(at[2]).max(0.5);
    for side in [-0.62, 0.62] {
        let front = at(2.12, side, 0.68);
        light(front, 0.12, lamps, 1.5 + 13.0 * towards(front).max(0.0).powi(6), GLASS);
        let back = at(-2.12, side, 0.80);
        light(back, 0.10, [1.0, 0.07, 0.03], 1.2 + 4.5 * (-towards(back)).max(0.0), GLASS);
    }
    light(at(7.0, 0.0, 0.0), 5.2, lamps, 0.050, 2.0);
}

#[cfg(test)]
mod tests {
    use super::super::{BACK_HALF, BACK_LONG, BACK_YAW, WIDEST, YAW, around, lens};
    use super::*;

    const FRAME: f64 = 1.0 / 60.0;

    /// So many minutes of a song that is calm for half a minute, then louder, then opens up, and is calm again: `look` sees the
    /// street before every step of a screen's.
    fn drive(minutes: usize, mut look: impl FnMut(usize, &Street)) {
        let mut street = Street::new();
        for frame in 0..minutes * 3600 {
            look(frame, &street);
            let part = frame / 1800 % 3;
            street.go(FRAME, [4.0, 6.5, 9.0][part], part == 2);
        }
    }

    /// Everything there is, on all sides of us.
    fn all(street: &Street) -> Sight {
        let mut sight = Sight::default();
        street.gather(&[1.0, -1.0].map(|cos| Look { sin: 0.0, cos, wide: 1e6 }), &mut sight);
        sight
    }

    fn of(sight: &Sight, kind: f64) -> Vec<Thing> {
        sight.cut.iter().filter(|thing| thing.kind == kind as f32).copied().collect()
    }

    /// The way a car looks, and the one across it.
    fn sides(car: &Thing) -> [[f32; 2]; 2] {
        let [dx, dz, ..] = car.made;
        [[dx, dz], [-dz, dx]]
    }

    fn along([ax, az]: [f32; 2], [bx, bz]: [f32; 2]) -> f32 {
        ax * bx + az * bz
    }

    /// How far a place is from a car. Below 0 it is in it.
    fn beside(car: &Thing, [x, z]: [f32; 2]) -> f32 {
        let away = [x - car.at[0], z - car.at[2]];
        let [long, wide] = sides(car);
        let over = [along(away, long).abs() - car.half[2], along(away, wide).abs() - car.half[0]];
        over[0].max(0.0).hypot(over[1].max(0.0)) + over[0].max(over[1]).min(0.0)
    }

    /// How much room there is between two cars, at least. Below 0 they stand in each other.
    fn between(a: &Thing, b: &Thing) -> f32 {
        let away = [b.at[0] - a.at[0], b.at[2] - a.at[2]];
        let reach = |car: &Thing, way| {
            let [long, wide] = sides(car);
            car.half[2] * along(long, way).abs() + car.half[0] * along(wide, way).abs()
        };
        [a, b].into_iter().flat_map(sides).map(|way| along(away, way).abs() - reach(a, way) - reach(b, way)).fold(f32::NEG_INFINITY, f32::max)
    }

    #[test]
    fn nobody_drives_through_anything() {
        let (mut looked, mut closest) = (0, f32::INFINITY);
        drive(20, |frame, street| {
            if frame % 15 != 0 {
                return;
            }
            // Ours is one of them, and nobody comes near that either. Behind the houses at the far end of a side street, where
            // nobody can look, those of one street are in the way of the next one's.
            let mut cars = of(&all(street), kind::CAR);
            cars.retain(|car| car.at[0] > (-CORNER - TURN + 1.0) as f32);
            cars.push(town::car([0.2, -0.2], [0.0, 1.0], PAINTS[0]));
            looked += cars.len();
            for (nth, car) in cars.iter().enumerate() {
                for other in &cars[nth + 1..] {
                    let room = between(car, other);
                    assert!(room > 0.3, "{room} m between {:?} and {:?} after {} s", car.at, other.at, frame / 60);
                    closest = closest.min(room);
                }
            }
        });
        println!("{looked} cars, {closest:.2} m apart at the least");
        assert!(looked > 50_000);
    }

    #[test]
    fn nobody_walks_through_anything() {
        let (mut looked, mut stuck) = (0, Vec::new());
        drive(20, |frame, street| {
            if frame % 60 != 0 {
                return;
            }
            let sight = all(street);
            let cars = of(&sight, kind::CAR);
            // What one would run into: higher than a kerb, and not over one's head.
            let walls: Vec<_> = sight.solid.iter().filter(|thing| thing.at[1] - thing.half[1] < 1.7 && thing.at[1] + thing.half[1] > 0.25).collect();
            for one in of(&sight, kind::WALKER).iter().filter(|one| one.made[1] > 0.0) {
                looked += 1;
                let at = [one.at[0], one.at[2]];
                let car = cars.iter().map(|car| beside(car, at)).fold(f32::INFINITY, f32::min);
                assert!(car > 0.35, "somebody {car} m from a car at {at:?} after {} s", frame / 60);
                let inside = |wall: &&&Thing| (at[0] - wall.at[0]).abs() < wall.half[0] + 0.2 && (at[1] - wall.at[2]).abs() < wall.half[2] + 0.2;
                stuck.extend(walls.iter().filter(inside).map(|wall| (frame / 60, at, wall.kind, wall.at, wall.half)));
            }
        });
        println!("{looked} people");
        assert!(looked > 20_000);
        assert!(stuck.is_empty(), "{} of {looked} are in something: {:?}", stuck.len(), stuck[0]);
    }

    /// Which ways one can look: out of the widest window there is and any drop on it, and into the mirror.
    fn looks() -> [Look; 2] {
        [(YAW, around(WIDEST)[0] / lens(WIDEST)), (BACK_YAW, BACK_HALF[0] / BACK_LONG)].map(|(yaw, wide)| Look { sin: yaw.sin(), cos: yaw.cos(), wide })
    }

    /// Whether one of them has the top of this in it, with no wall in front.
    fn shows(one: &Thing, sight: &Sight) -> bool {
        let top = [one.at[0], one.at[1] + one.half[1], one.at[2]];
        let in_it = |look: &Look| {
            let (far, side) = (top[0] * look.sin + top[2] * look.cos, (top[0] * look.cos - top[2] * look.sin).abs());
            far > 0.0 && side < far * look.wide
        };
        let from = [0.0, super::super::HIGH, 0.0];
        let hides = |wall: &&Thing| {
            let (mut near, mut far) = (0.0_f32, 0.98_f32);
            for axis in 0..3 {
                let way = top[axis] - from[axis];
                let ends = [-1.0, 1.0].map(|side| (wall.at[axis] + side * wall.half[axis] - from[axis]) / if way.abs() < 1e-6 { 1e-6 } else { way });
                (near, far) = (near.max(ends[0].min(ends[1])), far.min(ends[0].max(ends[1])));
            }
            near < far
        };
        let is_wall = |thing: &&Thing| [kind::WALL, kind::SHOPS].contains(&f64::from(thing.kind));
        looks().iter().any(in_it) && !sight.solid.iter().filter(is_wall).any(|wall| hides(&wall))
    }

    #[test]
    fn nothing_comes_or_goes_where_it_can_be_seen() {
        let mut last: Option<(Sight, i64)> = None;
        let (mut came, mut seen) = (0, Vec::new());
        drive(8, |frame, street| {
            let (now, newest) = (all(street), street.blocks.back().map_or(0, |block| block.number));
            if let Some((was, before)) = &last {
                for (sort, reach) in [(kind::CAR, 0.5), (kind::WALKER, 0.25)] {
                    let [here, there] = [&now, was].map(|sight| of(sight, sort));
                    for (those, others, sight) in [(&here, &there, &now), (&there, &here, was)] {
                        let near = |one: &Thing| others.iter().any(|other| (one.at[0] - other.at[0]).hypot(one.at[2] - other.at[2]) < reach);
                        for one in those.iter().filter(|one| !near(one)) {
                            came += 1;
                            if shows(one, sight) {
                                seen.push((frame, sort, one.at));
                            }
                        }
                    }
                }
                if newest != *before {
                    let first = street.blocks.back().map_or(0.0, |block| block.from - street.gone) as f32;
                    for one in now.solid.iter().filter(|one| one.at[2] > first) {
                        came += 1;
                        if shows(one, &now) {
                            seen.push((frame, f64::from(one.kind), one.at));
                        }
                    }
                }
            }
            last = Some((now, newest));
        });
        let near: Vec<_> = seen.iter().filter(|(_, _, at)| at[0].hypot(at[2]) < 170.0).collect();
        println!("{came} came or went, {} of them in sight, {} of those nearer than 170 m", seen.len(), near.len());
        assert!(came > 1000 && near.is_empty(), "{} of {came}: {:?}", near.len(), near.first());
    }

    #[test]
    fn a_calm_song_waits_at_red_lights_and_one_that_has_opened_up_at_none() {
        for (pace, open) in [(4.0, false), (7.0, false), (9.0, true)] {
            let mut street = Street::new();
            let (mut stops, mut stood, mut last) = (Vec::new(), 0.0, 0.0);
            for frame in 0..10 * 3600 {
                street.go(FRAME, pace, open);
                let pull = (street.speed - last) / FRAME;
                assert!((-3.2..1.9).contains(&pull), "it jerks: {pull} m/s² at {last} m/s");
                last = street.speed;
                if street.speed < 0.05 {
                    stood += FRAME;
                    let line = street.next().map_or(0.0, |block| block.line() - street.gone);
                    assert!(street.light == Light::Green || line < 1.0, "it stands {line} m before the line");
                } else if stood > 0.5 {
                    stops.push(stood);
                    stood = 0.0;
                }
                assert!(!open || frame < 900 || street.speed > 5.0, "{} m/s in a song that has opened up, after {} s", street.speed, frame / 60);
            }
            let (longest, mean) = (stops.iter().copied().fold(0.0, f64::max), stops.iter().sum::<f64>() / stops.len().max(1) as f64);
            println!("{pace} m/s, open {open}: {} stops of {mean:.1} s, {longest:.1} at the most; {:.0} m", stops.len(), street.gone);
            assert!(if open { stops.len() < 2 } else { (6..40).contains(&stops.len()) }, "{} stops", stops.len());
            assert!(longest < LONGEST + 12.0, "it stands for {longest} s");
        }
    }

    /// The Speed knob goes to twice the pace of a loud song, which nobody in the street drives by themselves.
    #[test]
    fn somebody_follows_however_fast_the_knob_has_us_go() {
        for pace in [9.5, 19.0] {
            let mut street = Street::new();
            let (mut followed, minutes) = (0, 20);
            for _ in 0..minutes * 3600 {
                street.go(FRAME, pace, true);
                followed += usize::from(street.after.0.iter().any(|car| street.gone - car.at < 120.0));
                assert!(street.after.0.iter().all(|car| street.gone - car.at < BEHIND + 1.0), "somebody is left behind");
            }
            let share = followed as f64 / (minutes * 3600) as f64;
            println!("{pace} m/s: somebody is in the mirror {:.0}% of the time", share * 100.0);
            assert!(share > 0.5, "at {pace} m/s only {share:.2}");
        }
    }

    #[test]
    fn a_row_of_houses_has_no_hole_and_no_car_stands_at_its_corners() {
        let (mut deck, mut dice, mut from) = (Deck::default(), Dice::new(23), 0.0);
        for number in 0..60 {
            let block = Block::lay(number, from, 2 + number % 3, &mut deck, &mut dice);
            from += block.long;
            let mut z = 0.1;
            while z < block.row {
                let closed = block.solid.iter().chain(&block.cut).any(|thing| {
                    let [front, top] = [-thing.at[0] - thing.half[0], thing.at[1] + thing.half[1]];
                    // Narrow old houses stand a hand apart.
                    (thing.at[2] - z as f32).abs() <= thing.half[2] + 0.06 && f64::from(front) < FRONTS + 14.0 && top > 4.0
                });
                assert!(closed, "a hole {z:.1} m into block {number}");
                z += 0.1;
            }
            let least = block.cut.iter().filter(|thing| thing.kind == kind::CAR as f32).map(|car| f64::from(car.at[2])).fold(f64::MAX, f64::min);
            assert!(least > 5.0, "a car stands {least} m from the corner");
        }
    }
}
