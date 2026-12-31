//! What draws the materials of `fx`: the window's compositor.
//!
//! Every frame each effect slot in the window gets what draws it (`Plan`): one of `rune-fx`'s
//! layers, or something the app draws by itself because that is cheaper (a pane, a coin of metal,
//! a gradient, the light behind a heading, the cover's copy on a page, a live background). Then the
//! pictures these look through are made, and the window is drawn with each in its place. No view is built
//! for any of it: a slot that Rune moves on a spring or a `Tween` carries its material along.

use super::{
    BACKDROP, BAND, BARS, CLEAR, CRYSTAL, DEPTH, EDGED, FLIP, FROSTED, GLASS, GLIMPSE, GLOSS, GLOW, MESH, METAL,
    MISTED, OWN_PALETTE, PILL, PLAYHEAD, PULSE, RIBS, RIPPLE, RIPPLE_LIFE, SHED, SHEER, Scene, VEIL, both, channels, flow_of, hex, layer,
    metal_of, packed, plate,
};
use crate::app::{State, Tint};
use crate::backdrop::band::{self, Band, Bands};
use crate::backdrop::clear::{self, Clear};
use crate::backdrop::coin::{Coin, Coins};
use crate::backdrop::crystal::{Crystal, Crystals};
use crate::backdrop::flip::{self, Flips};
use crate::backdrop::frost::{self, Frost};
use crate::backdrop::gloss::{Gloss, Glosses};
use crate::backdrop::gpu::{self, Blit, Canvas, Part, Place};
use crate::backdrop::bars::{Bars, Sounds};
use crate::backdrop::halo::{self, Halo, Halos};
use crate::backdrop::making::Making;
use crate::backdrop::mesh::{Flow, Mesh, Meshes};
use crate::backdrop::pane::{self, Cut, Pane, Panes};
use crate::backdrop::pill::{self, Pill, Pills};
use crate::backdrop::playhead::{self, Line, Of, Playheads};
use crate::backdrop::shed::{Drops, Row};
use crate::backdrop::tiles::{Cast, Tile, Tiles};
use crate::backdrop::{self, Backdrop, SpectrumFrame, Stage};
use crate::library::gleam;
use crate::stats::DOTS;
use crate::navigation::Surface;
use crate::pace::Pace;
use crate::player::wave;
use crate::playing::{strip, turn};
use crate::settings::{Behind, CoverShape, Heading};
use rune::compose::{CacheTrim, Compositor, CpuFrame, Frame};
use rune::render::{EffectPhase, EffectSite, Instance, KIND_EFFECT};
use rune_fx::{DistortParams, Fx, FxFrame, FxLayer, FxOptions, FxRenderer, FxSlot, Shape};
use std::thread::{self, JoinHandle};

/// Lit by less than this the lamp the pointer carries isn't seen, for the pointer has gone elsewhere.
const DARK: f32 = 0.02;

/// Seconds that what `rune-fx` draws takes to come in, in a window that was there before its shaders.
const COMING: f32 = 0.28;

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
    /// What a hand stirred up settles, with the hand gone.
    settles: bool,
    /// Whether it draws with slow graphics, once it has looked.
    slow: Option<bool>,
    /// The processor has painted the window's first picture.
    opened: bool,
    warming: Option<Warming>,
    dawn: Option<Dawn>,
    /// The live backgrounds, and how much the window darkens its own.
    stage: Stage,
    dusk: backdrop::Dusk,
    waited_for: usize,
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

    /// How many pictures the live backgrounds have been given so far.
    pub fn backdrops_drawn(&self) -> u64 {
        self.stage.drawn_so_far()
    }

    /// The live backgrounds something is kept on the GPU for now, besides their shaders.
    pub fn backdrops_kept(&self) -> Vec<backdrop::Backdrop> {
        self.stage.kept()
    }

    /// How far from the window's left the caret of Now Playing's playhead was in the last picture, in pixels.
    pub fn caret(&self) -> Option<f32> {
        self.cache.as_ref()?.playheads.caret
    }

    /// Whether the last picture had the materials in it, and not flat plates in their place.
    pub fn has_glass(&self) -> bool {
        self.cache.is_some()
    }

    /// How many shaders the window's own thread has made in the middle of a picture since the materials were there. It
    /// stands still for each, and for up to a second where the graphics card's driver has never seen it.
    pub fn shaders_waited_for(&self) -> usize {
        self.waited_for
    }

    /// Sees to it that there is what the materials are drawn with. False while it is made: a window
    /// that is there already doesn't stand still for the second Direct3D may take over it.
    fn make_ready(&mut self, f: &mut Frame<'_, Tint>, fit: gpu::Fit, plan: &Plan, behind: Option<Backdrop>) -> bool {
        if self.cache.as_ref().is_some_and(|cache| cache.fit == fit) {
            return true;
        }
        self.cache = None;
        let card = gpu::Card { device: f.device.clone(), queue: f.queue.clone(), cache: f.pipeline_cache(), fit };
        // What Now Playing's line opens as.
        let line = if strip(&f.rt.state) { Of::Caret } else { Of::Song(f.rt.state.settings.playhead) };
        let opens = Opens { line, heading: f.rt.state.settings.heading.behind, first: First::of(plan) };
        if self.opened {
            let warming = self.warming.take().filter(|warming| warming.fit == fit);
            match warming.or_else(|| Warming::start(card.clone(), opens, behind.and_then(Backdrop::live))) {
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
            // Whoever waits for the first picture has all of it.
            self.cache = Some(Cache::new(&card, f.encoder, Opens { first: First::ALL, ..opens }));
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
        let alive = state.flows();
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
        let disc = f.rt.presented("disc").filter(|_| state.nav.surface() == Surface::NowPlaying);
        state.meter.stands_round(disc.map(|([x, y, w, h], _)| ([x + w / 2.0, y + h / 2.0], w / 2.0)));
        let sounding = state.meter.step(&heard, step as f32, alive, still) && visible;
        let settings = &state.settings;
        let swaying = alive && state.nav.surface() == Surface::NowPlaying && settings.cover == CoverShape::Card && settings.cover_motion;
        if swaying {
            state.sway.step(step);
        }
        let walking = state.walk.step(step as f32, visible && !still);
        // The disc turns over where there is one, and is simply there wherever else the cover has gone.
        let turns = visible && !still && state.nav.surface() == Surface::NowPlaying && f.rt.presented("disc").is_some();
        let coin = state.turn.step(step as f32, turns);
        // And a card is dealt off where it lies.
        let lies = visible && !still && state.nav.surface() == Surface::NowPlaying && settings.cover == CoverShape::Card;
        let place = f.rt.presented("cover").filter(|_| lies).map(|([x, y, w, h], _)| [x + w / 2.0, y + h / 2.0]);
        state.deal.stands(place);
        let dealing = state.deal.step(step as f32, place.is_some(), state.sway.turn());
        // Songs has to be in sight in the sidebar, which may be scrolled or not there at all.
        let row = f.rt.presented("songs-link").map(|([x, y, w, h], _)| [x, y, w, h]);
        let row = row.filter(|[_, y, _, h]| f.rt.presented("sidebar").is_some_and(|([_, top, _, tall], _)| (top..top + tall).contains(&(y + h / 2.0))));
        let middle = |key: &str| f.rt.presented(key).map(|([x, y, w, h], _)| [x + w / 2.0, y + h / 2.0]);
        let sheds = state.sheds.step(step as f32, visible && !still && row.is_some(), middle);
        if state.turn.lands(step as f32) || (coin.is_none() && state.meter.is_down()) {
            state.meter.leaps();
        }
        // A wave crosses the whole window in a second, on whichever page it was sent.
        let ripple = state.ripple.clone();
        self.hurried = state.hurries() || ripple.is_some() || walking || sheds || dealing || coin.is_some() || state.meter.leans() || !self.settles && self.cache.as_ref().is_some_and(|cache| cache.bands.stirred());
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
            asked: self.pace.asked(),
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
            gradient: None,
        };
        let there = |kind: Backdrop| f.rt.presented(&format!("backdrop-{}", kind.name())).map(|(_, there)| there);
        let moment = Moment {
            now,
            step,
            visible,
            still,
            watched,
            alive,
            heard,
            stirring: sounding || swaying || walking || sheds || dealing || coin.is_some() || (settling && visible),
            unit: state.scale().factor,
            rib: state.scale().px(band::RIB * settings.heading.ribs),
            heading: settings.heading,
            // Settings lies over the page, and the heading in small there over that one's.
            cover: f.rt.presented(gleam::TRIED).or_else(|| f.rt.presented("library-cover")).map(|(place, _)| place),
            lamps: [gleam::Over::Heading, gleam::Over::Tiles]
                .map(|over| f.rt.presented(over.key()).map(|([x, y, ..], lit)| band::Lamp { at: [x, y], lit, put: state.browse.gleam.was_put(over) })),
            hand: state.browse.gleam.hand(),
            coin,
            row,
            chosen: settings.background.now.kind,
            come: there(settings.background.now.kind).unwrap_or(1.0),
            gradient: there(Backdrop::Gradient).unwrap_or(0.0),
            scene: Scene { phase: self.phase as f32, waiting: self.waiting as f32, palette: shown.map(packed) },
            ripple: ripple.and_then(|(key, began)| {
                let age = now - began;
                let ([x, y, w, h], _) = f.rt.presented(&key)?;
                (0.0..RIPPLE_LIFE).contains(&age).then_some(([x + w / 2.0, y + h / 2.0], age as f32))
            }),
        };
        let dots = f.rt.presented(DOTS).map(|(place, _)| place);
        let lamp = moment.lamps[1].filter(|_| !still).zip(dots);
        state.walk.lamp(lamp.map(|(lamp, [x, y, ..])| ([lamp.at[0] - x, lamp.at[1] - y], lamp.lit)));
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
        let _ = f.draw_ui_with(&mut plate::paint);
    }

    /// Rune lets go of its copy of the window once that has rested for two seconds, and so must what has read it: 29 MB at
    /// 3420x2146. Where nobody can see the window (`all`), what is as large as it goes too: 3 to 25 MB of the live
    /// background's.
    fn trim_caches(&mut self, trim: CacheTrim) -> bool {
        let (CacheTrim::Rest { all } | CacheTrim::MemoryWarning { all }) = trim else { return false };
        if let Some(cache) = &mut self.cache {
            cache.forget();
            if all {
                cache.rest();
            }
        }
        if !all {
            return true;
        }
        self.stage.rest();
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
        if !self.make_ready(f, fit, &plan, live) {
            (self.flowing, self.hurried) = (true, true);
            return draw_flat(f, f.target);
        }
        let made = gpu::MADE_HERE.get();
        self.dawn = self.dawn.take().filter(|dawn| dawn.left > 0.0 && dawn.canvas.size == plan.layers.window && !still);
        if let Some(dawn) = &mut self.dawn {
            dawn.follow(f);
        }
        self.hurried |= self.dawn.is_some();
        let mut moving = plan.moving || darkening || self.dawn.is_some();
        let cache = self.cache.as_mut().expect("made above");
        feed.gradient = cache.frost.gradient().map(|(view, _, size)| (Canvas { size, view: view.clone() }, moment.come));
        moving |= self.stage.prepare(f, &cache.whole, &plan.behind, &feed, &moment.heard);
        let late = cache.late.take_if(|late| late.is_through(step));
        let through = late.is_some();
        if let Some(fx) = late.and_then(Making::take) {
            (cache.compiled, cache.fx) = (fx.compiled_pipeline_count(), Some(fx));
        }
        // Nothing but a frame looks whether they are there.
        moving |= cache.late.is_some() && (First::of(&plan).has_some() || !plan.layers.made.is_empty());
        let coming = cache.comes(&mut plan, step, still);
        self.hurried |= coming;
        moving |= coming;
        // The disc isn't there while it turns over: without what draws that it would be gone.
        f.rt.state.turn.can(!slow && cache.late.is_none());
        // What a hand stirs up is drawn as often as the display refreshes, like all that it moves.
        let [lamp, light] = moment.lamps.map(|lamp| lamp.map(|lamp| band::Lamp { at: lamp.at.map(|side| side * plan.scale), ..lamp }));
        let cover = moment.cover.map(|place| place.map(|side| side * plan.scale));
        let stirred = cache.bands.stir(&plan.bands, moment.heading, lamp, cover, step, still) && moment.visible;
        let hand = moment.hand.map(|at| at.map(|side| side * plan.scale));
        let lights = cache.tiles.follow(&plan.tiles, hand, step) && moment.visible;
        // The dots on Stats are drawn by Rune, and only the lamp is ours.
        let dots = f.rt.presented(DOTS).filter(|_| f.rt.state.settings.pointer.stats).map(|([x, y, w, h], _)| [x, y, x + w, y + h]);
        f.rt.state.browse.gleam.shows(plan.tiles.iter().map(|tile| tile.seen().map(|side| side / plan.scale)).chain(dots));
        // Once the hand has gone it settles for a second or more, and goes by the pace of a page that is there to be
        // watched. A display of 144 had the whole window drawn 144 times a second for it, over the pointer's next errand.
        self.settles = stirred && !lights && lamp.is_none_or(|lamp| lamp.lit < DARK) && !self.pace.has_every_refresh();
        let stirred = stirred || lights;
        if self.settles {
            self.pace.draws(true, slow);
        }
        self.hurried |= stirred && !self.settles;
        moving |= stirred;
        moving |= cache.prepare(f, &mut plan, &self.stage, &moment, light, feed.dusk);
        moving |= cache.draw(f, &plan, &self.stage, step, still) && moment.visible;
        self.flowing = moving || moment.stirring;
        self.pace.drawn(moment.now, self.flowing && !self.hurried, self.flowing && self.hurried, f64::from(self.stage.since()));
        if let Some(dawn) = &mut self.dawn {
            dawn.lay(f, &mut cache.whole, step);
        }
        let compiled = cache.fx.as_ref().map_or(0, FxRenderer::compiled_pipeline_count);
        let more = compiled - std::mem::replace(&mut cache.compiled, compiled);
        self.waited_for += gpu::MADE_HERE.get() - made + more;
        if more > 0 || through || cache.playheads.is_fresh() || cache.bands.is_fresh() {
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
    /// Something moves that no slot shows: the visualizer, the card, the dots on Stats, the window's colours.
    stirring: bool,
    /// How large a point of the smallest interface is here, how wide a rib of the light behind a heading, the lamps
    /// the pointer carries behind it and over the rest of the library, and where the cover on it is, all in points.
    unit: f32,
    rib: f32,
    lamps: [Option<band::Lamp>; 2],
    /// Where the pointer is in the library.
    hand: Option<[f32; 2]>,
    cover: Option<[f32; 4]>,
    /// The playing disc, while it turns over.
    coin: Option<turn::Side>,
    /// The row of Songs in the sidebar, in points, if it is in sight.
    row: Option<[f32; 4]>,
    heading: Heading,
    /// The background the listener chose, and how much of it is there, 0 to 1, as it takes the place of the last.
    chosen: Backdrop,
    come: f32,
    /// How much of the gradient is there, whether it comes, stays or leaves.
    gradient: f32,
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
    /// How what it is cut to ends, where the shaders here can draw that.
    cut: Option<Cut>,
    /// How much of it is there, where it fades by itself (`fx::live`).
    share: f32,
}

impl Slot {
    fn fills(&self, window: [f32; 2]) -> bool {
        self.rect[2] >= window[0] - 1.0 && self.rect[3] >= window[1] - 1.0
    }

    /// The light round a disc in the cover's colours, if that is what this is.
    fn halo(&self) -> Option<Halo> {
        let [color, strength, reach, _] = self.data;
        let round = self.radius * 2.0 > self.rect[2].max(self.rect[3]) - 1.0;
        let cut = self.cut?.sharp()?;
        (color < 0.0 && round).then_some(Halo { rect: self.rect, clip: self.clip, cut, scale: self.scale, wide: 1.0, strength, reach, side: [0.0; 3] })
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
            cut: Cut::of(instance.fade),
            share: instance.fill[3],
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
    /// The glass of a small control.
    Pill(usize),
    /// The playing cover's copy on one of the pages it lies on.
    Depth(usize),
    /// The light behind a page's heading.
    Band(usize),
    /// The gradient that fills the window.
    Ground,
    /// One in the place of a picture.
    Mesh(usize),
    /// A small face of metal.
    Coin(usize),
    /// The bar of clear glass on a page of words.
    Crystal(usize),
    /// The pointer's lamp on a page's cover.
    Gloss(usize),
    /// The playhead's line on Now Playing, or a sample of one.
    Line(usize),
    /// The light round the playing disc.
    Halo(usize),
    /// The bars beside what plays.
    Bars(usize),
    /// The light of what the pointer is on.
    Ribs(usize),
    /// The playing disc as it turns over.
    Flip,
    /// The drops of saved songs.
    Shed,
}

/// What the window has behind everything, as the compositor draws it.
#[derive(Clone, Copy)]
enum Ground {
    Live(Backdrop),
    Mesh,
}

impl Ground {
    /// Its picture, which one of it that is, and how large.
    fn pictured<'a>(self, stage: &'a Stage, frost: &'a Frost) -> Option<(&'a rune_gpu::TextureView, u64, [u32; 2])> {
        match self {
            Ground::Live(kind) => stage.picture(kind),
            Ground::Mesh => frost.gradient(),
        }
    }
}

/// How much of a window its frosted panes cover on a page that has them.
const COVERED: f32 = 0.75;

/// The layers of `rune-fx` a frame has in it, and where in a window of so many pixels.
#[derive(Default)]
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
    pills: Vec<Pill>,
    pages: Vec<frost::Page>,
    bands: Vec<Band>,
    meshes: Vec<Mesh>,
    coins: Vec<Coin>,
    crystals: Vec<Crystal>,
    glosses: Vec<Gloss>,
    tiles: Vec<Tile>,
    lines: Vec<Line>,
    halos: Vec<Halo>,
    sounds: Vec<Bars>,
    /// Where the disc is that turns over, and what it is cut to.
    coin: Option<([f32; 4], [f32; 4])>,
    layers: Layers,
    /// For each layer that is glass, what it looks through and the plain pane that is as dark, and while that stands
    /// in for it (`stands_in`) its number among `panes`.
    glass: Vec<Option<(u32, Pane)>>,
    films: Vec<Option<usize>>,
    clears: Vec<clear::Glass>,
    /// The live backgrounds' slots: the window's own, and the small ones Visuals shows.
    behind: Vec<backdrop::Slot>,
    /// What fills the window behind everything, and what that takes the place of, for as long
    /// as some of it is still seen.
    ground: Option<Ground>,
    leaving: Option<Ground>,
    /// The shares of all that fills the window, as far as `stand` was told of it, added up.
    there: f32,
    /// The window's gradient and how strong it is laid, whether it is there to stay or leaves, and whatever else
    /// leaves with it.
    gradient: Option<(Flow, f32)>,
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
        let Slot { index, kind, variant, data, rect, clip, radius, scale, share, .. } = slot;
        let round = slot.cut.map_or(0.0, |cut| cut.round);
        match kind {
            BACKDROP => {
                let kind = Backdrop::of(data[0]);
                let mut share = share;
                if slot.fills(self.window()) {
                    share = self.stand(Ground::Live(kind), kind == moment.chosen, scale, (index, share));
                }
                self.behind.push(backdrop::Slot { index, kind, rect, radius, share });
            }
            DEPTH => {
                self.at.push((index, Piece::Depth(self.pages.len())));
                self.pages.push((rect, radius));
            }
            BAND => {
                let of = if variant == 0 { band::Of::Cover([data[0], data[1]]) } else { band::Of::Mesh(data.map(hex), variant - 1) };
                self.at.push((index, Piece::Band(self.bands.len())));
                // Rune cuts it to the page, whose corners are as round as each other.
                self.bands.push(Band { rect, clip, cut: round, rib: moment.rib * scale, unit: moment.unit * scale, of });
            }
            RIBS => {
                let (seed, cast) = (variant & 0x1ff, Cast::numbered(variant >> 9));
                let of = if seed == 0 { band::Of::Cover([data[0], data[1]]) } else { band::Of::Mesh(data.map(hex), seed - 1) };
                self.at.push((index, Piece::Ribs(self.tiles.len())));
                self.tiles.push(Tile { rect, clip, radius, rib: moment.rib * scale, unit: moment.unit * scale, cast, of });
            }
            GLOSS => {
                self.at.push((index, Piece::Gloss(self.glosses.len())));
                self.glosses.push(Gloss { rect, radius, of: (variant == 0).then_some([data[0], data[1]]) });
            }
            PLAYHEAD => {
                self.at.push((index, Piece::Line(self.lines.len())));
                let of = Of::numbered(variant, data[0]);
                self.lines.push(Line { rect, unit: rect[3] / if of == Of::Caret { wave::BARE } else { playhead::TALL }, of });
            }
            PILL => {
                let on = match variant {
                    CLEAR => pill::Ground::Background,
                    SHEER => pill::Ground::Pane { veil: data[0] },
                    _ => pill::Ground::Drawn,
                };
                self.at.push((index, Piece::Pill(self.pills.len())));
                self.pills.push(Pill { rect, radius, clip, cut: round, on });
            }
            GLASS if variant == CRYSTAL => {
                let looks = data[0] > 0.5;
                self.at.push((index, Piece::Crystal(self.crystals.len())));
                self.crystals.push(Crystal { rect, radius, clip, cut: round, looks });
                if looks {
                    self.clears.push(clear::Glass { rect, radius, second: None });
                }
            }
            MESH if let Some(cut) = slot.cut => {
                let flow = flow_of(variant, data, &moment.scene);
                if data[0] < 0.0 && slot.fills(self.window()) {
                    let strength = self.stand(Ground::Mesh, moment.chosen == Backdrop::Gradient, scale, (index, share));
                    self.gradient = Some((flow, strength));
                    self.at.push((index, Piece::Ground));
                } else {
                    self.at.push((index, Piece::Mesh(self.meshes.len())));
                    self.meshes.push(Mesh { rect, radius, clip, cut, flow });
                }
                self.moving |= moment.alive;
            }
            // Metal as its slot wears it, wherever that is.
            METAL if let Some(cut) = slot.cut => {
                self.at.push((index, Piece::Coin(self.coins.len())));
                self.coins.push(Coin { rect, radius, clip, cut, scale, metal: metal_of(data, slot.least) });
                self.moving |= moment.alive;
            }
            GLOW if let Some(halo) = slot.halo() => {
                self.at.push((index, Piece::Halo(self.halos.len())));
                self.halos.push(halo);
                self.moving |= moment.alive;
            }
            BARS => {
                self.at.push((index, Piece::Bars(self.sounds.len())));
                self.sounds.push(Bars { rect, ink: channels(hex(data[0])).map(|channel| channel / 255.0) });
            }
            FLIP if moment.coin.is_some() => {
                self.at.push((index, Piece::Flip));
                self.coin = Some((rect, clip));
            }
            SHED => self.at.push((index, Piece::Shed)),
            FLIP => {}
            // Glass without a lit edge or a blob, over something blurred.
            GLASS if let Some(cut) = slot.cut.and_then(Cut::sharp) && data[2] >= 1.0 && data[0] < 1.0 && matches!(variant, MISTED | FROSTED | SHEER) => {
                self.at.push((index, Piece::Pane(self.panes.len())));
                self.panes.push(Pane { rect, radius, clip, cut, color: veil(), veil: data[1], film: false, shadow: pane::SHADOW });
                self.through.push(variant);
            }
            _ => self.add_layer(slot, moment, blob),
        }
    }

    /// Everything else is `rune-fx`'s to draw.
    fn add_layer(&mut self, slot: Slot, moment: &Moment, blob: &dyn Fn(u32) -> Option<[f32; 4]>) {
        let Slot { index, kind, variant, data, rect, clip, radius, .. } = slot;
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
            let second = second.map(|[x, y, w, h]| Shape::rounded(x, y, w, h, w.min(h) / 2.0));
            layer(kind, variant, data, slot.shape, slot.least, second, &moment.scene)
        };
        let Some(made) = made else { return };
        // Metal, mesh and light flow; glass only shows what moves behind it.
        self.moving |= kind == RIPPLE || (kind == PULSE && moment.watched) || (moment.alive && made.is_animating());
        let number = self.layers.made.len();
        // The pictures of the window's background, and the blurred ones, are in display
        // values. What Rune hands over is in whatever the frame blends in.
        let pictured = kind == GLASS && matches!(variant, MISTED | FROSTED | EDGED | SHEER);
        let round = slot.cut.map_or(0.0, |cut| cut.round);
        let film = Pane { rect, radius, clip, cut: round, color: veil(), veil: data[1], film: true, shadow: pane::SHADOW };
        self.glass.push((kind == GLASS).then_some((variant, film)));
        self.at.push((index, Piece::Layer(number)));
        self.layers.made.push(made);
        self.layers.slots.push(if pictured { slot.place.backdrop_srgb(true) } else { slot.place });
    }

    /// So much of what `rune-fx` draws is seen, 0 to 1. For the rest of its glass a plain pane stands in, drawn under
    /// it: the two together are as dark as the glass is alone, and only the light at its edge comes and goes.
    fn stands_in(&mut self, come: f32) {
        self.layers.made.iter_mut().for_each(|layer| layer.opacity = come);
        for glass in &self.glass {
            self.films.push(glass.map(|_| self.panes.len()));
            if let Some((looks, film)) = *glass {
                let veil = film.veil * (1.0 - come) / (1.0 - film.veil * come);
                self.panes.push(Pane { veil, shadow: film.shadow * (1.0 - come), ..film });
                self.through.push(looks);
            }
        }
    }

    /// Notes what fills the window. Two backgrounds do while one gives way to the next, the one
    /// that leaves painted over the other. The glass goes with the one that was chosen from the
    /// start: it went with the last, and turned a third of a second after everything beside it.
    ///
    /// Says how strong to lay it where a `share` of it is there: by how much that is of all there is so far, so that the
    /// lowest hides the window's own dark. Laid each at its share they let a quarter of it through half way: the window
    /// went dark and came back while the next one's shaders were made and both showed the same picture.
    fn stand(&mut self, ground: Ground, chosen: bool, scale: f32, (index, share): (u32, f32)) -> f32 {
        self.there += share;
        if self.ground.is_some() && !chosen {
            self.leaving = Some(ground);
        } else {
            self.leaving = self.ground.replace(ground).or(self.leaving);
            (self.scale, self.widest) = (scale, Some(index));
        }
        share / self.there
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
        let small = self.pills.iter().filter_map(|pill| match pill.on {
            pill::Ground::Background => Some(&MISTED),
            pill::Ground::Pane { .. } => Some(&SHEER),
            pill::Ground::Drawn => None,
        });
        self.through.iter().chain(self.glass.iter().flatten().map(|(looks, _)| looks)).chain(small).any(|looks| these.contains(looks))
    }

    /// What is drawn at the slot of that index.
    fn piece(&self, index: u32) -> Option<Piece> {
        let found = self.at.binary_search_by_key(&index, |(index, _)| *index).ok()?;
        Some(self.at[found].1)
    }

    /// Where something that shows what is drawn under it is, if `piece` is that.
    fn frosted(&self, piece: Piece) -> Option<[f32; 4]> {
        match piece {
            Piece::Layer(layer) => self.glass[layer].filter(|(looks, _)| *looks == FROSTED).map(|(_, film)| film.rect),
            Piece::Pane(number) => (self.through[number] == FROSTED && !self.panes[number].film).then(|| self.panes[number].rect),
            Piece::Depth(_) | Piece::Band(_) | Piece::Ground | Piece::Mesh(_) => None,
            Piece::Pill(_) | Piece::Coin(_) | Piece::Crystal(_) | Piece::Gloss(_) | Piece::Line(_) | Piece::Halo(_) | Piece::Bars(_) | Piece::Ribs(_) | Piece::Flip | Piece::Shed => None,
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
    /// What draws the lit edge of a switch, light round a shape and rings, once its shaders are there, and how far that
    /// has come in, 0 to 1.
    fx: Option<FxRenderer>,
    come: f32,
    frost: Frost,
    clear: Clear,
    panes: Panes,
    pills: Pills,
    bands: Bands,
    meshes: Meshes,
    coins: Coins,
    crystals: Crystals,
    glosses: Glosses,
    tiles: Tiles,
    playheads: Playheads,
    halos: Halos,
    sounds: Sounds,
    flips: Flips,
    drops: Drops,
    /// The shaders of what the window didn't open with (`First`), on their way, and `rune-fx` with its own.
    late: Option<Making<FxRenderer>>,
    /// What lays a picture of the whole window over it.
    whole: Blit,
    /// What `EDGED` glass is given to look through: one pixel of the glass's own dark.
    glimpse: rune_gpu::TextureView,
    compiled: usize,
}

/// What a window opens with.
#[derive(Clone, Copy)]
struct Opens {
    /// The playhead's line, and the version of the glass behind a page's heading.
    line: Of,
    heading: Behind,
    first: First,
}

/// Which of the parts that only some pages have are in the first picture with the glass in it.
///
/// At the first start after an update Windows keeps none of the shaders: one asked for alone takes Direct3D 0.3 to
/// 1 s, seven asked for together 1.2 to 1.3. So the glass waits for these alone, all asked for at once, and the
/// others' are made once it is there.
#[derive(Clone, Copy)]
struct First {
    lines: bool,
    bands: bool,
    halos: bool,
    sounds: bool,
    tiles: bool,
    coin: bool,
    glosses: bool,
    crystals: bool,
    drops: bool,
    /// A gradient in a small picture: behind the window, or behind the heading of a list without a cover.
    fills: bool,
    /// What lays the window's own over it.
    ground: bool,
    /// What `rune-fx` draws. No window that is there waits for that: `Plan::stands_in`.
    layers: bool,
}

impl First {
    const ALL: First = First { lines: true, bands: true, halos: true, sounds: true, tiles: true, coin: true, glosses: true, crystals: true, drops: true, fills: true, ground: true, layers: true };

    fn of(plan: &Plan) -> First {
        First {
            lines: !plan.lines.is_empty(),
            bands: !plan.bands.is_empty(),
            halos: !plan.halos.is_empty(),
            sounds: !plan.sounds.is_empty(),
            tiles: !plan.tiles.is_empty(),
            coin: plan.coin.is_some(),
            glosses: !plan.glosses.is_empty(),
            crystals: !plan.crystals.is_empty(),
            drops: plan.at.iter().any(|(_, piece)| matches!(piece, Piece::Shed)),
            fills: plan.gradient.is_some() || !plan.bands.is_empty(),
            ground: plan.gradient.is_some(),
            layers: false,
        }
    }

    /// Whether anything isn't drawn before its shader is there. What is filled waits for its own.
    fn has_some(self) -> bool {
        self.lines || self.bands || self.halos || self.sounds || self.tiles || self.coin || self.glosses || self.crystals || self.drops
    }
}

/// One of each kind of layer that Tint has `rune-fx` draw. The wave of a ripple is drawn by the glass's shader.
fn samples() -> [FxLayer; 3] {
    let (scene, shape) = (Scene { phase: 0.0, waiting: 0.5, palette: OWN_PALETTE }, Shape::rounded(0.0, 0.0, 1.0, 1.0, 0.5));
    let one = |(kind, data)| layer(kind, EDGED, data, shape, 1.0, None, &scene).expect("it draws all of these");
    [(GLASS, [0.0, 0.5, 0.9, 0.0]), (GLOW, [0.0, 1.0, 1.0, 0.0]), (PULSE, [0.0, 0.0, 1.0, 1.0])].map(one)
}

/// `rune-fx` with the shaders for all of those there, for both formats, so many kinds of them made `together`. By itself
/// it makes a shader as something is first drawn with it, and the window stood still for that: for 0.2 s as the page of
/// lyrics was opened, and for 0.7 s in Settings, on an i7-10510U that had never seen them. So each kind is drawn here once,
/// where nobody looks. `None` once nobody waits for it.
fn shaded(card: &gpu::Card, together: usize, gone: gpu::Gone<'_>) -> Option<FxRenderer> {
    let (device, gpu::Fit { formats, linear, .. }) = (&card.device, card.fit);
    let mut fx = FxRenderer::with_pipeline_cache(device, formats[0], FxOptions { dither: true }, card.cache.as_ref());
    fx.add_format(device, formats[1]);
    fx.set_srgb_blend(!linear);
    for layers in samples().chunks(together) {
        if gone() {
            return None;
        }
        // This makes those for the window, and drawing them the ones for a layer in it.
        fx.prepare(device, &card.queue, &FxFrame { viewport: [1, 1], scale: 1.0, layers, backdrop: None, sources: &[] });
        if gone() {
            return None;
        }
        let draw = |layer| {
            let (apart, nothing) = (Canvas::new(device, "fx", [1, 1], formats[1]), rune_gpu::LoadOp::Clear(rune_gpu::Color::TRANSPARENT));
            card.handing(|encoder| fx.draw_layer_in(&mut gpu::begin(encoder, &apart.view, nothing), formats[1], [0.0; 2], layer));
        };
        thread::scope(|threads| (0..layers.len()).for_each(|layer| _ = threads.spawn(move || draw(layer))));
    }
    Some(fx)
}

impl Cache {
    /// Makes the shaders at once, each part's on a thread of its own, since a driver takes tens of
    /// milliseconds over one. Of the playhead's that is the one that draws the line, and of what is behind
    /// a page's heading the version that was chosen. What isn't `first` follows by itself.
    fn new(card: &gpu::Card, encoder: &mut rune_gpu::CommandEncoder, Opens { line, heading, first }: Opens) -> Cache {
        let (device, cache, formats) = (&card.device, card.cache.as_ref(), card.fit.formats);
        let rune_gpu::Color { r, g, b, .. } = gpu::shown(VEIL);
        let dark = rune_gpu::Color { r: r * GLIMPSE, g: g * GLIMPSE, b: b * GLIMPSE, a: GLIMPSE };
        let glimpse = gpu::pixel(device, encoder, "glimpse", dark);
        let (mut panes, mut bands, mut coins) = (Panes::new(device, encoder), Bands::new(card), Coins::new(device, encoder));
        let (mut crystals, mut glosses, mut meshes) = (Crystals::new(device, encoder), Glosses::new(device, encoder), Meshes::new(device, encoder));
        let (mut playheads, mut halos, mut whole) = (Playheads::new(card), Halos::new(device, encoder), Blit::new(device));
        let (mut tiles, mut flips, mut drops) = (Tiles::new(device), Flips::new(device), Drops::new(device, encoder));
        let (mut sounds, mut pills) = (Sounds::new(device, encoder), Pills::new(device, encoder));
        let mut later: Vec<gpu::Later> = Vec::new();
        let (mut frost, clear, fx) = thread::scope(|threads| {
            let frost = threads.spawn(|| {
                let mut frost = Frost::new(device, cache);
                if first.ground {
                    frost.ready(device, formats, cache);
                }
                frost
            });
            let clear = threads.spawn(|| Clear::new(device, cache));
            let fx = first.layers.then(|| threads.spawn(|| shaded(card, samples().len(), &|| false)));
            threads.spawn(|| panes.ready(device, formats, cache));
            threads.spawn(|| pills.ready(device, formats, cache));
            if first.bands {
                threads.spawn(|| bands.ready(heading));
            }
            let small = meshes.later();
            if first.fills {
                threads.spawn(|| small.map(|make| make(card)));
            } else {
                later.extend(small);
            }
            threads.spawn(|| meshes.ready(device, formats, cache));
            threads.spawn(|| coins.ready(device, formats, cache));
            if first.lines {
                threads.spawn(|| playheads.ready(line));
            }
            let parts: [(bool, &mut (dyn Part + Send)); 7] = [
                (first.halos, &mut halos),
                (first.sounds, &mut sounds),
                (first.tiles, &mut tiles),
                (first.glosses, &mut glosses),
                (first.crystals, &mut crystals),
                (first.coin, &mut flips),
                (first.drops, &mut drops),
            ];
            for (first, part) in parts {
                if first {
                    threads.spawn(move || part.ready(device, formats, cache));
                } else {
                    later.extend(part.later(formats));
                }
            }
            // A live background is laid with these, unless the window opened with one.
            let live = whole.whole_later(formats[0]);
            if first.layers {
                threads.spawn(|| live.into_iter().for_each(|make| make(card)));
            } else {
                later.extend(live);
            }
            threads.spawn(|| whole.ready(device, formats[0], cache));
            (frost.join().expect("frost"), clear.join().expect("clear glass"), fx.and_then(|fx| fx.join().expect("rune-fx")))
        });
        if !first.ground {
            later.extend(frost.later(formats));
        }
        if !first.bands {
            bands.soon(heading);
        }
        if !first.lines {
            playheads.soon(line);
        }
        // Asked for together as well: one after another they took 2.9 to 3.1 s after the glass there, like this 1.2 to 1.3.
        // `rune-fx`'s come behind them, for a page has all but the light at an edge without them, and one by one, for a
        // window that is closed waits for the one that is being made.
        let make = |card: &gpu::Card, gone: gpu::Gone<'_>| {
            thread::scope(|threads| later.into_iter().for_each(|make| _ = threads.spawn(move || (!gone()).then(|| make(card)))));
            shaded(card, 1, gone)
        };
        // Whoever waits for these waits for all of them.
        let late = if first.layers { None } else { Making::start(card.clone(), 0, make) };
        let on = (device.clone(), card.queue.clone());
        let (come, compiled) = if let Some(fx) = &fx { (1.0, fx.compiled_pipeline_count()) } else { (0.0, 0) };
        Cache { fit: card.fit, on, fx, come, frost, clear, panes, pills, bands, meshes, coins, crystals, glosses, tiles, playheads, halos, sounds, flips, drops, late, whole, glimpse, compiled }
    }

    /// Goes on by `step` seconds with what `rune-fx` draws coming in, once that can. True while it does.
    fn comes(&mut self, plan: &mut Plan, step: f32, still: bool) -> bool {
        self.come = match self.fx {
            None => 0.0,
            // Nobody saw a page without it, or it is there at once with motion off.
            Some(_) if plan.layers.made.is_empty() || still => 1.0,
            Some(_) => (self.come + step / COMING).min(1.0),
        };
        if self.come < 1.0 {
            plan.stands_in(self.come * self.come * (3.0 - 2.0 * self.come));
        }
        self.fx.is_some() && self.come < 1.0
    }

    /// Makes the pictures that what is in the plan looks through, and tells the graphics card of
    /// each piece. True while any of that moves by itself.
    fn prepare(&mut self, f: &mut Frame<'_, Tint>, plan: &mut Plan, stage: &Stage, moment: &Moment, light: Option<band::Lamp>, dusk: [f32; 4]) -> bool {
        let Cache { fit: gpu::Fit { formats, linear, .. }, fx, frost, clear, panes, pills, bands, meshes, coins, crystals, glosses, tiles, playheads, halos, sounds, flips, drops, glimpse, .. } = self;
        let (device, queue, pipelines, linear) = (f.device, f.queue, f.pipeline_cache(), *linear);
        let Moment { visible, still, alive, ref scene, .. } = *moment;
        let (step, mut moving) = (moment.step as f32, false);
        let window = frost::Window { size: plan.layers.window, scale: plan.scale };
        if let Some(fx) = fx {
            fx.prepare_with_encoder(device, queue, f.encoder, &plan.layers.frame(), &plan.layers.slots);
        }

        // The background as the glass on it is given it: blurred only when something wants it so.
        let mut work = frost::Work { device, queue, encoder: f.encoder, cache: pipelines.as_ref() };
        meshes.prepare(&mut work, window, linear, &plan.meshes);
        if let Some(gradient) = plan.gradient {
            moving |= frost.mesh(&mut work, window, (linear, *formats), gradient, meshes, step) && visible;
        }
        let background = match plan.ground {
            Some(Ground::Live(kind)) => stage.picture(kind).map(|(view, version, _)| (kind, version, view.clone())),
            Some(Ground::Mesh) => frost.gradient().map(|(view, drawn, _)| (Backdrop::Gradient, drawn, view.clone())),
            None => None,
        };
        let state: &State = &f.rt.state;
        let playing = state.cover().and_then(|art| Some((art, state.art.held(art)?)));
        moving |= frost.deepen(&mut work, linear, &plan.pages, playing, step, still) && visible;
        moving |= bands.prepare(&mut work, window, linear, &plan.bands, scene.phase, &state.art, meshes) && alive;
        glosses.prepare(&mut work, window, linear, &plan.glosses, bands);
        moving |= tiles.prepare(&mut work, window, linear, &plan.tiles, light, scene.phase, &state.art, meshes) && alive;
        // Where the song is right now, unless its caret is on its way there.
        let caret = plan.lines.iter().find(|line| !matches!(line.of, Of::Sample(..))).and_then(|line| {
            let [x, y, w, h] = f.rt.presented(playhead::CARET)?.0.map(|side| side * plan.scale);
            let place = |share: f32| line.rect[0] + share * line.rect[2] - w / 2.0;
            Some([state.bar.progress.caret(&state.player, moment.now).map_or(x, place), y, w, h])
        });
        let song = playhead::Song {
            relief: &state.relief,
            uri: state.player.track.as_ref().map(|track| track.uri.as_str()),
            length_ms: state.player.duration_ms(),
            caret,
            heard: &moment.heard,
            alive,
            palette: scene.palette,
            step,
            still,
        };
        moving |= playheads.prepare(&mut work, window, linear, &plan.lines, &song) && visible;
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
        let last = plan.leaving.and_then(|last| Some((pictured(last)?, 1.0 - moment.come))).filter(|(_, left)| *left > 0.0);
        // The gradient is dark enough for words on clear glass as it is.
        let lit = plan.ground.filter(|ground| !plan.clears.is_empty() && (last.is_some() || matches!(ground, Ground::Live(_))));
        let seen = match lit.and_then(pictured) {
            Some(picture) => Some(clear.through(&mut work, window, picture, last, dusk, &plan.clears).clone()),
            None => {
                clear.rest();
                background.as_ref().map(|(.., view)| view.clone())
            }
        };
        // The blurred picture goes from one background to the next by itself. The sharp one has only the next in it.
        let come = last.map_or(1.0, |(_, left)| 1.0 - left);
        // A page has the window darken what is live, and not the gradient: so do they, for as much as there is of each.
        let [r, g, b, dark] = dusk;
        let dusk = [r, g, b, dark * (1.0 - moment.gradient)];
        pills.prepare(&mut work, window, linear, dusk, &plan.pills, |on| {
            let (sharp, soft) = (background.as_ref().map(|(.., view)| view), frost.background());
            match on {
                pill::Ground::Background => Some(pill::Through { soft: soft?, sharp: (sharp?, come) }),
                pill::Ground::Pane { .. } => frost.sheer().map(|soft| pill::Through { soft, sharp: (soft, 0.0) }),
                pill::Ground::Drawn => None,
            }
        });
        panes.prepare(&mut work, window, linear, &plan.panes);
        coins.prepare(&mut work, window, linear, &plan.coins, scene.phase);
        let coin = moment.coin.as_ref().zip(plan.coin).map(|(coin, (rect, clip))| (coin, rect, clip));
        if let Some((coin, ..)) = coin {
            let wide = flip::wide(coin);
            for halo in &mut plan.halos {
                halo.wide = wide;
                halo.strength *= 0.55 + 0.45 * wide;
            }
        }
        let place = moment.row.map(|row| Row { rect: row.map(|side| side * plan.scale), radius: 10.0 * moment.unit * plan.scale, unit: moment.unit * plan.scale });
        drops.prepare(&mut work, window, linear, &state.sheds.drops(), place);
        flips.prepare(&mut work, window, linear, coin, scene.palette[2], &state.art);
        for halo in &mut plan.halos {
            halo.side = state.meter.side();
        }
        halos.prepare(&mut work, window, linear, &plan.halos, scene.rim().map(|color| color.0), scene.phase * halo::ROUNDS);
        sounds.prepare(&mut work, window, linear, &plan.sounds, state.meter.bars());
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
                Some(MISTED) => frost.background(),
                Some(SHEER) => frost.sheer(),
                Some(EDGED) => Some(&*glimpse),
                _ => None,
            };
            if let Some((picture, fx)) = picture.zip(fx.as_mut()) {
                fx.set_layer_backdrop(device, picture, layer);
            }
        }
        moving
    }

    /// Draws the window, `step` seconds after the last time, and at each slot in it what the
    /// plan has for it. True while some of its glass still changes by itself.
    fn draw(&mut self, f: &mut Frame<'_, Tint>, plan: &Plan, stage: &Stage, step: f32, still: bool) -> bool {
        let Cache { fit: gpu::Fit { linear, .. }, fx, frost, panes, pills, bands, meshes, coins, crystals, glosses, tiles, playheads, halos, sounds, flips, drops, .. } = self;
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
                        if let (Piece::Layer(layer), Some(fx)) = (piece, fx.as_mut()) {
                            fx.blur_backdrop(device, queue, encoder, drawn, layer);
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
                    match (behind, piece, fx.as_mut()) {
                        (Some(behind), Piece::Layer(layer), Some(fx)) => fx.set_layer_backdrop(device, behind, layer),
                        (Some(behind), Piece::Pane(number), _) => panes.look(device, number, behind),
                        _ => {}
                    }
                }
                EffectPhase::Draw(pass) => match piece {
                    Piece::Layer(layer) => {
                        if let Some(Some(film)) = plan.films.get(layer) {
                            panes.draw(pass, site.format, site.origin, *film);
                        }
                        if let Some(fx) = &*fx {
                            fx.draw_layer_in(pass, site.format, site.origin, layer);
                        }
                    }
                    Piece::Ground => lay(pass, &|pass| frost.fill(pass, site.format, site.origin)),
                    Piece::Mesh(number) => meshes.draw(pass, site.format, site.origin, number),
                    Piece::Pane(number) => panes.draw(pass, site.format, site.origin, number),
                    Piece::Pill(number) => pills.draw(pass, site.format, site.origin, number),
                    Piece::Depth(page) => frost.lay(pass, site.format, site.origin, page),
                    Piece::Band(number) => bands.draw(pass, site.format, site.origin, number),
                    Piece::Coin(number) => coins.draw(pass, site.format, site.origin, number),
                    Piece::Crystal(number) => crystals.draw(pass, site.format, site.origin, number),
                    Piece::Gloss(number) => glosses.draw(pass, site.format, site.origin, number),
                    Piece::Line(number) => playheads.draw(pass, site.format, site.origin, number),
                    Piece::Halo(number) => halos.draw(pass, site.format, site.origin, number),
                    Piece::Bars(number) => sounds.draw(pass, site.format, site.origin, number),
                    Piece::Ribs(number) => tiles.draw(pass, site.format, site.origin, number),
                    Piece::Flip => flips.draw(pass, site.format, site.origin),
                    Piece::Shed => drops.draw(pass, site.format, site.origin),
                },
            }
        });
        frost.done(plan.gradient.is_some())
    }

    /// Lets go of what a window nobody sees doesn't need.
    fn rest(&mut self) {
        self.clear.rest();
        self.crystals.rest();
        self.pills.rest();
        self.playheads.rest();
    }

    /// And of what it has read of Rune's: the copy of the whole window.
    fn forget(&mut self) {
        self.frost.rest();
        // `rune-fx` keeps what the layers of the last two frames looked at.
        let ((device, queue), nothing) = (&self.on, Layers { window: [1, 1], ..Layers::default() });
        if let Some(fx) = &mut self.fx {
            (0..2).for_each(|_| _ = fx.prepare(device, queue, &nothing.frame()));
        }
    }
}

/// What the materials are drawn with, and what is behind the window, on their way on a thread.
struct Warming {
    fit: gpu::Fit,
    thread: Option<JoinHandle<(Cache, Option<backdrop::Gpu>)>>,
}

impl Warming {
    /// `behind` is the live background that fills the window. `None` when there is no thread to be had.
    fn start(card: gpu::Card, opens: Opens, behind: Option<usize>) -> Option<Warming> {
        let fit = card.fit;
        let make = move || {
            thread::scope(|threads| {
                let behind = behind.map(|kind| threads.spawn({ let card = &card; move || backdrop::Gpu::ready(card, kind) }));
                let cache = card.handing(|encoder| Cache::new(&card, encoder, opens));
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
    let flat = flat(f);
    draw_plates(f, &flat, target);
}

/// What the window paints, with those plates in it.
fn flat(f: &mut Frame<'_, Tint>) -> Vec<Instance> {
    f.rt.paint_buffers_mut().instances.iter().map(|one| one.effect_fallback_rect().unwrap_or(*one)).collect()
}

fn draw_plates(f: &mut Frame<'_, Tint>, flat: &[Instance], target: &rune_gpu::TextureView) {
    let clear = f.rt.clear_color();
    f.prepare_ui_lists(&[flat]);
    f.ui.draw(f.encoder, target, clear);
}

/// The window as it would be without its materials, which come out from under it.
struct Dawn {
    canvas: Canvas,
    picture: rune_gpu::BindGroup,
    /// What was painted in it, and how far Rune had moved that: the bytes the graphics card was given.
    painted: Vec<u8>,
    /// Seconds of it left.
    left: f32,
}

impl Dawn {
    const LONG: f32 = 0.35;

    fn new(f: &mut Frame<'_, Tint>, whole: &Blit) -> Dawn {
        let canvas = Canvas::new(f.device, "dawn", [f.size.0, f.size.1], f.format);
        let picture = whole.picture(f.device, &canvas.view);
        let mut dawn = Dawn { canvas, picture, painted: Vec::new(), left: Dawn::LONG };
        dawn.follow(f);
        dawn
    }

    /// Goes with whatever changes in the window meanwhile. Spotify says which song plays about then: the name
    /// there was stood at its place in this picture for as long as it was leaving in the window under it.
    fn follow(&mut self, f: &mut Frame<'_, Tint>) {
        let flat = flat(f);
        let painted = [bytemuck::cast_slice::<_, u8>(&flat), bytemuck::cast_slice(f.rt.spatial_nodes())].concat();
        if painted != self.painted {
            draw_plates(f, &flat, &self.canvas.view);
            self.painted = painted;
        }
    }

    /// Lays what is left of it over the window, and `step` less with the next picture.
    fn lay(&mut self, f: &mut Frame<'_, Tint>, whole: &mut Blit, step: f32) {
        let size = self.canvas.size;
        let (window, left) = (size.map(|side| side as f32), self.left / Dawn::LONG);
        let strength = left * left * (3.0 - 2.0 * left);
        let place = Place { rect: [0.0, 0.0, window[0], window[1]], window, radius: 0.0, strength, grain: 0.0, dusk: [0.0; 4] };
        whole.set_window(window);
        let buffer = whole.slot(f.device, 0).clone();
        f.write_buffer(&buffer, 0, bytemuck::cast_slice(&place.floats(size, false)));
        whole.draw(&mut gpu::onto(f.encoder, f.target), f.format, [0.0; 2], 0, &self.picture);
        self.left -= step;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::render::OFFSCREEN_FORMAT;

    const SCENE: Scene = Scene { phase: 0.0, waiting: 0.5, palette: OWN_PALETTE };

    /// A shader for each kind of layer and each of the two formats, and none left for whatever is then drawn.
    #[test]
    fn everything_rune_fx_draws_for_a_page_has_its_shader_before_that_page_is_there() {
        let Some(chip) = rune::render::Gpu::test_headless() else { return };
        let fit = gpu::Fit { formats: [OFFSCREEN_FORMAT, rune_gpu::TextureFormat::Rgba16Float], ..gpu::Card::testing(&chip).fit };
        let card = gpu::Card { fit, ..gpu::Card::testing(&chip) };
        assert!(shaded(&card, 1, &|| true).is_none(), "nobody waits for it any more");
        for together in [1, 3] {
            let mut fx = shaded(&card, together, &|| false).expect("somebody waits for it");
            let made = fx.compiled_pipeline_count();
            assert_eq!(made, 6, "{together} at a time");
            let (shape, merged) = (Shape::rounded(20.0, 20.0, 200.0, 40.0, 20.0), Shape::rounded(60.0, 18.0, 60.0, 44.0, 22.0));
            let slot = |kind, variant, data, second| layer(kind, variant, data, shape, 40.0, second, &SCENE).expect("a layer");
            let wave = DistortParams::Shockwave { at: [90.0, 40.0], reach: 900.0, width: 70.0, amount: 7.0, chroma: 0.5, t0: 0.0, duration: 1.0 };
            let layers = [
                slot(GLASS, EDGED, [2.0, 0.35, 0.9, 48.0], Some(merged)),
                slot(GLASS, MISTED, [0.0, 0.35, 0.9, 48.0], None),
                slot(GLASS, FROSTED, [0.0, 0.35, 0.9, 48.0], None),
                slot(GLASS, SHEER, [0.0, 0.35, 0.9, 48.0], None),
                slot(GLOW, 0, [0x56aaff as f32, 1.0, 14.0, 0.0], None),
                slot(GLOW, 0, [-1.0, 1.0, 14.0, 0.0], None),
                slot(PULSE, 0, [0.0, 0x56aaff as f32, 2.4, 34.0], None),
                Fx::distort(wave).on(shape).at(0.4),
            ];
            let size = [320, 120];
            let stats = fx.prepare(&card.device, &card.queue, &FxFrame { viewport: size, scale: 1.0, layers: &layers, backdrop: None, sources: &[] });
            assert_eq!(stats.drawn as usize, layers.len(), "all of them are seen");
            for format in card.fit.formats {
                let canvas = Canvas::new(&card.device, "page", size, format);
                card.handing(|encoder| {
                    let mut pass = gpu::begin(encoder, &canvas.view, rune_gpu::LoadOp::Clear(rune_gpu::Color::BLACK));
                    (0..layers.len()).for_each(|layer| fx.draw_layer_in(&mut pass, format, [0.0; 2], layer));
                });
            }
            assert_eq!(fx.compiled_pipeline_count(), made, "another shader was made as they were drawn");
        }
    }

    /// Whoever saw a page without the light at its edges sees it come, a little with each picture. For everybody else, and
    /// with motion off, it is there.
    #[test]
    fn what_rune_fx_draws_comes_in_a_little_at_a_time() {
        let Some(chip) = rune::render::Gpu::test_headless() else { return };
        let card = gpu::Card::testing(&chip);
        let opens = Opens { line: Of::Song(Default::default()), heading: Behind::default(), first: First::ALL };
        let mut cache = card.handing(|encoder| Cache::new(&card, encoder, opens));
        let seen = |cache: &mut Cache, lit: bool, still: bool| {
            let mut plan = Plan::default();
            if lit {
                plan.layers.made.push(layer(PULSE, 0, [0.0, 0.0, 1.0, 1.0], Shape::rounded(0.0, 0.0, 200.0, 40.0, 20.0), 40.0, None, &SCENE).expect("a layer"));
                plan.glass.push(None);
            }
            let goes_on = cache.comes(&mut plan, 1.0 / 60.0, still);
            (plan.layers.made.first().map_or(1.0, |layer| layer.opacity), goes_on)
        };
        assert_eq!(seen(&mut cache, true, false), (1.0, false), "the window opened with it");
        let fx = cache.fx.take();
        for _ in 0..3 {
            assert_eq!(seen(&mut cache, true, false), (0.0, false), "its shaders aren't there");
        }
        cache.fx = fx;
        let (mut last, mut pictures) = (0.0, 0);
        loop {
            let (now, goes_on) = seen(&mut cache, true, false);
            assert!(now > last && now - last < 0.1, "from {last} to {now} in one picture");
            (last, pictures) = (now, pictures + 1);
            if !goes_on {
                break;
            }
        }
        assert!(last == 1.0 && (16..=18).contains(&pictures), "{last} after {pictures} pictures");
        for (lit, still, why) in [(true, true, "motion is off"), (false, false, "there is none on the page")] {
            cache.come = 0.0;
            assert_eq!(seen(&mut cache, lit, still), (1.0, false), "{why}");
            assert_eq!(seen(&mut cache, true, false), (1.0, false), "{why}, and it was there before");
        }
    }

    /// However far the glass has come out of the pane that stands in for it, the two let as much light through as the
    /// glass does alone.
    #[test]
    fn glass_that_comes_is_never_lighter_or_darker_than_it_will_be() {
        let film = Pane { rect: [0.0, 0.0, 200.0, 40.0], radius: 20.0, clip: [0.0, 0.0, 320.0, 120.0], cut: 0.0, color: veil(), veil: 0.35, film: true, shadow: pane::SHADOW };
        for come in [0.0, 0.1, 0.5, 0.9, 1.0] {
            let mut plan = Plan::default();
            // A light comes and goes by itself.
            for (kind, glass) in [(GLASS, Some((EDGED, film))), (PULSE, None)] {
                plan.layers.made.push(layer(kind, EDGED, [0.0, 0.35, 0.9, 48.0], Shape::rounded(0.0, 0.0, 200.0, 40.0, 20.0), 40.0, None, &SCENE).expect("a layer"));
                plan.glass.push(glass);
            }
            plan.stands_in(come);
            assert_eq!((plan.films.as_slice(), plan.panes.len(), plan.through.as_slice()), (&[Some(0), None][..], 1, &[EDGED][..]));
            assert!(plan.layers.made.iter().all(|layer| layer.opacity == come));
            for (part, whole) in [(plan.panes[0].veil, film.veil), (plan.panes[0].shadow, film.shadow)] {
                let through = (1.0 - part) * (1.0 - whole * come);
                assert!((through - (1.0 - whole)).abs() < 0.02, "at {come} it lets {through} through, and {} by itself", 1.0 - whole);
            }
        }
    }
}
