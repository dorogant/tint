//! The playhead on Now Playing: a line in the design the listener chose (`backdrop::playhead`) and a caret on
//! it, a slim white line in most of them. The line is in the cover's colours up to where the song is, which is
//! the caret, and pale after it. Drag anywhere to move through the song.
//!
//! No service says how loud the parts of a song are, so a design that shows it has what Tint has heard of
//! the song, now or some other time: nothing is made up for the rest. Where the visualizer is a strip along
//! the page's foot, that is the line. Nothing here is rebuilt as the song moves or sounds.
//!
//! The compositor draws the caret as well, where the song is in that very picture. What stands for it here
//! shows nothing: it says how tall it is and how far it has swollen, and where it is while it glides.

use crate::app::Tint;
use crate::backdrop::playhead::{self, Mark, Of};
use crate::fx;
use crate::player::progress::{Hand, Head};
use crate::playing::{STRIP, strip};
use crate::theme::{Scale, WHITE, glide};
use crate::visualizer;
use rune::live::Binding;
use rune::{El, Live, el};

/// How wide the caret's own box is, in Compact points.
const CARET: f32 = 16.0;
/// How far the strip's caret stands out over and under it.
const OUT: f32 = 4.0;
/// How tall that makes the playhead with a strip for its line.
pub(crate) const BARE: f32 = STRIP + OUT * 2.0;

/// How strongly the strip is drawn where the song has not been yet.
const AHEAD: f32 = 0.34;

/// How tall the whole playhead is. Two rows of bars across the window, one over the other, were one too
/// many, so the visualizer's strip is it where that is drawn as one.
pub(crate) fn height(app: &Tint, s: Scale) -> f32 {
    if strip(app) { s.px(STRIP) + s.px(OUT) * 2.0 } else { s.px(playhead::TALL) }
}

/// How far in from each end of the playhead the line begins: half the caret
/// stands out past it at the start and at the end of a song.
pub(crate) fn inset(s: Scale) -> f32 {
    s.px(CARET / 2.0)
}

/// The playhead `width` wide over all, the caret's room at the ends included. It
/// is the slider's own box: `progress` gives it the key, the role and the handlers.
pub(crate) fn wave(app: &Tint, s: Scale, width: f32, head: Head, hand: Hand) -> El {
    let (across, height, inset) = (s.px(CARET), height(app, s), inset(s));
    let span = (width - inset * 2.0).max(0.0);
    // While it stands, a seek or another song sends the caret gliding to its new place. Under
    // a hand it is where the hand is, and in a playing song where the song is: that one moves
    // on by a fraction of a point at a time, and gliding after it would never come to rest.
    let (fraction, place): (Binding<f32>, Binding<[f32; 2]>) =
        if head.glides { (head.fraction.smooth(glide()), head.place.smooth(glide())) } else { (head.fraction.into(), head.place.into()) };
    let strip = strip(app);
    let design = app.settings.playhead;
    let slot = fx::playhead(if strip { Of::Caret } else { Of::Song(design) }).size(span, height);
    let line = if strip {
        let lay = |strip: El| strip.size(span, s.px(STRIP)).absolute(0.0, s.px(OUT));
        // The two look the same and take each other's place at once: a pale strip that faded in out of the whole one
        // lit up all of the song with every pause.
        let line = el().size(span, height).instant_changes();
        let line = if app.player.clock.running && !hand.held && !hand.still {
            line.child(lay(visualizer::sung(app, head.played, AHEAD)))
        } else {
            // Bright up to where the song is, which may glide: the same strip again, inside a box that
            // is as wide as the song is far along.
            let sung = el().key("progress-stage-fill").size(span, height).origin(0.0, 0.5).absolute(0.0, 0.0).live_w_frac(fraction);
            line.child(lay(visualizer::strip(app)).opacity(AHEAD)).child(sung.clip_x().child(lay(visualizer::strip(app))))
        };
        line.child(slot.absolute(0.0, 0.0))
    } else {
        slot
    };
    let body = el().size(width, height).child(line.absolute(inset, 0.0));
    if app.player.duration_ms() <= 0.0 {
        // Nothing to move through: the line rests with no caret on it.
        return body;
    }
    let Mark { tall, middle, .. } = playhead::mark(design);
    let (long, middle) = if strip { (height - s.px(12.0), height / 2.0) } else { (s.px(tall), s.px(middle)) };
    let thin = s.px(playhead::THIN);
    let mark = el().key(playhead::CARET).absolute((across - thin) / 2.0, middle - long / 2.0).size(thin, long);
    let caret = el().key("wave-caret").size(across, height).origin(0.5, middle / height).child(mark);
    let caret = caret.absolute(0.0, 0.0).live_offset(place);
    // It leans toward a pointer that is over the line and swells when it is held.
    body.child(match (hand.held, hand.still || !hand.enabled) {
        (true, false) => caret.scale(1.24),
        (false, false) => caret.group_scale(1.12),
        (_, true) => caret,
    })
}

/// Where a press would take the song: a hairline under the pointer. None on the strip, whose own bars would be
/// all round it.
pub(crate) fn aim(app: &Tint, s: Scale, at: &Live<[f32; 2]>, shown: &Live<f32>) -> Option<El> {
    let Mark { middle, aim, .. } = playhead::mark(app.settings.playhead);
    let (thin, long) = (s.px(1.0), s.px(aim));
    let line = el().key("scrub-aim").absolute(-thin / 2.0, s.px(middle) - long / 2.0).size(thin, long).fill(WHITE.alpha(0.45));
    (!strip(app)).then(|| line.live_offset(at).live_opacity(shown).a11y_hidden())
}
