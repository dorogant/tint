//! The seekable playhead with elapsed and remaining times (`ProgressBar`,
//! `ProgressTrack` and `ScrubReadout` on the Mac). In the bar it is a groove with
//! a ball of liquid metal for a thumb; on Now Playing it is the song's own line and
//! a caret on it (`wave.rs`). Both are one slider: the same scrub, keys and seeks.
//!
//! While a song plays no view is built for it, and nothing that is bound to a value moves
//! but the two times, once a second. A bound width or offset that changes has Rune go over
//! the whole page to find out that it was all that did. On an M3 that was a twentieth of the
//! instructions Home took with a song playing, an eighth of Now Playing's, and a third where
//! the line there is the visualizer's strip. So what shows how far the song is, is drawn from
//! that number: shapes (`Played`) that Rune draws again by themselves, and the caret, which
//! the compositor puts where the song is in every picture. What is bound comes along with
//! the times, and with every step while the pointer is over the playhead, where it can be seen.

use crate::app::{Intent, Tint, is_space, play_or_pause};
use crate::fx;
use crate::player::{Clock, Player, advert, wave};
use crate::theme::{BLACK, SECONDARY, Scale, WHITE, accent, duration};
use crate::transport::{Placement, Playback};
use crate::words::t;
use rune::{Align, Color, Drag, El, KeyEvent, Live, LiveRev, LiveText, Phase, PointerEvent, Shape, Tx, WakeKey, canvas_with_live, el, row};
use std::cell::Cell;
use std::rc::Rc;

/// A press held on the track: where it is, and the song it began on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Scrub {
    pub generation: u64,
    pub fraction: f32,
}

/// How much of the song was played, 0 to 1, for the shapes that are drawn from it.
#[derive(Clone)]
pub(crate) struct Played(Rc<(Cell<f32>, LiveRev)>);

impl Played {
    pub(crate) fn share(&self) -> f32 {
        self.0.0.get()
    }

    fn set(&self, share: f32) {
        if self.0.0.replace(share) != share {
            self.0.1.bump();
        }
    }
}

/// What the playhead's moving parts are bound to in one view build.
#[derive(Clone, Copy)]
pub(crate) struct Head<'a> {
    /// The played part of the song, 0 to 1, and the thumb's place along the track, in points from
    /// its start: where a view build or a hand last put them, or the last second of the song.
    pub fraction: &'a Live<f32>,
    pub place: &'a Live<[f32; 2]>,
    /// The played part to draw from, which is never behind.
    pub played: &'a Played,
    /// The song stands, and what is bound glides to its new place from where it is seen.
    pub glides: bool,
}

/// What moves the playhead on while a song plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum GoesBy {
    /// The pictures that music on the page asks for, and whether one is asked for right now.
    Pictures(bool),
    /// The display: every refresh brings a picture as it is.
    Display,
    /// The times beside it, once a second.
    Times,
}

/// How a slider is being handled in one view build.
#[derive(Clone, Copy)]
pub(crate) struct Hand {
    /// A press is holding it.
    pub held: bool,
    /// It answers to the pointer at all.
    pub enabled: bool,
    /// Reduce Motion.
    pub still: bool,
}

/// What the progress track keeps between view builds.
pub struct Progress {
    pub(crate) scrub: Option<Scrub>,
    played: Played,
    /// The same for what is bound to it, and the thumb's place along the track in points.
    fill: Live<f32>,
    thumb: Live<[f32; 2]>,
    /// The pointer is over the playhead, so that all of it can be seen.
    near: Cell<bool>,
    /// It is Now Playing's that was built last, and not the bar's.
    large: Cell<bool>,
    /// What is bound was left where it is since a view was built.
    behind: Cell<bool>,
    /// The caret glides, as the last view had it.
    glides: Cell<bool>,
    /// Where along the slider the song starts, and how far the thumb goes from
    /// there to its end, as last built, for moving it outside a build.
    inset: Cell<f32>,
    travel: Cell<f32>,
    elapsed: LiveText,
    remaining: LiveText,
    /// The time under the pointer, where along the track its bubble sits and where the
    /// pointer itself is, and whether they are up. All of it moves without a view build.
    readout: LiveText,
    readout_at: Live<[f32; 2]>,
    aim: Live<[f32; 2]>,
    readout_on: Live<f32>,
    generation: u64,
    /// What the playhead last took a step for: the song, its own clock, and whether anybody could see it.
    known: (u64, Clock, bool),
}

impl Default for Progress {
    fn default() -> Progress {
        Progress {
            scrub: None,
            played: Played(Rc::new((Cell::new(0.0), LiveRev::new()))),
            fill: Live::new(0.0),
            thumb: Live::new([0.0; 2]),
            near: Cell::new(false),
            large: Cell::new(false),
            behind: Cell::new(false),
            glides: Cell::new(false),
            inset: Cell::new(0.0),
            travel: Cell::new(0.0),
            elapsed: LiveText::new("0:00"),
            remaining: LiveText::new("\u{2212}0:00"),
            readout: LiveText::new("0:00"),
            readout_at: Live::new([0.0; 2]),
            aim: Live::new([0.0; 2]),
            readout_on: Live::new(0.0),
            generation: 0,
            known: (0, Clock::STOPPED, false),
        }
    }
}

const WAKE: WakeKey = WakeKey::new(0x7469_6e74_0001);

/// What is drawn from the song's place is drawn again when that has gone on by this many points: half a
/// pixel of a Mac's display, and a quarter of one on most others.
const STEP: f32 = 0.25;

/// Elapsed and remaining in whole seconds, so the two always add up to the length.
fn times(position_ms: f64, duration_ms: f64) -> (String, String) {
    let left = (duration_ms / 1000.0).floor() - (position_ms / 1000.0).floor();
    (duration(position_ms), format!("\u{2212}{}", duration(left.max(0.0) * 1000.0)))
}

impl Progress {
    /// The scrub, if it is still for the song that is there.
    fn scrub(&self, player: &Player) -> Option<Scrub> {
        self.scrub.filter(|scrub| scrub.generation == player.generation)
    }

    /// True when either time reads differently now.
    fn tell(&self, position_ms: f64, duration_ms: f64) -> bool {
        let (elapsed, remaining) = times(position_ms, duration_ms);
        self.elapsed.set(elapsed) | self.remaining.set(remaining)
    }

    /// Puts all of the playhead at `fraction` of the way.
    fn place(&self, fraction: f32) {
        self.played.set(fraction);
        self.fill.set(fraction);
        self.thumb.set([fraction * self.travel.get(), 0.0]);
    }

    fn show(&self, fraction: f32, position_ms: f64, duration_ms: f64) {
        self.tell(position_ms, duration_ms);
        self.place(fraction);
    }

    /// Run from `poll`: set the times, move the playhead on, and ask to be woken when the next second
    /// of the song begins. Nothing is asked for while paused, hidden or scrubbing.
    ///
    /// Every step of the playhead, and every second the times go on by, has the window drawn.
    /// While music moves the page pictures of it are asked for thirty times a second or more, and
    /// both go with those. With a wake of their own they brought one more each second, and each answer
    /// of Spotify's brought another: the picture before it was seen for half as long as the others,
    /// sixteen times in twenty seconds on Windows. Otherwise the playhead goes on with the times, once
    /// a second, and a pause, a seek or the window's return puts it in its place at once.
    ///
    /// True if the window has to be built again: what a screen reader says of the song's place is
    /// written there, and only while one listens is that worth a build a second.
    pub(crate) fn tick(&mut self, player: &Player, now: f64, visible: bool, goes: GoesBy, tx: &mut Tx) -> bool {
        if self.generation != player.generation || !visible || !can_seek(player) {
            self.generation = player.generation;
            self.scrub = None;
            self.hide_readout();
        }
        if self.scrub.is_some() || player.track.is_none() {
            tx.cancel_wake(WAKE);
            return false;
        }
        let length = player.duration_ms();
        let position = player.position_ms(now);
        let mut told = false;
        if goes != GoesBy::Pictures(false) {
            let fraction = if length > 0.0 { (position / length) as f32 } else { 0.0 };
            let known = (player.generation, player.clock, visible);
            told = self.tell(position, length) | (std::mem::replace(&mut self.known, known) != known);
            let steps = goes != GoesBy::Times && (fraction - self.played.share()).abs() * self.travel.get() >= STEP;
            if told || steps && self.near.get() {
                self.place(fraction);
            } else if steps {
                self.played.set(fraction);
                self.behind.set(true);
            }
        }
        if player.clock.running && visible && (length <= 0.0 || position < length) && !matches!(goes, GoesBy::Pictures(_)) {
            let next = (position / 1000.0).floor() * 1000.0 + 1000.0;
            // A few milliseconds late, so the wake lands inside the new second.
            tx.wake_at_key(WAKE, now + (next - position) / 1000.0 + 0.004);
        } else {
            tx.cancel_wake(WAKE);
        }
        told && tx.assistive_technology()
    }

    /// The pointer came over the playhead or left it. There is more of it to see then, and all of it
    /// goes along with the song.
    fn come_near(&self, near: bool) {
        if self.near.replace(near) != near && near {
            self.place(self.played.share());
        }
    }

    /// How far along the song the caret is in a picture drawn at `now`. None while it glides, and is
    /// wherever Rune has it.
    pub(crate) fn caret(&self, player: &Player, now: f64) -> Option<f32> {
        let length = player.duration_ms();
        let sung = || if length > 0.0 { (player.position_ms(now) / length).clamp(0.0, 1.0) as f32 } else { 0.0 };
        (!self.glides.get()).then(|| self.scrub(player).map_or_else(sung, |scrub| scrub.fraction))
    }

    /// Elapsed and remaining as they read now.
    pub(crate) fn times(&self) -> (String, String) {
        (self.elapsed.get().to_string(), self.remaining.get().to_string())
    }

    /// How much of the song is drawn as played now, 0 to 1.
    pub(crate) fn played(&self) -> f32 {
        self.played.share()
    }

    /// The time the bubble over the pointer reads now.
    pub(crate) fn readout(&self) -> String {
        self.readout.get().to_string()
    }

    /// The share of the song a point `x` along the slider stands for.
    fn aimed(&self, x: f32) -> f32 {
        ((x - self.inset.get()) / self.travel.get().max(1.0)).clamp(0.0, 1.0)
    }

    /// Puts the bubble over `fraction` of the song on a slider `width` points
    /// wide. `bubble` is the capsule's width, so its middle sits on the pointer.
    fn follow(&self, fraction: f32, length: f64, width: f32, bubble: f32) {
        self.readout.set(duration(f64::from(fraction) * length));
        let at = self.inset.get() + fraction * self.travel.get();
        self.aim.set([at, 0.0]);
        self.readout_at.set([(at - bubble / 2.0).clamp(0.0, (width - bubble).max(0.0)), 0.0]);
        self.readout_on.set(1.0);
    }

    fn hide_readout(&self) {
        self.readout_on.set(0.0);
    }

    /// What a view build binds the playhead to, that finds the song standing or not. What is bound is where
    /// the song is as soon as that view is shown, and it is from there that it glides later on.
    fn head(&self, stands: bool) -> Head<'_> {
        self.glides.set(stands && !self.behind.replace(false));
        Head { fraction: &self.fill, place: &self.thumb, played: &self.played, glides: self.glides.get() }
    }
}

/// Track heights at rest and under the pointer, the thumb, and the height the
/// pointer can grab.
struct Metrics {
    track: f32,
    active: f32,
    thumb: f32,
    hit: f32,
}

fn can_seek(player: &Player) -> bool {
    player.duration_ms() > 0.0 && matches!(player.transport.playback, Playback::Paused | Playback::Playing)
}

fn seek(app: &mut Tint, tx: &mut Tx, position_ms: f64) {
    // Asked again here, not trusted from the build the handler came from: playback
    // can start loading or drop between a press and its release.
    if !can_seek(&app.player) || !position_ms.is_finite() {
        return;
    }
    let generation = app.player.generation;
    let position_ms = position_ms.clamp(0.0, app.player.duration_ms());
    app.send(tx, Intent::Seek { generation, position_ms });
}

fn scrub(app: &mut Tint, drag: &mut Drag, tx: &mut Tx) {
    let fraction = app.bar.progress.aimed(drag.x);
    let length = app.player.duration_ms();
    let bubble = readout_width(app);
    match drag.phase {
        Phase::Down => {
            if !can_seek(&app.player) {
                return;
            }
            app.bar.progress.scrub = Some(Scrub { generation: app.player.generation, fraction });
            app.bar.progress.follow(fraction, length, drag.w, bubble);
        }
        Phase::Move => {
            let progress = &mut app.bar.progress;
            if let Some(scrub) = &mut progress.scrub {
                scrub.fraction = fraction;
                progress.show(fraction, f64::from(fraction) * length, length);
                progress.follow(fraction, length, drag.w, bubble);
                // Only bound values moved: no view build while the hand drags.
                tx.live_only();
            }
        }
        Phase::Up => {
            let held = app.bar.progress.scrub.take();
            if drag.cancelled() || !(0.0..=drag.w).contains(&drag.x) || !(0.0..=drag.h).contains(&drag.y) {
                app.bar.progress.hide_readout();
            }
            // A song that changed under the hand is not the one that was aimed at.
            if !drag.cancelled() && held.is_some_and(|scrub| scrub.generation == app.player.generation) {
                seek(app, tx, f64::from(fraction) * length);
            }
        }
    }
}

/// The channel a slider's played part runs in: `height` thick, centred in a
/// strip `hit` tall. Dark with a light lip, so it reads as cut into the glass
/// whatever shows through it.
pub(crate) fn groove(width: f32, height: f32, hit: f32) -> El {
    el().size(width, height)
        .radius(height / 2.0)
        .fill(BLACK.alpha(0.3))
        .border(0.5, WHITE.alpha(0.18))
        .absolute(0.0, (hit - height) / 2.0)
}

/// A slider's thumb: a ball of the trim metal `side` across, its centre on the
/// start of a strip `hit` tall. While nobody is near it is `rest` across, and
/// with `hidden` cannot be seen at all; under the pointer it grows out of the
/// playhead to its full size, and it swells a touch when held. The caller binds
/// its place.
pub(crate) fn ball(app: &Tint, side: f32, hit: f32, rest: f32, hidden: bool, hand: Hand) -> El {
    let ball = fx::plate(fx::metal_own(app.settings.metal), side, side, side / 2.0)
        .shadow(1.0, 3.0, BLACK.alpha(0.4))
        // It goes a fraction of a pixel at a time. Eased onto whole ones it would never be done, and
        // have the window drawn at every refresh as long as a song plays.
        .pixel_snap(false)
        .absolute(-side / 2.0, (hit - side) / 2.0);
    if !hand.enabled {
        return ball.opacity(0.0);
    }
    let shown = if hidden { 0.0 } else { 1.0 };
    match (hand.held, hand.still) {
        (true, false) => ball.scale(1.15),
        (true, true) => ball,
        (false, false) => ball.scale(rest / side).group_scale(side / rest).group_opacity(shown, 1.0),
        (false, true) => ball.group_opacity(shown, 1.0),
    }
}

/// The bar's track: a groove, the played part, and the ball that grows out of
/// the playhead. Under the pointer the track thickens: a thicker copy fades in
/// over the thin one, which costs no layout and no view build.
fn track(app: &Tint, width: f32, m: &Metrics, head: Head, hand: Hand) -> El {
    // The played part stays a calm white; while scrubbing it takes the accent.
    let ink = if hand.held { accent() } else { WHITE.alpha(0.88) };
    let thin = played(head.played, ink).key("progress-fill").size(width, m.track).absolute(0.0, (m.hit - m.track) / 2.0);
    let thick = el().size(width, m.active).radius(m.active / 2.0).fill(ink).origin(0.0, 0.5).absolute(0.0, (m.hit - m.active) / 2.0);
    let thick_groove = groove(width, m.active, m.hit);
    let (thick, thick_groove) = if hand.held || !hand.enabled {
        let shown = f32::from(u8::from(hand.held));
        (thick.opacity(shown), thick_groove.opacity(shown))
    } else {
        (thick.group_opacity(0.0, 1.0), thick_groove.group_opacity(0.0, 1.0))
    };
    el().size(width, m.hit)
        .child(groove(width, m.track, m.hit))
        .child(thick_groove)
        .child(thin)
        .child(thick.live_w_frac(head.fraction))
        .child(ball(app, m.thumb, m.hit, m.track, true, hand).key("progress-ball").live_offset(head.place))
}

/// The played part of a bar with round ends that is the song, in the size the caller gives that. It moves
/// with the playhead, and costs no view build.
fn played(played: &Played, ink: Color) -> El {
    let share = played.clone();
    let part = canvas_with_live(&played.0.1, move |[width, height], _, shape: Shape| {
        let long = width * share.share();
        // As many parts in every picture, or Rune goes over the page for it after all.
        if long > 0.0 { shape.rounded_rect([0.0, 0.0, long, height], height / 2.0, ink) } else { shape.hidden() }
    });
    part.a11y_hidden()
}

/// The playhead, `width` wide over all and measured with `s`. `still` is Reduce Motion.
pub fn progress(app: &Tint, s: Scale, placement: Placement, width: f32, still: bool) -> El {
    let player = &app.player;
    let progress = &app.bar.progress;
    let large = placement == Placement::Stage;
    // The track's own thickness stays a hairline measure at every interface size, as on the Mac.
    let m = Metrics { track: 4.0, active: 6.0, thumb: 12.0, hit: if large { wave::height(app, s) } else { s.px(12.0) } };
    let length = player.duration_ms();
    // The times stand at the track's two ends. On Now Playing they are a size up, and have the room this song's need. In the
    // bar every song's have as much, but for a mix of a hundred minutes and more.
    let marks = duration(length).len() as f32;
    let (lead, trail, gap) = if large {
        (s.px(marks * 8.0), s.px((marks + 1.0) * 8.0), s.px(10.0))
    } else {
        let more = (marks - 5.0).max(0.0) * 7.0;
        (s.px(36.0 + more), s.px(40.0 + more), s.px(8.0))
    };
    let track_width = (width - lead - trail - gap * 2.0).max(0.0);
    // Its times go on in an advertisement: they say how long it still takes.
    let advert = app.advert();
    let enabled = can_seek(player) && !advert;
    let scrub = progress.scrub(player);
    let position = match scrub {
        Some(scrub) => f64::from(scrub.fraction) * length,
        None => player.position_ms(app.now),
    };
    let fraction = if length > 0.0 { (position / length).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let inset = if large { wave::inset(s) } else { 0.0 };
    progress.inset.set(inset);
    progress.travel.set((track_width - inset * 2.0).max(0.0));
    progress.show(fraction, position, length);

    let hand = Hand { held: scrub.is_some(), enabled, still };
    // A slider that went, or stopped answering, doesn't say that the pointer left it.
    if progress.large.replace(large) != large || !enabled {
        progress.near.set(false);
    }
    let head = progress.head(!hand.held && !still && !player.clock.running);
    let body = if large { wave::wave(app, s, track_width, head, hand) } else { track(app, track_width, &m, head, hand) };

    let mut slider = body
        .key(if large { "progress-stage" } else { "progress" })
        .role("slider")
        .label(t("Playback position"))
        .a11y_value(duration(position))
        .range_value(position / 1000.0, 0.0, (length / 1000.0).max(1.0))
        // A hand that holds the caret has that under it.
        .children((large && !hand.held).then(|| wave::aim(app, s, &progress.aim, &progress.readout_on)).flatten())
        .child(readout(app, &m, large));
    if enabled {
        slider = slider
            .hover_group_pointer()
            .focusable(true)
            .on_drag(self::scrub)
            .on_pointer_move_local(|app: &mut Tint, at: PointerEvent, tx: &mut Tx| {
                app.bar.progress.come_near(true);
                let fraction = app.bar.progress.aimed(at.x);
                let length = app.player.duration_ms();
                let bubble = readout_width(app);
                app.bar.progress.follow(fraction, length, at.w, bubble);
                tx.live_only();
            })
            .on_hover_change(|app: &mut Tint, inside: bool, tx: &mut Tx| {
                app.bar.progress.come_near(inside);
                // A drag that leaves the track keeps the bubble until the hand lets go.
                // Entering changes nothing the view reads; either way this is not a build.
                if !inside && app.bar.progress.scrub(&app.player).is_none() {
                    app.bar.progress.hide_readout();
                }
                tx.live_only();
            })
            .on_step(|app: &mut Tint, steps: i32, tx: &mut Tx| {
                let target = app.player.position_ms(tx.clock()) + f64::from(steps) * 5000.0;
                seek(app, tx, target);
            })
            .on_set_value(|app: &mut Tint, seconds: f64, tx: &mut Tx| seek(app, tx, seconds.max(0.0) * 1000.0));
    } else {
        progress.hide_readout();
        slider = if advert {
            // A press asks why. With the keyboard here Space is still the music's, as it is on a song's playhead.
            let music = |app: &mut Tint, event: &KeyEvent, tx: &mut Tx| is_space(event) && play_or_pause(app, tx);
            advert::waiting(slider).on_background_press(advert::say_why).focusable(true).on_key(music)
        } else {
            slider.disabled(true)
        };
    }

    // On Now Playing the first stands over the song's name, and begins where that does.
    let (size, weight, tall, first) = if large { (13.0, 500.0, 18.0, Align::Start) } else { (10.5, 400.0, 14.0, Align::End) };
    let time = |text: &LiveText, width: f32, align: Align, opacity: f32| {
        s.digits(text.get().to_string(), size, weight, opacity)
            .size(width, s.px(tall))
            .align(align)
            .live_text(text)
            .a11y_hidden()
    };
    let elapsed_ink = if scrub.is_some() { 1.0 } else { SECONDARY };
    row()
        .w(width)
        .center_y()
        .gap(gap)
        .child(time(&progress.elapsed, lead, first, elapsed_ink))
        .child(slider)
        .child(time(&progress.remaining, trail, Align::End, SECONDARY))
}

fn readout_width(app: &Tint) -> f32 {
    app.scale().px(if app.player.duration_ms() >= 6_000_000.0 { 60.0 } else { 48.0 })
}

/// The time under the pointer (`ScrubReadout` on the Mac). It sits above the
/// track and follows the pointer, or the hand while one is dragging. Hits
/// belong to the track underneath.
fn readout(app: &Tint, metrics: &Metrics, large: bool) -> El {
    let progress = &app.bar.progress;
    let width = readout_width(app);
    let height = app.scale().px(19.0);
    // Clear of the grabbed thumb, which is 15% larger than at rest, plus 6 pt;
    // on Now Playing clear of all of the playhead.
    let clearance = if large { metrics.hit / 2.0 + app.scale().px(3.0) } else { (metrics.thumb * 1.15 / 2.0).ceil() + app.scale().px(6.0) };
    el()
        .key("scrub-readout")
        .size(width, height)
        .center()
        .radius(height / 2.0)
        .fill(Color::srgb(0x1a1a1a).alpha(0.9))
        .border(0.5, WHITE.alpha(0.14))
        .absolute(0.0, metrics.hit / 2.0 - clearance - height)
        .live_offset(&progress.readout_at)
        .live_opacity(&progress.readout_on)
        .a11y_hidden()
        .child(app.scale().digits(progress.readout(), 10.5, 600.0, 0.92).w(width).align(Align::Center).live_text(&progress.readout))
}
