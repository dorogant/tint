//! The Mix page. With no mix on it asks what one should be like. While one
//! plays it shows how far it has come, what comes next, and the switches that
//! change that.

use super::{Action, Energy, Length, Mix, Mood, Recipe, SHOWN, Saved, Source, Stage, progress};
use crate::app::{Intent, Tint};
use crate::components::{coin, cover, note, swapped};
use crate::controls::{Kit, PRESSED, Segment, segmented, toggle};
use crate::form;
use crate::fx;
use crate::icons::{CHECK, CLOSE, INFO, PLAY};
use crate::library::song::{answering, keep};
use crate::model::Track;
use crate::player::progress::heard;
use crate::theme::{BLACK, SECONDARY, Scale, TERTIARY, WHITE, accent, accent_hex, duration, hover};
use crate::words::t;
use rune::{Align, Color, Curve, Easing, El, Icon, TextStyle, Transition, Tx, col, el, icon, row, spacer, text};

/// The card's face for each `Mood`: cold and dark for the sad ones, warm for the happy.
const FACES: [[u32; 4]; Mood::ALL.len()] = [
    [0x090d1f, 0x1b2c6e, 0x4a63c4, 0x0d1630],
    [0x0a161c, 0x17566a, 0x57b0bd, 0x111a33],
    [0x0b1626, 0x3b3aa0, 0x56aaff, 0x16122e],
    [0x1d1322, 0x9c4a52, 0xf0b266, 0x251a38],
    [0x26112c, 0xb0387e, 0xffbe55, 0x33163c],
];

/// The switches' glass, one number each in the window: 31 to 36 are the
/// questions, 37 and 38 a running mix's mood and energy.
const QUESTIONS: u8 = 31;
const STEERING: u8 = 37;

pub(crate) fn page(app: &Tint, width: f32) -> El {
    let s = app.scale();
    let body = if app.mix.is_on() { playing(app, width) } else { questions(app, width) };
    // The card is there before and after. What is on it and under it gives way, each part by itself.
    let goes = Transition::asymmetric(Transition::none(), Transition::opacity());
    let body = body.transition(goes).transition_motion(Curve::tween(0.1, Easing::EASE_OUT), Curve::tween(0.1, Easing::EASE_IN));
    col()
        .key("mix")
        .w(width)
        .gap(s.px(20.0))
        .mount_whole()
        .child(s.label(t("Mix"), 32.0, 800.0, 0.94).role("heading").h(s.px(38.0)))
        .child(body)
}

fn ask(app: &mut Tint, tx: &Tx, action: Action) {
    app.send(tx, Intent::Mix(action));
}

// MARK: Parts of both

/// Room for a switch and what it sets on one line, in both languages.
fn is_wide(s: Scale, width: f32) -> bool {
    width >= s.px(660.0)
}

/// The card at the top of the page, in the colours of a mood. The livelier the
/// mix, the more of them come through.
fn card(app: &Tint, recipe: &Recipe, width: f32) -> El {
    let s = app.scale();
    let corner = s.px(18.0);
    let mood = recipe.mood as usize;
    let veil = match recipe.energy {
        Energy::Calm => 0.44,
        Energy::Any => 0.3,
        Energy::Energetic => 0.16,
    };
    col()
        .key("mix-card")
        .w(width)
        .px(s.px(22.0))
        .py(s.px(22.0))
        .radius(corner)
        .fill(WHITE.alpha(0.05))
        // Keyed by mood: a change of mood fades one face into the other.
        .child(fx::under(fx::mesh_of(FACES[mood], mood as u8), corner).key(format!("mix-face-{mood}")))
        .child(fx::under(el().fill(Color::srgb(0x080a10).alpha(veil)), corner).key("mix-veil"))
}

/// Something the page has to say: how the last mix ended, or what went wrong.
fn notice(app: &Tint, key: &'static str, glyph: &'static Icon, words: &str) -> El {
    note(app, glyph, words).key(key).w_full()
}

/// All it has to say, closer together than the parts of the page are.
fn said(app: &Tint, notices: Vec<El>) -> Option<El> {
    (!notices.is_empty()).then(|| col().key("mix-said").w_full().gap(app.scale().px(8.0)).children(notices))
}

/// A switch between `choices`, whose buttons are keyed `{key}-0` and on.
fn switch<T: Copy + PartialEq + 'static>(app: &Tint, blob: u8, key: &str, choices: &[(T, &str)], chosen: T, set: impl Fn(&mut Tint, T, &mut Tx) + 'static) -> El {
    let s = app.scale();
    let segments: Vec<_> = choices
        .iter()
        .enumerate()
        .map(|(index, (value, label))| Segment::new(*value, format!("{key}-{index}"), t(label), form::segment(s, t(label))))
        .collect();
    segmented(Kit::of(app), blob, s.px(30.0), &segments, chosen, None, set)
}

/// A row that asks or sets one thing: its switch beside it where there is room
/// and under it where there isn't.
fn asked(app: &Tint, wide: bool, name: &str, about: &str, control: El) -> El {
    if wide {
        return form::line(app, name, about, control);
    }
    let s = app.scale();
    let mut words = col().gap(s.px(2.0)).child(s.label(t(name), 13.0, 500.0, 0.95));
    if !about.is_empty() {
        words = words.child(s.label(t(about), 11.5, 400.0, SECONDARY).wrap());
    }
    col().w_full().py(s.px(11.0)).gap(s.px(9.0)).child(words).child(control)
}

fn choices<T: Copy>(all: &'static [T], label: fn(T) -> &'static str) -> Vec<(T, &'static str)> {
    all.iter().map(|value| (*value, label(*value))).collect()
}

// MARK: The questions

fn questions(app: &Tint, width: f32) -> El {
    let s = app.scale();
    let mix = &app.mix;
    let recipe = app.settings.mix;
    let ending = mix.ending.map(|ending| notice(app, "mix-ending", &CHECK, t(ending.words())));
    let problem = mix.problem.map(|problem| notice(app, "mix-problem", &INFO, t(problem.words())));
    let body = col().key("mix-questions").w(width).gap(s.px(20.0)).children(said(app, ending.into_iter().chain(problem).collect()));
    let wide = is_wide(s, width);
    let heard = [(true, Saved::LeaveOut.label()), (false, Saved::Allow.label())];
    let rows = [
        // A mix of liked songs alone is made of them, and starts from nothing.
        form::dimmed(
            asked(app, wide, "Start from", "The songs the mix looks for neighbours of.", {
                switch(app, QUESTIONS, "mix-source", &choices(Source::ALL, Source::label), recipe.source, |app, source, _| app.settings.mix.source = source)
            }),
            recipe.saved != Saved::Only,
        ),
        asked(app, wide, "Liked songs", "Whether songs you've already saved may appear.", {
            switch(app, QUESTIONS + 1, "mix-saved", &choices(Saved::ALL, Saved::label), recipe.saved, |app, saved, _| app.settings.mix.saved = saved)
        }),
        asked(app, wide, "Songs I've heard", "Anything already played in Tint on this computer.", {
            switch(app, QUESTIONS + 2, "mix-heard", &heard, recipe.unheard, |app, unheard, _| app.settings.mix.unheard = unheard)
        }),
        asked(app, wide, "Mood", "From sad to happy.", {
            switch(app, QUESTIONS + 3, "mix-mood", &choices(Mood::ALL, Mood::label), recipe.mood, |app, mood, _| app.settings.mix.mood = mood)
        }),
        asked(app, wide, "Energy", "From calm to driving.", {
            switch(app, QUESTIONS + 4, "mix-energy", &choices(Energy::ALL, Energy::label), recipe.energy, |app, energy, _| app.settings.mix.energy = energy)
        }),
        asked(app, wide, "Length", "How long the mix runs.", {
            switch(app, QUESTIONS + 5, "mix-length", &choices(Length::ALL, Length::label), recipe.length, |app, length, _| app.settings.mix.length = length)
        }),
    ];
    let note = "Suggestions come from ReccoBeats, an independent service. The songs the mix starts from are sent there; nothing about your account is.";
    let answers = form::dimmed(form::group(app, "", note, rows), mix.stage == Stage::Idle).key("mix-answers");
    body.child(invitation(app, &recipe, width)).child(swapped(app, answers))
}

/// What the answers come to, and the button that makes it.
fn invitation(app: &Tint, recipe: &Recipe, width: f32) -> El {
    let s = app.scale();
    let choosing = app.mix.stage == Stage::Choosing;
    let mut wanted = vec![t(recipe.length.label())];
    if recipe.mood != Mood::Any {
        wanted.push(t(recipe.mood.label()));
    }
    if recipe.energy != Energy::Any {
        wanted.push(t(recipe.energy.label()));
    }
    let mut made_of = Vec::new();
    match recipe.saved {
        Saved::LeaveOut => made_of.extend([t(recipe.source.label()), t("No liked songs")]),
        Saved::Allow => made_of.push(t(recipe.source.label())),
        Saved::Only => made_of.push(t("Only liked songs")),
    }
    if recipe.unheard {
        made_of.push(t("Nothing I've heard"));
    }
    let side = s.px(52.0);
    let action = if choosing {
        let dot = s.px(12.0);
        let waiting = el()
            .size(side, side)
            .center()
            .child(el().size(dot, dot).radius(dot / 2.0).fill(accent()).child(fx::under(fx::radar(accent_hex(), s.px(20.0), 1.6), dot / 2.0)));
        row()
            .key("mix-choosing")
            .h(side)
            .center_y()
            .gap(s.px(8.0))
            .child(waiting)
            .child(s.label(t("Choosing songs…"), 14.0, 600.0, 0.95).role("status"))
            .child(form::push(app, "mix-cancel", "Cancel", true, |app: &mut Tint, tx: &mut Tx| ask(app, tx, Action::Stop)).ml(s.px(8.0)))
    } else {
        row()
            .key("mix-create")
            .h(side)
            .self_start()
            .center_y()
            .gap(s.px(13.0))
            .pr(s.px(14.0))
            .role("button")
            .label(t("Create mix"))
            .focusable(true)
            .hover_group_pointer()
            .press_scale(PRESSED)
            .child(coin(app, &PLAY, side, (side * 0.45).round()).key("mix-coin").shadow(s.px(2.0), s.px(8.0), BLACK.alpha(0.4)).group_scale(1.06))
            .child(s.label(t("Create mix"), 15.0, 700.0, 0.96))
            .on_press(|app: &mut Tint, tx: &mut Tx| {
                ask(app, tx, Action::Create);
                app.ripple(tx, "mix-coin");
            })
    };
    let wanted = text(wanted.join(" · ")).font(TextStyle::new(s.type_size(24.0), 800.0).tracking(-0.2)).color(WHITE.alpha(0.97));
    card(app, recipe, width)
        .child(swapped(app, wanted.key("mix-wanted").w_full().wrap()))
        .child(swapped(app, s.label(made_of.join(" · "), 13.0, 500.0, 0.78).key("mix-made-of").mt(s.px(6.0)).w_full().wrap()))
        .child(swapped(app, row().key("mix-action").mt(s.px(20.0)).child(action)))
}

// MARK: A mix that is on

fn playing(app: &Tint, width: f32) -> El {
    let s = app.scale();
    let mix = &app.mix;
    let mut notices = Vec::new();
    if let Some(origin) = mix.origin {
        notices.push(notice(app, "mix-origin", &INFO, t(origin.words())));
    }
    if mix.unchecked {
        let words = t("Spotify couldn't say which of these songs you've liked, so some liked songs may appear.");
        notices.push(notice(app, "mix-unchecked", &INFO, words));
    }
    if let Some(problem) = mix.problem {
        let again = form::push(app, "mix-retry", "Try again", true, |app: &mut Tint, tx: &mut Tx| ask(app, tx, Action::Retry));
        notices.push(notice(app, "mix-problem", &INFO, t(problem.words())).child(spacer()).child(again));
    }
    let body = col().key("mix-playing").w(width).gap(s.px(20.0)).children(said(app, notices));
    body.child(now(app, width)).child(swapped(app, steering(app, width))).child(swapped(app, next(app, width)))
}

/// The song that is on, and how far the mix has come.
fn now(app: &Tint, width: f32) -> El {
    let s = app.scale();
    let mix = &app.mix;
    let side = s.px(76.0);
    let (art, words) = match &mix.current {
        Some(track) => (
            cover(app, track.art.as_ref(), side, s.px(10.0)).shadow(0.0, s.px(18.0), BLACK.alpha(0.35)),
            col()
                .gap(s.px(3.0))
                .child(s.label(&track.name, 21.0, 800.0, 0.97).w_full().truncate())
                .child(s.label(track.artist_line(), 13.5, 500.0, 0.78).w_full().truncate()),
        ),
        None => {
            let dot = s.px(12.0);
            let rings = fx::under(fx::radar(accent_hex(), s.px(22.0), 1.6), dot / 2.0);
            (
                el().size(side, side).radius(s.px(10.0)).center().fill(WHITE.alpha(0.08)).child(el().size(dot, dot).radius(dot / 2.0).fill(accent()).child(rings)),
                col().child(s.label(t("Starting the first song…"), 15.0, 600.0, 0.9).wrap().role("status")),
            )
        }
    };
    let song = mix.current.as_ref().map_or_else(|| "mix-first".to_owned(), |track| format!("mix-now-{}", track.uri));
    let told = row()
        .w_full()
        .gap(s.px(16.0))
        .center_y()
        .child(row().key(song).grow(1.0).shrink().min_w(0.0).gap(s.px(16.0)).center_y().child(art).child(words.grow(1.0).shrink().min_w(0.0)))
        .child(form::push(app, "mix-stop", "Stop mix", true, |app: &mut Tint, tx: &mut Tx| ask(app, tx, Action::Stop)));
    let quiet = |words: &str| s.label(words, 12.0, 500.0, 0.75);
    let clock = s.digits(progress(app), 12.0, 600.0, 0.9).key("mix-clock").w(s.px(140.0)).live_text(&app.mix_clock);
    let mut foot = row().w_full().h(s.px(16.0)).center_y().child(clock).child(spacer());
    if mix.recipe.length == Length::Endless {
        foot = foot.child(quiet(t("Keeps going")));
    }
    let inner = width - s.px(44.0);
    card(app, &mix.recipe, width)
        .child(swapped(app, told.key("mix-told")))
        .child(swapped(app, timeline(app, mix, inner).mt(s.px(20.0))))
        .child(swapped(app, foot.key("mix-foot").mt(s.px(9.0))))
}

/// The whole mix as a strip, a block to a song and as long as the song: what was
/// played, the song that is on filling up, the ones Spotify holds, the ones that
/// can still change, and the room left for more.
fn timeline(app: &Tint, mix: &Mix, width: f32) -> El {
    let s = app.scale();
    let (height, gap) = (s.px(10.0), 3.0);
    let whole = mix.recipe.length.ms().unwrap_or(0.0).max(mix.known_ms()).max(1.0);
    let place = |ms: f64| (ms / whole) as f32 * (width + gap);
    let block = |from: f64, to: f64, color: Color| {
        let wide = (place(to) - place(from) - gap).max(2.0);
        el().size(wide, height).radius((height / 2.0).min(wide / 2.0)).fill(color).absolute(place(from), 0.0)
    };
    let mut strip = el().key("mix-timeline").size(width, height);
    let mut at = mix.played_ms;
    if at > 0.0 {
        strip = strip.child(block(0.0, at, WHITE.alpha(0.86)).key("mix-block-played"));
    }
    let mut songs = |tracks: &[Track], ink: f32| {
        let blocks = tracks.iter().map(|track| {
            let from = at;
            at += track.duration_ms;
            let name = format!("{} · {}", track.name, track.artist_line());
            block(from, at, WHITE.alpha(ink)).key(format!("mix-block-{}", track.uri)).label(name.clone()).help(name)
        });
        blocks.collect::<Vec<_>>()
    };
    for current in songs(mix.current.as_slice(), 0.34) {
        // The part of it that was heard, which the playhead moves.
        let heard = el().key("mix-filled").absolute(0.0, 0.0).w_full().h_full().radius(height / 2.0).fill(WHITE.alpha(0.92)).origin(0.0, 0.5).live_w_frac(heard(app));
        strip = strip.child(current.clip_rounded(height / 2.0).child(heard));
    }
    strip = strip.children(songs(&mix.queued, 0.34)).children(songs(&mix.upcoming, 0.17));
    if place(whole) - place(at) > gap + 2.0 {
        strip = strip.child(block(at, whole, BLACK.alpha(0.22)).key("mix-block-room"));
    }
    strip
}

/// The switches that change what comes next. Each choice is sent whole, so two
/// quick presses can't undo each other.
fn steering(app: &Tint, width: f32) -> El {
    let s = app.scale();
    let recipe = app.mix.recipe;
    let wide = is_wide(s, width);
    fn steer(app: &mut Tint, tx: &Tx, change: impl FnOnce(&mut Recipe)) {
        let mut recipe = app.mix.recipe;
        change(&mut recipe);
        ask(app, tx, Action::Steer(recipe));
    }
    let flip = |key: &'static str, name: &'static str, on: bool, set: fn(&mut Recipe, bool)| {
        let control = toggle(Kit::of(app), key, t(name), on, move |app: &mut Tint, on, tx: &mut Tx| steer(app, tx, |recipe| set(recipe, on)));
        form::line(app, name, "", control)
    };
    let saved = if recipe.saved == Saved::Only {
        form::words(app, "Only liked songs")
    } else {
        flip("mix-no-saved", "No liked songs", recipe.saved == Saved::LeaveOut, |recipe, on| recipe.saved = if on { Saved::LeaveOut } else { Saved::Allow })
    };
    let rows = [
        asked(app, wide, "Mood", "", {
            switch(app, STEERING, "mix-live-mood", &choices(Mood::ALL, Mood::label), recipe.mood, |app, mood, tx| steer(app, tx, |recipe| recipe.mood = mood))
        }),
        asked(app, wide, "Energy", "", {
            switch(app, STEERING + 1, "mix-live-energy", &choices(Energy::ALL, Energy::label), recipe.energy, |app, energy, tx| {
                steer(app, tx, |recipe| recipe.energy = energy);
            })
        }),
        saved,
        flip("mix-unheard", "Nothing I've heard", recipe.unheard, |recipe, on| recipe.unheard = on),
    ];
    form::group(app, "", "A change is heard after the songs Spotify already holds: two at most.", rows).key("mix-steering")
}

fn next(app: &Tint, width: f32) -> El {
    let s = app.scale();
    let mix = &app.mix;
    let mut header = row().w(width).h(s.px(25.0)).center_y().child(s.label(t("Next"), 20.0, 700.0, 0.92).role("heading")).child(spacer());
    let nothing = mix.queued.is_empty() && mix.upcoming.is_empty();
    if mix.searching && !nothing {
        let dot = s.px(6.0);
        let looking = el().size(dot, dot).radius(dot / 2.0).fill(accent()).child(fx::under(fx::radar(accent_hex(), s.px(8.0), 1.6), dot / 2.0));
        header = header.child(row().key("mix-searching").center_y().gap(s.px(12.0)).child(looking).child(s.label(t("Finding more songs…"), 12.0, 500.0, SECONDARY)));
    }
    let list = if nothing {
        let words = match (mix.searching, mix.whole) {
            (true, _) => t("Looking for songs that fit."),
            (false, true) => t("That's the whole mix."),
            (false, false) => t("Nothing more fits these answers yet."),
        };
        s.label(words, 13.0, 400.0, SECONDARY).key("mix-nothing")
    } else {
        let queued = mix.queued.iter().map(|track| song(app, track, true, width));
        col().key("mix-next").w(width).children(queued).children(mix.upcoming.iter().take(SHOWN).map(|track| song(app, track, false, width)))
    };
    col().key("mix-coming").w(width).gap(s.header_gap).child(header).child(list)
}

fn song(app: &Tint, track: &Track, queued: bool, width: f32) -> El {
    let s = app.scale();
    let names = col()
        .shrink()
        .min_w(0.0)
        .gap(s.px(2.0))
        .child(s.label(&track.name, 13.0, 500.0, 0.95).w_full().truncate())
        .child(s.label(track.artist_line(), 12.0, 400.0, 0.66).w_full().truncate());
    let side = s.px(24.0);
    let mut line = row()
        .key(format!("mix-song-{}", track.uri))
        .size(width + s.plate * 2.0, s.px(50.0))
        .mx(-s.plate)
        .px(s.plate)
        .radius(s.px(8.0))
        .center_y()
        .gap(s.px(12.0))
        .role("row")
        .label(track.name.clone())
        .hover_group()
        .hover_fill(hover())
        .child(cover(app, track.art.as_ref(), s.px(40.0), s.px(6.0)))
        .child(names)
        .child(spacer());
    if queued {
        let help = t("Spotify already holds this song, so a change of mind comes after it.");
        line = line.child(s.label(t("In the queue"), 11.0, 500.0, 0.5).help(help));
    }
    let kept = format!("mix-keep-{}", track.uri);
    line = answering(line, track, kept.clone())
        .child(keep(app, kept, track, 15.0, false))
        .child(s.digits(duration(track.duration_ms), 12.0, 500.0, 0.66).w(s.px(40.0)).align(Align::End));
    if queued {
        return line.child(el().size(side, side));
    }
    let (name, uri) = (t("Take this song out of the mix"), track.uri.clone());
    line.child(
        el().key(format!("mix-out-{}", track.uri))
            .size(side, side)
            .radius(side / 2.0)
            .center()
            .role("button")
            .label(name)
            .help(name)
            .focusable(true)
            .hover_fill(WHITE.alpha(0.12))
            .press_scale(PRESSED)
            .child(icon(&CLOSE, s.px(12.0)).color(WHITE.alpha(0.9)).group_opacity(TERTIARY, 1.0))
            .on_press(move |app: &mut Tint, tx: &mut Tx| ask(app, tx, Action::Remove(uri.clone()))),
    )
}

#[cfg(test)]
mod tests {
    use super::super::{Ending, Origin, Problem};
    use super::*;
    use crate::app::{Backend, State};

    struct Nobody;

    impl Backend for Nobody {
        fn send(&mut self, _: &mut State, _: Intent) {}
    }

    /// The page in every state it can be in, asked for in Ukrainian.
    #[test]
    fn every_sentence_of_a_mix_has_a_translation() {
        let song = |id: usize| Track {
            uri: format!("spotify:track:{id}"),
            name: "Rain".into(),
            artists: Vec::new(),
            album: None,
            duration_ms: 200_000.0,
            explicit: false,
            art: None,
            playable: true,
        };
        let mut app = Tint::new(Nobody);
        let missed = crate::words::untranslated(|| {
            let mut show = |mix: Mix| {
                app.mix = mix;
                for width in [900.0, 560.0] {
                    drop(page(&app, width));
                }
            };
            for ending in [Ending::Complete, Ending::Replaced] {
                show(Mix { ending: Some(ending), ..Mix::default() });
            }
            for problem in [
                Problem::NothingToStartFrom,
                Problem::NoLikedSongs,
                Problem::UnknownSongs,
                Problem::NothingFits,
                Problem::CannotPlay,
                Problem::Unreachable,
                Problem::Busy,
                Problem::Service,
                Problem::Spotify,
            ] {
                show(Mix { problem: Some(problem), ..Mix::default() });
            }
            show(Mix { stage: Stage::Choosing, ..Mix::default() });
            show(Mix { stage: Stage::Starting, ..Mix::default() });
            for origin in [Origin::Today, Origin::Week, Origin::Liked, Origin::RecentlyPlayed] {
                show(Mix { stage: Stage::Running, origin: Some(origin), unchecked: true, problem: Some(Problem::Busy), ..Mix::default() });
            }
            for (searching, whole) in [(true, false), (false, true), (false, false)] {
                show(Mix { stage: Stage::Running, searching, whole, ..Mix::default() });
            }
            for saved in [Saved::LeaveOut, Saved::Only] {
                let recipe = Recipe { saved, length: Length::Endless, ..Recipe::default() };
                show(Mix { stage: Stage::Running, recipe, searching: true, current: Some(song(0)), queued: vec![song(1)], upcoming: vec![song(2)], ..Mix::default() });
            }
            for saved in Saved::ALL {
                app.settings.mix = Recipe { saved: *saved, ..Recipe::default() };
                app.mix = Mix::default();
                drop(page(&app, 900.0));
            }
        });
        assert!(missed.is_empty(), "not in Ukrainian: {missed:#?}");
    }
}
