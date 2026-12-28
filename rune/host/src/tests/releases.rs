//! Everything an artist put out: that nothing of it is missing, what is asked for and when, and
//! what becomes of a refusal.

use super::*;
use tint_ui::model::{Release, ReleaseKind};

/// How many albums, singles and compilations the made-up artist has. Of the thirty that were once
/// taken of the first two together, not one would be a single.
const COUNTS: [usize; 3] = [35, 60, 4];

const GROUPS: [&str; 3] = ["album", "single", "compilation"];

fn name(kind: usize, place: usize) -> String {
    format!("{}{place}", ["Album", "Single", "Best"][kind])
}

/// An album every five months, a single every three and a compilation every fifty, back from the
/// end of 2026.
fn date(kind: usize, place: usize) -> String {
    let months = [2 + place * 5, place * 3, 20 + place * 50][kind];
    format!("{}-{:02}-{:02}", 2026 - months / 12, 12 - months % 12, 1 + kind)
}

fn put_out(kind: usize, place: usize) -> String {
    let about = format!(r#""album_type":"{}","release_date":"{}","total_tracks":2"#, GROUPS[kind], date(kind, place));
    album_ref(&name(kind, place), "Prolific").replacen(r#""album_type":"album""#, &about, 1)
}

fn uri_of(kind: usize, place: usize) -> String {
    format!("spotify:album:{}", id(&name(kind, place)))
}

/// Spotify for somebody who can't stop: ten releases of a kind at a time, and two songs on each.
fn prolific(request: &Request) -> Option<Reply> {
    let path = request.path.strip_prefix("/v1/")?;
    match path.split('/').collect::<Vec<_>>().as_slice() {
        ["me", "player", "devices"] => devices(&[device("desk", true, false)]),
        ["artists", _] => Reply::json(artist("Prolific")),
        ["artists", _, "albums"] => {
            let kind = GROUPS.iter().position(|group| request.param("include_groups") == Some(group)).expect("one kind at a time");
            assert_eq!(request.param("limit"), Some("10"), "Development Mode refuses more");
            slice(request, COUNTS[kind], 10, |place| put_out(kind, place))
        }
        ["search"] => Reply::json(format!(r#"{{"tracks":{}}}"#, page(&[track("Hit", "Prolific", "Album3")], 1, 0, false))),
        ["albums", album] => {
            let name = album.trim_start_matches('0');
            let about = album_ref(name, "Prolific");
            let songs = ["One", "Two"].map(|song| album_track(&format!("{song}{name}"), "Prolific"));
            Reply::json(format!(r#"{{{},"tracks":{}}}"#, &about[1..about.len() - 1], page(&songs, 2, 0, false)))
        }
        _ => None,
    }
}

fn artist_uri() -> String {
    format!("spotify:artist:{}", id("Prolific"))
}

fn meet(host: &mut Host) -> String {
    host.show(Route::Artist(id("Prolific")));
    host.rest();
    artist_uri()
}

fn load(host: &mut Host, of: Option<ReleaseKind>, upto: usize) {
    host.act(Action::Releases { artist: artist_uri(), of, upto });
}

fn look(host: &mut Host, of: &[(usize, usize)]) {
    host.act(Action::Songs { artist: artist_uri(), of: of.iter().map(|(kind, place)| uri_of(*kind, *place)).collect(), again: false });
}

/// The app clock goes on, and the window draws.
fn later(host: &mut Host, seconds: f64) {
    host.state.now += seconds;
    host.session.poll(&mut host.state);
}

/// What is listed, by name.
fn listed(host: &Host, of: Option<ReleaseKind>) -> Vec<String> {
    let all = &host.collection(&artist_uri()).expect("the artist's page").releases;
    all.listed(of).0.into_iter().map(|place| all.get(place).unwrap().card.title.clone()).collect()
}

/// Every release there is, the newest first.
fn everything() -> Vec<String> {
    let mut all: Vec<(String, String)> = (0..3).flat_map(|kind| (0..COUNTS[kind]).map(move |place| (date(kind, place), name(kind, place)))).collect();
    all.sort_by(|one, other| other.0.cmp(&one.0));
    all.into_iter().map(|(_, name)| name).collect()
}

/// The places in the lists of an artist's releases that were asked for, as `album 10`.
fn tens(host: &Host) -> Vec<String> {
    let asked = host.to("GET", &format!("/v1/artists/{}/albums", id("Prolific")));
    asked.iter().map(|request| format!("{} {}", request.param("include_groups").unwrap_or_default(), request.offset())).collect()
}

/// The releases whose songs were asked for, by name.
fn sung(host: &Host) -> Vec<String> {
    let paths = host.lines().into_iter().filter_map(|line| Some(line.strip_prefix("GET /v1/albums/")?.trim_start_matches('0').to_owned()));
    paths.collect()
}

fn songs(host: &Host, kind: usize, place: usize) -> usize {
    host.collection(&uri_of(kind, place)).map_or(0, |album| album.entries.len())
}

/// Thirty albums were taken before the first single, and this artist had none.
#[test]
fn whoever_has_many_albums_has_their_singles_too() {
    let mut host = Host::start(prolific);
    let uri = meet(&mut host);
    let mut asked = tens(&host);
    asked.sort();
    assert_eq!(asked, ["album 0", "compilation 0", "single 0"]);
    // As many questions as there were for thirty of them together: one for the artist, two for the songs.
    assert_eq!((host.to("GET", &format!("/v1/artists/{}", id("Prolific"))).len(), host.to("GET", "/v1/search").len()), (1, 2));

    let page = host.collection(&uri).unwrap();
    let kinds: Vec<_> = page.releases.kinds.iter().map(|kind| (kind.items.len(), kind.total, kind.more, kind.loading)).collect();
    assert_eq!(kinds, [(10, 35, true, false), (10, 60, true, false), (4, 4, false, false)]);
    let first = &page.releases.of(ReleaseKind::Single).items[0];
    assert_eq!((first.card.title.as_str(), first.card.subtitle.as_deref(), first.year(), first.songs, first.noun()), ("Single0", Some("Prolific"), "2026", 2, "Single"));
    // The newest of all, then what their best known song is on.
    let known: Vec<&str> = page.releases.popular.iter().map(|release: &Release| release.card.title.as_str()).collect();
    assert_eq!((known.len(), &known[..3]), (10, &["Single0", "Album3", "Album0"][..]));

    // What is listed is listed as it will stay: the singles that are here end before the albums do.
    let (some, all) = (listed(&host, None), everything());
    assert!(some.len() >= 10, "{some:?}");
    assert_eq!(some, all[..some.len()]);
}

#[test]
fn releases_load_as_far_as_they_are_looked_at_and_none_is_missing_at_the_end() {
    let mut host = Host::start(prolific);
    meet(&mut host);
    let here = listed(&host, None).len();
    let before = tens(&host).len();
    // As many as are here cost nothing.
    load(&mut host, None, here);
    assert!(host.session.rests());
    load(&mut host, None, here + 10);
    // Asked twice, it is asked once.
    load(&mut host, None, here + 10);
    host.rest();
    assert!(listed(&host, None).len() >= here + 10);
    assert!(tens(&host).len() - before <= 2, "{:?}", tens(&host));

    // One kind by itself waits for no other.
    let before = tens(&host).len();
    load(&mut host, Some(ReleaseKind::Album), 25);
    host.rest();
    assert_eq!(listed(&host, Some(ReleaseKind::Album)).len(), 30);
    assert!(tens(&host)[before..].iter().all(|asked| asked.starts_with("album")));

    // The page works its list out by this number, so it has to be another one each time.
    let revision = host.collection(&artist_uri()).unwrap().releases.revision;
    load(&mut host, None, usize::MAX);
    host.rest();
    assert_ne!(host.collection(&artist_uri()).unwrap().releases.revision, revision);
    assert_eq!(listed(&host, None), everything());
    let mut asked = tens(&host);
    let count = asked.len();
    asked.sort();
    asked.dedup();
    assert_eq!((count, asked.len()), (4 + 6 + 1, count), "a ten was asked for twice");
    // And that is the end.
    load(&mut host, None, usize::MAX);
    assert!(host.session.rests());
}

#[test]
fn what_is_not_looked_for_any_more_is_not_loaded_either() {
    let gate = Gate::default();
    let held = gate.clone();
    let mut host = Host::start(move |request| {
        if request.param("include_groups").is_some() && request.offset() == 10 {
            held.wait();
        }
        prolific(request)
    });
    meet(&mut host);
    // Every kind at once: which is first is of no matter to somebody who looks for a name.
    load(&mut host, None, usize::MAX);
    host.until("both are asked for", |host| tens(host).len() == 5);
    let loading = |host: &Host| host.collection(&artist_uri()).unwrap().releases.kinds.each_ref().map(|kind| kind.loading);
    assert_eq!(loading(&host), [true, true, false]);
    load(&mut host, None, 5);
    gate.open();
    host.rest();
    assert_eq!((tens(&host).len(), loading(&host)), (5, [false; 3]));

    // The same for somebody who leaves the page. Come back to, it asks for the rest again.
    load(&mut host, None, usize::MAX);
    host.show(Route::Home);
    host.rest();
    assert!(tens(&host).len() <= 7, "{:?}", tens(&host));
    host.show(Route::Releases(id("Prolific")));
    load(&mut host, None, usize::MAX);
    host.rest();
    assert_eq!(listed(&host, None), everything());
}

/// A letter typed on the page of a radio show with a thousand episodes was a hundred requests.
#[test]
fn a_look_through_very_many_releases_stops_to_ask_whether_to_go_on() {
    let mut host = Host::start(|request| match request.param("include_groups") {
        Some("album") => slice(request, 700, 10, |place| put_out(0, place % 500).replace("Album", &format!("Show{}", place / 500))),
        _ => prolific(request),
    });
    meet(&mut host);
    load(&mut host, None, usize::MAX);
    host.rest();
    let albums = |host: &Host| {
        let albums = host.collection(&artist_uri()).unwrap().releases.of(ReleaseKind::Album);
        (albums.items.len(), albums.more, albums.held, albums.loading, albums.note.clone())
    };
    // Thirty tens after the first. The singles are fewer, and all here.
    assert_eq!(albums(&host), (310, true, true, false, None));
    assert_eq!(listed(&host, Some(ReleaseKind::Single)).len(), COUNTS[1]);
    let asked = tens(&host).len();
    // Looked at by their day again, they go on as ever.
    load(&mut host, Some(ReleaseKind::Album), 320);
    assert_eq!(albums(&host), (310, true, false, true, None));
    host.rest();
    assert_eq!((albums(&host), tens(&host).len()), ((320, true, false, false, None), asked + 1));
    // And the listener may want to know.
    load(&mut host, Some(ReleaseKind::Album), usize::MAX);
    host.rest();
    assert_eq!(albums(&host).0, 620);
    load(&mut host, Some(ReleaseKind::Album), usize::MAX);
    host.rest();
    assert_eq!(albums(&host), (700, false, false, false, None));
}

/// A single that came out while the page was open moves all the others down by one.
#[test]
fn a_release_that_came_out_meanwhile_brings_none_of_them_twice() {
    let more = Arc::new(AtomicUsize::new(0));
    let new = more.clone();
    let mut host = Host::start(move |request| match request.param("include_groups") {
        Some("single") => {
            let new = new.load(Ordering::SeqCst);
            slice(request, COUNTS[1] + new, 10, |place| if place < new { put_out(2, 40 + place) } else { put_out(1, place - new) })
        }
        _ => prolific(request),
    });
    meet(&mut host);
    more.store(1, Ordering::SeqCst);
    load(&mut host, Some(ReleaseKind::Single), usize::MAX);
    host.rest();
    let all = listed(&host, Some(ReleaseKind::Single));
    assert_eq!(all, (0..COUNTS[1]).map(|place| name(1, place)).collect::<Vec<_>>());
}

#[test]
fn a_ten_that_was_refused_is_asked_for_again_by_the_listener_alone() {
    let fails = Arc::new(AtomicBool::new(true));
    let broken = fails.clone();
    let mut host = Host::start(move |request| {
        let bad = broken.load(Ordering::SeqCst) && request.param("include_groups") == Some("single") && request.offset() == 10;
        if bad { Reply::status(500) } else { prolific(request) }
    });
    let uri = meet(&mut host);
    load(&mut host, None, usize::MAX);
    host.rest();
    // The albums loaded to their end all the same.
    let singles = |host: &Host| {
        let singles = host.collection(&uri).unwrap().releases.of(ReleaseKind::Single).clone();
        (singles.items.len(), singles.more, singles.loading, singles.note)
    };
    let refused = Some("Spotify returned HTTP 500. Try again.".to_owned());
    assert_eq!(singles(&host), (10, true, false, refused.clone()));
    assert_eq!(listed(&host, Some(ReleaseKind::Album)).len(), COUNTS[0]);
    let asked = tens(&host).iter().filter(|ten| *ten == "single 10").count();
    assert_eq!(asked, 1);

    // In vain, and then not.
    load(&mut host, None, 40);
    assert_eq!(singles(&host), (10, true, true, None));
    host.rest();
    assert_eq!(singles(&host), (10, true, false, refused));
    fails.store(false, Ordering::SeqCst);
    load(&mut host, None, usize::MAX);
    host.rest();
    assert_eq!(listed(&host, None), everything());
}

/// A few seconds are waited out, as for everything else. Hours aren't, and the player isn't made to wait with the page.
#[test]
fn a_short_refusal_is_sat_through_and_a_long_one_keeps_nothing_else_waiting() {
    let turn = Arc::new(AtomicUsize::new(0));
    let turns = turn.clone();
    let mut host = Host::start(move |request| {
        if request.is("GET", "/v1/me/player") {
            return playing(&track("Hit", "Prolific", "Album3"), true, 1_000);
        }
        if request.param("include_groups") == Some("album") && request.offset() == 10 {
            match turns.fetch_add(1, Ordering::SeqCst) {
                0 => return Reply::status(429).map(|reply| Reply { wait: 1, ..reply }),
                1 => {}
                _ => return Reply::in_hours(10),
            }
        }
        if request.param("include_groups").is_some() && request.offset() == 20 { Reply::in_hours(10) } else { prolific(request) }
    });
    let uri = meet(&mut host);
    host.until("a song is on", |host| host.state.player.track.is_some() && host.settled());
    load(&mut host, Some(ReleaseKind::Album), 20);
    host.rest();
    assert_eq!((listed(&host, Some(ReleaseKind::Album)).len(), turn.load(Ordering::SeqCst)), (20, 2));

    load(&mut host, Some(ReleaseKind::Album), 30);
    host.rest();
    let note = |host: &Host, kind| host.collection(&uri).unwrap().releases.of(kind).note.clone().unwrap_or_default();
    assert!(note(&host, ReleaseKind::Album).contains("limit"), "{}", note(&host, ReleaseKind::Album));
    // The singles aren't even asked for until then.
    let asked = tens(&host).len();
    load(&mut host, Some(ReleaseKind::Single), 20);
    host.rest();
    assert_eq!(tens(&host).len(), asked);
    assert!(note(&host, ReleaseKind::Single).contains("limit"));
    host.send(Intent::Transport(Command::TogglePlayPause));
    host.until("the pause", |host| host.to("PUT", "/v1/me/player/pause").len() == 1);
}

/// The page of all releases, open at a Spotify that keeps their songs back until the gate opens.
fn holding_songs() -> (Host, Gate) {
    let gate = Gate::default();
    let held = gate.clone();
    let mut host = Host::start(move |request| {
        if request.path.starts_with("/v1/albums/") {
            held.wait();
        }
        prolific(request)
    });
    meet(&mut host);
    host.show(Route::Releases(id("Prolific")));
    (host, gate)
}

#[test]
fn the_songs_of_a_release_are_asked_for_once_it_stays_in_sight() {
    let (mut host, gate) = holding_songs();
    // Scrolled past, a tenth of a second each.
    for place in 0..5 {
        look(&mut host, &[(1, place), (1, place + 1)]);
        later(&mut host, 0.1);
    }
    assert!(sung(&host).is_empty() && host.session.rests());
    look(&mut host, &[(0, 0), (1, 5), (0, 1)]);
    // The window is woken when it is time.
    assert!(host.session.wake_at().is_some_and(|due| due <= host.state.now + 0.21));
    later(&mut host, 0.21);
    // The upper two first, and the third when one of them is here.
    host.until("two are asked for", |host| sung(host).len() == 2);
    let mut first = sung(&host);
    first.sort();
    assert_eq!(first, ["Album0", "Single5"]);
    assert!(matches!(host.state.library.collection(&uri_of(0, 0)), Loadable::Loading));
    gate.open();
    host.rest();
    assert_eq!((songs(&host, 0, 0), songs(&host, 1, 5), songs(&host, 0, 1), sung(&host).len()), (2, 2, 2, 3));
    let song = &host.collection(&uri_of(1, 5)).unwrap().entries[1].track;
    assert_eq!((song.name.as_str(), song.album.as_ref().map(|album| album.name.as_str())), ("TwoSingle5", Some("Single5")));

    // Seen again, they are here.
    look(&mut host, &[(0, 0), (1, 5)]);
    assert!(host.session.wake_at().is_none_or(|due| due > host.state.now + 0.21));
    later(&mut host, 0.5);
    assert!(host.session.rests());
    assert_eq!(sung(&host).len(), 3);
}

/// Those that have gone out of sight, or were on a page that was left, aren't waited for.
#[test]
fn songs_nobody_looks_at_any_more_are_not_asked_for() {
    let (mut host, gate) = holding_songs();
    look(&mut host, &[(1, 0), (1, 1), (1, 2), (1, 3)]);
    later(&mut host, 0.21);
    host.until("two are asked for", |host| sung(host).len() == 2);
    look(&mut host, &[(0, 7)]);
    gate.open();
    host.rest();
    assert_eq!(sung(&host).len(), 2);
    later(&mut host, 0.21);
    host.rest();
    assert_eq!(sung(&host)[2..], ["Album7"]);

    look(&mut host, &[(0, 8)]);
    host.show(Route::Artist(id("Prolific")));
    later(&mut host, 0.21);
    // The artist's own page is of the same releases, and shows none of their songs.
    look(&mut host, &[(0, 9)]);
    host.show(Route::Home);
    later(&mut host, 0.21);
    host.rest();
    assert_eq!(sung(&host).len(), 4, "{:?}", sung(&host));
}

/// While the connection is gone the list gets shorter with each refusal and others come into
/// sight. Asked again for each of those, the ones that stay would be asked for without an end.
#[test]
fn songs_that_were_refused_are_asked_for_again_when_they_come_back_into_sight() {
    let fails = Arc::new(AtomicBool::new(true));
    let broken = fails.clone();
    let mut host = Host::start(move |request| if broken.load(Ordering::SeqCst) && request.path.starts_with("/v1/albums/") { Reply::status(500) } else { prolific(request) });
    meet(&mut host);
    host.show(Route::Releases(id("Prolific")));
    let failed = |host: &Host, kind, place| matches!(host.state.library.collection(&uri_of(kind, place)), Loadable::Failed(words) if words.contains("500"));
    for seen in 1..=4 {
        look(&mut host, &(0..seen).map(|place| (1, place)).collect::<Vec<_>>());
        later(&mut host, 0.21);
        host.rest();
        assert!((0..seen).all(|place| failed(&host, 1, place)));
        assert_eq!(sung(&host).len(), seen);
    }
    // Away and back.
    look(&mut host, &[(0, 0)]);
    look(&mut host, &[(1, 0), (0, 0)]);
    assert!(!failed(&host, 1, 0));
    later(&mut host, 0.21);
    host.rest();
    assert_eq!(sung(&host).iter().filter(|name| *name == "Single0").count(), 2);
    assert!(failed(&host, 1, 0) && failed(&host, 0, 0));

    // The listener asks for one: at once, and the other isn't asked for with it.
    fails.store(false, Ordering::SeqCst);
    host.act(Action::Songs { artist: artist_uri(), of: vec![uri_of(1, 0)], again: true });
    later(&mut host, 0.0);
    host.rest();
    assert_eq!((songs(&host, 1, 0), failed(&host, 0, 0)), (2, true));
}

/// A release is on its artist's page and has one of its own.
#[test]
fn a_release_opened_by_itself_is_asked_for_once() {
    let (mut host, gate) = holding_songs();
    look(&mut host, &[(1, 0)]);
    later(&mut host, 0.21);
    host.until("it is asked for", |host| sung(host).len() == 1);
    host.show(Route::Album(id("Single0")));
    gate.open();
    host.rest();
    assert_eq!((songs(&host, 1, 0), sung(&host).len()), (2, 1));
    // And the other way round.
    host.show(Route::Album(id("Album0")));
    host.rest();
    host.show(Route::Releases(id("Prolific")));
    look(&mut host, &[(0, 0), (1, 0)]);
    later(&mut host, 0.21);
    assert!(host.session.rests());
    assert_eq!(sung(&host).len(), 2);
}

/// Each release has its songs in memory for as long as the page they are on, and no longer.
#[test]
fn the_songs_go_when_the_artists_page_goes() {
    let mut host = Host::start(prolific);
    let uri = meet(&mut host);
    host.show(Route::Releases(id("Prolific")));
    look(&mut host, &[(1, 0), (0, 0), (0, 1)]);
    later(&mut host, 0.21);
    host.rest();
    // One of them is opened by itself much later than the artist.
    for number in 0..11 {
        host.show(Route::Playlist(id(&format!("List{number}"))));
    }
    host.show(Route::Album(id("Album1")));
    assert_eq!(host.collection(&uri).map(|_| ()), None, "twelve pages are kept");
    assert_eq!((songs(&host, 1, 0), songs(&host, 0, 0), songs(&host, 0, 1)), (0, 0, 2));
    host.rest();

    // Opened again the artist has the first ten of each, and what they are worked out from has a number of its own.
    let page = meet(&mut host);
    let releases = &host.collection(&page).unwrap().releases;
    assert_eq!(releases.of(ReleaseKind::Single).items.len(), 10);
    load(&mut host, None, usize::MAX);
    host.rest();
    assert_eq!(listed(&host, None), everything());
}

/// The answer to a page that was let go comes after the page was opened again.
#[test]
fn an_answer_for_a_page_that_was_let_go_changes_nothing() {
    let gate = Gate::default();
    let held = gate.clone();
    let mut host = Host::start(move |request| {
        if request.param("include_groups") == Some("single") && request.offset() == 20 {
            held.wait();
        }
        prolific(request)
    });
    meet(&mut host);
    load(&mut host, Some(ReleaseKind::Single), 30);
    host.until("the third ten is asked for", |host| tens(host).contains(&"single 20".to_owned()));
    for number in 0..12 {
        host.show(Route::Playlist(id(&format!("List{number}"))));
    }
    assert_eq!(host.collection(&artist_uri()).map(|_| ()), None);
    host.show(Route::Artist(id("Prolific")));
    host.until("the page again", |host| host.collection(&artist_uri()).is_some());
    gate.open();
    host.rest();
    // The third ten without the second would leave a hole.
    assert_eq!(listed(&host, Some(ReleaseKind::Single)).len(), 10);
    load(&mut host, None, usize::MAX);
    host.rest();
    assert_eq!(listed(&host, None), everything());
}

/// A playlist opened after them failed for hours as well, and Spotify hadn't been asked for it.
#[test]
fn songs_that_are_refused_for_hours_leave_the_other_pages_alone() {
    let mut host = Host::start(|request| if request.path.starts_with("/v1/albums/") { Reply::in_hours(10) } else { prolific(request) });
    meet(&mut host);
    host.show(Route::Releases(id("Prolific")));
    look(&mut host, &[(0, 0)]);
    later(&mut host, 1.0);
    host.rest();
    assert!(matches!(host.state.library.collection(&uri_of(0, 0)), Loadable::Failed(_)));
    host.show(Route::Playlist(id("Mine")));
    host.rest();
    assert!(host.collection(&format!("spotify:playlist:{}", id("Mine"))).is_some());
}

/// The same ten each time and always more to come, for as long as the page was open.
#[test]
fn releases_that_never_end_are_given_up() {
    let mut host = Host::start(|request| {
        let ten = || page(&(0..10).map(|place| put_out(0, place)).collect::<Vec<_>>(), 1, 0, true).replace(r#","total":1"#, "");
        if request.param("include_groups") == Some("album") { Reply::json(ten()) } else { prolific(request) }
    });
    meet(&mut host);
    load(&mut host, Some(ReleaseKind::Album), 20);
    host.until("they are given up", |host| host.session.rests() || tens(host).len() > 100);
    assert!(tens(&host).len() < 100);
}
