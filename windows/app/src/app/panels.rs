//! What the frame offers beyond the library and the player: Settings'
//! Appearance, Account and About, the song's menu, and the Queue and Devices
//! panels (the port of Sources/Floe/Playback/ConnectModel.swift).

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel};
use tint_artwork::{CoverColorExtractor, CoverPalette, OkLab, Rgb};
use tint_web::{Access, ClientId, Connect, ConnectDevice, ConnectError, ConnectRequest, ConnectSection, Connection, Track};

use super::{App, library, with};
use crate::artwork::Cover;
use crate::thumbs::Size;
use crate::{journal, links, presence};

/// Settings that belong to the frame, saved with the rest. The Mac's defaults,
/// but for the glass: see `GLASS`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FramePrefs {
    pub accent_from_cover: bool,
    /// "green", "blue", "violet" or "amber".
    pub fixed_accent: String,
    /// 0 Compact, 1 Standard, 2 Large.
    pub interface_size: u8,
    pub glass: f32,
    pub reduce_motion: bool,
    pub backdrop_blur: f32,
    pub check_updates: bool,
    /// "Not now" on the setup's library step: playback alone until the
    /// account menu connects the library.
    pub library_later: bool,
}

impl Default for FramePrefs {
    fn default() -> FramePrefs {
        FramePrefs {
            accent_from_cover: false,
            fixed_accent: "blue".into(),
            interface_size: 1,
            glass: GLASS,
            reduce_motion: false,
            backdrop_blur: 9.0,
            check_updates: true,
            library_later: false,
        }
    }
}

/// The Mac ships 0.62, and on a laptop's panel the live background then shows
/// only round the panes: Chladni's sand and Rain's drops are hard to make out
/// through them. At 0.40 every kind reads through the panes, and white text keeps
/// reading over Beams' brightest beams (checked on all five kinds, playing). The
/// dimmed words get their contrast floor from `ShellTokens.thin` at this value.
pub const GLASS: f32 = 0.40;

const ACCENTS: [&str; 4] = ["green", "blue", "violet", "amber"];
/// Compact, Standard, Large: the Mac's InterfaceScale (1, 1.12, 1.25) over 1.12.
/// Windows' own scale already makes a point as large as the Mac's Standard one:
/// at 125% on a 15.6-inch 1080p laptop a point is 1/113 inch, and a Mac point at
/// Standard on a 14-inch MacBook is 1.12/127 = 1/113 inch. Standard at 1.12 over
/// that made Tint 12% larger than the Mac and left a maximised window 1371 x 715
/// points, where Now Playing's 390 points of controls took 55% of the height
/// (44% on the Mac) and the cover was what gave way. At 1.0 it is 1536 x 801,
/// about the Mac's default window.
const SIZES: [f32; 3] = [0.89, 1.0, 1.12];

/// The frame's own state.
#[derive(Default)]
pub(super) struct Panels {
    connect: Connect,
    /// The half of the Connect panel last opened, refreshed after a sign-in.
    section: Option<ConnectSection>,
    pub(super) queue: Rc<VecModel<crate::QueueTrack>>,
    /// The playing cover's accent and highlight, for "Accent from cover".
    cover_accent: Option<CoverPalette>,
    /// The playing cover, which the still backdrop is made from.
    backdrop_cover: Option<Arc<Cover>>,
    /// The cover and blur the still backdrop on the window was made from.
    backdrop_made: Option<(Arc<Cover>, f32)>,
    /// Puts "Copied" back to "Copy".
    copied: Timer,
    /// The system's own scale, under the interface size laid over it.
    system_scale: Option<f32>,
    applied_scale: f32,
    /// The window has been fitted to its screen once it existed.
    placed: bool,
}

impl App {
    pub(super) fn bind_panels(&mut self, window: &crate::MainWindow) {
        let shell = window.global::<crate::Shell>();
        shell.on_open_settings(|| with(|app| {
            if let Some(window) = app.window.upgrade() {
                window.global::<crate::Shell>().set_panel(crate::Panel::Settings);
            }
        }));
        shell.on_set_accent_from_cover(|on| with(|app| app.edit_frame(|prefs| prefs.accent_from_cover = on)));
        shell.on_set_reduce_motion(|on| with(|app| app.edit_frame(|prefs| prefs.reduce_motion = on)));
        shell.on_open_song_artist(|index| with(|app| app.open_song_artist(index.max(0) as usize)));
        shell.on_open_update(|| {
            links::open_browser(RELEASES);
        });

        let preferences = window.global::<crate::Preferences>();
        preferences.set_version(env!("CARGO_PKG_VERSION").into());
        preferences.on_set_fixed_accent(|index| with(|app| {
            let name = ACCENTS.get(index.max(0) as usize).copied().unwrap_or("blue");
            app.edit_frame(|prefs| prefs.fixed_accent = name.into());
        }));
        preferences.on_set_interface_size(|size| with(|app| app.edit_frame(|prefs| prefs.interface_size = size.clamp(0, 2) as u8)));
        preferences.on_set_glass(|glass| with(|app| app.edit_frame(|prefs| prefs.glass = glass.clamp(0.2, 0.9))));
        preferences.on_set_backdrop_blur(|blur| with(|app| app.edit_frame(|prefs| prefs.backdrop_blur = blur.clamp(0.0, 18.0))));
        preferences.on_set_check_updates(|on| with(|app| app.edit_frame(|prefs| prefs.check_updates = on)));
        preferences.on_open_release_notes(|| {
            links::open_browser(RELEASES);
        });
        preferences.on_open_link(|url| {
            // Only addresses Tint itself put in Settings; nothing typed.
            if url.starts_with("https://") {
                links::open_browser(&url);
            }
        });
        preferences.on_use_client_id(|typed| with(|app| app.use_client_id(&typed)));

        let setup = window.global::<crate::Setup>();
        setup.set_redirect_address(tint_web::Endpoints::REDIRECT_URI.into());
        setup.on_copy(|text| {
            crate::clipboard::copy(&text);
            with(|app| {
                let Some(window) = app.window.upgrade() else { return };
                window.global::<crate::Setup>().set_copied(true);
                app.panels.copied.start(TimerMode::SingleShot, Duration::from_secs(2), || with(|app| {
                    if let Some(window) = app.window.upgrade() {
                        window.global::<crate::Setup>().set_copied(false);
                    }
                }));
            });
        });
        setup.on_skip_library(|| with(|app| app.skip_library()));

        let connect = window.global::<crate::Connect>();
        connect.set_queue(ModelRc::from(self.panels.queue.clone()));
        connect.on_refresh_queue(|| with(|app| app.refresh_connect(ConnectSection::Queue)));
        connect.on_refresh_devices(|| with(|app| app.refresh_connect(ConnectSection::Devices)));
        connect.on_connect(|| with(|app| app.authorize_connect()));
        connect.on_transfer(|id| with(|app| app.transfer(&id)));
        connect.on_play_here(|| with(|app| app.play_here()));

        self.show_frame();
        self.show_client_id();
    }

    fn edit_frame(&mut self, edit: impl FnOnce(&mut FramePrefs)) {
        let before = self.settings.frame.clone();
        edit(&mut self.settings.frame);
        if self.settings.frame != before {
            self.vault.save(&self.settings);
            self.show_frame();
            if self.settings.frame.reduce_motion != before.reduce_motion {
                self.pace();
            }
        }
    }

    /// Reduce motion as the frame and the clocks should take it: the app's
    /// switch or Windows' own "Show animations" turned off.
    pub(super) fn reduced_motion(&self) -> bool {
        self.settings.frame.reduce_motion || !presence::animations_enabled()
    }

    /// Puts every frame setting on the window.
    pub(super) fn show_frame(&mut self) {
        let Some(window) = self.window.upgrade() else { return };
        let prefs = self.settings.frame.clone();
        let shell = window.global::<crate::Shell>();
        shell.set_accent_from_cover(prefs.accent_from_cover);
        shell.set_reduce_motion(prefs.reduce_motion);
        let tokens = window.global::<crate::ShellTokens>();
        tokens.set_still(self.reduced_motion());
        tokens.set_glass(prefs.glass);
        window.global::<crate::PlayingTheme>().set_glass(prefs.glass);
        let preferences = window.global::<crate::Preferences>();
        preferences.set_fixed_accent(ACCENTS.iter().position(|name| *name == prefs.fixed_accent).unwrap_or(1) as i32);
        preferences.set_interface_size(i32::from(prefs.interface_size));
        preferences.set_glass(prefs.glass);
        preferences.set_backdrop_blur(prefs.backdrop_blur);
        preferences.set_check_updates(prefs.check_updates);
        self.show_accent();
        self.apply_interface_size();
        self.show_cover_backdrop();
    }

    /// The playing cover arrived (or went).
    pub(super) fn cover_backdrop(&mut self, cover: Option<Arc<Cover>>) {
        self.panels.backdrop_cover = cover;
        self.show_cover_backdrop();
    }

    /// The Mac's still backdrop while the live background is off: the cover
    /// blurred by Settings' Cover backdrop slider. Made again only when the
    /// cover or the blur changes; with the live background on it is let go.
    pub(super) fn show_cover_backdrop(&mut self) {
        let Some(window) = self.window.upgrade() else { return };
        let blur = self.settings.frame.backdrop_blur;
        let wanted = self.panels.backdrop_cover.clone().filter(|_| !self.settings.live_background());
        let same = match (&wanted, &self.panels.backdrop_made) {
            (Some(cover), Some((made, made_blur))) => Arc::ptr_eq(cover, made) && *made_blur == blur,
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        let image = wanted.as_ref().map_or_else(slint::Image::default, |cover| {
            slint::Image::from_rgba8_premultiplied(crate::artwork::backdrop(&cover.small, blur))
        });
        self.panels.backdrop_made = wanted.map(|cover| (cover, blur));
        window.global::<crate::Shell>().set_cover_backdrop(image);
    }

    /// The playing cover's colours arrived (or went): the accent follows them
    /// when Settings says so.
    pub(super) fn cover_accent(&mut self, palette: Option<CoverPalette>) {
        self.panels.cover_accent = palette;
        if self.settings.frame.accent_from_cover {
            self.show_accent();
        }
    }

    fn show_accent(&self) {
        let Some(window) = self.window.upgrade() else { return };
        let palette = match (&self.panels.cover_accent, self.settings.frame.accent_from_cover) {
            (Some(cover), true) => cover.clone(),
            _ => CoverPalette::fixed(&self.settings.frame.fixed_accent),
        };
        let highlight = color(palette.highlight);
        let theme = window.global::<crate::Theme>();
        theme.set_accent(color(palette.rgb));
        theme.set_on_accent(color(palette.on_accent()));
        window.global::<crate::ShellTokens>().set_highlight(highlight);
        window.global::<crate::PageTheme>().set_highlight(highlight);
        let playing = window.global::<crate::PlayingTheme>();
        playing.set_highlight(highlight);
        let (base, pale) = visualizer_tints(palette.highlight);
        playing.set_visualizer(color(base));
        playing.set_visualizer_pale(color(pale));
    }

    /// Lays the interface size over the system's scale, as the Mac's
    /// InterfaceScale magnifies the whole window and not its frame, and keeps
    /// the window on its screen at the scale that makes.
    pub(super) fn apply_interface_size(&mut self) {
        let Some(window) = self.window.upgrade() else { return };
        let frame = window.window();
        let now = frame.scale_factor();
        // Windows says its own scale outright. Elsewhere (a developer's machine)
        // a scale that isn't ours is the system's: the window moved to another
        // screen or the display's scale changed.
        let system = presence::system_scale(frame).unwrap_or(match self.panels.system_scale {
            Some(system) if (now - self.panels.applied_scale).abs() < 1e-3 => system,
            _ => now,
        });
        let tokens = window.global::<crate::ShellTokens>();
        let minimum = (tokens.get_minimum_width(), tokens.get_minimum_height());
        let default = (tokens.get_default_width(), tokens.get_default_height());
        // The window's own screen once it exists; before, the main one, where it opens.
        let own = presence::work_area(frame);
        let work = own.or_else(presence::main_work_area);
        let wanted = SIZES[usize::from(self.settings.frame.interface_size.min(2))];
        let factor = work.map_or(wanted, |work| wanted.min(presence::largest_factor(work, system, minimum))).max(SIZES[0]);
        let scale = system * factor;
        let changed = (now - scale).abs() >= 1e-3;
        self.panels.system_scale = Some(system);
        self.panels.applied_scale = scale;
        self.backdrop.expect_scale(scale);
        if changed {
            journal::note(&format!("app: interface at {factor:.2} over the system's {system:.2}"));
            frame.dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged { scale_factor: scale });
            // A new scale leaves the window's logical size as it was, and Slint then asks
            // Windows for a window that size at the new scale. At the size it already has,
            // Windows sends no resize, so the restored window opened laid out at 1.25 and
            // drawn at 1.4: 1366 points across a 1708-pixel window, the right edge and the
            // bottom bar cut off until it was maximised. Saying the size here settles it.
            let size = frame.size();
            if size.width > 0 && size.height > 0 {
                frame.dispatch_event(slint::platform::WindowEvent::Resized { size: size.to_logical(scale) });
            }
            self.browser.thumbs.set_scale(scale);
        }
        let Some(work) = work else { return };
        if frame.is_maximized() || frame.is_fullscreen() || !(changed || !self.panels.placed) {
            return;
        }
        // Sizes go to the window in pixels: a size in points would be turned
        // into pixels at Windows' scale, not at the one laid over it.
        let placement = if own.is_none() {
            presence::place(work, system, scale, default, minimum, None)
        } else {
            self.panels.placed = true;
            let (size, at) = (frame.size(), frame.position());
            let points = (size.width as f32 / scale, size.height as f32 / scale);
            let placement = presence::place(work, system, scale, points, minimum, Some((at.x, at.y)));
            if (placement.width, placement.height, placement.left, placement.top) == (size.width, size.height, at.x, at.y) {
                return;
            }
            placement
        };
        journal::note(&format!("app: window {}x{} at {},{} in {}x{}", placement.width, placement.height, placement.left, placement.top, work.right - work.left, work.bottom - work.top));
        frame.set_size(slint::PhysicalSize::new(placement.width, placement.height));
        frame.set_position(slint::PhysicalPosition::new(placement.left, placement.top));
    }

    fn open_song_artist(&mut self, index: usize) {
        let Some(track) = self.player.state().display_track() else { return };
        let Some(id) = track.artists.get(index).and_then(|artist| artist.uri.as_deref()).and_then(|uri| tint_web::uri::id(uri, tint_web::uri::Kind::Artist)) else { return };
        let route = library::Route::Artist(id.to_owned());
        self.go(route);
    }

    /// Settings > Account > "Another Client ID": the library signs in again through it.
    fn use_client_id(&mut self, typed: &str) {
        let Some(window) = self.window.upgrade() else { return };
        if ClientId::parse(typed).is_none() {
            window.global::<crate::Setup>().set_library_notice("A Client ID is 32 letters and digits, from your app's page in Spotify's developer dashboard.".into());
            return;
        }
        self.disconnect_library();
        self.connect_library(typed);
    }

    pub(super) fn show_client_id(&self) {
        let Some(window) = self.window.upgrade() else { return };
        let id = self.browser.tokens.client_id().unwrap_or_default();
        window.global::<crate::Preferences>().set_client_id(id.as_str().into());
        let setup = window.global::<crate::Setup>();
        if setup.get_client_id().is_empty() {
            setup.set_client_id(id.into());
        }
    }

    /// "Not now" on the library's step: playback alone, the account menu
    /// offering the library later.
    fn skip_library(&mut self) {
        self.browser.cancel_login();
        self.edit_frame(|prefs| prefs.library_later = true);
        self.show_stage();
    }

    /// The stage once playback works: the library's step, until the library
    /// is connected or put off.
    pub(super) fn after_playback(&self) -> crate::SetupStage {
        let library = self.browser.library.connection();
        let settled = matches!(library, Connection::Connected | Connection::Checking);
        if settled || self.settings.frame.library_later { crate::SetupStage::Ready } else { crate::SetupStage::Library }
    }

    /// Moves between the library's step and the window proper as the library's
    /// connection changes; the stages before playback works are the player's.
    pub(super) fn show_stage(&self) {
        let Some(window) = self.window.upgrade() else { return };
        let setup = window.global::<crate::Setup>();
        if matches!(setup.get_stage(), crate::SetupStage::Library | crate::SetupStage::Ready) && self.player.state().is_connected() {
            setup.set_stage(self.after_playback());
        }
    }

    // --------------------------------------------------------- queue and devices

    /// Another song began: an open Queue reads Spotify's again, as the Mac's
    /// panel does with `.task(id: track)`.
    pub(super) fn song_changed_for_connect(&mut self) {
        let Some(window) = self.window.upgrade() else { return };
        if window.global::<crate::Shell>().get_panel() == crate::Panel::Queue {
            self.refresh_connect(ConnectSection::Queue);
        }
    }

    pub(super) fn refresh_connect(&mut self, section: ConnectSection) {
        self.panels.section = Some(section);
        let request = self.panels.connect.refresh(section);
        self.show_connect();
        self.run_connect(request);
    }

    fn run_connect(&mut self, request: ConnectRequest) {
        library::ask(self, move |client| request.run(client), move |app, loaded| {
            if app.panels.connect.finish(request, loaded) {
                app.show_connect();
            }
        });
    }

    /// "Connect" in the panel: a sign-in that also covers playback.
    fn authorize_connect(&mut self) {
        let Some(id) = self.browser.tokens.client_id().and_then(|id| ClientId::parse(&id)) else {
            self.show_connect();
            return;
        };
        if self.browser.sign_in.is_some() || !self.panels.connect.begin_authorizing() {
            return;
        }
        let sign_in = match self.browser.tokens.begin_sign_in(&id, Access::LibraryAndPlayback) {
            Ok(sign_in) => sign_in,
            Err(error) => {
                let section = self.panels.section.unwrap_or(ConnectSection::Queue);
                self.panels.connect.finish_authorizing(Err(error), section);
                self.show_connect();
                return;
            }
        };
        if !links::open_browser(sign_in.url()) {
            let section = self.panels.section.unwrap_or(ConnectSection::Queue);
            self.panels.connect.finish_authorizing(Err(tint_web::SignInError::Cancelled), section);
            self.show_connect();
            return;
        }
        self.browser.sign_in = Some(sign_in.cancel_handle());
        self.show_connect();
        self.runtime.spawn_blocking(move || {
            let result = sign_in.finish(tint_web::SIGN_IN_TIMEOUT);
            let _ = slint::invoke_from_event_loop(move || with(|app| {
                app.browser.sign_in = None;
                let section = app.panels.section.unwrap_or(ConnectSection::Queue);
                let request = app.panels.connect.finish_authorizing(result, section);
                app.show_connect();
                if let Some(request) = request {
                    app.run_connect(request);
                }
            }));
        });
    }

    fn transfer(&mut self, id: &str) {
        let Some(device) = self.panels.connect.devices().iter().find(|device| device.id.as_deref() == Some(id)).cloned() else { return };
        self.transfer_to(&device);
    }

    fn transfer_to(&mut self, device: &ConnectDevice) {
        let Some(request) = self.panels.connect.begin_transfer(device) else { return };
        self.show_connect();
        let job = request.clone();
        library::ask(self, move |client| job.run(client), move |app, result| {
            let next = app.panels.connect.finish_transfer(request, result);
            app.show_connect();
            if let Some(next) = next {
                app.run_connect(next);
            }
        });
    }

    /// "Play here": playback moves to Tint's own device.
    fn play_here(&mut self) {
        let Some(window) = self.window.upgrade() else { return };
        let name = window.global::<crate::Setup>().get_device_name();
        let device = self.panels.connect.devices().iter().find(|device| device.name == name.as_str()).cloned();
        match device {
            Some(device) => self.transfer_to(&device),
            None => self.refresh_connect(ConnectSection::Devices),
        }
    }

    fn show_connect(&mut self) {
        let Some(window) = self.window.upgrade() else { return };
        let connect = window.global::<crate::Connect>();
        let state = &self.panels.connect;
        connect.set_loading(state.is_loading());
        connect.set_needs_permission(state.needs_permission() || self.browser.tokens.client_id().is_some() && !self.browser.tokens.has_playback_controls());
        connect.set_error(state.error().map(connect_message).unwrap_or_default().into());
        connect.set_has_current(state.current().is_some());
        connect.set_current(state.current().map(queue_track).unwrap_or_default());
        let name = window.global::<crate::Setup>().get_device_name();
        let devices: Vec<crate::Device> = state
            .devices()
            .iter()
            .map(|device| crate::Device {
                id: device.id.clone().unwrap_or_default().into(),
                name: device.name.as_str().into(),
                kind: device_kind(&device.kind),
                active: device.is_active,
                restricted: device.is_restricted || device.id.is_none(),
                pending: state.is_transferring() && !device.is_active,
            })
            .collect();
        connect.set_can_play_here(!state.devices().iter().any(|device| device.is_active && device.name == name.as_str()));
        connect.set_devices(ModelRc::new(VecModel::from(devices)));

        // The queue's rows keep their covers when the same songs come back.
        let tracks = state.queue();
        let thumbs = &self.browser.thumbs;
        let cover = |track: &Track| track.album.as_ref().and_then(|album| thumbs.pick(&album.images, Size::Row)).map(str::to_owned);
        let same = self.panels.queue.row_count() == tracks.len()
            && tracks.iter().enumerate().all(|(row, track)| self.panels.queue.row_data(row).is_some_and(|shown| shown.id == track.uri.as_str()));
        let refill = (!same).then(|| (tracks.iter().map(queue_track).collect::<Vec<_>>(), tracks.iter().map(cover).collect::<Vec<_>>()));
        let current = state.current().and_then(cover);
        if let Some((rows, urls)) = refill {
            self.panels.queue.set_vec(rows);
            self.cover_list(super::covers::List::Queue, urls);
        }
        self.cover_list(super::covers::List::QueueCurrent, vec![current]);
    }
}

/// Where "Update" and "Release notes" go.
const RELEASES: &str = "https://github.com/dorogant/tint/releases";

fn queue_track(track: &Track) -> crate::QueueTrack {
    crate::QueueTrack {
        id: track.uri.as_str().into(),
        title: track.name.as_str().into(),
        artists: track.artist_line().into(),
        length: tint_web::format::duration(track.duration_ms).into(),
        cover: Default::default(),
        has_cover: false,
    }
}

fn device_kind(kind: &str) -> crate::DeviceKind {
    match kind.to_ascii_lowercase().as_str() {
        "computer" => crate::DeviceKind::Computer,
        "smartphone" => crate::DeviceKind::Phone,
        "tablet" => crate::DeviceKind::Tablet,
        "tv" | "castvideo" | "stb" => crate::DeviceKind::Tv,
        "automobile" => crate::DeviceKind::Car,
        "gameconsole" => crate::DeviceKind::Console,
        _ => crate::DeviceKind::Speaker,
    }
}

/// The Mac's words for each failure (ConnectModel.swift).
fn connect_message(error: &ConnectError) -> String {
    match error {
        ConnectError::AuthorizationExpired => "Spotify authorization expired. Reconnect Queue and Devices.".into(),
        ConnectError::Refused => "Spotify refused access. Reconnect Queue and Devices, or check your developer app's permissions.".into(),
        ConnectError::Api(error) => error.to_string(),
        ConnectError::SignIn(error) => error.to_string(),
    }
}

fn color(rgb: Rgb) -> slint::Color {
    let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    slint::Color::from_rgb_u8(byte(rgb.r), byte(rgb.g), byte(rgb.b))
}

/// VisualizerView.tints: the bars' colour and their pale end, mixed in a
/// perceptual space so a blue stays blue on its way to white.
fn visualizer_tints(highlight: Rgb) -> (Rgb, Rgb) {
    let (_, saturation, _) = CoverColorExtractor::hsv(highlight);
    let neutral = saturation < 0.08;
    let mix = |to: Rgb, by: f64| {
        let (a, b) = (OkLab::from_rgb(highlight), OkLab::from_rgb(to));
        OkLab { l: a.l + (b.l - a.l) * by, a: a.a + (b.a - a.a) * by, b: a.b + (b.b - a.b) * by }.in_gamut().rgb()
    };
    let base = if neutral { mix(Rgb::new(0.0, 0.0, 0.0), 0.22) } else { highlight };
    (base, mix(Rgb::new(1.0, 1.0, 1.0), if neutral { 0.75 } else { 0.55 }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_starts_from_the_macs_defaults_and_reads_what_it_saved() {
        let prefs: FramePrefs = serde_json::from_str("{}").unwrap();
        assert_eq!(prefs, FramePrefs::default());
        assert_eq!((prefs.fixed_accent.as_str(), prefs.interface_size, prefs.glass), ("blue", 1, GLASS));
        let saved: FramePrefs = serde_json::from_str(r#"{"fixed_accent":"amber","interface_size":2}"#).unwrap();
        assert_eq!((saved.fixed_accent.as_str(), saved.interface_size, saved.check_updates), ("amber", 2, true));
    }

    #[test]
    fn a_grey_highlight_darkens_for_the_bars_and_a_blue_stays_blue() {
        let (base, pale) = visualizer_tints(Rgb::new(0.6, 0.6, 0.6));
        assert!(base.r < 0.6 && pale.r > 0.85, "{base:?} {pale:?}");
        let blue = Rgb::new(0.32, 0.65, 1.0);
        let (base, pale) = visualizer_tints(blue);
        assert_eq!(base, blue);
        assert!(pale.b >= pale.r && pale.b >= pale.g, "{pale:?}");
    }

    #[test]
    fn devices_are_drawn_by_their_kind() {
        assert_eq!(device_kind("Smartphone"), crate::DeviceKind::Phone);
        assert_eq!(device_kind("GameConsole"), crate::DeviceKind::Console);
        assert_eq!(device_kind("AVR"), crate::DeviceKind::Speaker);
    }
}
