//! The speaker and its slider (`VolumeControl` on the Mac): a groove and a ball
//! of liquid metal, as on the bar's playhead. The slider follows the hand
//! through bound values, so a drag builds no view; a click on the speaker
//! glides the fill.

use crate::app::{Intent, Tint};
use crate::icons::{MUTED, VOLUME};
use crate::motion::{moves, replaces};
use crate::player::progress::{Hand, ball, groove};
use crate::theme::{Scale, WHITE, accent, glide};
use crate::transport::{Placement, face, mark};
use crate::words::t;
use rune::{Drag, El, Live, Phase, Tx, WheelEvent, el, row};

pub struct Volume {
    /// The level drawn, 0 to 1, and the knob's place along the slider in points.
    level: Live<f32>,
    knob: Live<[f32; 2]>,
    /// The hand's level while it holds the slider. The engine's own report of
    /// each step arrives late and would pull the knob back under the pointer.
    pub(crate) held: Option<f32>,
    /// What unmuting returns to.
    audible: f32,
    /// When it was last changed.
    changed: f64,
}

impl Default for Volume {
    fn default() -> Volume {
        Volume { level: Live::new(0.0), knob: Live::new([0.0; 2]), held: None, audible: 0.6, changed: f64::NEG_INFINITY }
    }
}

/// What follows sooner than so many seconds belongs to the same turn.
const TURN: f64 = 1.0;

impl Volume {
    /// The listener changes it from `level`, and may turn it off by that. A wheel and the arrows do so a step at a time:
    /// how loud it was is what it was before the first of them.
    fn leaves(&mut self, level: f32, now: f64) {
        if level > 0.0 && now - self.changed > TURN {
            self.audible = level;
        }
        self.changed = now;
    }
}

/// What it can be turned to. Under half a per cent, which is what some steps leave, there is no sound.
fn within(level: f32) -> f32 {
    if level < 0.005 { 0.0 } else { level.min(1.0) }
}

fn drag(app: &mut Tint, drag: &mut Drag, tx: &mut Tx) {
    let (level, before) = (within(drag.x / drag.w.max(1.0)), app.player.volume);
    let volume = &mut app.bar.volume;
    match drag.phase {
        Phase::Up => {
            volume.held = None;
            return;
        }
        Phase::Down => {
            volume.leaves(before, tx.clock());
            volume.held = Some(level);
        }
        Phase::Move => {
            volume.held = Some(level);
            tx.live_only();
        }
    }
    // Under the hand the fill jumps; only a click glides.
    volume.level.snap(level);
    volume.knob.snap([level * drag.w, 0.0]);
    app.send(tx, Intent::Volume(level));
}

/// How much louder an arrow key makes it, or the wheel by a notch.
const STEP: f32 = 0.05;

/// So many points of a trackpad's scroll are a notch of a wheel.
const NOTCH: f32 = 20.0;

fn step(app: &mut Tint, steps: i32, tx: &mut Tx) {
    louder(app, steps as f32 * STEP, tx);
}

pub(crate) fn louder(app: &mut Tint, by: f32, tx: &mut Tx) {
    if app.player.volume_available {
        set(app, app.player.volume + by, tx);
    }
}

fn set(app: &mut Tint, level: f32, tx: &mut Tx) {
    let before = app.player.volume;
    app.bar.volume.leaves(before, tx.clock());
    app.send(tx, Intent::Volume(within(level)));
}

/// The wheel over the speaker or its slider, `width` points long: up is louder.
fn turn(app: &mut Tint, wheel: WheelEvent, width: f32, tx: &mut Tx) -> bool {
    let along = app.scrolls_along;
    let volume = &mut app.bar.volume;
    // What a flick goes on by after the fingers have left would only end at one of the ends.
    if wheel.momentum || volume.held.is_some() {
        return true;
    }
    let notches = wheel.ticks.unwrap_or(wheel.dy / NOTCH);
    let up = if along { -notches } else { notches };
    // From what the slider shows, and not from what the player has said: it says so late, and
    // the notches of one turn come faster.
    let before = volume.level.get();
    let level = within(before + up * STEP);
    if level != before {
        volume.leaves(before, tx.clock());
        volume.level.set(level);
        volume.knob.set([level * width, 0.0]);
        // The speaker is another one only where there is no sound.
        if (level > 0.0) == (before > 0.0) {
            tx.live_only();
        }
        app.send(tx, Intent::Volume(level));
    }
    true
}

fn toggle_mute(app: &mut Tint, tx: &mut Tx) {
    let before = app.player.volume;
    if before > 0.0 {
        // This is no step of a turn, however soon it comes after one.
        app.bar.volume.audible = before;
    }
    app.send(tx, Intent::Volume(if before > 0.0 { 0.0 } else { app.bar.volume.audible }));
}

/// The slider's length in Compact points: in the bar with room for it and without, and on Now Playing.
pub const LONG: f32 = 110.0;
pub const SHORT: f32 = 64.0;
const LONGEST: f32 = 160.0;

/// What it is drawn with, in points.
struct Look {
    /// The button with the speaker, the picture on it, and what is between it and the slider.
    speaker: f32,
    picture: f32,
    gap: f32,
    /// How high the slider can be taken hold of: as high as its row lets it be, for the line is thin.
    hit: f32,
    /// The slider's groove and its ball, at rest and under the pointer.
    groove: (f32, f32),
    ball: (f32, f32),
    words: f32,
}

fn look(placement: Placement, s: Scale) -> Look {
    match placement {
        // The groove stays a hairline measure at every interface size, as on the Mac.
        Placement::Mini => {
            let (groove, ball) = ((4.0, 6.0), (9.0, 12.0));
            Look { speaker: s.px(26.0), picture: s.px(16.0), gap: s.px(6.0), hit: s.px(24.0), groove, ball, words: 11.0 }
        }
        Placement::Stage => {
            let (groove, ball) = ((s.px(5.0), s.px(7.0)), (s.px(12.0), s.px(16.0)));
            Look { speaker: s.px(34.0), picture: s.px(21.0), gap: s.px(8.0), hit: s.px(34.0), groove, ball, words: 13.0 }
        }
    }
}

/// How long the slider is on Now Playing where it has so much `room` with its speaker.
pub(crate) fn longest(s: Scale, room: f32) -> f32 {
    let look = look(Placement::Stage, s);
    (room - look.speaker - look.gap).clamp(s.px(SHORT), s.px(LONGEST))
}

/// `width` is the slider's.
pub fn volume(app: &Tint, s: Scale, placement: Placement, width: f32, still: bool) -> El {
    let look = look(placement, s);
    if !app.player.volume_available {
        let words = s.label(t("Device volume"), look.words, 500.0, 0.55).key("device-volume");
        let words = words.help(t("Use the device's volume controls.")).help_above();
        // As wide as the speaker and its slider. A device that Spotify has put to sleep has no volume
        // either, and the buttons beside it went 63 points aside for these words, and back.
        let place = row().w(look.speaker + look.gap + width).child(words.shrink().truncate());
        // On Now Playing that is the end of the row, over the end of the window.
        return if placement == Placement::Stage { place.justify_end() } else { place };
    }
    let volume = &app.bar.volume;
    let level = volume.held.unwrap_or(app.player.volume).clamp(0.0, 1.0);
    let hit = look.hit;
    if volume.held.is_none() {
        volume.level.set(level);
        volume.knob.set([level * width, 0.0]);
    }
    let muted = level <= 0.0;
    let name = if muted { t("Unmute") } else { t("Mute") };
    // The same small button as shuffle and repeat, a size down.
    let glyph = if muted { &MUTED } else { &VOLUME };
    let speaker = moves(app, "mute", face(replaces(glyph, mark(glyph, look.picture, false, true)), look.speaker, false, true))
        .key("mute")
        .role("button")
        .label(name)
        .help(name)
        .help_above()
        .focusable(true)
        .on_press(toggle_mute);

    let held = volume.held.is_some();
    let ink = if held { accent() } else { WHITE.alpha(0.88) };
    let fill = |height: f32| {
        el().size(width, height).radius(height / 2.0).fill(ink).absolute(0.0, (hit - height) / 2.0).origin(0.0, 0.5).live_w_frac(if still {
            (&volume.level).into()
        } else {
            volume.level.smooth(glide())
        })
    };
    let reveal = |part: El| if held { part } else { part.group_opacity(0.0, 1.0) };
    // The level is a setting, not a moment in a song: its ball stays in sight.
    let knob = ball(app, look.ball.1, hit, look.ball.0, false, Hand { held, enabled: true, still })
        .live_offset(if still { (&volume.knob).into() } else { volume.knob.smooth(glide()) });
    let slider = moves(app, "volume", el())
        .key("volume")
        .size(width, hit)
        .role("slider")
        .label(t("Volume"))
        .help(t("Volume"))
        .help_above()
        .a11y_value(format!("{}%", (level * 100.0).round() as i32))
        .range_value(f64::from(level * 100.0), 0.0, 100.0)
        .focusable(true)
        .hover_group_pointer()
        .on_drag(drag)
        .on_step(step)
        .on_set_value(|app: &mut Tint, value: f64, tx: &mut Tx| set(app, (value / 100.0) as f32, tx))
        .child(groove(width, look.groove.0, hit))
        .child(reveal(groove(width, look.groove.1, hit)))
        .child(fill(look.groove.0))
        .child(reveal(fill(look.groove.1)))
        .child(knob);
    row().center_y().gap(look.gap).child(speaker).child(slider).on_wheel(move |app: &mut Tint, wheel, tx: &mut Tx| turn(app, wheel, width, tx))
}
