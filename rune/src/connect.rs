//! Queue and Devices (`ConnectViews` on the Mac): two buttons beside the volume and the one
//! panel they open. Rows are plain fills: glass is the panel, not each song.

use crate::app::{Intent, State, Tint};
use crate::components::{cover, swapped, waits};
use crate::form::{chief, push, trouble};
use crate::icons::{CAPTION, CAR, DEVICE, PHONE, QUEUE, SCREEN};
use crate::library::identities;
use crate::library::song::answering;
use crate::model::{ConnectSection, Device, Stage, Track};
use crate::motion::{BOUNCE, answers, moves};
use crate::navigation::{Service, Surface};
use crate::preferences::standing;
use crate::theme::{SECONDARY, Scale, WHITE, accent, accent_ink, duration, selection, well};
use crate::transport::{Command, Playback, face, mark};
use crate::words::{relay, t};
use crate::youtube::Action;
use rune::{Align, Curve, Easing, El, Icon, ScrollSpec, Side, Transition, Tx, col, el, row, spacer};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::mem::discriminant;

/// How large one of these buttons is in the bar. Now Playing has larger ones.
pub(crate) const TOOL: f32 = 26.0;

/// One of the buttons that stand with the volume and near the song, in the bar and on Now Playing alike:
/// the song's words, what comes after it and where it plays.
fn tool(app: &Tint, s: Scale, side: f32, key: &'static str, name: &'static str, glyph: &'static Icon, lit: bool) -> El {
    let tool = face(answers(app, key, BOUNCE, mark(glyph, s.px(side * 0.62), lit, true)), s.px(side), lit, true)
        .key(key)
        .role("button")
        .label(t(name))
        .focusable(true)
        // While one of their panels is open a press goes from one to the next, or closes it.
        .modal_exempt(app.toolbar.is_open());
    moves(app, key, tool)
}

/// To the words, and back to the library from them. Now Playing has the words beside the player.
pub(crate) fn lyrics_tool(app: &Tint, s: Scale) -> El {
    let shown = app.nav.surface() == Surface::Lyrics;
    // It is told as on or off, so its name stays: "Hide lyrics, on" would be both.
    tool(app, s, TOOL, "bar-lyrics", "Show lyrics", &CAPTION, shown)
        .checked(shown)
        .help(t(if shown { "Hide lyrics" } else { "Show lyrics" }))
        .help_above()
        .on_press(|app: &mut Tint| {
            app.toolbar.close();
            let next = if app.nav.surface() == Surface::Lyrics { Surface::Library } else { Surface::Lyrics };
            app.nav.show(next);
        })
}

/// What comes next, `side` across. For a song of YouTube Music's the site has a page for that.
pub(crate) fn queue_tool(app: &Tint, s: Scale, side: f32) -> Option<El> {
    if app.player.service == Service::YouTubeMusic {
        let site = tool(app, s, side, "bar-queue", "Show queue", &QUEUE, false).help(t("Show queue")).help_above();
        return Some(site.on_press(|app: &mut Tint, tx: &mut Tx| app.send(tx, Intent::YouTube(Action::Queue))));
    }
    app.can_connect().then(|| opens(app, s, side, ConnectSection::Queue))
}

/// Where it plays, lit while that is another device.
pub(crate) fn devices_tool(app: &Tint, s: Scale, side: f32) -> Option<El> {
    app.can_connect().then(|| opens(app, s, side, ConnectSection::Devices))
}

fn opens(app: &Tint, s: Scale, side: f32, section: ConnectSection) -> El {
    let (key, name, glyph) = match section {
        ConnectSection::Queue => ("tool-queue", "Queue", &QUEUE),
        ConnectSection::Devices => ("tool-devices", "Devices", &DEVICE),
    };
    let open = app.toolbar.open == Some(section);
    let away = section == ConnectSection::Devices && app.connect.remote;
    let button = tool(app, s, side, key, name, glyph, open || away).expanded(open).on_press(move |app: &mut Tint, tx: &mut Tx| {
        if toggle(app, tx, section) {
            app.answer(tx, key);
        }
    });
    // Open, the panel's title says what it is, and a hint would lie across its corner.
    if open { button } else { button.help(t(if away { "Playing on another device" } else { name })).help_above() }
}

/// Opens the panel of `section`, or closes it. True when it opened.
fn toggle(app: &mut Tint, tx: &mut Tx, section: ConnectSection) -> bool {
    let opens = app.toolbar.open != Some(section) && app.can_connect();
    app.toolbar.close();
    if opens {
        app.toolbar.open = Some(section);
        app.send(tx, Intent::RefreshConnect(section));
    }
    opens
}

/// What comes next, asked for by the menu or its keys, wherever one is.
pub(crate) fn show_queue(app: &mut Tint, tx: &mut Tx) {
    if tx.focus_within("save-sheet") {
        return;
    }
    if app.player.service == Service::YouTubeMusic {
        app.toolbar.close();
        return app.send(tx, Intent::YouTube(Action::Queue));
    }
    if app.away() {
        // The button it opens from is away with the rest of the controls.
        app.put_away(false, tx);
    }
    toggle(app, tx, ConnectSection::Queue);
}

/// Goes on working while the panel of what comes next is open: a song is skipped, and the list moves up.
pub(crate) fn beside_the_panel(app: &Tint, controls: El) -> El {
    controls.modal_exempt(app.toolbar.open.is_some())
}

/// Whether there is nothing to list yet.
fn is_empty(app: &State, section: ConnectSection) -> bool {
    match section {
        ConnectSection::Queue => app.connect.current.is_none() && app.connect.queue.is_empty(),
        ConnectSection::Devices => app.connect.devices.is_empty(),
    }
}

/// A number that changes with what the open panel lists or says in place of a list, 0 while
/// none is open. Spotify's answer is nobody's press, and it is meant to be seen coming. The
/// same list, asked for again, is the same number.
pub(crate) fn outline(app: &State) -> u64 {
    let Some(section) = app.toolbar.open else { return 0 };
    let connect = &app.connect;
    let mut hasher = DefaultHasher::new();
    (connect.loading && is_empty(app, section), &connect.error, connect.permitted).hash(&mut hasher);
    match section {
        ConnectSection::Queue => {
            for track in connect.current.iter().chain(&connect.queue) {
                track.uri.hash(&mut hasher);
            }
        }
        ConnectSection::Devices => {
            (discriminant(&app.engine.stage), connect.choosing).hash(&mut hasher);
            for device in &connect.devices {
                (&device.id, device.active).hash(&mut hasher);
            }
        }
    }
    hasher.finish()
}

/// How wide the panel is, in Compact points.
const WIDE: f32 = 390.0;
/// From its edges to what is in it.
const EDGE: f32 = 20.0;

/// The open panel. Drawn only while one is open.
pub fn panel(app: &Tint, section: ConnectSection) -> El {
    let s = app.scale();
    let title = match section {
        ConnectSection::Queue => t("Queue"),
        ConnectSection::Devices => t("Devices"),
    };
    // What was there stays while it is asked for again: emptied each time, the panel
    // would jump with every song.
    let content = if app.connect.loading && is_empty(app, section) {
        s.label(t("Loading…"), 13.0, 400.0, SECONDARY).key("connect-loading")
    } else if let Some(error) = app.connect.error.as_ref().filter(|_| is_empty(app, section)) {
        col().key("connect-failed").gap(s.px(12.0))
            .child(trouble(app, "connect-error", &relay(error)))
            .child(row().child(command(app, "connect-reconnect", "Reconnect Queue and Devices", true, Intent::GrantConnect)))
            .shrink().min_h(0.0).scroll(ScrollSpec::default())
    } else if app.connect.permitted {
        match section {
            // Most of the next song's queue is this one's: that is put in its place at once.
            ConnectSection::Queue => {
                col().key("connect-queue").shrink().min_h(0.0).child(queue(app).transition(Transition::none()).mount_whole())
            }
            ConnectSection::Devices => devices(app),
        }
    } else {
        col().key("connect-asks").gap(s.px(12.0))
            .child(s.label(
                t("Connect Queue and Devices to read your upcoming songs and switch Spotify Connect devices."),
                13.0,
                400.0,
                SECONDARY,
            ).wrap())
            .child(row().child(chief(app, "connect-grant", "Connect Queue and Devices", true, |app, tx| app.send(tx, Intent::GrantConnect))))
    };
    let panel = s.popover()
        .key("connect-panel")
        .role("dialog")
        .label(title)
        .w(s.px(WIDE))
        .px(s.px(EDGE))
        .py(s.px(EDGE));
    let inside = col().w_full().shrink().min_h(0.0).gap(s.px(12.0)).mount_whole().child(header(app, title));
    // Whatever Spotify's list says, or while it says nothing yet.
    let here = if section == ConnectSection::Devices { this_computer(app) } else { None };
    let inside = if let Some(here) = here { inside.child(swapped(app, here)) } else { inside };
    // A press that was refused, over the list it was made in. That one stands.
    let refused = app.connect.error.as_ref().filter(|_| !is_empty(app, section));
    let inside = inside.children(refused.map(|error| swapped(app, trouble(app, "connect-refused", &relay(error)))));
    // Over the bar, and on Now Playing over all of its controls, at their end: there it lies on the
    // words, or beside the cover.
    let (place, gap) = match app.nav.surface() {
        Surface::NowPlaying => ("stage-deck", 0.0),
        // The button stands in the middle of the bar, and the panel clear of it. By the second of the
        // two buttons for both: from one to the other what is in it changes, and the panel itself
        // jumped by a button's width.
        _ => ("tool-devices", (crate::player::bar::HEIGHT - TOOL) / 2.0 + 8.0),
    };
    panel
        .child(inside.child(swapped(app, content)))
        .anchored_fit(place, Side::Top, Align::End, s.px(gap))
        .anchored_flip_align(false)
        .modal(true, |app: &mut Tint| app.toolbar.open = None)
}

/// Playing on this computer, until it does: from then on it is one of the
/// devices Spotify lists.
fn this_computer(app: &Tint) -> Option<El> {
    let s = app.scale();
    let wait = matches!(app.engine.stage, Stage::Starting | Stage::Pairing(_));
    let button = match app.engine.stage {
        Stage::Unsupported | Stage::Ready => return None,
        Stage::Off if app.engine.has_key => push(app, "play-here", "Play here", true, |app, tx| app.send(tx, Intent::PlayHere(true))),
        Stage::Starting | Stage::Pairing(_) => push(app, "play-here", "Cancel", true, |app, tx| app.send(tx, Intent::PlayHere(false))),
        Stage::Off | Stage::NoEngine | Stage::NoKey | Stage::Expired => push(app, "play-here", "Set up", true, crate::welcome::set_up),
        Stage::Failed(_) => push(app, "play-here", "Try again", true, |app, tx| app.send(tx, Intent::Reconnect)),
    };
    let words = col()
        .gap(s.px(2.0))
        .shrink()
        .min_w(0.0)
        .child(s.label(t("This computer"), 13.0, 600.0, 1.0))
        .child(s.label(standing(&app.engine), 11.5, 400.0, SECONDARY).wrap());
    let place = row()
        .key("this-computer")
        .w_full()
        .px(s.px(8.0))
        .py(s.px(8.0))
        .radius(s.px(10.0))
        .center_y()
        .gap(s.px(12.0))
        .fill(if wait { accent().alpha(0.1) } else { WHITE.alpha(0.05) })
        .child(badge(app, "computer", wait))
        .child(words)
        .child(spacer())
        .child(button);
    Some(place)
}

fn header(app: &Tint, title: &str) -> El {
    let s = app.scale();
    let idle = !app.connect.loading && app.connect.transferring.is_none();
    let refresh = push(app, "connect-refresh", "Refresh", idle, |app, tx| {
        if let Some(section) = app.toolbar.open {
            app.send(tx, Intent::RefreshConnect(section));
        }
    });
    // Most answers are there in a quarter of a second, and with the queue open each song asks for one: neither
    // shows that it is waited for before that.
    let refresh = refresh.opacity_motion(Curve::tween(0.35, Easing::cubic(0.9, 0.0, 1.0, 0.5)));
    let mark = || waits(app).key("connect-waits").transition(Transition::opacity()).enter_delay(0.3);
    let name = swapped(app, s.label(title, 18.0, 700.0, 1.0).key(format!("connect-{title}")));
    let line = row().center_y().gap(s.px(16.0)).child(name).child(spacer());
    line.children(app.connect.loading.then(mark)).child(refresh)
}

fn queue(app: &Tint) -> El {
    let s = app.scale();
    // Another song's is another list, or a press begun on a row would end on the one after it.
    let mut column = col().key(format!("queue-for-{}", app.player.generation)).gap(s.px(8.0)).shrink().min_h(0.0);
    if let Some(track) = &app.connect.current {
        column = column.child(caption(app, t("Now playing"))).child(song(app, track, "queue-current", None));
    }
    column = column.child(caption(app, t("Up next")).key("queue-next"));
    if app.connect.queue.is_empty() {
        column = column.child(s.label(t("No queued songs."), 13.0, 400.0, SECONDARY).key("queue-empty"));
    } else {
        let mut rows = col().key("queue").gap(s.px(2.0));
        let shown = &app.connect.queue[..app.connect.queue.len().min(100)];
        let kept = identities("queued", shown.iter().map(|track| track.uri.as_str()));
        for ((position, track), kept) in shown.iter().enumerate().zip(kept) {
            // So is a row whose song somebody else's change has moved.
            rows = rows.child(col().key(kept).child(song(app, track, format!("queue-{position}"), Some(position))));
        }
        column = column.child(rows.max_h(s.px(340.0)).shrink().min_h(0.0).scroll(ScrollSpec::default()));
    }
    let hint = if app.connect.remote {
        t("Selecting a song starts this list on your active device.")
    } else {
        t("Only songs are shown.")
    };
    column.child(s.label(hint, 11.0, 400.0, SECONDARY).key("queue-hint").wrap())
}

fn devices(app: &Tint) -> El {
    let s = app.scale();
    let mut column = col().key("devices").gap(s.px(8.0)).shrink().min_h(0.0).scroll(ScrollSpec::default());
    if app.connect.choosing {
        column = column.child(s.label(t("Choose where to play."), 13.0, 500.0, 0.85).key("devices-choose").wrap());
    }
    if app.connect.devices.is_empty() {
        column = column.child(s.label(t("No devices found."), 13.0, 400.0, SECONDARY).key("devices-empty"));
    }
    for device in &app.connect.devices {
        column = column.child(device_row(app, device));
    }
    if app.connect.remote {
        return column;
    }
    let can_play = app.player.transport.playback != Playback::Unavailable && app.connect.transferring.is_none();
    let mut own = row().key("devices-own").gap(s.px(8.0));
    // Where it plays already there is nothing to ask for.
    if app.player.transport.playback != Playback::Playing {
        own = own.child(command(app, "connect-play", "Play on Tint", can_play, Intent::Transport(Command::Resume)));
    }
    if app.engine.stage == Stage::Ready {
        own = own.child(command(app, "stop-here", "Stop playing on this computer", true, Intent::PlayHere(false)));
    }
    let hint = s.label(t("To change this computer's audio output, use the system controls."), 11.0, 400.0, SECONDARY);
    column.child(own).child(hint.key("devices-hint").wrap())
}

fn badge(app: &Tint, kind: &str, active: bool) -> El {
    let s = app.scale();
    let glyph = match kind.to_ascii_lowercase().as_str() {
        "computer" | "tv" => &SCREEN,
        "smartphone" | "tablet" => &PHONE,
        "automobile" => &CAR,
        _ => &DEVICE,
    };
    el().size(s.px(32.0), s.px(32.0)).radius(s.px(16.0)).center()
        .fill(if active { accent().alpha(0.2) } else { well() })
        .child(s.symbol(glyph, 16.0, 1.0).color(if active { accent() } else { WHITE.alpha(0.8) }))
}

fn device_row(app: &Tint, device: &Device) -> El {
    let s = app.scale();
    let id = &device.id;
    let pending = app.connect.transferring.as_ref() == Some(id);
    let active = device.active;
    let restricted = device.restricted;
    // Spotify calls none the active one while nothing has played for a while, the one that was just picked neither.
    let next = app.connect.chosen.as_ref() == Some(id) && app.connect.devices.iter().all(|device| !device.active);
    let radius = s.px(10.0);
    let light = el()
        .key(format!("device-light-{id}"))
        .absolute(0.0, 0.0).w_full().h_full().radius(radius)
        .fill(accent().alpha(0.12)).border(1.0, accent().alpha(0.28))
        .opacity(if active { 1.0 } else { 0.0 })
        .opacity_motion(Curve::tween(if app.still.get() { 0.1 } else { 0.18 }, Easing::EASE_OUT))
        .inert();
    let state = match (pending, active, restricted, next) {
        (true, ..) => Some(("Switching", WHITE)),
        (_, true, ..) => Some(("Active device", accent_ink())),
        (_, _, true, _) => Some(("Restricted", WHITE)),
        (.., true) => Some(("Will play here", accent_ink())),
        _ => None,
    };
    let mut row = row()
        .key(format!("device-{id}"))
        .h(s.px(44.0))
        .px(s.px(8.0))
        .radius(radius)
        .center_y()
        .gap(s.px(12.0))
        .role("button")
        // A screen reader is told what is written at the row's end as well.
        .label(state.map_or(device.name.clone(), |(state, _)| format!("{}, {}", device.name, t(state))))
        .child(light)
        .child(badge(app, &device.kind, active))
        .child(s.label(&device.name, 13.0, if active { 600.0 } else { 500.0 }, 1.0).shrink().truncate())
        .child(spacer())
        .children(state.map(|(state, ink)| s.label(t(state), 11.0, 500.0, 1.0).color(ink)));
    if restricted && !active && !pending {
        row = row.opacity(0.62).help(t("This device does not accept remote control."));
    }
    if !app.connect.can_transfer(device) {
        row.disabled(true)
    } else {
        let id = id.clone();
        let row = row.focusable(true).help(t("Switch playback to this device")).hover_fill(WHITE.alpha(0.06));
        row.on_press(move |app: &mut Tint, tx: &mut Tx| {
            let Some(device) = app.connect.devices.iter().find(|device| device.id == id) else { return };
            if app.can_connect() && app.connect.can_transfer(device) {
                app.send(tx, Intent::Transfer { device: id.clone() });
            }
        })
    }
}

fn song(app: &Tint, track: &Track, key: impl Into<String>, position: Option<usize>) -> El {
    let s = app.scale();
    let (pad, gap, art) = (s.px(8.0), s.px(10.0), s.px(36.0));
    let long = duration(track.duration_ms);
    // The names have what the panel leaves them between the cover and the song's length.
    let room = s.px(WIDE) - s.px(EDGE) * 2.0 - pad * 2.0 - art - gap * 2.0 - s.figures(&long, 11.0, 400.0);
    let current = position.is_none();
    let key = key.into();
    let enabled = position.is_some_and(|at| app.can_play_queued(at));
    let radius = s.px(5.0);
    let mut picture = cover(app, track.art.as_ref(), art, radius).key(format!("{key}-cover"));
    if enabled {
        if app.still.get() {
            let fade = Curve::tween(0.1, Easing::EASE_OUT);
            let shade = el().absolute(0.0, 0.0).size(art, art).radius(radius).inert();
            picture = picture.child(shade.group_press().press_fill(rune::Color::BLACK.alpha(0.24)).press_motion(fade, fade));
        } else {
            let press = Curve::tween(0.12, Easing::EASE_OUT);
            picture = picture.group_press_scale(0.96).press_motion(press, press);
        }
    }
    let line = answering(row(), track, key.clone())
        .key(key)
        .h(s.px(46.0))
        .px(pad)
        .radius(s.px(8.0))
        .center_y()
        .gap(gap)
        // Swapped whole when the list moves up: what moves is the place it is kept in.
        .transition(Transition::none())
        .mount_whole()
        .role(if current { "row" } else { "button" })
        .label(track.name.clone())
        .child(picture)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(s.line(&track.name, 12.0, 600.0, if current { 1.0 } else { 0.95 }, room).shrink())
                .child(s.line(&track.artist_line(), 11.0, 400.0, SECONDARY, room).shrink()),
        )
        .child(s.digits(long, 11.0, 400.0, SECONDARY));
    let Some(position) = position else { return line.fill(selection()) };
    if !enabled {
        // While the list is asked for again its rows only take no press.
        let line = if app.connect.loading && track.playable { line } else { line.opacity(0.5) };
        return line.disabled(true);
    }
    let generation = app.player.generation;
    line.focusable(true).press_group().hover_fill(WHITE.alpha(0.06)).on_press(move |app: &mut Tint, tx: &mut Tx| {
        if app.player.generation == generation && app.can_play_queued(position) {
            app.send(tx, Intent::PlayQueued { position });
        }
    })
}

fn caption(app: &Tint, text: &str) -> El {
    app.scale().label(text, 10.5, 600.0, SECONDARY)
}

fn command(app: &Tint, key: &'static str, name: &str, enabled: bool, intent: Intent) -> El {
    push(app, key, name, enabled, move |app, tx| app.send(tx, intent.clone()))
}
