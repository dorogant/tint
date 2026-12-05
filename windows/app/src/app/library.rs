//! The library: the listener's Spotify account through the Web API, shown as
//! the Mac shows it (the sidebar, Home and the pages behind it).
//!
//! The `tint_web` types hold the state and say what to ask Spotify; this file
//! runs those questions on blocking threads, hands the answers back, and
//! writes the interface's globals. Nothing here blocks the interface's thread.

use std::rc::Rc;
use std::time::Instant;

use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};
use tint_web::{
    Access, Cancel, Client, ClientId, Connection, ConnectionFailure, Endpoints, HomeShelf, Library, LibraryChanges, LibraryLoad, LibraryLoaded, Search, ShortcutKind,
    SIGN_IN_TIMEOUT, SignInError, Tokens,
};

use super::covers::{Covers, List};
use super::pages::Open;

mod editing;
pub(super) use editing::Editing;
use super::{App, with};
use crate::thumbs::{Size, Thumbs};
use crate::vault::Vault;
use crate::{Account, Card, CardKind, HomeData, PageKind, Pages, Setup, Shell, Sidebar, SidebarPlaylist, SidebarSection, Surface, TrackRow, journal, links};

/// Where the library is: a page of the Library surface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Route {
    Home,
    Songs,
    Albums,
    Playlist(String),
    Album(String),
    Artist(String),
    Search,
    Mix,
    Stats,
}

/// The models the interface's lists are drawn from. Each is made once and set
/// on its global at start; a page refills it rather than replacing it.
#[derive(Default)]
pub(super) struct Models {
    pub sidebar_pinned: Rc<VecModel<SidebarPlaylist>>,
    pub sidebar_all: Rc<VecModel<SidebarPlaylist>>,
    pub shortcuts: Rc<VecModel<Card>>,
    pub recent: Rc<VecModel<TrackRow>>,
    pub top_artists: Rc<VecModel<Card>>,
    pub home_shelf: Rc<VecModel<Card>>,
    pub playlist_rows: Rc<VecModel<TrackRow>>,
    pub songs_rows: Rc<VecModel<TrackRow>>,
    pub album_rows: Rc<VecModel<TrackRow>>,
    pub popular: Rc<VecModel<TrackRow>>,
    pub artist_albums: Rc<VecModel<Card>>,
    pub albums: Rc<VecModel<Card>>,
    pub search_songs: Rc<VecModel<TrackRow>>,
    pub search_artists: Rc<VecModel<Card>>,
    pub search_albums: Rc<VecModel<Card>>,
    pub search_playlists: Rc<VecModel<Card>>,
}

pub(super) struct Browser {
    pub tokens: Tokens,
    pub client: Client,
    pub library: Library,
    pub search: Search,
    pub route: Route,
    /// Where Back goes, newest last.
    pub history: Vec<Route>,
    /// The open pages' own state.
    pub open: Open,
    pub models: Models,
    pub covers: Covers,
    pub thumbs: Thumbs,
    /// The browser is open for consent; this stops waiting for it.
    pub sign_in: Option<Cancel>,
    /// Fires when the typing has paused long enough to search.
    pub search_timer: Timer,
    /// Fires when liked states are due to be asked for.
    pub liked_timer: Timer,
    /// Playlist edits, the "Add to playlist" sheet and the order by recency.
    pub editing: Editing,
    vault: Vault,
}

impl Browser {
    pub fn new(vault: &Vault) -> Browser {
        let tokens = Tokens::new(Endpoints::spotify(), vault.clone());
        let client = Client::new(&tokens);
        let mut library = Library::new(vault.library_prefs());
        library.set_recents(vault.recents());
        Browser {
            client,
            tokens,
            library,
            search: Search::new(),
            route: Route::Home,
            history: Vec::new(),
            open: Open::default(),
            models: Models::default(),
            covers: Covers::default(),
            thumbs: Thumbs::new(),
            sign_in: None,
            search_timer: Timer::default(),
            liked_timer: Timer::default(),
            editing: Editing::default(),
            vault: vault.clone(),
        }
    }

    pub fn cancel_login(&mut self) {
        if let Some(cancel) = self.sign_in.take() {
            cancel.cancel();
        }
    }

    fn save_prefs(&self) {
        self.vault.save_library_prefs(self.library.prefs());
    }

    fn save_recents(&self) {
        self.vault.save_recents(self.library.recents());
    }
}

/// Runs `job` with the Web API on a blocking thread and hands its answer to
/// `done` on the interface's thread.
pub(super) fn ask<T: Send + 'static>(app: &App, job: impl FnOnce(&Client) -> T + Send + 'static, done: impl FnOnce(&mut App, T) + Send + 'static) {
    let client = app.browser.client.clone();
    app.runtime.spawn_blocking(move || {
        let answer = job(&client);
        let _ = slint::invoke_from_event_loop(move || with(|app| done(app, answer)));
    });
}

impl App {
    pub(super) fn bind_library(&mut self, window: &crate::MainWindow) {
        self.browser.thumbs.set_scale(window.window().scale_factor());
        let models = &self.browser.models;
        let sidebar = window.global::<Sidebar>();
        sidebar.set_pinned(ModelRc::from(models.sidebar_pinned.clone()));
        sidebar.set_playlists(ModelRc::from(models.sidebar_all.clone()));
        sidebar.on_open(|section| with(|app| {
            let route = match section {
                SidebarSection::Songs => Route::Songs,
                SidebarSection::Albums => Route::Albums,
                SidebarSection::Mix => Route::Mix,
                SidebarSection::Stats => Route::Stats,
                _ => Route::Home,
            };
            app.go(route);
        }));
        sidebar.on_open_playlist(|id| with(|app| app.go(Route::Playlist(id.into()))));
        sidebar.on_play_playlist(|id| with(|app| app.play_context(&tint_web::uri::uri(tint_web::uri::Kind::Playlist, &id), false)));
        sidebar.on_toggle_pin(|id| with(|app| app.toggle_pin(&id)));

        let home = window.global::<HomeData>();
        home.set_shortcuts(ModelRc::from(models.shortcuts.clone()));
        home.set_recent(ModelRc::from(models.recent.clone()));
        home.set_top_artists(ModelRc::from(models.top_artists.clone()));
        home.set_saved_albums(ModelRc::from(models.home_shelf.clone()));
        home.on_play_recent(|index| with(|app| app.play_recent(index as usize)));
        home.on_hide_artist(|id| with(|app| app.hide_artist(&id)));
        home.on_show_all_albums(|| with(|app| app.go(Route::Albums)));
        home.on_retry(|| with(|app| app.reload_library()));
        // The tiles are two rows of as many as fit: a change of width changes which show.
        home.on_columns_changed(|_| with(|app| app.show_home()));

        let pages = window.global::<Pages>();
        pages.on_open(|kind, id| with(|app| {
            let route = match kind {
                CardKind::Album => Route::Album(id.into()),
                CardKind::Playlist => Route::Playlist(id.into()),
                CardKind::Artist => Route::Artist(id.into()),
                CardKind::LikedSongs => Route::Songs,
            };
            app.go(route);
        }));
        pages.on_open_artist(|id| with(|app| app.go(Route::Artist(id.into()))));
        pages.on_open_album(|id| with(|app| app.go(Route::Album(id.into()))));
        pages.on_play_context(|uri| with(|app| app.play_context(&uri, false)));
        pages.on_toggle_playback(|| with(|app| app.change(|player| player.toggle_play_pause(Instant::now()))));
        pages.on_add_to_queue(|uri| with(|app| app.change(|player| player.add_to_queue(&uri))));
        pages.on_toggle_liked(|uri| with(|app| app.toggle_liked(&uri)));
        pages.on_copy_song_link(|uri| copy_song_link(&uri));

        let account = window.global::<Account>();
        account.on_reload_library(|| with(|app| app.reload_library()));
        account.on_disconnect_library(|| with(|app| app.disconnect_library()));

        let setup = window.global::<Setup>();
        setup.on_connect_library(|id| with(|app| app.connect_library(id.as_str())));
        setup.on_cancel_library(|| with(|app| app.browser.cancel_login()));
        setup.on_open_developer_dashboard(|| links::open(links::SPOTIFY_DASHBOARD));
        setup.on_copy(|text| crate::clipboard::copy(&text));

        let shell = window.global::<Shell>();
        shell.on_search_edited(|text| with(|app| app.search_typed(&text)));
        shell.on_search_accepted(|text| with(|app| app.search_typed(&text)));
        shell.on_search_cleared(|| with(|app| app.search_cleared()));

        self.bind_pages(window);
        self.bind_editing(window);

        // Spotify stopped honouring the sign-in: say so where the listener looks.
        self.browser.tokens.on_authorization_expired(|| {
            let _ = slint::invoke_from_event_loop(|| with(|app| {
                let changes = app.browser.library.authorization_expired();
                app.show_library(changes);
            }));
        });
        // Whether there is a saved sign-in is read from disk: not on this thread.
        let tokens = self.browser.tokens.clone();
        self.runtime.spawn_blocking(move || {
            let authorized = tokens.is_authorized();
            let _ = slint::invoke_from_event_loop(move || with(|app| {
                let loads = app.browser.library.start(authorized);
                app.show_library(LibraryChanges::ALL);
                app.run_loads(loads);
            }));
        });
    }

    fn run_loads(&mut self, loads: Vec<LibraryLoad>) {
        for load in loads {
            ask(self, move |client| load.run(client), |app, loaded: LibraryLoaded| {
                let changes = app.browser.library.apply(loaded);
                app.show_library(changes);
            });
        }
    }

    fn reload_library(&mut self) {
        if self.browser.library.connection() == &Connection::Connected {
            let loads = self.browser.library.refresh();
            self.show_library(LibraryChanges::ERROR);
            self.run_loads(loads);
        }
    }

    /// The listener typed a Client ID and pressed Connect: the browser opens
    /// for consent and this waits, off the interface's thread, until Spotify
    /// sends the browser back.
    pub(super) fn connect_library(&mut self, typed: &str) {
        let Some(window) = self.window.upgrade() else { return };
        let setup = window.global::<Setup>();
        let Some(id) = ClientId::parse(typed) else {
            setup.set_library_notice("A Client ID is 32 letters and digits, from your app's page in Spotify's developer dashboard.".into());
            return;
        };
        if self.browser.sign_in.is_some() {
            return;
        }
        let sign_in = match self.browser.tokens.begin_sign_in(&id, Access::Everything) {
            Ok(sign_in) => sign_in,
            Err(error) => {
                setup.set_library_notice(sign_in_message(&error).into());
                return;
            }
        };
        if !links::open_browser(sign_in.url()) {
            setup.set_library_notice("Tint couldn't open your browser.".into());
            return;
        }
        journal::note("library: waiting for the browser");
        self.browser.sign_in = Some(sign_in.cancel_handle());
        self.browser.library.begin_connect();
        self.show_library(LibraryChanges::CONNECTION);
        self.runtime.spawn_blocking(move || {
            let result = sign_in.finish(SIGN_IN_TIMEOUT);
            let _ = slint::invoke_from_event_loop(move || with(|app| {
                app.browser.sign_in = None;
                journal::note(match &result {
                    Ok(()) => "library: connected",
                    Err(SignInError::Cancelled) => "library: sign-in cancelled",
                    Err(_) => "library: sign-in failed",
                });
                let loads = app.browser.library.finish_connect(result);
                app.show_library(LibraryChanges::ALL);
                app.run_loads(loads);
            }));
        });
    }

    pub(super) fn disconnect_library(&mut self) {
        self.browser.cancel_login();
        self.browser.library.disconnect();
        let tokens = self.browser.tokens.clone();
        self.runtime.spawn_blocking(move || tokens.sign_out());
        self.browser.open = Open::default();
        self.browser.covers.clear();
        self.browser.thumbs.trim();
        self.browser.history.clear();
        self.browser.route = Route::Home;
        self.show_library(LibraryChanges::ALL);
        self.show_route();
    }

    /// Brings the sidebar, the account row, Home and the setup's library step
    /// up to date with what changed in the library.
    pub(super) fn show_library(&mut self, changes: LibraryChanges) {
        let Some(window) = self.window.upgrade() else { return };
        let library = &self.browser.library;
        let connected = library.connection() == &Connection::Connected;
        if changes.contains(LibraryChanges::CONNECTION) {
            let setup = window.global::<Setup>();
            setup.set_library_connected(connected);
            setup.set_library_busy(library.connection() == &Connection::Connecting);
            setup.set_library_notice(match library.connection() {
                Connection::Connecting => "Finish connecting in your browser.".into(),
                Connection::Failed(ConnectionFailure::AuthorizationExpired) => "Spotify authorization expired. Reconnect your library.".into(),
                Connection::Failed(ConnectionFailure::SignIn(error)) => sign_in_message(error).into(),
                _ => SharedString::new(),
            });
            window.global::<Account>().set_library_connected(connected);
            self.show_stage();
            self.show_client_id();
            if connected && self.settings.frame.library_later {
                self.settings.frame.library_later = false;
                self.vault.save(&self.settings);
            }
        }
        if changes.contains(LibraryChanges::PROFILE) {
            let account = window.global::<Account>();
            let profile = library.profile();
            account.set_name(profile.map(|profile| profile.display_name.clone().unwrap_or_else(|| profile.id.clone())).unwrap_or_default().into());
            let avatar = profile.and_then(|profile| self.browser.thumbs.pick(&profile.images, Size::Sidebar)).map(str::to_owned);
            self.cover_list(List::Avatar, vec![avatar]);
        }
        if changes.intersects(LibraryChanges::PLAYLISTS | LibraryChanges::CONNECTION) {
            self.show_sidebar();
        }
        if changes.intersects(LibraryChanges::PLAYLISTS | LibraryChanges::RECENT | LibraryChanges::TOP_ARTISTS | LibraryChanges::SAVED_ALBUMS | LibraryChanges::ERROR | LibraryChanges::PROFILE) {
            self.show_home();
        }
        if changes.intersects(LibraryChanges::SAVED_ALBUMS) {
            self.show_albums();
        }
        if changes.contains(LibraryChanges::LIKED_SONGS) {
            self.liked_songs_changed();
        }
        if changes.intersects(LibraryChanges::PLAYLISTS) && let Route::Playlist(id) = &self.browser.route {
            // A playlist opened before the list arrived can now be found in it.
            let id = id.clone();
            self.refresh_playlist_head(&id);
        }
    }

    pub(super) fn show_sidebar(&mut self) {
        let playing_context = self.player.state().context_uri.clone().filter(|_| self.player.state().is_playing);
        let library = &self.browser.library;
        let row = |playlist: &tint_web::PlaylistRef| SidebarPlaylist {
            id: playlist.id.as_str().into(),
            name: playlist.name.as_str().into(),
            cover: Default::default(),
            has_cover: false,
            playing: playing_context.as_deref() == Some(playlist.uri.as_str()),
            pinned: library.is_pinned(&playlist.id),
            editable: library.can_list_items(playlist),
        };
        let pinned: Vec<_> = library.pinned_playlists().into_iter().collect();
        let pinned_urls = pinned.iter().map(|playlist| self.browser.thumbs.pick(&playlist.images, Size::Sidebar).map(str::to_owned)).collect();
        let all_urls = library.playlists().iter().map(|playlist| self.browser.thumbs.pick(&playlist.images, Size::Sidebar).map(str::to_owned)).collect();
        self.browser.models.sidebar_pinned.set_vec(pinned.iter().map(|playlist| row(playlist)).collect::<Vec<_>>());
        self.browser.models.sidebar_all.set_vec(library.playlists().iter().map(row).collect::<Vec<_>>());
        self.cover_list(List::SidebarPinned, pinned_urls);
        self.cover_list(List::SidebarAll, all_urls);
        self.show_selection();
    }

    /// Lights the sidebar's row for the page that shows.
    fn show_selection(&self) {
        let Some(window) = self.window.upgrade() else { return };
        let sidebar = window.global::<Sidebar>();
        let library = &self.browser.library;
        let (section, playlist) = match &self.browser.route {
            Route::Home => (SidebarSection::Home, ""),
            Route::Songs => (SidebarSection::Songs, ""),
            Route::Albums => (SidebarSection::Albums, ""),
            Route::Mix => (SidebarSection::Mix, ""),
            Route::Stats => (SidebarSection::Stats, ""),
            Route::Playlist(id) => (SidebarSection::Playlist, id.as_str()),
            Route::Album(_) | Route::Artist(_) | Route::Search => (SidebarSection::None, ""),
        };
        sidebar.set_section(section);
        sidebar.set_selected_playlist(playlist.into());
        let pinned_row = library.pinned_playlists().iter().position(|item| item.id == playlist);
        let row = pinned_row.or_else(|| library.playlists().iter().position(|item| item.id == playlist));
        sidebar.set_selected_is_pinned(pinned_row.is_some());
        sidebar.set_selected_row(row.map_or(-1, |row| row as i32));
    }

    /// Marks the playing playlist in the sidebar, as the Mac's bars do, and
    /// dates the playlist when playing from it starts (playlists by recency).
    pub(super) fn show_sidebar_playing(&mut self) {
        self.note_playing_context();
        let state = self.player.state();
        let context = state.context_uri.as_deref().filter(|_| state.is_playing);
        for model in [&self.browser.models.sidebar_pinned, &self.browser.models.sidebar_all] {
            for (index, mut row) in model.iter().enumerate() {
                let uri = tint_web::uri::uri(tint_web::uri::Kind::Playlist, &row.id);
                let playing = context == Some(uri.as_str());
                if row.playing != playing {
                    row.playing = playing;
                    model.set_row_data(index, row);
                }
            }
        }
    }

    fn show_home(&mut self) {
        let Some(window) = self.window.upgrade() else { return };
        let data = window.global::<HomeData>();
        let library = &self.browser.library;
        let name = library.profile().and_then(|profile| profile.display_name.as_deref()).map(|name| format!(", {name}")).unwrap_or_default();
        data.set_greeting(
            match tint_web::Greeting::at(local_hour()) {
                tint_web::Greeting::Morning => format!("Good morning{name}"),
                tint_web::Greeting::Afternoon => format!("Good afternoon{name}"),
                tint_web::Greeting::Evening => format!("Good evening{name}"),
            }
            .into(),
        );
        data.set_error(library.load_error().map(|error| error.to_string()).unwrap_or_default().into());
        let columns = data.get_columns().clamp(2, 4) as usize;
        let home = library.home(columns);
        let thumbs = &self.browser.thumbs;
        let mut shortcut_urls = Vec::new();
        let shortcuts: Vec<Card> = home
            .shortcuts
            .iter()
            .map(|shortcut| {
                shortcut_urls.push(thumbs.pick(shortcut.images, Size::Tile).map(str::to_owned));
                Card {
                    id: shortcut.id.unwrap_or_default().into(),
                    uri: shortcut.uri.into(),
                    kind: match shortcut.kind {
                        ShortcutKind::Playlist => CardKind::Playlist,
                        ShortcutKind::Album => CardKind::Album,
                        ShortcutKind::Artist => CardKind::Artist,
                        ShortcutKind::Liked => CardKind::LikedSongs,
                    },
                    title: shortcut.title.unwrap_or("Liked Songs").into(),
                    subtitle: Default::default(),
                    cover: Default::default(),
                    has_cover: false,
                }
            })
            .collect();
        let mut recent_urls = Vec::new();
        let recent: Vec<TrackRow> = home
            .recent_songs
            .iter()
            .map(|item| {
                recent_urls.push(item.track.album.as_ref().and_then(|album| thumbs.pick(&album.images, Size::Row)).map(str::to_owned));
                super::pages::song_row(&item.track, 0, library)
            })
            .collect();
        let mut artist_urls = Vec::new();
        let artists: Vec<Card> = home
            .top_artists
            .iter()
            .map(|artist| {
                artist_urls.push(thumbs.pick(&artist.images, Size::Card).map(str::to_owned));
                super::pages::artist_card(artist)
            })
            .collect();
        let mut shelf_urls = Vec::new();
        let (albums, playlists): (Vec<Card>, Vec<Card>) = match &home.shelf {
            HomeShelf::SavedAlbums(albums) => (
                albums
                    .iter()
                    .map(|album| {
                        shelf_urls.push(thumbs.pick(&album.images, Size::Card).map(str::to_owned));
                        super::pages::album_card(album)
                    })
                    .collect(),
                Vec::new(),
            ),
            HomeShelf::Playlists(playlists) => (
                Vec::new(),
                playlists
                    .iter()
                    .map(|playlist| {
                        shelf_urls.push(thumbs.pick(&playlist.images, Size::Card).map(str::to_owned));
                        super::pages::playlist_card(playlist)
                    })
                    .collect(),
            ),
        };
        self.browser.open.recent = home.recent_songs.iter().map(|item| (item.track.uri.clone(), tint_web::home::resume_context(item).map(str::to_owned))).collect();
        let models = &self.browser.models;
        models.shortcuts.set_vec(shortcuts);
        models.recent.set_vec(recent);
        models.top_artists.set_vec(artists);
        // The albums shelf and the playlists shelf are one model: only one shows.
        let playlists_shelf = !playlists.is_empty();
        models.home_shelf.set_vec(if playlists_shelf { playlists } else { albums });
        data.set_playlists(if playlists_shelf { ModelRc::from(models.home_shelf.clone()) } else { ModelRc::default() });
        data.set_saved_albums(if playlists_shelf { ModelRc::default() } else { ModelRc::from(models.home_shelf.clone()) });
        self.cover_list(List::Shortcuts, shortcut_urls);
        self.cover_list(List::Recent, recent_urls);
        self.cover_list(List::TopArtists, artist_urls);
        self.cover_list(List::HomeShelf, shelf_urls);
        self.show_playing_marks();
    }

    fn play_recent(&mut self, index: usize) {
        let Some((uri, context)) = self.browser.open.recent.get(index).cloned() else { return };
        let request = tint_player::PlayRequest { context_uri: context.clone(), tracks: context.is_none().then(|| vec![uri.clone()]), start_uri: Some(uri), ..Default::default() };
        self.change(|player| player.play(request, None, Instant::now()));
    }

    fn hide_artist(&mut self, id: &str) {
        let Some(artist) = self.browser.library.top_artists().iter().find(|artist| artist.id == id).cloned() else { return };
        self.browser.library.hide(&artist);
        self.browser.save_prefs();
        self.show_home();
    }

    pub(super) fn toggle_pin(&mut self, id: &str) {
        self.browser.library.toggle_pin(id);
        self.browser.save_prefs();
        self.show_sidebar();
        if self.browser.route == Route::Playlist(id.to_owned()) {
            self.refresh_playlist_head(id);
        }
    }

    pub(super) fn play_context(&mut self, uri: &str, shuffled: bool) {
        self.change(|player| player.play_context(uri, shuffled, Instant::now()));
    }

    /// Opens a page of the Library surface, remembering where Back goes.
    pub(super) fn go(&mut self, route: Route) {
        let surface_changes = self.window.upgrade().is_some_and(|window| window.global::<crate::Surfaces>().get_surface() != Surface::Library);
        if route == self.browser.route && !surface_changes {
            return;
        }
        if route != self.browser.route {
            let from = std::mem::replace(&mut self.browser.route, route);
            // Search is a place of its own only while there is text in the field.
            if from != Route::Search || !self.browser.search.text().is_empty() {
                self.browser.history.push(from);
                if self.browser.history.len() > 64 {
                    self.browser.history.remove(0);
                }
            }
        }
        self.show_surface(Surface::Library);
        self.show_route();
    }

    pub(super) fn go_back(&mut self) {
        let surface = self.window.upgrade().map(|window| window.global::<crate::Surfaces>().get_surface());
        if surface != Some(Surface::Library) {
            self.show_surface(Surface::Library);
            return;
        }
        if let Some(route) = self.browser.history.pop() {
            if self.browser.route == Route::Search {
                self.clear_search_field();
            }
            self.browser.route = route;
            self.show_route();
        }
    }

    /// Shows the page for the route and starts what it needs loading.
    pub(super) fn show_route(&mut self) {
        let Some(window) = self.window.upgrade() else { return };
        let kind = match &self.browser.route {
            Route::Home => PageKind::Home,
            Route::Songs => PageKind::Songs,
            Route::Albums => PageKind::Albums,
            Route::Playlist(_) => PageKind::Playlist,
            Route::Album(_) => PageKind::Album,
            Route::Artist(_) => PageKind::Artist,
            Route::Search => PageKind::Search,
            Route::Mix => PageKind::Mix,
            Route::Stats => PageKind::Stats,
        };
        window.global::<Pages>().set_current(kind);
        window.global::<crate::Surfaces>().set_can_go_back(!self.browser.history.is_empty());
        self.show_selection();
        match self.browser.route.clone() {
            Route::Home => self.show_home(),
            Route::Songs => self.open_songs(),
            Route::Albums => self.show_albums(),
            Route::Playlist(id) => self.open_playlist(&id),
            Route::Album(id) => self.open_album(&id),
            Route::Artist(id) => self.open_artist(&id),
            Route::Search => {}
            Route::Mix => self.show_mix(),
            Route::Stats => self.show_stats(),
        }
    }

    fn search_typed(&mut self, text: &str) {
        let now = Instant::now();
        if self.browser.search.set_text(text, now) {
            self.show_search();
        }
        if text.trim().is_empty() {
            self.search_cleared();
            return;
        }
        if self.browser.route != Route::Search {
            self.go(Route::Search);
        }
        self.schedule_search();
    }

    fn search_cleared(&mut self) {
        self.browser.search.set_text("", Instant::now());
        self.browser.search_timer.stop();
        self.show_search();
        if self.browser.route == Route::Search {
            self.go_back();
        }
    }

    fn clear_search_field(&mut self) {
        if let Some(window) = self.window.upgrade() {
            window.global::<Shell>().set_search_text(SharedString::new());
        }
        self.browser.search.set_text("", Instant::now());
        self.browser.search_timer.stop();
    }

    /// Searches once the typing has paused, as the Mac does.
    fn schedule_search(&mut self) {
        let Some(due) = self.browser.search.deadline() else { return };
        let wait = due.saturating_duration_since(Instant::now());
        self.browser.search_timer.start(TimerMode::SingleShot, wait, || with(|app| {
            if let Some(request) = app.browser.search.poll(Instant::now()) {
                app.show_search();
                app.run_search(request);
            } else {
                app.schedule_search();
            }
        }));
    }

    pub(super) fn run_search(&mut self, request: tint_web::SearchRequest) {
        let asked = request.clone();
        ask(self, move |client| request.run(client), move |app, found| {
            if app.browser.search.finish(&asked, found) {
                app.show_search();
            }
        });
    }

    /// The liked states the rows wait for are asked for together, a moment
    /// after the rows appear, forty a request.
    pub(super) fn schedule_liked(&mut self) {
        let Some(due) = self.browser.library.liked_deadline() else {
            self.browser.liked_timer.stop();
            return;
        };
        let wait = due.saturating_duration_since(Instant::now());
        self.browser.liked_timer.start(TimerMode::SingleShot, wait, || with(|app| {
            if let Some(check) = app.browser.library.next_liked_check(Instant::now()) {
                let asked = check.clone();
                ask(app, move |client| check.run(client), move |app, answer| {
                    let changed = app.browser.library.finish_liked_check(asked, answer);
                    app.show_liked(&changed);
                    app.schedule_liked();
                });
            }
            app.schedule_liked();
        }));
    }

    /// Asks for the liked state of these songs, unless it is known already.
    pub(super) fn want_liked<'a>(&mut self, uris: impl IntoIterator<Item = &'a str>) {
        if self.browser.library.connection() != &Connection::Connected {
            return;
        }
        let now = Instant::now();
        for uri in uris {
            if self.browser.library.is_liked(uri).is_none() {
                self.browser.library.request_liked_state(uri, now);
            }
        }
        self.schedule_liked();
    }

    fn toggle_liked(&mut self, uri: &str) {
        if self.browser.library.connection() != &Connection::Connected || !tint_web::uri::is_catalog_track(uri) {
            return;
        }
        let change = self.browser.library.toggle_like(uri);
        self.run_like(change);
    }

    /// Sends a like or an unlike that is already shown, and takes it back if
    /// Spotify refuses.
    pub(super) fn run_like(&mut self, change: tint_web::LikeChange) {
        self.show_liked(&[change.uri().to_owned()]);
        let asked = change.clone();
        ask(self, move |client| change.run(client), move |app, result| {
            let uri = asked.uri().to_owned();
            let changes = app.browser.library.finish_like(asked, result);
            app.show_liked(&[uri]);
            app.show_library(changes);
        });
    }

    /// The playing song's star, from the bar or Now Playing.
    pub(super) fn toggle_playing_liked(&mut self) {
        if let Some(uri) = self.player.state().display_track().map(|track| track.uri.clone()) {
            self.toggle_liked(&uri);
        }
    }

    /// Brings every row of these songs in line with what is known of them.
    pub(super) fn show_liked(&mut self, uris: &[String]) {
        if uris.is_empty() {
            return;
        }
        self.stats_show_liked(uris);
        self.mix_show_liked();
        let library = &self.browser.library;
        let models = &self.browser.models;
        for model in [&models.recent, &models.playlist_rows, &models.songs_rows, &models.album_rows, &models.popular, &models.search_songs] {
            for (index, mut row) in model.iter().enumerate() {
                if uris.iter().any(|uri| uri.as_str() == row.uri.as_str()) {
                    let liked = library.is_liked(&row.uri).unwrap_or(false);
                    let saved = library.is_saved(&row.uri);
                    if row.liked != liked || row.saved != saved {
                        row.liked = liked;
                        row.saved = saved;
                        model.set_row_data(index, row);
                    }
                }
            }
        }
        if let Some(window) = self.window.upgrade()
            && let Some(track) = self.player.state().display_track()
            && uris.contains(&track.uri)
        {
            // The playing song's button: saved anywhere, as on its row.
            window.global::<crate::Playback>().set_liked(library.is_saved(&track.uri));
        }
    }

    /// What is known of which playlists hold which songs has grown: every
    /// row's button and the playing song's are brought in line.
    pub(super) fn show_saved_everywhere(&mut self) {
        let library = &self.browser.library;
        let models = &self.browser.models;
        for model in [&models.recent, &models.playlist_rows, &models.songs_rows, &models.album_rows, &models.popular, &models.search_songs] {
            for (index, mut row) in model.iter().enumerate() {
                let saved = library.is_saved(&row.uri);
                if row.saved != saved {
                    row.saved = saved;
                    model.set_row_data(index, row);
                }
            }
        }
        if let Some(window) = self.window.upgrade()
            && let Some(track) = self.player.state().display_track()
        {
            window.global::<crate::Playback>().set_liked(library.is_saved(&track.uri));
        }
    }
}

fn sign_in_message(error: &SignInError) -> String {
    match error {
        SignInError::Cancelled => String::new(),
        other => other.to_string(),
    }
}

/// Puts https://open.spotify.com/track/<id> on the clipboard.
pub(super) fn copy_song_link(uri: &str) {
    if let Some(id) = tint_web::uri::id(uri, tint_web::uri::Kind::Track) {
        crate::clipboard::copy(&format!("https://open.spotify.com/track/{id}"));
    }
}

/// The hour on the listener's clock, for the greeting.
fn local_hour() -> u32 {
    #[cfg(windows)]
    {
        // SAFETY: GetLocalTime only fills the structure it is given.
        let time = unsafe {
            let mut time = std::mem::zeroed::<windows_sys::Win32::Foundation::SYSTEMTIME>();
            windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut time);
            time
        };
        u32::from(time.wHour)
    }
    #[cfg(not(windows))]
    {
        let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs());
        ((seconds / 3600) % 24) as u32
    }
}
