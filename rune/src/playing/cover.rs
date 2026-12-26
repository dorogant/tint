//! The cover on Now Playing (`CoverStage`, `DiscCover` and `FloatingCover` on the
//! Mac): a disc with the cover's own light round its rim, or a card that sways
//! in perspective over its reflection. A click on it opens how it is shown, and
//! the visualizer's settings with it.

use crate::app::{State, Tint};
use crate::components;
use crate::form::group;
use crate::fx;
use crate::icons::TUNE;
use crate::model::{ARRIVES, ArtId};
use crate::navigation::Surface;
use crate::preferences::looks;
use crate::settings::CoverShape;
use crate::theme::{BLACK, WHITE, smooth};
use crate::transport::Playback;
use crate::visualizer::{self, RING};
use crate::words::t;
use rune::{Align, Curve, Easing, El, Live, Pixels, Side, Spring, Transition, Tx, WakeKey, el};
use std::cell::Cell;
use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;

/// The id the cover carries in the bar and on Now Playing. It is one thing in two
/// layouts, so Rune flies it from one to the other when the surface changes.
const COVER: &str = "playing-cover";

/// Marks `picture` as the playing cover, wherever a page draws it. With motion
/// off nothing is marked, and the pages simply swap.
pub(crate) fn flying(app: &Tint, picture: El) -> El {
    if app.still.get() { picture } else { picture.matched(COVER).matched_motion(smooth()) }
}

/// How far the card has swayed, and the two values the view binds to it. The
/// compositor moves it on once a frame while a song plays, so a sway builds no view.
pub(crate) struct Sway {
    /// Seconds it has swayed for. It stops with the song and goes on from there.
    clock: Cell<f64>,
    turn: Live<f32>,
    /// Where along the card the middle of the light on it is, in points.
    glare: Live<[f32; 2]>,
    /// The card's side, as last built.
    side: Cell<f32>,
    /// It has swayed on since it was last shown.
    unseen: Cell<bool>,
    /// How large the cover stands. Another song's dips and springs back as it arrives.
    dip: Live<f32>,
    /// When it is let go of, on the app clock.
    up: Cell<Option<f64>>,
}

impl Default for Sway {
    fn default() -> Sway {
        Sway {
            clock: Cell::new(0.0),
            turn: Live::new(REST),
            glare: Live::new([0.0; 2]),
            side: Cell::new(0.0),
            unseen: Cell::default(),
            dip: Live::new(1.0),
            up: Cell::default(),
        }
    }
}

/// The card turns this far to each side, in radians (about 19°).
const SWING: f32 = 0.34;
/// Where the card stands when it doesn't sway, and where a sway starts (12°).
const REST: f32 = -0.21;
/// One sway there and back, in seconds.
const PERIOD: f64 = 11.4;

impl Sway {
    /// The turn after `seconds` of swaying: a sine that starts from the resting
    /// turn, so switching it on never jumps.
    fn turned(seconds: f64) -> f32 {
        let turns = ((seconds / PERIOD) % 1.0) as f32;
        SWING * (TAU * turns + (REST / SWING).asin()).sin()
    }

    /// Moves on by `dt` seconds.
    pub(crate) fn step(&self, dt: f64) {
        self.clock.set(self.clock.get() + dt);
        self.unseen.set(true);
    }

    /// How far the card is turned now, in radians.
    pub(crate) fn turn(&self) -> f32 {
        self.turn.get()
    }

    /// Turns the card to where it has got, which asks for a picture of the window.
    pub(crate) fn show(&self) {
        if self.unseen.take() {
            self.stand(Self::turned(self.clock.get()));
        }
    }

    /// Dips for `another` song's cover, and springs back. Neither builds a view.
    pub(crate) fn follow(&self, another: bool, now: f64, tx: &mut Tx) {
        if another {
            self.dip.set(DIP);
            self.up.set(Some(now + DOWN));
            tx.wake_at_key(WAKE, now + DOWN);
        } else if self.up.get().is_some_and(|up| now >= up) {
            self.up.set(None);
            self.dip.set(1.0);
        }
    }

    fn stand(&self, turn: f32) {
        self.turn.set(turn);
        // The lamp hangs to the upper left, so a card that faces the listener has
        // its light left of the middle. A mirror throws a reflection toward the
        // edge it turns nearer: the light runs off the left at one end of the
        // swing and reaches the right edge at the other.
        self.glare.set([self.side.get() * (0.3 - 0.6 * turn / SWING), 0.0]);
    }
}

/// Whose cover the player shows and takes its colours from (`CoverAppearance` on the Mac), which
/// `State::cover` and `State::colours` read. Another song's is only asked for as the song begins,
/// and the last one's stays until it has come: the big cover would be an empty square for as long
/// as that takes, and everything lit by it would turn to Tint's own blue and back.
#[derive(Default)]
pub(crate) struct Stands {
    /// The last cover that was there to be drawn, and the last whose colours were known.
    pub cover: Option<ArtId>,
    pub colours: Option<ArtId>,
    /// The playing song's cover while something of it is missing, and when to stop waiting.
    waits: Option<(ArtId, f64)>,
    /// The song the cover was last there for, and which of the player's songs that was.
    song: Option<String>,
    generation: u64,
    /// When a cover last took another's place, on the app clock.
    turned: Option<f64>,
    /// How large it was last drawn, in points.
    side: Cell<f32>,
}

/// How long another song goes under the last one's cover, in seconds. One that hasn't come by then
/// isn't to be had, or not soon enough to go on showing a wrong one.
const PATIENCE: f64 = 4.0;
const WAIT_WAKE: WakeKey = WakeKey::new(0x7469_6e74_000c);

/// Notes at every poll what has come of the playing song's cover. True when the last one's is let
/// go of without it, which the views have to be built for.
pub(crate) fn follow(app: &mut State, now: f64, tx: &mut Tx) -> bool {
    let (mut another, mut over, mut next) = (false, false, None);
    let last = app.stands.cover.clone();
    let stands = &mut app.stands;
    if let Some(playing) = app.player.track.as_ref().and_then(|track| track.art.as_ref()) {
        let (held, read) = (app.art.held(playing).is_some(), app.art.palette(playing).is_some());
        if held && stands.cover.as_ref() != Some(playing) {
            another = stands.cover.replace(playing.clone()).is_some();
            stands.turned = another.then_some(now);
        }
        // Songs of one album wear one cover, and the disc turns over for each of them all the same.
        let song = app.player.track.as_ref().map(|track| &track.uri);
        if held && stands.song.as_ref() != song {
            // Its address may be found out in the middle of a song (YouTube Music), which is no other for it.
            let same = std::mem::replace(&mut stands.generation, app.player.generation) == app.player.generation;
            next = stands.song.replace(song.cloned().unwrap_or_default()).and(last).filter(|_| !same).map(|last| (last, playing.clone()));
        }
        if read && stands.colours.as_ref() != Some(playing) {
            stands.colours = Some(playing.clone());
        }
        match &stands.waits {
            _ if held && read => {
                if stands.waits.take().is_some() {
                    tx.cancel_wake(WAIT_WAKE);
                }
            }
            Some((awaited, until)) if awaited == playing => {
                if now >= *until {
                    over |= !held && stands.cover.take().is_some();
                    over |= !read && stands.colours.take().is_some();
                }
            }
            _ => {
                stands.waits = Some((playing.clone(), now + PATIENCE));
                // Only what is another's has to be let go of.
                if [&stands.cover, &stands.colours].into_iter().flatten().any(|last| last != playing) {
                    tx.wake_at_key(WAIT_WAKE, now + PATIENCE);
                }
                // No view asks for it with the window out of sight, or on a page that shows no cover.
                app.art.ask(playing, stands.side.get().max(48.0));
            }
        }
    } else {
        (stands.cover, stands.colours, stands.waits) = (None, None, None);
    }
    if another || over {
        tx.animated();
    }
    let watched = app.nav.surface() == Surface::NowPlaying && !app.still.get();
    // Without the compositor nothing would move them on.
    let able = app.turn.is_able();
    let mut dealt = false;
    match next.filter(|_| watched && able) {
        Some((last, next)) if app.settings.cover == CoverShape::Disc => {
            app.turn.flip(&last, &next, now);
            app.meter.falls();
        }
        Some((last, next)) => dealt = app.deal.deal(&last, &next, app.turn.is_back(now), app.sway.turn()),
        None => {}
    }
    app.sway.follow(another && watched && !able, now, tx);
    if dealt {
        tx.animated();
    }
    over | dealt | app.deal.is_over(watched && app.visible, tx)
}

/// Where a new cover is headed as it dips, in shares of its size, and for how many seconds. The
/// spring has it half the way there by then, which is the Mac's 3%.
const DIP: f32 = 0.945;
const DOWN: f64 = 0.1;
const WAKE: WakeKey = WakeKey::new(0x7469_6e74_000b);

/// The reflection's room under the card, as a share of the cover's size.
pub(super) const FOOT: f32 = 0.16;
/// The card's side as a share of the cover's size. The rest is room for the
/// near edge, which perspective draws about 6% taller than the card.
pub(super) const INSET: f32 = 0.9;

/// The room a disc with no ring round it has for its light, as a share of its size like `RING`.
const LIGHT: f32 = 1.16;

/// What stands round the cover, as shares of its size: how wide the whole is, and
/// the room under it.
pub(super) fn room(app: &Tint) -> (f32, f32) {
    let card = app.settings.cover == CoverShape::Card;
    match visualizer::shown(app, card) {
        _ if card => (1.0, FOOT),
        (true, _) => (RING, 0.0),
        _ => (LIGHT, 0.0),
    }
}

/// The playing cover `size` across with the ring round it or its reflection
/// under it, in the room `room` says it takes.
pub(super) fn stand(app: &Tint, size: f32, still: bool) -> El {
    let s = app.scale();
    let card = app.settings.cover == CoverShape::Card;
    let (ringed, _) = visualizer::shown(app, card);
    let (ring, foot) = room(app);
    let (width, height) = (size * ring, size * (ring + foot));
    let at = (width - size) / 2.0;
    // Everything round the picture: the light and the ring. The picture flies up
    // from the bar, and they swell into place once it has landed.
    let mut round = el().key("stage-ring").absolute(0.0, 0.0).size(width, width).a11y_hidden();
    if !still {
        round = round.transition(Transition::scale(0.9).combined(Transition::opacity())).enter_delay(0.34);
    }
    if card {
        // What the card stands on is dark under it.
        round = round.child(
            el().absolute(size * -0.025, size * 0.1)
                .size(size * 1.05, size * 0.92)
                .radial_gradient([0.5, 0.5], size * 0.52, [(0.0, BLACK.alpha(0.4)), (1.0, BLACK.alpha(0.0))]),
        );
    } else if app.player.track.is_some() {
        // The cover's colours travel round the disc while the song sounds. Paused,
        // the light stays where it stopped, turned low.
        let sounding = app.player.transport.playback == Playback::Playing;
        let light = fx::aura(0.9, s.px(9.0)).key("stage-aura").absolute(at, at).size(size, size).radius(size / 2.0);
        round = round.child(light.opacity(if sounding { 1.0 } else { 0.3 }));
    }
    if ringed {
        round = round.child(visualizer::ring(app, size).absolute(0.0, 0.0));
    }

    let picture = if card { self::card(app, size, still) } else { disc(app, size) };
    // It turns over in the place of the disc, which is out of sight for as long.
    let coin = (!card && !still).then(|| fx::flip().absolute(0.0, 0.0).size(size, size));
    let picture = if coin.is_some() { el().size(size, size).live_opacity(&app.turn.disc).child(picture) } else { picture };
    let place = el().key("cover").absolute(at, at).size(size, size * (1.0 + foot)).radius(if card { 0.0 } else { size / 2.0 });
    // All of it dips together: a cover that drew back by itself would leave a gap inside its light.
    let stage = dipping(app, el().key("stage-visual").size(width, height).child(round));
    if app.away() {
        return stage.child(place.child(picture).children(coin));
    }
    let open = app.toolbar.cover;
    let name = t("Cover and visualizer");
    let side = s.px(30.0);
    // Under the pointer: this can be pressed, and what for.
    let badge = el()
        .key("cover-badge")
        .size(side, side)
        .radius(side / 2.0)
        .center()
        .fill(BLACK.alpha(0.5))
        .border(1.0, WHITE.alpha(0.16))
        .absolute((size - side) / 2.0, size * 0.91 - side)
        .group_opacity(0.0, if open { 0.0 } else { 1.0 })
        .child(s.symbol(&TUNE, 15.0, 0.95));
    let mut press = place
        .role("button")
        .label(name)
        .focusable(true)
        .expanded(open)
        // With the sheet of playlists open a press here closes that and no more, as on a tool of the toolbar.
        .modal_exempt(app.toolbar.is_open())
        .hover_group_pointer()
        .on_press(|app: &mut Tint| app.toolbar.cover ^= true)
        .child(picture)
        .children(coin)
        .child(badge);
    if !open {
        // Over the badge, on the cover itself: under the cover is the song's name.
        press = press.help(name).help_anchor("cover-badge").help_above();
    }
    if !still {
        press = press.hover_scale(1.02).press_scale(0.985);
    }
    stage.child(press)
}

/// What dips as another song's cover arrives on it.
fn dipping(app: &Tint, stage: El) -> El {
    if app.still.get() { stage } else { stage.live_scale(app.sway.dip.smooth(Spring::new(0.35, 0.15))) }
}

/// The playing cover itself, in the corner of the box it is put in. It is keyed by
/// song (and by `place`, for a page that draws it twice), so another's fades over it
/// once that is there.
pub(crate) fn picture(app: &Tint, place: &str, side: f32, radius: f32) -> El {
    let art = app.cover();
    app.stands.side.set(side);
    if let Some(playing) = app.player.track.as_ref().and_then(|track| track.art.as_ref()).filter(|playing| art != Some(playing)) {
        app.art.ask(playing, side);
    }
    pictured(app, art, place, side, radius)
}

fn pictured(app: &Tint, art: Option<&ArtId>, place: &str, side: f32, radius: f32) -> El {
    let name = art.map_or("none", |art| &*art.0);
    let another = app.stands.turned.is_some_and(|turned| app.now - turned < ARRIVES);
    // The next one is there at once and the last one fades away over it: with both of them half
    // seen the page would show through the two.
    let turn = Transition::asymmetric(Transition::identity(), Transition::opacity());
    components::covering(app, art, side, radius, another)
        .key(format!("{place}-{name}"))
        .absolute(0.0, 0.0)
        .transition(turn)
        .transition_motion(Curve::tween(0.01, Easing::LINEAR), Curve::tween(0.35, Easing::LINEAR))
}

/// Keyed for the live backgrounds: this is where a kick lands. It throws no shadow: what cuts it to its round would
/// cut that off as well, and Rune works it out all the same.
fn disc(app: &Tint, size: f32) -> El {
    let radius = size / 2.0;
    let disc = el().key("disc").size(size, size).radius(radius);
    // Cut to its round by the frame that flies, as the bar's is, and not by the picture in it.
    flying(app, disc.clip_rounded(radius).child(picture(app, "disc", size, 0.0)))
}

/// The light on the card leans this far from upright (20°), and is this many cards wide along a row.
const LEAN: f32 = PI / 9.0;
const WIDE: f32 = 1.2;

/// How much of the light there is `across` and `down` it, both from 0 to 1: a bell from 20% white in
/// the middle to nothing at its sides. Any line or hard edge in it read as a stripe painted on the cover.
fn light(across: f32, down: f32) -> f32 {
    let from_middle = (across - 0.5) * (WIDE + LEAN.tan()) + (down - 0.5) * LEAN.tan();
    let at = from_middle / (WIDE / 2.0);
    let side = ((1.0 - at.abs()) / 0.2).clamp(0.0, 1.0);
    0.2 * (-(at / 0.45) * (at / 0.45)).exp() * side
}

/// That light as a picture, for every size of card. As a gradient of thirteen stops Rune drew twelve
/// layers of it over each other, each as large as the light: a quarter of what Now Playing cost an M3.
fn wash() -> &'static Pixels {
    static WASH: OnceLock<Pixels> = OnceLock::new();
    WASH.get_or_init(|| {
        const SIZE: [u32; 2] = [200, 128];
        let place = |at: u32, side: usize| (at as f32 + 0.5) / SIZE[side] as f32;
        let texel = |y: u32, x: u32| [255, 255, 255, (light(place(x, 0), place(y, 1)) * 255.0).round() as u8];
        Pixels::from_rgba(SIZE[0], SIZE[1], (0..SIZE[1]).flat_map(|y| (0..SIZE[0]).flat_map(move |x| texel(y, x))).collect())
    })
}

/// The cover as a card over its own reflection, `size` across with the room at
/// its sides. The card and the reflection turn as one, about the card's middle.
fn card(app: &Tint, size: f32, still: bool) -> El {
    let side = (size * INSET).round();
    let corner = side * 0.085;
    let (sway, deal) = (&app.sway, &app.deal);
    deal.built(size);
    sway.side.set(side);
    if still || !app.settings.cover_motion {
        sway.clock.set(0.0);
    }
    sway.stand(Sway::turned(sway.clock.get()));

    // Keyed by whose turn it is: a card that is dealt takes its picture along, and none of it fades on the next one.
    // Until one that comes back has landed, the last one is still what it lands on.
    let covered = deal.covered();
    let own = |place: &str| {
        let shown = picture(app, place, side, corner);
        let picture = covered.as_ref().map_or(shown, |last| pictured(app, Some(last), place, side, corner));
        el().key(format!("lies-{}", deal.number())).size(side, side).mount_whole().transition(Transition::none()).child(picture)
    };
    let face = el()
        .key("card")
        .size(side, side)
        .radius(corner)
        .clip_rounded(corner)
        .child(own("card"))
        .child(glare(app, side))
        .children(deal.shadow(side, corner))
        .child(el().absolute(0.0, 0.0).size(side, side).radius(corner).border(1.0, WHITE.alpha(0.28)));
    let mirror = own("mirror");
    let face = flying(app, face).matched_in_place();
    el().size(size, size * (1.0 + FOOT)).child(deal.next(turning(size, &sway.turn, Some(deal.floor(mirror)), face)))
}

/// The light on the card, which wanders over it as it sways.
pub(super) fn glare(app: &Tint, side: f32) -> El {
    let across = side * (WIDE + LEAN.tan());
    el().absolute(-across / 2.0, 0.0).size(across, side).pixels(wash()).live_offset(&app.sway.glare)
}

/// `face` turned by `turn` over the reflection of `mirror`, in the room of a cover `size` across.
pub(super) fn turning(size: f32, turn: &Live<f32>, mirror: Option<El>, face: El) -> El {
    let side = (size * INSET).round();
    // From the card's foot to the foot of the room under the cover.
    let below = (size * (1.0 + FOOT) - (size + side) / 2.0 - 1.0).max(1.0);
    // A third as bright where it meets the card, and gone at the foot.
    let mirror = mirror.map(|mirror| {
        el().absolute(0.0, side + 1.0)
            .size(side, below)
            .clip_y()
            .mask_linear(PI, [(0.0, 0.32), (1.0, 0.0)])
            .a11y_hidden()
            .child(el().size(side, side).absolute(0.0, 0.0).scale_xy(1.0, -1.0).child(mirror))
    });
    let tall = side + 1.0 + below;
    let inset = (size - side) / 2.0;
    let turned = el()
        .key("card-turn")
        .absolute(inset, inset)
        .size(side, tall)
        .origin(0.5, side / 2.0 / tall)
        // Near enough to read as depth, too far to distort the artwork.
        .perspective(side * 2.8)
        .live_rotate_y(turn)
        .children(mirror)
        .child(face);
    el().size(size, size * (1.0 + FOOT)).origin(0.5, 0.5 / (1.0 + FOOT)).child(turned)
}

/// The popover the cover opens (`CoverControls` on the Mac): the rows Settings has, at hand.
pub(crate) fn options(app: &Tint) -> El {
    let s = app.scale();
    let note = if app.settings.cover == CoverShape::Card { "The card keeps its visualizer below it." } else { "" };
    s.popover()
        .key("cover-panel")
        .role("dialog")
        .label(t("Cover and visualizer"))
        .w(s.px(404.0))
        .gap(s.px(12.0))
        .px(s.px(18.0))
        .py(s.px(16.0))
        .child(s.label(t("Cover and visualizer"), 18.0, 700.0, 1.0))
        .children(crate::visuals::unheard(app, "cover-unheard", false))
        .child(group(app, "", "", looks::cover(app)))
        .child(group(app, "", note, looks::drawing(app)))
        .anchored_fit("cover", Side::Right, Align::Center, s.px(12.0))
        .modal(true, |app: &mut Tint| app.toolbar.cover = false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{self, Backend, Intent};
    use crate::model::{Palette, Track};
    use rune::{Env, Runtime};

    /// Brings nothing by itself: a test does, as a poll would.
    struct Shelf;

    impl Backend for Shelf {
        fn send(&mut self, _: &mut State, _: Intent) {}
    }

    const FRAME: f64 = 1.0 / 60.0;

    fn song(name: &str) -> Track {
        Track {
            uri: format!("spotify:track:{name}"),
            name: name.into(),
            artists: Vec::new(),
            album: None,
            duration_ms: 240_000.0,
            explicit: false,
            art: Some(name.into()),
            playable: true,
        }
    }

    /// The cover of the song called `name`, and what it is lit by.
    fn comes(app: &mut State, name: &str, lead: u32) {
        app.art.insert(name.into(), Pixels::from_rgba(2, 2, vec![90; 16]));
        app.art.set_palette(name.into(), Palette { colors: [lead; 4], accent: lead, neutral: false });
    }

    /// How much of the disc's picture of `name` is seen, if it is there at all.
    fn seen(window: &Runtime<Tint>, name: &str) -> Option<f32> {
        window.presented(&format!("disc/disc-{name}")).map(|(_, seen)| seen)
    }

    /// The pixels across the disc takes.
    fn side(window: &Runtime<Tint>) -> u32 {
        window.presented("disc").map(|([.., side], _)| side.ceil() as u32).expect("the disc")
    }

    fn run(window: &mut Runtime<Tint>, seconds: f64) {
        for _ in 0..(seconds / FRAME).round() as usize {
            window.frame(FRAME);
        }
    }

    /// Now Playing, with the first of two songs on it.
    fn open() -> Runtime<Tint> {
        let window = app::window("test", || Tint::new(Shelf), &[]);
        let mut window = window.headless_runtime(app::SIZE, Env { system_dark: true, scale: 1.0 });
        window.update(|app, _| {
            app.settings.cover = CoverShape::Disc;
            app.player.track = Some(song("one"));
            comes(app, "one", 0xff8040);
            app.nav.show(Surface::NowPlaying);
        });
        run(&mut window, 1.0);
        assert_eq!(seen(&window, "one"), Some(1.0));
        window
    }

    #[test]
    fn the_last_cover_and_its_colours_stay_until_the_next_ones_have_come() {
        let mut window = open();
        window.state.art.take_wanted();
        window.update(|app, _| app.player.track = Some(song("two")));
        run(&mut window, 1.0);
        assert_eq!((seen(&window, "one"), seen(&window, "two")), (Some(1.0), None));
        assert_eq!(window.state.colours().map(|colours| colours.accent), Some(0xff8040));
        // The next one is asked for as large as it will be drawn.
        let side = side(&window);
        assert_eq!(window.state.art.take_wanted(), [("two".into(), side)]);

        // It is there at once, whole, under the last one that fades away. A row beside the disc has
        // waited for the same one, and that it comes over a well there is nothing to the disc.
        assert!(window.state.art.get(&"two".into(), 40.0).is_none());
        window.update(|app, _| comes(app, "two", 0x4080ff));
        let mut way = Vec::new();
        for _ in 0..30 {
            window.frame(FRAME);
            way.push((seen(&window, "one").unwrap_or(0.0), seen(&window, "two").unwrap_or(0.0)));
        }
        assert!(way[1..].iter().all(|(_, next)| *next == 1.0), "{way:?}");
        assert!(window.find("disc/disc-two/came-two").is_none());
        assert!(way.windows(2).all(|pair| pair[1].0 <= pair[0].0) && way.iter().any(|(last, _)| (0.3..0.7).contains(last)), "{way:?}");
        assert_eq!(way[29].0, 0.0);
        assert_eq!(window.state.colours().map(|colours| colours.accent), Some(0x4080ff));

        // The next song has none: the note is there at once.
        window.update(|app, _| app.player.track = Some(Track { art: None, ..song("three") }));
        run(&mut window, 0.5);
        assert_eq!((seen(&window, "two").unwrap_or(0.0), seen(&window, "none"), window.state.colours()), (0.0, Some(1.0), None));
    }

    #[test]
    fn a_cover_that_doesnt_come_isnt_waited_for_for_ever() {
        let mut window = open();
        window.update(|app, _| app.player.track = Some(song("two")));
        run(&mut window, PATIENCE - 0.5);
        assert_eq!((seen(&window, "one"), seen(&window, "two")), (Some(1.0), None));
        // The song after it has the whole time to itself.
        window.update(|app, _| app.player.track = Some(song("three")));
        run(&mut window, PATIENCE - 0.5);
        assert_eq!((seen(&window, "one"), seen(&window, "three")), (Some(1.0), None));
        run(&mut window, 1.0);
        assert_eq!((seen(&window, "one").unwrap_or(0.0), seen(&window, "three")), (0.0, Some(1.0)), "its note");
        assert!(window.state.colours().is_none());
        // It comes after all, and there is nothing but the note for it to come over.
        window.state.art.take_wanted();
        window.update(|app, _| comes(app, "three", 0x40ff80));
        window.frame(FRAME);
        let picture = "disc/disc-three/came-three";
        assert!(window.presented(picture).is_some_and(|(_, seen)| seen < 0.3));
        run(&mut window, 0.3);
        assert_eq!(window.presented(picture).map(|(_, seen)| seen), Some(1.0));
    }

    #[test]
    fn another_songs_cover_dips_as_it_comes_and_not_as_the_song_does() {
        let mut window = open();
        let least = |window: &mut Runtime<Tint>| {
            let poses = (0..40).map(|_| {
                window.frame(FRAME);
                window.presented_pose("stage-visual").expect("the stage").scale
            });
            poses.fold(1.0f32, f32::min)
        };
        window.update(|app, _| app.player.track = Some(song("two")));
        assert!(least(&mut window) > 0.999, "it is still the last one's");
        window.update(|app, _| comes(app, "two", 0x4080ff));
        assert!((0.95..0.985).contains(&least(&mut window)));
        // Another song of the same record shows the same cover.
        window.update(|app, _| app.player.track = Some(Track { art: Some("two".into()), ..song("three") }));
        assert!(least(&mut window) > 0.999);
    }

    /// YouTube Music's page doesn't always say which song it plays, and may say so in the middle of it.
    #[test]
    fn the_disc_turns_over_for_another_song_and_not_for_another_address_of_the_same() {
        let mut window = open();
        let mut turns = |uri: &str, generation: u64| {
            window.update(|app, tx| {
                app.turn.can(true);
                app.player.generation = generation;
                app.player.track = Some(Track { uri: uri.into(), ..song("one") });
                let now = app.now;
                follow(app, now, tx);
            });
            let turns = window.state.turn.step(0.0, true).is_some();
            window.state.turn.step(0.0, false);
            turns
        };
        assert!(turns("ytmusic:player:one", 1));
        assert!(turns("ytmusic:player:two", 2));
        assert!(!turns("ytmusic:track:two", 2));
        assert!(turns("ytmusic:track:three", 3));
    }

    #[test]
    fn a_song_that_begins_out_of_sight_has_its_cover_when_the_window_is_back() {
        let mut window = open();
        let side = side(&window);
        window.state.art.take_wanted();
        // No view is built for it, and it is asked for all the same, once.
        for asked in [vec![("two".into(), side)], Vec::new()] {
            window.update(|app, tx| {
                app.visible = false;
                app.player.track = Some(song("two"));
                let now = app.now;
                follow(app, now, tx);
            });
            assert_eq!(window.state.art.take_wanted(), asked);
        }
    }

    #[test]
    fn a_sway_starts_from_the_resting_turn_and_comes_back_to_it() {
        assert!((Sway::turned(0.0) - REST).abs() < 1e-5);
        assert!((Sway::turned(PERIOD) - REST).abs() < 1e-4);
        let turns: Vec<f32> = (0..=48).map(|step| Sway::turned(PERIOD * f64::from(step) / 48.0)).collect();
        let most = turns.iter().fold(0.0f32, |most, turn| most.max(turn.abs()));
        assert!((most - SWING).abs() < 0.002, "{most}");
        // Twenty-four frames a second is enough to see no step.
        assert!(turns.windows(2).all(|pair| (pair[1] - pair[0]).abs() < 0.05));
    }

    #[test]
    fn the_light_crosses_the_card_against_its_turn() {
        let sway = Sway::default();
        sway.side.set(200.0);
        sway.stand(SWING);
        assert_eq!(sway.glare.get()[0].round(), -60.0);
        sway.stand(-SWING);
        assert_eq!(sway.glare.get()[0].round(), 180.0);
        sway.stand(0.0);
        assert_eq!(sway.glare.get()[0].round(), 60.0);
    }

    #[test]
    fn the_light_has_no_edge() {
        // Along each row it rises to the same height and is gone before the side.
        for down in [0.0, 0.25, 0.5, 1.0] {
            let row: Vec<f32> = (0..=400).map(|step| light(step as f32 / 400.0, down)).collect();
            assert!((row.iter().copied().fold(0.0, f32::max) - 0.2).abs() < 1e-3 && row[0] < 1e-6 && row[400] < 1e-6);
            assert!(row.windows(2).all(|pair| (pair[1] - pair[0]).abs() < 0.005), "{down}");
        }
        assert_eq!(wash().size(), (200, 128));
    }
}
