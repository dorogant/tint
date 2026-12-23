//! What is behind the heading of a list's page (`backdrop::behind`): a heading in small to try it on, the versions
//! there are, and all that can be set.

use crate::app::Tint;
use crate::backdrop::band::RIB;
use crate::form::{dial, group, line, push, switch, tiles, words};
use crate::fx;
use crate::icons::{CREST, LAID, LOOKS_OUT, PLUCKED, SPLIT, SWIMS};
use crate::library::{face, gleam, picture};
use crate::settings::{Behind, Heading};
use crate::theme::WHITE;
use crate::words::t;
use rune::{El, Icon, TextStyle, col, el, spacer, text};

/// How tall the heading in small is, and its cover, in Compact points.
const TALL: f32 = 148.0;
const COVER: f32 = 100.0;

/// The heading of the album the playing song is on, in small, with the glass behind it. It stands over what is
/// scrolled, so that each knob is seen at work.
pub(super) fn stage(app: &Tint, width: f32) -> El {
    let s = app.scale();
    let (tall, side) = (s.px(TALL), s.px(COVER));
    let edge = (tall - side) / 2.0;
    let track = app.player.track.as_ref();
    let uri = track.and_then(|track| track.album.as_ref()?.uri.as_deref()).unwrap_or("spotify:album:none");
    let art = app.cover();
    let wide = if app.settings.heading.behind.uncovers() { width } else { COVER };
    let light = match art.filter(|art| app.art.get(art, s.px(wide)).is_some()) {
        Some(art) => fx::band(art),
        None => {
            let (colors, seed) = face(uri);
            fx::band_of(colors, seed)
        }
    };
    let rib = s.px(RIB * app.settings.heading.ribs);
    let radius = s.px(12.0);
    let mut stage = el()
        .key("behind-stage")
        .size(width, tall)
        .radius(radius)
        .clip_rounded(radius)
        .fill(WHITE.alpha(0.02))
        .child(light.key("behind-band").pin(Some(-rib), Some(0.0), Some(-rib), Some(0.0)).a11y_hidden())
        .child(picture(app, art, uri, side, s.px(9.0)).key(gleam::TRIED).absolute(edge, edge));
    if let Some(track) = track {
        let room = width - side - 3.0 * edge;
        let name = track.album.as_ref().map_or(&track.name, |album| &album.name);
        let chip = text(t("Album").to_uppercase()).font(TextStyle::new(s.type_size(10.0), 700.0).tracking(0.8)).color(WHITE.alpha(0.72));
        let said = col()
            .absolute(side + 2.0 * edge, edge)
            .size(room, side)
            .gap(s.px(4.0))
            .child(spacer())
            .child(chip)
            .child(s.line(name, 26.0, 800.0, 0.87, room))
            .child(s.line(&track.artist_line(), 12.5, 500.0, 0.72, room))
            .child(spacer());
        stage = stage.child(said);
    }
    gleam::lit(app, stage, gleam::Over::Heading, tall)
}

/// What stands for a version: the thing it is made of, in a few lines.
fn mark(behind: Behind) -> &'static Icon {
    match behind {
        Behind::Wave => &CREST,
        Behind::Strings => &PLUCKED,
        Behind::Prism => &SPLIT,
        Behind::Blocks => &LAID,
        Behind::Koi => &SWIMS,
        Behind::Record => &LOOKS_OUT,
    }
}

pub(super) fn rows(app: &Tint, width: f32) -> Vec<El> {
    let s = app.scale();
    let heading = app.settings.heading;
    let versions = tiles(app, "Behind an album", width - s.px(28.0), 3, Behind::ALL.iter().map(|&behind| {
        let press = move |app: &mut Tint| app.settings.heading.behind = behind;
        (format!("behind-{}", behind.label().to_lowercase()), mark(behind), behind.label(), behind.about(), behind == heading.behind, press)
    }));
    let own = heading.behind.knobs().into_iter().zip(heading.knobs()).enumerate();
    const KNOBS: [&str; 3] = ["behind-knob-0", "behind-knob-1", "behind-knob-2"];
    let mut knobs: Vec<El> = own
        .map(|(knob, ((name, range), set))| dial(app, KNOBS[knob], name, set, range, true, move |app, to| app.settings.heading.turn(knob, to)))
        .collect();
    let pieces = if heading.behind == Behind::Blocks { "Size" } else { "Ribs" };
    knobs.push(dial(app, "behind-ribs", pieces, heading.ribs, Heading::RIBS, true, |app, to| app.settings.heading.ribs = to));
    knobs.push(dial(app, "behind-light", "Light", heading.light, Heading::LIGHT, true, |app, to| app.settings.heading.light = to));
    let reset = push(app, "behind-reset", "Reset", !heading.is_as_designed(), |app: &mut Tint, _| app.settings.heading.as_designed());
    knobs.push(line(app, "As it was designed", "", reset));
    let stirs = "The cover stirs it as it lands";
    knobs.push(switch(app, "behind-lands", stirs, "It flies to its place when a page opens.", heading.lands, true, |app, on| {
        app.settings.heading.lands = on
    }));
    vec![
        group(app, "Glass", "", [versions.py(s.px(14.0)), words(app, heading.behind.about())]),
        group(app, "Fine-tune", "It is behind playlists, artists and Songs as well. Reduce Motion keeps it still.", knobs),
    ]
}
