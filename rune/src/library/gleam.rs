//! What the pointer does to the heading of a list's page: it carries a lamp along, behind the ribbed glass
//! (`backdrop::band`) and over the cover (`backdrop::gloss`), and the cover leans toward it. The same lamp lights Home's
//! tiles (`backdrop::tiles`).
//!
//! None of it builds a view. The handlers move bound values, Rune carries them on springs, and
//! the compositor reads where the lamp has got to off an element that shows nothing. With motion
//! off there is none of it.

use crate::app::Tint;
use crate::fx;
use crate::model::ArtId;
use crate::theme::eyes;
use rune::{El, Live, PointerEvent, Spring, Tx, el};
use std::cell::Cell;

/// How far the cover leans where the pointer is at its edge, in radians (7°).
const LEAN: f32 = 0.12;

/// The window's element that is where the lamp is, and seen as much as it is lit.
pub(crate) const LAMP: &str = "heading-lamp";
/// The cover of the heading in small that Settings has it tried on (`preferences::behind`).
pub(crate) const TRIED: &str = "behind-cover";

/// What the lamp is behind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Over {
    #[default]
    Heading,
    Tiles,
}

pub(crate) struct Gleam {
    /// How the cover is turned about its upright middle, and about its level one, and how large it is drawn.
    turn: [Live<f32>; 2],
    lift: Live<f32>,
    /// Where in the window the lamp is, and how brightly it is lit.
    lamp: Live<[f32; 2]>,
    lit: Live<f32>,
    /// It was put there since the last picture, and not moved.
    put: Cell<bool>,
    over: Cell<Over>,
}

impl Default for Gleam {
    fn default() -> Gleam {
        Gleam { turn: [Live::new(0.0), Live::new(0.0)], lift: Live::new(1.0), lamp: Live::new([0.0; 2]), lit: Live::new(0.0), put: Cell::new(false), over: Cell::default() }
    }
}

impl Gleam {
    /// The pointer is over the cover, `at` of it from its middle: -1 to 1 across and down.
    fn lean(&self, at: [f32; 2]) {
        // The side it is over comes nearer.
        self.turn[0].set(-at[0] * LEAN);
        self.turn[1].set(at[1] * LEAN);
        self.lift.set(1.02);
    }

    fn flat(&self) {
        self.turn.iter().for_each(|turn| _ = turn.set(0.0));
        self.lift.set(1.0);
    }

    fn light(&self, over: Over, at: [f32; 2]) {
        // From one to the other it doesn't go through the window, but is lit anew.
        if self.over.replace(over) != over {
            self.lit.snap(0.0);
        }
        if self.lit.get() > 0.0 {
            self.lamp.set(at);
        } else {
            self.lamp.snap(at);
            self.put.set(true);
        }
        self.lit.set(1.0);
    }

    fn out(&self) {
        self.lit.set(0.0);
    }

    /// Where the pointer is in the window, if it carries the lamp there now. The lamp comes after it.
    pub(crate) fn pointer(&self, over: Over) -> Option<[f32; 2]> {
        (self.over.get() == over && self.lit.get() > 0.0).then(|| self.lamp.get())
    }

    pub(crate) fn is_over(&self, over: Over) -> bool {
        self.over.get() == over
    }

    /// Whether the lamp was put where it is since this was asked last. It leaves no wake then.
    pub(crate) fn was_put(&self) -> bool {
        self.put.take()
    }
}

/// Whether the pointer carries a lamp. That lights the ground of the heading's words, so there is none while
/// the system asks for contrast.
pub(crate) fn has_lamp(app: &Tint) -> bool {
    !app.still.get() && !eyes().strong
}

/// `cover`, which shows `art` or a gradient, `side` points a side with its corners `radius` round: the lamp
/// lights it. What does lies in it, and is on it while it flies.
pub(crate) fn glossy(app: &Tint, cover: El, art: Option<&ArtId>, side: f32, radius: f32) -> El {
    if app.still.get() { cover } else { cover.child(fx::gloss(art).absolute(0.0, 0.0).size(side, side).radius(radius)) }
}

/// `cover`, `side` points a side, as it leans to the pointer. It stands in a box that doesn't lean, or the
/// pointer would be off its edge as soon as that turned.
pub(crate) fn leaning(app: &Tint, cover: El, side: f32) -> El {
    let stands = el().size(side, side);
    if app.still.get() {
        return stands.child(cover);
    }
    let gleam = &app.browse.gleam;
    let lean = || Spring::new(0.4, 0.1);
    let turned = el()
        .key("cover-turn")
        .size(side, side)
        // As the card on Now Playing: enough to read as depth, too far to distort the artwork.
        .perspective(side * 2.8)
        .live_rotate_y(gleam.turn[0].smooth(lean()))
        .live_rotate_x(gleam.turn[1].smooth(lean()))
        .live_scale(gleam.lift.smooth(lean()))
        .child(cover);
    stands
        .key("cover-stands")
        .on_pointer_move_local(move |app: &mut Tint, at: PointerEvent, tx: &mut Tx| {
            tx.live_only();
            if !at.touch() {
                app.browse.gleam.lean([at.x / at.w, at.y / at.h].map(|share| (share * 2.0 - 1.0).clamp(-1.0, 1.0)));
            }
        })
        .on_hover_change(|app: &mut Tint, over: bool, tx: &mut Tx| {
            tx.live_only();
            if !over {
                app.browse.gleam.flat();
            }
        })
        .child(turned)
}

/// `page`, whose uppermost `tall` points are its heading, or Home's tiles: there the lamp is lit.
pub(crate) fn lit(app: &Tint, page: El, over: Over, tall: f32) -> El {
    if !has_lamp(app) {
        return page;
    }
    page.on_pointer_move_local(move |app: &mut Tint, at: PointerEvent, tx: &mut Tx| {
        tx.live_only();
        if at.y < tall && !at.touch() {
            app.browse.gleam.light(over, [at.window_x, at.window_y]);
        } else {
            app.browse.gleam.out();
        }
    })
    .on_hover_change(|app: &mut Tint, over: bool, tx: &mut Tx| {
        tx.live_only();
        if !over {
            app.browse.gleam.out();
        }
    })
}

/// Belongs in the window at its upper left corner, and shows nothing: it is where the lamp is.
pub(crate) fn lamp(app: &Tint) -> Option<El> {
    let gleam = &app.browse.gleam;
    let (at, lit) = (gleam.lamp.smooth(Spring::new(0.16, 0.0)), gleam.lit.smooth(Spring::new(0.35, 0.0)));
    let lamp = el().key(LAMP).absolute(0.0, 0.0).size(1.0, 1.0).inert().a11y_hidden();
    has_lamp(app).then(|| lamp.live_offset(at).live_opacity(lit))
}
