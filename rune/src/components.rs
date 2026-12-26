//! Parts every page uses: covers, buttons, the faces of small controls.

use crate::app::Tint;
use crate::fx::{self, On};
use crate::icons::MUSIC;
use crate::model::ArtId;
use crate::motion::replaces;
use rune::{Beat, Curve, Easing, El, Icon, Sequence, Transition, el, icon, row};

use crate::theme::accent_hex;
pub use crate::theme::{BLACK, WHITE, accent, label, symbol};

/// A page panel at Compact size, for windows that have no interface scale.
pub fn panel() -> El {
    crate::theme::Scale::COMPACT.panel()
}

/// A pressable `body` for any window's state. Views of the main window build
/// their own, since most of theirs send an `Intent` and need the event's clock.
pub fn button<State: 'static>(key: impl Into<String>, name: &str, body: El, press: impl Fn(&mut State) + 'static) -> El {
    body.key(key.into())
        .role("button")
        .label(name.to_string())
        .focusable(true)
        .hover_fill(WHITE.alpha(0.09))
        .on_press(press)
}

/// A cover `side` points square. Until its picture is decoded it is a quiet well
/// with a note in it, the same size, so nothing moves when the picture arrives:
/// it fades in over that, or over the smaller copy that stood in for it.
pub fn cover(app: &Tint, art: Option<&ArtId>, side: f32, radius: f32) -> El {
    covering(app, art, side, radius, false)
}

/// `cover` for a place where `another` was drawn until this one had come. That one is what it is
/// seen to come over, and there has been no well.
pub(crate) fn covering(app: &Tint, art: Option<&ArtId>, side: f32, radius: f32, another: bool) -> El {
    let frame = || el().size(side, side).radius(radius);
    let well = || frame().center().fill(crate::theme::well()).child(symbol(&MUSIC, (side * 0.42).round(), 0.4));
    let Some((art, pixels)) = art.and_then(|art| Some((art, app.art.get(art, side)?))) else { return well() };
    let under = app.art.under(art, app.now).filter(|under| !app.still.get() && !(another && under.is_none()));
    let Some(under) = under else { return frame().pixels(pixels) };
    let picture = frame().key(format!("came-{}", art.0)).absolute(0.0, 0.0).pixels(pixels);
    let ground = under.map_or_else(well, |small| frame().pixels(&small));
    ground.child(picture.transition(Transition::none()).sequence(Sequence::new(COMES).release()))
}

/// A cover's picture as it comes, as on the Mac.
const COMES: &[Beat] = &[Beat::new(0.0).opacity(0.0), Beat::new(0.22).opacity(1.0).easing(Easing::EASE_OUT)];

/// A round face of liquid metal in the interface's trim, `side` across, with
/// `glyph` on it in the ink that reads on that metal: Play, and any other button
/// that is the one thing to press. The caller adds the key, role and handler.
pub fn coin(app: &Tint, glyph: &'static Icon, side: f32, glyph_size: f32) -> El {
    let metal = app.settings.metal;
    let ground = metal.ground();
    // The reflections wander over the coin while music plays, and the glyph has
    // to read whatever passes under it.
    let pool = el()
        .absolute(0.0, 0.0)
        .size(side, side)
        .radius(side / 2.0)
        .radial_gradient([0.5, 0.5], side * 0.44, [(0.0, ground.alpha(0.72)), (0.5, ground.alpha(0.56)), (1.0, ground.alpha(0.0))]);
    let mark = replaces(glyph, icon(glyph, glyph_size).color(metal.ink()));
    fx::plate(fx::metal_own(metal), side, side, side / 2.0).center().child(pool).child(mark)
}

/// What a press puts in the place of something else inside a panel: another section of Settings,
/// the devices where the queue was. As between pages, the one that goes is gone before the words
/// of the next are up: faded through each other they are two lists to be read at once. What it
/// is put in is `mount_whole`, or a panel would open empty.
pub(crate) fn swapped(app: &Tint, part: El) -> El {
    if app.still.get() {
        return part;
    }
    // It starts slowly and not later: what is held back by a delay takes no press.
    let (arrive, leave) = (Curve::tween(0.22, Easing::cubic(0.6, 0.0, 0.3, 1.0)), Curve::tween(0.1, Easing::EASE_IN));
    part.transition(Transition::opacity()).transition_motion(arrive, leave)
}

/// A capsule of clear glass `height` tall for a small control or a group of
/// them that stands `on` this, as wide as what the caller puts in it. The plate
/// under the glass is all a window without materials shows of it.
///
/// Every small control on glass of its own is one: the toolbar's, the field to search in, and the
/// buttons that come up over the words and over a page without controls. What lies on glass already
/// (the bar's buttons, a popover's) has none of its own: glass on glass is two edges for one thing.
pub fn pill(on: On, height: f32) -> El {
    row().h(height).radius(height / 2.0).center_y().fill(WHITE.alpha(0.05)).child(fx::under(fx::quiet(on, 0.35), height / 2.0))
}

/// A dot sending out rings: something was asked for and hasn't come yet. One in
/// a place, for as long as the wait is.
pub(crate) fn waits(app: &Tint) -> El {
    let s = app.scale();
    let dot = s.px(6.0);
    let rings = fx::radar(accent_hex(), s.px(8.0), 1.6);
    el().size(dot, dot).radius(dot / 2.0).fill(accent()).child(fx::under(rings, dot / 2.0))
}

/// Something a page has to say about what it lists: why it is short, how it
/// ended. As wide as its words; the page says how much of the line it takes.
pub(crate) fn note(app: &Tint, glyph: &'static Icon, words: impl Into<String>) -> El {
    let s = app.scale();
    row()
        .px(s.px(14.0))
        .py(s.px(10.0))
        .gap(s.px(10.0))
        .center_y()
        .radius(s.px(12.0))
        .fill(WHITE.alpha(0.06))
        .child(s.symbol(glyph, 15.0, 0.75))
        .child(s.label(words.into(), 12.5, 500.0, 0.8).shrink().min_w(0.0).wrap())
}
