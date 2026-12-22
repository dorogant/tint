//! Every material on one page, to look at them side by side:
//! `TINT_BOARD=1 cargo run -p tint-rune-study -- --snap board.png`.

use crate::fixture;
use rune::{App, AppSpec, Color, Cx, El, col, el, row};
use tint_ui::app::{self, Intent, SIZE, Tint};
use tint_ui::backdrop::Backdrop;
use tint_ui::fx::{self, Glow, Metal, On};
use tint_ui::transport::Command;
use tint_ui::theme::label;

pub fn window() -> App<Tint> {
    App::new(AppSpec::new("Tint · materials", SIZE, fixture::app, view)).compositor(fx::Gfx::default())
}

/// A live background filling a window of its own, the made-up song playing and
/// nothing in front of it: `TINT_BACKDROP=mercury` (or any other kind's name)
/// `cargo run -p tint-rune-study -- --snap pool.png --at 4`.
pub fn backdrop() -> App<Tint> {
    fn playing() -> Tint {
        let mut app = fixture::app();
        let named = std::env::var("TINT_BACKDROP").unwrap_or_default();
        app.settings.background.now.kind = Backdrop::ALL.into_iter().find(|kind| kind.name().eq_ignore_ascii_case(&named)).unwrap_or_default();
        app.send_at(0.0, Intent::Transport(Command::TogglePlayPause));
        // `TINT_STILL=1`: with Reduce Motion on, the one picture a kind shows then.
        app.settings.reduce_motion = std::env::var_os("TINT_STILL").is_some();
        // `TINT_SONG=3`: the fourth song's cover gives the colours.
        for _ in 0..std::env::var("TINT_SONG").ok().and_then(|song| song.parse().ok()).unwrap_or(0) {
            app.send_at(0.0, Intent::Transport(Command::Next));
        }
        app
    }
    fn alone(app: &Tint, cx: &mut Cx<Tint>) -> El {
        let (width, height) = cx.window_size();
        let kind = app.settings.background.now.kind;
        app.motion_off(cx.is_reduced_motion());
        col().size(width, height).fill(Color::srgb(0x090b0f)).child(fx::backdrop(kind).absolute(0.0, 0.0).size(width, height))
    }
    let spec = AppSpec { setup: Some(app::setup), poll: Some(app::poll), ..AppSpec::new("Tint · background", SIZE, playing, alone) };
    App::new(spec).on_visibility(app::on_visibility).compositor(fx::Gfx::default())
}

/// Something with detail in it for glass to bend: a line of coloured bars.
fn bars(width: f32, height: f32) -> El {
    let mut line = row().size(width, height).center_y().gap(4.0);
    let count = ((width + 4.0) / 10.0) as usize;
    for index in 0..count {
        let k = index as f32 / count as f32;
        let tall = height * (0.25 + 0.7 * (0.5 + 0.5 * (k * 19.0).sin()) * (0.4 + 0.6 * (k * 3.1).cos().abs()));
        let color = Color::srgb(0xff5fa2).mix(Color::srgb(0xffb14a), k);
        line = line.child(el().size(6.0, tall).radius(3.0).fill(color));
    }
    line
}

fn titled(title: &str, body: El) -> El {
    col().gap(10.0).child(label(title, 11.0, 700.0, 0.6)).child(body)
}

fn view(_: &Tint, cx: &mut Cx<Tint>) -> El {
    let (width, height) = cx.window_size();
    let coin = |metal| fx::plate(fx::metal(metal), 72.0, 72.0, 36.0);
    let metals = row()
        .gap(20.0)
        .center_y()
        .child(coin(Metal::Chrome))
        .child(coin(Metal::Gold))
        .child(coin(Metal::Rose))
        .child(coin(Metal::Gunmetal))
        .child(fx::plate(fx::metal(Metal::Gunmetal), 260.0, 110.0, 26.0))
        .child(fx::plate(fx::metal_rim(Metal::Chrome, 3.0), 180.0, 48.0, 24.0).center().child(label("Tube rim", 13.0, 600.0, 0.9)))
        .child(fx::plate(fx::metal_rim(Metal::Gold, 5.0), 110.0, 110.0, 18.0))
        .child(fx::plate(fx::metal_own(Metal::Chrome), 22.0, 22.0, 11.0))
        .child(fx::plate(fx::metal_own(Metal::Chrome), 44.0, 44.0, 22.0));

    let lens = el()
        .size(520.0, 150.0)
        .child(bars(520.0, 150.0).absolute(0.0, 0.0))
        .child(fx::plate(fx::loupe(), 96.0, 150.0, 48.0).absolute(150.0, 0.0))
        .child(fx::plate(fx::sheet(On::DRAWN, 0.0), 96.0, 150.0, 48.0).absolute(300.0, 0.0));
    let pill = el()
        .size(380.0, 56.0)
        .child(fx::glass_blob(On::BACKGROUND, 0.3, 9).absolute(0.0, 0.0).size(380.0, 56.0).radius(28.0))
        .child(fx::blob(9).absolute(118.0, -7.0).size(120.0, 70.0))
        .child(
            row()
                .size(380.0, 56.0)
                .center_y()
                .child(label("Library", 13.0, 600.0, 0.8).w(120.0).center())
                .child(label("Now Playing", 13.0, 600.0, 1.0).w(120.0).center())
                .child(label("Lyrics", 13.0, 600.0, 0.8).w(120.0).center()),
        );
    // A panel sized by its box, the material stretched under it.
    let panel = col()
        .size(260.0, 150.0)
        .radius(20.0)
        .px(18.0).py(18.0)
        .gap(6.0)
        .child(fx::sheet(On::BACKGROUND, 0.55).absolute(0.0, 0.0).w_full().h_full().radius(20.0))
        .child(label("Frosted panel", 16.0, 700.0, 0.95))
        .child(label("Text sits on a veil of the window's dark.", 12.0, 400.0, 0.7).wrap());
    let fluted = el()
        .size(240.0, 150.0)
        .child(bars(240.0, 150.0).absolute(0.0, 0.0))
        .child(fx::plate(fx::fluted(9.0, 0.2), 200.0, 130.0, 22.0).absolute(20.0, 10.0));
    let glasses = row().gap(28.0).child(titled("LENS, CLEAR AND FROSTED", lens)).child(titled("PANEL", panel)).child(titled("FLUTED", fluted));

    let tile = |colors, seed| fx::plate(fx::mesh_of(colors, seed), 150.0, 96.0, 16.0);
    let meshes = row()
        .gap(16.0)
        .child(tile([0x2b1055, 0x7597de, 0xff7eb3, 0x1b1f4b], 1))
        .child(tile([0x0f3443, 0x34e89e, 0x1cb5e0, 0x000851], 2))
        .child(tile([0x3a1c71, 0xd76d77, 0xffaf7b, 0x2a0845], 3))
        .child(tile([0x16181d, 0x3a4150, 0x7b8698, 0x0c0d10], 4));
    let chip = |slot: El, name: &str| {
        el()
            .size(150.0, 60.0)
            .radius(18.0)
            .center()
            .fill(Color::srgb(0x0c0e13))
            .child(slot.absolute(0.0, 0.0).size(150.0, 60.0).radius(18.0))
            .child(label(name, 13.0, 600.0, 0.9))
    };
    let lights = row()
        .gap(56.0)
        .child(chip(fx::glow(Glow::Soft, 0x56aaff, 1.0, 14.0), "Soft"))
        .child(chip(fx::glow(Glow::Neon, 0x56aaff, 1.0, 10.0), "Neon"))
        .child(chip(fx::glow(Glow::Aura, 0x56aaff, 1.0, 12.0), "Aura"))
        .child(chip(fx::radar(0x56aaff, 34.0, 2.4), "Radar"));

    col()
        .size(width, height)
        .fill(Color::srgb(0x090b0f))
        .child(fx::mesh().absolute(0.0, 0.0).size(width, height))
        .child(
            col()
                .px(36.0).py(36.0)
                .gap(30.0)
                .child(titled("LIQUID METAL", metals))
                .child(glasses)
                .child(titled("BLOB PILL", pill))
                .child(row().gap(48.0).child(titled("MESH", meshes)).child(titled("LIGHT", lights))),
        )
}
