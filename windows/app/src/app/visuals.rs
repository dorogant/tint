//! The live background's settings, the cover and the visualizer: the Mac's
//! `VisualSettings` (Sources/Floe/Visualization/VisualSettings.swift) with its
//! presets, and the visualizer drawn from the analysis as it arrives.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, TimerMode};
use tint_backdrop::BackgroundKind;

use super::{App, with};
use crate::visualizer::{self, Shape, Style};
use crate::{BackgroundDial, BackgroundPreset, CoverShape, Playing, Surface, VisualizerShape, VisualizerStyle, Visuals};

/// A preset's values (`BackgroundLook` on the Mac).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Look {
    pub kind: Kind,
    pub reactivity: f32,
    pub speed: f32,
    pub glow: f32,
    pub vividness: f32,
    pub punch: f32,
    pub beam_count: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Fluid,
    #[default]
    Beams,
    Rain,
    Highway,
    Chladni,
}

impl Kind {
    fn backdrop(self) -> BackgroundKind {
        match self {
            Kind::Fluid => BackgroundKind::Fluid,
            Kind::Beams => BackgroundKind::Beams,
            Kind::Rain => BackgroundKind::Rain,
            Kind::Highway => BackgroundKind::Highway,
            Kind::Chladni => BackgroundKind::Chladni,
        }
    }

    fn ui(self) -> crate::BackgroundKind {
        match self {
            Kind::Fluid => crate::BackgroundKind::Fluid,
            Kind::Beams => crate::BackgroundKind::Beams,
            Kind::Rain => crate::BackgroundKind::Rain,
            Kind::Highway => crate::BackgroundKind::Highway,
            Kind::Chladni => crate::BackgroundKind::Chladni,
        }
    }

    fn from_ui(kind: crate::BackgroundKind) -> Kind {
        match kind {
            crate::BackgroundKind::Fluid => Kind::Fluid,
            crate::BackgroundKind::Beams => Kind::Beams,
            crate::BackgroundKind::Rain => Kind::Rain,
            crate::BackgroundKind::Highway => Kind::Highway,
            crate::BackgroundKind::Chladni => Kind::Chladni,
        }
    }
}

const BALANCED: Look = Look { kind: Kind::Beams, reactivity: 1.0, speed: 1.0, glow: 1.0, vividness: 1.0, punch: 1.0, beam_count: 6 };

/// The Mac's presets, value for value. `None` for Custom: whatever was last tuned.
fn preset_look(preset: BackgroundPreset) -> Option<Look> {
    let look = |kind, reactivity, speed, glow, vividness, punch, beam_count| Look { kind, reactivity, speed, glow, vividness, punch, beam_count };
    Some(match preset {
        BackgroundPreset::Custom => return None,
        BackgroundPreset::Subtle => look(Kind::Fluid, 0.6, 0.6, 0.6, 0.85, 0.4, 6),
        BackgroundPreset::Balanced => BALANCED,
        BackgroundPreset::Intense => look(Kind::Beams, 1.4, 1.3, 1.3, 1.25, 1.8, 8),
        BackgroundPreset::Club => look(Kind::Beams, 1.3, 1.0, 1.3, 1.2, 1.6, 8),
        BackgroundPreset::HipHop => look(Kind::Beams, 1.2, 0.5, 1.2, 1.1, 2.0, 6),
        BackgroundPreset::Rock => look(Kind::Beams, 1.1, 1.0, 1.2, 1.1, 1.3, 4),
        BackgroundPreset::Chill => look(Kind::Fluid, 0.85, 0.45, 1.0, 1.05, 0.6, 6),
        BackgroundPreset::Acoustic => look(Kind::Fluid, 0.75, 0.35, 0.8, 0.9, 0.3, 6),
        BackgroundPreset::Rainy => look(Kind::Rain, 0.9, 0.8, 0.9, 0.95, 0.8, 6),
    })
}

const PRESETS: [(BackgroundPreset, &str); 10] = [
    (BackgroundPreset::Custom, "custom"),
    (BackgroundPreset::Subtle, "subtle"),
    (BackgroundPreset::Balanced, "balanced"),
    (BackgroundPreset::Intense, "intense"),
    (BackgroundPreset::Club, "club"),
    (BackgroundPreset::HipHop, "hipHop"),
    (BackgroundPreset::Rock, "rock"),
    (BackgroundPreset::Chill, "chill"),
    (BackgroundPreset::Acoustic, "acoustic"),
    (BackgroundPreset::Rainy, "rainy"),
];

/// What is kept between runs, under the Mac's names and with its defaults.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VisualPrefs {
    /// On by default here, unlike the Mac: the Windows port was asked for its backgrounds.
    pub live_background: bool,
    pub look: Look,
    pub preset: String,
    pub custom_look: Option<Look>,
    pub strobe: bool,
    pub live_blur: f32,
    pub figure_size: f32,
    pub show_visualizer: bool,
    pub visualizer_style: String,
    pub visualizer_shape: String,
    pub sensitivity: f32,
    pub cover: String,
    pub cover_motion: bool,
    pub lyrics_beside: bool,
}

impl Default for VisualPrefs {
    fn default() -> VisualPrefs {
        VisualPrefs {
            live_background: true,
            look: BALANCED,
            preset: "balanced".into(),
            custom_look: None,
            strobe: false,
            live_blur: 1.0,
            figure_size: 1.0,
            show_visualizer: true,
            visualizer_style: "circular".into(),
            visualizer_shape: "rays".into(),
            sensitivity: 1.2,
            cover: "disc".into(),
            cover_motion: true,
            lyrics_beside: true,
        }
    }
}

impl VisualPrefs {
    fn preset(&self) -> BackgroundPreset {
        PRESETS.iter().find(|(_, name)| *name == self.preset).map_or(BackgroundPreset::Custom, |(preset, _)| *preset)
    }

    fn style(&self) -> Style {
        if self.visualizer_style == "normal" || self.visualizer_style == "strip" { Style::Strip } else { Style::Ring }
    }

    fn shape(&self) -> Shape {
        match self.visualizer_shape.as_str() {
            "bars" => Shape::Bars,
            "wave" => Shape::Wave,
            _ => Shape::Rays,
        }
    }

    /// Applies a preset; leaving Custom keeps its values to come back to.
    fn apply(&mut self, preset: BackgroundPreset) {
        if self.preset() == preset {
            return;
        }
        if self.preset() == BackgroundPreset::Custom {
            self.custom_look = Some(self.look);
        }
        self.look = preset_look(preset).unwrap_or(self.custom_look.unwrap_or(self.look));
        self.preset = PRESETS.iter().find(|(each, _)| *each == preset).map_or("custom", |(_, name)| name).into();
    }

    /// A knob a preset sets was touched by hand: the look is the listener's own now.
    fn edited(&mut self) {
        self.preset = "custom".into();
    }

    pub fn configure(&self, configuration: &mut tint_backdrop::BackgroundConfiguration) {
        configuration.kind = self.look.kind.backdrop();
        configuration.reactivity = self.look.reactivity;
        configuration.speed = self.look.speed;
        configuration.glow = self.look.glow;
        configuration.vividness = self.look.vividness;
        configuration.punch = self.look.punch;
        configuration.beam_count = usize::from(self.look.beam_count);
        configuration.strobe = self.strobe;
        configuration.blur = self.live_blur;
        configuration.figure_size = self.figure_size;
    }
}

impl crate::vault::Settings {
    pub fn live_background(&self) -> bool {
        self.visuals.live_background
    }
}

impl App {
    pub(super) fn bind_visuals(&mut self, window: &crate::MainWindow) {
        // Tint 0.1 kept only the kind, by name.
        if self.settings.chladni && self.settings.background.is_none() {
            self.settings.background = Some("chladni".into());
        }
        if let Some(name) = self.settings.background.take() {
            let kind = match name.as_str() {
                "fluid" => Some(Kind::Fluid),
                "beams" => Some(Kind::Beams),
                "rain" => Some(Kind::Rain),
                "highway" => Some(Kind::Highway),
                "chladni" => Some(Kind::Chladni),
                _ => None,
            };
            if let Some(kind) = kind {
                self.settings.visuals.look.kind = kind;
                self.settings.visuals.edited();
            }
            self.vault.save(&self.settings);
        }
        let visuals = window.global::<Visuals>();
        visuals.on_set_live(|on| with(|app| app.edit_visuals(|prefs| prefs.live_background = on)));
        visuals.on_choose_kind(|kind| with(|app| app.edit_visuals(|prefs| {
            prefs.look.kind = Kind::from_ui(kind);
            prefs.edited();
        })));
        visuals.on_choose_preset(|preset| with(|app| app.edit_visuals(|prefs| prefs.apply(preset))));
        // The Mac chooses a preset for each song from its genres and its sound;
        // that isn't ported yet, so the switch stays off.
        visuals.on_set_auto_preset(|_| with(|app| app.show_visuals()));
        visuals.on_set_dial(|dial, value| with(|app| app.edit_visuals(|prefs| {
            match dial {
                BackgroundDial::Reactivity => prefs.look.reactivity = value.clamp(0.0, 2.0),
                BackgroundDial::Speed => prefs.look.speed = value.clamp(0.25, 2.0),
                BackgroundDial::Glow => prefs.look.glow = value.clamp(0.0, 2.0),
                BackgroundDial::Vividness => prefs.look.vividness = value.clamp(0.5, 1.5),
                BackgroundDial::Punch => prefs.look.punch = value.clamp(0.0, 2.0),
                // Not part of any preset.
                BackgroundDial::Blur => {
                    prefs.live_blur = value.clamp(0.0, 2.0);
                    return;
                }
                BackgroundDial::FigureSize => {
                    prefs.figure_size = value.clamp(0.75, 2.0);
                    return;
                }
            }
            prefs.edited();
        })));
        visuals.on_set_beam_count(|count| with(|app| app.edit_visuals(|prefs| {
            prefs.look.beam_count = count.clamp(4, 8) as u8;
            prefs.edited();
        })));
        visuals.on_set_flashes(|on| with(|app| app.edit_visuals(|prefs| prefs.strobe = on)));
        visuals.on_choose_cover(|shape| with(|app| app.edit_visuals(|prefs| prefs.cover = if shape == CoverShape::Card { "card" } else { "disc" }.into())));
        visuals.on_set_cover_motion(|on| with(|app| app.edit_visuals(|prefs| prefs.cover_motion = on)));
        visuals.on_set_show_visualizer(|on| with(|app| app.edit_visuals(|prefs| prefs.show_visualizer = on)));
        visuals.on_choose_style(|style| with(|app| app.edit_visuals(|prefs| prefs.visualizer_style = if style == VisualizerStyle::Strip { "normal" } else { "circular" }.into())));
        visuals.on_choose_shape(|shape| with(|app| app.edit_visuals(|prefs| {
            prefs.visualizer_shape = match shape {
                VisualizerShape::Bars => "bars",
                VisualizerShape::Wave => "wave",
                VisualizerShape::Rays => "rays",
            }
            .into()
        })));
        visuals.on_set_sensitivity(|value| with(|app| app.edit_visuals(|prefs| prefs.sensitivity = value.clamp(0.25, 3.0))));

        let playing = window.global::<Playing>();
        playing.on_toggle_lyrics_beside(|| with(|app| {
            app.edit_visuals(|prefs| prefs.lyrics_beside = !prefs.lyrics_beside);
            app.sync_lyrics();
        }));
        playing.on_toggle_controls(|| with(|app| {
            let Some(window) = app.window.upgrade() else { return };
            let playing = window.global::<Playing>();
            playing.set_controls_hidden(!playing.get_controls_hidden());
            playing.set_controls_awake(false);
            window.global::<crate::Shell>().set_controls_awake(false);
        }));
        playing.on_open_cover_options(|| with(|app| {
            if let Some(window) = app.window.upgrade() {
                window.global::<crate::Shell>().set_panel(crate::Panel::Cover);
            }
        }));
        self.show_visuals();
    }

    fn edit_visuals(&mut self, edit: impl FnOnce(&mut VisualPrefs)) {
        let before = self.settings.visuals.clone();
        edit(&mut self.settings.visuals);
        if self.settings.visuals != before {
            self.vault.save(&self.settings);
        }
        self.show_visuals();
        self.pace();
    }

    /// Writes the settings into the panels, the background and Now Playing.
    pub(super) fn show_visuals(&mut self) {
        let Some(window) = self.window.upgrade() else { return };
        let prefs = &self.settings.visuals;
        let visuals = window.global::<Visuals>();
        visuals.set_live(prefs.live_background);
        visuals.set_kind(prefs.look.kind.ui());
        visuals.set_preset(prefs.preset());
        visuals.set_auto_preset(false);
        visuals.set_auto_status(Default::default());
        visuals.set_reactivity(prefs.look.reactivity);
        visuals.set_speed(prefs.look.speed);
        visuals.set_glow(prefs.look.glow);
        visuals.set_vividness(prefs.look.vividness);
        visuals.set_punch(prefs.look.punch);
        visuals.set_blur(prefs.live_blur);
        visuals.set_figure_size(prefs.figure_size);
        visuals.set_beam_count(i32::from(prefs.look.beam_count));
        visuals.set_flashes(prefs.strobe);
        visuals.set_cover_motion(prefs.cover_motion);
        visuals.set_sensitivity(prefs.sensitivity);
        let playing = window.global::<Playing>();
        playing.set_cover_shape(if prefs.cover == "card" { CoverShape::Card } else { CoverShape::Disc });
        playing.set_visualizer_shown(prefs.show_visualizer);
        playing.set_visualizer_style(if prefs.style() == Style::Strip { VisualizerStyle::Strip } else { VisualizerStyle::Circular });
        playing.set_visualizer_shape(match prefs.shape() {
            Shape::Rays => VisualizerShape::Rays,
            Shape::Bars => VisualizerShape::Bars,
            Shape::Wave => VisualizerShape::Wave,
        });
        playing.set_lyrics_beside(prefs.lyrics_beside);
        self.backdrop.set_settings(prefs);
        self.show_cover_backdrop();
        // A cover or a style chosen while nothing plays gets its figure at rest
        // now; while the clock runs, the next frame brings it.
        if !self.visualizer.timer.running() {
            self.draw_visualizer(true);
        }
    }

    /// The visualizer can be seen: shown in the settings, on Now Playing.
    pub(super) fn visualizer_shown(&self) -> bool {
        self.settings.visuals.show_visualizer && self.surface() == Surface::NowPlaying
    }

    /// Draws the visualizer from each new analysis frame while `live` and it
    /// can be seen; otherwise its clock stops and it rests flat.
    pub(super) fn pace_visualizer(&mut self, live: bool) {
        let run = live && self.visualizer_shown();
        if !run {
            if self.visualizer.timer.running() {
                self.visualizer.timer.stop();
                self.draw_visualizer(true);
            }
            return;
        }
        if !self.visualizer.timer.running() {
            // The analysis makes a frame every 33 ms; this looks a little more
            // often so a frame waits at most a few milliseconds to be drawn.
            self.visualizer.timer.start(TimerMode::Repeated, Duration::from_millis(16), || with(|app| app.draw_visualizer(false)));
        }
    }

    fn draw_visualizer(&mut self, rest: bool) {
        let Some(window) = self.window.upgrade() else { return };
        let frame = self.sound.levels();
        if !rest && frame.serial == self.visualizer.drawn {
            return;
        }
        self.visualizer.drawn = frame.serial;
        let sensitivity = self.settings.visuals.sensitivity;
        let mut levels = [0.0f32; tint_signal::BANDS];
        if !rest {
            for (level, source) in levels.iter_mut().zip(frame.levels) {
                *level = (source * sensitivity).clamp(0.0, 1.0);
            }
            self.visualizer.flow += (0.5 + f64::from(frame.rms * 5.0).min(1.5)) / 30.0;
        }
        let prefs = &self.settings.visuals;
        let style = visualizer::drawn_style(prefs.style(), prefs.cover == "card");
        visualizer::path(prefs.shape(), style, &levels, self.visualizer.flow, &mut self.visualizer.path);
        window.global::<Playing>().set_visualizer(self.visualizer.path.as_str().into());
    }
}

/// The visualizer's own state.
#[derive(Default)]
pub(super) struct VisualizerState {
    pub timer: slint::Timer,
    /// The analysis frame last drawn.
    pub drawn: u64,
    /// The Mac's `flow`: seconds that pass only while music plays, faster when loud.
    pub flow: f64,
    /// Reused for every frame's path.
    pub path: String,
}

#[cfg(test)]
mod tests {
    use super::{BALANCED, BackgroundPreset, Kind, Look, VisualPrefs};

    fn highway() -> VisualPrefs {
        let mut prefs = VisualPrefs::default();
        prefs.look.kind = Kind::Highway;
        prefs.edited();
        prefs
    }

    // The Mac's `VisualSettings.apply` sets `backgroundKind = look.kind`: a
    // preset is a whole look, kind included, and Custom brings back the look
    // tuned by hand. Choosing Intense over Highway shows Beams there too.
    #[test]
    fn a_preset_brings_its_own_kind_and_custom_brings_the_tuned_one_back() {
        let mut prefs = highway();
        assert_eq!(prefs.preset(), BackgroundPreset::Custom);

        prefs.apply(BackgroundPreset::Intense);
        assert_eq!(prefs.preset(), BackgroundPreset::Intense);
        assert_eq!(prefs.look, Look { kind: Kind::Beams, reactivity: 1.4, speed: 1.3, glow: 1.3, vividness: 1.25, punch: 1.8, beam_count: 8 });

        prefs.apply(BackgroundPreset::Rainy);
        assert_eq!(prefs.look.kind, Kind::Rain);

        prefs.apply(BackgroundPreset::Custom);
        assert_eq!(prefs.preset(), BackgroundPreset::Custom);
        assert_eq!(prefs.look, Look { kind: Kind::Highway, ..BALANCED });
    }

    #[test]
    fn leaving_a_preset_for_another_keeps_the_custom_look() {
        let mut prefs = highway();
        prefs.look.speed = 1.7;
        prefs.apply(BackgroundPreset::Subtle);
        prefs.apply(BackgroundPreset::Club);
        prefs.apply(BackgroundPreset::Custom);
        assert_eq!((prefs.look.kind, prefs.look.speed), (Kind::Highway, 1.7));
    }

    #[test]
    fn choosing_a_kind_by_hand_after_a_preset_makes_it_custom_and_keeps_the_kind() {
        let mut prefs = VisualPrefs::default();
        prefs.apply(BackgroundPreset::Intense);
        prefs.look.kind = Kind::Highway;
        prefs.edited();
        assert_eq!(prefs.preset(), BackgroundPreset::Custom);
        // Custom is now this look: Intense's values on Highway.
        prefs.apply(BackgroundPreset::Balanced);
        prefs.apply(BackgroundPreset::Custom);
        assert_eq!((prefs.look.kind, prefs.look.punch), (Kind::Highway, 1.8));
    }
}
