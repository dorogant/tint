//! The pictures of the trees. Each kind is grown once, limb by limb (`tint_song::train::grow`), its
//! picture is taken from the side at twice its size, and laid on a sheet beside the others.

use super::super::gpu::{Canvas, Card, Gone, Sizes};
use super::ways::{self, Depth, Way};
use rune_gpu as g;
use rune_gpu::util::{BufferInitDescriptor, DeviceExt};
use tint_song::shader::train as shader;
use tint_song::train::{Grown, SHEET, TILES, grow};

const FORMAT: g::TextureFormat = g::TextureFormat::Rgba8Unorm;
/// The smallest is a thirty-second of the largest. A tree is no larger than that half a kilometre off.
const SIZES: u32 = 6;
const SAMPLES: u32 = 4;

/// The sheet, at all its sizes. Nothing if nobody waits for it any more.
pub(super) fn plant(card: &Card, gone: Gone<'_>) -> Option<Sizes> {
    let device = &card.device;
    let layout = ways::layout(device, &[ways::numbers(0)]);
    // They grow while their shaders are made.
    let (grown, pipelines, taken) = std::thread::scope(|threads| {
        let grown = threads.spawn(|| grow(gone));
        let taken = threads.spawn(|| ways::halving(card, FORMAT, gone));
        let way = |label, shaders| Way { label, shaders, rows: 3, format: FORMAT, blend: None, depth: Depth::Solid, samples: SAMPLES };
        let pipelines = Way::all(card, gone, &shader::grow(), &layout, [way("train limbs", shader::LIMB), way("train leaves", shader::LEAF)]);
        (grown.join().ok().flatten(), pipelines, taken.join().ok().flatten())
    });
    let (grown, [limbs, leaves], taken) = (grown?, pipelines?, taken?);

    let sheet = Sizes::new(device, "train sheet", SHEET, FORMAT, SIZES);
    // As large as the largest of them wants it.
    let most = |side: fn(&tint_song::train::Tile) -> u32| TILES.iter().map(side).max().unwrap_or(1) * 2;
    let large = [most(|tile| tile.width), most(|tile| tile.height)];
    let fine = ways::canvas(device, "train tree", large, FORMAT, SAMPLES);
    let depth = ways::depth(device, large, SAMPLES);
    let whole = Canvas::new(device, "train tree", large, FORMAT);
    let list = |things: &[[f32; 12]]| {
        let contents = bytemuck::cast_slice(things);
        device.create_buffer_init(&BufferInitDescriptor { label: Some("train tree"), contents, usage: g::BufferUsages::VERTEX })
    };
    for (nth, (tile, Grown { strokes, sprays })) in TILES.iter().zip(&grown).enumerate() {
        if gone() {
            return None;
        }
        // Its middle and one over half its size in metres, and half its depth: `Shot` in shaders/train/grow.wgsl.
        let shot = [tile.left + tile.wide / 2.0, tile.tall / 2.0, 2.0 / tile.wide, 2.0 / tile.tall, tile.deep, 0.0, 0.0, 0.0];
        let given = ways::group(device, &layout, [ways::told(device, &shot).as_entire_binding()]);
        let [x, y, width, height] = [tile.x, tile.y, tile.width, tile.height];
        // The pass that lays it down runs over its part of the sheet alone, but counts from the sheet's corner.
        let [across, down] = [0, 1].map(|side| 2.0 / large[side] as f32);
        let way = [SHEET[0] as f32 * across, SHEET[1] as f32 * down, -(x as f32) * across, -(y as f32) * down];
        let taking = taken.group(device, &ways::told(device, &way), Some(&whole.view));
        // Each is handed over by itself, or the window would wait for all thirty with its next frame.
        card.handing(|encoder| {
            {
                let mut pass = ways::begin(encoder, &fine, Some(&whole.view), &depth);
                pass.set_viewport(0.0, 0.0, (width * 2) as f32, (height * 2) as f32, 0.0, 1.0);
                pass.set_bind_group(0, &given, &[]);
                for (pipeline, corners, things) in [(&limbs, shader::CARD_CORNERS, strokes), (&leaves, shader::LEAF_CORNERS, sprays)] {
                    if !things.is_empty() {
                        pass.set_pipeline(pipeline);
                        pass.set_vertex_buffer(0, list(things).slice(..));
                        pass.draw(0..corners, 0..things.len() as u32);
                    }
                }
            }
            let load = if nth == 0 { g::LoadOp::Clear(g::Color::TRANSPARENT) } else { g::LoadOp::Load };
            taken.draw_on(encoder, &sheet.each[0], &taking, load, Some([x, y, width, height]));
        });
    }
    card.handing(|encoder| ways::halve(encoder, device, &taken, &sheet));
    Some(sheet)
}
