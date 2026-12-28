//! The Appearance popover: what the interface's round faces are cast in, and the
//! switches the Mac keeps behind the same button (`RootView`'s Appearance menu).

use crate::app::{Keyboard, Tint};
use crate::controls::{Kit, Segment, segmented};
use crate::form::{line, segment, switch};
use crate::fx::Metal;
use crate::words::t;
use rune::{El, Tx};

/// The open popover. Drawn only while it is open.
pub fn panel(app: &Tint) -> El {
    let s = app.scale();
    crate::toolbar::tool_panel(app, "tool-appearance", s.px(300.0))
        .key("appearance-panel")
        .role("dialog")
        .label(t("Appearance"))
        .px(s.px(14.0))
        .pt(s.px(14.0))
        .pb(s.px(6.0))
        .child(s.label(t("Appearance"), 15.0, 700.0, 1.0).pb(s.px(4.0)))
        .child(line(app, "Metal", "", metals(app)))
        .child(switch(
            app,
            "accent-from-cover",
            "Accent from cover",
            "What is on takes a colour from the playing cover.",
            app.settings.accent_from_cover,
            true,
            |app, on| app.settings.accent_from_cover = on,
        ))
        .children(keyboard(app, "light-keyboard"))
        .child(switch(
            app,
            "reduce-motion",
            "Reduce motion",
            "Nothing flies, springs or flows.",
            app.settings.reduce_motion,
            true,
            |app, on| app.settings.reduce_motion = on,
        ))
}

/// The switch for the keyboard's lights, where the system lets them be changed. It says so when
/// there is no keyboard to do that with: nothing else would tell.
pub(crate) fn keyboard(app: &Tint, key: &'static str) -> Option<El> {
    let lit = app.settings.light_keyboard;
    let about = match app.keyboard {
        Keyboard::Missing if lit => "Windows can't light your keyboard. OpenRGB may: open it, and press Start Server under SDK Server.",
        Keyboard::UnknownToOpenRgb if lit => "OpenRGB is open, and finds no keyboard it can light.",
        Keyboard::OpenRgb if lit => "In the playing cover's colour, through OpenRGB.",
        Keyboard::Windows if lit => "In the playing cover's colour, while Tint is in front.",
        _ => "In the playing cover's colour.",
    };
    (app.keyboard != Keyboard::Dark).then(|| switch(app, key, "Light up the keyboard", about, lit, true, |app, on| app.settings.light_keyboard = on))
}

/// The metals, a coin of each before its name.
fn metals(app: &Tint) -> El {
    let s = app.scale();
    let choices = Metal::ALL.map(|metal| {
        let name = t(metal.name());
        Segment::new(metal, format!("metal-{}", metal.name().to_lowercase()), name, segment(s, name)).with_coin(s, metal)
    });
    segmented(Kit::of(app), 26, s.px(30.0), &choices, app.settings.metal, |app: &mut Tint, metal, _: &mut Tx| {
        app.settings.metal = metal
    })
}
