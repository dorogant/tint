//! The playhead on Now Playing: the visualizer's line of bars (`visualizer::line`)
//! and a caret on it, a slim upright lens with a line down its middle. The bars are
//! bright up to where the song is, which is that line. Drag anywhere to move through
//! the song. The lens was once wide enough to look through, and nobody could tell
//! where in it the song was.
//!
//! Tint has no picture of a whole song, so none is drawn: the bars are what the
//! music is doing now, not what it will do at that place. Nothing here is rebuilt
//! as the song moves or sounds.

use crate::app::Tint;
use crate::fx;
use crate::player::progress::{Hand, Head};
use crate::playing::{STRIP, strip};
use crate::theme::{Scale, WHITE, accent, glide};
use crate::visualizer;
use rune::{Color, El, el};

/// How wide the caret is, the tallest bar beside it, and how far it stands out over and under that,
/// in Compact points.
const CARET: f32 = 16.0;
const TALL: f32 = 38.0;
const OUT: f32 = 4.0;

/// How strongly the bars the song has not reached yet are drawn.
const AHEAD: f32 = 0.34;

/// How tall the line is: as the visualizer's strip where that is drawn as one. Two rows of bars across
/// the window, one over the other, were one too many.
fn tall(app: &Tint, s: Scale) -> f32 {
    s.px(if strip(app) { STRIP } else { TALL })
}

/// How tall the whole playhead is.
pub(crate) fn height(app: &Tint, s: Scale) -> f32 {
    tall(app, s) + s.px(OUT) * 2.0
}

/// How far in from each end of the playhead the line begins: half the caret
/// stands out past it at the start and at the end of a song.
pub(crate) fn inset(s: Scale) -> f32 {
    s.px(CARET / 2.0)
}

/// A cover's colour made fit for a thin bar on a dark panel: half its grey taken
/// out, so the quarters of one cover differ along the line, its strongest channel
/// raised to full, then a little white, so a deep blue still shows.
fn bright(color: u32) -> Color {
    let channels = [16, 8, 0].map(|shift| ((color >> shift) & 0xff) as f32);
    let grey = channels.iter().fold(255.0f32, |least, channel| least.min(*channel)) * 0.55;
    let most = channels.iter().fold(1.0f32, |most, channel| most.max(channel - grey));
    let raised = channels.iter().fold(0u32, |packed, channel| (packed << 8) | ((channel - grey) * 255.0 / most).round() as u32);
    Color::srgb(raised).mix(WHITE, 0.14)
}

/// The playhead `width` wide over all, the caret's room at the ends included. It
/// is the slider's own box: `progress` gives it the key, the role and the handlers.
pub(crate) fn wave(app: &Tint, s: Scale, width: f32, head: &Head, hand: Hand) -> El {
    let (across, height, tall, inset) = (s.px(CARET), height(app, s), tall(app, s), inset(s));
    let span = (width - inset * 2.0).max(0.0);
    let inks = app.colours().map_or([accent(); 4], |palette| palette.colors.map(bright));
    let line = || {
        let line = if strip(app) { visualizer::strip(app) } else { visualizer::line(app, s, inks) };
        line.size(span, tall).absolute(0.0, (height - tall) / 2.0)
    };
    // While it stands, a seek or another song sends the caret gliding to its new place. Under
    // a hand it is where the hand is, and in a playing song where the song is: that one moves
    // on by a fraction of a point at a time, and gliding after it would never come to rest.
    let glides = !hand.held && !hand.still && !app.player.clock.running;
    let (fraction, place) = match head {
        Head::Placed(fraction, place) if glides => (fraction.smooth(glide()), place.smooth(glide())),
        _ => (head.fraction(), head.place()),
    };
    // Bright up to where the song is: the same line again, inside a box that is
    // as wide as the song is far along.
    let sung = el()
        .key("progress-stage-fill")
        .size(span, height)
        .origin(0.0, 0.5)
        .absolute(0.0, 0.0)
        .live_w_frac(fraction)
        .clip_x()
        .child(line());
    let line = el().size(span, height).absolute(inset, 0.0).child(line().opacity(AHEAD)).child(sung);
    let body = el().size(width, height).child(line);
    if app.player.duration_ms() <= 0.0 {
        // Nothing to move through: the line rests with no caret on it.
        return body;
    }
    // The line in it is the place itself, and stands whichever way the glass bends the bars.
    let (thin, long) = (s.px(2.0), height - s.px(12.0));
    let mark = el()
        .absolute((across - thin) / 2.0, (height - long) / 2.0)
        .size(thin, long)
        .radius(thin / 2.0)
        .fill(WHITE)
        .shadow(0.0, 5.0, WHITE.alpha(0.5));
    let caret = fx::plate(fx::loupe(), across, height, across / 2.0).key("wave-caret").child(mark);
    let caret = caret.absolute(0.0, 0.0).live_offset(place);
    // It leans toward a pointer that is over the line and swells when it is held.
    body.child(match (hand.held, hand.still || !hand.enabled) {
        (true, false) => caret.scale(1.16),
        (false, false) => caret.group_scale(1.08),
        (_, true) => caret,
    })
}
