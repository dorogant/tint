//! Changing the listener's playlists from the interface: the save button and
//! its "Add to playlist" sheet, removing and moving songs on a playlist's page,
//! dropping a song on a sidebar playlist, and dating playlists as they are
//! played so the sidebar keeps them by recency.
//!
//! What to send and how the answers change things is `tint_web`'s
//! (`SaveSheet`, `Membership`, `Recents`, `TrackList::move_entry`); this runs
//! the requests off the interface's thread and writes the interface. Every
//! edit is shown at once and taken back if Spotify refuses it.

use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::time::Duration;

use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel};
use tint_web::{Access, ApiError, ClientId, Connection, SaveSheet, SaveTarget, SignInError, Track};

use super::super::{App, with};
use super::{Route, ask};
use crate::{Drag, Pages, PlaylistData, SaveRow, journal, links};

/// Playlists read at once while the sheet finds where a song is. Spotify
/// rate-limits bursts, and the requests share six connections with the rest.
const READS_AT_ONCE: usize = 3;
/// How long "Added to …" stays up.
const TOAST_FOR: Duration = Duration::from_millis(2600);
/// A removed row closes up over this long before it leaves the list
/// (`TrackRows.collapsing` animates the same 180 ms).
const COLLAPSE: Duration = Duration::from_millis(180);

/// An edit waiting for the listener's consent to the editing scopes.
type Edit = Box<dyn FnOnce(&mut App)>;

#[derive(Default)]
pub(in crate::app) struct Editing {
    /// The sheet that is open (or was last opened; Cancel and a click outside
    /// close it without saying so, and the next opening replaces it).
    sheet: Option<SaveSheet>,
    sheet_title: String,
    filter: String,
    /// A playlist is being made from the sheet.
    creating: bool,
    /// Playlists whose songs are being read, and those waiting their turn.
    reading: HashSet<String>,
    queue: VecDeque<String>,
    /// What to do once the browser has come back with consent.
    pending: Option<Edit>,
    consenting: bool,
    /// A song leaving the open playlist: its uri, while its row closes up.
    collapsing: Option<String>,
    collapse_timer: Timer,
    toast_timer: Timer,
    /// The playing context and whether it played, when last seen.
    playing: Option<(String, bool)>,
    saved_rows: Rc<VecModel<SaveRow>>,
    other_rows: Rc<VecModel<SaveRow>>,
}

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs() as i64)
}

/// What to tell the listener when Spotify refused an edit.
fn edit_error(error: &ApiError) -> String {
    match error.status() {
        Some(403) => "Spotify didn't let Tint change this playlist.".into(),
        Some(404) => "That playlist isn't there any more.".into(),
        _ => format!("Couldn't change the playlist: {error}"),
    }
}

fn target_of(id: &str) -> SaveTarget {
    if id.is_empty() { SaveTarget::Liked } else { SaveTarget::Playlist(id.to_owned()) }
}

impl App {
    pub(in crate::app) fn bind_editing(&mut self, window: &crate::MainWindow) {
        let sheet = window.global::<crate::SaveSheet>();
        sheet.set_saved_in(ModelRc::from(self.browser.editing.saved_rows.clone()));
        sheet.set_others(ModelRc::from(self.browser.editing.other_rows.clone()));
        sheet.on_save(|uri| with(|app| app.save_song(&uri)));
        sheet.on_open(|uri, title| with(|app| app.open_sheet(&uri, &title)));
        sheet.on_toggle(|id| with(|app| app.toggle_in_sheet(&id)));
        sheet.on_find(|text| with(|app| {
            app.browser.editing.filter = text.into();
            app.show_sheet();
        }));
        sheet.on_create(|| with(|app| app.with_editing(Box::new(|app| app.create_from_sheet()))));
        sheet.on_done(|| with(|app| app.apply_sheet()));
        window.global::<Drag>().on_dropped_on_playlist(|id, uri| with(|app| app.add_songs(id.into(), vec![uri.into()])));
        window.global::<Pages>().on_remove_from_playlist(|uri| with(|app| app.remove_from_open_playlist(uri.into())));
        window.global::<PlaylistData>().on_move(|from, gap| with(|app| app.move_in_open_playlist(from.max(0) as usize, gap.max(0) as usize)));
    }

    fn connected(&self) -> bool {
        self.browser.library.connection() == &Connection::Connected
    }

    // MARK: The short label

    pub(in crate::app) fn toast(&mut self, text: &str, error: bool) {
        let Some(window) = self.window.upgrade() else { return };
        let drag = window.global::<Drag>();
        drag.set_toast(text.into());
        drag.set_toast_error(error);
        drag.set_toast_shown(true);
        if error {
            journal::note(&format!("library: {text}"));
        }
        // Runs once, only while a label is up.
        self.browser.editing.toast_timer.start(TimerMode::SingleShot, TOAST_FOR, || with(|app| {
            if let Some(window) = app.window.upgrade() {
                window.global::<Drag>().set_toast_shown(false);
            }
        }));
    }

    // MARK: Consent

    /// Runs an edit, first asking Spotify for the editing scopes in the
    /// browser if the sign-in doesn't have them. Asked only on the first edit,
    /// never at launch; declined, the edit is dropped and the label says why.
    fn with_editing(&mut self, edit: Edit) {
        if !self.connected() {
            return;
        }
        if self.browser.tokens.has_playlist_editing() {
            edit(self);
            return;
        }
        if self.browser.editing.consenting || self.browser.sign_in.is_some() {
            self.toast("Finish allowing Tint in your browser first.", false);
            return;
        }
        let Some(id) = self.browser.tokens.client_id().and_then(|id| ClientId::parse(&id)) else { return };
        let sign_in = match self.browser.tokens.begin_sign_in(&id, Access::LibraryAndEditing) {
            Ok(sign_in) => sign_in,
            Err(error) => {
                self.toast(&error.to_string(), true);
                return;
            }
        };
        if !links::open_browser(sign_in.url()) {
            self.toast("Tint couldn't open your browser.", true);
            return;
        }
        journal::note("library: asking to change playlists");
        self.browser.sign_in = Some(sign_in.cancel_handle());
        self.browser.editing.pending = Some(edit);
        self.browser.editing.consenting = true;
        self.toast("Allow Tint to change your playlists in your browser.", false);
        self.runtime.spawn_blocking(move || {
            let result = sign_in.finish(tint_web::SIGN_IN_TIMEOUT);
            let _ = slint::invoke_from_event_loop(move || with(|app| {
                app.browser.sign_in = None;
                app.browser.editing.consenting = false;
                let edit = app.browser.editing.pending.take();
                match result {
                    Ok(()) if app.browser.tokens.has_playlist_editing() => {
                        journal::note("library: may change playlists");
                        if let Some(edit) = edit {
                            edit(app);
                        }
                    }
                    Ok(()) => app.toast("Spotify didn't give Tint permission to change playlists.", true),
                    Err(SignInError::Cancelled) => {}
                    Err(_) => app.toast("Tint can't change your playlists without your permission.", true),
                }
            }));
        });
    }

    // MARK: The save button and its sheet

    /// The outlined button: the song goes into Liked Songs.
    fn save_song(&mut self, uri: &str) {
        if !self.connected() || !tint_web::uri::is_catalog_track(uri) {
            return;
        }
        if let Some(change) = self.browser.library.set_like(uri, true) {
            self.run_like(change);
        }
    }

    /// The filled button opened the sheet: where the song is, as far as known,
    /// and the reading of the editable playlists not known yet, a few at once.
    fn open_sheet(&mut self, uri: &str, title: &str) {
        if !self.connected() {
            return;
        }
        let library = &self.browser.library;
        let mut sheet = SaveSheet::new(uri, library.is_liked(uri) == Some(true));
        let mut unknown = Vec::new();
        for playlist in library.editable_playlists() {
            match library.membership().holds(playlist, uri) {
                Some(held) => sheet.know(SaveTarget::Playlist(playlist.id.clone()), held),
                None => unknown.push(playlist.id.clone()),
            }
        }
        let editing = &mut self.browser.editing;
        editing.sheet = Some(sheet);
        editing.sheet_title = title.to_owned();
        editing.filter.clear();
        editing.queue = unknown.into_iter().filter(|id| !editing.reading.contains(id)).collect();
        if library.liked_total().is_none() {
            ask(self, |client| client.liked_count(), |app, total| {
                app.browser.library.set_liked_total(total.ok().flatten());
                app.show_sheet();
            });
        }
        self.show_sheet();
        self.read_next();
    }

    /// Starts reading the next playlists in line, up to `READS_AT_ONCE`.
    fn read_next(&mut self) {
        while self.browser.editing.reading.len() < READS_AT_ONCE {
            let Some(id) = self.browser.editing.queue.pop_front() else { return };
            let Some(playlist) = self.browser.library.playlist(&id) else { continue };
            if self.browser.library.membership().is_fresh(playlist) {
                continue;
            }
            let snapshot = playlist.snapshot_id.clone();
            self.browser.editing.reading.insert(id.clone());
            let asked = id.clone();
            ask(self, move |client| client.playlist_uris(&asked), move |app, uris| {
                app.browser.editing.reading.remove(&id);
                let held = match uris {
                    Ok(uris) => {
                        let sheet_uri = app.browser.editing.sheet.as_ref().map(|sheet| sheet.uri().to_owned());
                        let held = sheet_uri.is_some_and(|uri| uris.contains(&uri));
                        app.browser.library.membership_mut().store(&id, snapshot, uris);
                        app.show_saved_everywhere();
                        held
                    }
                    // A row that can't be read can still be ticked; adding to it works.
                    Err(error) => {
                        journal::note(&format!("library: reading a playlist for the sheet failed: {error}"));
                        false
                    }
                };
                if let Some(sheet) = app.browser.editing.sheet.as_mut() {
                    sheet.know(SaveTarget::Playlist(id), held);
                }
                app.show_sheet();
                app.read_next();
            });
        }
    }

    /// Writes the sheet's two lists, its Done and its busy state.
    fn show_sheet(&mut self) {
        let Some(window) = self.window.upgrade() else { return };
        let Some(sheet) = &self.browser.editing.sheet else { return };
        let library = &self.browser.library;
        // The sidebar has every playlist's cover at hand already.
        let covers: HashMap<String, (slint::Image, bool)> =
            self.browser.models.sidebar_all.iter().filter(|row| row.has_cover).map(|row| (row.id.to_string(), (row.cover.clone(), true))).collect();
        let editable = library.editable_playlists();
        let (saved, others) = sheet.sections(editable.iter().copied(), &self.browser.editing.filter);
        let row = |target: &SaveTarget| -> SaveRow {
            let ticked = sheet.is_ticked(target);
            match target {
                SaveTarget::Liked => SaveRow {
                    id: Default::default(),
                    name: "Liked Songs".into(),
                    detail: library.liked_total().map(|total| super::super::pages::count(total as usize, "song", "songs")).unwrap_or_default().into(),
                    cover: Default::default(),
                    has_cover: false,
                    ticked: ticked.unwrap_or(false),
                    loading: false,
                },
                SaveTarget::Playlist(id) => {
                    let playlist = library.playlist(id);
                    let (cover, has_cover) = covers.get(id).cloned().unwrap_or_default();
                    SaveRow {
                        id: id.as_str().into(),
                        name: playlist.map(|playlist| playlist.name.as_str()).unwrap_or_default().into(),
                        detail: playlist.and_then(|playlist| playlist.item_count).map(|items| super::super::pages::count(items as usize, "song", "songs")).unwrap_or_default().into(),
                        cover,
                        has_cover,
                        ticked: ticked.unwrap_or(false),
                        loading: ticked.is_none(),
                    }
                }
            }
        };
        let saved_rows: Vec<SaveRow> = saved.iter().map(row).collect();
        let other_rows: Vec<SaveRow> = others.iter().map(row).collect();
        let changed = sheet.is_changed();
        let editing = &self.browser.editing;
        editing.saved_rows.set_vec(saved_rows);
        editing.other_rows.set_vec(other_rows);
        let global = window.global::<crate::SaveSheet>();
        global.set_changed(changed);
        global.set_busy(editing.creating);
    }

    fn toggle_in_sheet(&mut self, id: &str) {
        if let Some(sheet) = self.browser.editing.sheet.as_mut()
            && sheet.toggle(&target_of(id))
        {
            self.show_sheet();
        }
    }

    /// "New playlist": named after the song, made with the song in it, and
    /// ticked. Made at once, not on Done, as Spotify does.
    fn create_from_sheet(&mut self) {
        if self.browser.editing.creating {
            return;
        }
        let Some(uri) = self.browser.editing.sheet.as_ref().map(|sheet| sheet.uri().to_owned()) else { return };
        let names: Vec<&str> = self.browser.library.playlists().iter().map(|playlist| playlist.name.as_str()).collect();
        let name = tint_web::new_playlist_name(&self.browser.editing.sheet_title, names);
        self.browser.editing.creating = true;
        self.show_sheet();
        let song = uri.clone();
        ask(
            self,
            move |client| {
                let playlist = client.create_playlist(&name)?;
                let added = client.add_to_playlist(&playlist.id, std::slice::from_ref(&song), None);
                Ok::<_, ApiError>((playlist, added))
            },
            move |app, made| {
                app.browser.editing.creating = false;
                match made {
                    Ok((mut playlist, added)) => {
                        let id = playlist.id.clone();
                        let name = playlist.name.clone();
                        let held = match &added {
                            Ok(snapshot) => {
                                playlist.snapshot_id = Some(snapshot.clone());
                                playlist.item_count = Some(1);
                                vec![uri.clone()]
                            }
                            Err(_) => {
                                playlist.item_count = Some(0);
                                Vec::new()
                            }
                        };
                        let snapshot = playlist.snapshot_id.clone();
                        let changes = app.browser.library.add_playlist(playlist, unix_now());
                        app.browser.library.membership_mut().store(&id, snapshot, held);
                        app.browser.save_recents();
                        if let Some(sheet) = app.browser.editing.sheet.as_mut().filter(|sheet| sheet.uri() == uri) {
                            match &added {
                                Ok(_) => sheet.created(&id),
                                Err(_) => sheet.know(SaveTarget::Playlist(id.clone()), false),
                            }
                        }
                        app.show_library(changes);
                        app.show_saved_everywhere();
                        match added {
                            Ok(_) => app.toast(&format!("Added to {name}"), false),
                            Err(error) => app.toast(&edit_error(&error), true),
                        }
                    }
                    Err(error) => app.toast(&format!("Couldn't make the playlist: {error}"), true),
                }
                app.show_sheet();
            },
        );
    }

    /// Done: every staged tick sent. Unticking Liked Songs unsaves the song.
    fn apply_sheet(&mut self) {
        let Some(sheet) = self.browser.editing.sheet.take() else { return };
        let uri = sheet.uri().to_owned();
        let mut playlists = Vec::new();
        let mut words = Vec::new();
        for (target, keep) in sheet.changes() {
            match target {
                SaveTarget::Liked => {
                    words.push(if *keep { "Added to Liked Songs".to_owned() } else { "Removed from Liked Songs".to_owned() });
                    if let Some(change) = self.browser.library.set_like(&uri, *keep) {
                        self.run_like(change);
                    }
                }
                SaveTarget::Playlist(id) => {
                    let name = self.browser.library.playlist(id).map(|playlist| playlist.name.clone()).unwrap_or_default();
                    words.push(if *keep { format!("Added to {name}") } else { format!("Removed from {name}") });
                    playlists.push((id.clone(), *keep));
                }
            }
        }
        match words.len() {
            0 => return,
            1 => self.toast(&words[0], false),
            count => self.toast(&format!("Saved {count} changes"), false),
        }
        if !playlists.is_empty() {
            self.with_editing(Box::new(move |app| {
                for (id, keep) in playlists {
                    if keep {
                        app.add_now(&id, std::slice::from_ref(&uri), false);
                    } else {
                        app.remove_now(&id, &uri);
                    }
                }
            }));
        }
    }

    // MARK: Adding

    /// A song dropped on a sidebar playlist.
    fn add_songs(&mut self, id: String, uris: Vec<String>) {
        let uris: Vec<String> = uris.into_iter().filter(|uri| tint_web::uri::is_catalog_track(uri)).collect();
        let Some(playlist) = self.browser.library.playlist(&id) else { return };
        if uris.is_empty() {
            return;
        }
        if !self.browser.library.can_list_items(playlist) {
            self.toast("Songs can only be added to your own playlists.", true);
            return;
        }
        // Spotify would add it a second time; its own app asks first.
        if uris.len() == 1 && self.browser.library.membership().holds(playlist, &uris[0]) == Some(true) {
            let name = playlist.name.clone();
            self.toast(&format!("Already in {name}"), false);
            return;
        }
        self.with_editing(Box::new(move |app| app.add_now(&id, &uris, true)));
    }

    fn add_now(&mut self, id: &str, uris: &[String], toast: bool) {
        let Some(name) = self.browser.library.playlist(id).map(|playlist| playlist.name.clone()) else { return };
        let (moved, fresh) = self.browser.library.note_used(id, unix_now());
        if fresh {
            self.browser.save_recents();
        }
        self.show_library(moved);
        let (asked_id, asked) = (id.to_owned(), uris.to_vec());
        let (id, uris) = (id.to_owned(), uris.to_vec());
        ask(self, move |client| client.add_to_playlist(&asked_id, &asked, None), move |app, result| match result {
            Ok(snapshot) => {
                let changes = app.browser.library.playlist_edited(&id, &snapshot, &uris, &[], uris.len() as i64);
                app.show_library(changes);
                app.added_to_open_playlist(&id, &snapshot, &uris);
                app.show_liked(&uris);
                if toast {
                    app.toast(&format!("Added to {name}"), false);
                }
            }
            Err(error) => app.toast(&edit_error(&error), true),
        });
    }

    /// The open playlist got songs at its end: shown there when its whole list
    /// is loaded (otherwise they come with its last page).
    fn added_to_open_playlist(&mut self, id: &str, snapshot: &str, uris: &[String]) {
        let tracks: Vec<Track> = uris.iter().filter_map(|uri| self.known_track(uri)).collect();
        let Some(page) = self.browser.open.playlist.as_mut().filter(|page| page.id == id) else { return };
        if let Some(playlist) = page.playlist.as_mut() {
            playlist.snapshot_id = Some(snapshot.to_owned());
            playlist.item_count = playlist.item_count.map(|count| count + uris.len() as u32);
        }
        let mut shown = false;
        for track in tracks {
            shown |= page.listing.list.append(track, None);
        }
        if matches!(&self.browser.route, Route::Playlist(open) if open == id) {
            if shown {
                self.show_open_playlist();
            } else {
                self.refresh_playlist_head(id);
            }
        }
    }

    /// A song Tint has on hand, to show it in a list it was added to.
    fn known_track(&self, uri: &str) -> Option<Track> {
        let open = &self.browser.open;
        let lists = [open.songs.as_ref().map(|songs| &songs.list), open.playlist.as_ref().map(|page| &page.listing.list)];
        lists
            .into_iter()
            .flatten()
            .flat_map(|list| list.entries())
            .map(|entry| &entry.track)
            .chain(self.browser.search.songs())
            .find(|track| track.uri == uri)
            .cloned()
    }

    // MARK: Removing

    /// "Remove from this playlist" on a row of the open playlist.
    fn remove_from_open_playlist(&mut self, uri: String) {
        let Some(id) = self.browser.open.playlist.as_ref().map(|page| page.id.clone()) else { return };
        if !self.browser.library.playlist(&id).is_some_and(|playlist| self.browser.library.can_list_items(playlist)) {
            return;
        }
        self.with_editing(Box::new(move |app| app.remove_now(&id, &uri)));
    }

    /// Takes the song out. On its own playlist's page its row closes up first;
    /// refused, it comes back and the label says why.
    fn remove_now(&mut self, id: &str, uri: &str) {
        let Some(playlist) = self.browser.library.playlist(id) else { return };
        let snapshot = playlist.snapshot_id.clone();
        let name = playlist.name.clone();
        let open = self.browser.open.playlist.as_ref().filter(|page| page.id == id);
        let checkpoint = open.map(|page| page.listing.list.checkpoint());
        let copies = open.map_or(1, |page| page.listing.list.entries().iter().filter(|entry| entry.track.uri == uri).count().max(1));
        let row = self.browser.models.playlist_rows.iter().position(|row| row.uri.as_str() == uri);
        if let (Some(_), Some(row), Some(window)) = (&checkpoint, row, self.window.upgrade()) {
            window.global::<PlaylistData>().set_collapsing(row as i32);
            self.browser.editing.collapsing = Some(uri.to_owned());
            let (id, uri) = (id.to_owned(), uri.to_owned());
            self.browser.editing.collapse_timer.start(TimerMode::SingleShot, COLLAPSE, move || with(|app| app.finish_collapse(&id, &uri)));
        } else if checkpoint.is_some() {
            // Not among the rows (filtered out): straight out of the list.
            self.finish_collapse(id, uri);
        }
        let (asked_id, asked_uri) = (id.to_owned(), uri.to_owned());
        let (id, uri) = (id.to_owned(), uri.to_owned());
        ask(self, move |client| client.remove_from_playlist(&asked_id, std::slice::from_ref(&asked_uri), snapshot.as_deref()), move |app, result| match result {
            Ok(snapshot) => {
                let removed = std::slice::from_ref(&uri);
                let changes = app.browser.library.playlist_edited(&id, &snapshot, &[], removed, -(copies as i64));
                if let Some(playlist) = app.browser.open.playlist.as_mut().filter(|page| page.id == id).and_then(|page| page.playlist.as_mut()) {
                    playlist.snapshot_id = Some(snapshot.clone());
                    playlist.item_count = playlist.item_count.map(|count| count.saturating_sub(copies as u32));
                }
                app.show_library(changes);
                if matches!(&app.browser.route, Route::Playlist(open) if *open == id) {
                    app.refresh_playlist_head(&id);
                }
                app.show_liked(removed);
                app.toast(&format!("Removed from {name}"), false);
            }
            Err(error) => {
                // Still closing up: it simply doesn't leave. Gone already: put back.
                if app.browser.editing.collapsing.as_deref() == Some(uri.as_str()) {
                    app.browser.editing.collapsing = None;
                    app.browser.editing.collapse_timer.stop();
                    if let Some(window) = app.window.upgrade() {
                        window.global::<PlaylistData>().set_collapsing(-1);
                    }
                } else if let (Some(checkpoint), Some(page)) = (checkpoint, app.browser.open.playlist.as_mut().filter(|page| page.id == id)) {
                    page.listing.list.restore(checkpoint);
                    if matches!(&app.browser.route, Route::Playlist(open) if *open == id) {
                        app.show_open_playlist();
                    }
                }
                app.toast(&edit_error(&error), true);
            }
        });
    }

    /// The row has closed up: the song leaves the list and the rows are
    /// written again, with no gap left to jump.
    fn finish_collapse(&mut self, id: &str, uri: &str) {
        if self.browser.editing.collapsing.as_deref() == Some(uri) {
            self.browser.editing.collapsing = None;
        }
        let Some(page) = self.browser.open.playlist.as_mut().filter(|page| page.id == id) else { return };
        page.listing.list.remove_uri(uri);
        self.show_open_playlist();
        if let Some(window) = self.window.upgrade() {
            window.global::<PlaylistData>().set_collapsing(-1);
        }
    }

    // MARK: Moving

    /// A row of the open playlist dragged to another place in it. Only in the
    /// playlist's own order, where a row is its list entry.
    fn move_in_open_playlist(&mut self, from: usize, gap: usize) {
        let Some(page) = self.browser.open.playlist.as_ref() else { return };
        let ordered = page.listing.sort == tint_web::TrackSort::Custom && page.listing.filter.is_empty();
        let id = page.id.clone();
        if !ordered || !self.browser.library.playlist(&id).is_some_and(|playlist| self.browser.library.can_list_items(playlist)) {
            return;
        }
        self.with_editing(Box::new(move |app| app.move_now(&id, from, gap)));
    }

    fn move_now(&mut self, id: &str, from: usize, gap: usize) {
        let snapshot = self.browser.library.playlist(id).and_then(|playlist| playlist.snapshot_id.clone());
        let Some(page) = self.browser.open.playlist.as_mut().filter(|page| page.id == id) else { return };
        let checkpoint = page.listing.list.checkpoint();
        let Some(reorder) = page.listing.list.move_entry(from, gap) else { return };
        self.show_open_playlist();
        let (asked_id, id) = (id.to_owned(), id.to_owned());
        ask(self, move |client| client.reorder_playlist(&asked_id, reorder.range_start, reorder.insert_before, snapshot.as_deref()), move |app, result| match result {
            Ok(snapshot) => {
                let changes = app.browser.library.playlist_edited(&id, &snapshot, &[], &[], 0);
                if let Some(playlist) = app.browser.open.playlist.as_mut().filter(|page| page.id == id).and_then(|page| page.playlist.as_mut()) {
                    playlist.snapshot_id = Some(snapshot);
                }
                app.show_library(changes);
            }
            Err(error) => {
                if let Some(page) = app.browser.open.playlist.as_mut().filter(|page| page.id == id) {
                    page.listing.list.restore(checkpoint);
                    if matches!(&app.browser.route, Route::Playlist(open) if *open == id) {
                        app.show_open_playlist();
                    }
                }
                app.toast(&edit_error(&error), true);
            }
        });
    }

    // MARK: Recency

    /// Dates the playing playlist when playing from it starts, or when the
    /// playing context becomes it. Called whenever the song, the context or
    /// the play state changes.
    pub(in crate::app) fn note_playing_context(&mut self) {
        let state = self.player.state();
        let context = state.context_uri.clone().unwrap_or_default();
        let playing = state.is_playing;
        let before = self.browser.editing.playing.replace((context.clone(), playing));
        let started = before.is_none_or(|(was, played)| was != context || !played);
        if !playing || !started {
            return;
        }
        let Some(id) = tint_web::uri::id(&context, tint_web::uri::Kind::Playlist).map(str::to_owned) else { return };
        let (changes, fresh) = self.browser.library.note_used(&id, unix_now());
        if fresh {
            self.browser.save_recents();
        }
        if !changes.is_empty() {
            self.show_library(changes);
        }
    }
}
