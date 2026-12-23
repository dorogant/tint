//! The flat plates that stand for the materials in a window's first picture on Windows, which the
//! processor paints while the graphics chip gets ready.

use rune::compose::{CpuEffectSite, CpuEffectTarget};
use rune::render::Instance;
use std::ops::Range;

/// How far along an edge a corner reaches, in radii: a little more than Rune's continuous ones do.
const CORNER: f32 = 1.6;

/// Paints the plate of `slot`, to the byte what `CpuEffectSite::paint_fallback` paints. That one
/// measures every pixel it may paint against the plate's edge and against its clip's, and glass that
/// shines past its edge may paint the whole window: 530 of the 680 ms the owner's PC took to show one.
/// All but the 60 000 along the edges are one colour, over what mostly is one colour as well.
pub(super) fn paint(slot: &mut CpuEffectSite<'_>) {
    let Some(plate) = slot.instance.effect_fallback_rect() else { return };
    let ([left, top, width, height], [x, y, wide, high]) = (slot.scissor, plate.rect);
    let across = among(left..left + width, slot.origin[0], x - 1.0, x + wide + 1.0);
    let laid = laid(plate.fill);
    for y in among(top..top + height, slot.origin[1], y - 1.0, y + high + 1.0) {
        let inside = inside(slot, &plate, across.clone(), y);
        for edge in [across.start..inside.start, inside.end..across.end] {
            if !edge.is_empty() {
                slot.scissor = [edge.start, y, edge.end - edge.start, 1];
                slot.paint_fallback();
            }
        }
        lay(&mut slot.target, y, inside, &laid);
    }
    slot.scissor = [left, top, width, height];
}

/// Those of `pixels` whose middles lie between `from` and `to`. The first of all is at `origin`.
fn among(pixels: Range<u32>, origin: f32, from: f32, to: f32) -> Range<u32> {
    let at = |place: f32| place - origin - 0.5;
    let first = (at(from).ceil() as u32).clamp(pixels.start, pixels.end);
    first..((at(to).floor() + 1.0) as u32).clamp(first, pixels.end)
}

/// Those of the pixels `across` row `y` that neither the edge of `plate` nor that of its clip has a part
/// in. They may be fewer than there are, down to none.
fn inside(slot: &CpuEffectSite<'_>, plate: &Instance, across: Range<u32>, y: u32) -> Range<u32> {
    let none = across.start..across.start;
    let slanted = plate.uv != [0.0; 4];
    // The clip fades by steps of its own, which may go up and down.
    let stepped = plate.fade[2] & 0x8080_8080 != 0;
    if slanted || stepped {
        return none;
    }
    let row = slot.origin[1] + y as f32 + 0.5;
    let [x, top, wide, high] = plate.rect;
    let border = plate.params[0].max(0.0) + 1.0;
    let corner = border + CORNER * plate.radii.iter().fold(0.0f32, |most, radius| most.max(radius.abs()));
    let depth = (row - top).min(top + high - row);
    if depth < border {
        return none;
    }
    let aside = if depth < corner { corner } else { border };
    let [from, _, to, _] = plate.clip;
    let inside = among(across, slot.origin[0], (x + aside).max(from + 1.0), (x + wide - aside).min(to - 1.0));
    // A clip that is whole at both ends of a row is whole between them, be it soft or round.
    let whole = |x: u32| slot.clip_alpha([slot.origin[0] + x as f32 + 0.5, row]) == 1.0;
    if !inside.is_empty() && whole(inside.start) && whole(inside.end - 1) { inside } else { none }
}

/// What every value of each of a pixel's four channels becomes under `color`, value by value. A cover shines
/// through the song's bar with a colour of its own in every pixel; a channel knows only 256.
fn laid(color: [f32; 4]) -> [u8; 1024] {
    let mut values = std::array::from_fn(|at| (at / 4) as u8);
    let mut target = CpuEffectTarget::new(&mut values, 1024, [0, 0, 256, 1]);
    for x in 0..256 {
        target.blend_over_rgba(x, 0, color);
    }
    values
}

/// Turns the pixels `along` row `y` into what `laid` says of them, asking once for all that are the same and
/// next to each other.
fn lay(target: &mut CpuEffectTarget<'_>, y: u32, along: Range<u32>, laid: &[u8; 1024]) {
    let left = target.scissor()[0];
    let Some(row) = target.row_mut(y) else { return };
    let (row, _) = row[(along.start - left) as usize * 4..(along.end - left) as usize * 4].as_chunks_mut::<4>();
    let over = |under: [u8; 4]| std::array::from_fn(|at| laid[usize::from(under[at]) * 4 + at]);
    let mut last = ([0; 4], over([0; 4]));
    for pixel in row {
        if *pixel != last.0 {
            last = (*pixel, over(*pixel));
        }
        *pixel = last.1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Color;
    use rune::compose::CpuPixelFormat;
    use rune::render::KIND_EFFECT;

    const SIZE: [u32; 2] = [88, 52];

    /// What `paint` leaves in a window of `SIZE` that had something in it: one colour on the left, a
    /// different one in each pixel on the right.
    fn painted(instance: &Instance, origin: [f32; 2], scissor: [u32; 4], paint: fn(&mut CpuEffectSite<'_>)) -> Vec<u8> {
        let [width, height] = SIZE;
        let mut pixels: Vec<u8> = (0..width * height)
            .flat_map(|index| if index % width < 40 { [30, 20, 14, 255] } else { index.wrapping_mul(2_654_435_761).to_le_bytes() })
            .collect();
        let stride = width as usize * 4;
        paint(&mut CpuEffectSite {
            index: 0,
            instance,
            mark: 0,
            data: instance.uv,
            scale: 1.0,
            opacity: instance.fill[3],
            slant: instance.border[2],
            format: CpuPixelFormat::Bgra8Premul,
            origin,
            size: SIZE,
            scissor,
            in_layer: false,
            srgb_blend: true,
            fade_stops: [0.0; 2],
            backdrop: None,
            target: CpuEffectTarget::new(&mut pixels, stride, scissor),
        });
        pixels
    }

    fn slot(rect: [f32; 4], radii: [f32; 4], fill: Color, border: (f32, Color)) -> Instance {
        let ([fill, edge, alphas], width) = Instance::pack_effect_fallback(fill, border.0, border.1);
        Instance {
            rect,
            radii,
            fill: [fill, edge, alphas, 1.0],
            border: [0.0, 0.0, 0.0, width],
            params: [0.0, KIND_EFFECT, 0.0, 1.0],
            uv: [0.0; 4],
            clip: [-1.0e4, -1.0e4, 1.0e4, 1.0e4],
            fade: [0; 4],
        }
    }

    #[test]
    fn a_plate_is_to_the_byte_what_rune_would_paint() {
        let whole = [0, 0, SIZE[0], SIZE[1]];
        // The window itself, one in it, one that is larger, a small one, and two that are out of sight.
        let rects = [
            [0.0, 0.0, 88.0, 52.0],
            [3.25, 2.5, 72.0, 40.75],
            [-20.5, -8.0, 91.3, 90.0],
            [30.2, 10.7, 9.5, 7.25],
            [-60.0, 4.0, 48.0, 40.0],
            [90.5, -50.0, 60.0, 45.0],
        ];
        let corners = [[0.0; 4], [12.0; 4], [-16.0; 4], [40.0; 4], [12.0, 0.0, -8.0, 4.5]];
        let fills = [Color::srgb(0x0b0e14), Color::srgb(0x20242d).alpha(0.4), Color::TRANSPARENT];
        let borders = [(0.0, Color::TRANSPARENT), (1.0, Color::WHITE.alpha(0.08)), (2.5, Color::srgb(0xb9c0c9))];
        // Whole, hard, soft on the left and at the bottom, round, and soft by steps. 0x4a00 is 12 in half precision.
        let clips = [
            ([-1.0e4, -1.0e4, 1.0e4, 1.0e4], [0; 4]),
            ([10.5, 5.25, 70.75, 40.5], [0; 4]),
            ([4.0, 0.0, 80.0, 48.0], [0x4a00, 0xca00_0000, 0, 0]),
            ([2.0, 2.0, 70.5, 46.0], [0, 0, 0, 9.0f32.to_bits()]),
            ([4.0, 0.0, 80.0, 48.0], [0x4a00, 0, 0x80, 0]),
        ];
        let mut tried = 0;
        for rect in rects {
            for radii in corners {
                for fill in fills {
                    for border in borders {
                        for (clip, fade) in clips {
                            for (opacity, slant) in [(1.0, 0.0), (0.6, 0.0), (1.0, 0.2)] {
                                let mut one = slot(rect, radii, fill, border);
                                (one.clip, one.fade, one.fill[3], one.border[2]) = (clip, fade, opacity, slant);
                                for (origin, scissor) in [([0.0; 2], whole), ([7.0, 3.0], [11, 5, 60, 40])] {
                                    let rune = painted(&one, origin, scissor, |slot| _ = slot.paint_fallback());
                                    assert!(painted(&one, origin, scissor, paint) == rune, "{one:?} from {origin:?} in {scissor:?}");
                                    tried += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(tried, 6 * 5 * 3 * 3 * 5 * 3 * 2);
    }

    /// It is there to leave the most of a plate to a plain copy.
    #[test]
    fn only_the_edges_of_a_plate_are_measured() {
        let one = slot([0.0, 0.0, 88.0, 52.0], [-10.0; 4], Color::srgb(0x20242d).alpha(0.4), (1.0, Color::WHITE.alpha(0.08)));
        let _ = painted(&one, [0.0; 2], [0, 0, SIZE[0], SIZE[1]], |slot| {
            let plate = slot.instance.effect_fallback_rect().unwrap();
            let rows = [0, 1, 2, 17, 18, 26, 51].map(|y| inside(slot, &plate, 0..SIZE[0], y));
            assert_eq!(rows, [0..0, 0..0, 18..70, 18..70, 2..86, 2..86, 0..0]);
        });
        // And nothing past them, wherever the slot may paint: a middle at 9.5 is not yet at 10.
        assert_eq!([(10.0, 20.0), (-60.0, -12.0), (100.0, 120.0), (-5.0, 500.0)].map(|(from, to)| among(4..88, 0.0, from, to)), [10..20, 4..4, 88..88, 4..88]);
    }
}
