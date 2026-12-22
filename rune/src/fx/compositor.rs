//! What draws the materials of `fx`: the window's compositor.
//!
//! Every frame each effect slot in the window gets what draws it (`Plan`): one of `rune-fx`'s
//! layers, or something the app draws by itself because that is cheaper (a pane, a coin of metal,
//! the light behind a heading, the cover's copy on a page, a live background). Then the pictures
//! these look through are made, and the window is drawn with each in its place. No view is built
//! for any of it: a slot that Rune moves on a spring or a `Tween` carries its material along.

use super::{
    BACKDROP, BAND, CLEAR, CRYSTAL, DEPTH, EDGED, FROSTED, GLASS, GLIMPSE, GLOSS, LENS, MESH, METAL, MISTED, OWN_PALETTE, PULSE,
    RIPPLE, RIPPLE_LIFE, SHEER, Scene, VEIL, both, channels, hex, layer, metal_of, packed,
};
use crate::app::{State, Tint};
use crate::backdrop::band::{self, Band, Bands};
use crate::backdrop::clear::{self, Clear};
use crate::backdrop::coin::{Coin, Coins};
use crate::backdrop::crystal::{Crystal, Crystals};
use crate::backdrop::frost::{self, Frost};
use crate::backdrop::gloss::{Gloss, Glosses};
use crate::backdrop::gpu::{self, Blit, Canvas, Place, Rough};
use crate::backdrop::lens::{Lens, Lenses};
use crate::backdrop::pane::{self, Pane, Panes};
use crate::backdrop::{self, Backdrop, SpectrumFrame, Stage};
use crate::library::gleam;
use crate::navigation::Surface;
use crate::pace::Pace;
use crate::settings::CoverShape;
use crate::transport::Playback;
use rune::compose::{CacheTrim, Compositor, CpuFrame, Frame};
use rune::render::{EffectPhase, EffectSite, Instance, KIND_EFFECT};
use rune_fx::{DistortParams, Fx, FxFrame, FxLayer, FxOptions, FxRenderer, FxSlot, Shape};
use std::thread::{self, JoinHandle};

/// The compositor: every effect slot in the frame gets its material.
/// `app::window` attaches it; nothing else needs to know it exists.
#[derive(Default)]
pub struct Gfx {
    cache: Option<Cache>,
    /// Seconds the materials have flowed for. It stands still while they do.
    phase: f64,
    /// Seconds the window has been seen for with motion on: what `radar` is drawn at.
    waiting: f64,
    /// The backdrop's colours as shown, easing toward the playing cover's.
    palette: Option<[[f32; 3]; 4]>,
    /// A frame is wanted after this one: something still moves.
    flowing: bool,
    /// It is wanted as soon as the display takes one. Otherwise `pace` says when.
    hurried: bool,
    pace: Pace,
    /// Whether it draws with slow graphics, once it has looked.
    slow: Option<bool>,
    /// The processor has painted the window's first picture.
    opened: bool,
    warming: Option<Warming>,
    dawn: Option<Dawn>,
    /// The live backgrounds, and how much the window darkens its own.
    stage: Stage,
    dusk: backdrop::Dusk,
}

/// Whether these graphics are slow: the ones in the processor of a laptop with Windows, which
/// take ten times as long over a picture as a Mac's.
pub fn is_slow(adapter: Option<&rune_gpu::Adapter>) -> bool {
    use rune_gpu::DeviceType::{Cpu, IntegratedGpu};
    cfg!(windows) && adapter.is_some_and(|adapter| matches!(adapter.get_info().device_type, IntegratedGpu | Cpu))
}

impl Gfx {
    /// Something in the last picture moves, whether the next is wanted at once or when `Pace` asks for it.
    pub fn moves(&self) -> bool {
        self.flowing
    }

    /// Draws as it would with slow graphics, or not, whatever these are.
    pub fn set_slow(&mut self, slow: bool) {
        self.slow = Some(slow);
    }

    /// The pixels the live background behind the window is drawn with.
    pub fn backdrop_size(&self) -> Option<[u32; 2]> {
        self.stage.behind_size()
    }

    /// The live backgrounds something is kept on the GPU for now, besides their shaders.
    pub fn backdrops_kept(&self) -> Vec<backdrop::Backdrop> {
        self.stage.kept()
    }

    /// Whether the last picture had the materials in it, and not flat plates in their place.
    pub fn has_glass(&self) -> bool {
        self.cache.is_some()
    }

    /// Sees to it that there is what the materials are drawn with. False while it is made: a window
    /// that is there already doesn't stand still for the second Direct3D may take over it.
    fn make_ready(&mut self, f: &mut Frame<'_, Tint>, fit: gpu::Fit, layers: &Layers, behind: Option<Backdrop>) -> bool {
        if self.cache.as_ref().is_some_and(|cache| cache.fit == fit) {
            return true;
        }
        self.cache = None;
        let card = gpu::Card { device: f.device.clone(), queue: f.queue.clone(), cache: f.pipeline_cache(), fit };
        if self.opened {
            let warming = self.warming.take().filter(|warming| warming.fit == fit);
            match warming.or_else(|| Warming::start(card.clone(), layers.clone(), behind.and_then(Backdrop::live))) {
                Some(warming) if !warming.is_through() => {
                    self.warming = Some(warming);
                    return false;
                }
                warming => {
                    if let Some((cache, behind)) = warming.and_then(Warming::take) {
                        self.dawn = Some(Dawn::new(f, &cache.whole));
                        self.cache = Some(cache);
                        behind.into_iter().for_each(|behind| self.stage.take(behind));
                    }
                }
            }
        }
        if self.cache.is_none() {
            self.cache = Some(Cache::new(&card, f.encoder, layers));
        }
        f.note_pipeline_compiled();
        true
    }

    /// Goes on by a frame with everything that isn't a slot's, and says what the slots are drawn for.
    fn follow(&mut self, f: &Frame<'_, Tint>, slow: bool) -> (Moment, backdrop::Feed) {
        // The clock `poll` is told and a press is noted by. `rt.t` is another: what moves goes by it,
        // and it goes on by a quarter of a second at most while a window rests.
        let (now, step) = (f.rt.clock, f.dt.clamp(0.0, 0.1));
        let state: &State = &f.rt.state;
        let (visible, still) = (state.visible, state.still.get());
        let watched = state.watched();
        let alive = watched && state.player.transport.playback == Playback::Playing;
        if alive {
            self.phase += step;
        }
        if watched {
            self.waiting += step;
        }
        self.pace.clone_from(&state.pace);
        self.pace.draws(state.is_show(), slow);
        // What the analyzer said since the last frame moves the visualizer and the live backgrounds.
        let heard = state.hearing.take();
        let sounding = state.meter.step(&heard, step as f32, alive, still) && visible;
        let settings = &state.settings;
        let swaying = alive && state.nav.surface() == Surface::NowPlaying && settings.cover == CoverShape::Card && settings.cover_motion;
        if swaying {
            state.sway.step(step);
        }
        // A wave crosses the whole window in a second, on whichever page it was sent.
        let ripple = state.ripple.clone();
        self.hurried = state.hurries() || ripple.is_some() || self.cache.as_ref().is_some_and(|cache| cache.bands.stirred());
        // At this page's own pace they wait for the picture that `Pace` asks for: shown now, they
        // would ask for one at the next refresh. What has come to rest is shown at rest.
        if self.hurried || !(sounding || swaying) {
            state.show_moved();
        }
        // The backdrop takes a second or so to change colours between songs.
        let wanted = state.colours();
        let neutral = wanted.is_some_and(|palette| palette.neutral);
        let wanted = wanted.map_or(OWN_PALETTE, |palette| palette.colors).map(channels);
        let shown = self.palette.get_or_insert(wanted);
        let ease = if still { 1.0 } else { (step * 3.0).min(1.0) as f32 };
        let mut settling = false;
        for (shown, wanted) in shown.iter_mut().flatten().zip(wanted.iter().flatten()) {
            settling |= (*wanted - *shown).abs() > 0.5;
            *shown += (*wanted - *shown) * ease;
        }
        let feed = backdrop::Feed {
            dt: step as f32,
            refresh: self.pace.refresh(),
            alive,
            still,
            wanted: wanted.map(|color| color.map(|channel| channel / 255.0)),
            neutral,
            background: settings.background.clone(),
            colors: shown.map(|color| color.map(|channel| channel / 255.0)),
            cover: None,
            song: state.player.generation,
            scale: 1.0,
            window: [f.size.0 as f32, f.size.1 as f32],
            covered: false,
            clear: false,
            dusk: [0.0; 4],
            slow,
        };
        let moment = Moment {
            now,
            step,
            visible,
            still,
            watched,
            alive,
            heard,
            stirring: sounding || swaying || (settling && visible),
            rib: state.scale().px(band::RIB),
            lamp: f.rt.presented(gleam::LAMP).map(|([x, y, ..], lit)| band::Lamp { at: [x, y], lit, put: state.browse.gleam.was_put() }),
            chosen: settings.background.now.kind,
            scene: Scene { phase: self.phase as f32, waiting: self.waiting as f32, palette: shown.map(packed) },
            ripple: ripple.and_then(|(key, began)| {
                let age = now - began;
                let ([x, y, w, h], _) = f.rt.presented(&key)?;
                (0.0..RIPPLE_LIFE).contains(&age).then_some(([x + w / 2.0, y + h / 2.0], age as f32))
            }),
        };
        (moment, feed)
    }
}

impl Compositor<Tint> for Gfx {
    fn animating(&self) -> bool {
        self.flowing && (self.hurried || self.pace.wants_more())
    }

    fn release_gpu(&mut self) {
        (self.cache, self.warming, self.dawn) = (None, None, None);
        self.slow = None;
        self.stage.release();
    }

    /// On Windows the processor paints what a window opens with, while the graphics chip is made
    /// ready for the rest. A first picture with a slot in it waits for the chip, though, for as
    /// long as that takes, unless the slots can be painted without: this says they can. For that
    /// one picture. From then on Rune paints the slots' plates by itself, and has the chip hurry.
    fn supports_cpu(&self) -> bool {
        !self.opened
    }

    /// The flat plates in place of the materials.
    fn render_cpu(&mut self, f: &mut CpuFrame<'_, Tint>) {
        self.opened = true;
        self.stage.open();
        // What else only the chip can draw, Rune finds in the answer, and waits for it as it did.
        let _ = f.draw_ui_with(&mut |slot| {
            slot.paint_fallback();
        });
    }

    /// Nobody can see the window. What is as large as it goes: 3 to 25 MB of the live background's.
    fn trim_caches(&mut self, trim: CacheTrim) -> bool {
        if !matches!(trim, CacheTrim::Rest { all: true } | CacheTrim::MemoryWarning { all: true }) {
            return false;
        }
        self.stage.rest();
        if let Some(cache) = &mut self.cache {
            cache.rest();
        }
        for clock in [&mut self.phase, &mut self.waiting] {
            if *clock > backdrop::HOUR {
                *clock = 0.0;
            }
        }
        true
    }

    fn render(&mut self, f: &mut Frame<'_, Tint>) {
        let slow = *self.slow.get_or_insert_with(|| is_slow(f.adapter()));
        let (moment, mut feed) = self.follow(f, slow);
        let (step, still) = (feed.dt, moment.still);
        let found = painted(f);
        let wanted = found.iter().find(|slot| slot.kind == BACKDROP && slot.fills(feed.window)).map(|slot| slot.data[1]);
        let (dusk, darkening) = self.dusk.follow(wanted, still, step);
        let blob = |id: u32| Some(f.rt.presented(&format!("blob-{id}"))?.0);
        let mut plan = Plan::of(found, &moment, dusk, [f.size.0, f.size.1], &blob);
        let [r, g, b] = veil();
        feed.dusk = [r, g, b, dusk];
        feed.scale = plan.scale;
        // A page that leaves for Now Playing fades, and its background is seen whole again at once.
        feed.covered = !f.rt.state.is_show() && plan.is_clouded();
        feed.clear = plan.crystals.iter().any(|glass| glass.looks);
        feed.cover = if plan.behind.is_empty() { None } else { cover(f, plan.scale) };

        let fit = gpu::Fit { device: f.device_key(), formats: [f.format, f.ui.layer_format()], linear: !f.srgb_blend() };
        let live = match plan.ground {
            Some(Ground::Live(kind)) => Some(kind),
            _ => None,
        };
        if !self.make_ready(f, fit, &plan.layers, live) {
            (self.flowing, self.hurried) = (true, true);
            return draw_flat(f, f.target);
        }
        self.dawn = self.dawn.take().filter(|dawn| dawn.left > 0.0 && dawn.size == plan.layers.window && !still);
        self.hurried |= self.dawn.is_some();
        let mut moving = plan.moving || darkening || self.dawn.is_some();
        moving |= self.stage.prepare(f, &plan.behind, &feed, &moment.heard);
        let cache = self.cache.as_mut().expect("made above");
        // What a hand stirs up is drawn as often as the display refreshes, like all that it moves.
        let lamp = moment.lamp.map(|lamp| band::Lamp { at: lamp.at.map(|side| side * plan.scale), ..lamp });
        let stirred = cache.bands.stir(&plan.bands, lamp, step, still) && moment.visible;
        self.hurried |= stirred;
        moving |= stirred;
        moving |= cache.prepare(f, &mut plan, &self.stage, &moment, feed.dusk);
        moving |= cache.draw(f, &plan, &self.stage, feed.dusk, step, still) && moment.visible;
        self.flowing = moving || moment.stirring;
        self.pace.drawn(moment.now, self.flowing && !self.hurried);
        if let Some(dawn) = &mut self.dawn {
            dawn.lay(f, &mut cache.whole, step);
        }
        let compiled = cache.fx.compiled_pipeline_count();
        if compiled != cache.compiled {
            cache.compiled = compiled;
            f.note_pipeline_compiled();
        }
    }
}

/// What a frame is drawn for, besides the slots in it.
struct Moment {
    /// On the app's clock, and the seconds since the last frame.
    now: f64,
    step: f64,
    visible: bool,
    still: bool,
    /// Somebody sees the window, with motion allowed. And a song plays as well.
    watched: bool,
    alive: bool,
    /// What the analyzer said since the last frame.
    heard: Vec<SpectrumFrame>,
    /// Something moves that no slot shows: the visualizer, the card, the window's colours.
    stirring: bool,
    /// How wide a rib of the light behind a heading is, in points, and the lamp the pointer carries
    /// behind it, in points as well.
    rib: f32,
    lamp: Option<band::Lamp>,
    /// The background the listener chose.
    chosen: Backdrop,
    scene: Scene,
    /// The wave on its way across the window: where it began, and how long ago.
    ripple: Option<([f32; 2], f32)>,
}

/// An effect slot as painted this frame.
struct Slot {
    /// Its place among all that the window paints.
    index: u32,
    /// What it is marked with: `METAL` and the rest, and which of those.
    kind: u32,
    variant: u32,
    data: [f32; 4],
    shape: Shape,
    place: FxSlot,
    /// The shorter side, in points.
    least: f32,
    /// The rectangle, what it is cut to and its corner radius in pixels, and the pixels in a point.
    rect: [f32; 4],
    clip: [f32; 4],
    radius: f32,
    scale: f32,
    /// The corner radius of what it is cut to, where that is no more than round.
    cut: Option<f32>,
}

impl Slot {
    fn fills(&self, window: [f32; 2]) -> bool {
        self.rect[2] >= window[0] - 1.0 && self.rect[3] >= window[1] - 1.0
    }
}

fn painted(f: &mut Frame<'_, Tint>) -> Vec<Slot> {
    let paint = f.rt.paint_buffers_mut();
    let slot = |(index, instance): (usize, &Instance)| {
        let scale = instance.params[3];
        let mark = paint.marks.get(index).copied().unwrap_or(0);
        let [x, y, w, h] = instance.rect.map(|value| value / scale);
        let radius = instance.radii.iter().fold(0.0f32, |most, value| most.max(value.abs())) / scale;
        Slot {
            index: index as u32,
            kind: mark & 0xff,
            variant: mark >> 8,
            data: instance.uv,
            shape: Shape::rounded(x, y, w, h, radius),
            place: FxSlot::default().scale(scale).clip(instance.clip, instance.fade),
            least: w.min(h),
            rect: instance.rect,
            clip: instance.clip,
            radius: radius * scale,
            scale,
            cut: pane::cut(instance.fade),
        }
    };
    paint.instances.iter().enumerate().filter(|(_, instance)| instance.params[1] == KIND_EFFECT).map(slot).collect()
}

/// The playing cover, wherever this page draws it: Now Playing's, or the bar's elsewhere.
fn cover(f: &Frame<'_, Tint>, scale: f32) -> Option<backdrop::Cover> {
    if f.size.0.min(f.size.1) == 0 {
        return None;
    }
    let (width, height) = (f.size.0 as f32 / scale, f.size.1 as f32 / scale);
    let places = [("disc", true), ("card", false), ("open-player", false)];
    let ([x, y, w, h], round) = places.into_iter().find_map(|(key, round)| Some((f.rt.presented(key)?.0, round)))?;
    let at = [(x + w / 2.0) / width, (y + h / 2.0) / height];
    // The bar's is a stamp, and nothing gathers round it.
    Some(backdrop::Cover { at, radius: if round { w / 2.0 / height } else { 0.0 }, large: w > 100.0 })
}

/// The glass's own dark, 0 to 1 a channel.
fn veil() -> [f32; 3] {
    channels(VEIL).map(|channel| channel / 255.0)
}

/// What is drawn at a slot.
#[derive(Clone, Copy)]
enum Piece {
    /// One of `rune-fx`'s layers, by its number.
    Layer(usize),
    /// One of the plain panes, by its own.
    Pane(usize),
    /// The playing cover's copy on one of the pages it lies on.
    Depth(usize),
    /// The light behind a page's heading.
    Band(usize),
    /// A small face of metal.
    Coin(usize),
    /// The loupe on a word.
    Lens(usize),
    /// The bar of clear glass on a page of words.
    Crystal(usize),
    /// The pointer's lamp on a page's cover.
    Gloss(usize),
}

/// What the window has behind everything, as the compositor draws it.
#[derive(Clone, Copy)]
enum Ground {
    Live(Backdrop),
    /// The gradient: the number of its layer.
    Mesh(usize),
}

impl Ground {
    /// Its picture, which one of it that is, and how large.
    fn pictured<'a>(self, stage: &'a Stage, frost: &'a Frost) -> Option<(&'a rune_gpu::TextureView, u64, [u32; 2])> {
        match self {
            Ground::Live(kind) => stage.picture(kind),
            Ground::Mesh(_) => frost.gradient(),
        }
    }
}

/// How much of a window its frosted panes cover on a page that has them.
const COVERED: f32 = 0.75;

/// The layers of `rune-fx` a frame has in it, and where in a window of so many pixels.
#[derive(Clone, Default)]
struct Layers {
    window: [u32; 2],
    made: Vec<FxLayer>,
    slots: Vec<FxSlot>,
}

impl Layers {
    fn frame(&self) -> FxFrame<'_> {
        FxFrame { viewport: self.window, scale: 1.0, layers: &self.made, backdrop: None, sources: &[] }
    }
}

/// What draws each slot of a frame, and all that is told of them.
#[derive(Default)]
struct Plan {
    /// By the slots' places in the window, which are in the order they are painted.
    at: Vec<(u32, Piece)>,
    /// The plain panes, and what each looks through.
    panes: Vec<Pane>,
    through: Vec<u32>,
    pages: Vec<frost::Page>,
    bands: Vec<Band>,
    coins: Vec<Coin>,
    lenses: Vec<Lens>,
    crystals: Vec<Crystal>,
    glosses: Vec<Gloss>,
    layers: Layers,
    /// For each layer that is glass, what it looks through and where it is.
    glass: Vec<Option<(u32, [f32; 4])>>,
    clears: Vec<clear::Glass>,
    /// The live backgrounds' slots: the window's own, and the small ones Visuals shows.
    behind: Vec<backdrop::Slot>,
    /// What fills the window behind everything, and what that takes the place of, for as long
    /// as some of it is still seen.
    ground: Option<Ground>,
    leaving: Option<Ground>,
    /// The slot that fills the window with the first, and the pixels in a point there.
    widest: Option<u32>,
    scale: f32,
    /// Something in it moves by itself.
    moving: bool,
}

impl Plan {
    /// `blob` finds the shape a glass merges with, where Rune presents it now.
    fn of(found: Vec<Slot>, moment: &Moment, dusk: f32, window: [u32; 2], blob: &dyn Fn(u32) -> Option<[f32; 4]>) -> Plan {
        let mut plan = Plan { scale: 1.0, layers: Layers { window, ..Layers::default() }, ..Plan::default() };
        for mut slot in found {
            // Frosted glass is as dark as the window has what is behind it; clear glass is given
            // a picture that is.
            if slot.kind == GLASS && matches!(slot.variant, MISTED | SHEER) {
                slot.data[1] = both(dusk, slot.data[1]);
            }
            plan.add(slot, moment, blob);
        }
        plan
    }

    fn add(&mut self, slot: Slot, moment: &Moment, blob: &dyn Fn(u32) -> Option<[f32; 4]>) {
        let Slot { index, kind, variant, data, rect, clip, radius, scale, .. } = slot;
        match kind {
            BACKDROP => {
                let kind = Backdrop::of(data[0]);
                if slot.fills(self.window()) {
                    self.stand(Ground::Live(kind), kind == moment.chosen, scale, index);
                }
                self.behind.push(backdrop::Slot { index, kind, rect, radius });
            }
            DEPTH => {
                self.at.push((index, Piece::Depth(self.pages.len())));
                self.pages.push((rect, radius));
            }
            BAND => {
                let of = if variant == 0 { band::Of::Cover([data[0], data[1]]) } else { band::Of::Mesh(data.map(hex), variant - 1) };
                self.at.push((index, Piece::Band(self.bands.len())));
                // Rune cuts it to the page, whose corners are as round as each other.
                self.bands.push(Band { rect, clip, cut: slot.cut.unwrap_or(0.0), rib: moment.rib * scale, of });
            }
            GLOSS => {
                self.at.push((index, Piece::Gloss(self.glosses.len())));
                self.glosses.push(Gloss { rect, radius, of: (variant == 0).then_some([data[0], data[1]]) });
            }
            GLASS if variant == LENS => {
                self.at.push((index, Piece::Lens(self.lenses.len())));
                self.lenses.push(Lens { rect, radius });
            }
            GLASS if variant == CRYSTAL => {
                let looks = data[0] > 0.5;
                self.at.push((index, Piece::Crystal(self.crystals.len())));
                self.crystals.push(Crystal { rect, radius, clip, cut: slot.cut.unwrap_or(0.0), looks });
                if looks {
                    self.clears.push(clear::Glass { rect, radius, second: None });
                }
            }
            // Metal as its slot wears it, wherever that is.
            METAL if let Some(cut) = slot.cut && data[1] <= 0.0 && data[3] > 0.5 => {
                self.at.push((index, Piece::Coin(self.coins.len())));
                self.coins.push(Coin { rect, radius, clip, cut, scale, metal: metal_of(data, slot.least) });
                self.moving |= moment.alive;
            }
            // Glass without a lit edge or a blob, over something blurred.
            GLASS if let Some(cut) = slot.cut && data[2] >= 1.0 && data[0] < 1.0 && matches!(variant, MISTED | FROSTED | SHEER) => {
                self.at.push((index, Piece::Pane(self.panes.len())));
                self.panes.push(Pane { rect, radius, clip, cut, color: veil(), veil: data[1], film: false });
                self.through.push(variant);
            }
            _ => self.add_layer(slot, moment, blob),
        }
    }

    /// Everything else is `rune-fx`'s to draw.
    fn add_layer(&mut self, slot: Slot, moment: &Moment, blob: &dyn Fn(u32) -> Option<[f32; 4]>) {
        let Slot { index, kind, variant, data, rect, .. } = slot;
        let made = if kind == RIPPLE {
            moment.ripple.map(|(from, age)| {
                let wave = DistortParams::Shockwave {
                    at: from,
                    reach: 900.0,
                    width: 70.0,
                    amount: 7.0,
                    chroma: 0.5,
                    t0: 0.0,
                    duration: RIPPLE_LIFE as f32,
                };
                Fx::distort(wave).on(slot.shape).at(age)
            })
        } else {
            let second = if kind == GLASS && data[0] >= 1.0 { blob(data[0] as u32) } else { None };
            if kind == GLASS && variant == CLEAR {
                let second = second.map(|at| at.map(|value| value * slot.scale));
                self.clears.push(clear::Glass { rect, radius: slot.radius, second });
            }
            let second = second.map(|[x, y, w, h]| Shape::rounded(x, y, w, h, w.min(h) / 2.0));
            layer(kind, variant, data, slot.shape, slot.least, second, &moment.scene)
        };
        let Some(made) = made else { return };
        // Metal, mesh and light flow; glass only shows what moves behind it.
        self.moving |= kind == RIPPLE || (kind == PULSE && moment.watched) || (moment.alive && made.is_animating());
        let number = self.layers.made.len();
        if kind == MESH && data[0] < 0.0 && slot.fills(self.window()) {
            self.stand(Ground::Mesh(number), moment.chosen == Backdrop::Gradient, slot.scale, index);
        }
        // The pictures of the window's background, and the blurred ones, are in display
        // values. What Rune hands over is in whatever the frame blends in.
        let pictured = kind == GLASS && matches!(variant, CLEAR | MISTED | FROSTED | EDGED | SHEER);
        self.glass.push((kind == GLASS).then_some((variant, rect)));
        self.at.push((index, Piece::Layer(number)));
        self.layers.made.push(made);
        self.layers.slots.push(if pictured { slot.place.backdrop_srgb(true) } else { slot.place });
    }

    /// Notes what fills the window. Two backgrounds do while one gives way to the next, the one
    /// that leaves painted over the other. The glass goes with the one that was chosen from the
    /// start: it went with the last, and turned a third of a second after everything beside it.
    fn stand(&mut self, ground: Ground, chosen: bool, scale: f32, index: u32) {
        if self.ground.is_some() && !chosen {
            self.leaving = Some(ground);
            return;
        }
        self.leaving = self.ground.replace(ground).or(self.leaving);
        (self.scale, self.widest) = (scale, Some(index));
    }

    /// The layer of the window's gradient, whether it is there to stay or leaves.
    fn mesh(&self) -> Option<usize> {
        [self.ground, self.leaving].into_iter().flatten().find_map(|ground| if let Ground::Mesh(layer) = ground { Some(layer) } else { None })
    }

    fn window(&self) -> [f32; 2] {
        self.layers.window.map(|side| side as f32)
    }

    fn is_clouded(&self) -> bool {
        let clouds = self.panes.iter().zip(&self.through).filter(|(_, looks)| matches!(**looks, MISTED | SHEER));
        let [width, height] = self.window();
        clouds.map(|(pane, _)| pane.area()).sum::<f32>() > COVERED * width * height
    }

    /// Whether any glass in it looks through one of these.
    fn looks_through(&self, these: &[u32]) -> bool {
        self.through.iter().chain(self.glass.iter().flatten().map(|(looks, _)| looks)).any(|looks| these.contains(looks))
    }

    /// What is drawn at the slot of that index.
    fn piece(&self, index: u32) -> Option<Piece> {
        let found = self.at.binary_search_by_key(&index, |(index, _)| *index).ok()?;
        Some(self.at[found].1)
    }

    /// Where something that shows what is drawn under it is, if `piece` is that.
    fn frosted(&self, piece: Piece) -> Option<[f32; 4]> {
        match piece {
            Piece::Layer(layer) => self.glass[layer].filter(|(looks, _)| *looks == FROSTED).map(|(_, rect)| rect),
            Piece::Pane(number) => (self.through[number] == FROSTED && !self.panes[number].film).then(|| self.panes[number].rect),
            Piece::Depth(_) | Piece::Band(_) | Piece::Coin(_) | Piece::Lens(_) | Piece::Crystal(_) | Piece::Gloss(_) => None,
        }
    }

    /// What a pane at `site` hides of the window's background. One that shows what is drawn under
    /// it needs it laid there.
    fn hidden(&self, site: &EffectSite<'_>) -> Option<[u32; 4]> {
        let Some(Piece::Pane(number)) = self.piece(site.index) else { return None };
        let over = !site.in_layer && site.opacity >= 1.0 && self.widest.is_some_and(|widest| widest < site.index);
        if over && self.through[number] != FROSTED { self.panes[number].hides() } else { None }
    }
}

/// What the materials are drawn with.
struct Cache {
    fit: gpu::Fit,
    /// What it is all made on, for what is let go of between two frames.
    on: (rune_gpu::Device, rune_gpu::Queue),
    fx: FxRenderer,
    frost: Frost,
    clear: Clear,
    panes: Panes,
    bands: Bands,
    coins: Coins,
    lenses: Lenses,
    crystals: Crystals,
    glosses: Glosses,
    /// What lays a picture of the whole window over it, and what lays its background under
    /// what is drawn apart from it.
    whole: Blit,
    below: Blit,
    /// What `EDGED` glass is given to look through: one pixel of the glass's own dark.
    glimpse: rune_gpu::TextureView,
    compiled: usize,
}

impl Cache {
    /// Makes the shaders at once, each part's on a thread of its own, since a driver takes tens of
    /// milliseconds over one: Tint's, and those of `rune-fx` that `layers` need.
    fn new(card: &gpu::Card, encoder: &mut rune_gpu::CommandEncoder, layers: &Layers) -> Cache {
        let (device, cache, gpu::Fit { formats, linear, .. }) = (&card.device, card.cache.as_ref(), card.fit);
        let mut fx = FxRenderer::with_pipeline_cache(device, formats[0], FxOptions { dither: true }, cache);
        fx.add_format(device, formats[1]);
        fx.set_srgb_blend(!linear);
        let rune_gpu::Color { r, g, b, .. } = gpu::shown(VEIL);
        let dark = rune_gpu::Color { r: r * GLIMPSE, g: g * GLIMPSE, b: b * GLIMPSE, a: GLIMPSE };
        let glimpse = gpu::pixel(device, encoder, "glimpse", dark);
        let (mut panes, mut bands, mut coins) = (Panes::new(device, encoder), Bands::new(device), Coins::new(device, encoder));
        let (mut lenses, mut crystals, mut glosses) = (Lenses::new(device), Crystals::new(device, encoder), Glosses::new(device, encoder));
        let (mut whole, mut below) = (Blit::new(device), Blit::beneath(device));
        let (frost, clear) = thread::scope(|threads| {
            let (frost, clear) = (threads.spawn(|| Frost::new(device, cache)), threads.spawn(|| Clear::new(device, cache)));
            threads.spawn(|| panes.ready(device, formats, cache));
            threads.spawn(|| bands.ready(device, formats, cache));
            threads.spawn(|| coins.ready(device, formats, cache));
            threads.spawn(|| lenses.ready(device, formats, cache));
            threads.spawn(|| crystals.ready(device, formats, cache));
            threads.spawn(|| glosses.ready(device, formats, cache));
            threads.spawn(|| whole.ready(device, formats[0], cache));
            threads.spawn(|| below.ready(device, formats[1], cache));
            fx.prepare_with_slots(device, &card.queue, &layers.frame(), &layers.slots);
            (frost.join().expect("frost"), clear.join().expect("clear glass"))
        });
        let (on, compiled) = ((device.clone(), card.queue.clone()), fx.compiled_pipeline_count());
        Cache { fit: card.fit, on, fx, frost, clear, panes, bands, coins, lenses, crystals, glosses, whole, below, glimpse, compiled }
    }

    /// Makes the pictures that what is in the plan looks through, and tells the graphics card of
    /// each piece. True while any of that moves by itself.
    fn prepare(&mut self, f: &mut Frame<'_, Tint>, plan: &mut Plan, stage: &Stage, moment: &Moment, dusk: [f32; 4]) -> bool {
        let Cache { fit: gpu::Fit { formats, linear, .. }, fx, frost, clear, panes, bands, coins, lenses, crystals, glosses, glimpse, .. } = self;
        let (device, queue, pipelines, linear) = (f.device, f.queue, f.pipeline_cache(), *linear);
        let Moment { visible, still, alive, ref scene, .. } = *moment;
        let (step, mut moving) = (moment.step as f32, false);
        let window = frost::Window { size: plan.layers.window, scale: plan.scale };
        fx.prepare_with_encoder(device, queue, f.encoder, &plan.layers.frame(), &plan.layers.slots);

        // The background as the glass on it is given it: blurred only when something wants it so.
        let mut work = frost::Work { device, queue, encoder: f.encoder, cache: pipelines.as_ref() };
        if let Some(layer) = plan.mesh() {
            let mix = |sum: u64, color: &u32| sum.wrapping_mul(0x0100_0000_01b3) ^ u64::from(*color);
            let version = scene.palette.iter().fold(u64::from(scene.phase.to_bits()), mix);
            moving |= frost.mesh(&mut work, window, (linear, *formats), version, &plan.layers.made[layer], step) && visible;
        }
        let background = match plan.ground {
            Some(Ground::Live(kind)) => stage.picture(kind).map(|(view, version, _)| (kind, version, view.clone())),
            Some(Ground::Mesh(_)) => frost.gradient().map(|(view, drawn, _)| (Backdrop::Gradient, drawn, view.clone())),
            None => None,
        };
        let state: &State = &f.rt.state;
        let playing = state.cover().and_then(|art| Some((art, state.art.held(art)?)));
        moving |= frost.deepen(&mut work, linear, &plan.pages, playing, step, still) && visible;
        moving |= bands.prepare(&mut work, window, linear, &plan.bands, scene.phase, &state.art) && alive;
        glosses.prepare(&mut work, window, linear, &plan.glosses, bands);
        if let Some((kind, version, view)) = &background
            && plan.looks_through(&[FROSTED, MISTED, SHEER])
        {
            let (of, sheer) = (frost::Of { kind: *kind, version: *version }, plan.looks_through(&[SHEER]));
            moving |= frost.follow(&mut work, window, of, view, step, still, sheer) && visible;
        }
        // With nothing behind the window a pane can only darken.
        if background.is_none() {
            plan.panes.iter_mut().for_each(|pane| pane.film = true);
        }
        let pictured = |ground: Ground| ground.pictured(stage, frost);
        // While one background gives way to the next clear glass has them both behind it, as the
        // window beside it does: whatever is still seen of the last.
        let last = plan.leaving.and_then(|last| {
            let (_, come) = f.rt.presented(&format!("backdrop-{}", moment.chosen.name()))?;
            Some((pictured(last)?, 1.0 - come)).filter(|(_, left)| *left > 0.0)
        });
        // The gradient is dark enough for words on clear glass as it is.
        let lit = plan.ground.filter(|ground| !plan.clears.is_empty() && (last.is_some() || matches!(ground, Ground::Live(_))));
        let seen = match lit.and_then(pictured) {
            Some(picture) => Some(clear.through(&mut work, window, picture, last, dusk, &plan.clears).clone()),
            None => {
                clear.rest();
                background.map(|(.., view)| view)
            }
        };
        panes.prepare(&mut work, window, linear, &plan.panes);
        coins.prepare(&mut work, window, linear, &plan.coins, scene.phase);
        lenses.prepare(&mut work, window, linear, &plan.lenses);
        crystals.prepare(&mut work, window, linear, &plan.crystals, seen.as_ref());
        for (number, pane) in plan.panes.iter().enumerate().filter(|(_, pane)| !pane.film) {
            let behind = match plan.through[number] {
                MISTED => frost.level(&mut work, pane.rect, step, still),
                SHEER => frost.sheer(),
                _ => frost.background(),
            };
            if let Some(behind) = behind {
                panes.look(device, number, behind);
            }
        }
        for (layer, glass) in plan.glass.iter().enumerate() {
            let picture = match glass.map(|(looks, _)| looks) {
                Some(CLEAR) => seen.as_ref(),
                Some(MISTED) => frost.background(),
                Some(SHEER) => frost.sheer(),
                Some(EDGED) => Some(&*glimpse),
                _ => None,
            };
            if let Some(picture) = picture {
                fx.set_layer_backdrop(device, picture, layer);
            }
        }
        moving
    }

    /// Draws the window, `step` seconds after the last time, and at each slot in it what the
    /// plan has for it. True while some of its glass still changes by itself.
    fn draw(&mut self, f: &mut Frame<'_, Tint>, plan: &Plan, stage: &Stage, dusk: [f32; 4], step: f32, still: bool) -> bool {
        let Cache { fit: gpu::Fit { linear, .. }, fx, frost, panes, bands, coins, lenses, crystals, glosses, below, .. } = self;
        let (device, queue, linear) = (f.device, f.queue, *linear);
        let window = frost::Window { size: plan.layers.window, scale: plan.scale };
        let clear = f.rt.clear_color();
        f.prepare_ui();
        // Panes that hide what is behind them lie over nine tenths of a window. What isn't seen of
        // its background there isn't laid: it took the Intel chip 0.6 ms of a picture of Home.
        let hidden: Vec<[u32; 4]> = f.ui.effect_sites().iter().filter_map(|site| plan.hidden(site)).collect();
        let open = pane::round(window.size, &hidden);
        f.ui.draw_with_backdrop(f.encoder, f.target, clear, &mut |phase, site: &EffectSite<'_>| {
            // Rune cuts a slot to what may be drawn of it before each call, and undoes it after.
            let lay = |pass: &mut rune_gpu::RenderPass<'_>, draw: &dyn Fn(&mut rune_gpu::RenderPass<'_>)| {
                if plan.widest != Some(site.index) || site.in_layer {
                    return draw(pass);
                }
                for [x, y, width, height] in open.iter().filter_map(|part| pane::shared(*part, site.scissor)) {
                    pass.set_scissor_rect(x, y, width, height);
                    draw(pass);
                }
            };
            if site.mark & 0xff == BACKDROP {
                if let EffectPhase::Draw(pass) = phase {
                    lay(pass, &|pass| stage.draw(pass, site.index, site.format, site.origin));
                }
                return;
            }
            // Slots are in paint order, so both phases find the same one.
            let Some(piece) = plan.piece(site.index) else { return };
            match phase {
                EffectPhase::Backdrop(encoder) => {
                    let Some(drawn) = site.backdrop else { return };
                    let Some(rect) = plan.frosted(piece) else {
                        if !matches!(piece, Piece::Layer(_) | Piece::Lens(_)) {
                            return;
                        }
                        // What fades is drawn apart from the window, and has nothing behind it
                        // there. The caret on the wave was a dull pill until its page had
                        // landed, and lit glass one frame later.
                        if site.in_layer && let Some(ground) = plan.ground.and_then(|ground| ground.pictured(stage, frost)) {
                            lay_below(below, (device, queue, &mut *encoder), site, (drawn, window.size), ground, dusk, linear);
                        }
                        match piece {
                            Piece::Lens(number) => lenses.look(device, number, drawn),
                            Piece::Layer(layer) => {
                                fx.blur_backdrop(device, queue, encoder, drawn, layer);
                            }
                            _ => {}
                        }
                        return;
                    };
                    // Something that fades is drawn apart from the window, and has nothing
                    // behind it there.
                    let behind = if site.in_layer {
                        frost.apart(device, window, rect)
                    } else {
                        let mut work = frost::Work { device, queue, encoder, cache: None };
                        let drawn = frost::Drawn { view: drawn, linear, held: site.scissor };
                        Some(frost.under(&mut work, window, &drawn, rect, step, still))
                    };
                    match (behind, piece) {
                        (Some(behind), Piece::Layer(layer)) => fx.set_layer_backdrop(device, behind, layer),
                        (Some(behind), Piece::Pane(number)) => panes.look(device, number, behind),
                        _ => {}
                    }
                }
                EffectPhase::Draw(pass) => match piece {
                    Piece::Layer(layer) if plan.mesh() == Some(layer) => lay(pass, &|pass| frost.fill(pass, site.format, site.origin)),
                    Piece::Layer(layer) => fx.draw_layer_in(pass, site.format, site.origin, layer),
                    Piece::Pane(number) => panes.draw(pass, site.format, site.origin, number),
                    Piece::Depth(page) => frost.lay(pass, site.format, site.origin, page),
                    Piece::Band(number) => bands.draw(pass, site.format, site.origin, number),
                    Piece::Coin(number) => coins.draw(pass, site.format, site.origin, number),
                    Piece::Lens(number) => lenses.draw(pass, site.format, site.origin, number),
                    Piece::Crystal(number) => crystals.draw(pass, site.format, site.origin, number),
                    Piece::Gloss(number) => glosses.draw(pass, site.format, site.origin, number),
                },
            }
        });
        lenses.done();
        frost.done(plan.mesh().is_some())
    }

    /// Lets go of what a window nobody sees doesn't need.
    fn rest(&mut self) {
        self.clear.rest();
        self.crystals.rest();
        self.frost.rest();
        // `rune-fx` keeps what the layers of the last two frames looked at, and Rune's copy of the
        // whole window with it.
        let ((device, queue), nothing) = (&self.on, Layers { window: [1, 1], ..Layers::default() });
        (0..2).for_each(|_| _ = self.fx.prepare(device, queue, &nothing.frame()));
    }
}

/// Lays the window's background, `picture` in display values and its size, under what is `drawn` of
/// the layer that `site` is in. Rune's copy of it lies where the layer does in the window.
fn lay_below(
    below: &mut Blit,
    (device, queue, encoder): (&rune_gpu::Device, &rune_gpu::Queue, &mut rune_gpu::CommandEncoder),
    site: &EffectSite<'_>,
    (drawn, size): (&rune_gpu::TextureView, [u32; 2]),
    (picture, _, long): (&rune_gpu::TextureView, u64, [u32; 2]),
    dusk: [f32; 4],
    linear: bool,
) {
    let window = size.map(|side| side as f32);
    let place = Place { rect: [0.0, 0.0, window[0], window[1]], window, radius: 0.0, strength: 1.0, grain: 0.0, rough: Rough::default(), dusk };
    below.set_window(window);
    queue.write_buffer(below.slot(device, 0), 0, bytemuck::cast_slice(&place.floats(long, linear)));
    let picture = below.picture(device, picture);
    let mut pass = gpu::onto(encoder, drawn);
    let [x, y, width, height] = site.scissor;
    let [x, y] = [x as f32 + site.origin[0], y as f32 + site.origin[1]].map(|from| from.max(0.0) as u32);
    let (width, height) = (width.min(size[0].saturating_sub(x)), height.min(size[1].saturating_sub(y)));
    if width > 0 && height > 0 {
        pass.set_scissor_rect(x, y, width, height);
        below.draw(&mut pass, site.format, [0.0; 2], 0, &picture);
    }
}

/// What the materials are drawn with, and what is behind the window, on their way on a thread.
struct Warming {
    fit: gpu::Fit,
    thread: Option<JoinHandle<(Cache, Option<backdrop::Gpu>)>>,
}

impl Warming {
    /// `behind` is the live background that fills the window. `None` when there is no thread to be had.
    fn start(card: gpu::Card, layers: Layers, behind: Option<usize>) -> Option<Warming> {
        let fit = card.fit;
        let make = move || {
            thread::scope(|threads| {
                let behind = behind.map(|kind| threads.spawn({ let card = &card; move || backdrop::Gpu::ready(card, kind) }));
                let cache = card.handing(|encoder| Cache::new(&card, encoder, &layers));
                (cache, behind.map(|behind| behind.join().expect("a background")))
            })
        };
        let thread = thread::Builder::new().name("tint-glass".into()).spawn(make).ok()?;
        Some(Warming { fit, thread: Some(thread) })
    }

    fn is_through(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    fn take(mut self) -> Option<(Cache, Option<backdrop::Gpu>)> {
        self.thread.take()?.join().ok()
    }
}

impl Drop for Warming {
    /// Waits for the thread: Direct3D gives no new device while anything of a removed one is kept.
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take() {
            thread.join().ok();
        }
    }
}

/// Draws the window into `target` with the flat plates in place of the materials, as the processor painted it.
fn draw_flat(f: &mut Frame<'_, Tint>, target: &rune_gpu::TextureView) {
    let painted = f.rt.paint_buffers_mut().instances;
    let flat: Vec<Instance> = painted.iter().map(|one| one.effect_fallback_rect().unwrap_or(*one)).collect();
    let clear = f.rt.clear_color();
    f.prepare_ui_lists(&[&flat]);
    f.ui.draw(f.encoder, target, clear);
}

/// The window as it was before it had its materials, which come out from under it.
struct Dawn {
    size: [u32; 2],
    picture: rune_gpu::BindGroup,
    /// Seconds of it left.
    left: f32,
}

impl Dawn {
    const LONG: f32 = 0.35;

    fn new(f: &mut Frame<'_, Tint>, whole: &Blit) -> Dawn {
        let size = [f.size.0, f.size.1];
        let canvas = Canvas::new(f.device, "dawn", size, f.format);
        draw_flat(f, &canvas.view);
        Dawn { size, picture: whole.picture(f.device, &canvas.view), left: Dawn::LONG }
    }

    /// Lays what is left of it over the window, and `step` less with the next picture.
    fn lay(&mut self, f: &mut Frame<'_, Tint>, whole: &mut Blit, step: f32) {
        let (window, left) = (self.size.map(|side| side as f32), self.left / Dawn::LONG);
        let strength = left * left * (3.0 - 2.0 * left);
        let place = Place { rect: [0.0, 0.0, window[0], window[1]], window, radius: 0.0, strength, grain: 0.0, rough: Rough::default(), dusk: [0.0; 4] };
        whole.set_window(window);
        let buffer = whole.slot(f.device, 0).clone();
        f.write_buffer(&buffer, 0, bytemuck::cast_slice(&place.floats(self.size, false)));
        whole.draw(&mut gpu::onto(f.encoder, f.target), f.format, [0.0; 2], 0, &self.picture);
        self.left -= step;
    }
}
