//! The study: Tint's shared Rune interface over a made-up session.

mod board;
mod catalog;
mod fixture;
#[cfg(target_os = "macos")]
mod walked;
#[cfg(test)]
mod tests;

use rune::Pixels;
use tint_ui::app::{self, Tint};
use tint_ui::backdrop::Backdrop;
use tint_ui::faces::Face;
use tint_ui::fx::Metal;
use tint_ui::model::{Account, ArtistRef, Collection, CollectionKind, ConnectSection, Consent, Home, Library, Loadable, Lyrics, Shaping, Stage};
use tint_ui::navigation::{Route, Service, Surface};
use tint_ui::preferences::Section;
use tint_ui::player::notice::NO_DEVICE;
use tint_ui::player::{Disconnect, Notice};
use tint_ui::search::History;
use tint_ui::settings::{CoverShape, Effect, Language, Playhead, Preset, Shape, Size, Style, Tone};
use tint_ui::stats::Period;
use tint_ui::transport::{Command, Playback, Repeat};
use tint_ui::updates::{Activity, Offer, Updates};
use tint_ui::welcome::{self, Ask};
use tint_ui::youtube::{self, Place, YouTube};

const SITE: Option<&str> = Some("music.youtube.com");
const GOOGLE: Option<&str> = Some("accounts.google.com");

const SCENES: &[app::Scene] = &[
    ("home", |_| {}),
    ("large", |app| app.settings.size = Size::Large),
    ("huge", |app| app.settings.size = Size::Huge),
    ("folded", |app| app.settings.sidebar_folded = true),
    ("folded-playing", |app| {
        play(app);
        app.library.pinned = vec!["spotify:playlist:3".into()];
        app.settings.sidebar_folded = true;
    }),
    ("playlist", |app| app.nav.select(Route::Playlist("0".into()))),
    ("cover-edit", |app| {
        app.nav.select(Route::Playlist("3".into()));
        let mut edit = fixture::cover("spotify:playlist:3".into());
        edit.crop.zoom = 1.4;
        app.library.cover_edit = Some(edit);
    }),
    ("stats", |app| app.nav.select(Route::Stats)),
    ("stats-today", |app| counted(app, Period::Today)),
    ("stats-month", |app| counted(app, Period::Month)),
    ("stats-all", |app| counted(app, Period::All)),
    // The window round YouTube Music's site in Tint's look. The site itself is a view of the system's, and in no picture.
    ("youtube", |app| {
        app.settings.youtube_original = false;
        let slot = Some(rune::NativeView::new());
        app.youtube = YouTube { stage: youtube::Stage::Ready, slot, host: Some("music.youtube.com".into()), place: Some(Place::Home), ..YouTube::default() };
        app.nav.show_service(Service::YouTubeMusic);
    }),
    // The site plays an advertisement: in the bar, on Now Playing and Lyrics and with the controls away, and what a
    // press on Next comes to then.
    ("advert", |app| advert(app, Surface::Library)),
    ("advert-stage", |app| advert(app, Surface::NowPlaying)),
    ("advert-lyrics", |app| advert(app, Surface::Lyrics)),
    ("advert-tv", |app| {
        advert(app, Surface::NowPlaying);
        app.pose_tv();
    }),
    ("advert-said", |app| skipped(app, Surface::Library)),
    ("advert-stage-said", |app| skipped(app, Surface::NowPlaying)),
    // The way in to it, at every moment in which something is wanted of the listener or they have to wait.
    ("youtube-card", |app| at_the_site(app, youtube::Stage::Unopened, None, |_| {})),
    ("youtube-opening", |app| at_the_site(app, youtube::Stage::Loading, None, |site| site.signing_in = true)),
    ("youtube-signin", |app| at_the_site(app, youtube::Stage::Ready, GOOGLE, |site| site.signing_in = true)),
    ("youtube-passkey", |app| at_the_site(app, youtube::Stage::Ready, GOOGLE, |site| (site.signing_in, site.passkey) = (true, true))),
    ("youtube-cookies", |app| at_the_site(app, youtube::Stage::Ready, Some("consent.youtube.com"), |_| {})),
    ("youtube-redraw", |app| at_the_site(app, youtube::Stage::Ready, SITE, |site| (site.came_in, site.signed_in) = (true, Some(true)))),
    // Nobody is signed in.
    ("youtube-visitor", |app| at_the_site(app, youtube::Stage::Ready, SITE, |site| site.signed_in = Some(false))),
    // Asked and answered: the site as it draws itself, and a sign-in that no question follows.
    ("youtube-own-look", |app| {
        at_the_site(app, youtube::Stage::Ready, SITE, |site| (site.signed_in, site.can_go_back) = (Some(true), true));
        app.settings.youtube_look_asked = true;
    }),
    ("youtube-signin-later", |app| {
        at_the_site(app, youtube::Stage::Ready, GOOGLE, |site| site.signing_in = true);
        app.settings.youtube_look_asked = true;
    }),
    // Signed out again, no connection, and a computer without a web view.
    ("youtube-signed-out", |app| {
        at_the_site(app, youtube::Stage::Clearing, None, |_| {});
        app.settings.youtube_look_asked = true;
    }),
    ("youtube-signin-offline", |app| at_the_site(app, youtube::Stage::Failed, None, |site| site.signing_in = true)),
    ("youtube-signin-failed", |app| at_the_site(app, youtube::Stage::Failed, GOOGLE, |site| site.signing_in = true)),
    ("youtube-offline", |app| at_the_site(app, youtube::Stage::Failed, None, |_| {})),
    ("youtube-no-web-view", |app| at_the_site(app, youtube::Stage::NoWebView, None, |_| {})),
    ("now-playing", |app| app.nav.show(Surface::NowPlaying)),
    ("lyrics", |app| app.nav.show(Surface::Lyrics)),
    // The visualizer in each of its shapes, round the cover and as a strip under it.
    ("rays", |app| drawn(app, Style::Circular, Shape::Rays)),
    ("bars", |app| drawn(app, Style::Circular, Shape::Bars)),
    ("wave", |app| drawn(app, Style::Circular, Shape::Wave)),
    ("strip-rays", |app| drawn(app, Style::Normal, Shape::Rays)),
    ("strip-bars", |app| drawn(app, Style::Normal, Shape::Bars)),
    ("strip-wave", |app| drawn(app, Style::Normal, Shape::Wave)),
    // The cover as a card, what a click on it opens, and the player on its own.
    ("card", |app| {
        app.settings.cover = CoverShape::Card;
        drawn(app, Style::Circular, Shape::Bars);
    }),
    // The card with the page to itself, over liquid metal, the visualizer along its foot.
    ("card-alone", |app| {
        app.settings.cover = CoverShape::Card;
        app.settings.split_lyrics = false;
        app.settings.visualizer.shape = Shape::Bars;
        behind(app, Backdrop::Mercury);
    }),
    // TV mode: with the words beside the cover, and a card alone over its strip.
    ("tv", |app| {
        behind(app, Backdrop::Chladni);
        app.pose_tv();
    }),
    ("tv-card", |app| {
        (app.settings.cover, app.settings.split_lyrics) = (CoverShape::Card, false);
        behind(app, Backdrop::Mercury);
        app.pose_tv();
    }),
    ("cover-options", |app| {
        drawn(app, Style::Circular, Shape::Rays);
        app.toolbar.cover = true;
    }),
    ("alone", |app| {
        app.settings.split_lyrics = false;
        drawn(app, Style::Circular, Shape::Wave);
    }),
    // Lyrics that aren't there yet, that have no timing, that nobody has, and that couldn't be had.
    ("lyrics-loading", |app| without_timing(app, Lyrics::Loading)),
    ("lyrics-plain", |app| {
        let lines = |lyrics: &Lyrics| match lyrics {
            Lyrics::Synced(lines) => lines.iter().map(|line| line.text.clone()).collect(),
            _ => Vec::new(),
        };
        let lines = lines(&app.player.lyrics);
        without_timing(app, Lyrics::Plain(lines));
    }),
    ("lyrics-missing", |app| without_timing(app, Lyrics::Missing)),
    ("lyrics-failed", |app| without_timing(app, Lyrics::Failed("The lyrics service is busy. Try again later.".into()))),
    ("notice-lost", |app| troubled(app, Disconnect::Lost)),
    ("notice-pairing", |app| troubled(app, Disconnect::Pairing { device: "Tint on Mac".into() })),
    // The playback controls in every state they have: over Home in the bar, and on Now Playing.
    ("controls-loading", |app| app.player.transport.playback = Playback::Loading),
    ("controls-off", |app| app.player.transport.playback = Playback::Unavailable),
    ("controls-modes", |app| {
        app.player.transport.shuffle = Some(true);
        app.player.transport.repeat = Repeat::Track;
        play(app);
    }),
    ("stage-loading", |app| {
        app.nav.show(Surface::NowPlaying);
        app.player.transport.playback = Playback::Loading;
    }),
    ("stage-modes", |app| {
        app.nav.show(Surface::NowPlaying);
        app.player.transport.shuffle = Some(true);
        app.player.transport.repeat = Repeat::Context;
    }),
    ("stage-gunmetal", |app| trimmed(app, Metal::Gunmetal)),
    // The song's own line: heard for the first time and as far as it has come, one that has just begun and that
    // nobody has heard anything of, by a cover without a colour, and one with a part that was skipped.
    ("stage-first", |app| {
        fixture::relief::known(app, 64.0 / 252.0);
        app.nav.show(Surface::NowPlaying);
        play(app);
    }),
    ("stage-new", |app| {
        colourless(app);
        fixture::relief::known(app, 0.0);
        app.player.clock.position_ms = 0.0;
        app.nav.show(Surface::NowPlaying);
    }),
    ("stage-grey", |app| {
        colourless(app);
        app.nav.show(Surface::NowPlaying);
        play(app);
    }),
    ("stage-skipped", |app| {
        fixture::relief::skipped(app, 0.3, 0.55);
        app.nav.show(Surface::NowPlaying);
        play(app);
    }),
    // The same heard for the first time from its beginning, a second and twenty seconds in, and after a jump.
    ("stage-begins", |app| hears(app, &[[0.0, 1.0]])),
    ("stage-twenty", |app| hears(app, &[[0.0, 20.0]])),
    ("stage-jumped", |app| hears(app, &[[0.0, 20.0], [130.0, 138.0]])),
    // Names that are too long for their place, a song of more than an hour, and a device that has fallen asleep.
    ("stage-long", |app| {
        app.nav.show(Surface::NowPlaying);
        app.player.volume_available = false;
        let track = app.player.track.as_mut().expect("a song");
        track.name = "A Song About the Whole of a Very Long Winter and What Came After It".into();
        track.artists = ["Mira Vale and the Others", "The Orchestra of a Small Town", "Iris Bloom"]
            .map(|name| ArtistRef { uri: None, name: name.into() })
            .into();
        track.duration_ms = 4_321_000.0;
    }),
    // The same pages with a song going: the materials flow only then.
    ("home-playing", play),
    ("home-fluid", |app| home(app, Backdrop::Fluid)),
    ("home-beams", |app| home(app, Backdrop::Beams)),
    ("home-car", |app| home(app, Backdrop::Car)),
    ("home-train", |app| home(app, Backdrop::Train)),
    ("home-train-night", |app| {
        app.settings.background.night = true;
        home(app, Backdrop::Train);
    }),
    ("home-chladni", |app| home(app, Backdrop::Chladni)),
    ("home-prism", |app| home(app, Backdrop::Prism)),
    ("playlist-playing", |app| {
        app.nav.select(Route::Playlist("0".into()));
        play(app);
    }),
    // Shuffled from its page, which says so and ends it.
    ("playlist-shuffled", |app| {
        app.nav.select(Route::Playlist("0".into()));
        app.player.context = Some("spotify:playlist:0".into());
        app.player.transport.shuffle = Some(true);
        play(app);
    }),
    ("lyrics-playing", |app| {
        app.nav.show(Surface::Lyrics);
        play(app);
    }),
    ("lyrics-prism", |app| read(app, Backdrop::Prism)),
    ("lyrics-fluid", |app| read(app, Backdrop::Fluid)),
    ("lyrics-beams", |app| read(app, Backdrop::Beams)),
    ("lyrics-car", |app| read(app, Backdrop::Car)),
    ("lyrics-train", |app| read(app, Backdrop::Train)),
    ("lyrics-train-night", |app| {
        app.settings.background.night = true;
        read(app, Backdrop::Train);
    }),
    ("lyrics-chladni", |app| read(app, Backdrop::Chladni)),
    ("lyrics-gradient", |app| read(app, Backdrop::Gradient)),
    ("album", |app| app.nav.select(Route::Album("0".into()))),
    ("songs", |app| app.nav.select(Route::Songs)),
    ("albums", |app| app.nav.select(Route::Albums)),
    // Everybody the listener follows, while they load, when they couldn't be had, and with nobody yet.
    ("artists", |app| app.nav.select(Route::Artists)),
    ("artists-loading", |app| {
        app.library.artists = Loadable::Loading;
        app.nav.select(Route::Artists);
    }),
    ("artists-failed", |app| {
        app.library.artists = Loadable::Failed("Couldn't reach Spotify. Check the connection and try again.".into());
        app.nav.select(Route::Artists);
    }),
    ("artists-empty", |app| {
        app.library.artists = Loadable::Ready(Vec::new());
        app.nav.select(Route::Artists);
    }),
    // One the listener follows and one they don't, and what stands there where the sign-in is from before Tint could
    // change that: with the press that asks Spotify, and while the browser has it.
    ("artist", |app| app.nav.select(Route::Artist("0".into()))),
    ("artist-unfollowed", |app| app.nav.select(Route::Artist(fixture::STRANGER.to_string()))),
    ("artist-consent", |app| consent(app, false)),
    ("artist-consent-browser", |app| consent(app, true)),
    // Others like an artist, while they are looked for, and when they couldn't be had.
    ("alike", |app| app.nav.select(Route::Alike("0".into()))),
    ("alike-loading", |app| {
        app.library.collections.insert("spotify:artist:0".into(), Loadable::Ready(fixture::artist(0)));
        app.nav.select(Route::Alike("0".into()));
    }),
    ("alike-failed", |app| {
        app.library.collections.insert("spotify:artist:0".into(), Loadable::Ready(fixture::artist(0)));
        app.library.alike.insert("spotify:artist:0".into(), Loadable::Failed("Similar artists couldn't be loaded. Try again later.".into()));
        app.nav.select(Route::Alike("0".into()));
    }),
    // Everything an artist put out: with its songs, as covers alone, while the first of it loads, and when the next
    // of it couldn't be had.
    ("releases", |app| app.nav.select(Route::Releases("0".into()))),
    ("releases-covers", |app| {
        app.settings.releases_as_covers = true;
        app.nav.select(Route::Releases("0".into()));
    }),
    ("releases-loading", |app| {
        app.library.collections.insert("spotify:artist:0".into(), Loadable::Loading);
        app.nav.select(Route::Releases("0".into()));
    }),
    ("releases-failed", |app| {
        let words = "Couldn't reach Spotify. Check the connection and try again.";
        let mut artist = fixture::artist(0);
        for kind in &mut artist.releases.kinds {
            kind.items.truncate(1);
            kind.note = Some(words.into());
        }
        app.library.collections.insert(artist.uri.clone(), Loadable::Ready(artist));
        app.nav.select(Route::Releases("0".into()));
    }),
    // A playlist with no picture of its own.
    ("playlist-bare", |app| app.nav.select(Route::Playlist("9".into()))),
    // One the listener made, which can be changed, with two playlists pinned.
    ("playlist-own", |app| {
        app.library.pinned = vec!["spotify:playlist:3".into(), "spotify:playlist:6".into()];
        app.nav.select(Route::Playlist("3".into()));
    }),
    ("playlist-rename", |app| {
        app.nav.select(Route::Playlist("3".into()));
        app.pose_rename("spotify:playlist:3", "On Repeat");
    }),
    // A long one of which a part has loaded.
    ("playlist-long", |app| waiting(app, Loadable::Ready(Collection { total: Some(1204), more: true, loading: true, ..fixture::playlist(1) }))),
    ("said", |app| {
        app.nav.select(Route::Playlist("1".into()));
        app.say(tint_ui::words::fill("Added to %@", &["On Repeat"]), false);
    }),
    ("said-trouble", |app| {
        app.nav.select(Route::Playlist("1".into()));
        app.say("Spotify didn't allow this change to the playlist.", true);
    }),
    // The library on its way, a page on its way under what its tile knew, and ones that never came.
    ("library-loading", |app| {
        app.library.home = Loadable::Loading;
        app.library.playlists = Loadable::Loading;
    }),
    ("library-failed", |app| {
        app.library.home = Loadable::Failed("Couldn't reach Spotify. Check the connection and try again.".into());
        app.library.playlists = Loadable::Failed("Couldn't reach Spotify. Check the connection and try again.".into());
    }),
    // Spotify refuses for hours: Home has what this computer remembers playing.
    ("home-refused", |app| refused(app)),
    ("home-asking", |app| {
        refused(app);
        app.library.playlists = Loadable::Loading;
    }),
    // The account's name came and its playlists didn't.
    ("playlists-failed", |app| app.library.playlists = Loadable::Failed("Spotify returned HTTP 500. Try again.".into())),
    // Search before anything is typed, with what was searched for before and without, while the first answer
    // is on its way, with one, with the last one still up while the next is on its way, with nothing found,
    // and when it couldn't be asked.
    ("search-idle", |app| app.nav.show_search()),
    ("search-recent", |app| {
        app.search.history = History::of(fixture::search::past());
        app.nav.show_search();
    }),
    ("search-loading", |app| sought(app, "in", Loadable::Loading)),
    ("search", |app| sought(app, "in", Loadable::Ready(fixture::search::find("in", 5)))),
    ("search-more", |app| {
        let mut results = fixture::search::find("in", 5);
        results.loading_more = true;
        sought(app, "in", Loadable::Ready(results));
    }),
    ("search-again", |app| {
        sought(app, "in o", Loadable::Ready(fixture::search::find("in", 5)));
        app.search.begin();
    }),
    ("search-nothing", |app| sought(app, "xylophone", Loadable::Ready(fixture::search::find("xylophone", 5)))),
    ("search-failed", |app| sought(app, "in", Loadable::Failed("Couldn't reach Spotify. Check the connection and try again.".into()))),
    ("albums-loading", |app| {
        app.library.albums = Loadable::Loading;
        app.nav.select(Route::Albums);
    }),
    ("albums-failed", |app| {
        app.library.albums = Loadable::Failed("Your albums couldn't be loaded.".into());
        app.nav.select(Route::Albums);
    }),
    ("albums-empty", |app| {
        app.library.albums = Loadable::Ready(Vec::new());
        app.nav.select(Route::Albums);
    }),
    ("playlist-loading", |app| waiting(app, Loadable::Loading)),
    ("playlist-failed", |app| waiting(app, Loadable::Failed("Couldn't reach Spotify. Check the connection and try again.".into()))),
    ("playlist-closed", |app| {
        let words = "Spotify doesn't share this playlist with developer apps, but you can play it.";
        waiting(app, Loadable::Ready(Collection { entries: Vec::new(), note: Some(words.into()), ..fixture::playlist(1) }));
    }),
    ("playlist-partial", |app| {
        let words = "The rest couldn't be loaded. Couldn't reach Spotify. Check the connection and try again.";
        waiting(app, Loadable::Ready(Collection { note: Some(words.into()), ..fixture::playlist(1) }));
    }),
    ("playlist-empty", |app| waiting(app, Loadable::Ready(Collection { entries: Vec::new(), ..fixture::playlist(1) }))),
    // One Spotify won't even name, and an artist whose songs didn't come.
    ("playlist-nameless", |app| {
        let words = "Spotify doesn't share this playlist with developer apps, but you can play it.";
        let nameless = Collection::new("spotify:playlist:unlisted", CollectionKind::Playlist, "");
        app.library.collections.insert(nameless.uri.clone(), Loadable::Ready(Collection { note: Some(words.into()), ..nameless }));
        app.nav.select(Route::Playlist("unlisted".into()));
    }),
    ("artist-partial", |app| {
        let words = "The rest couldn't be loaded. Spotify returned HTTP 500. Try again.";
        app.library.collections.insert("spotify:artist:0".into(), Loadable::Ready(Collection { entries: Vec::new(), note: Some(words.into()), ..fixture::artist(0) }));
        app.nav.select(Route::Artist("0".into()));
    }),
    // A page nothing is known of, opened by its address.
    ("page-failed", |app| {
        app.library.collections.insert("spotify:album:unheard".into(), Loadable::Failed("Couldn't reach Spotify. Check the connection and try again.".into()));
        app.nav.select(Route::Album("unheard".into()));
    }),
    // What the toolbar opens.
    ("appearance", |app| {
        app.settings.accent_from_cover = true;
        app.toolbar.appearance = true;
    }),
    ("visuals", |app| app.toolbar.visuals = true),
    // The one kind that has a choice of its own there.
    ("visuals-train", |app| {
        home(app, Backdrop::Train);
        app.toolbar.visuals = true;
    }),
    // Something plays, and the Mac doesn't let Tint hear it.
    ("visuals-unheard", |app| {
        app.engine.unheard = true;
        app.toolbar.visuals = true;
    }),
    // The look that picks itself: by the genre of the song's artist, and one the listener chose for the song.
    ("auto-preset", |app| {
        picked(app);
        app.toolbar.visuals = true;
    }),
    ("auto-preset-chosen", |app| {
        chosen(app);
        app.toolbar.visuals = true;
    }),
    ("queue", |app| app.toolbar.open = Some(ConnectSection::Queue)),
    ("devices", |app| app.toolbar.open = Some(ConnectSection::Devices)),
    // Beside the player, where they lie on the words.
    ("queue-beside", |app| {
        app.nav.show(Surface::NowPlaying);
        asked(app, ConnectSection::Queue);
    }),
    ("queue-alone", |app| {
        app.settings.split_lyrics = false;
        app.nav.show(Surface::NowPlaying);
        asked(app, ConnectSection::Queue);
    }),
    ("devices-beside", |app| {
        app.nav.show(Surface::NowPlaying);
        asked(app, ConnectSection::Devices);
    }),
    // With what there is to show, asked for the first time, asked for again over what it
    // shows, and while the music moves to a phone.
    ("queue-shown", |app| asked(app, ConnectSection::Queue)),
    ("queue-loading", |app| {
        asked(app, ConnectSection::Queue);
        (app.connect.queue, app.connect.current, app.connect.loading) = (Vec::new(), None, true);
    }),
    ("queue-waits", |app| {
        asked(app, ConnectSection::Queue);
        app.connect.loading = true;
    }),
    ("devices-shown", |app| asked(app, ConnectSection::Devices)),
    ("devices-moving", |app| {
        asked(app, ConnectSection::Devices);
        (app.connect.loading, app.connect.transferring) = (true, Some("phone".into()));
    }),
    // None is active: the song that was pressed waits for one to be chosen, and one was.
    ("devices-choose", |app| {
        asked(app, ConnectSection::Devices);
        app.connect.devices.iter_mut().for_each(|device| device.active = false);
        (app.connect.choosing, app.connect.remote) = (true, true);
    }),
    ("devices-chosen", |app| {
        asked(app, ConnectSection::Devices);
        app.connect.devices.iter_mut().for_each(|device| device.active = false);
        (app.connect.chosen, app.connect.remote) = (Some("phone".into()), true);
    }),
    ("devices-refused", |app| {
        asked(app, ConnectSection::Devices);
        app.connect.error = Some("Couldn't switch to that device. Check that it is on and try again.".into());
    }),
    ("devices-pairing", |app| {
        app.settings.plays_here = true;
        app.engine.stage = Stage::Pairing("Tint on Made-up Mac".into());
        app.toolbar.open = Some(ConnectSection::Devices);
    }),
    ("devices-no-player", |app| {
        lacks_player(app);
        app.toolbar.open = Some(ConnectSection::Devices);
    }),
    // Settings, a section at a time.
    ("settings", |app| settings(app, Section::Visualizer)),
    ("settings-unheard", |app| {
        (app.engine.unheard, app.settings.playhead) = (true, Playhead::Ridge);
        settings(app, Section::Visualizer);
    }),
    ("settings-background", |app| settings(app, Section::Background)),
    ("settings-auto-preset", |app| {
        chosen(app);
        settings(app, Section::Background);
    }),
    // What Chladni's plate has of its own among the knobs.
    ("settings-plate", |app| {
        app.settings.background.now.kind = Backdrop::Chladni;
        settings(app, Section::Background);
    }),
    ("settings-behind", |app| settings(app, Section::Behind)),
    ("settings-playback", |app| {
        app.engine.found = Some("1.4.2".into());
        settings(app, Section::Playback);
    }),
    ("settings-playback-fetching", |app| {
        (app.settings.plays_here, app.engine.has_key) = (true, true);
        (app.engine.stage, app.engine.fetching) = (Stage::Starting, true);
        settings(app, Section::Playback);
    }),
    ("settings-playback-no-player", |app| {
        lacks_player(app);
        settings(app, Section::Playback);
    }),
    ("settings-equalizer", |app| equalizer(app, false, Effect::None)),
    ("settings-equalizer-pro", |app| {
        equalizer(app, true, Effect::Underwater);
        app.settings.equalizer.tone.trim(-3.5);
    }),
    ("settings-equalizer-response", |app| {
        equalizer(app, true, Effect::None);
        app.pose_equalizer(true, None);
    }),
    ("settings-equalizer-naming", |app| {
        equalizer(app, false, Effect::Echo);
        app.pose_equalizer(false, Some("Late at night"));
    }),
    ("settings-equalizer-off", |app| settings(app, Section::Equalizer)),
    ("settings-appearance", |app| settings(app, Section::Appearance)),
    ("settings-fixed-accent", |app| {
        app.settings.accent_from_cover = false;
        settings(app, Section::Appearance);
    }),
    ("settings-account", |app| settings(app, Section::Account)),
    ("settings-copied", |app| {
        app.preferences.copied_until = Some(app.now + 3.0);
        settings(app, Section::Account);
    }),
    ("settings-about", |app| settings(app, Section::About)),
    ("gunmetal", |app| app.settings.metal = Metal::Gunmetal),
    // Each background behind a playing song.
    ("mercury", |app| behind(app, Backdrop::Mercury)),
    ("fluid", |app| behind(app, Backdrop::Fluid)),
    ("beams", |app| behind(app, Backdrop::Beams)),
    ("car", |app| behind(app, Backdrop::Car)),
    ("train", |app| behind(app, Backdrop::Train)),
    ("train-night", |app| {
        app.settings.background.night = true;
        behind(app, Backdrop::Train);
    }),
    ("chladni", |app| behind(app, Backdrop::Chladni)),
    ("chladni-physical", |app| {
        app.settings.background.physical = true;
        behind(app, Backdrop::Chladni);
    }),
    ("prism", |app| behind(app, Backdrop::Prism)),
    ("gradient", |app| behind(app, Backdrop::Gradient)),
    // Under a cover as pale as they come, which is where white words are hardest to read.
    ("pale", |app| pale(app, Backdrop::Gradient)),
    ("pale-mercury", |app| pale(app, Backdrop::Mercury)),
    ("pale-prism", |app| pale(app, Backdrop::Prism)),
    // The brightest lamps there are, behind the toolbar's words.
    ("pale-beams", |app| {
        app.settings.background.choose(Preset::Intense);
        pale(app, Backdrop::Beams);
    }),
    ("pale-home", |app| {
        pale(app, Backdrop::Gradient);
        app.nav.show(Surface::Library);
    }),
    ("pale-lyrics", |app| {
        pale(app, Backdrop::Gradient);
        app.nav.show(Surface::Lyrics);
    }),
    // With nothing analysing the song, as while it plays on another device: the backgrounds keep a time of their own.
    ("unheard", |app| unheard(app, Backdrop::Mercury)),
    ("fluid-unheard", |app| unheard(app, Backdrop::Fluid)),
    ("beams-unheard", |app| unheard(app, Backdrop::Beams)),
    ("car-unheard", |app| unheard(app, Backdrop::Car)),
    ("train-unheard", |app| unheard(app, Backdrop::Train)),
    ("prism-unheard", |app| unheard(app, Backdrop::Prism)),
    ("chladni-unheard", |app| unheard(app, Backdrop::Chladni)),
    ("chladni-physical-unheard", |app| {
        app.settings.background.physical = true;
        unheard(app, Backdrop::Chladni);
    }),
    // Opened with nothing playing yet: what the background stands still in until something does.
    ("fluid-resting", |app| resting(app, Backdrop::Fluid)),
    ("beams-resting", |app| resting(app, Backdrop::Beams)),
    ("car-resting", |app| resting(app, Backdrop::Car)),
    ("train-resting", |app| resting(app, Backdrop::Train)),
    ("chladni-resting", |app| resting(app, Backdrop::Chladni)),
    ("prism-resting", |app| resting(app, Backdrop::Prism)),
    // And with Reduce Motion on: one still picture behind a playing song.
    ("still", |app| {
        app.settings.reduce_motion = true;
        behind(app, Backdrop::Mercury);
    }),
    // The first run: where the music is, in a copy with a developer app and in one without.
    ("welcome", |app| first_run(app, Account::SignedOut(None))),
    ("welcome-no-app", |app| without_an_app(app, None)),
    // The two parts of making an app, the second for who has one already and for who has just been sent to make it.
    ("welcome-make", |app| without_an_app(app, Some(Ask::Make))),
    ("welcome-client", |app| without_an_app(app, Some(Ask::Client))),
    ("welcome-client-copied", |app| {
        without_an_app(app, Some(Ask::Client));
        app.welcome.copied = true;
    }),
    // The browser has the listener, sent them back with nothing, or with an account that Spotify doesn't let in.
    ("welcome-signing-in", |app| first_run(app, Account::Authorizing)),
    ("welcome-signing-in-own", |app| {
        without_an_app(app, Some(Ask::Client));
        app.library.account = Some(Account::Authorizing);
    }),
    ("welcome-refused", |app| first_run(app, Account::SignedOut(Some("Spotify sign-in timed out. Try again.".into())))),
    ("welcome-not-listed", |app| first_run(app, Account::SignedOut(Some(welcome::NOT_LISTED.into())))),
    // Playing on this computer, offered on Home and where there is nothing to play on, and for who plays here
    // already and lacks the player.
    ("welcome-offer", |app| app.settings.offers_here = true),
    ("welcome-offer-no-player", lacks_player),
    ("welcome-no-device", |app| app.player.notice = Some(Notice::Message(NO_DEVICE.into()))),
    // Its two parts, and what can come between them.
    ("welcome-key", |app| here(app, Stage::Off)),
    ("welcome-key-fetched", |app| {
        here(app, Stage::Off);
        app.welcome.fetched = true;
    }),
    ("welcome-device-fetching", |app| {
        here(app, Stage::Starting);
        app.engine.fetching = true;
    }),
    ("welcome-device-starting", |app| here(app, Stage::Starting)),
    ("welcome-device-no-player", |app| here(app, Stage::NoEngine(NO_PLAYER.into()))),
    ("welcome-device", |app| here(app, Stage::Pairing("Tint on Made-up Mac".into()))),
    ("welcome-device-trouble", |app| here(app, Stage::Failed("Spotify Soloist didn't open its local WebSocket server.".into()))),
    // A newer Tint: its line in the sidebar, and what Settings says of it, on its way too.
    ("update", |app| fixture::release(&mut app.updates)),
    ("update-offer", |app| released(app, |_| {})),
    ("update-none", |app| released(app, |updates| updates.offer = None)),
    // Asked for and nothing here yet, more than half of it here, and here from a server that won't say of how much.
    ("update-asked", |app| released(app, |updates| updates.activity = Activity::Downloading)),
    ("update-loading", |app| loading(app, Some(6_059_807))),
    ("update-loading-unsaid", |app| loading(app, None)),
    ("update-installing", |app| released(app, |updates| updates.activity = Activity::Installing)),
    ("update-trouble", |app| {
        // The longest thing there is to say.
        released(app, |updates| {
            let refused = "macOS stopped Tint from replacing itself. Allow Tint in System Settings → Privacy & Security → App Management, then try again.";
            updates.problem = Some(refused.into());
        });
    }),
    // On Windows, and wherever else a copy can't replace itself.
    ("update-by-hand", |app| {
        released(app, |updates| {
            updates.installs = false;
            updates.offer = Some(Offer { version: "0.5.0".into(), installs: false });
        });
    }),
];

/// YouTube Music chosen and its site so far on its way in, with a page of this host in it, and nothing playing
/// yet. The page itself is a view of the system's: in every picture its place is empty.
fn at_the_site(app: &mut Tint, stage: youtube::Stage, host: Option<&str>, change: fn(&mut YouTube)) {
    app.youtube = YouTube { stage, slot: Some(rune::NativeView::new()), host: host.map(str::to_owned), ..YouTube::default() };
    change(&mut app.youtube);
    app.player.clear();
    app.nav.show_service(Service::YouTubeMusic);
}

/// Nobody signed in, nothing of a library, nothing on, and no player on the computer.
/// Connecting brings the made-up library back.
fn first_run(app: &mut Tint, account: Account) {
    let library = std::mem::replace(&mut app.library, Library { account: Some(account), ..Library::default() });
    let connect = std::mem::take(&mut app.connect);
    app.player.clear();
    if let Some(fixture) = app.backend::<fixture::Fixture>() {
        (fixture.bare, fixture.away) = (true, Some((library, connect)));
    }
}

/// Settings, where it speaks of releases.
fn released(app: &mut Tint, change: fn(&mut Updates)) {
    fixture::release(&mut app.updates);
    change(&mut app.updates);
    settings(app, Section::About);
}

/// The same with a made-up download on its way.
fn loading(app: &mut Tint, of: Option<u64>) {
    released(app, |updates| updates.activity = Activity::Downloading);
    app.updates.progress.set(3_900_000, of);
}

/// A first run in a copy of Tint that has no developer app in it, as every release is.
fn without_an_app(app: &mut Tint, ask: Option<Ask>) {
    first_run(app, Account::SignedOut(None));
    (app.developer.id, app.developer.built_in) = (None, false);
    app.welcome.own_app = ask;
}

/// Playing on this computer being set up, with the player as far as `stage`. Before it is asked to play it
/// has no key.
fn here(app: &mut Tint, stage: Stage) {
    let asked = stage != Stage::Off;
    (app.engine.has_key, app.settings.plays_here) = (asked, asked);
    app.engine.stage = stage;
    app.player.clear();
    welcome::open(app);
}

/// The longest there is to say of a player that isn't here.
const NO_PLAYER: &str = "Spotify's player couldn't be saved. A virus scanner may be reading it: try again in a minute.";

/// Songs play on this computer, or would.
fn lacks_player(app: &mut Tint) {
    (app.settings.plays_here, app.engine.has_key) = (true, true);
    app.engine.stage = Stage::NoEngine(NO_PLAYER.into());
}

fn counted(app: &mut Tint, period: Period) {
    app.settings.stats_period = period;
    app.nav.select(Route::Stats);
}

fn settings(app: &mut Tint, section: Section) {
    app.preferences.open = Some(section);
}

/// The equalizer in use while a song plays, with its bands pulled by hand. Over Now Playing: a
/// picture of another page is of one that no wake has drawn again, and there the music stands still.
fn equalizer(app: &mut Tint, pro: bool, effect: Effect) {
    let (six, twelve) = ([1.0, 4.5, 4.5, 2.0, 0.5, 0.0], [2.0, 3.5, 4.5, 4.0, 2.5, 0.5, -1.0, -2.0, -0.5, 2.0, 3.0, 1.5]);
    let mut tone = Tone { pro, ..Tone::default() };
    for (at, band) in tone.bands().iter().enumerate() {
        tone.set(*band, if pro { twelve[at] } else { six[at] });
    }
    let equalizer = &mut app.settings.equalizer;
    (equalizer.on, equalizer.tone, equalizer.effect) = (true, tone, effect);
    app.engine.shaping = Shaping::On;
    app.nav.show(Surface::NowPlaying);
    play(app);
    settings(app, Section::Equalizer);
}

/// The page for `text`, with what came of it.
fn sought(app: &mut Tint, text: &str, results: Loadable<tint_ui::search::Results>) {
    app.search.field = rune::TextEdit::new(text);
    app.search.settle(results);
    app.nav.show_search();
}

/// A playlist whose songs are not here.
fn waiting(app: &mut Tint, songs: Loadable<Collection>) {
    app.library.collections.insert("spotify:playlist:1".into(), songs);
    app.nav.select(Route::Playlist("1".into()));
}

/// An artist nobody follows, pressed with a sign-in that doesn't let Tint change that.
fn consent(app: &mut Tint, asking: bool) {
    let artist = format!("spotify:artist:{}", fixture::STRANGER);
    app.library.consent = Some(Consent { artist, followed: true, asking });
    app.nav.select(Route::Artist(fixture::STRANGER.to_string()));
}

/// Now Playing over the quiet gradient, so the visualizer is what moves.
fn drawn(app: &mut Tint, style: Style, shape: Shape) {
    app.settings.visualizer.style = style;
    app.settings.visualizer.shape = shape;
    behind(app, Backdrop::Gradient);
}

fn without_timing(app: &mut Tint, lyrics: Lyrics) {
    app.player.lyrics = lyrics;
    app.nav.show(Surface::Lyrics);
}

fn refused(app: &mut Tint) {
    let words = "Spotify's request limit was reached. Try again at 01:30.";
    let recent = app.library.home.ready().map(|home| home.recent.clone()).unwrap_or_default();
    app.library.home = Loadable::Ready(Home { recent, note: Some(words.into()), ..Home::default() });
    app.library.playlists = Loadable::Failed(words.into());
    app.library.profile = None;
}

fn troubled(app: &mut Tint, reason: Disconnect) {
    app.player.notice = Some(Notice::Disconnected { reason });
}

fn trimmed(app: &mut Tint, metal: Metal) {
    app.settings.metal = metal;
    app.nav.show(Surface::NowPlaying);
    play(app);
}

fn resting(app: &mut Tint, backdrop: Backdrop) {
    app.settings.background.now.kind = backdrop;
    app.nav.show(Surface::NowPlaying);
}

fn behind(app: &mut Tint, backdrop: Backdrop) {
    resting(app, backdrop);
    play(app);
}

/// The page of words over it: a pane that blurs it, and one of clear glass on that.
fn read(app: &mut Tint, backdrop: Backdrop) {
    behind(app, backdrop);
    app.nav.show(Surface::Lyrics);
}

/// Home over it, whose panes blur most of what it does.
fn home(app: &mut Tint, backdrop: Backdrop) {
    app.settings.background.now.kind = backdrop;
    play(app);
}

/// Now Playing with a cover that is all but white.
fn pale(app: &mut Tint, backdrop: Backdrop) {
    const SIDE: u32 = 256;
    let rgba: Vec<u8> = (0..SIDE * SIDE).flat_map(|at| [244 + (at / SIDE * 10 / SIDE) as u8; 3].into_iter().chain([255])).collect();
    if let Some(art) = app.player.track.as_ref().and_then(|track| track.art.clone()) {
        app.art.set_palette(art.clone(), catalog::palette(&rgba, SIDE as usize));
        app.art.insert(art, Pixels::from_rgba(SIDE, SIDE, rgba));
    }
    behind(app, backdrop);
}

/// Now Playing with a song that is heard for the first time, so far these parts of it, from one second to another. It is
/// at the end of the last.
fn hears(app: &mut Tint, parts: &[[f32; 2]]) {
    fixture::relief::only(app, parts);
    app.player.clock.position_ms = parts.last().map_or(0.0, |part| f64::from(part[1]) * 1_000.0);
    app.nav.show(Surface::NowPlaying);
    play(app);
}

/// The playing song's cover in black and white.
fn colourless(app: &mut Tint) {
    let Some(art) = app.player.track.as_ref().and_then(|track| track.art.clone()) else { return };
    const SIDE: u32 = 256;
    let shade = |at: u32| (30 + (at / SIDE) * 150 / SIDE + (at % SIDE) * 60 / SIDE) as u8;
    let rgba: Vec<u8> = (0..SIDE * SIDE).flat_map(|at| [shade(at); 3].into_iter().chain([255])).collect();
    app.art.set_palette(art.clone(), catalog::palette(&rgba, SIDE as usize));
    app.art.insert(art, Pixels::from_rgba(SIDE, SIDE, rgba));
}

/// A background behind a song that nobody here hears.
fn unheard(app: &mut Tint, backdrop: Backdrop) {
    if let Some(fixture) = app.backend::<fixture::Fixture>() {
        fixture.unheard = true;
    }
    behind(app, backdrop);
}

/// The automatic look on, over a song by the second of the `catalog::ARTISTS`.
fn picked(app: &mut Tint) {
    if let Some(track) = &mut app.player.track {
        track.artists[0].uri = Some("spotify:artist:1".into());
    }
    app.settings.background.automatic = true;
    play(app);
}

/// The same with a look the listener once put in place of the one that was picked for it.
fn chosen(app: &mut Tint) {
    picked(app);
    app.look_by_hand(|background| background.choose(Preset::Chill));
    app.settings.background.automatic = true;
}

/// The popover of one of the two, with what Spotify said of it.
fn asked(app: &mut Tint, section: ConnectSection) {
    app.toolbar.open = Some(section);
    app.send_at(0.0, app::Intent::RefreshConnect(section));
}

/// The site's player as it is while an advertisement sounds, on one of Tint's own pages.
fn advert(app: &mut Tint, surface: Surface) {
    play(app);
    let player = &mut app.player;
    let track = player.track.as_mut().expect("a song");
    (track.uri, track.name) = ("ytmusic:track:made-up-one".into(), "Bread From the Mill on the Hill".into());
    track.artists = vec![ArtistRef { uri: None, name: "Mill on the Hill".into() }];
    (track.album, track.duration_ms) = (None, 30_000.0);
    player.clock.position_ms = 9_000.0;
    (player.service, player.context, player.liked) = (Service::YouTubeMusic, None, Some(false));
    player.transport.shuffle = None;
    app.youtube.advert = true;
    app.nav.show(surface);
}

/// The same after a press on Next.
fn skipped(app: &mut Tint, surface: Surface) {
    advert(app, surface);
    app.send_at(0.0, app::Intent::Transport(Command::Next));
}

fn play(app: &mut Tint) {
    app.send_at(0.0, app::Intent::Transport(Command::TogglePlayPause));
}

/// Compact and in English, so that pictures compare; `TINT_SIZE=large` and
/// `TINT_LANGUAGE=uk` show the same scenes another way, `TINT_FACE=serif` the words,
/// `TINT_PLAYHEAD=ridge` the playhead, and `TINT_SCREEN=3840x2160` a window on so large a screen.
/// A real window opens on the scene `TINT_SCENE` names.
fn dressed() -> Tint {
    let mut app = fixture::app();
    let asked = |name| std::env::var(name).unwrap_or_default();
    match asked("TINT_SIZE").as_str() {
        "standard" => app.settings.size = Size::Standard,
        "small" => app.settings.size = Size::Small,
        "large" => app.settings.size = Size::Large,
        "larger" => app.settings.size = Size::Larger,
        "huge" => app.settings.size = Size::Huge,
        _ => {}
    }
    if asked("TINT_LANGUAGE") == "uk" {
        app.settings.language = Language::Ukrainian;
    }
    // The screen the window is on, in points. Without a word of it the window fills one.
    app.screen = asked("TINT_SCREEN").split_once('x').and_then(|(width, height)| Some((width.parse().ok()?, height.parse().ok()?)));
    // Rune's own `--scene` is for pictures; a window that is really open is put into one here.
    if let Some((_, scene)) = SCENES.iter().find(|(name, _)| *name == asked("TINT_SCENE")) {
        scene(&mut app);
    }
    // By its name in English, small letters and all.
    if let Some(face) = Face::ALL.iter().find(|face| face.label().eq_ignore_ascii_case(&asked("TINT_FACE"))) {
        app.settings.face = *face;
    }
    if let Some(design) = Playhead::ALL.iter().find(|design| design.label().eq_ignore_ascii_case(&asked("TINT_PLAYHEAD"))) {
        app.settings.playhead = *design;
    }
    app
}

fn window() -> rune::App<Tint> {
    app::window("Tint · Rune study", dressed, SCENES)
}

fn main() {
    // The materials board is a second window on the same made-up session.
    if std::env::var_os("TINT_BOARD").is_some() {
        return board::window().run();
    }
    // A live background on its own, with the made-up song playing.
    if std::env::var_os("TINT_BACKDROP").is_some() {
        return board::backdrop().run();
    }
    #[cfg(target_os = "macos")]
    if walked::by_e2e() {
        return walked::window().run();
    }
    let app = window();
    // Kept above the others, for measuring: a covered window draws nothing, and no program may put itself in front.
    if std::env::var_os("TINT_FRONT").is_some() {
        return app.on_ready(|window| window.set_always_on_top(true)).run();
    }
    app.run();
}
