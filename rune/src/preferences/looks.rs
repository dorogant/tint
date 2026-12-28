//! Visualizer, Background and Appearance: everything Settings changes that is seen.

use crate::app::{Intent, Tint};
use crate::backdrop::Backdrop;
use crate::controls::{Kit, PRESSED, Segment, segmented, spelled};
use crate::faces::Face;
use crate::form::{choice, dial, group, line, named, pick, push, switch, words};
use crate::library::gleam;
use crate::settings::{Accent, CoverShape, Language, Pointer, Settings, Shape, Size, Style, Visualizer};
use crate::theme::{WHITE, snappy};
use crate::visuals;
use crate::words::t;
use rune::{Color, Curve, Easing, El, Transition, Tx, el, row};

pub(super) fn visualizer(app: &Tint, width: f32) -> Vec<El> {
    vec![
        group(
            app,
            "Display",
            "Visual only. Audio is sampled about 30 times per second while Tint is active. Playback volume is unchanged.",
            drawing(app),
        ),
        super::playheads::playheads(app, width),
        group(app, "Cover", "How Now Playing shows the album cover. The card keeps its visualizer below it.", cover(app)),
    ]
}

/// How the visualizer is drawn. The popover on the playing cover shows these rows and `cover`'s too.
pub(crate) fn drawing(app: &Tint) -> [El; 4] {
    let look = &app.settings.visualizer;
    let ring = app.settings.cover == CoverShape::Disc;
    [
        switch(app, "show-visualizer", "Show visualizer", "", look.shown, true, |app, on| app.settings.visualizer.shown = on),
        // The card stands on its reflection, so nothing can ring it.
        pick(
            app,
            20,
            "Style",
            &[(Style::Normal, "Normal"), (Style::Circular, "Circular")],
            if ring { look.style } else { Style::Normal },
            look.shown && ring,
            |app, style| app.settings.visualizer.style = style,
        ),
        pick(app, 21, "Shape", &Shape::ALL.iter().map(|shape| (*shape, shape.label())).collect::<Vec<_>>(), look.shape, look.shown, |app, shape| {
            app.settings.visualizer.shape = shape
        }),
        dial(app, "sensitivity", "Sensitivity", look.sensitivity, Visualizer::SENSITIVITY, look.shown, |app, value| {
            app.settings.visualizer.sensitivity = value
        }),
    ]
}

/// How the playing cover is shown.
pub(crate) fn cover(app: &Tint) -> [El; 2] {
    let card = app.settings.cover == CoverShape::Card;
    [
        pick(app, 22, "Cover", &[(CoverShape::Disc, "Disc"), (CoverShape::Card, "Card")], app.settings.cover, true, |app, cover| {
            app.settings.cover = cover
        }),
        // Only the card moves.
        switch(app, "cover-motion", "Cover motion", "", app.settings.cover_motion, card, |app, on| app.settings.cover_motion = on),
    ]
}

pub(super) fn background(app: &Tint, width: f32) -> Vec<El> {
    let look = &app.settings.background;
    let s = app.scale();
    let kinds = visuals::kinds(app, width - s.px(28.0), Backdrop::ALL.len()).py(s.px(14.0));
    let motion = [kinds, visuals::presets(app, s).py(s.px(14.0)), visuals::automatic(app, true)];
    vec![
        group(
            app,
            "Motion",
            "Each kind splits the music into layers. Beams: kicks punch the outer beams, hi-hats light the middle ones, vocals fill the haze with color, and sweeps turn on the beat. Fluid swirls the cover's colors like ink and breathes with the bass. Bass punch sets how hard kicks move the light. The strobe never flashes more than three times a second.",
            motion,
        ),
        group(
            app,
            "Fine-tune",
            "Motion stops when playback pauses. It also stops while another program is in front, unless Second monitor mode is on in Appearance. Reduce Motion keeps the effects still. Live backgrounds use extra energy.",
            visuals::tuning(app, look),
        ),
    ]
}

pub(super) fn appearance(app: &Tint, width: f32) -> Vec<El> {
    let settings = &app.settings;
    let mut hidden: Vec<El> = app
        .library
        .hidden
        .iter()
        .map(|artist| {
            let uri = artist.uri.clone();
            named(
                app,
                &artist.name,
                "",
                push(app, format!("show-{}", artist.uri), "Show", true, move |app, tx| {
                    app.send(tx, Intent::HideArtist { uri: uri.clone(), hidden: false })
                }),
            )
            .key(artist.uri.clone())
        })
        .collect();
    if hidden.is_empty() {
        hidden.push(words(app, "No hidden artists"));
    }
    vec![
        group(
            app,
            "Accent",
            "",
            [
                Some(switch(app, "settings-accent-from-cover", "Accent from cover", "", settings.accent_from_cover, true, |app, on| {
                    app.settings.accent_from_cover = on
                })),
                Some(line(app, "Fixed accent", "", accents(app))),
                crate::appearance::keyboard(app, "settings-light-keyboard"),
            ]
            .into_iter()
            .flatten(),
        ),
        group(
            app,
            "Interface",
            "The computer's own Reduce Motion setting is always respected.",
            [
                sizes(app),
                // In the smallest window the switch has no room beside its name, and stands under it.
                line(app, "Lyrics font", "", faces(app, width - app.scale().px(28.0))).flex_wrap(),
                dial(app, "glass", "Glass intensity", settings.glass, Settings::GLASS, true, |app, value| app.settings.glass = value),
                switch(app, "settings-reduce-motion", "Reduce motion", "", settings.reduce_motion, true, |app, on| app.settings.reduce_motion = on),
                switch(
                    app,
                    "second-monitor",
                    "Second monitor mode",
                    "Everything keeps moving while you work or play in another window. Uses more energy.",
                    settings.second_monitor,
                    !settings.reduce_motion,
                    |app, on| app.settings.second_monitor = on,
                ),
            ],
        ),
        group(
            app,
            "Language",
            "Song titles, artist names and lyrics stay in their original language.",
            [pick(
                app,
                24,
                "Language",
                &Language::ALL.iter().map(|language| (*language, language.label())).collect::<Vec<_>>(),
                settings.language,
                true,
                |app, language| app.settings.language = language,
            )],
        ),
        group(
            app,
            "Under the pointer",
            "Reduce motion turns all of these off. Increased contrast turns off the light.",
            pointer(app),
        ),
        group(
            app,
            "YouTube Music",
            "When off, YouTube Music gets Tint's colors, background, sidebar and player bar. YouTube doesn't endorse this. If its site changes, Tint shows the original look.",
            [switch(app, "youtube-original", "Use YouTube's original look", "", settings.youtube_original, true, |app, on| {
                crate::youtube::redraw(app, !on)
            })],
        ),
        group(
            app,
            "Hidden artists",
            "To hide an artist from Your top artists on Home, right-click it. Spotify's own ranking doesn't change.",
            hidden,
        ),
    ]
}

/// What answers the pointer, each with a switch of its own.
fn pointer(app: &Tint) -> [El; 6] {
    let on = app.settings.pointer;
    let lamp = gleam::has_lamp(app);
    let one = |key, name, about, on, enabled, set: fn(&mut Pointer, bool)| {
        switch(app, key, name, about, on, enabled, move |app, on| set(&mut app.settings.pointer, on))
    };
    // The card has no ring.
    let ring = !app.still.get() && app.settings.cover == CoverShape::Disc;
    [
        one("pointer-tiles", "Tiles on Home", "The cover's light shines through ribbed glass.", on.tiles, lamp, |pointer, on| pointer.tiles = on),
        one("pointer-songs", "Songs in lists", "The same light in the song's row.", on.songs, lamp, |pointer, on| pointer.songs = on),
        one("pointer-sidebar", "Sidebar", "The same light in playlists and albums.", on.sidebar, lamp, |pointer, on| pointer.sidebar = on),
        one("pointer-covers", "Covers", "Light spills around the cover and under its name.", on.covers, lamp, |pointer, on| pointer.covers = on),
        switch(app, "pointer-ring", "Ring around the disc", "On Now Playing, it reaches toward the pointer.", on.ring, ring, |app, on| {
            app.settings.pointer.ring = on;
            // A hand that lies there would hold it out for good: nobody says any more that it has gone.
            app.meter.hand(None);
        }),
        one("pointer-stats", "Stats", "The numbers light up, and the dots near the pointer grow.", on.stats, lamp, |pointer, on| pointer.stats = on),
    ]
}

/// What the words of a song can be set in, each name in the face it is the name of. No wider than
/// `room`: where the names nearly fill that they stand closer together.
fn faces(app: &Tint, room: f32) -> El {
    let s = app.scale();
    let wide = |face: Face| rune::text::measure(t(face.label()), &[], spelled(s, face), None).0;
    let taken: f32 = Face::ALL.iter().map(|face| wide(*face)).sum();
    let air = s.px(13.0).min((room - taken) / (2 * Face::ALL.len()) as f32);
    let choices: Vec<_> = Face::ALL
        .iter()
        .map(|&face| {
            let key = format!("face-{}", face.label().to_lowercase());
            Segment::new(face, key, t(face.label()), wide(face) + air * 2.0).set_in(face)
        })
        .collect();
    segmented(Kit::of(app), 25, s.px(30.0), &choices, app.settings.face, |app: &mut Tint, face, _: &mut Tx| {
        app.settings.face = face
    })
}

/// The four accents as drops of themselves.
fn accents(app: &Tint) -> El {
    let s = app.scale();
    let follows = app.settings.accent_from_cover;
    let (side, gap, rim) = (s.px(26.0), s.px(12.0), s.px(4.0));
    let mut drops = row().gap(gap).role("radiogroup").label(t("Fixed accent"));
    let mut moving = None;
    for (index, &accent) in Accent::ALL.iter().enumerate() {
        let on = app.settings.accent == accent;
        let mut drop = el().key(format!("accent-{}", accent.label().to_lowercase()))
            .size(side, side)
            .radius(side / 2.0)
            .fill(Color::srgb(accent.color()))
            .role("radio")
            .label(t(accent.label()))
            .checked(on)
            .focusable(true)
            .press_scale(PRESSED)
            .on_press(move |app: &mut Tint, tx: &mut Tx| {
                app.settings.accent = accent;
                app.settings.accent_from_cover = false;
                if tx.by_keys() {
                    tx.instant();
                }
            });
        if on && !follows {
            let size = side + 2.0 * rim;
            let fade = Curve::tween(0.1, Easing::EASE_OUT);
            let ring = el().key("accent-ring").size(size, size).radius(size / 2.0).border(1.5, WHITE.alpha(0.85))
                .transition(Transition::opacity()).transition_motion(fade, fade).inert();
            if app.still.get() {
                drop = drop.child(ring.absolute(-rim, -rim));
            } else {
                moving = Some(ring.absolute(index as f32 * (side + gap) - rim, -rim).motion(snappy()));
            }
        }
        drops = drops.child(drop);
    }
    if follows { drops.opacity(0.55) } else { drops.children(moving) }
}

/// How large everything is, and what the window has to say to that.
fn sizes(app: &Tint) -> El {
    let chosen = app.settings.size;
    let small = app.growth.drawn(chosen) != chosen;
    let about = match () {
        _ if small => "This window is too small for it. Make the window larger.",
        _ if app.growth.can() => "On a large screen it grows with the window.",
        _ => "",
    };
    let sizes: Vec<_> = Size::ALL.iter().map(|size| (*size, size.label())).collect();
    let line = line(app, "Interface size", about, choice(app, 23, &sizes, chosen, |app, size| app.settings.size = size));
    // Beside the switch a window like that has room for one word of it to a line.
    if small { line.flex_wrap() } else { line }
}
