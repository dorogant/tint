//! The houses of the street: a closed row, wall to wall, seen from the other side of it. What one passes at
//! thirty metres in a train stands thirteen away here, so there is more to each in its lowest eight metres, and
//! light behind most of it. They are put together from the same parts as the train's towns (`train/town.rs`).
//!
//! Each is laid out about its middle: `u` along the street, `v` away from us, below 0 on the pavement, `y` up.

use crate::train::town::{
    BISTRO, BLUE, BRICK, CLAY, CREAM, DARK, GOLD, GREEN, GREY, Lot, MINT, OCHRE, PALE, PLAIN, Paint, ROSE, SAND, SHUT, SKY, SLATE, STEEL, STONE, STUDIO, TAR, TILE,
    VINYL, WARM, WHITE, WOOD, bays, kind, of, shade, tint, turned, wall,
};

/// The parts were painted for a train that passes them thirty metres off. Close by and under street lamps the same paint is
/// darker, the more so the paler it is, so that at night the shops and their signs are the light, and not the walls.
pub(super) fn nightly(lot: &mut Lot) {
    let dark = |color: [f32; 3]| {
        if color[0] < 0.0 { color } else { color.map(|c| c * 0.57 / (1.0 + 1.7 * (0.3 * color[0] + 0.6 * color[1] + 0.1 * color[2]))) }
    };
    for thing in lot.solid.iter_mut().chain(&mut lot.cut) {
        let sort = f64::from(thing.made[0]);
        match f64::from(thing.kind) {
            kind::BOX => {
                thing.color = dark(thing.color);
                thing.shine *= 0.55;
            }
            kind::WALL | kind::GABLE => {
                if sort != wall::HALL {
                    thing.color = dark(thing.color);
                }
                thing.made[3] *= 0.45;
                // Some are out, and some have gone to bed.
                thing.shine *= 0.62;
            }
            // One looks into the shops from across the street.
            kind::SHOPS => thing.made[2] = 1.0,
            kind::FRONT => {
                thing.color = dark(thing.color);
                thing.made[3] = thing.made[3].floor() + 0.45 * thing.made[3].fract();
            }
            kind::RIDGE => {
                thing.color = dark(thing.color);
                [thing.made[0], thing.made[1], thing.made[2]] = dark([thing.made[0], thing.made[1], thing.made[2]]);
            }
            kind::ARCHES => {
                thing.color = dark(thing.color);
                thing.shine *= 0.55;
            }
            kind::TURNED => {
                thing.color = dark(thing.color);
                thing.made[2] *= 0.45;
            }
            kind::ROOF | kind::STEEL | kind::RAIL => thing.color = dark(thing.color),
            _ => {}
        }
    }
    for lamp in &mut lot.lamps {
        lamp.color = lamp.color.map(|c| c * if lamp.kind == 2.0 { 0.30 } else { 0.45 });
    }
}

/// From how wide to how wide it is, and how it is laid out.
pub(super) struct House {
    pub wide: [f64; 2],
    pub plan: fn(&mut Lot, f64),
}

const fn house(least: f64, most: f64, plan: fn(&mut Lot, f64)) -> House {
    House { wide: [least, most], plan }
}

/// What stands in a row, each once before any comes again.
pub(super) const ROW: [House; 14] = [
    house(12.5, 15.5, tenement),
    house(16.0, 17.5, cinema),
    house(11.0, 12.6, gables),
    house(13.0, 15.0, low),
    house(12.0, 15.0, works),
    house(11.5, 14.0, inn),
    house(14.0, 15.5, hotel),
    house(12.0, 14.0, tenement),
    house(20.0, 21.5, theatre),
    house(16.5, 18.0, gables),
    house(13.0, 15.0, modern),
    house(7.6, 8.4, gate),
    house(21.0, 23.0, market),
    house(14.0, 17.0, low),
];

/// The two at the ends of a block, which look round the corner as well.
pub(super) fn corner(b: &mut Lot, w: f64, d: f64) {
    let paint = b.of(&[OCHRE, ROSE, CREAM, SAND, SKY, MINT, BRICK]);
    let sort = if paint == BRICK { wall::BRICK } else { wall::TENEMENT };
    let rise = b.between(3.4, 3.7);
    let floors = if b.next() > 0.4 { 4.0 } else { 3.0 };
    let top = FOOT + floors * rise;
    let each = b.between(4.6, 6.2);
    let bay = b.between(2.3, 2.8);
    b.shops(0.0, 0.0, w, d, each, 1.0);
    b.block([0.0, -0.30, 3.95], [w + 0.6, d + 0.6, 0.30], shade(paint, 1.1));
    b.wall([0.0, 0.0, FOOT], [w, d, floors * rise], sort, paint, bays(0.5, -rise, bay, 0.45));
    b.block([0.0, -0.45, top], [w + 0.9, d + 0.9, 0.42], shade(paint, 0.9));
    let cover = b.of(&[SLATE, TILE, SLATE]);
    b.roof([0.0, -0.1, top + 0.42], [w, d, 3.6], cover, 2.2, 2.2);
    b.block([w * 0.2, d * 0.4, top + 2.0], [1.6, 0.8, 3.6], BRICK);
}

/// What one sees down a side street so wide: houses on both sides, lamps, and something at its end.
pub(super) fn side_street(b: &mut Lot, number: i64, wide: f64) {
    let from = b.middle();
    b.lane(0.0, wide, 5.0, 84.0);
    for s in [-1.0, 1.0] {
        for (nth, v) in [13.4, 32.6, 51.8].into_iter().enumerate() {
            let floors = b.of(&[3.0, 4.0, 3.0, 2.0]);
            let w = 11.0 + nth as f64;
            b.town_house(s * (wide + w) / 2.0, v, w, 19.0, floors);
        }
    }
    b.at(from, 88.0);
    match number.rem_euclid(5) {
        0 => b.church(8.2, 0.0, 0.8),
        1 => b.town_hall(-4.0, 0.0),
        2 => b.domes(0.0, 0.0, 0.9),
        3 => theatre(b, 24.0),
        _ => {
            b.tenement(-7.0, 0.0, 14.0, 4, 0.5);
            b.gabled(3.2, 0.0, 6.2, Some(1.0), None, Some(0.5));
            b.tenement(13.4, 0.0, 14.0, 3, 0.5);
        }
    }
    // The street that goes by there has its own houses.
    for s in [-1.0, 1.0] {
        b.town_house(s * 27.0, 1.0, 22.0, 12.0, 3.0);
    }
    b.at(from, 0.0);
}

/// How high the shops are in the foot of a house.
const FOOT: f64 = 4.15;

fn tenement(b: &mut Lot, w: f64) {
    let floors = if b.next() > 0.45 { 4 } else { 3 };
    b.tenement(0.0, 0.0, w, floors, 0.5);
}

/// Narrow old houses side by side, each with a gable of its own.
fn gables(b: &mut Lot, w: f64) {
    let many = (w / 5.8).round();
    let shapes = b.shuffled([1.0, 0.0, 3.0, 2.0, 4.0]);
    for (i, shape) in shapes.into_iter().take(many as usize).enumerate() {
        let high = b.between(11.0, 15.0);
        b.gabled((i as f64 + 0.5) * w / many - w / 2.0, 0.0, w / many - 0.05, Some(shape), Some(high), Some(0.5));
    }
    // They stand a hand apart, and nobody is to see the sky down there.
    b.block([0.0, 3.0, 0.0], [w, 0.5, 7.4], TAR);
}

/// Two floors under a tiled roof, and an awning over each shop.
fn low(b: &mut Lot, w: f64) {
    let paint = b.of(&[CREAM, ROSE, MINT, WHITE, OCHRE, SKY]);
    let many = (w / 5.2).round();
    b.shops(0.0, 0.0, w, 9.0, w / many, 1.0);
    b.block([0.0, -0.12, 4.02], [w, 0.3, 0.2], shade(paint, 1.1));
    b.wall([0.0, 0.0, FOOT], [w, 9.0, 3.2], wall::PLASTER, paint, bays(0.6, 3.2, 2.5, 0.4));
    let cover = b.of(&[TILE, SLATE, TILE]);
    b.ridge([0.0, -0.45, 7.35], [w, 9.9, 4.6], cover, paint);
    for s in [-0.28, 0.24] {
        b.wall([s * w, 0.5, 7.9], [1.5, 2.0, 1.4], wall::PLASTER, paint, bays(0.7, 1.4, 1.5, 0.0));
        b.gable([s * w, 0.3, 9.3], [1.8, 2.3, 0.8], paint, wall::BLANK, PLAIN);
    }
    b.block([w * 0.36, 3.6, 9.2], [1.1, 0.8, 3.6], BRICK);
    let first = (b.next() * 4.0).floor();
    for i in 0..many as usize {
        awning(b, (i as f64 + 0.5) * w / many - w / 2.0, w / many * 0.84, tint((first + i as f64) % 4.0, 0.34, 0.10));
    }
}

/// Cloth over a shop's window, lower towards the street, with the light of the shop in it.
fn awning(b: &mut Lot, u: f64, w: f64, color: Paint) {
    const OUT: f64 = 1.5;
    b.put([u, -OUT, 2.78], [w, OUT, 0.06], kind::BOX, color, 0.75, [0.0, -0.24, 0.0, 0.0]);
    b.washed([u, -OUT - 0.02, 2.36], [w, 0.04, 0.24], color, 0.45);
    b.lamp(u, -0.6, 2.5, 7.0, 0.07);
    b.pool(u, -1.3, 2.6, 0.07);
}

/// Brick over wide arches, with whoever pays the rent by now behind them.
fn works(b: &mut Lot, w: f64) {
    let c = b.of(&[BRICK, CLAY, DARK]);
    let pitch = w / (w / 4.4).round();
    b.shops(0.0, 0.75, w - 0.5, 0.1, pitch, 1.0);
    b.arches([0.0, 0.0, 0.0], [w, 0.7, 4.7], pitch, pitch * 0.39, 2.0, c, 0.55);
    b.wall([0.0, 0.0, 4.7], [w, 13.0, 8.8], wall::BRICK, c, bays(0.55, 2.93, pitch / 2.0, 0.45));
    b.block([0.0, -0.15, 4.62], [w, 0.5, 0.26], STONE);
    b.gable([0.0, -0.1, 13.5], [w, 13.2, w * 0.30], c, wall::BRICK, bays(0.5, 2.8, 3.0, 0.1));
    let word = b.of(&[STUDIO, VINYL, BISTRO, 25.0, 28.0]);
    let color = (b.next() * 4.0).floor();
    b.word([0.0, -0.32, 5.15], 0.92, word, tint(color, 1.0, 0.12), 2.6);
    for s in [-0.42, 0.42] {
        b.lamp(s * w, -0.35, 3.5, 12.0, 0.09);
        b.pool(s * w, -1.2, 3.0, 0.07);
    }
}

fn inn(b: &mut Lot, w: f64) {
    b.timbered(0.0, 0.0, w, false, true);
    for s in [-0.34, 0.12] {
        b.lamp(s * w, -0.3, 2.45, 11.0, 0.09);
        b.pool(s * w, -1.0, 3.4, 0.07);
    }
}

/// The foyer behind its doors, the canopy with the name on it, and tubes of light up the front.
fn cinema(b: &mut Lot, w: f64) {
    const OPEN: f64 = 0.70;
    let paint = b.of(&[CLAY, STONE, BRICK, GREY]);
    let first = (b.next() * 4.0).floor();
    let color = |i: f64, strength: f64, white: f64| tint((first + i) % 4.0, strength, white);
    // The foyer: its back wall, the lamps under its ceiling, a bar to one side.
    b.lit([0.0, 4.2, 0.0], [w * OPEN, 0.1, 3.9], WARM, 0.045);
    b.lit([0.0, 0.3, 3.84], [w * OPEN, 3.9, 0.06], WARM, 0.35);
    b.block([-w * 0.14, 3.1, 0.0], [w * 0.26, 0.9, 1.15], WOOD);
    b.lit([-w * 0.14, 4.0, 1.7], [w * 0.26, 0.1, 1.2], color(1.0, 1.0, 0.45), 0.35);
    for u in [-0.05, 0.13, 0.2] {
        b.someone(u * w, 2.4);
    }
    let doors = 6;
    for i in 0..=doors {
        b.block([(f64::from(i) / f64::from(doors) - 0.5) * w * OPEN, 0.25, 0.0], [if i % 2 == 0 { 0.16 } else { 0.07 }, 0.12, 3.9], TAR);
    }
    b.block([0.0, 0.25, 2.5], [w * OPEN, 0.10, 0.14], TAR);
    let side = w * (1.0 - OPEN) / 2.0;
    for s in [-1.0, 1.0] {
        let u = s * (w - side) / 2.0;
        b.wall([u, 0.0, 0.0], [side, 13.0, 4.4], wall::BLANK, shade(paint, 0.7), bays(0.0, 4.4, side, 0.5));
        // This week's bill, lit from behind.
        b.block([u, -0.12, 0.72], [side * 0.74, 0.12, 2.36], TAR);
        b.lit([u, -0.16, 0.82], [side * 0.62, 0.06, 2.14], color(if s < 0.0 { 1.0 } else { 2.0 }, 0.75, 0.20), 0.35);
        b.lit([u, -0.18, 1.7], [side * 0.36, 0.05, 0.9], color(if s < 0.0 { 2.0 } else { 3.0 }, 0.5, 0.45), 0.8);
    }
    // The canopy.
    const OUT: f64 = 2.5;
    let wide = w * 0.90;
    b.block([0.0, -OUT, 4.02], [wide, OUT, 0.98], TAR);
    b.lit([0.0, -OUT + 0.15, 3.97], [wide - 0.4, OUT - 0.3, 0.05], WARM, 0.45);
    for y in [4.03, 4.90] {
        b.lit([0.0, -OUT - 0.05, y], [wide, 0.06, 0.09], color(0.0, 1.5, 0.15), 1.0);
    }
    b.word([0.0, -OUT - 0.06, 4.20], 0.62, 26.0, color(0.0, 1.0, 0.80), 3.2);
    b.pool(-w * 0.2, -1.8, 5.0, 0.16);
    b.pool(w * 0.2, -1.8, 5.0, 0.16);
    // The front over it.
    b.wall([0.0, 0.2, 4.4], [w, 14.0, 10.0], wall::BLANK, paint, bays(0.0, 10.0, w, 0.55));
    b.washed([0.0, 0.0, 14.4], [w, 14.2, 0.5], paint, 0.10);
    for (i, h) in [7.6, 6.4, 5.2, 4.0].into_iter().enumerate() {
        for s in [-1.0, 1.0] {
            b.lit([s * (w * 0.46 - i as f64 * 0.52), 0.08, 5.3], [0.10, 0.12, h], color(i as f64, 1.2, 0.05), 1.0);
        }
    }
    b.word([0.0, 0.02, 7.2], 1.9, 8.0, color(1.0, 1.0, 0.10), 2.4);
}

/// A canopy on two posts before the door, lamps on either side of it, and tall lit windows.
fn hotel(b: &mut Lot, w: f64) {
    let c = b.of(&[CREAM, STONE, SAND, WHITE]);
    let color = (b.next() * 4.0).floor();
    b.wall([0.0, 0.0, 0.0], [w, 14.0, 4.6], wall::TENEMENT, shade(c, 0.85), bays(1.0, 4.6, w / 5.0, 0.7));
    b.block([0.0, -0.35, 4.5], [w, 0.7, 0.32], shade(c, 1.1));
    b.wall([0.0, 0.0, 4.82], [w, 14.0, 14.0], wall::TENEMENT, c, bays(0.5, 3.5, w / 5.0, 0.6));
    b.block([0.0, -0.60, 18.82], [w, 14.6, 0.45], shade(c, 0.9));
    b.roof([0.0, -0.1, 19.27], [w, 14.0, 3.6], SLATE, 1.8, 0.2);
    // The door and what shelters one before it.
    b.lit([0.0, -0.04, 0.12], [2.5, 0.08, 2.9], WARM, 0.75);
    for u in [-1.25, 0.0, 1.25] {
        b.block([u, -0.12, 0.1], [0.09, 0.1, 2.9], GOLD);
    }
    b.put([0.0, -2.7, 3.30], [3.9, 2.7, 0.30], kind::BOX, tint(color, 0.30, 0.05), 0.55, [0.0; 4]);
    b.lit([0.0, -2.6, 3.25], [3.6, 2.4, 0.05], WARM, 1.5);
    b.word([0.0, -2.78, 3.66], 0.60, 16.0, tint(color, 1.0, 0.35), 2.8);
    for s in [-1.0, 1.0] {
        b.block([s * 1.8, -2.68, 0.0], [0.08, 0.08, 3.3], GOLD);
        b.lamp(s * 2.3, -0.3, 2.7, 12.0, 0.12);
        b.lamp(s * w * 0.36, -0.3, 3.0, 9.0, 0.09);
        b.pool(s * w * 0.36, -1.0, 2.8, 0.06);
    }
    b.pool(0.0, -2.0, 4.6, 0.16);
    b.someone(-1.5, -0.75);
}

/// Steps, columns with light behind them, and what is on this week in cases beside the doors.
fn theatre(b: &mut Lot, w: f64) {
    let c = b.of(&[CREAM, SAND, STONE]);
    let (first, wide) = ((b.next() * 4.0).floor(), w * 0.62);
    for i in 0..4 {
        let i = f64::from(i);
        b.washed([0.0, -2.0 + i * 0.45, i * 0.16], [wide + 1.6 - i * 0.4, 3.0, 0.16], STONE, 0.05);
    }
    // Behind the columns: tall doors, and the light of the hall.
    b.wall([0.0, 1.7, 0.64], [wide, 12.0, 8.6], wall::TENEMENT, shade(c, 1.1), bays(1.6, 8.6, wide / 5.0, 2.2));
    b.lamp(0.0, 0.6, 6.6, 26.0, 0.12);
    b.lamp(-wide * 0.3, 0.6, 6.6, 20.0, 0.10);
    b.lamp(wide * 0.3, 0.6, 6.6, 20.0, 0.10);
    for i in 0..6 {
        b.turn((f64::from(i) - 2.5) * wide / 5.3, -0.35, 0.64, 0.45, 8.2, turned::CHIMNEY, c, of::PLASTER, 1.15, 0.0);
    }
    b.washed([0.0, -0.75, 8.84], [wide + 0.9, 3.2, 1.25], c, 0.20);
    b.gable([0.0, -0.95, 10.1], [wide + 1.4, 3.6, 2.9], c, wall::BLANK, bays(0.0, 3.0, 14.0, 0.8));
    let side = (w - wide) / 2.0;
    for s in [-1.0, 1.0] {
        let u = s * (w - side) / 2.0;
        b.wall([u, 0.0, 0.0], [side, 13.0, 11.6], wall::TENEMENT, shade(c, 0.7), bays(0.8, 5.8, side, 0.35));
        b.block([u, -0.3, 11.6], [side, 13.0, 0.5], shade(c, 0.9));
        for (i, along) in [-0.22, 0.22].into_iter().enumerate() {
            let color = |which: f64| tint((first + s + 1.0 + i as f64 + which) % 4.0, 0.6, 0.25);
            b.block([u + along * side, -0.12, 0.95], [side * 0.28, 0.12, 1.55], TAR);
            b.lit([u + along * side, -0.16, 1.05], [side * 0.22, 0.06, 1.35], color(0.0), 0.16);
            b.lit([u + along * side, -0.18, 1.55], [side * 0.14, 0.06, 0.55], color(1.0), 0.6);
        }
        b.pool(u, -1.0, 3.2, 0.09);
    }
    b.wall([0.0, 6.0, 9.2], [wide, 9.0, 4.4], wall::BLANK, c, bays(0.0, 4.0, 12.0, 0.5));
    b.turn(0.0, 6.4, 13.6, 4.2, 7.0, turned::LANTERN, c, of::METAL, 0.6, 0.0);
    b.pool(0.0, -2.4, 7.5, 0.13);
    // On the steps, out of everybody's way.
    let stand = b.cut.len();
    b.someone(1.6, -1.3);
    b.someone(2.1, -1.35);
    b.cut[stand..].iter_mut().for_each(|one| one.at[1] += 0.32);
}

/// Iron arches over the stalls of a market, with lamps on cords.
fn market(b: &mut Lot, w: f64) {
    const HIGH: f64 = 6.4;
    let iron = b.of(&[GREEN, BLUE, STEEL]);
    let first = (b.next() * 4.0).floor();
    let pitch = w / (w / 4.4).round();
    b.wall([0.0, 9.0, 0.0], [w, 0.4, HIGH], wall::BRICK, CREAM, bays(0.0, 3.2, 3.0, 0.75));
    let stalls = (w / pitch).round() as usize;
    for i in 0..stalls {
        let u = (i as f64 + 0.5) * pitch - w / 2.0;
        let color = tint((first + i as f64) % 4.0, 0.55, 0.10);
        b.lit([u, 4.6, 0.0], [pitch * 0.74, 0.2, 2.2], WARM, 0.42);
        b.block([u, 3.2, 0.0], [pitch * 0.74, 1.0, 0.95], WOOD);
        for (q, share) in [0.7, 0.3, 0.55].into_iter().enumerate() {
            let along = u + (q as f64 - 1.0) * pitch * 0.23;
            b.washed([along, 3.1, 0.95], [pitch * 0.18, 0.8, 0.22], tint((first + (i + q) as f64) % 4.0, share, 0.3), 0.5);
        }
        b.put([u, 2.7, 2.35], [pitch * 0.80, 1.9, 0.06], kind::BOX, color, 0.9, [0.0, -0.22, 0.0, 0.0]);
        b.washed([u, 2.68, 1.95], [pitch * 0.80, 0.04, 0.22], color, 0.6);
        b.lamp(u, 1.7, 3.5, 14.0, 0.12);
        if b.next() > 0.35 {
            let along = u + b.between(-0.9, 0.9);
            b.someone(along, 2.2);
        }
    }
    b.arches([0.0, 0.0, 0.0], [w, 0.5, HIGH], pitch, pitch * 0.43, 3.3, iron, 0.35);
    b.block([0.0, -0.2, HIGH], [w, 0.7, 0.35], iron);
    b.gable([0.0, 0.0, HIGH + 0.35], [w, 18.0, 4.4], iron, wall::GLASS, bays(0.35, 2.2, 1.4, 0.0));
    b.word([0.0, -0.34, HIGH - 0.95], 0.90, 24.0, tint(first, 1.0, 0.15), 2.6);
    b.pool(0.0, -0.8, 9.0, 0.10);
}

/// Glass from wall to wall, in a frame of pale stone.
fn modern(b: &mut Lot, w: f64) {
    let c = b.of(&[PALE, GREY, WHITE]);
    let floors = if b.next() > 0.5 { 4.0 } else { 3.0 };
    b.shops(0.0, 0.0, w, 12.0, w / 2.0, 1.0);
    b.wall([0.0, 0.5, FOOT], [w, 12.0, floors * 3.5], wall::GLASS, shade(c, 0.6), bays(0.6, 3.5, 1.45, 0.0));
    for i in 0..=floors as usize {
        b.washed([0.0, 0.0, FOOT + i as f64 * 3.5 - 0.1], [w, 0.7, 0.36], c, 0.05);
    }
    for s in [-0.5, 0.0, 0.5] {
        b.washed([s * (w - 0.4), 0.0, FOOT], [0.4, 0.7, floors * 3.5], c, 0.06);
    }
}

/// A wall between two houses, a gate in it, and a house at the back of the yard.
fn gate(b: &mut Lot, w: f64) {
    let c = b.of(&[STONE, BRICK, SAND]);
    b.arches([0.0, 0.0, 0.0], [w, 0.7, 4.4], w, 1.7, 2.1, c, 0.7);
    b.washed([0.0, -0.15, 4.4], [w, 1.0, 0.28], shade(c, 1.1), 0.06);
    b.lamp(0.0, 0.35, 3.3, 16.0, 0.12);
    b.pool(0.0, 0.6, 4.0, 0.16);
    b.pool(0.0, 6.0, 5.0, 0.09);
    let paint = b.of(&[CREAM, OCHRE, WHITE]);
    b.wall([0.0, 13.0, 0.0], [w + 6.0, 9.0, 8.4], wall::PLASTER, paint, bays(0.8, 2.8, 2.4, 0.5));
    b.ridge([0.0, 12.6, 8.4], [w + 6.0, 9.8, 4.6], TILE, paint);
    b.lamp(-1.3, 12.6, 2.6, 14.0, 0.10);
    for s in [-1.0, 1.0] {
        b.wall([s * (w / 2.0 + 1.5), 0.6, 0.0], [3.0, 12.0, 9.0], wall::BLANK, BRICK, SHUT);
        b.lamp(s * 2.5, -0.35, 2.7, 9.0, 0.09);
    }
}
