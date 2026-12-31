//! The artists the listener follows.
//!
//! All of them are read when their page is opened, fifty to a request, and are good for an hour.
//! Spotify lists them in no order that would tell from the first fifty whether one has come or
//! gone. An artist's own page says whether they are followed from that list while it is good, and
//! else asks about the one artist, once in a run. A list so long that Tint stopped reading says only
//! who is followed, and never who isn't.
//!
//! A change shows at once and is told to Spotify on the thread that makes the other changes. What
//! was changed here lies over what Spotify said until Spotify has agreed to it. Where its answer was
//! lost, nobody knows, and the next look asks.
//!
//! A sign-in from before Tint could follow anybody doesn't allow it. Spotify asks the listener for
//! that in the browser, for a second sign-in beside the one in use, which goes on as it is. It
//! takes the place of the first once it has come, is the same account's and allows no less.

use super::editing::{Change, unix_now};
use super::{Loaded, Session};
use crate::account::authorize;
use crate::{catalog, connect};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use serde::{Deserialize, Serialize};
use tint_ui::app::State;
use tint_ui::library::order::natural;
use tint_ui::model::{Card, Consent, Loadable};
use tint_ui::navigation::Route;
use tint_ui::words::{fill, t};
use tint_web::uri::{self, Kind};
use tint_web::{Access, ApiError, Cancel, Client, ClientId};

/// How long the list is good for, in seconds.
const GOOD_FOR: f64 = 3600.0;

/// After it couldn't be had, nobody but the listener has it read again for so long, in seconds. The window
/// comes back to the front many times an hour, and each time it would be read from its first page.
const LEFT_ALONE: f64 = 600.0;

/// So many pages of fifty are read and no more, whatever Spotify says comes after them.
const PAGES: usize = 40;

/// How long to wait before Spotify is asked again whose the new sign-in is, where it couldn't say.
const MOMENTS: [Duration; 2] = [Duration::from_millis(500), Duration::from_millis(1500)];

const GIVEN_UP: &str = "Sign-in cancelled.";
const SOMEBODY_ELSE: &str = "The browser is signed in to another Spotify account. Choose the one Tint uses there.";
const NOT_GIVEN: &str = "Spotify didn't give Tint the permission. Nothing was changed.";

/// The list as it is kept for the next run.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Followed {
    /// When it was read, in seconds since 1970. 0 for one that Spotify may not agree with.
    pub at: i64,
    /// Whether it was read to its end. Who isn't in one that wasn't may be followed all the same.
    pub whole: bool,
    pub artists: Vec<Card>,
}

/// An artist who was followed or let go here, and that hasn't been answered.
struct Changed {
    card: Card,
    followed: bool,
    /// Whether they were followed before the first change that hasn't been answered.
    before: bool,
    /// What Spotify agreed to last. None while that is only what it said before.
    agreed: Option<bool>,
    /// Changes that haven't been answered.
    pending: usize,
    /// The answer to one of them never came, and none that says how it is since.
    lost: bool,
}

/// Spotify is asking the listener, in the browser.
struct Browser {
    cover: bool,
    /// Which time that is: what comes of an earlier one is nobody's any more.
    ticket: u64,
    /// Where the browser was sent, for a listener who closed it.
    address: Arc<Mutex<Option<String>>>,
    cancel: Arc<Mutex<Option<Cancel>>>,
}

impl Drop for Browser {
    fn drop(&mut self) {
        if let Some(cancel) = self.cancel.lock().unwrap().take() {
            cancel.cancel();
        }
    }
}

#[derive(Default)]
pub(super) struct Following {
    /// What Spotify listed, with what it has agreed to since. None until it has been read once.
    list: Option<Followed>,
    /// When it was read in this run, on the app clock.
    since: Option<f64>,
    /// When it couldn't be had, on the app clock. None once it was.
    failed: Option<f64>,
    reading: bool,
    /// A change was lost while the list was being read: that may be from before it.
    unsure: bool,
    /// What Spotify agreed to while the list was being read: that may be from before it.
    meanwhile: Vec<(Card, bool)>,
    /// The one changed last at the end.
    changes: Vec<Changed>,
    /// What Spotify said of single artists, or agreed to.
    told: HashMap<String, bool>,
    /// Those it is being asked about.
    asking: HashSet<String>,
    /// Those it wouldn't say it of, and when, on the app clock.
    refused: HashMap<String, f64>,
    /// Who waits for the permission, as they are listed, and whether to follow them. Each once.
    wanted: Vec<(Card, bool)>,
    browser: Option<Browser>,
    tickets: u64,
}

/// Puts an artist into a list of them or takes them out.
fn put(artists: &mut Vec<Card>, card: &Card, followed: bool) {
    match artists.iter().position(|known| known.uri == card.uri) {
        None if followed => artists.push(card.clone()),
        Some(at) if !followed => drop(artists.remove(at)),
        _ => {}
    }
}

impl Following {
    pub(super) fn recalling(list: Option<Followed>) -> Following {
        Following { list, ..Following::default() }
    }

    /// The list isn't old. One from the future is of a clock that was wrong.
    fn is_good(&self, now: f64) -> bool {
        // Two clocks: the computer's can be set, and the app's stands still while it sleeps.
        let dated = self.list.as_ref().is_some_and(|list| (0.0..GOOD_FOR).contains(&((unix_now() - list.at) as f64)));
        dated && self.since.is_none_or(|since| now - since < GOOD_FOR)
    }

    /// Whether the artist at `uri` is followed, as far as anyone knows.
    fn knows(&self, uri: &str, now: f64) -> Option<bool> {
        let changed = self.changes.iter().find(|known| known.card.uri == uri).map(|known| known.followed);
        let listed = || {
            let list = self.list.as_ref().filter(|_| self.is_good(now))?;
            let there = list.artists.iter().any(|card| card.uri == uri);
            (there || list.whole).then_some(there)
        };
        changed.or_else(|| self.told.get(uri).copied()).or_else(listed)
    }

    /// Everybody who is followed, by name. None while they haven't been read.
    pub(super) fn shown(&self) -> Option<Vec<Card>> {
        let mut artists = self.list.as_ref()?.artists.clone();
        for known in &self.changes {
            put(&mut artists, &known.card, known.followed);
        }
        artists.sort_by(|a, b| natural(&a.title, &b.title));
        Some(artists)
    }

    fn change(&mut self, card: Card, followed: bool) {
        // An answer that is on its way is from before this.
        self.asking.remove(&card.uri);
        let before = self.changes.iter().position(|known| known.card.uri == card.uri).map(|at| self.changes.remove(at));
        let (before, agreed, pending, lost) =
            before.map_or((!followed, None, 0, false), |known| (known.before, known.agreed, known.pending, known.lost));
        self.changes.push(Changed { card, followed, before, agreed, pending: pending + 1, lost });
    }

    /// Spotify took the change of `artist`, or refused it, or nobody knows. After the last of several they
    /// are shown as Spotify has them. True where that is a guess, and to be doubted.
    fn answered(&mut self, artist: &str, followed: bool, result: &Result<(), ApiError>, now: f64) -> bool {
        let Some(at) = self.changes.iter().position(|known| known.card.uri == artist) else { return false };
        let known = &mut self.changes[at];
        known.pending -= 1;
        match result {
            Ok(()) => (known.agreed, known.lost) = (Some(followed), false),
            // It may have come to Spotify all the same.
            Err(ApiError::Network(_)) => known.lost = true,
            Err(_) => {}
        }
        if known.pending > 0 {
            return false;
        }
        let Changed { card, before, agreed, lost, .. } = self.changes.remove(at);
        let Some(followed) = agreed else {
            // The list it was known from may have grown old since.
            if self.knows(&card.uri, now).is_none() {
                self.told.insert(card.uri, before);
            }
            return lost;
        };
        self.told.insert(card.uri.clone(), followed);
        if let Some(list) = &mut self.list {
            put(&mut list.artists, &card, followed);
        }
        if self.reading {
            self.meanwhile.push((card, followed));
        }
        lost
    }

    /// The list has come.
    fn read(&mut self, mut list: Followed, now: f64) {
        for (card, followed) in self.meanwhile.drain(..) {
            put(&mut list.artists, &card, followed);
        }
        // It is later than any single answer, and a whole one knows of everybody.
        let says = |artist: &str| list.whole || list.artists.iter().any(|card| card.uri == artist);
        self.told.retain(|artist, _| !says(artist));
        self.asking.retain(|artist| !says(artist));
        if self.unsure {
            list.at = 0;
        }
        (self.list, self.since, self.failed) = (Some(list), Some(now), None);
    }

    /// Whatever the list says, it is read again the next time it is looked at.
    fn doubt(&mut self) {
        if let Some(list) = &mut self.list {
            list.at = 0;
        }
    }

    /// Nor does anybody know how it is with `artist`.
    fn doubt_of(&mut self, artist: &str) {
        self.doubt();
        self.told.remove(artist);
        self.refused.remove(artist);
        self.unsure |= self.reading;
    }
}

/// All pages of the list, one after the other: each says where the next one begins. It is given up, and not
/// whole, where that leads to nobody new, as it does in a circle, or on and on.
fn read(client: &Client) -> Result<Followed, ApiError> {
    let (mut artists, mut met, mut after): (Vec<Card>, HashSet<String>, Option<String>) = Default::default();
    let mut whole = false;
    for _ in 0..PAGES {
        let page = client.followed_artists(after.as_deref())?;
        let before = artists.len();
        artists.extend(page.artists.iter().filter(|artist| met.insert(artist.uri.clone())).map(catalog::portrait));
        whole = page.after.is_none();
        if whole || artists.len() == before {
            break;
        }
        after = page.after;
    }
    Ok(Followed { at: unix_now(), whole, artists })
}

impl Session {
    /// The page of followed artists is in front. `again`: the listener wants them read, however new they are.
    pub(super) fn open_artists(&mut self, state: &mut State, again: bool) {
        let following = &mut self.following;
        let rests = following.is_good(state.now) || following.failed.is_some_and(|at| state.now - at < LEFT_ALONE);
        if following.reading || !state.visible || !again && rests {
            return;
        }
        (following.reading, following.unsure) = (true, false);
        following.meanwhile.clear();
        if state.library.artists.ready().is_none() {
            state.library.artists = Loadable::Loading;
        }
        let client = self.followers.clone();
        self.run(move |_| Loaded::Followed(read(&client)));
    }

    /// The listener asked for the whole library again. This list is read once it is looked at, and so is what
    /// was said of single artists.
    pub(super) fn doubt_artists(&mut self, state: &mut State) {
        self.following.doubt();
        self.following.told.clear();
        self.following.refused.clear();
        self.following.failed = None;
        match state.nav.current().clone() {
            Route::Artists => self.open_artists(state, true),
            Route::Artist(id) => self.look_at_artist(state, &id, true),
            _ => {}
        }
    }

    pub(super) fn artists_read(&mut self, state: &mut State, artists: Result<Followed, ApiError>) {
        self.following.reading = false;
        match artists {
            Ok(artists) => {
                self.following.read(artists, state.now);
                self.keep_artists();
            }
            Err(error) => {
                self.heard(&error);
                self.following.failed = Some(state.now);
                // Old ones say more than why there are no new ones.
                if self.following.list.is_none() {
                    state.library.artists = Loadable::Failed(connect::message(&error));
                }
            }
        }
        self.show_artists(state);
    }

    /// Keeps the list for the next run. While Spotify hasn't agreed to all that is in it, it is kept as an old
    /// one: Tint may be closed before the answer.
    fn keep_artists(&self) {
        let (Some(answers), Some(list), Some(artists)) = (&self.answers, &self.following.list, self.following.shown()) else { return };
        let at = if self.following.changes.is_empty() { list.at } else { 0 };
        answers.set_followed(&Followed { at, whole: list.whole, artists });
    }

    /// Shows what is known now, on the page of all of them and on each artist's that has said.
    fn show_artists(&mut self, state: &mut State) {
        if let Some(artists) = self.following.shown() {
            state.library.artists = Loadable::Ready(artists);
        }
        let open = if let Route::Artist(id) = state.nav.current() { Some(uri::uri(Kind::Artist, id)) } else { None };
        let known: Vec<String> = state.library.following.keys().cloned().chain(open).collect();
        for artist in known {
            self.show_followed(state, &artist);
        }
    }

    /// Says on the artist's page whether they are followed. False where nobody knows.
    fn show_followed(&self, state: &mut State, artist: &str) -> bool {
        let Some(followed) = self.following.knows(artist, state.now) else { return false };
        state.library.following.insert(artist.to_owned(), followed);
        true
    }

    /// An artist's page is in front: finds out whether they are followed. `opened`: the listener has just opened
    /// it, which is asking again. The window alone comes back many times an hour.
    pub(super) fn look_at_artist(&mut self, state: &mut State, id: &str, opened: bool) {
        let artist = uri::uri(Kind::Artist, id);
        let rests = !opened && self.following.refused.get(&artist).is_some_and(|at| state.now - at < LEFT_ALONE);
        if self.show_followed(state, &artist) || !state.visible || rests || !self.following.asking.insert(artist.clone()) {
            return;
        }
        let client = self.followers.clone();
        self.run(move |_| {
            let answer = client.library_contains(std::slice::from_ref(&artist));
            // An answer that says nothing of them isn't a no.
            let said = answer.and_then(|answer| answer.first().map(|(_, followed)| *followed).ok_or_else(|| ApiError::Decode("no answer about the artist".into())));
            Loaded::Follows(artist, said)
        });
    }

    /// Spotify said whether the listener follows `artist`. If it wouldn't, their page has no button for it until
    /// it is opened again, or is still open ten minutes later as the window comes back.
    pub(super) fn follows(&mut self, state: &mut State, artist: &str, followed: Result<bool, ApiError>) -> bool {
        // They were followed or let go here since, or all of them have been read.
        if !self.following.asking.remove(artist) {
            return false;
        }
        match followed {
            Ok(followed) => _ = self.following.told.insert(artist.to_owned(), followed),
            Err(error) => {
                self.heard(&error);
                self.following.refused.insert(artist.to_owned(), state.now);
                return false;
            }
        }
        self.show_followed(state, artist)
    }

    pub(super) fn follow_artist(&mut self, state: &mut State, artist: &str, followed: bool) {
        // Pressed twice before the first was drawn, or in a window that is behind.
        if state.library.following.get(artist) != Some(&!followed) {
            return;
        }
        let Some(card) = tint_ui::library::listed(state, artist) else { return };
        if self.client.has_following_permission() {
            return self.follow_now(state, card, followed);
        }
        // Spotify would refuse it.
        let asking = self.following.browser.is_some();
        state.library.consent = Some(Consent { artist: artist.to_owned(), followed, asking });
        self.following.wanted.retain(|(waiting, _)| waiting.uri != card.uri);
        self.following.wanted.push((card, followed));
    }

    fn follow_now(&mut self, state: &mut State, card: Card, followed: bool) {
        let uri = card.uri.clone();
        self.following.change(Card { subtitle: None, ..card }, followed);
        self.show_artists(state);
        self.keep_artists();
        let said = fill(if followed { "Added to %@" } else { "Removed from %@" }, &[t("Artists")]);
        self.edits.send(Change::Artist { uri, followed }, Some(said), Default::default());
    }

    /// What Spotify made of it. `said` is for when it went well.
    pub(super) fn artist_followed(&mut self, state: &mut State, artist: &str, followed: bool, result: Result<(), ApiError>, said: Option<String>) {
        let lost = self.following.answered(artist, followed, &result, state.now);
        self.show_artists(state);
        if lost {
            self.following.doubt_of(artist);
        }
        self.keep_artists();
        match result {
            Ok(()) => state.say(said.unwrap_or_default(), false),
            Err(error) => {
                self.heard(&error);
                state.say(format!("The artists you follow weren't changed. {}", connect::message(&error)), true);
            }
        }
    }

    // MARK: The permission

    /// Has Spotify ask the listener whether Tint may change whom they follow, where `browse` shows it. False
    /// gives that up. The sign-in in use goes on, whatever comes of it.
    pub fn allow(&mut self, state: &mut State, on: bool, browse: impl Fn(&str) -> bool + Send + 'static) {
        if self.following.browser.as_ref().is_some_and(|browser| browser.cover) {
            return;
        }
        if !on {
            (self.following.browser, state.library.consent) = (None, None);
            self.following.wanted.clear();
            return;
        }
        let Some(consent) = &mut state.library.consent else { return };
        consent.asking = self.request_permission(false, browse);
    }

    pub(super) fn cancel_cover_permission(&mut self) {
        self.following.browser.take_if(|browser| browser.cover);
    }

    pub(super) fn request_permission(&mut self, cover: bool, browse: impl Fn(&str) -> bool + Send + 'static) -> bool {
        if let Some(browser) = &self.following.browser {
            if browser.cover != cover {
                return false;
            }
            // The browser was closed, or is behind something: the same page once more.
            if let Some(address) = browser.address.lock().unwrap().clone() {
                thread::spawn(move || browse(&address));
            }
            return true;
        }
        // Through the developer app of the sign-in there is, or it couldn't take its place.
        let Some(id) = self.client.tokens().client_id().as_deref().and_then(ClientId::parse) else { return false };
        self.following.tickets += 1;
        let ticket = self.following.tickets;
        let (address, cancel) = (Arc::new(Mutex::new(None)), Arc::new(Mutex::new(None)));
        self.following.browser = Some(Browser { cover, ticket, address: address.clone(), cancel: cancel.clone() });
        let account = self.library.profile().map(|profile| profile.id.clone());
        let access = if cover || self.client.tokens().has_covers() { Access::WithCovers } else { Access::Everything };
        self.run(move |client| {
            let open = |page: &str| {
                *address.lock().unwrap() = Some(page.to_owned());
                browse(page)
            };
            Loaded::Allowed(ticket, ask(client, account, &id, access, &cancel, open))
        });
        true
    }

    /// The listener let Tint do it, or didn't.
    pub(super) fn allowed(&mut self, state: &mut State, ticket: u64, answer: Result<(), String>) -> bool {
        let Some(browser) = self.following.browser.take_if(|browser| browser.ticket == ticket) else { return false };
        if browser.cover {
            return self.cover_allowed(state, answer);
        }
        // A token that was got since may allow less than the sign-in did.
        let allows = self.client.has_following_permission();
        if let Err(words) = answer.and_then(|()| if allows { Ok(()) } else { Err(NOT_GIVEN.into()) }) {
            // The note stays, to try again from, unless its page was left meanwhile. It is for one artist, and no more
            // wait for it than that one.
            let open = if let Route::Artist(id) = state.nav.current() { Some(uri::uri(Kind::Artist, id)) } else { None };
            match &mut state.library.consent {
                Some(consent) if open.as_ref() == Some(&consent.artist) => {
                    consent.asking = false;
                    self.following.wanted.retain(|(card, _)| card.uri == consent.artist);
                }
                _ => self.forget_consent(state),
            }
            state.say(words, true);
            return true;
        }
        state.library.consent = None;
        for (card, followed) in std::mem::take(&mut self.following.wanted) {
            // They may have been followed on a phone meanwhile, and the list read since.
            if state.library.following.get(&card.uri) != Some(&followed) {
                self.follow_now(state, card, followed);
            }
        }
        true
    }

    /// The page the note stood on is left. One that Spotify is asking for goes on.
    pub(super) fn forget_consent(&mut self, state: &mut State) {
        if self.following.browser.is_none() {
            self.following.wanted.clear();
            state.library.consent = None;
        }
    }
}

/// Whose sign-in it is. What passes in a moment is waited out: the listener has just been to the browser for it. A
/// short wait that Spotify asks for the client keeps by itself, twice, and a long one is no moment.
fn whose(client: &Client) -> Result<String, String> {
    let mut moments = MOMENTS.into_iter();
    loop {
        let error = match client.me() {
            Ok(profile) => return Ok(profile.id),
            Err(error) => error,
        };
        let passes = matches!(error, ApiError::Network(_) | ApiError::Http { status: 500.., .. } | ApiError::Token { status: 500.., .. });
        match moments.next().filter(|_| passes) {
            Some(moment) => thread::sleep(moment),
            None => return Err(connect::message(&error)),
        }
    }
}

/// Signs in once more beside `client`, which then goes on with that. `account` is whose it is, if that is known.
fn ask(client: &Client, account: Option<String>, id: &ClientId, access: Access,
       cancel: &Arc<Mutex<Option<Cancel>>>, open: impl FnOnce(&str) -> bool) -> Result<(), String> {
    let tokens = client.tokens().another();
    let new = authorize(tokens.clone(), id, access, cancel, open)?;
    // It takes the place of a sign-in that plays and edits, and must do both still.
    let gives = || {
        let old = client.tokens();
        let less = old.has_playback_controls() && !tokens.has_playback_controls() || old.has_playlist_editing() && !tokens.has_playlist_editing();
        let covers = access != Access::WithCovers || tokens.has_covers();
        if tokens.has_following() && covers && !less { Ok(()) } else { Err(NOT_GIVEN.to_owned()) }
    };
    gives()?;
    let account = account.map_or_else(|| whose(client), Ok)?;
    if whose(&new)? != account {
        return Err(SOMEBODY_ELSE.into());
    }
    // That may have taken a new token, and with it what the sign-in allows.
    gives()?;
    // The listener thought better of it, or has signed out.
    if Arc::strong_count(cancel) == 1 || !client.tokens().go_on_with(&tokens) {
        return Err(GIVEN_UP.into());
    }
    Ok(())
}
