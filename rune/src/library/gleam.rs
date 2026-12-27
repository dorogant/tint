//! What the pointer does to the heading of a list's page: it carries a lamp along, behind the ribbed glass
//! (`backdrop::band`) and over the cover (`backdrop::gloss`), and the cover leans toward it. Another lights what it is on
//! elsewhere in the library (`backdrop::tiles`): the two are never in each other's way, and one goes out while the other
//! comes on.
//!
//! None of it builds a view. The handlers move bound values, Rune carries them on springs, and
//! the compositor reads where the lamp has got to off an element that shows nothing. With motion
//! off there is none of it.

use crate::app::Tint;
use crate::backdrop::band::{Of, number};
use crate::backdrop::tiles::Cast;
use crate::fx;
use crate::model::ArtId;
use crate::theme::eyes;
use rune::{El, Live, PointerEvent, Spring, Tx, el};
use std::cell::{Cell, RefCell};

/// How far the cover leans where the pointer is at its edge, in radians (7°).
const LEAN: f32 = 0.12;

/// The cover of the heading in small that Settings has it tried on (`preferences::behind`).
pub(crate) const TRIED: &str = "behind-cover";

/// Which of the two lamps is meant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Over {
    Heading,
    Tiles,
}

impl Over {
    /// The window's element that is where the lamp is, and seen as much as it is lit.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Over::Heading => "heading-lamp",
            Over::Tiles => "tiles-lamp",
        }
    }
}

/// A light the pointer carries along.
struct Lamp {
    /// Where in the window it is, and how brightly it is lit.
    at: Live<[f32; 2]>,
    lit: Live<f32>,
    /// It was put there since the last picture, and not moved.
    put: Cell<bool>,
}

impl Default for Lamp {
    fn default() -> Lamp {
        Lamp { at: Live::new([0.0; 2]), lit: Live::new(0.0), put: Cell::new(false) }
    }
}

impl Lamp {
    fn light(&self, at: [f32; 2]) {
        if self.lit.get() > 0.0 {
            self.at.set(at);
        } else {
            self.at.snap(at);
            self.put.set(true);
        }
        self.lit.set(1.0);
    }

    fn out(&self) {
        self.lit.set(0.0);
    }
}

pub(crate) struct Gleam {
    /// How the cover is turned about its upright middle, and about its level one, and how large it is drawn.
    turn: [Live<f32>; 2],
    lift: Live<f32>,
    heading: Lamp,
    tiles: Lamp,
    /// Where in the window the pointer is, while it is over the library.
    hand: Cell<Option<[f32; 2]>>,
    /// Left, top, right and bottom of all that it could light there as of the last picture, in points.
    places: RefCell<Vec<[f32; 4]>>,
}

impl Default for Gleam {
    fn default() -> Gleam {
        Gleam {
            turn: [Live::new(0.0), Live::new(0.0)],
            lift: Live::new(1.0),
            heading: Lamp::default(),
            tiles: Lamp::default(),
            hand: Cell::default(),
            places: RefCell::default(),
        }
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

    /// The pointer is there in the library, or has left it. The lamp is lit only where there is something for it to
    /// light: each time it moves the window is drawn, and a hand crosses much that shows nothing of it.
    fn goes(&self, hand: Option<[f32; 2]>) {
        self.hand.set(hand);
        match hand.filter(|hand| self.places.borrow().iter().any(|place| within(*hand, *place))) {
            Some(at) => self.tiles.light(at),
            None => self.tiles.out(),
        }
    }

    /// Where the pointer is over the library. What lies under it there is lit without that it moves, when a list goes
    /// by. The lamp comes after it.
    pub(crate) fn hand(&self) -> Option<[f32; 2]> {
        self.hand.get()
    }

    /// The window was drawn with `places` in it that the pointer can light.
    pub(crate) fn shows(&self, places: impl Iterator<Item = [f32; 4]>) {
        let mut were = self.places.borrow_mut();
        were.clear();
        were.extend(places);
        // The library has gone, or has nothing to light, and no pointer leaves what isn't there any more.
        if were.is_empty() {
            self.hand.take();
        }
    }

    /// Whether the lamp was put where it is since this was asked last. It leaves no wake then.
    pub(crate) fn was_put(&self, over: Over) -> bool {
        self.lamp(over).put.take()
    }

    fn lamp(&self, over: Over) -> &Lamp {
        match over {
            Over::Heading => &self.heading,
            Over::Tiles => &self.tiles,
        }
    }
}

fn within([x, y]: [f32; 2], [left, top, right, bottom]: [f32; 4]) -> bool {
    x >= left && x < right && y >= top && y < bottom
}

/// Whether the pointer carries a lamp. That lights the ground of the heading's words, so there is none while
/// the system asks for contrast.
pub(crate) fn has_lamp(app: &Tint) -> bool {
    !app.still.get() && !eyes().strong
}

/// Whether the pointer lights what `cast` is for: the listener can turn each off by itself, but for the
/// two services at the first start.
pub(crate) fn lights(app: &Tint, cast: Cast) -> bool {
    let on = &app.settings.pointer;
    has_lamp(app)
        && match cast {
            Cast::Tile => on.tiles,
            Cast::Row { .. } => on.songs,
            Cast::Side { .. } => on.sidebar,
            Cast::Spill { .. } => on.covers,
            Cast::Card => on.stats,
            Cast::Door => true,
        }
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

/// `page`, whose uppermost `tall` points are its heading: there the lamp is lit.
pub(crate) fn lit(app: &Tint, page: El, tall: f32) -> El {
    if !has_lamp(app) {
        return page;
    }
    page.on_pointer_move_local(move |app: &mut Tint, at: PointerEvent, tx: &mut Tx| {
        tx.live_only();
        let lamp = &app.browse.gleam.heading;
        if at.y < tall && !at.touch() { lamp.light([at.window_x, at.window_y]) } else { lamp.out() }
    })
    .on_hover_change(|app: &mut Tint, over: bool, tx: &mut Tx| {
        tx.live_only();
        if !over {
            app.browse.gleam.heading.out();
        }
    })
}

/// `library`, with its pages and its sidebar: whatever in it has `fx::ribs` is lit under the pointer.
pub(crate) fn followed(app: &Tint, library: El) -> El {
    if !has_lamp(app) {
        return library;
    }
    library
        .on_pointer_move_local(|app: &mut Tint, at: PointerEvent, tx: &mut Tx| {
            tx.live_only();
            app.browse.gleam.goes((!at.touch()).then_some([at.window_x, at.window_y]));
        })
        .on_hover_change(|app: &mut Tint, over: bool, tx: &mut Tx| {
            tx.live_only();
            if !over {
                app.browse.gleam.goes(None);
            }
        })
}

/// The light of `art`, or of the gradient that what is at `uri` and has no picture has, for something under whose first
/// child it is and whose corners are `radius` round. None where the pointer doesn't light that.
pub(crate) fn ribs(app: &Tint, art: Option<&ArtId>, uri: &str, cast: Cast, radius: f32) -> Option<El> {
    lights(app, cast).then(|| {
        let of = art.map_or_else(
            || {
                let (colors, seed) = super::face(uri);
                Of::Mesh(colors, seed.into())
            },
            |art| Of::Cover(number(art)),
        );
        fx::under(fx::ribs(of, cast), radius)
    })
}

/// Belong in the window at its upper left corner, and show nothing: they are where the two lamps are.
pub(crate) fn lamps(app: &Tint) -> Vec<El> {
    if !has_lamp(app) {
        return Vec::new();
    }
    let lamp = |over: Over| {
        let lamp = app.browse.gleam.lamp(over);
        let (at, lit) = (lamp.at.smooth(Spring::new(0.16, 0.0)), lamp.lit.smooth(Spring::new(0.35, 0.0)));
        el().key(over.key()).absolute(0.0, 0.0).size(1.0, 1.0).inert().a11y_hidden().live_offset(at).live_opacity(lit)
    };
    vec![lamp(Over::Heading), lamp(Over::Tiles)]
}
