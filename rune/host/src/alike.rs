//! Who else the listeners of an artist play. Spotify keeps that from an app like this one, so it is
//! asked of ListenBrainz, where people publish what they listen to. That one goes by the IDs of
//! MusicBrainz, its sister. Wikidata has them beside Spotify's and answers within a second, and
//! MusicBrainz, which knows more artists but is often too busy to answer, is asked for what Wikidata
//! lacks. Nobody is looked for by name: others have the same one.

use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use url::{Position, Url};

const MAX_RESPONSE: u64 = 2 * 1024 * 1024;
const PATIENCE: Duration = Duration::from_secs(20);
/// Those played with the first one most often, of a hundred that ListenBrainz names.
const ARTISTS: usize = 30;
/// Wikidata takes up to a fifth of a second for each artist nobody asked about lately, 9 to 18 s for all the
/// hundred on 2026-12-27, and turns away whoever keeps it busy for more than a minute in one. So it is asked about
/// as many as a row shows at once, and then about so many at a time until there are enough.
const FIRST: usize = 12;
const MORE: usize = 24;
/// With fewer MusicBrainz is asked too. Of the first fifty Wikidata knew between 29 and all, for the five
/// artists that were tried on 2026-12-27.
const ENOUGH: usize = 10;
/// As many as Spotify tells about in one answer. A few artists have more than one page there.
const PAGES: usize = 50;
/// MusicBrainz answers one question a second, and says to most, on 2026-12-27, that it is busy, which
/// takes it three seconds. Another artist's page waits as long as this one is asked about.
const REST: Duration = Duration::from_millis(1100);
const TRIES: usize = 5;
const LONGEST_REST: u64 = 10;
/// How long Wikidata is left alone when it turns Tint away, in seconds: as long as it says, within these.
/// It says 1000, and shuts out whoever asks on.
const SHORTEST_QUIET: u64 = 60;
const LONGEST_QUIET: u64 = 24 * 60 * 60;
/// How ListenBrainz has worked it out. Of the ways it offers this is the one its own pages show.
const WAY: &str = "session_based_days_7500_session_300_contribution_5_threshold_10_limit_100_filter_True_skip_30";
const PAGE: &str = "https://open.spotify.com/artist/";

#[derive(Clone)]
pub struct Source {
    agent: ureq::Agent,
    wikidata: Url,
    musicbrainz: Url,
    listenbrainz: Url,
    rest: Duration,
    /// Who said to be left alone, by their address, and until when.
    quiet: Arc<Mutex<HashMap<String, Instant>>>,
}

/// One of them didn't answer. Which one is of no matter to the listener.
#[derive(Debug, PartialEq)]
pub struct Unavailable;

impl Source {
    pub fn brainz() -> Source {
        let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
        let config = ureq::Agent::config_builder().tls_config(tls).https_only(true).max_redirects(0).http_status_as_error(false).timeout_global(Some(PATIENCE));
        Source {
            agent: config.build().into(),
            wikidata: Url::parse("https://query.wikidata.org/sparql").unwrap(),
            musicbrainz: Url::parse("https://musicbrainz.org/ws/2/url").unwrap(),
            listenbrainz: Url::parse("https://labs.api.listenbrainz.org/similar-artists/json").unwrap(),
            rest: REST,
            quiet: Arc::default(),
        }
    }

    #[cfg(test)]
    pub fn local(port: u16) -> Source {
        let config = ureq::Agent::config_builder().proxy(None).max_redirects(0).http_status_as_error(false);
        let at = |path: &str| Url::parse(&format!("http://127.0.0.1:{port}{path}")).unwrap();
        let (wikidata, musicbrainz, listenbrainz) = (at("/sparql"), at("/ws/2/url"), at("/similar-artists/json"));
        Source { agent: config.build().into(), wikidata, musicbrainz, listenbrainz, rest: Duration::ZERO, quiet: Arc::default() }
    }

    /// Those most like the artist whose ID on Spotify is `artist`, the likest first, each as the IDs of
    /// their pages there. Nobody, where the artist or whom they are played with isn't known.
    /// It takes some seconds, and `first` is told the first of them on the way.
    pub fn of(&self, artist: &str, first: impl FnOnce(Vec<Vec<String>>)) -> Result<Vec<Vec<String>>, Unavailable> {
        let Some(own) = self.whose(artist)? else { return Ok(Vec::new()) };
        let mut like = self.listenbrainz.clone();
        like.query_pairs_mut().append_pair("artist_mbids", &own).append_pair("algorithm", WAY);
        let Answer::Here(like) = self.ask::<Vec<Like>>(&like)? else { return Err(Unavailable) };
        if like.is_empty() {
            return Ok(Vec::new());
        }
        let ids: Vec<&str> = like.iter().map(|artist| artist.artist_mbid.as_str()).collect();
        let (row, rest) = ids.split_at(ids.len().min(FIRST));
        let mut pages = self.wikidata_pages(row);
        if !pages.is_empty() && !rest.is_empty() {
            first(in_order(&ids, &pages));
        }
        for more in rest.chunks(MORE) {
            if in_order(&ids, &pages).len() == ARTISTS {
                break;
            }
            pages.extend(self.wikidata_pages(more));
        }
        let (known, lacks): (Vec<&str>, Vec<&str>) = ids.iter().partition(|id| pages.iter().any(|page| page.artist == **id));
        if known.len() < ENOUGH && !lacks.is_empty() {
            match self.musicbrainz_pages(&lacks[..lacks.len().min(ARTISTS)]) {
                Ok(more) => pages.extend(more),
                Err(Unavailable) if pages.is_empty() => return Err(Unavailable),
                Err(Unavailable) => {}
            }
        }
        Ok(in_order(&ids, &pages))
    }

    /// The ID at MusicBrainz of the artist with this one on Spotify.
    fn whose(&self, artist: &str) -> Result<Option<String>, Unavailable> {
        let known = self.ask_wikidata(&format!(r#"SELECT DISTINCT ?artist WHERE {{ ?item wdt:P1902 "{artist}"; wdt:P434 ?artist }}"#));
        if let Some(row) = known.into_iter().next() {
            return Ok(Some(row.artist.value));
        }
        let mut page = self.musicbrainz.clone();
        page.query_pairs_mut().append_pair("resource", &format!("{PAGE}{artist}")).append_pair("inc", "artist-rels").append_pair("fmt", "json");
        let known = self.ask_musicbrainz::<Known>(&page)?;
        Ok(known.and_then(|page| page.relations.into_iter().find_map(|relation| relation.artist)).map(|artist| artist.id))
    }

    fn wikidata_pages(&self, artists: &[&str]) -> Vec<Page> {
        let artists: String = artists.iter().map(|id| format!(r#""{id}" "#)).collect();
        let rows = self.ask_wikidata(&format!("SELECT DISTINCT ?artist ?page WHERE {{ VALUES ?artist {{ {artists}}} ?item wdt:P434 ?artist; wdt:P1902 ?page }}"));
        rows.into_iter().filter_map(|row| Some(Page { artist: row.artist.value, spotify: spotify_id(&row.page?.value)? })).collect()
    }

    fn musicbrainz_pages(&self, artists: &[&str]) -> Result<Vec<Page>, Unavailable> {
        let query = format!("targetid:({}) AND url:*open.spotify.com*", artists.join(" OR "));
        let mut search = self.musicbrainz.clone();
        search.query_pairs_mut().append_pair("query", &query).append_pair("limit", "100").append_pair("fmt", "json");
        let found = self.ask_musicbrainz::<Found>(&search)?.ok_or(Unavailable)?;
        let pages = found.urls.into_iter().filter_map(|address| {
            // Songs and albums have addresses there too.
            let spotify = spotify_id(address.resource.strip_prefix(PAGE)?)?;
            Some(address.relations.into_iter().flat_map(|list| list.relations).filter_map(|relation| relation.artist).map(move |artist| Page { artist: artist.id, spotify: spotify.clone() }))
        });
        Ok(pages.flatten().collect())
    }

    /// Nothing where it doesn't answer: MusicBrainz is asked then.
    fn ask_wikidata(&self, query: &str) -> Vec<Row> {
        let mut url = self.wikidata.clone();
        url.query_pairs_mut().append_pair("format", "json").append_pair("query", query);
        match self.ask::<Rows>(&url) {
            Ok(Answer::Here(rows)) => rows.results.bindings,
            Ok(Answer::Busy(seconds)) => {
                self.leave_alone(&url, seconds.max(SHORTEST_QUIET));
                Vec::new()
            }
            Ok(Answer::Nothing) | Err(Unavailable) => Vec::new(),
        }
    }

    /// Asks until it isn't busy, with a rest before each question. None for what it doesn't know.
    fn ask_musicbrainz<Data: DeserializeOwned>(&self, url: &Url) -> Result<Option<Data>, Unavailable> {
        let mut rest = self.rest;
        for _ in 0..TRIES {
            thread::sleep(rest);
            match self.ask(url)? {
                Answer::Here(data) => return Ok(Some(data)),
                Answer::Nothing => return Ok(None),
                Answer::Busy(seconds) if seconds > LONGEST_REST => return Err(Unavailable),
                Answer::Busy(seconds) => rest = self.rest.max(Duration::from_secs(seconds)),
            }
        }
        Err(Unavailable)
    }

    fn leave_alone(&self, url: &Url, seconds: u64) {
        let until = Instant::now() + Duration::from_secs(seconds.min(LONGEST_QUIET));
        self.quiet.lock().unwrap().insert(url[..Position::AfterPath].to_owned(), until);
    }

    fn ask<Data: DeserializeOwned>(&self, url: &Url) -> Result<Answer<Data>, Unavailable> {
        if self.quiet.lock().unwrap().get(&url[..Position::AfterPath]).is_some_and(|until| Instant::now() < *until) {
            return Err(Unavailable);
        }
        let request = self.agent.get(url.as_str()).header("User-Agent", crate::lyrics::NAME).header("Accept", "application/json");
        let mut response = request.call().map_err(|_| Unavailable)?;
        match response.status().as_u16() {
            200 => {
                let body = response.body_mut().with_config().limit(MAX_RESPONSE).read_to_vec().map_err(|_| Unavailable)?;
                serde_json::from_slice(&body).map(Answer::Here).map_err(|_| Unavailable)
            }
            404 => Ok(Answer::Nothing),
            429 | 503 => {
                let seconds = response.headers().get("Retry-After").and_then(|header| header.to_str().ok()?.trim().parse().ok()).unwrap_or(0);
                self.leave_alone(url, seconds);
                Ok(Answer::Busy(seconds))
            }
            _ => Err(Unavailable),
        }
    }
}

enum Answer<Data> {
    Here(Data),
    Nothing,
    /// For so many seconds.
    Busy(u64),
}

/// An artist by their ID at MusicBrainz, and one of the IDs they have on Spotify.
struct Page {
    artist: String,
    spotify: String,
}

/// What is known of these artists' pages on Spotify, for as many of them as are wanted.
fn in_order(ids: &[&str], pages: &[Page]) -> Vec<Vec<String>> {
    let mut room = PAGES;
    let pages = ids.iter().map(|id| {
        let pages: Vec<String> = pages.iter().filter(|page| page.artist == *id).map(|page| page.spotify.clone()).take(room).collect();
        room -= pages.len();
        pages
    });
    pages.filter(|pages| !pages.is_empty()).take(ARTISTS).collect()
}

fn spotify_id(id: &str) -> Option<String> {
    (!id.is_empty() && id.bytes().all(|letter| letter.is_ascii_alphanumeric())).then(|| id.to_owned())
}

#[derive(Deserialize)]
struct Rows {
    results: Bindings,
}

#[derive(Deserialize)]
struct Bindings {
    bindings: Vec<Row>,
}

#[derive(Deserialize)]
struct Row {
    artist: Value,
    page: Option<Value>,
}

#[derive(Deserialize)]
struct Value {
    value: String,
}

/// A page on the web as MusicBrainz knows it, and whose it is.
#[derive(Deserialize)]
struct Known {
    relations: Vec<Relation>,
}

#[derive(Deserialize)]
struct Relation {
    artist: Option<Named>,
}

#[derive(Deserialize)]
struct Named {
    id: String,
}

#[derive(Deserialize)]
struct Like {
    artist_mbid: String,
}

#[derive(Deserialize)]
struct Found {
    urls: Vec<Address>,
}

/// The same as `Known`, as its search writes it.
#[derive(Deserialize)]
struct Address {
    resource: String,
    #[serde(rename = "relation-list", default)]
    relations: Vec<Known>,
}
