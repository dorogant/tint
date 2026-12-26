//! Which page the window shows and what Back returns to. Each service keeps its
//! own pages; Now Playing and Lyrics lie over them.

use crate::model::Library;
use std::collections::VecDeque;

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Route {
    #[default]
    Home,
    Search,
    Songs,
    Albums,
    /// Everybody the listener follows.
    Artists,
    Stats,
    Playlist(String),
    Album(String),
    Artist(String),
    /// Everything this artist put out.
    Releases(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Surface {
    #[default]
    Library,
    NowPlaying,
    Lyrics,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Service {
    #[default]
    Spotify,
    YouTubeMusic,
}

impl Service {
    /// What this service's addresses begin with: `spotify:album:…`, `ytmusic:album:…`.
    pub fn scheme(self) -> &'static str {
        match self {
            Service::Spotify => "spotify",
            Service::YouTubeMusic => "ytmusic",
        }
    }
}

impl Route {
    /// The address of the playlist, album or artist this page shows, on `service`.
    pub fn uri(&self, service: Service) -> Option<String> {
        let (kind, id) = match self {
            Route::Playlist(id) => ("playlist", id),
            Route::Album(id) => ("album", id),
            Route::Artist(id) => ("artist", id),
            _ => return None,
        };
        Some(format!("{}:{kind}:{id}", service.scheme()))
    }

    /// The address of the list this page is made from: an artist's releases come with the artist.
    pub fn source(&self, service: Service) -> Option<String> {
        match self {
            Route::Songs => Some(Library::SONGS.to_owned()),
            Route::Releases(id) => Some(format!("{}:artist:{id}", service.scheme())),
            _ => self.uri(service),
        }
    }

    /// The page for an address, and the service it belongs to. Songs and
    /// anything malformed have no page.
    pub fn of(uri: &str) -> Option<(Service, Route)> {
        let mut parts = uri.split(':');
        let service = match parts.next() {
            Some("spotify") => Service::Spotify,
            Some("ytmusic") => Service::YouTubeMusic,
            _ => return None,
        };
        let kind = parts.next();
        let id = parts.next().filter(|id| !id.is_empty())?;
        if parts.next().is_some() {
            return None;
        }
        let route = match kind {
            Some("artist") => Route::Artist(id.into()),
            Some("album") => Route::Album(id.into()),
            Some("playlist") => Route::Playlist(id.into()),
            _ => return None,
        };
        Some((service, route))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Arrival {
    #[default]
    Fresh,
    Instant,
}

#[derive(Default)]
struct Stack {
    root: Route,
    links: Vec<Route>,
}

#[derive(Default)]
struct History {
    stack: Stack,
    earlier: VecDeque<Stack>,
}

#[derive(Default)]
pub struct Navigator {
    surface: Surface,
    trail: Vec<Surface>,
    controls_hidden: bool,
    service: Service,
    spotify: History,
    youtube: History,
    arrival: Arrival,
    search_focus_request: u64,
}

impl Navigator {
    fn history(&self) -> &History {
        match self.service {
            Service::Spotify => &self.spotify,
            Service::YouTubeMusic => &self.youtube,
        }
    }

    fn history_mut(&mut self) -> &mut History {
        match self.service {
            Service::Spotify => &mut self.spotify,
            Service::YouTubeMusic => &mut self.youtube,
        }
    }

    pub fn service(&self) -> Service {
        self.service
    }

    pub fn show_service(&mut self, service: Service) {
        if self.service != service {
            self.arrival = Arrival::Instant;
            self.service = service;
        }
    }

    pub fn web_library(&self) -> bool {
        self.service == Service::YouTubeMusic && self.surface == Surface::Library
    }

    pub fn surface(&self) -> Surface {
        self.surface
    }

    pub fn show(&mut self, surface: Surface) {
        if self.surface == surface {
            return;
        }
        self.controls_hidden = false;
        if let Some(index) = self.trail.iter().position(|previous| *previous == surface) {
            self.trail.truncate(index);
        } else {
            self.trail.push(self.surface);
        }
        self.surface = surface;
    }

    pub fn controls_hidden(&self) -> bool {
        self.controls_hidden
    }

    pub fn set_controls_hidden(&mut self, hidden: bool) {
        self.controls_hidden = hidden && self.surface != Surface::Library;
    }

    pub fn arrival(&self) -> Arrival {
        self.arrival
    }

    /// The page showing counts as one the listener was at already. What they
    /// choose next, this same page included, is told from it by its fresh arrival.
    pub(crate) fn rest(&mut self) {
        self.arrival = Arrival::Instant;
    }

    pub fn current(&self) -> &Route {
        let stack = &self.history().stack;
        stack.links.last().unwrap_or(&stack.root)
    }

    pub fn section(&self) -> &Route {
        let stack = &self.history().stack;
        if stack.links.contains(&Route::Search) { &Route::Search } else { &stack.root }
    }

    /// Where Back leads from the player and from the words, which lie over the library: to the other
    /// of the two, if this one was opened from there. The library's own pages are gone back
    /// through one by one.
    pub fn beneath(&self) -> Option<Surface> {
        (self.surface != Surface::Library).then(|| self.trail.last().copied().unwrap_or_default())
    }

    pub fn can_go_back(&self) -> bool {
        let history = self.history();
        self.surface != Surface::Library || !history.stack.links.is_empty() || !history.earlier.is_empty()
    }

    pub fn select(&mut self, route: Route) {
        self.show(Surface::Library);
        if route == Route::Search {
            self.show_search();
            self.search_focus_request += 1;
            return;
        }
        self.arrival = Arrival::Fresh;
        let history = self.history_mut();
        if history.stack.root == route && history.stack.links.is_empty() {
            return;
        }
        let previous = std::mem::replace(&mut history.stack, Stack { root: route, links: Vec::new() });
        history.earlier.push_back(previous);
        if history.earlier.len() > 32 {
            history.earlier.pop_front();
        }
    }

    pub fn push(&mut self, route: Route) {
        self.show(Surface::Library);
        self.arrival = Arrival::Fresh;
        if self.current() != &route {
            let links = &mut self.history_mut().stack.links;
            links.push(route);
            if links.len() > 63 {
                links.remove(0);
            }
        }
    }

    pub fn back(&mut self) {
        if let Some(beneath) = self.beneath() {
            self.show(beneath);
            return;
        }
        self.arrival = Arrival::Instant;
        let history = self.history_mut();
        if history.stack.links.pop().is_none() && let Some(previous) = history.earlier.pop_back() {
            history.stack = previous;
        }
    }

    pub fn search_focus_request(&self) -> u64 {
        self.search_focus_request
    }

    pub fn show_search(&mut self) {
        self.show(Surface::Library);
        if self.current() == &Route::Search {
            return;
        }
        self.arrival = Arrival::Instant;
        let links = &mut self.history_mut().stack.links;
        if let Some(index) = links.iter().rposition(|route| *route == Route::Search) {
            links.truncate(index + 1);
        } else {
            links.push(Route::Search);
        }
    }

    pub fn close_search(&mut self) {
        if self.current() == &Route::Search {
            self.arrival = Arrival::Instant;
            self.history_mut().stack.links.pop();
        }
    }

    /// Follows a link to a playlist, album or artist, in the library it belongs to.
    pub fn open(&mut self, uri: &str) -> bool {
        let Some((service, route)) = Route::of(uri) else { return false };
        self.show_service(service);
        self.push(route);
        true
    }

    /// Picks a playlist, album or artist as the sidebar does: a fresh stack with it at the root.
    pub fn select_uri(&mut self, uri: &str) -> bool {
        let Some((service, route)) = Route::of(uri) else { return false };
        self.show_service(service);
        self.select(route);
        true
    }
}
