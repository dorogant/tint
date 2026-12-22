//! The Appearance popover: what the interface's round faces are cast in, and the
//! two switches the Mac keeps behind the same button (`RootView`'s Appearance menu).

use crate::app::Tint;
use crate::controls::{Kit, PRESSED, toggle};
use crate::fx::{self, Metal};
use crate::theme::{SECONDARY, TERTIARY, WHITE, snappy};
use crate::words::t;
use rune::{Align, El, Side, Spring, Tx, col, el, row, spacer};

/// The open popover. Drawn only while it is open.
pub fn panel(app: &Tint) -> El {
    let s = app.scale();
    s.popover()
        .key("appearance-panel")
        .role("dialog")
        .label(t("Appearance"))
        .w(s.px(312.0))
        .gap(s.px(18.0))
        .px(s.px(20.0))
        .py(s.px(18.0))
        .child(s.label(t("Appearance"), 18.0, 700.0, 1.0))
        .child(col().gap(s.px(14.0)).child(caption(app, t("METAL"))).child(metals(app)))
        .child(
            col()
                .gap(s.px(14.0))
                .child(switch(
                    app,
                    "accent-from-cover",
                    "Accent from cover",
                    "What is on takes a colour from the playing cover.",
                    app.settings.accent_from_cover,
                    |app, on, _| app.settings.accent_from_cover = on,
                ))
                .child(switch(
                    app,
                    "reduce-motion",
                    "Reduce motion",
                    "Nothing flies, springs or flows.",
                    app.settings.reduce_motion,
                    |app, on, _| app.settings.reduce_motion = on,
                )),
        )
        .anchored_fit("tool-appearance", Side::Bottom, Align::End, s.px(8.0))
        .modal(true, |app: &mut Tint| app.toolbar.appearance = false)
}

fn caption(app: &Tint, words: &str) -> El {
    app.scale().label(words, 10.5, 700.0, TERTIARY)
}

/// The four metals as coins of themselves. The ring round the one in use
/// travels to the next one picked.
fn metals(app: &Tint) -> El {
    let s = app.scale();
    let worn = app.settings.metal;
    let (coin, cell, ring) = (s.px(40.0), s.px(68.0), s.px(50.0));
    let travel = if app.still.get() { Spring::NONE } else { snappy() };
    let mut choices = row().h(coin + s.px(26.0)).role("radiogroup").label(t("Metal"));
    for (index, metal) in Metal::ALL.into_iter().enumerate() {
        let chosen = metal == worn;
        if chosen {
            let left = cell * index as f32 + (cell - ring) / 2.0;
            let mark = el().key("metal-ring").size(ring, ring).radius(ring / 2.0).border(1.5, WHITE.alpha(0.85));
            choices = choices.child(mark.absolute(left, (coin - ring) / 2.0).motion(travel));
        }
        choices = choices.child(
            col()
                .key(format!("metal-{}", metal.name().to_lowercase()))
                .w(cell)
                // On a column this centres across it.
                .center_y()
                .gap(s.px(10.0))
                .role("radio")
                .label(t(metal.name()))
                .focusable(true)
                .checked(chosen)
                .hover_group_pointer()
                .press_scale(PRESSED)
                .on_press(move |app: &mut Tint| app.settings.metal = metal)
                .child(fx::plate(fx::metal_own(metal), coin, coin, coin / 2.0).group_scale(1.06))
                .child(s.label(t(metal.name()), 11.0, 600.0, if chosen { 0.96 } else { SECONDARY })),
        );
    }
    choices
}

/// A line with a switch at its end.
fn switch(
    app: &Tint,
    key: &'static str,
    name: &'static str,
    about: &'static str,
    on: bool,
    flip: impl Fn(&mut Tint, bool, &mut Tx) + 'static,
) -> El {
    let s = app.scale();
    let (name, about) = (t(name), t(about));
    let words = col().gap(s.px(2.0)).shrink().child(s.label(name, 13.0, 600.0, 0.95)).child(s.label(about, 11.5, 400.0, SECONDARY).wrap());
    row().w_full().center_y().gap(s.px(14.0)).child(words).child(spacer()).child(toggle(Kit::of(app), key, name, on, flip))
}
