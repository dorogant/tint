//! Who else an artist's listeners play: whom it takes to find that out, what is made of their
//! answers, and that the page is whole without them.

use super::kept::Runs;
use super::*;
use std::sync::atomic::Ordering::SeqCst;

pub(super) const WIKIDATA: &str = "/sparql";
pub(super) const MUSICBRAINZ: &str = "/ws/2/url";
pub(super) const LISTENBRAINZ: &str = "/similar-artists/json";

/// An address on the web and whose it is, as MusicBrainz's search has it.
fn address(at: &str, whose: &str) -> String {
    format!(r#"{{"resource":"{at}","relation-list":[{{"relations":[{{"type":"free streaming","artist":{{"id":"mb-{whose}","name":"{whose}"}}}}]}}]}}"#)
}

fn page_of(name: &str) -> String {
    format!("https://open.spotify.com/artist/{}", id(name))
}

fn on_spotify(page: &str, whose: &str) -> String {
    address(&page_of(page), whose)
}

/// MusicBrainz and ListenBrainz for whoever listens to Air: Zero 7 most of all, then somebody who isn't on Spotify,
/// Tricky, who has two pages there, one of them without a picture, and Air once more under another name.
fn known(request: &Request) -> Option<Reply> {
    match request.path.as_str() {
        MUSICBRAINZ if request.param("resource") == Some(&page_of("Air")) => {
            Reply::json(r#"{"relations":[{"type":"free streaming","artist":{"id":"mb-Air","name":"Air"}}]}"#)
        }
        MUSICBRAINZ if request.param("query").is_some() => Reply::json(format!(
            r#"{{"count":5,"urls":[{}]}}"#,
            [
                on_spotify("Bare", "Tricky"),
                on_spotify("Tricky", "Tricky"),
                address("https://open.spotify.com/album/1", "Obscure"),
                on_spotify("Zero7", "Zero7"),
                on_spotify("Air", "AirBand"),
            ]
            .join(",")
        )),
        LISTENBRAINZ if request.param("artist_mbids") == Some("mb-Air") => {
            Reply::json(r#"[{"artist_mbid":"mb-Zero7","score":9},{"artist_mbid":"mb-Obscure","score":8},{"artist_mbid":"mb-Tricky","score":7},{"artist_mbid":"mb-AirBand","score":6}]"#)
        }
        "/v1/artists" => {
            let bare = artist("Bare").replace(IMAGES, "[]");
            Reply::json(format!(r#"{{"artists":[{},{bare},{},{}]}}"#, artist("Zero7"), artist("Tricky"), artist("Air")))
        }
        path => path.strip_prefix("/v1/artists/").filter(|id| !id.contains('/')).and_then(|id| Reply::json(artist(id.trim_start_matches('0')))),
    }
}

fn meet(host: &mut Host, name: &str) {
    host.show(Route::Artist(id(name)));
    host.rest();
}

fn like<'a>(host: &'a Host, name: &str) -> Option<Vec<&'a str>> {
    let shelf = host.state.library.alike.get(&format!("spotify:artist:{}", id(name)))?.ready()?;
    Some(titles(&shelf.cards))
}

/// How often MusicBrainz, ListenBrainz and Spotify were asked.
fn asked(host: &Host) -> [usize; 3] {
    [MUSICBRAINZ, LISTENBRAINZ, "/v1/artists"].map(|path| host.to("GET", path).len())
}

#[test]
fn those_like_an_artist_come_in_their_order_each_by_their_own_address() {
    let mut host = Host::start(known);
    meet(&mut host, "Air");
    assert_eq!(like(&host, "Air"), Some(vec!["Zero7", "Tricky"]));
    let shelf = host.state.library.alike.values().next().unwrap().ready().unwrap();
    assert_eq!((shelf.title.as_str(), &shelf.more), ("Fans also like", &Some(Route::Alike(id("Air")))));
    assert!(shelf.cards.iter().all(|card| card.art.is_some()), "of two pages the one with a portrait");
    assert_eq!(asked(&host), [2, 1, 1]);
    // All of them by their addresses at once, and nobody is searched for by name.
    let names = [id("Zero7"), id("Bare"), id("Tricky"), id("Air")].join(",");
    assert_eq!(host.to("GET", "/v1/artists")[0].param("ids"), Some(names.as_str()));
    assert!(host.to("GET", MUSICBRAINZ)[1].param("query").unwrap().starts_with("targetid:(mb-Zero7 OR mb-Obscure OR mb-Tricky OR mb-AirBand) AND "));

    // The page of all of them is made from the same ones.
    host.show(Route::Alike(id("Air")));
    meet(&mut host, "Air");
    assert_eq!(asked(&host), [2, 1, 1]);
}

/// Wikidata's rows: the IDs of artists at MusicBrainz, and beside them those on Spotify.
fn rows(rows: impl IntoIterator<Item = (String, String)>) -> Option<Reply> {
    let rows: Vec<String> = rows.into_iter().map(|(artist, page)| format!(r#"{{"artist":{{"value":"{artist}"}},"page":{{"value":"{page}"}}}}"#)).collect();
    Reply::json(format!(r#"{{"results":{{"bindings":[{}]}}}}"#, rows.join(",")))
}

/// Air is played with a hundred others, and Wikidata knows where the last `known` of them are on Spotify.
fn hundred(request: &Request, known: usize) -> Option<Reply> {
    let name = |number: usize| format!("N{number}");
    match request.path.as_str() {
        WIKIDATA if request.param("query")?.contains("VALUES") => {
            let query = request.param("query")?;
            let asked = (100 - known..100).filter(|number| query.contains(&format!("\"mb-{}\"", name(*number))));
            rows(asked.map(|number| (format!("mb-{}", name(number)), id(&name(number)))))
        }
        WIKIDATA => rows(["Air", "Moon"].into_iter().filter(|name| request.param("query").unwrap().contains(&id(name))).map(|name| (format!("mb-{name}"), id(name)))),
        LISTENBRAINZ => Reply::json(format!("[{}]", (0..100).map(|number| format!(r#"{{"artist_mbid":"mb-{}"}}"#, name(number))).collect::<Vec<_>>().join(","))),
        MUSICBRAINZ => {
            let query = request.param("query")?;
            let asked = (0..100).filter(|number| query.contains(&format!("mb-{} ", name(*number))));
            Reply::json(format!(r#"{{"urls":[{}]}}"#, asked.map(|number| on_spotify(&name(number), &name(number))).collect::<Vec<_>>().join(",")))
        }
        "/v1/artists" => {
            let artists: Vec<String> = request.param("ids")?.split(',').map(|id| artist(id.trim_start_matches('0'))).collect();
            Reply::json(format!(r#"{{"artists":[{}]}}"#, artists.join(",")))
        }
        path => path.strip_prefix("/v1/artists/").filter(|id| !id.contains('/')).and_then(|id| Reply::json(artist(id.trim_start_matches('0')))),
    }
}

fn numbered(numbers: impl IntoIterator<Item = usize>) -> Vec<String> {
    numbers.into_iter().map(|number| format!("N{number}")).collect()
}

#[test]
fn musicbrainz_is_left_alone_where_wikidata_knows_enough() {
    let mut host = Host::start(|request| hundred(request, 60));
    meet(&mut host, "Air");
    let like = like(&host, "Air").unwrap();
    assert_eq!((like, asked(&host)), (numbered(40..70).iter().map(String::as_str).collect(), [0, 1, 1]));
    // Whose the page is, the first twelve, and three times twenty-four: that is the first seventy and no more than needed.
    assert_eq!(host.to("GET", WIKIDATA).len(), 5);
}

#[test]
fn a_row_of_them_is_there_while_the_rest_are_looked_for() {
    let gate = Gate::default();
    let held = gate.clone();
    let mut host = Host::start(move |request| {
        if request.path == WIKIDATA && request.param("query").unwrap().contains("\"mb-N12\"") {
            held.wait();
        }
        hundred(request, 100)
    });
    host.show(Route::Artist(id("Air")));
    host.until("a row is there", |host| like(host, "Air").is_some());
    assert_eq!(like(&host, "Air").unwrap(), numbered(0..12));
    // Nor does the next page wait for them.
    host.show(Route::Artist(id("Moon")));
    host.until("the next has a row too", |host| like(host, "Moon").is_some());
    gate.open();
    host.rest();
    assert_eq!((like(&host, "Air").unwrap(), like(&host, "Moon").unwrap()), (numbered(0..30).iter().map(String::as_str).collect(), numbered(0..30).iter().map(String::as_str).collect()));
    assert_eq!((host.to("GET", WIKIDATA).len(), asked(&host)), (6, [0, 2, 4]));
}

#[test]
fn a_row_stays_where_spotify_refuses_the_rest() {
    let mut host = Host::start(|request| {
        let all = request.path == "/v1/artists" && request.param("ids").unwrap().contains(&id("N12"));
        if all { Reply::status(500) } else { hundred(request, 100) }
    });
    meet(&mut host, "Air");
    assert_eq!(like(&host, "Air").unwrap(), numbered(0..12));
}

#[test]
fn musicbrainz_adds_to_the_few_that_wikidata_knows() {
    let mut host = Host::start(|request| hundred(request, 9));
    meet(&mut host, "Air");
    let found = like(&host, "Air").unwrap();
    // The first thirty are asked about, the last of them without a space behind it.
    assert_eq!((found, asked(&host)), (numbered((0..29).chain([91])).iter().map(String::as_str).collect(), [1, 1, 1]));

    // Those few are shown where it is too busy to add to them.
    let mut host = Host::start(|request| if request.path == MUSICBRAINZ { Reply::status(503) } else { hundred(request, 9) });
    meet(&mut host, "Air");
    let few = like(&host, "Air").unwrap();
    assert_eq!(few, numbered(91..100));
}

#[test]
fn wikidata_is_left_alone_once_it_turns_tint_away() {
    let mut host = Host::start(|request| if request.path == WIKIDATA { Reply::status(429) } else { known(request) });
    meet(&mut host, "Air");
    meet(&mut host, "Unheard");
    assert_eq!((like(&host, "Air"), like(&host, "Unheard")), (Some(vec!["Zero7", "Tricky"]), Some(Vec::new())));
    assert_eq!((host.to("GET", WIKIDATA).len(), asked(&host)), (1, [3, 1, 1]));
}

#[test]
fn musicbrainz_is_asked_again_while_it_is_busy() {
    let busy = AtomicUsize::new(3);
    let mut host = Host::start(move |request| {
        let turned_away = request.path == MUSICBRAINZ && busy.try_update(SeqCst, SeqCst, |left| left.checked_sub(1)).is_ok();
        if turned_away { Reply::status(503) } else { known(request) }
    });
    meet(&mut host, "Air");
    assert_eq!((like(&host, "Air"), asked(&host)), (Some(vec!["Zero7", "Tricky"]), [5, 1, 1]));
}

#[test]
fn whoever_is_known_to_nobody_has_nobody_like_them() {
    let mut host = Host::start(known);
    meet(&mut host, "Unheard");
    assert_eq!((like(&host, "Unheard"), asked(&host)), (Some(Vec::new()), [1, 0, 0]));
    assert!(host.collection(&format!("spotify:artist:{}", id("Unheard"))).is_some());
}

#[test]
fn the_page_is_whole_without_them_and_asks_again_when_it_is_opened_again() {
    for refused in [MUSICBRAINZ, LISTENBRAINZ, "/v1/artists"] {
        let down = Arc::new(AtomicBool::new(true));
        let still = down.clone();
        // Neither busy nor unknown.
        let mut host = Host::start(move |request| if request.path == refused && still.load(SeqCst) { Reply::status(500) } else { known(request) });
        meet(&mut host, "Air");
        let page = host.collection(&format!("spotify:artist:{}", id("Air"))).expect("the artist's page");
        assert_eq!((page.title.as_str(), &page.note, like(&host, "Air")), ("Air", &None, None), "{refused}");
        assert_eq!(host.message(), None);
        down.store(false, SeqCst);
        meet(&mut host, "Air");
        assert_eq!(like(&host, "Air"), Some(vec!["Zero7", "Tricky"]), "{refused}");
    }
}

/// Four pages are opened while the first of them is asked about.
#[test]
fn whoever_goes_from_page_to_page_is_asked_about_where_they_stay() {
    let gate = Gate::default();
    let held = gate.clone();
    let mut host = Host::start(move |request| {
        if request.path == MUSICBRAINZ {
            held.wait();
        }
        known(request)
    });
    for name in ["One", "Two", "Three", "Air"] {
        host.show(Route::Artist(id(name)));
    }
    host.until("the first is asked about", |host| asked(host)[0] == 1);
    gate.open();
    host.until("the last is known", |host| like(host, "Air").is_some());
    host.rest();
    let about: Vec<String> = host.to("GET", MUSICBRAINZ).iter().filter_map(|request| request.param("resource").map(str::to_owned)).collect();
    assert_eq!(about, ["One", "Air"].map(page_of));
}

#[test]
fn they_are_kept_for_two_weeks_and_nobody_for_two_days() {
    let runs = Runs::new("alike");
    let mut host = runs.first_with(SCOPE, known);
    meet(&mut host, "Air");
    meet(&mut host, "Unheard");
    for (days, air, unheard) in [(1, 0, 0), (2, 0, 1), (12, 2, 1)] {
        host = runs.next_with(SCOPE, host);
        runs.pass(days);
        meet(&mut host, "Air");
        assert_eq!((like(&host, "Air"), asked(&host)[0]), (Some(vec!["Zero7", "Tricky"]), air), "after {days} more days");
        meet(&mut host, "Unheard");
        assert_eq!((like(&host, "Unheard"), asked(&host)[0]), (Some(Vec::new()), air + unheard), "after {days} more days");
    }
}

/// Wikidata isn't the only one to say for how long.
#[test]
fn whoever_turns_tint_away_for_long_is_left_alone_for_as_long() {
    type Api = fn(&Request) -> Option<Reply>;
    for (path, answer) in [(MUSICBRAINZ, known as Api), (LISTENBRAINZ, |request| hundred(request, 60))] {
        let mut host = Host::start(move |request| if request.path == path { Reply::status(429).map(|reply| Reply { wait: 600, ..reply }) } else { answer(request) });
        meet(&mut host, "Air");
        meet(&mut host, "Moon");
        assert_eq!(host.to("GET", path).len(), 1, "{path}");
    }
}
