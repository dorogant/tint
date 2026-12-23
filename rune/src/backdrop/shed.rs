//! The drop that a saved song's plus lets go, on its way to Songs in the sidebar (`library::shed`).

use super::frost::{Window, Work};
use super::gpu::{self, Blit, Part};
use crate::fx::channels;
use crate::library::shed::{Drop, RUNS};
use rune_gpu as g;

/// `Drop` in shed.wgsl, float for float.
type Numbers = [[f32; 4]; 7];

/// Where the drop runs to: the row of Songs, in window pixels, how round it is, and the pixels in a point of the
/// smallest interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Row {
    pub rect: [f32; 4],
    pub radius: f32,
    pub unit: f32,
}

pub(crate) struct Drops {
    quads: Blit,
    nothing: g::BindGroup,
    count: usize,
}

/// How far along the way it is `age` seconds after it was let go: slowly off and quickly there.
fn along(age: f32) -> f32 {
    let share = (age / RUNS).clamp(0.0, 1.0);
    let eased = if share < 0.5 { 8.0 * share.powi(4) } else { 1.0 - 8.0 * (1.0 - share).powi(4) };
    eased * 0.75 + share * 0.25
}

/// The way it takes: from where, over what, to where.
fn way(at: [f32; 2], row: &Row) -> [[f32; 2]; 3] {
    let [left, top, wide, high] = row.rect;
    let to = [left + wide - 10.0 * row.unit, top + high / 2.0];
    let far = (to[0] - at[0]).hypot(to[1] - at[1]);
    // Hanging through a little, and more of it on a way that is nearly level.
    let sags = if (at[1] - to[1]).abs() < 30.0 * row.unit { 26.0 * row.unit } else { 6.0 * row.unit + far * 0.04 };
    [at, [at[0] + (to[0] - at[0]) * 0.55, (at[1] + to[1]) / 2.0 + sags], to]
}

fn on([a, over, b]: [[f32; 2]; 3], share: f32) -> [f32; 2] {
    let share = share.clamp(0.0, 1.0);
    [0, 1].map(|axis| {
        let (one, two) = (a[axis] + (over[axis] - a[axis]) * share, over[axis] + (b[axis] - over[axis]) * share);
        one + (two - one) * share
    })
}

/// The least that has everything of it in it, `age` seconds after it was let go: left, top, right and bottom.
fn holds(way: [[f32; 2]; 3], row: &Row, age: f32) -> [f32; 4] {
    let (share, room) = (along(age), 26.0 * row.unit);
    let mut points: Vec<[f32; 2]> = (0..=6).map(|step| on(way, share - 0.24 * step as f32 / 6.0)).collect();
    if share < 0.22 {
        points.push(way[0]);
    }
    if share > 0.68 {
        let [left, top, wide, high] = row.rect;
        points.extend([[left, top], [left + wide, top + high]]);
    }
    let first = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    let [left, top, right, bottom] = points.iter().fold(first, |[l, t, r, b], [x, y]| [l.min(*x), t.min(*y), r.max(*x), b.max(*y)]);
    [left - room, top - room, right + room, bottom + room]
}

impl Part for Drops {
    fn blit(&mut self) -> &mut Blit {
        &mut self.quads
    }
}

impl Drops {
    pub fn new(device: &g::Device, encoder: &mut g::CommandEncoder) -> Drops {
        let quads = Blit::shaded(device, "shed", include_str!("shed.wgsl"), size_of::<Numbers>() as u64);
        let nothing = quads.picture(device, &gpu::pixel(device, encoder, "nothing", g::Color::TRANSPARENT));
        Drops { quads, nothing, count: 0 }
    }

    /// Before the window is drawn: this frame's, and the row they run to.
    pub fn prepare(&mut self, f: &mut Work<'_>, window: Window, linear: bool, drops: &[Drop], row: Option<Row>) {
        self.count = 0;
        let Some(row) = row else { return };
        let size = window.size.map(|side| side as f32);
        self.quads.set_window(size);
        for drop in drops {
            let Some(at) = drop.at else { continue };
            let way = way(at.map(|side| side * window.scale), &row);
            let [a, over, b] = way;
            let [red, green, blue] = channels(drop.ink).map(|channel| channel / 255.0);
            let numbers: Numbers = [
                holds(way, &row, drop.age),
                [size[0], size[1], row.unit, f32::from(u8::from(linear))],
                row.rect,
                [a[0], a[1], b[0], b[1]],
                [over[0], over[1], row.radius, 0.0],
                [red, green, blue, 0.0],
                [along(drop.age), (drop.age - RUNS).max(0.0), 0.0, 0.0],
            ];
            f.queue.write_buffer(self.quads.slot(f.device, self.count), 0, bytemuck::cast_slice(&numbers));
            self.count += 1;
        }
    }

    /// Draws them into a pass whose target has `format` and starts at `origin` in the window.
    pub fn draw(&self, pass: &mut g::RenderPass<'_>, format: g::TextureFormat, origin: [f32; 2]) {
        (0..self.count).for_each(|number| self.quads.draw(pass, format, origin, number, &self.nothing));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen};

    const WINDOW: [u32; 2] = [900, 600];
    const ROW: Row = Row { rect: [20.0, 90.0, 224.0, 32.0], radius: 10.0, unit: 1.0 };

    fn drawn(card: &Gpu, at: [f32; 2], age: f32, all: bool) -> Vec<u8> {
        let off = Offscreen::new(&card.device, WINDOW[0], WINDOW[1]);
        let mut encoder = card.device.create_command_encoder(&Default::default());
        let mut drops = Drops::new(&card.device, &mut encoder);
        drops.ready(&card.device, [OFFSCREEN_FORMAT; 2], None);
        let mut work = Work { device: &card.device, queue: &card.queue, encoder: &mut encoder, cache: None };
        drops.prepare(&mut work, Window { size: WINDOW, scale: 1.0 }, false, &[Drop::testing(at, 0x56aaff, age)], Some(ROW));
        if all {
            // Everything of it, wherever.
            card.queue.write_buffer(drops.quads.slot(&card.device, 0), 0, bytemuck::cast_slice(&[0.0f32, 0.0, WINDOW[0] as f32, WINDOW[1] as f32]));
        }
        drops.draw(&mut gpu::begin(&mut encoder, &off.view, g::LoadOp::Clear(g::Color::BLACK)), OFFSCREEN_FORMAT, [0.0; 2]);
        off.copy(&mut encoder);
        card.queue.submit([encoder.finish()]);
        off.read(&card.device)
    }

    fn lit(picture: &[u8], [x, y]: [f32; 2]) -> bool {
        let at = (y as usize * WINDOW[0] as usize + x as usize) * 4;
        picture[at..at + 3].iter().any(|channel| *channel > 40)
    }

    /// Only the part of the window that has it is drawn for it, from the plus of a row, of the bar and of one level
    /// with Songs. And that has all of it.
    #[test]
    fn it_runs_from_the_plus_to_the_row_and_nothing_of_it_is_cut_off() {
        let Some(card) = Gpu::test_headless() else { return };
        for at in [[700.0, 480.0], [330.0, 570.0], [860.0, 110.0]] {
            for step in 0..14 {
                let age = step as f32 * 0.1;
                let picture = drawn(&card, at, age, false);
                // A quad of another size rounds a pixel's place otherwise, by one step of a channel at most.
                let whole = drawn(&card, at, age, true);
                assert!(picture.iter().zip(&whole).all(|(one, other)| one.abs_diff(*other) <= 1), "something of it is cut off after {age} s");
                let share = along(age);
                if share < 1.0 {
                    assert!(lit(&picture, on(way(at, &ROW), share)), "it isn't where it is to be after {age} s");
                } else if age > 1.4 {
                    assert!(picture.as_chunks::<4>().0.iter().all(|[r, g, b, _]| [r, g, b] == [&0; 3]), "something is left of it");
                }
            }
        }
    }

    /// The name of the row is read through what it swallowed.
    #[test]
    fn the_row_is_no_plate_of_colour_once_it_has_it() {
        let Some(card) = Gpu::test_headless() else { return };
        for age in [0.5, 0.6, 0.8, 1.0] {
            let picture = drawn(&card, [700.0, 480.0], age, false);
            let middle: Vec<f32> = (50..110).map(|x| {
                let at = (106 * WINDOW[0] as usize + x) * 4;
                crate::fx::luma([picture[at], picture[at + 1], picture[at + 2]].map(f32::from))
            }).collect();
            let most = middle.iter().fold(0.0, |most: f32, light| most.max(*light));
            assert!(most < 0.42, "{most} behind the name after {age} s");
        }
    }
}
