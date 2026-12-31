//! The playhead's design, in Visualizer: each on a tile of its own, with a sample of it that moves with
//! the music.
//!
//! The sample is the design itself (`Of::Sample`) and no picture of one, on a song that is made up, so that it shows what
//! it is like in the middle of one. They are the only lines but the page's own, and are there only
//! while this page is.

use crate::app::Tint;
use crate::backdrop::playhead::{Of, TALL};
use crate::controls::PRESSED;
use crate::form::{dimmed, group};
use crate::fx;
use crate::playing::strip;
use crate::settings::{CoverShape, Playhead};
use crate::theme::{TERTIARY, WHITE, accent};
use crate::words::t;
use rune::{El, col, row};

/// How many tiles there are to a line, and where on its sample a design's caret is.
const ACROSS: usize = 3;
const HERE: f32 = 0.5;

/// Said under a design that shows how loud a song was: what is on the page then was heard some time. To see all of a
/// song in the sample and only hills in the player would look broken without it.
fn listens(design: Playhead) -> &'static str {
    match design {
        Playhead::Ridge => "A new song draws itself the first time it plays, even while Tint's window is hidden.",
        _ => "Tint listens to a new song the first time it plays, even while its window is hidden.",
    }
}

/// The group, on a page whose body is `width` wide.
pub(super) fn playheads(app: &Tint, width: f32) -> El {
    let s = app.scale();
    let gap = s.px(8.0);
    let room = width - s.px(28.0);
    let side = ((room - gap * (ACROSS - 1) as f32) / ACROSS as f32).floor();
    let tiles = row().w(room).flex_wrap().gap(gap).py(s.px(14.0)).role("radiogroup").label(t("Playhead"));
    let tiles = tiles.children(Playhead::ALL.iter().map(|design| tile(app, *design, side)));
    let chosen = app.settings.playhead;
    let elsewhere = strip(app);
    let mut note = t(match (elsewhere, app.settings.cover) {
        (false, _) => chosen.about(),
        (true, CoverShape::Disc) => "The visualizer's strip is the playhead now. Choose the Circular style to see one of these.",
        (true, CoverShape::Card) => "The visualizer under the card is the playhead now. Hide it to see one of these.",
    })
    .to_owned();
    // Where it can't hear, the page says that instead.
    if chosen.remembers() && !elsewhere && !app.engine.unheard {
        note = format!("{note} {}", t(listens(chosen)));
    }
    let note = s.label(note, 11.5, 400.0, TERTIARY).px(s.px(4.0)).wrap();
    col().w_full().gap(s.px(7.0)).child(group(app, "Playhead", "", [dimmed(tiles, !elsewhere)])).child(note)
}

/// A sample over the design's name. The accent goes round the one that is on: filled with it, as other tiles are,
/// nothing would be seen of a line in the same colour.
fn tile(app: &Tint, design: Playhead, width: f32) -> El {
    let s = app.scale();
    let on = app.settings.playhead == design;
    let inset = s.px(12.0);
    col()
        .key(format!("playhead-{}", design.label().to_lowercase()))
        .size(width, s.px(84.0))
        .items_center()
        .pt(s.px(7.0))
        .gap(s.px(5.0))
        .radius(s.px(11.0))
        .fill(WHITE.alpha(if on { 0.085 } else { 0.04 }))
        .border(1.5, if on { accent() } else { accent().alpha(0.0) })
        .role("radio")
        .label(format!("{}: {}", t(design.label()), t(design.about())))
        .checked(on)
        .focusable(true)
        .hover_group_pointer()
        .hover_fill(WHITE.alpha(0.085))
        .press_scale(PRESSED)
        .on_press(move |app: &mut Tint| app.settings.playhead = design)
        .child(fx::playhead(Of::Sample(design, HERE)).size(width - inset * 2.0, s.px(TALL)).a11y_hidden())
        .child(s.label(t(design.label()), 11.5, 600.0, if on { 1.0 } else { 0.82 }))
}
