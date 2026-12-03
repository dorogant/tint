use std::rc::Rc;
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use std::time::Instant;

use slint::{ComponentHandle, VecModel};
use tint_player::PlayRequest;

use super::{App, with};
use crate::catalog::{self, Kind, Operation, Route, Row};
use crate::catalog_auth::{self, Account};
use crate::vault::Vault;
use crate::{CatalogRow, Library, MainWindow, Page, links};

pub(super) struct Browser {
    account: Option<Account>,
    client: ureq::Agent,
    login: Option<Arc<AtomicBool>>,
    generation: u64,
    route: Route,
    offset: usize,
    next: Option<usize>,
    history: Vec<(Route, usize)>,
    rows: Vec<Row>,
    loaded: bool,
    retry_at: Option<Instant>,
}

impl Browser {
    pub fn new(vault: &Vault) -> Self {
        Self { account: vault.account(), client: catalog_auth::http(), generation: 0, login: None, route: Route::default(), offset: 0,
            next: None, history: vec![], rows: vec![], loaded: false, retry_at: None }
    }
    pub fn cancel_login(&self) { if let Some(cancel) = &self.login { cancel.store(true, Ordering::Release); } }
}

impl App {
    pub(super) fn library_open(&self) -> bool { self.window.upgrade().is_some_and(|window| window.global::<Library>().get_opened()) }

    pub(super) fn bind_library(&self, window: &MainWindow) {
        let panel = window.global::<Library>();
        panel.set_connected(self.browser.account.is_some());
        panel.set_client_id(self.browser.account.as_ref().map(|account| account.client_id.as_str()).unwrap_or_default().into());
        panel.on_dashboard(|| links::open(links::SPOTIFY_DASHBOARD));
        panel.on_show(|open| with(|app| app.open_library(open)));
        panel.on_connect_account(|id| with(|app| app.library_login(id.trim().to_owned())));
        panel.on_forget_account(|| with(|app| app.forget_library()));
        panel.on_search(|query, index| with(|app| {
            let query = query.trim();
            if !query.is_empty() { app.go_to(Route::Search(query.chars().take(250).collect(), Kind::from_index(index)), 0, true); }
        }));
        panel.on_section(|index| with(|app| app.go_to(match index { 1 => Route::Playlists, 2 => Route::Albums, 3 => Route::Recent, 4 => Route::TopArtists, 5 => Route::Pinned, _ => Route::Liked }, 0, true)));
        panel.on_activate(|index| with(|app| {
            let Some(row) = app.browser.rows.get(index as usize).cloned() else { return };
            if row.kind == Kind::Track { app.play_catalog(row); } else { app.go_to(Route::Detail(row), 0, true); }
        }));
        panel.on_play_context(|| with(|app| { if let Route::Detail(row) = app.browser.route.clone() { app.play_catalog(row); } }));
        panel.on_save(|index| with(|app| {
            if let Some(row) = app.browser.rows.get(index as usize).cloned() {
                app.run_catalog(Operation::Save(row, app.browser.route != Route::Liked));
            }
        }));
        panel.on_retry(|| with(|app| app.load_catalog()));
        panel.on_pin(|index| with(|app| app.pin(index)));
        panel.on_back(|| with(|app| {
            if let Some((route, offset)) = app.browser.history.pop() { app.go_to(route, offset, false); }
        }));
        panel.on_more(|| with(|app| { if let Some(offset) = app.browser.next { app.go_to(app.browser.route.clone(), offset, true); } }));
    }

    fn open_library(&mut self, open: bool) {
        let Some(window) = self.window.upgrade() else { return };
        if window.get_page() != Page::Player { return; }
        let panel = window.global::<Library>();
        panel.set_opened(open);
        if open {
            window.set_lyrics_open(false);
            self.sync_lyrics(&window);
            if self.browser.account.is_some() && !self.browser.loaded { self.load_catalog(); }
        } else {
            self.browser.cancel_login();
            self.show_position();
        }
        self.sync_artwork();
        self.pace();
    }

    fn library_login(&mut self, id: String) {
        let Some(window) = self.window.upgrade() else { return };
        let panel = window.global::<Library>();
        if !panel.get_opened() || panel.get_busy() || self.browser.account.is_some() { return; }
        panel.set_busy(true);
        panel.set_notice("Finish connecting in your browser. Return to Now Playing to cancel.".into());
        let client = self.browser.client.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.browser.login = Some(cancel.clone());
        let generation = self.browser.generation;
        self.runtime.spawn_blocking(move || {
            let result = Account::connect(&client, &id, &cancel);
            let _ = slint::invoke_from_event_loop(move || with(|app| {
                if generation != app.browser.generation { return; }
                app.browser.login = None;
                let Some(window) = app.window.upgrade() else { return };
                let panel = window.global::<Library>();
                panel.set_busy(false);
                if cancel.load(Ordering::Acquire) { panel.set_notice("".into()); return; }
                match result {
                    Ok(account) if app.vault.save_account(Some(&account)) => {
                        app.browser.account = Some(account);
                        panel.set_connected(true);
                        app.load_catalog();
                    }
                    Ok(_) => panel.set_notice("Couldn't save the library login securely. Check the Tint data folder and retry.".into()),
                    Err(message) => panel.set_notice(message.into()),
                }
            }));
        });
    }

    pub(super) fn forget_library(&mut self) {
        let Some(window) = self.window.upgrade() else { return };
        let panel = window.global::<Library>();
        if !self.vault.save_account(None) { panel.set_notice("Couldn't remove the saved login. Check the Tint data folder and retry.".into()); return; }
        self.browser.cancel_login();
        let next = self.browser.generation.wrapping_add(1);
        self.browser = Browser::new(&self.vault);
        self.browser.generation = next;
        panel.set_connected(false);
        panel.set_busy(false);
        panel.set_query("".into());
        panel.set_heading("Liked Songs".into());
        panel.set_notice("".into());
        panel.set_rows(Default::default());
        panel.set_has_back(false);
        panel.set_has_next(false);
    }

    fn go_to(&mut self, route: Route, offset: usize, remember: bool) {
        let Some(window) = self.window.upgrade() else { return };
        let panel = window.global::<Library>();
        if !panel.get_opened() || panel.get_busy() { return; }
        if remember && (self.browser.route != route || self.browser.offset != offset) {
            if self.browser.history.len() >= 64 { self.browser.history.remove(0); }
            self.browser.history.push((self.browser.route.clone(), self.browser.offset));
        }
        self.browser.route = route;
        self.browser.offset = offset;
        self.browser.rows.clear();
        self.browser.loaded = false;
        self.browser.next = None;
        panel.set_rows(Default::default());
        panel.set_has_next(false);
        self.load_catalog();
    }

    fn load_catalog(&mut self) {
        if self.browser.route == Route::Pinned {
            let Some(window) = self.window.upgrade() else { return };
            let Some(account) = &self.browser.account else { return };
            let panel = window.global::<Library>();
            panel.set_heading(self.browser.route.title().into());
            panel.set_has_back(!self.browser.history.is_empty());
            panel.set_can_play_context(false);
            panel.set_liked(false);
            self.browser.rows = account.pins.clone();
            self.browser.loaded = true;
            panel.set_notice(if self.browser.rows.is_empty() { "Pin an album, artist, or playlist to find it here." } else { "" }.into());
            self.list_rows(&window);
        } else { self.run_catalog(Operation::Browse(self.browser.route.clone(), self.browser.offset)); }
    }

    fn list_rows(&self, window: &MainWindow) {
        let pins = self.browser.account.as_ref().map(|account| account.pins.as_slice()).unwrap_or_default();
        let rows = self.browser.rows.iter().map(|row| CatalogRow { title: row.title.as_str().into(), detail: row.detail.as_str().into(),
            track: row.kind == Kind::Track, pinned: pins.iter().any(|pin| pin.kind == row.kind && pin.id == row.id) }).collect::<Vec<_>>();
        window.global::<Library>().set_rows(Rc::new(VecModel::from(rows)).into());
    }

    fn pin(&mut self, index: i32) {
        let Some(window) = self.window.upgrade() else { return };
        let panel = window.global::<Library>();
        if panel.get_busy() { return; }
        let Some(row) = self.browser.rows.get(index as usize) else { return };
        let Some(mut updated) = self.browser.account.clone() else { return };
        if let Some(position) = updated.pins.iter().position(|pin| pin.kind == row.kind && pin.id == row.id) { updated.pins.remove(position); }
        else if updated.pins.len() < 64 { updated.pins.push(row.clone()); }
        else { panel.set_notice("Unpin an item before adding another (64 pins).".into()); return; }
        if !self.vault.save_account(Some(&updated)) { panel.set_notice("Couldn't save your pins.".into()); return; }
        self.browser.account = Some(updated);
        if self.browser.route == Route::Pinned { self.load_catalog(); } else { self.list_rows(&window); }
    }

    fn run_catalog(&mut self, operation: Operation) {
        let Some(window) = self.window.upgrade() else { return };
        let panel = window.global::<Library>();
        if !panel.get_opened() || panel.get_busy() { return; }
        let Some(mut account) = self.browser.account.clone() else { return };
        panel.set_heading(self.browser.route.title().into());
        panel.set_has_back(!self.browser.history.is_empty());
        panel.set_liked(self.browser.route == Route::Liked);
        panel.set_can_play_context(matches!(&self.browser.route, Route::Detail(_)));
        panel.set_busy(true);
        panel.set_notice("Working…".into());
        let client = self.browser.client.clone();
        let generation = self.browser.generation;
        let mut retry_at = self.browser.retry_at;
        self.runtime.spawn_blocking(move || {
            let result = catalog::execute(&client, &mut account, &operation, &mut retry_at);
            let _ = slint::invoke_from_event_loop(move || with(|app| {
                if generation != app.browser.generation { return; }
                let Some(window) = app.window.upgrade() else { return };
                let panel = window.global::<Library>();
                panel.set_busy(false);
                app.browser.retry_at = retry_at;
                let persisted = app.browser.account.as_ref().is_some_and(|old| !old.needs_save(&account)) || app.vault.save_account(Some(&account));
                app.browser.account = Some(account);
                match (result, operation) {
                    (Ok(batch), Operation::Browse(..)) => {
                        app.browser.rows = batch.rows;
                        app.browser.next = batch.next;
                        app.browser.loaded = true;
                        panel.set_has_next(batch.next.is_some());
                        app.list_rows(&window);
                        panel.set_notice("".into());
                    }
                    (Ok(_), Operation::Save(_, true)) => panel.set_notice("Saved to Liked Songs.".into()),
                    (Ok(_), Operation::Save(_, false)) => { app.browser.loaded = false; app.load_catalog(); }
                    (Err(message), _) => panel.set_notice(message.into()),
                }
                if !persisted { panel.set_notice("Library credentials couldn't be saved. You may need to reconnect next time.".into()); }
            }));
        });
    }

    fn play_catalog(&mut self, row: Row) {
        let Some(window) = self.window.upgrade() else { return };
        if !self.player.state().is_connected() { window.global::<Library>().set_notice("Reconnect Tint in Spotify's device picker before playing.".into()); return; }
        let uri = row.uri();
        if row.kind == Kind::Track {
            let request = PlayRequest { tracks: Some(vec![uri]), ..Default::default() };
            self.change(|player| player.play(request, None, Instant::now()));
        } else { self.change(|player| player.play_context(&uri, false, Instant::now())); }
        self.open_library(false);
    }
}
