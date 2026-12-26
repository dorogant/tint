//! The materials: liquid metal, glass, mesh gradients and light. Rune's effects
//! crate (`rune-fx`) shades them on the GPU, under and over the elements that
//! ask for them.
//!
//! A view asks with one of the functions here. Each returns an *effect slot*: an
//! element with no paint of its own, laid out, clipped, moved and faded like any
//! other, whose presented rectangle and corner radius are the shape the material
//! takes. `plate` makes a box with one for its face. What a slot asks for is in its
//! mark and four numbers, which `layer` reads back; the compositor (`Gfx`) draws it.
//!
//! What the materials cost, and the rule that pays for it: they move only while
//! a song plays in a window somebody can see with motion allowed (`Gfx::flowing`).
//! Paused, hidden or still, the clock they are drawn at stops where it was, no
//! frame is asked for, and the window rests exactly as it did before there were
//! materials. A one-shot (a ripple) runs to its end and then stops the same way.
//! The one exception is `radar`, which says that something is waiting: most of
//! what is waited for (a connection, a device to be picked) comes while nothing
//! plays, so it keeps a clock of its own for as long as it is on screen.

mod compositor;
mod plate;

pub use compositor::{Gfx, is_slow};

use crate::backdrop::mesh::Flow;
use crate::backdrop::{Backdrop, band, clear, frost, halo, playhead, tiles};
use crate::model::ArtId;
use crate::theme::{eyes, hairline};
use rune::{Color, El, Transition, effect, el};
use rune_fx::{
    FillAnchor, FlutedGlassParams, Fx, FxLayer, GlowParams, GlowStyle, LensParams, LiquidMetalParams, MeshGradientParams,
    PulseParams, PulseStyle, Rgb, Shape, Stops, rgb,
};

const METAL: u32 = 1;
const GLASS: u32 = 2;
const FLUTED: u32 = 3;
const MESH: u32 = 4;
const GLOW: u32 = 5;
const PULSE: u32 = 6;
const RIPPLE: u32 = 7;
const BACKDROP: u32 = 8;
const DEPTH: u32 = 9;
const BAND: u32 = 10;
const GLOSS: u32 = 11;
const PLAYHEAD: u32 = 12;
const RIBS: u32 = 16;
const FLIP: u32 = 17;
const SHED: u32 = 18;
const BARS: u32 = 19;
const PILL: u32 = 20;

/// How far past a small control the shadow of its glass goes: `REACH` in pill.wgsl.
const SHADOW: f32 = 24.0;

/// What a piece of `GLASS` looks through, in the mark's second byte.
///
/// Nothing: `film_blob` darkens what is there, and has a lit edge.
const EDGED: u32 = 6;
/// The window's background, as it is and blurred.
const CLEAR: u32 = 1;
const MISTED: u32 = 2;
/// Whatever is drawn behind it, as it is and blurred.
const DRAWN: u32 = 3;
const FROSTED: u32 = 4;
/// The window's background as it is, on a page that has it blurred (`crystal`), or nothing.
const CRYSTAL: u32 = 8;
/// The background half as blurred, for the pane that words are read on.
const SHEER: u32 = 9;

/// The polished metals. `Settings::metal` is the one the interface is trimmed in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Metal {
    #[default]
    Chrome,
    Gunmetal,
}

impl Metal {
    pub const ALL: [Metal; 2] = [Metal::Chrome, Metal::Gunmetal];

    pub fn name(self) -> &'static str {
        ["Chrome", "Gunmetal"][self as usize]
    }

    /// The colour a glyph on a face of this metal is drawn in: dark on chrome,
    /// white on gunmetal.
    pub fn ink(self) -> Color {
        if self == Metal::Gunmetal { Color::WHITE.alpha(0.92) } else { Color::srgb(0x0b0d12).alpha(0.86) }
    }

    /// The metal's brightest tone (its darkest, where the ink is white): what is
    /// pooled under a glyph, so it reads whatever reflection passes beneath it.
    pub fn ground(self) -> Color {
        Color::srgb([0xf4f6f9, 0x0b0d12][self as usize])
    }
}

/// Liquid metal filling the slot: a studio reflected in a polished, domed face
/// that ripples while music plays. For faces up to a few hundred points across:
/// a button, a knob, a badge.
pub fn metal(metal: Metal) -> El {
    metal_slot(metal, 0.0, 0.0)
}

/// Until the graphics chip is ready a metal is its flat colour.
fn metal_slot(metal: Metal, border: f32, own: f32) -> El {
    let flat = Color::srgb([0xb9c0c9, 0x565d68][metal as usize]);
    let slot = effect(METAL).effect_data([metal as u32 as f32, border, 1.0, own]);
    if border > 0.0 { slot.effect_fallback_border(border, flat) } else { slot.effect_fallback(flat) }
}

/// A tube of liquid metal `width` points wide just inside the slot's edge. Not
/// for a cover, a tile, a panel or the bar: a window full of them is a window of
/// silver outlines, and the owner asked for those to go.
pub fn metal_rim(metal: Metal, width: f32) -> El {
    metal_slot(metal, width, 0.0)
}

/// Like `metal`, with the ripples pinned to the slot instead of the window, so a
/// row of equal knobs matches and a knob that moves carries its reflections.
pub fn metal_own(metal: Metal) -> El {
    metal_slot(metal, 0.0, 1.0)
}

/// What a piece of glass stands on, which is what it is looked through at.
///
/// Glass that looks at what is drawn behind it is dear: the window is drawn up to it,
/// copied, and the rest drawn after. Nearly all of Tint's stands on the window's
/// background and on nothing else, so it is given a picture of that to look through
/// instead (`On::BACKGROUND`), and what stands on such glass looks through both.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct On {
    /// `CLEAR`, `MISTED`, `DRAWN` or `EDGED`.
    looks: u32,
    /// How much the glass between it and the background darkens.
    veil: f32,
}

impl On {
    pub const BACKGROUND: On = On { looks: CLEAR, veil: 0.0 };

    /// The background blurred, for what has words on it.
    pub const MIST: On = On { looks: MISTED, veil: 0.0 };

    /// Whatever is drawn there: a picture, a page that scrolls.
    pub const DRAWN: On = On { looks: DRAWN, veil: 0.0 };

    /// Something drawn there that is soft already, with nothing in it to blur or to see bent.
    /// The glass needn't look at it, only darken it and catch the light at its edge.
    pub const SOFT: On = On { looks: EDGED, veil: 0.0 };

    /// What stands on a `sheer` pane of `veil` that stands on this.
    pub fn sheer(self, veil: f32) -> On {
        if matches!(self.looks, DRAWN | EDGED) { self } else { On { looks: SHEER, veil: both(self.veil, veil) } }
    }

    /// What stands on a `sheet` of `veil` that stands on this.
    pub fn sheet(self, veil: f32) -> On {
        // What is drawn has been darkened already.
        if matches!(self.looks, DRAWN | EDGED) { self } else { On { looks: MISTED, veil: both(self.veil, veil) } }
    }
}

/// How much two veils darken, one over the other.
fn both(under: f32, over: f32) -> f32 {
    1.0 - (1.0 - under) * (1.0 - over)
}

/// Frosted glass that words can stand on: a page, the sidebar, the bar. `veil` 0 to 1
/// mixes it toward Tint's near-black, so white text on it stays readable whatever is
/// behind. It has no lit edge: a rim that reads as polish round a pill is a silver tube
/// round a panel, and a window has several.
pub fn sheet(on: On, veil: f32) -> El {
    match on.looks {
        DRAWN => return over(glass_slot(FROSTED, 0.0, veil, 1.0, frost::REACH)),
        EDGED => return haze(veil),
        _ => {}
    }
    glass_slot(MISTED, 0.0, both(on.veil, veil), 1.0, 24.0)
}

/// A `sheet` half as frosted, for the pane that words are read on: what is behind it keeps its
/// shapes, and only what is as fine as a letter is gone.
pub(crate) fn sheer(on: On, veil: f32) -> El {
    if matches!(on.looks, DRAWN | EDGED) { sheet(on, veil) } else { glass_slot(SHEER, 0.0, both(on.veil, veil), 1.0, 24.0) }
}

/// A `sheet` on something that is soft already: a plate that does to its colours what the
/// glass would. It doesn't look at what is behind it, so it costs nothing, and it is the
/// same on a page that fades in, which is drawn where there is nothing behind it yet.
pub(crate) fn haze(veil: f32) -> El {
    if eyes().solid {
        return solid(veil, false);
    }
    // `frosted` in rune-fx's distort.wgsl keeps this much of a colour and adds this much light.
    let (kept, lit) = (0.68 * (1.0 - veil), 0.11 * (1.0 - veil));
    let color = channels(VEIL).map(|channel| (lit * 255.0 + channel * veil) / (1.0 - kept));
    el().fill(Color::srgb(packed(color)).alpha(1.0 - kept))
}

/// A bar of clear glass on a page of words, for the one being read: it shows the window's background
/// sharp where the page has it blurred, and bends it along its edge. `on` is what stands on the page.
/// Where that is something soft already, there is nothing to look at, and it only catches the light.
pub(crate) fn crystal(on: On) -> El {
    if eyes().solid {
        return solid(0.3, true);
    }
    effect(GLASS + (CRYSTAL << 8))
        .effect_data([if on.looks == EDGED { 0.0 } else { 1.0 }, 0.0, 0.0, 0.0])
        .effect_bleed(24.0)
        .effect_fallback(Color::srgb(0x20242d).alpha(0.4))
        .effect_fallback_border(1.0, Color::WHITE.alpha(0.08))
}

/// The glass of a small control: the toolbar's, and those on a page. It is a little lighter than what
/// it stands `on`, which shows through blurred and is bent at its edge, and only a hair of that edge
/// catches the light, at the upper left and the lower right (`pill.wgsl`). `plate` is how dark a plate
/// stands in for it where nothing is to show through (`Eyes`).
pub fn quiet(on: On, plate: f32) -> El {
    if eyes().solid {
        return solid(plate, true);
    }
    // Until the graphics chip is ready, what it makes of what is behind it, but for the blur.
    effect(PILL + (on.looks << 8))
        .effect_data([on.veil, 0.0, 0.0, 0.0])
        .effect_bleed(SHADOW)
        .effect_fallback(Color::srgb(0x5d6066).alpha(0.35))
        .effect_fallback_border(1.0, Color::WHITE.alpha(0.06))
}

/// Until the graphics chip is ready glass is a flat plate, about as light as what it shows of
/// the background later. The bar's hides the page that passes under it, which it can't blur.
/// `dull` is how little its edge is lit.
fn glass_slot(looks: u32, blob: f32, veil: f32, dull: f32, bleed: f32) -> El {
    if eyes().solid {
        // A small control, and the bar, which lies on a page and has to be told from it.
        return solid(veil, dull < 1.0 || looks == FROSTED);
    }
    let edge = if dull >= 1.0 { (0.0, Color::TRANSPARENT) } else { (1.0, Color::WHITE.alpha(0.08)) };
    let hides = if looks == FROSTED { 1.0 } else { 0.3 + 0.5 * veil };
    effect(GLASS + (looks << 8))
        .effect_data([blob, veil, dull, 0.0])
        .effect_bleed(bleed)
        .effect_fallback(Color::srgb(0x20242d).alpha(hides))
        .effect_fallback_border(edge.0, edge.1)
}

/// What stands in for glass when nothing is to show through (`Eyes`): a plate, the darker the more
/// of what lies behind it the glass would have hidden. What stands on a page is lighter, with an edge.
fn solid(veil: f32, stands_on_a_page: bool) -> El {
    let plate = el().fill(Color::srgb(plate_color(veil, stands_on_a_page)));
    if stands_on_a_page || eyes().strong { plate.border(1.0, hairline(0.12)) } else { plate }
}

pub(crate) fn plate_color(veil: f32, stands_on_a_page: bool) -> u32 {
    between(if stands_on_a_page { 0x39414f } else { 0x262c37 }, VEIL, veil)
}

/// The window is drawn up to `slot` before it, which is what it sees.
fn over(slot: El) -> El {
    if eyes().solid { slot } else { slot.effect_backdrop(true).effect_backdrop_bounded(true) }
}

/// Glass that merges, like two drops, with a second shape: the element keyed
/// `blob-{blob}` anywhere in the window, wherever Rune presents it this frame.
/// Move that element on a spring and the glass bulges round it and lets go. The
/// keyed element paints nothing itself; give it a size and a place.
/// `blob` is 1 to 255. Taken: 2 and 3 the pickers on Stats, 20 to 27 Settings and the
/// popovers, 41 and 42 an artist's releases.
///
/// It darkens what it stands on, bends none of it, and its edge is all but unlit: lit in
/// full they were silver outlines round every row of Settings.
pub fn film_blob(veil: f32, blob: u8) -> El {
    glass_slot(EDGED, f32::from(blob), veil, 0.9, 48.0)
}

/// The marker a `film_blob` merges with. Lay it out and move it; it is invisible.
pub fn blob(id: u8) -> El {
    el().key(format!("blob-{id}"))
}

/// Ribbed glass, `rib` points a flute, over what is behind the slot, blurred by
/// `frost` (0 to 1). For something with colour behind it and at most a large title
/// on it: small words are lost among the ribs (the lyrics were tried). It is dear, for
/// what is behind it is copied and blurred for every picture: `band` draws its own.
pub fn fluted(rib: f32, frost: f32) -> El {
    effect(FLUTED).effect_data([rib, frost, 0.0, 0.0]).effect_backdrop(true).effect_backdrop_bounded(true)
}

/// A slow mesh gradient in the playing cover's colours (`Artwork::palette`), or
/// in Tint's own blues when there is none. The window's backdrop.
pub fn mesh() -> El {
    effect(MESH).effect_data([-1.0, 0.0, 0.0, 0.0])
}

/// What the window has behind its glass: `kind`, filling the slot. A live one
/// is drawn by the stage in `backdrop` and moves with the song; Gradient is the
/// mesh above. Any number of slots may show the same kind: they share one picture.
pub fn backdrop(kind: Backdrop) -> El {
    if kind == Backdrop::Gradient { mesh() } else { live(kind, 0.0) }
}

fn live(kind: Backdrop, dusk: f32) -> El {
    effect(BACKDROP).effect_data([kind.number(), dusk, 0.0, 0.0]).effect_fallback(Color::srgb(0x0b0e14))
}

/// `backdrop` for the window itself. The live ones are held down
/// to what white text can sit on as they are drawn; the gradient is dimmed here, in its colours,
/// so that whatever is behind the window is one thing, drawn once. `dusk` darkens a live one
/// further, 0 to 1, for a page that has no glass of its own: the window comes to it over a moment,
/// and what stands on `On::BACKGROUND` with it.
pub(crate) fn behind(kind: Backdrop, dusk: f32) -> El {
    if kind == Backdrop::Gradient { effect(MESH).effect_data([-1.0, 0.42, 0.0, 0.0]) } else { live(kind, dusk) }
}

/// The playing cover's light, filling the slot: a copy of it that is blurred until nothing
/// else is left, and dimmed until words can stand on it. For a page on the window's gradient.
pub(crate) fn depth() -> El {
    effect(DEPTH)
}

/// The light behind the heading of a list's page, strongest at the slot's top and gone at its
/// bottom: a decoded cover once more, soft, under ribbed glass.
pub(crate) fn band(cover: &ArtId) -> El {
    let [a, b] = band::number(cover);
    effect(BAND).effect_data([a, b, 0.0, 0.0])
}

/// The same for what has no picture: its mesh gradient, as `mesh_of` draws it.
pub(crate) fn band_of(colors: [u32; 4], seed: u8) -> El {
    effect(BAND + ((u32::from(seed) + 1) << 8)).effect_data(colors.map(|color| (color & 0xff_ffff) as f32))
}

/// The light of a cover, or of the gradient that what has no picture has, that comes out as `cast` says while the pointer
/// is on this, in the library (`gleam::followed`).
pub(crate) fn ribs(of: band::Of, cast: tiles::Cast) -> El {
    let mark = RIBS + (cast.number() << 17);
    match of {
        band::Of::Cover([a, b]) => effect(mark).effect_data([a, b, 0.0, 0.0]),
        band::Of::Mesh(colors, seed) => effect(mark + ((seed + 1) << 8)).effect_data(colors.map(|color| (color & 0xff_ffff) as f32)),
    }
}

/// What the pointer's lamp (`library::gleam`) makes of the cover it is over, which this lies on: `cover`'s own colours
/// brighter near the lamp, or those of the gradient that what has no picture has.
pub(crate) fn gloss(cover: Option<&ArtId>) -> El {
    let [a, b] = cover.map_or([0.0; 2], band::number);
    effect(GLOSS + (u32::from(cover.is_none()) << 8)).effect_data([a, b, 0.0, 0.0])
}

/// The playhead's line on Now Playing with the caret on it, or the caret alone, or in Settings a sample of a design.
/// The slot goes from where the song begins to where it ends, and is `playhead::TALL` points high.
pub(crate) fn playhead(of: playhead::Of) -> El {
    let share = if let playhead::Of::Sample(_, share) = of { share } else { 0.0 };
    effect(PLAYHEAD + (of.number() << 8)).effect_data([share, 0.0, 0.0, 0.0]).effect_bleed(playhead::REACH)
}

/// A mesh gradient in four colours of your own (0xRRGGBB): a tile, a placeholder
/// cover. `seed` varies the arrangement between neighbours.
pub fn mesh_of(colors: [u32; 4], seed: u8) -> El {
    // A 24-bit colour is exact in an f32; the seed rides in the first one's spare range.
    let slot = effect(MESH + (u32::from(seed) << 8)).effect_data(colors.map(|color| (color & 0xff_ffff) as f32));
    let [a, b, c, d] = colors;
    slot.effect_fallback(Color::srgb(between(between(a, b, 0.5), between(c, d, 0.5), 0.5)))
}

/// Light round the slot's outline, reaching `radius` points past it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glow {
    /// An even halo in one colour.
    Soft,
    /// A bright tube on the outline with bloom either side.
    Neon,
    /// A spectrum that travels round the rim.
    Aura,
}

pub fn glow(style: Glow, color: u32, intensity: f32, radius: f32) -> El {
    effect(GLOW).effect_data([style as u32 as f32, (color & 0xff_ffff) as f32, intensity, radius]).effect_bleed(radius * 4.5)
}

/// The playing cover's own colours travelling round the slot's rim, with bloom:
/// this is the thing that is playing.
pub fn aura(intensity: f32, radius: f32) -> El {
    effect(GLOW).effect_data([Glow::Aura as u32 as f32, -1.0, intensity, radius]).effect_bleed(radius * 4.5)
}

/// The playing disc while it turns over for another song (`playing::turn`), over that. At other times nothing.
pub(crate) fn flip() -> El {
    effect(FLIP).effect_bleed(24.0)
}

/// Rings that leave the slot's outline and fade, one every `period` seconds,
/// travelling `reach` points: something is waiting or listening.
pub fn radar(color: u32, reach: f32, period: f32) -> El {
    effect(PULSE).effect_data([0.0, (color & 0xff_ffff) as f32, period, reach]).effect_bleed(reach + 8.0)
}

/// The six bars beside what plays, as tall as the visualizer's `Meter` has them.
pub(crate) fn bars(color: u32) -> El {
    effect(BARS).effect_data([(color & 0xff_ffff) as f32, 0.0, 0.0, 0.0])
}

/// The window-wide slot a ripple is drawn in. The root view adds it while one is
/// under way (`State::ripple`) and no view needs to. It is there at once: what fades in is
/// drawn apart from the window until it has, with nothing behind it, and the wave that
/// should bend what it crosses was a wide black ring.
pub(crate) fn ripple_slot() -> El {
    effect(RIPPLE).effect_backdrop(true).transition(Transition::none())
}

/// The window-wide slot for the drops of saved songs (`library::shed`), which the root view adds while there are any.
pub(crate) fn shed() -> El {
    effect(SHED).transition(Transition::none())
}

/// `material` stretched under a box of any size, whose first child it must be
/// (children paint in order): `col().size(..).radius(r).child(fx::under(fx::sheet(on, 0.6), r)).child(..)`.
pub fn under(material: El, radius: f32) -> El {
    material.absolute(0.0, 0.0).w_full().h_full().radius(radius)
}

/// A box `width` by `height` with corners of `radius`, and `material` filling
/// it: the usual way to give a control or a panel its face. Children added to
/// the box are drawn over the material; handlers and keys go on the box.
pub fn plate(material: El, width: f32, height: f32, radius: f32) -> El {
    el().size(width, height).radius(radius).child(material.absolute(0.0, 0.0).size(width, height).radius(radius))
}

/// How long a ripple takes to cross and fade, in seconds.
pub(crate) const RIPPLE_LIFE: f64 = 1.1;

/// Tint's blues, for when no cover is there to take colours from.
const OWN_PALETTE: [u32; 4] = [0x0b1626, 0x1d4f8f, 0x56aaff, 0x101a2c];

fn hex(color: f32) -> u32 {
    color.max(0.0) as u32 & 0xff_ffff
}

pub(crate) fn channels(color: u32) -> [f32; 3] {
    [16, 8, 0].map(|shift| ((color >> shift) & 0xff) as f32)
}

/// How bright a colour of three channels from 0 to 255 looks, 0 to 1.
pub(crate) fn luma([r, g, b]: [f32; 3]) -> f32 {
    (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0
}

/// The colour with its strongest channel raised to full.
pub(crate) fn vivid(color: u32) -> u32 {
    let channels = channels(color);
    let most = channels.iter().fold(1.0f32, |most, channel| most.max(*channel));
    packed(channels.map(|channel| channel * 255.0 / most))
}

pub(crate) fn packed(channels: [f32; 3]) -> u32 {
    channels.iter().fold(0, |color, channel| (color << 8) | channel.round().clamp(0.0, 255.0) as u32)
}

/// What a slot needs from outside itself, read once a frame.
struct Scene {
    /// The clock the flowing materials are drawn at, and the waiting ones' own.
    phase: f32,
    waiting: f32,
    /// The colours the backdrop shows now, on their way to the cover's.
    palette: [u32; 4],
}

impl Scene {
    /// What goes round the playing cover: its colours at full strength. A dull cover still gets a lit rim.
    fn rim(&self) -> [Rgb; 3] {
        let [_, a, b, c] = self.palette;
        [a, b, c].map(|color| rgb(vivid(color)))
    }
}

/// The dark the glass is veiled with: the window's own, a little blue.
const VEIL: u32 = 0x10131a;

/// What the window's own gradient is dimmed with.
pub(crate) const SHADE: u32 = 0x05070b;

/// How much of itself `rune-fx`'s lens draws of `EDGED` glass: its shader draws none, no lit
/// edge either, where what it is given to look through lets light through, and all of itself,
/// hiding what is there, where that is opaque. In between it does both by a share
/// (`smoothstep(0.95, 1, alpha)`), and `GLIMPSE` is an alpha in between.
const GLIMPSE: f64 = 246.0 / 255.0;
const GLIMPSED: f32 = 0.2085;

/// `share` of the way from one colour to another.
fn between(from: u32, to: u32, share: f32) -> u32 {
    let (from, to) = (channels(from), channels(to));
    packed([0, 1, 2].map(|channel| from[channel] + (to[channel] - from[channel]) * share))
}

/// How bright the window's own mesh may be, 0 to 1. White words lie on it, down to three
/// fifths of their strength, and those keep 4.5 to 1 over this.
pub(crate) const BRIGHTEST: f32 = 0.30;

/// A colour of the cover as the window's background wears it: `shade` of the way to dark,
/// and as much further as a pale cover's needs.
fn grounded(color: u32, shade: f32) -> u32 {
    let (own, dark) = (luma(channels(color)), luma(channels(SHADE)));
    let needed = (own - BRIGHTEST) / (own - dark).max(0.01);
    between(color, SHADE, shade.max(needed))
}

/// The metal a slot asks for with `d`, on a face whose shorter side is `least` points.
fn metal_of(d: [f32; 4], least: f32) -> LiquidMetalParams {
    let metal = match d[0] as u32 {
        0 => LiquidMetalParams::chrome(),
        _ => LiquidMetalParams::gunmetal(),
    };
    // Small faces want small ripples, or a knob shows one flat reflection.
    LiquidMetalParams { scale: 64.0, bevel: (least * 0.2).min(6.0), flow: metal.flow * d[2], ..metal }
}

fn layer(kind: u32, variant: u32, d: [f32; 4], shape: Shape, least: f32, second: Option<Shape>, scene: &Scene) -> Option<FxLayer> {
    let fx = match kind {
        METAL => {
            let mut metal = metal_of(d, least);
            if d[3] > 0.5 {
                metal = metal.anchor(FillAnchor::Element);
            }
            if d[1] > 0.0 { Fx::fill(metal.border(d[1])) } else { Fx::fill(metal) }
        }
        // It darkens what it is given to look through, blurred or not, and bends none of it: small
        // controls do, and have glass of their own (`PILL`). Its rim is lit by what it is short of dull
        // (1). Where it finds nothing behind itself (a page that fades is drawn apart from the window)
        // it must stay see-through, which is what `preserve_backdrop_alpha` is: by default it closes
        // over the hole in black.
        GLASS => {
            let [_, veil, dull, _] = d;
            let rim = (1.0 - dull) * if least > 120.0 { 0.8 } else { 1.1 };
            // The part of `EDGED` glass that is drawn whole darkens too, and lights less.
            let (veil, rim) =
                if variant == EDGED { (((veil - GLIMPSED) / (1.0 - GLIMPSED)).max(0.0), rim / GLIMPSED) } else { (veil, rim) };
            Fx::lens(LensParams {
                second,
                veil,
                tint: rgb(VEIL),
                // A bevel wider than a third of a small pill leaves it no flat face.
                bevel: (least * 0.3).min(12.0),
                rim,
                depth: 0.0,
                dispersion: 0.0,
                magnification: 1.0,
                union_k: clear::MERGE,
                shadow: 0.25,
                preserve_backdrop_alpha: true,
                ..LensParams::default()
            })
        }
        FLUTED => Fx::fill(FlutedGlassParams { rib: d[0], frost: d[1], refraction: d[0] * 0.6, dispersion: 0.05, highlight: 0.14, ..FlutedGlassParams::reeded() }),
        MESH => return Some(gradient(flow_of(variant, d, scene), shape)),
        GLOW => {
            let style = match d[0] as u32 {
                1 => GlowStyle::Neon,
                2 => GlowStyle::Aura,
                _ => GlowStyle::Soft,
            };
            let glow = GlowParams { style, intensity: d[2], radius: d[3].max(1.0), aura_speed: halo::ROUNDS, ..GlowParams::default() };
            if d[1] < 0.0 {
                let [color, core, third] = scene.rim();
                Fx::glow(GlowParams { color, core, third, ..glow })
            } else {
                Fx::glow(GlowParams { color: rgb(hex(d[1])), ..glow })
            }
        }
        PULSE => {
            let pulse = PulseParams {
                style: PulseStyle::Radar,
                color: rgb(hex(d[1])),
                period: if d[2] > 0.0 { d[2] } else { 2.4 },
                reach: d[3],
                // Two faint rings at a time: at the effect's own strength three read as a neon sign.
                count: 2,
                width: 1.1,
                intensity: 0.42,
                ..PulseParams::default()
            };
            return Some(Fx::pulse(pulse).on(shape).at(scene.waiting));
        }
        _ => return None,
    };
    Some(fx.on(shape).at(scene.phase))
}

/// The gradient a slot asks for with `d`: in its own colours, or in those of the window.
fn flow_of(variant: u32, d: [f32; 4], scene: &Scene) -> Flow {
    let colors = match d {
        [own, ..] if own >= 0.0 => d.map(hex),
        [_, shade, ..] if shade > 0.0 => scene.palette.map(|color| grounded(color, shade)),
        _ => scene.palette,
    };
    Flow { colors, seed: variant, phase: scene.phase }
}

/// The same as `rune-fx` draws it, filling `shape`.
pub(crate) fn gradient(Flow { colors, seed, phase }: Flow, shape: Shape) -> FxLayer {
    let mesh = MeshGradientParams { colors: Stops::hex(&colors), speed: 0.12, drift: 0.16, ..MeshGradientParams::dusk() };
    Fx::fill(mesh).on(shape).at(phase).seed(seed + 1)
}
