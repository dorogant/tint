//! Whether a newer Tint is out, and moving to it (`UpdateSettings.swift` on the
//! Mac): a group in Settings › About, a line in the sidebar while there is one to
//! move to, and "Check for Updates…" in the app's own menu.
//!
//! A build that wasn't told where its releases are shows none of this. Asking for
//! them, the download and the replacing are the host's.

use crate::app::{Intent, State, Tint};
use crate::controls::{Kit, toggle};
use crate::form::{chief, group, line, named, push, trouble};
use crate::fx;
use crate::icons::UPDATE;
use crate::library::pressed;
use crate::preferences::Section;
use crate::stats::{Calendar, dates};
use crate::theme::{SECONDARY, WHITE, accent, accent_hex, snappy};
use crate::words::{decimal, fill, relay, t};
use rune::{Align, El, Live, LiveText, Side, Tx, col, el, icon, row};
use std::cell::Cell;

/// What the listener asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Ask now whether a newer Tint is out.
    Check,
    /// Download the one there is, put it in this copy's place and open it.
    Install,
    /// Call the download off. Nothing was replaced for it yet, and nothing will be.
    Cancel,
    /// Show its page: what changed, and the download for doing it by hand.
    Page,
    /// Look by itself once a day, or only when asked to.
    Automatic(bool),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Activity {
    #[default]
    Idle,
    Checking,
    Downloading,
    Installing,
    /// The new copy is in place, and this one is about to end and open it.
    Reopening,
}

/// A release newer than this copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// "0.5.0".
    pub version: String,
    /// It can be put in this copy's place from here. One that can't is
    /// downloaded from its page by hand.
    pub installs: bool,
}

/// How far the download is. The row about it has the bar and the words bound, so what
/// arrives moves them and no view is built for it.
pub struct Progress {
    /// So many bytes are here, of so many where the server says how many there are. None
    /// until it has said anything.
    here: Cell<Option<(u64, Option<u64>)>>,
    part: Live<f32>,
    said: LiveText,
}

impl Default for Progress {
    fn default() -> Progress {
        Progress { here: Cell::new(None), part: Live::new(0.0), said: LiveText::new("") }
    }
}

impl Progress {
    pub fn set(&self, here: u64, of: Option<u64>) {
        self.here.set(Some((here, of)));
        self.part.set(of.map_or(0.0, |of| (here as f64 / of.max(1) as f64).min(1.0) as f32));
        self.say();
    }

    /// Nothing is here yet.
    pub fn clear(&self) {
        self.here.set(None);
        // One that was left full would run back before it starts.
        self.part.snap(0.0);
        self.say();
    }

    /// In the language of the latest view build, on the interface's thread.
    fn say(&self) {
        self.said.set(match self.here.get() {
            None => String::new(),
            Some((here, None)) => fill("%@ MB", &[&megabytes(here)]),
            Some((here, Some(of))) => fill("%@ of %@ MB", &[&megabytes(here), &megabytes(of)]),
        });
    }

    /// The part of it that is here, and the words for that.
    pub fn told(&self) -> (f32, String) {
        (self.part.get(), self.said.get().to_string())
    }
}

/// Counted as the Finder does.
fn megabytes(bytes: u64) -> String {
    decimal(format!("{:.1}", bytes as f64 / 1e6))
}

/// What is known of a newer Tint. The host's to change, never a view's.
#[derive(Default)]
pub struct Updates {
    /// This build knows where its releases are. One that doesn't says nothing of
    /// them, and nobody is asked.
    pub on: bool,
    /// This copy can replace itself where it is.
    pub installs: bool,
    /// It looks by itself once a day.
    pub automatic: bool,
    pub activity: Activity,
    /// While it is downloading.
    pub progress: Progress,
    pub offer: Option<Offer>,
    /// Why the last look, or the last install, came to nothing.
    pub problem: Option<String>,
    /// When it was last asked and answered, and the calendar to say that by.
    pub checked: Option<(f64, Calendar)>,
    /// What there was to say at the last look at this.
    said: Option<(Activity, Option<Offer>, Option<String>)>,
    /// The window was asked to end, and open the new copy.
    leaving: bool,
}

/// Follows the host at the start of a frame.
pub(crate) fn follow(app: &mut State, tx: &mut Tx) {
    let updates = &mut app.updates;
    if !updates.on {
        return;
    }
    let same = updates.said.as_ref().is_some_and(|(activity, offer, problem)| {
        *activity == updates.activity && *offer == updates.offer && *problem == updates.problem
    });
    // It was the network that brought it, and it is meant to be seen coming.
    if !same && updates.said.replace((updates.activity, updates.offer.clone(), updates.problem.clone())).is_some() {
        tx.animated();
    }
    if updates.activity == Activity::Reopening && !updates.leaving {
        updates.leaving = true;
        // This window is gone before the new copy's comes, and by then another program is in front. Windows
        // has a program that just opened stay behind that one, unless the one before it let it through.
        // Whose number it will have isn't known yet. If Tint isn't in front itself, this does nothing.
        rune::allow_foreground(None);
        tx.relaunch();
    }
}

fn ask(app: &mut Tint, action: Action, tx: &mut Tx) {
    app.send(tx, Intent::Updates(action));
}

/// The menu's "Check for Updates…": asks, and shows where the answer comes.
pub(crate) fn look(app: &mut Tint, tx: &mut Tx) {
    app.open_settings(Some(Section::About), tx);
    ask(app, Action::Check, tx);
}

// MARK: Settings

/// The group in Settings › About.
pub(crate) fn section(app: &Tint) -> Option<El> {
    let updates = &app.updates;
    if !updates.on {
        return None;
    }
    let s = app.scale();
    let first = if updates.activity == Activity::Downloading { loading(app) } else { named(app, &title(updates), &detail(app), actions(app)) };
    let mut rows = vec![first];
    if let Some(problem) = &updates.problem {
        rows.push(row().w_full().py(s.px(11.0)).child(trouble(app, "updates-problem", &relay(problem))));
    }
    let name = "Check for updates automatically";
    let automatic = toggle(Kit::of(app), "updates-automatic", t(name), updates.automatic, |app: &mut Tint, on, tx: &mut Tx| {
        ask(app, Action::Automatic(on), tx);
    });
    rows.push(line(app, name, "", automatic));
    let note = if updates.installs {
        "Once a day Tint asks GitHub whether a newer version is out. Nothing about you or your music is sent. An update is only installed when you ask, and only if it carries Tint's own signature; playback stops while Tint reopens."
    } else {
        "Once a day Tint asks GitHub whether a newer version is out. Nothing about you or your music is sent. Nothing is downloaded by itself: a newer version is yours to get from its page."
    };
    Some(group(app, "Updates", note, rows))
}

fn title(updates: &Updates) -> String {
    match (updates.activity, &updates.offer) {
        (Activity::Checking, _) => t("Checking for updates…").into(),
        (Activity::Downloading, _) => t("Downloading the update…").into(),
        (Activity::Installing, _) => t("Installing the update…").into(),
        (Activity::Reopening, _) => t("Reopening Tint…").into(),
        (Activity::Idle, Some(offer)) => fill("Tint %@ is available", &[&offer.version]),
        (Activity::Idle, None) if updates.checked.is_some() => t("Tint is up to date").into(),
        // Until somebody has answered once, "up to date" would be a guess.
        (Activity::Idle, None) => t("Not checked yet").into(),
    }
}

fn detail(app: &Tint) -> String {
    match (&app.updates.offer, &app.updates.checked) {
        (Some(offer), _) if !offer.installs => {
            fill("You have %@. This version can't be installed from here: download it from its page.", &[&app.version])
        }
        (None, Some((at, calendar))) => fill("Last checked %@.", &[&dates::moment(*at, calendar)]),
        _ => fill("You have %@.", &[&app.version]),
    }
}

fn actions(app: &Tint) -> El {
    if app.updates.activity != Activity::Idle {
        return working(app);
    }
    let Some(offer) = &app.updates.offer else {
        return push(app, "updates-check", "Check Now", true, |app, tx| ask(app, Action::Check, tx));
    };
    if !offer.installs {
        return chief(app, "updates-page", "Download Page", true, |app, tx| ask(app, Action::Page, tx));
    }
    row()
        .center_y()
        .gap(app.scale().px(8.0))
        .child(push(app, "updates-notes", "What's New", true, |app, tx| ask(app, Action::Page, tx)))
        .child(chief(app, "updates-install", "Install and Reopen", true, |app, tx| ask(app, Action::Install, tx)))
}

/// The download on its way: how much of it is here, and the way to call it off.
fn loading(app: &Tint) -> El {
    let s = app.scale();
    let name = title(&app.updates);
    let progress = &app.updates.progress;
    // It may speak another language since the last of it came.
    progress.say();
    let (Progress { part, said, .. }, height) = (progress, s.px(4.0));
    let here = el().key("updates-here").absolute(0.0, 0.0).w_full().h_full().radius(height / 2.0).fill(accent()).origin(0.0, 0.5);
    let here = here.live_w_frac(if Kit::of(app).still { part.into() } else { part.smooth(snappy()) });
    let bar = el()
        .key("updates-progress")
        .role("progressbar")
        .label(name.clone())
        .range_value(f64::from(part.get()), 0.0, 1.0)
        .live_range_value(part)
        .grow(1.0)
        .h(height)
        .radius(height / 2.0)
        .fill(WHITE.alpha(0.12))
        .child(here);
    let size = s.digits(said.get().to_string(), 12.0, 500.0, SECONDARY).key("updates-size").size(s.px(124.0), s.px(16.0)).align(Align::End).live_text(said);
    let cancel = push(app, "updates-cancel", "Cancel", true, |app, tx| ask(app, Action::Cancel, tx));
    let how_far = row().w_full().center_y().gap(s.px(14.0)).pb(s.px(12.0)).child(bar).child(size);
    col().w_full().child(named(app, &name, "", cancel)).child(how_far)
}

/// A light with rings leaving it, in the buttons' place while there is nothing to press.
fn working(app: &Tint) -> El {
    let s = app.scale();
    let (side, light) = (s.px(28.0), s.px(8.0));
    let rings = fx::under(fx::radar(accent_hex(), s.px(9.0), 1.8), light / 2.0);
    let light = el().size(light, light).radius(light / 2.0).fill(accent()).child(rings);
    el().key("updates-working").role("progressbar").label(t("Working…")).size(side, side).center().child(light)
}

// MARK: The sidebar

/// While a newer Tint is out, a line at the foot of the sidebar that opens
/// Settings where it is installed, and how much of the sidebar's height it takes.
/// `width` is the sidebar's, which shows only the line's picture when it is `folded`.
pub(crate) fn offered(app: &Tint, width: f32, folded: bool) -> (Option<El>, f32) {
    let Some(offer) = app.updates.offer.as_ref().filter(|_| app.updates.on) else { return (None, 0.0) };
    let s = app.scale();
    let (pad, height) = (s.px(6.0), s.px(32.0));
    let name = fill("Update to %@", &[&offer.version]);
    // Its picture stands in the column of those above it.
    let link = row()
        .key("update")
        .size(width - pad * 2.0, height)
        .center_y()
        .gap(s.px(23.0))
        .px(s.px(17.0))
        .radius(s.px(10.0))
        .fill(WHITE.alpha(0.06))
        .hover_fill(WHITE.alpha(0.11))
        .role("button")
        .label(name.clone())
        .focusable(true)
        .on_press(|app: &mut Tint, tx: &mut Tx| app.open_settings(Some(Section::About), tx))
        .child(icon(&UPDATE, s.px(18.0)).color(accent()));
    let link = if folded { link.help(name).help_side(Side::Right) } else { link.child(s.label(name, 12.5, 600.0, 0.88).shrink().truncate()) };
    (Some(el().key("update-place").size(width, height + pad).px(pad).pt(pad).child(pressed(app, link, 0.98))), height + pad)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Backend;
    use crate::stats::FixedZone;

    /// Writes down what it was asked.
    #[derive(Default)]
    struct Asked(Vec<Intent>);

    impl Backend for Asked {
        fn send(&mut self, _: &mut State, intent: Intent) {
            self.0.push(intent);
        }
    }

    /// The menu can be reached from anywhere in Tint, and its answer comes in one place.
    #[test]
    fn the_menu_asks_and_shows_where_the_answer_comes() {
        let mut app = Tint::new(Asked::default());
        look(&mut app, &mut Tx::default());
        assert_eq!(app.preferences.open, Some(Section::About));
        assert_eq!(app.backend::<Asked>().unwrap().0, [Intent::Updates(Action::Check)]);
    }

    /// The bar and the words beside it, of a server that says how much there is and of one that doesn't.
    #[test]
    fn a_download_is_told_in_megabytes_and_never_past_its_end() {
        let progress = Progress::default();
        assert_eq!(progress.told(), (0.0, String::new()));
        for (here, of, part, said) in [
            (0, Some(6_059_807), 0.0, "0.0 of 6.1 MB"),
            (3_029_904, Some(6_059_807), 0.5, "3.0 of 6.1 MB"),
            (6_059_807, Some(6_059_807), 1.0, "6.1 of 6.1 MB"),
            // It sends more than it said.
            (7_000_000, Some(6_059_807), 1.0, "7.0 of 6.1 MB"),
            (10, Some(0), 1.0, "0.0 of 0.0 MB"),
            (1_260_000, None, 0.0, "1.3 MB"),
        ] {
            progress.set(here, of);
            let (shown, words) = progress.told();
            assert!((shown - part).abs() < 1e-4, "{here} of {of:?}: {shown}");
            assert_eq!(words, said);
        }
        crate::words::untranslated(|| {
            progress.set(3_900_000, Some(6_059_807));
            assert_eq!(progress.told().1, "3,9 із 6,1 МБ");
        });
        progress.clear();
        assert_eq!(progress.told(), (0.0, String::new()));
    }

    /// Everything there is to say, asked for in Ukrainian.
    #[test]
    fn every_sentence_about_updates_has_a_translation() {
        let mut app = Tint::new(Asked::default());
        app.version = "0.4.13".into();
        assert!(section(&app).is_none() && offered(&app, 264.0, false).0.is_none(), "a build that knows of no releases speaks of them");
        app.updates.on = true;
        let missed = crate::words::untranslated(|| {
            for installs in [false, true] {
                app.updates.installs = installs;
                for offer in [None, Some(Offer { version: "0.5.0".into(), installs })] {
                    app.updates.offer = offer;
                    for checked in [None, Some((0.0, Calendar::new(FixedZone(0), 0)))] {
                        app.updates.checked = checked.clone();
                        use Activity::*;
                        for activity in [Idle, Checking, Downloading, Installing, Reopening] {
                            app.updates.activity = activity;
                            app.updates.progress.set(3_900_000, checked.is_some().then_some(6_059_807));
                            assert!(section(&app).is_some());
                            assert_eq!(offered(&app, 264.0, false).0.is_some(), app.updates.offer.is_some());
                        }
                    }
                }
            }
        });
        assert!(missed.is_empty(), "not in Ukrainian: {missed:#?}");
    }
}
