//! Settings: a sheet over the window, so a background, the glass or the
//! interface's size is judged on the window itself while it is being set
//! (`SettingsView` on the Mac, which is a window of its own there).

use crate::app::{TOOLBAR, Tint};
use crate::components::swapped;
use crate::controls::{PRESSED, sheen};
use crate::form::Slides;
use crate::icons::{CLOSE, INFO, PALETTE, PERSON, PLAY, RIBBED, SPARKLES, TUNE, WAVES};
use crate::theme::{BLACK, SECONDARY, WHITE, accent, hairline, hover, selection, snappy};
use crate::words::t;
use rune::{Color, Curve, Easing, El, Icon, Key, KeyEvent, ScrollSpec, TextEdit, Transition, Tx, col, el, row, spacer};

mod about;
mod behind;
mod equalizer;
pub(crate) mod looks;
mod playheads;
mod sound;

pub(crate) use about::is_client_id;
pub(crate) use sound::{choose, standing};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Visualizer,
    Background,
    Behind,
    Playback,
    /// Only where Tint can take the player's sound over.
    Equalizer,
    Appearance,
    Account,
    About,
}

impl Section {
    pub const ALL: [Section; 8] = [
        Section::Visualizer,
        Section::Background,
        Section::Behind,
        Section::Playback,
        Section::Equalizer,
        Section::Appearance,
        Section::Account,
        Section::About,
    ];

    /// Its name, its picture, and the line under its title, all in English.
    fn face(self) -> (&'static str, &'static Icon, &'static str) {
        match self {
            Section::Visualizer => ("Visualizer", &WAVES, "Make the music visible."),
            Section::Background => ("Background", &SPARKLES, "Set the atmosphere behind your music."),
            Section::Behind => ("Behind an album", &RIBBED, "Choose what your hand does to the glass there."),
            Section::Playback => ("Playback", &PLAY, "Choose how your music sounds and flows."),
            Section::Equalizer => ("Equalizer", &TUNE, "Shape what you hear."),
            Section::Appearance => ("Appearance", &PALETTE, "Make Tint feel like yours."),
            Section::Account => ("Account", &PERSON, "How Tint signs in to Spotify."),
            Section::About => ("About", &INFO, "A small, native home for your music."),
        }
    }
}

impl Section {
    /// `part` of the sheet for this section, as a key.
    fn key(self, part: &str) -> String {
        format!("settings-{part}{}", self.face().0.to_lowercase().replace(' ', "-"))
    }
}

/// What the sheet keeps while it is open and between openings.
pub struct Preferences {
    pub open: Option<Section>,
    pub copied_until: Option<f64>,
    /// The section it was left at.
    last: Section,
    pub(crate) slides: Slides,
    pub(crate) equalizer: equalizer::Page,
    /// A Soloist key and a Client ID as they are typed. Emptied once used and
    /// when the sheet closes.
    pub(crate) key: TextEdit,
    pub(crate) client: TextEdit,
}

impl Default for Preferences {
    fn default() -> Preferences {
        Preferences {
            open: None,
            copied_until: None,
            last: Section::default(),
            slides: Slides::default(),
            equalizer: Default::default(),
            key: TextEdit::new("").secure(),
            client: TextEdit::new(""),
        }
    }
}

impl crate::app::State {
    /// What is typed so far as a Soloist key. For tests: nothing shows it.
    #[doc(hidden)]
    pub fn preferences_key(&self) -> &str {
        &self.preferences.key.text
    }

    /// Has the equalizer's page show the line as it comes out, or a preset being named. For pictures.
    #[doc(hidden)]
    pub fn pose_equalizer(&mut self, response: bool, naming: Option<&str>) {
        self.preferences.equalizer.pose(response, naming);
    }
}

impl Tint {
    /// Opens Settings, at `section` or where it was left.
    pub fn open_settings(&mut self, section: Option<Section>, tx: &mut Tx) {
        let section = section.unwrap_or(self.preferences.last);
        self.toolbar.close();
        self.show_section(section, tx);
    }

    /// What the comma does.
    pub(crate) fn toggle_settings(&mut self, tx: &mut Tx) {
        if self.preferences.open.is_some() { self.close_settings() } else { self.open_settings(None, tx) }
    }

    fn show_section(&mut self, section: Section, tx: &mut Tx) {
        if tx.by_keys() {
            tx.instant();
        }
        (self.preferences.open, self.preferences.last) = (Some(section), section);
        if section != Section::Account {
            self.preferences.copied_until = None;
        }
        if section == Section::Playback {
            self.send(tx, crate::app::Intent::FindEngine);
        }
    }

    pub(crate) fn close_settings(&mut self) {
        self.preferences.open = None;
        self.preferences.copied_until = None;
        self.preferences.equalizer.close();
        self.preferences.key = TextEdit::new("").secure();
        self.preferences.client = TextEdit::new("");
    }
}

/// Settings' own keys: the comma every Mac app opens them with, and the way out.
pub(crate) fn on_key(app: &mut Tint, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.is_command(',') {
        if !tx.key_repeat() {
            app.toggle_settings(tx);
        }
        return true;
    }
    if app.preferences.open.is_none() {
        return false;
    }
    if event.key == Key::Escape {
        app.close_settings();
    }
    // While it is open the page behind it hears nothing.
    true
}

/// The open sheet, over a window `width` by `height`.
pub fn sheet(app: &Tint, section: Section, width: f32, height: f32) -> El {
    let s = app.scale();
    // In a low window it stays under the toolbar: the window's own buttons are drawn over
    // everything and would lie across its edge.
    let strip = s.px(TOOLBAR);
    let (wide, tall) = (s.px(880.0).min(width - s.margin * 6.0), s.px(640.0).min(height - strip - s.margin));
    let side = s.px(200.0);
    let card = row()
        .key("settings")
        .role("dialog")
        .label(t("Settings"))
        .absolute(((width - wide) / 2.0).round(), ((height - tall) / 2.0).round().max(strip))
        .size(wide, tall)
        .radius(s.corner)
        .fill(Color::srgb(0x10141c))
        .border(1.0, hairline(0.0))
        .shadow(18.0, 48.0, BLACK.alpha(0.5))
        .modal(true, Tint::close_settings)
        .child(sidebar(app, section, side, tall))
        .child(page(app, section, wide - side, tall));
    let (arrive, leave) = (Curve::tween(0.2, Easing::EASE_OUT), Curve::tween(0.12, Easing::EASE_IN));
    el()
        .key("settings-over")
        .transition(Transition::opacity())
        .transition_motion(arrive, leave)
        .absolute(0.0, 0.0)
        .size(width, height)
        .child(el().absolute(0.0, 0.0).size(width, height).fill(BLACK.alpha(0.42)))
        .child(card)
}

fn sidebar(app: &Tint, open: Section, width: f32, height: f32) -> El {
    let s = app.scale();
    let (gap, tall, radius) = (s.px(3.0), s.px(34.0), s.px(9.0));
    let list = col()
        .size(width, height)
        .px(s.px(10.0))
        .pt(s.px(20.0))
        .gap(gap)
        // Nothing in the sheet reaches its corners but this, so nothing is cut to them (`Scale::uncut`).
        .corners([s.corner, 0.0, 0.0, s.corner])
        .fill(WHITE.alpha(0.025))
        .child(s.label(t("Settings"), 18.0, 700.0, 1.0).px(s.px(10.0)).pb(s.px(12.0)));
    let sections = Section::ALL.into_iter().filter(|section| *section != Section::Equalizer || app.engine.equalizer);
    let mut tabs = col().w_full().gap(gap);
    let plate = || el().key("settings-selection").w_full().h(tall).radius(radius).fill(selection()).inert();
    let still = app.still.get();
    if !still && let Some(index) = sections.clone().position(|section| section == open) {
        tabs = tabs.child(plate().absolute(0.0, index as f32 * (tall + gap)).motion(snappy()));
    }
    for section in sections {
        let (name, glyph, _) = section.face();
        let on = section == open;
        let mut line = row()
            .key(section.key(""))
            .w_full()
            .h(tall)
            .px(s.px(10.0))
            .gap(s.px(11.0))
            .radius(radius)
            .center_y()
            .role("tab")
            .label(t(name))
            .checked(on)
            .focusable(true)
            .on_press(move |app: &mut Tint, tx: &mut Tx| app.show_section(section, tx))
            .child(s.symbol(glyph, 16.0, 0.8).color(if on { accent() } else { WHITE.alpha(0.7) }))
            .child(s.label(t(name), 13.0, 600.0, if on { 1.0 } else { 0.82 }).shrink().truncate());
        if on && still {
            let fade = Curve::tween(0.1, Easing::EASE_OUT);
            line = line.child(plate().absolute(0.0, 0.0).transition(Transition::opacity()).transition_motion(fade, fade));
        } else if !on {
            line = line.hover_fill(hover());
        }
        tabs = tabs.child(line);
    }
    list.child(tabs)
}

fn page(app: &Tint, section: Section, width: f32, height: f32) -> El {
    let s = app.scale();
    let (name, glyph, summary) = section.face();
    let round = s.px(28.0);
    let close = el()
        .key("settings-close")
        .size(round, round)
        .radius(round / 2.0)
        .center()
        .fill(WHITE.alpha(0.07))
        .role("button")
        .label(t("Close"))
        .focusable(true)
        .hover_group_pointer()
        .press_scale(PRESSED)
        .on_press(|app: &mut Tint| app.close_settings())
        .child(sheen(round / 2.0))
        .child(s.symbol(&CLOSE, 13.0, 0.8));
    let tile = s.px(44.0);
    let header = row()
        .w_full()
        .center_y()
        .gap(s.px(14.0))
        .px(s.px(24.0))
        .pt(s.px(20.0))
        .pb(s.px(14.0))
        .child(
            el().size(tile, tile).radius(s.px(13.0)).center().fill(accent().alpha(0.14)).a11y_hidden().child(swapped(
                app,
                s.symbol(glyph, 21.0, 1.0).color(accent()).key(section.key("face-")),
            )),
        )
        .child(swapped(
            app,
            col()
                .key(section.key("head-"))
                .gap(s.px(2.0))
                .shrink()
                .min_w(0.0)
                .child(s.label(t(name), 20.0, 700.0, 1.0).role("heading"))
                .child(s.label(t(summary), 12.5, 400.0, SECONDARY).wrap()),
        ))
        .child(spacer())
        .child(close);
    // Between the edges of the body below, which round for themselves: at Windows' Compact both are 42, and not 43.
    let across = width - 2.0 * s.px(24.0);
    let rows = match section {
        Section::Visualizer => looks::visualizer(app, across),
        Section::Background => looks::background(app, across),
        Section::Behind => behind::rows(app, across),
        Section::Playback => sound::playback(app),
        Section::Equalizer => equalizer::equalizer(app, across),
        Section::Appearance => looks::appearance(app, across),
        Section::Account => about::account(app),
        Section::About => about::about(app),
    };
    // Said over what would move if Tint heard the music, and in sight however far down that is.
    let moves = matches!(section, Section::Visualizer | Section::Background);
    let unheard = moves.then(|| crate::visuals::unheard(app, "settings-unheard", true)).flatten();
    let unheard = unheard.map(|notice| el().w_full().px(s.px(24.0)).pb(s.px(16.0)).child(notice));
    // Keyed by section, so each opens at its top.
    let body = col()
        .key(section.key("page-"))
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .px(s.px(24.0))
        .pb(s.px(28.0))
        .gap(s.px(20.0))
        .scroll(ScrollSpec::default())
        .children(rows);
    // What is tried out stays where it is seen while the rest is scrolled.
    let body = if section == Section::Behind {
        let stage = el().px(s.px(24.0)).pb(s.px(18.0)).child(behind::stage(app, across));
        col().key("settings-behind-all").w_full().grow(1.0).shrink().min_h(0.0).child(stage).child(body)
    } else {
        body
    };
    col().size(width, height).mount_whole().child(header).children(unheard).child(swapped(app, body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::Nobody;
    use crate::model::{Account, DeveloperApp, Engine, HiddenArtist, Loadable, Stage};
    use crate::settings::{CoverShape, Playhead, Style};

    /// Every section in every state it can be in, asked for in Ukrainian.
    #[test]
    fn every_sentence_of_settings_has_a_translation() {
        let mut app = Tint::new(Nobody);
        let stages = [
            Stage::Off,
            Stage::Starting,
            Stage::NoEngine,
            Stage::NoKey,
            Stage::Pairing("Made Up".into()),
            Stage::Ready,
            Stage::Failed("Playback failed".into()),
            Stage::Expired,
        ];
        let accounts = [None, Some(Account::SignedOut(None)), Some(Account::Restoring), Some(Account::Authorizing), Some(Account::Connected)];
        let mut missed = crate::words::untranslated(|| {
            for section in Section::ALL {
                for (index, stage) in stages.iter().enumerate() {
                    let odd = index % 2 == 1;
                    app.engine = Engine {
                        stage: stage.clone(),
                        has_key: odd,
                        found: odd.then(|| "1.0 (made up)".into()),
                        looking: index == 2,
                        homebrew: index > 1,
                        installing: index == 3,
                        trouble: None,
                        equalizer: true,
                        shaping: crate::model::Shaping::Waiting,
                        unheard: true,
                        output: None,
                    };
                    app.settings.equalizer.on = odd;
                    app.settings.plays_here = odd;
                    app.settings.client_id = (index > 4).then(|| "made up".into());
                    app.developer = DeveloperApp { id: odd.then(|| "made up".into()), built_in: index > 3, redirect: String::new() };
                    app.library.account = accounts[index % accounts.len()].clone();
                    app.library.hidden = if odd { vec![HiddenArtist { uri: "spotify:artist:1".into(), name: "Rain".into() }] } else { Vec::new() };
                    drop(sheet(&app, section, 1200.0, 800.0));
                }
            }
            // What is said under the playhead's designs, and where the visualizer's strip is in their place.
            app.engine.unheard = false;
            for &design in Playhead::ALL {
                app.settings.playhead = design;
                drop(sheet(&app, Section::Visualizer, 1200.0, 800.0));
            }
            app.settings.visualizer.style = Style::Normal;
            for cover in [CoverShape::Disc, CoverShape::Card] {
                app.settings.cover = cover;
                drop(sheet(&app, Section::Visualizer, 1200.0, 800.0));
            }
            app.connect.available = true;
            app.engine.unheard = true;
            app.library.account = Some(Account::Connected);
            drop(crate::toolbar::toolbar(&app, 1200.0, Default::default()));
            for still in [false, true] {
                app.still.set(still);
                drop(crate::visuals::panel(&app));
            }
            drop(crate::appearance::panel(&app));
            for results in [Loadable::Idle, Loadable::Loading, Loadable::Failed("Playback failed".into()), Loadable::Ready(Default::default())] {
                app.search.results = results;
                drop(crate::search::page(&app, 900.0));
            }
        });
        // The one sentence that came from the engine and not from here.
        missed.retain(|words| words != "Playback failed");
        assert!(missed.is_empty(), "not in Ukrainian: {missed:#?}");
    }
}
