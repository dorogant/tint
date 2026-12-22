//! The seekable playhead with elapsed and remaining times (`ProgressBar`,
//! `ProgressTrack` and `ScrubReadout` on the Mac). In the bar it is a groove with
//! a ball of liquid metal for a thumb; on Now Playing it is the wave under its
//! caret (`wave.rs`). Both are one slider: the same scrub, keys and seeks.
//!
//! While a song plays nothing here runs in the app: the played part and the
//! thumb follow a `Tween` that the renderer advances, and the two times are
//! `LiveText` that a wake sets once a second. A view build happens only when
//! playback changes.

use crate::app::{Intent, Tint};
use crate::fx;
use crate::player::{Clock, Player, wave};
use crate::theme::{BLACK, SECONDARY, Scale, WHITE, accent, duration};
use crate::transport::{Placement, Playback};
use crate::words::t;
use rune::live::Binding;
use rune::{Align, Color, Drag, El, Live, LiveText, Phase, PointerEvent, Tween, Tx, WakeKey, col, el, row, spacer};
use std::cell::{Cell, RefCell};
use std::time::Duration;

/// A press held on the track: where it is, and the song it began on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Scrub {
    pub generation: u64,
    pub fraction: f32,
}

struct Glide {
    key: [u64; 6],
    fill: Tween<f32>,
    thumb: Tween<[f32; 2]>,
}

/// What the playhead's moving parts are bound to in one view build.
pub(crate) enum Head<'a> {
    /// The song's own glide from where it is to its end, which the renderer advances.
    Gliding(Tween<f32>, Tween<[f32; 2]>),
    /// Where a view build or a hand last put it.
    Placed(&'a Live<f32>, &'a Live<[f32; 2]>),
}

impl Head<'_> {
    /// The played part of the song, 0 to 1.
    pub(crate) fn fraction(&self) -> Binding<f32> {
        match self {
            Head::Gliding(fill, _) => fill.into(),
            Head::Placed(fill, _) => (*fill).into(),
        }
    }

    /// The thumb's place along the track, in points from its start.
    pub(crate) fn place(&self) -> Binding<[f32; 2]> {
        match self {
            Head::Gliding(_, thumb) => thumb.into(),
            Head::Placed(_, thumb) => (*thumb).into(),
        }
    }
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
    /// The playhead while it stands still or follows a hand: 0 to 1, and the
    /// thumb's place along the track in points.
    fill: Live<f32>,
    thumb: Live<[f32; 2]>,
    /// Where along the slider the song starts, and how far the thumb goes from
    /// there to its end, as last built, for moving it outside a build.
    inset: Cell<f32>,
    travel: Cell<f32>,
    glide: RefCell<Option<Glide>>,
    elapsed: LiveText,
    remaining: LiveText,
    /// The time under the pointer, where along the track it sits, and whether
    /// the bubble is up. All three move without a view build.
    readout: LiveText,
    readout_at: Live<[f32; 2]>,
    readout_on: Live<f32>,
    generation: u64,
    /// When the playhead last took a step, on the app's clock, and for what: the song, its own
    /// clock, and whether anybody could see it.
    stepped: f64,
    known: (u64, Clock, bool),
    /// Bumped whenever a running tween can no longer be trusted (the window was
    /// away, the app clock jumped), so the next build starts one from the clock.
    pub(crate) epoch: u64,
}

impl Default for Progress {
    fn default() -> Progress {
        Progress {
            scrub: None,
            fill: Live::new(0.0),
            thumb: Live::new([0.0; 2]),
            inset: Cell::new(0.0),
            travel: Cell::new(0.0),
            glide: RefCell::new(None),
            elapsed: LiveText::new("0:00"),
            remaining: LiveText::new("\u{2212}0:00"),
            readout: LiveText::new("0:00"),
            readout_at: Live::new([0.0; 2]),
            readout_on: Live::new(0.0),
            generation: 0,
            stepped: 0.0,
            known: (0, Clock::STOPPED, false),
            epoch: 0,
        }
    }
}

const WAKE: WakeKey = WakeKey::new(0x7469_6e74_0001);

/// Seconds after which the playhead takes a step while music moves the page and no picture is asked
/// for: the window is drawn at every refresh for something else then, as while a hand scrolls.
const STEP: f64 = 0.05;

/// How tall `progress` is on Now Playing, in Compact points, whatever it draws
/// there. The stage is laid out round this number.
pub const STAGE_HEIGHT: f32 = 56.0;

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

    fn place(&self, fraction: f32) {
        self.fill.set(fraction);
        self.thumb.set([fraction * self.travel.get(), 0.0]);
    }

    fn show(&self, fraction: f32, position_ms: f64, duration_ms: f64) {
        self.tell(position_ms, duration_ms);
        self.place(fraction);
    }

    /// Run from `poll`: set the times, and ask to be woken when the next second
    /// of the song begins. Nothing is asked for while paused, hidden or scrubbing.
    ///
    /// Every step of the playhead, and every second the times go on by, has the window drawn.
    /// While music moves the page pictures of it are asked for thirty times a second or more, and
    /// `paced` is whether one is right now: both go with those. With a wake of their own they
    /// brought one more each second, and each answer of Spotify's brought another: the picture
    /// before it was seen for half as long as the others, sixteen times in twenty seconds on
    /// Windows. Otherwise the playhead goes on with the times, once a second, and a pause, a seek
    /// or the window's return puts it in its place at once.
    pub(crate) fn tick(&mut self, player: &Player, now: f64, visible: bool, paced: Option<bool>, tx: &mut Tx) {
        if self.generation != player.generation || !visible || !can_seek(player) {
            self.generation = player.generation;
            self.scrub = None;
            self.hide_readout();
        }
        if self.scrub.is_some() || player.track.is_none() {
            tx.cancel_wake(WAKE);
            return;
        }
        let length = player.duration_ms();
        let position = player.position_ms(now);
        let fraction = if length > 0.0 { (position / length) as f32 } else { 0.0 };
        let known = (player.generation, player.clock, visible);
        let steps = match paced {
            Some(asked) => asked || now - self.stepped >= STEP,
            None => self.tell(position, length) | (known != self.known),
        };
        if steps {
            (self.stepped, self.known) = (now, known);
            self.show(fraction, position, length);
        }
        if paced.is_none() && player.clock.running && visible && (length <= 0.0 || position < length) {
            let next = (position / 1000.0).floor() * 1000.0 + 1000.0;
            // A few milliseconds late, so the wake lands inside the new second.
            tx.wake_at_key(WAKE, now + (next - position) / 1000.0 + 0.004);
        } else {
            tx.cancel_wake(WAKE);
        }
    }

    /// Elapsed and remaining as they read now.
    pub(crate) fn times(&self) -> (String, String) {
        (self.elapsed.get().to_string(), self.remaining.get().to_string())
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
        let left = (self.inset.get() + fraction * self.travel.get() - bubble / 2.0).clamp(0.0, (width - bubble).max(0.0));
        self.readout_at.set([left, 0.0]);
        self.readout_on.set(1.0);
    }

    fn hide_readout(&self) {
        self.readout_on.set(0.0);
    }

    fn glide(&self, key: [u64; 6], fraction: f32, seconds_left: f64) -> Head<'_> {
        let travel = self.travel.get();
        let mut glide = self.glide.borrow_mut();
        if glide.as_ref().is_none_or(|glide| glide.key != key) {
            let left = Duration::from_secs_f64(seconds_left.max(0.001));
            *glide = Some(Glide {
                key,
                fill: Tween::linear(fraction, 1.0, left),
                thumb: Tween::linear([fraction * travel, 0.0], [travel, 0.0], left),
            });
        }
        let glide = glide.as_ref().expect("set above");
        Head::Gliding(glide.fill.clone(), glide.thumb.clone())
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
fn track(app: &Tint, width: f32, m: &Metrics, head: &Head, hand: Hand) -> El {
    // The played part stays a calm white; while scrubbing it takes the accent.
    let ink = if hand.held { accent() } else { WHITE.alpha(0.88) };
    let fill = |height: f32| {
        el().size(width, height).radius(height / 2.0).fill(ink).origin(0.0, 0.5).absolute(0.0, (m.hit - height) / 2.0)
    };
    let (thin, thick, thick_groove) = (fill(m.track), fill(m.active), groove(width, m.active, m.hit));
    let (thick, thick_groove) = if hand.held || !hand.enabled {
        let shown = f32::from(u8::from(hand.held));
        (thick.opacity(shown), thick_groove.opacity(shown))
    } else {
        (thick.group_opacity(0.0, 1.0), thick_groove.group_opacity(0.0, 1.0))
    };
    el().size(width, m.hit)
        .child(groove(width, m.track, m.hit))
        .child(thick_groove)
        .child(thin.live_w_frac(head.fraction()).key("progress-fill"))
        .child(thick.live_w_frac(head.fraction()))
        .child(ball(app, m.thumb, m.hit, m.track, true, hand).live_offset(head.place()))
}

/// What moves with the song at `position` of it, in milliseconds.
fn head(app: &Tint, position: f64, still: bool) -> Head<'_> {
    let (player, progress) = (&app.player, &app.bar.progress);
    let length = player.duration_ms();
    // On the other pages the window's pace moves it: a tween would have it drawn at every refresh.
    let gliding = app.hurries() && app.watched() && !still && player.clock.running && position < length;
    if !gliding || progress.scrub(player).is_some() {
        return Head::Placed(&progress.fill, &progress.thumb);
    }
    let key = [
        player.generation,
        player.clock.at.to_bits(),
        player.clock.position_ms.to_bits(),
        length.to_bits(),
        u64::from(progress.travel.get().to_bits()),
        progress.epoch,
    ];
    progress.glide(key, (position / length).max(0.0) as f32, (length - position) / 1000.0)
}

/// How much of the song has been heard, 0 to 1, for a view that shows it a
/// second time. It moves with the playhead and costs no view build.
pub(crate) fn heard(app: &Tint) -> Binding<f32> {
    head(app, app.player.position_ms(app.now), app.still.get()).fraction()
}

/// The playhead, `width` wide over all and measured with `s`. `still` is Reduce Motion.
pub fn progress(app: &Tint, s: Scale, placement: Placement, width: f32, still: bool) -> El {
    let player = &app.player;
    let progress = &app.bar.progress;
    let large = placement == Placement::Stage;
    // The track's own thickness stays a hairline measure at every interface size, as on the Mac.
    let m = Metrics { track: 4.0, active: 6.0, thumb: 12.0, hit: if large { wave::height(s) } else { s.px(12.0) } };
    let (lead, trail, gap) = (s.px(36.0), s.px(40.0), s.px(8.0));
    let track_width = if large { width } else { (width - lead - trail - gap * 2.0).max(0.0) };

    let length = player.duration_ms();
    let enabled = can_seek(player);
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

    let head = head(app, position, still);
    let hand = Hand { held: scrub.is_some(), enabled, still };
    let body = if large { wave::wave(app, s, track_width, &head, hand) } else { track(app, track_width, &m, &head, hand) };

    let mut slider = body
        .key(if large { "progress-stage" } else { "progress" })
        .role("slider")
        .label(t("Playback position"))
        .a11y_value(duration(position))
        .range_value(position / 1000.0, 0.0, (length / 1000.0).max(1.0))
        .child(readout(app, &m, large));
    if enabled {
        slider = slider
            .hover_group_pointer()
            .focusable(true)
            .on_drag(scrub_handler)
            .on_pointer_move_local(|app: &mut Tint, at: PointerEvent, tx: &mut Tx| {
                let fraction = app.bar.progress.aimed(at.x);
                let length = app.player.duration_ms();
                let bubble = readout_width(app);
                app.bar.progress.follow(fraction, length, at.w, bubble);
                tx.live_only();
            })
            .on_hover_change(|app: &mut Tint, inside: bool, tx: &mut Tx| {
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
        slider = slider.disabled(true);
    }

    let size = if large { 11.0 } else { 10.5 };
    let weight = if large { 500.0 } else { 400.0 };
    let time = |text: &LiveText, width: f32, align: Align, opacity: f32| {
        s.digits(text.get().to_string(), size, weight, opacity)
            .size(width, s.px(14.0))
            .align(align)
            .live_text(text)
            .a11y_hidden()
    };
    let elapsed_ink = if scrub.is_some() { 1.0 } else { SECONDARY };
    if large {
        col().size(width, s.px(STAGE_HEIGHT)).justify_center().gap(s.px(3.0)).child(slider).child(
            row()
                .w(width)
                .px(inset)
                .child(time(&progress.elapsed, s.px(60.0), Align::Start, elapsed_ink))
                .child(spacer())
                .child(time(&progress.remaining, s.px(60.0), Align::End, SECONDARY)),
        )
    } else {
        row()
            .w(width)
            .center_y()
            .gap(gap)
            .child(time(&progress.elapsed, lead, Align::End, elapsed_ink))
            .child(slider)
            .child(time(&progress.remaining, trail, Align::End, SECONDARY))
    }
}

fn scrub_handler(app: &mut Tint, drag: &mut Drag, tx: &mut Tx) {
    scrub(app, drag, tx);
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
    // on Now Playing clear of the caret, which is as tall as the playhead.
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
