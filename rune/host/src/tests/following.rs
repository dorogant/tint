//! The artists the listener follows: what their page and an artist's own say, what each costs in
//! requests, and a sign-in from before Tint could follow anybody.

use super::kept::Runs;
use super::*;
use crate::account::Live;
use crate::computer::Computer;
use crate::session::Followed;
use crate::shelf::{self, Answers};
use std::sync::atomic::Ordering::SeqCst;
use tint_ui::app::Backend;
use tint_ui::model::Consent;

/// What a sign-in asks for now.
fn follows_too() -> String {
    format!("{SCOPE} user-follow-read user-follow-modify")
}

/// An account that follows `listed`, each by the name that is also the ID.
#[derive(Clone, Default)]
struct Account {
    listed: Arc<Mutex<Vec<String>>>,
    refuses: Arc<AtomicBool>,
}

fn uri_of(name: &str) -> String {
    format!("spotify:artist:{}", id(name))
}

impl Account {
    fn of(names: &[&str]) -> Account {
        Account { listed: Arc::new(Mutex::new(names.iter().map(|name| (*name).to_owned()).collect())), ..Account::default() }
    }

    fn set(&self, names: &[&str]) {
        *self.listed.lock().unwrap() = names.iter().map(|name| (*name).to_owned()).collect();
    }

    fn answer(&self, request: &Request) -> Option<Reply> {
        let mut listed = self.listed.lock().unwrap();
        let named = request.param("uris").and_then(|uris| uris.strip_prefix("spotify:artist:"));
        match (request.method.as_str(), request.path.as_str(), named) {
            ("GET", "/v1/me/following", _) => {
                assert_eq!((request.param("type"), request.param("limit")), (Some("artist"), Some("50")));
                let from = request.param("after").map_or(0, |after| listed.iter().position(|name| id(name) == after).unwrap() + 1);
                let to = listed.len().min(from + 50);
                let after = if to < listed.len() { format!("\"{}\"", id(&listed[to - 1])) } else { "null".into() };
                let items: Vec<String> = listed[from..to].iter().map(|name| artist(name)).collect();
                let total = listed.len();
                Reply::json(format!(r#"{{"artists":{{"items":[{}],"next":{after},"cursors":{{"after":{after}}},"total":{total},"limit":50}}}}"#, items.join(",")))
            }
            ("GET", "/v1/me/library/contains", Some(named)) => Reply::json(format!("[{}]", listed.iter().any(|name| id(name) == named))),
            ("PUT" | "DELETE", "/v1/me/library", Some(_)) if self.refuses.load(SeqCst) => Reply::status(500),
            ("PUT", "/v1/me/library", Some(named)) => {
                listed.push(named.trim_start_matches('0').to_owned());
                Reply::empty()
            }
            ("DELETE", "/v1/me/library", Some(named)) => {
                listed.retain(|name| id(name) != named);
                Reply::empty()
            }
            ("GET", path, _) => {
                let named = path.strip_prefix("/v1/artists/").filter(|rest| !rest.contains('/'))?;
                Reply::json(artist(named.trim_start_matches('0')))
            }
            _ => None,
        }
    }

    /// A host for it that has everything of its start behind it.
    fn host(&self) -> Host {
        self.host_where(|_| None)
    }

    /// A host for it whose Spotify answers as `first` does where that says anything.
    fn host_where(&self, first: impl Fn(&Request) -> Option<Reply> + Send + Sync + 'static) -> Host {
        let own = self.clone();
        let api = move |request: &Request| first(request).or_else(|| own.answer(request));
        ready(Host::allowed(&follows_too(), api, State::default(), Arc::new(|_, _, _| Err(Missing::Engine)), Vault::default()))
    }
}

/// A page of the list with these on it, and where Spotify says the next one begins.
fn listing(names: &[String], after: Option<&str>) -> Option<Reply> {
    let items: Vec<String> = names.iter().map(|name| artist(name)).collect();
    let after = after.map_or("null".into(), |after| format!("\"{after}\""));
    Reply::json(format!(r#"{{"artists":{{"items":[{}],"next":{after},"cursors":{{"after":{after}}},"total":9,"limit":50}}}}"#, items.join(",")))
}

fn ready(mut host: Host) -> Host {
    host.until("the start", |host| host.session.rests() && host.settled() && host.state.library.home.ready().is_some());
    host
}

fn open(host: &mut Host, route: Route) {
    host.state.nav.push(route.clone());
    host.show(route);
}

/// The names on the page of followed artists.
fn shown(host: &Host) -> Vec<&str> {
    titles(host.state.library.artists.ready().expect("the artists"))
}

fn followed(host: &Host, name: &str) -> Option<bool> {
    host.state.library.following.get(&uri_of(name)).copied()
}

fn lists(host: &Host) -> usize {
    host.to("GET", "/v1/me/following").len()
}

fn questions(host: &Host) -> usize {
    host.to("GET", "/v1/me/library/contains").iter().filter(|request| request.param("uris").is_some_and(|uris| uris.contains(":artist:"))).count()
}

fn told(host: &Host) -> Vec<String> {
    let uris = |request: &Request| format!("{} {}", request.method, request.param("uris").unwrap_or_default());
    host.to("PUT", "/v1/me/library").iter().chain(&host.to("DELETE", "/v1/me/library")).map(uris).collect()
}

/// What Spotify's Web API was asked. The words of the song on the bar are asked for elsewhere, whenever it is.
fn asked(host: &Host) -> Vec<String> {
    host.lines().into_iter().filter(|line| line.contains(" /v1/")).collect()
}

fn press(host: &mut Host, name: &str, followed: bool) {
    host.act(Action::Follow { artist: uri_of(name), followed });
}

impl Host {
    /// There is a button for `name`. What waits for the browser is still on its way.
    fn rest_but_for_the_browser(&mut self, name: &str) {
        self.until("there is a button", |host| followed(host, name).is_some() && tint_ui::library::listed(&host.state, &uri_of(name)).is_some());
    }
}

// MARK: What it costs

#[test]
fn a_start_and_home_and_a_song_ask_nothing_about_followed_artists() {
    let song = |request: &Request| if request.is("GET", "/v1/me/player") { playing(&track("Voyager", "DaftPunk", "Discovery"), true, 1_000) } else { None };
    let mut host = Account::of(&["DaftPunk"]).host_where(song);
    host.show(Route::Home);
    host.state.now += 60.0;
    host.until("the song", |host| host.state.player.track.is_some() && host.settled());
    for route in [Route::Songs, Route::Albums, Route::Stats, Route::Home, Route::Releases(id("DaftPunk"))] {
        open(&mut host, route);
        host.rest();
    }
    assert_eq!((lists(&host), questions(&host)), (0, 0), "{:#?}", host.lines());
    assert_eq!(host.state.library.artists, Loadable::Idle);
}

/// 120 of them are three requests, each made from what the one before it said, and are by name whatever
/// the order they came in.
#[test]
fn the_artists_are_read_when_their_page_is_opened_and_once_an_hour() {
    let numbered: Vec<String> = (0..116).rev().map(|number| format!("Number{number}")).collect();
    let mut names: Vec<&str> = numbered.iter().map(String::as_str).collect();
    names.extend(["zebra", "Яна", "ABBA", "aardvark"]);
    let mut host = Account::of(&names).host();
    open(&mut host, Route::Artists);
    assert_eq!(host.state.library.artists, Loadable::Loading);
    host.rest();
    let after: Vec<Option<String>> = host.to("GET", "/v1/me/following").iter().map(|request| request.param("after").map(str::to_owned)).collect();
    assert_eq!(after, [None, Some(id("Number66")), Some(id("Number16"))]);
    let there = shown(&host);
    assert_eq!((there.len(), &there[..4]), (120, &["aardvark", "ABBA", "Number0", "Number1"][..]));
    assert_eq!(there[117..], ["Number115", "zebra", "Яна"]);

    // Left and opened again, and an artist's page each way: it is all known.
    for (route, name, follows) in [(Route::Artist(id("ABBA")), "ABBA", true), (Route::Artist(id("Nobody")), "Nobody", false)] {
        open(&mut host, route);
        assert_eq!(followed(&host, name), Some(follows));
        open(&mut host, Route::Artists);
        host.rest();
    }
    host.state.now += 3_500.0;
    host.show(Route::Artists);
    host.rest();
    assert_eq!((lists(&host), questions(&host)), (3, 0));
    host.state.now += 200.0;
    host.show(Route::Artists);
    assert_eq!(shown(&host).len(), 120, "what there is stays up meanwhile");
    host.rest();
    assert_eq!(lists(&host), 6);
}

#[test]
fn the_listener_can_have_them_read_again() {
    let account = Account::of(&["ABBA"]);
    let mut host = account.host();
    open(&mut host, Route::Artists);
    host.rest();
    account.set(&["ABBA", "Air"]);
    host.act(Action::Artists);
    // Pressed twice it is read once.
    host.act(Action::Artists);
    host.rest();
    assert_eq!((lists(&host), shown(&host)), (2, vec!["ABBA", "Air"]));
    // "Reload Library" means these too: at once on their page, and elsewhere once they are looked at.
    host.send(Intent::LoadLibrary);
    host.rest();
    assert_eq!(lists(&host), 3);
    host.state.nav.select(Route::Home);
    host.show(Route::Home);
    host.send(Intent::LoadLibrary);
    host.rest();
    assert_eq!(lists(&host), 3);
    host.state.nav.select(Route::Artists);
    host.show(Route::Artists);
    host.rest();
    assert_eq!(lists(&host), 4);
}

/// One question for one artist, in the whole run.
#[test]
fn an_artists_page_asks_about_that_artist_once() {
    let mut host = Account::of(&["DaftPunk"]).host();
    for (name, follows) in [("DaftPunk", true), ("MassiveAttack", false)] {
        for _ in 0..3 {
            open(&mut host, Route::Artist(id(name)));
            host.rest();
            assert_eq!(followed(&host, name), Some(follows));
            open(&mut host, Route::Home);
        }
    }
    let questions: Vec<String> = host.lines().into_iter().filter(|line| line.contains("contains?uris=spotify:artist")).collect();
    assert_eq!(questions, ["DaftPunk", "MassiveAttack"].map(|name| format!("GET /v1/me/library/contains?uris={}", uri_of(name))));
    assert_eq!(lists(&host), 0);
}

#[test]
fn nothing_is_asked_about_artists_behind_a_hidden_window() {
    let mut host = Account::of(&["DaftPunk"]).host();
    host.state.visible = false;
    host.until("it is hidden", |_| true);
    open(&mut host, Route::Artist(id("DaftPunk")));
    host.rest();
    assert_eq!((questions(&host), followed(&host, "DaftPunk")), (0, None));
    host.state.visible = true;
    host.until("the answer", |host| followed(host, "DaftPunk") == Some(true));
    assert_eq!(questions(&host), 1);

    host.state.visible = false;
    host.until("it is hidden", |_| true);
    open(&mut host, Route::Artists);
    host.rest();
    assert_eq!(lists(&host), 0);
    host.state.visible = true;
    host.until("the artists", |host| host.state.library.artists.ready().is_some());
    assert_eq!(lists(&host), 1);
}

/// Told to wait ten hours, Tint doesn't ask on, and what it has stays up.
#[test]
fn a_long_wait_is_kept_to_and_what_was_there_stays() {
    let (account, waits) = (Account::of(&["ABBA"]), Arc::new(AtomicBool::new(true)));
    let long = waits.clone();
    let mut host = account.host_where(move |request| if request.path == "/v1/me/following" && long.load(SeqCst) { Reply::in_hours(10) } else { None });
    for _ in 0..3 {
        open(&mut host, Route::Artists);
        host.rest();
        assert!(matches!(host.state.library.artists, Loadable::Failed(_)));
        host.state.now += 30.0;
    }
    host.act(Action::Artists);
    host.rest();
    assert_eq!(lists(&host), 1);
    drop(host);

    waits.store(false, SeqCst);
    let long = waits.clone();
    let mut host = account.host_where(move |request| if request.path == "/v1/me/following" && long.load(SeqCst) { Reply::in_hours(10) } else { None });
    open(&mut host, Route::Artists);
    host.rest();
    waits.store(true, SeqCst);
    for _ in 0..3 {
        host.act(Action::Artists);
        host.rest();
        host.state.now += 3_700.0;
        host.show(Route::Artists);
        host.rest();
    }
    assert_eq!((lists(&host), shown(&host)), (2, vec!["ABBA"]));
}

/// Spotify's cursor leads from A to B and back, or on for ever over the same people. Who isn't in what was
/// read until then may be followed all the same, so that is asked about them.
#[test]
fn a_list_that_leads_to_nobody_new_ends_and_isnt_taken_for_whole() {
    let two = |request: &Request| {
        let (name, next) = if request.param("after") == Some("a") { ("Air", "b") } else { ("ABBA", "a") };
        listing(&[name.into()], Some(next))
    };
    let turn = AtomicUsize::new(0);
    let on = move |_: &Request| listing(&["ABBA".into(), "Air".into()], Some(&format!("place-{}", turn.fetch_add(1, SeqCst))));
    let lists_of: [(Box<Handler>, usize); 2] = [(Box::new(two), 3), (Box::new(on), 2)];
    for (list, costs) in lists_of {
        let mut host = Account::of(&["ABBA", "Air", "DaftPunk"]).host_where(move |request| if request.path == "/v1/me/following" { list(request) } else { None });
        open(&mut host, Route::Artists);
        host.rest();
        assert_eq!((lists(&host), shown(&host)), (costs, vec!["ABBA", "Air"]));
        // What it does say counts, and what it doesn't is asked.
        for (name, follows, asked) in [("Air", true, 0), ("DaftPunk", true, 1), ("Nobody", false, 2)] {
            open(&mut host, Route::Artist(id(name)));
            assert_eq!(followed(&host, name), (name == "Air").then_some(true), "{name} before an answer");
            host.rest();
            assert_eq!((followed(&host, name), questions(&host)), (Some(follows), asked), "{name}");
        }
        // It isn't read again for that within its hour, nor is what was asked beside it forgotten when it is.
        open(&mut host, Route::Artists);
        host.rest();
        assert_eq!(lists(&host), costs);
        host.act(Action::Artists);
        host.rest();
        open(&mut host, Route::Artist(id("DaftPunk")));
        host.rest();
        assert_eq!((followed(&host, "DaftPunk"), questions(&host)), (Some(true), 2));
    }
}

/// Forty requests is what a list may cost, in this run and the next.
#[test]
fn a_list_of_more_than_two_thousand_is_read_that_far() {
    let numbered = |from: usize| (from..from + 50).map(|number| format!("Number{number}")).collect::<Vec<String>>();
    let endless = move |request: &Request| {
        let from = request.param("after").map_or(0, |after| after.parse().unwrap());
        if request.path == "/v1/me/following" { listing(&numbered(from), Some(&(from + 50).to_string())) } else { None }
    };
    let (runs, own) = (Runs::new("following-long"), Account::of(&["DaftPunk"]));
    let mut host = ready(runs.first_with(&follows_too(), move |request| endless(request).or_else(|| own.answer(request))));
    open(&mut host, Route::Artists);
    host.rest();
    assert_eq!((lists(&host), shown(&host).len()), (40, 2_000));
    let mut host = ready(runs.next_with(&follows_too(), host));
    open(&mut host, Route::Artists);
    open(&mut host, Route::Artist(id("Number1999")));
    assert_eq!(followed(&host, "Number1999"), Some(true));
    open(&mut host, Route::Artist(id("DaftPunk")));
    host.rest();
    assert_eq!((followed(&host, "DaftPunk"), questions(&host), lists(&host)), (Some(true), 1, 0));
}

/// The window goes out of sight and comes back to the front.
fn back(host: &mut Host) {
    for visible in [false, true] {
        host.state.visible = visible;
        host.until("the window is seen or isn't", |_| true);
        host.rest();
    }
}

/// The window comes back to the front all day, and each time the list was read again from its first page.
#[test]
fn a_list_that_failed_is_left_alone_for_ten_minutes_unless_the_listener_asks() {
    let broken = Arc::new(AtomicBool::new(true));
    let fails = broken.clone();
    let names: Vec<String> = (0..120).map(|number| format!("Number{number}")).collect();
    let account = Account::of(&names.iter().map(String::as_str).collect::<Vec<_>>());
    // Its last page.
    let mut host = account.host_where(move |request| {
        if request.path == "/v1/me/following" && request.param("after") == Some(&id("Number99")) && fails.load(SeqCst) { Reply::status(500) } else { None }
    });
    open(&mut host, Route::Artists);
    host.rest();
    for _ in 0..10 {
        host.state.now += 50.0;
        back(&mut host);
        host.show(Route::Artists);
        host.rest();
        assert!(matches!(host.state.library.artists, Loadable::Failed(_)));
    }
    assert_eq!(lists(&host), 3);
    // "Try again" is at once, and starts the ten minutes anew.
    host.act(Action::Artists);
    host.rest();
    assert_eq!(lists(&host), 6);
    host.state.now += 590.0;
    back(&mut host);
    assert_eq!(lists(&host), 6);
    broken.store(false, SeqCst);
    host.state.now += 20.0;
    back(&mut host);
    assert_eq!((lists(&host), shown(&host).len()), (9, 120));
}

/// "Reload Library" on another page is asking for it as well. The page went on saying why there was no list.
#[test]
fn a_list_that_failed_is_read_again_once_the_library_was_reloaded() {
    let broken = Arc::new(AtomicBool::new(true));
    let fails = broken.clone();
    let mut host = Account::of(&["ABBA"]).host_where(move |request| {
        if request.path == "/v1/me/following" && fails.load(SeqCst) { Reply::status(500) } else { None }
    });
    open(&mut host, Route::Artists);
    host.rest();
    assert!(matches!(host.state.library.artists, Loadable::Failed(_)));
    broken.store(false, SeqCst);
    open(&mut host, Route::Home);
    host.send(Intent::LoadLibrary);
    host.rest();
    open(&mut host, Route::Artists);
    host.rest();
    assert_eq!((lists(&host), host.state.library.artists.ready().map(|artists| titles(artists))), (2, Some(vec!["ABBA"])));
}

/// "Reload Library" is for whoever has changed something elsewhere. What was said of one artist counted on.
#[test]
fn the_library_read_again_asks_about_an_artist_again() {
    let account = Account::of(&["ABBA"]);
    let mut host = account.host();
    for name in ["DaftPunk", "Air"] {
        open(&mut host, Route::Artist(id(name)));
        host.rest();
    }
    account.set(&["ABBA", "Air", "DaftPunk"]);
    host.send(Intent::LoadLibrary);
    host.rest();
    // The page in front at once, and the other when it is looked at.
    assert_eq!((followed(&host, "Air"), questions(&host)), (Some(true), 3));
    open(&mut host, Route::Artist(id("DaftPunk")));
    host.rest();
    assert_eq!((followed(&host, "DaftPunk"), questions(&host)), (Some(true), 4));
}

/// It says neither yes nor no, and "Follow" for somebody who is followed would be wrong.
#[test]
fn an_empty_answer_about_an_artist_is_no_answer() {
    let mut host = Account::of(&["DaftPunk"]).host_where(|request| if request.path == "/v1/me/library/contains" { Reply::json("[]") } else { None });
    open(&mut host, Route::Artist(id("DaftPunk")));
    host.rest();
    assert_eq!((questions(&host), followed(&host, "DaftPunk")), (1, None));
}

/// Nor does it say it any sooner for being asked each time the window comes back to the front. Opening the page
/// again is asking for it.
#[test]
fn an_artist_spotify_says_nothing_of_is_left_alone_for_ten_minutes_unless_their_page_is_opened_again() {
    let broken = Arc::new(AtomicBool::new(true));
    let fails = broken.clone();
    let mut host = Account::of(&["DaftPunk"]).host_where(move |request| {
        if request.path == "/v1/me/library/contains" && fails.load(SeqCst) { Reply::status(500) } else { None }
    });
    open(&mut host, Route::Artist(id("DaftPunk")));
    host.rest();
    for _ in 0..10 {
        host.state.now += 50.0;
        back(&mut host);
    }
    assert_eq!((questions(&host), followed(&host, "DaftPunk")), (1, None));
    // Another has not been asked about.
    open(&mut host, Route::Artist(id("ABBA")));
    host.rest();
    host.state.now += 20.0;
    back(&mut host);
    assert_eq!(questions(&host), 2);
    open(&mut host, Route::Artist(id("DaftPunk")));
    host.rest();
    assert_eq!(questions(&host), 3);
    host.state.now += 590.0;
    back(&mut host);
    assert_eq!(questions(&host), 3);
    broken.store(false, SeqCst);
    host.state.now += 20.0;
    back(&mut host);
    assert_eq!((questions(&host), followed(&host, "DaftPunk")), (4, Some(true)));
}

// MARK: From one run to the next

#[test]
fn the_artists_are_there_at_once_in_the_next_run_and_go_with_the_sign_in() {
    let (runs, account) = (Runs::new("following"), Account::of(&["Air", "ABBA"]));
    let own = account.clone();
    let mut host = ready(runs.first_with(&follows_too(), move |request| own.answer(request)));
    open(&mut host, Route::Artists);
    host.rest();

    let mut host = ready(runs.next_with(&follows_too(), host));
    assert_eq!(shown(&host), ["ABBA", "Air"]);
    open(&mut host, Route::Artists);
    open(&mut host, Route::Artist(id("Air")));
    assert_eq!(followed(&host, "Air"), Some(true));
    host.rest();
    assert_eq!((lists(&host), questions(&host)), (0, 0));

    // Two hours later it is shown at once all the same, read again, and says nothing of an artist until then.
    let spotify = runs.closed(host);
    let answers = Answers::of(&runs.vault).unwrap();
    let kept = answers.followed().unwrap();
    answers.set_followed(&Followed { at: kept.at - 7_200, ..kept });
    runs.vault.flush();
    account.set(&["ABBA"]);
    let mut host = ready(runs.start_with(&follows_too(), spotify));
    assert_eq!(shown(&host), ["ABBA", "Air"]);
    open(&mut host, Route::Artist(id("Air")));
    assert_eq!(followed(&host, "Air"), None);
    host.rest();
    assert_eq!((followed(&host, "Air"), questions(&host), lists(&host)), (Some(false), 1, 0));
    open(&mut host, Route::Artists);
    assert_eq!(shown(&host), ["ABBA", "Air"]);
    host.rest();
    assert_eq!((shown(&host), lists(&host)), (vec!["ABBA"], 1));

    // Signed out, as `Live` does it: nothing is left for whoever signs in next.
    host.session.sign_out();
    shelf::forget(&runs.vault);
    let host = runs.next_with(&follows_too(), host);
    assert_eq!(host.state.library.artists, Loadable::Idle);
}

/// Tint is closed before Spotify has answered a change. Whether it took it isn't known, so the list is kept as
/// an old one.
#[test]
fn a_change_nobody_saw_answered_has_the_list_read_again() {
    let (runs, account, gate) = (Runs::new("following-cut"), Account::of(&["ABBA"]), Gate::default());
    let (own, waits) = (account.clone(), gate.clone());
    let mut host = ready(runs.first_with(&follows_too(), move |request| {
        if request.path == "/v1/me/library" {
            waits.wait();
        }
        own.answer(request)
    }));
    open(&mut host, Route::Artists);
    host.rest();
    open(&mut host, Route::Artist(id("DaftPunk")));
    press(&mut host, "DaftPunk", true);
    runs.vault.flush();
    let answers = Answers::of(&runs.vault).unwrap();
    assert_eq!(answers.followed().map(|kept| (kept.at, kept.artists.len())), Some((0, 2)));
    gate.open();
    host.rest();
    runs.vault.flush();
    let kept = answers.followed().unwrap();
    assert!(kept.at > 0 && titles(&kept.artists) == ["ABBA", "DaftPunk"]);
}

// MARK: Following

#[test]
fn an_artist_is_followed_and_let_go_at_once_on_both_pages() {
    let mut host = Account::of(&["ABBA", "Air"]).host();
    open(&mut host, Route::Artists);
    host.rest();
    open(&mut host, Route::Artist(id("DaftPunk")));
    press(&mut host, "DaftPunk", true);
    // Before Spotify has answered, and pressed again before it was drawn.
    assert_eq!((shown(&host), followed(&host, "DaftPunk")), (vec!["ABBA", "Air", "DaftPunk"], Some(true)));
    press(&mut host, "DaftPunk", true);
    host.rest();
    assert_eq!(told(&host), [format!("PUT {}", uri_of("DaftPunk"))]);
    assert_eq!(host.state.saying(), Some("Added to Artists"));
    press(&mut host, "DaftPunk", false);
    assert_eq!((shown(&host), followed(&host, "DaftPunk")), (vec!["ABBA", "Air"], Some(false)));
    host.rest();
    assert_eq!(told(&host)[1..], [format!("DELETE {}", uri_of("DaftPunk"))]);
    assert_eq!(host.state.saying(), Some("Removed from Artists"));
    // Neither page asked Spotify how that came out.
    open(&mut host, Route::Artists);
    open(&mut host, Route::Artist(id("DaftPunk")));
    host.rest();
    assert_eq!((lists(&host), questions(&host)), (1, 0));
}

#[test]
fn an_artist_spotify_refuses_goes_back_to_what_they_were() {
    let account = Account::of(&["ABBA"]);
    account.refuses.store(true, SeqCst);
    let mut host = account.host();
    // Known from the question about the one artist, and then from the list.
    for listed in [false, true] {
        if listed {
            open(&mut host, Route::Artists);
            host.rest();
        }
        open(&mut host, Route::Artist(id("DaftPunk")));
        host.rest();
        press(&mut host, "DaftPunk", true);
        assert_eq!(followed(&host, "DaftPunk"), Some(true));
        host.rest();
        assert_eq!(followed(&host, "DaftPunk"), Some(false));
        assert_eq!(host.state.saying(), Some("The artists you follow weren't changed. Spotify returned HTTP 500. Try again."));
        // Back and forth with none of it taken.
        for followed in [true, false, true] {
            press(&mut host, "DaftPunk", followed);
        }
        host.rest();
        assert_eq!(followed(&host, "DaftPunk"), Some(false));
    }
    assert_eq!(shown(&host), ["ABBA"]);
    // The list it was known from has grown old since: what it said is still the last that is known.
    press(&mut host, "DaftPunk", true);
    host.state.now += 7_200.0;
    host.rest();
    assert_eq!(followed(&host, "DaftPunk"), Some(false));
}

#[test]
fn the_last_of_several_presses_counts_and_what_spotify_took_of_them() {
    let (account, at) = (Account::of(&["ABBA"]), Arc::new(AtomicUsize::new(0)));
    let asked = at.clone();
    // The second of three is refused, and the third.
    let mut host = account.host_where(move |request| if request.path == "/v1/me/library" && asked.fetch_add(1, SeqCst) > 0 { Reply::status(500) } else { None });
    open(&mut host, Route::Artists);
    host.rest();
    open(&mut host, Route::Artist(id("DaftPunk")));
    for followed in [true, false, true] {
        press(&mut host, "DaftPunk", followed);
    }
    host.rest();
    assert_eq!(at.load(SeqCst), 3);
    assert_eq!((followed(&host, "DaftPunk"), shown(&host)), (Some(true), vec!["ABBA", "DaftPunk"]));
    press(&mut host, "DaftPunk", false);
    host.rest();
    assert_eq!((followed(&host, "DaftPunk"), shown(&host)), (Some(true), vec!["ABBA", "DaftPunk"]));
}

/// Spotify did it, and the connection went before it could say so. Nothing here says how that came out.
#[test]
fn a_change_whose_answer_is_lost_is_asked_about_at_the_next_look() {
    for listed in [false, true] {
        let account = Account::of(&["ABBA"]);
        let (own, cut) = (account.clone(), Arc::new(AtomicBool::new(true)));
        let cuts = cut.clone();
        let mut host = account.host_where(move |request| {
            if request.path != "/v1/me/library" || !cuts.swap(false, SeqCst) {
                return None;
            }
            own.answer(request);
            Reply::lost()
        });
        if listed {
            open(&mut host, Route::Artists);
            host.rest();
        }
        open(&mut host, Route::Artist(id("DaftPunk")));
        host.rest();
        let (asked, read) = (questions(&host), lists(&host));
        press(&mut host, "DaftPunk", true);
        host.rest();
        assert_eq!((told(&host).len(), followed(&host, "DaftPunk")), (1, Some(false)));
        host.show(Route::Artist(id("DaftPunk")));
        host.rest();
        assert_eq!((questions(&host), followed(&host, "DaftPunk")), (asked + 1, Some(true)), "listed: {listed}");
        open(&mut host, Route::Artists);
        host.rest();
        assert_eq!((lists(&host), shown(&host)), (read + 1, vec!["ABBA", "DaftPunk"]), "listed: {listed}");

        // Where the next answer comes, that says how it is, and nothing is asked.
        open(&mut host, Route::Artist(id("DaftPunk")));
        let (asked, read) = (questions(&host), lists(&host));
        cut.store(true, SeqCst);
        press(&mut host, "DaftPunk", false);
        press(&mut host, "DaftPunk", true);
        host.rest();
        host.show(Route::Artist(id("DaftPunk")));
        open(&mut host, Route::Artists);
        host.rest();
        assert_eq!((told(&host).len(), questions(&host), lists(&host)), (3, asked, read), "listed: {listed}");
        assert_eq!(shown(&host), ["ABBA", "DaftPunk"]);
    }
}

/// The list is on its way as that happens, and may be from before it.
#[test]
fn a_list_read_while_an_answer_was_lost_is_read_again() {
    let (account, gate, held) = (Account::of(&["ABBA"]), Gate::default(), Arc::new(AtomicBool::new(false)));
    let (own, waits, holds) = (account.clone(), gate.clone(), held.clone());
    let mut host = account.host_where(move |request| {
        let answer = own.answer(request);
        match request.path.as_str() {
            "/v1/me/library" => Reply::lost(),
            "/v1/me/following" if holds.load(SeqCst) => {
                waits.wait();
                answer
            }
            _ => answer,
        }
    });
    open(&mut host, Route::Artists);
    host.rest();
    held.store(true, SeqCst);
    host.act(Action::Artists);
    host.until("the list is asked for", |host| lists(host) == 2);
    open(&mut host, Route::Artist(id("DaftPunk")));
    press(&mut host, "DaftPunk", true);
    host.until("the answer is lost", |host| host.state.saying().is_some());
    gate.open();
    host.rest();
    host.show(Route::Artist(id("DaftPunk")));
    host.rest();
    assert_eq!((followed(&host, "DaftPunk"), questions(&host)), (Some(true), 1));
    open(&mut host, Route::Artists);
    host.rest();
    assert_eq!((lists(&host), shown(&host)), (3, vec!["ABBA", "DaftPunk"]));
}

/// The list is on its way as an artist is followed, and doesn't have them.
#[test]
fn a_list_from_before_a_change_doesnt_undo_it() {
    let (account, gate, held) = (Account::of(&["ABBA"]), Gate::default(), Arc::new(AtomicBool::new(false)));
    let (own, waits, holds) = (account.clone(), gate.clone(), held.clone());
    let mut host = account.host_where(move |request| {
        let answer = own.answer(request);
        if request.path == "/v1/me/following" && holds.load(SeqCst) {
            waits.wait();
        }
        answer
    });
    open(&mut host, Route::Artists);
    host.rest();
    held.store(true, SeqCst);
    host.act(Action::Artists);
    host.until("the list is asked for", |host| lists(host) == 2);
    open(&mut host, Route::Artist(id("DaftPunk")));
    press(&mut host, "DaftPunk", true);
    host.until("Spotify took it", |host| host.state.saying() == Some("Added to Artists"));
    gate.open();
    host.rest();
    assert_eq!((shown(&host), followed(&host, "DaftPunk")), (vec!["ABBA", "DaftPunk"], Some(true)));
}

/// Nor does an answer about the one artist. The list that said how it is has grown old, so that is asked
/// again, and the button is there meanwhile.
#[test]
fn an_answer_from_before_a_change_doesnt_undo_it() {
    let (account, gate) = (Account::of(&["ABBA"]), Gate::default());
    let (own, waits) = (account.clone(), gate.clone());
    let mut host = account.host_where(move |request| {
        let answer = own.answer(request);
        if request.path == "/v1/me/library/contains" {
            waits.wait();
        }
        answer
    });
    open(&mut host, Route::Artists);
    host.rest();
    open(&mut host, Route::Artist(id("DaftPunk")));
    host.rest();
    host.state.now += 7_200.0;
    host.show(Route::Artist(id("DaftPunk")));
    host.until("the question", |host| questions(host) == 1);
    press(&mut host, "DaftPunk", true);
    host.until("Spotify took it", |host| host.state.saying() == Some("Added to Artists"));
    gate.open();
    host.rest();
    assert_eq!(followed(&host, "DaftPunk"), Some(true));
}

// MARK: A sign-in from before

/// What the listener does in the browser, which goes on by itself: `answer` is what Spotify sends back with them.
fn come_back(answer: &'static str) -> impl Fn(&str) -> bool + Send + 'static {
    move |page| {
        let page = url::Url::parse(page).unwrap();
        let param = |name: &str| page.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned()).unwrap();
        assert!(param("scope").split(' ').any(|scope| scope == "user-follow-modify"));
        let back = url::Url::parse(&param("redirect_uri")).unwrap();
        let line = format!("GET {}?{answer}&state={} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n", back.path(), param("state"));
        std::thread::spawn(move || {
            let mut stream = TcpStream::connect(("127.0.0.1", back.port().unwrap())).unwrap();
            stream.write_all(line.as_bytes()).unwrap();
            let _ = stream.read_to_end(&mut Vec::new());
        });
        true
    }
}

/// Signed in as before Tint could follow anybody, at `account`, with the page of DaftPunk open. `others` is
/// how often Spotify has said who the listener is before the browser answers for somebody else.
fn at_daft_punk(account: &Account, others: usize) -> Host {
    let (own, who) = (account.clone(), AtomicUsize::new(0));
    let api = move |request: &Request| match request.path.as_str() {
        _ if is_code(request) => token(&follows_too(), 3600),
        "/v1/me" if who.fetch_add(1, SeqCst) >= others => Reply::json(r#"{"display_name":"Somebody Else","id":"them","images":[],"type":"user","uri":"spotify:user:them"}"#),
        _ => own.answer(request),
    };
    let scope = format!("{SCOPE} user-follow-read");
    let mut host = ready(Host::allowed(&scope, api, State::default(), Arc::new(|_, _, _| Err(Missing::Engine)), Vault::default()));
    open(&mut host, Route::Artist(id("DaftPunk")));
    host.rest();
    host
}

fn waits_for(name: &str, asking: bool) -> Option<Consent> {
    Some(Consent { artist: uri_of(name), followed: true, asking })
}

#[test]
fn an_old_sign_in_shows_whom_it_follows_and_asks_spotify_once_more_to_change_that() {
    let account = Account::of(&["ABBA"]);
    let mut host = at_daft_punk(&account, usize::MAX);
    assert_eq!(followed(&host, "DaftPunk"), Some(false));
    let before = asked(&host).len();
    press(&mut host, "DaftPunk", true);
    host.rest();
    // Nothing was sent that Spotify would refuse, and the page doesn't say what isn't so.
    assert_eq!((asked(&host).len(), followed(&host, "DaftPunk")), (before, Some(false)));
    assert_eq!(host.state.library.consent, waits_for("DaftPunk", false));
    // A press there, and the artist is followed.
    host.session.allow(&mut host.state, true, come_back("code=made-up"));
    assert_eq!(host.state.library.consent, waits_for("DaftPunk", true));
    host.until("they are followed", |host| host.session.rests() && host.state.saying().is_some());
    assert_eq!((host.state.saying(), followed(&host, "DaftPunk")), (Some("Added to Artists"), Some(true)));
    assert_eq!((told(&host), &host.state.library.consent), (vec![format!("PUT {}", uri_of("DaftPunk"))], &None));
    // One question who that was, beside the change.
    assert_eq!(asked(&host)[before..], ["GET /v1/me".to_owned(), format!("PUT /v1/me/library?uris={}", uri_of("DaftPunk"))]);
    // From here on it is a press like any other, in the same session.
    press(&mut host, "DaftPunk", false);
    host.rest();
    assert_eq!((followed(&host, "DaftPunk"), &host.state.library.consent), (Some(false), &None));
    assert!(!host.session.expired() && host.state.library.account == Some(tint_ui::model::Account::Connected));
}

/// What Spotify's answer to the browser's code may say, and to each new token after it.
fn token(scope: &str, lasts: u32) -> Option<Reply> {
    Reply::json(format!(r#"{{"access_token":"access-2","token_type":"Bearer","expires_in":{lasts},"refresh_token":"another-made-up","scope":"{scope}"}}"#))
}

fn is_code(request: &Request) -> bool {
    request.path == "/api/token" && String::from_utf8_lossy(&request.body).contains("authorization_code")
}

/// A host signed in with all but following, the page of DaftPunk open and Follow pressed, and where its sign-in
/// is kept. Spotify answers as `first` does where that says anything.
fn pressed_at_daft_punk(account: &Account, first: impl Fn(&Request) -> Option<Reply> + Send + Sync + 'static) -> (Host, Arc<MemoryGrantStore>) {
    let own = account.clone();
    let spotify = Spotify::start(Arc::new(move |request: &Request| first(request).or_else(|| own.answer(request))));
    let grant = Grant { client_id: "0123456789abcdef0123456789abcdef".into(), refresh_token: "made-up-refresh-token".into(), scope: Some(SCOPE.into()) };
    let store = Arc::new(MemoryGrantStore::holding(grant));
    let (wake, woken) = waker();
    let (vault, mut state) = (Vault::default(), State::default());
    let client = Client::new(&Tokens::new(Endpoints::local(spotify.port), store.clone()));
    let setup = Setup::among(client, Remote::local(spotify.port), Source::local(spotify.port), crate::alike::Source::local(spotify.port), Arc::new(|_, _, _| Err(Missing::Engine)), vault.clone(), Keeper::new(vault));
    let session = Session::open(setup, Covers::new(Pictures::default, wake.clone()), &mut state, wake);
    let mut host = ready(Host { spotify, session, state, woken });
    open(&mut host, Route::Artist(id("DaftPunk")));
    host.rest();
    press(&mut host, "DaftPunk", true);
    (host, store)
}

const NOT_GIVEN: &str = "Spotify didn't give Tint the permission. Nothing was changed.";

/// Spotify may give less than it was asked for. A sign-in that can no longer play or edit, or that still can't
/// follow, isn't worth the one there is.
#[test]
fn a_sign_in_that_allows_less_doesnt_take_the_place_of_the_one_in_use() {
    let without = |left_out: &str| follows_too().split(' ').filter(|scope| !left_out.split(' ').any(|out| out == *scope)).collect::<Vec<_>>().join(" ");
    for left_out in ["user-follow-modify", "user-modify-playback-state", "playlist-modify-private"] {
        let given = without(left_out);
        let (mut host, store) = pressed_at_daft_punk(&Account::of(&["ABBA"]), move |request| if is_code(request) { token(&given, 3600) } else { None });
        let (kept, before) = (store.current(), asked(&host).len());
        host.session.allow(&mut host.state, true, come_back("code=made-up"));
        host.until("it is said", |host| host.state.saying().is_some());
        assert_eq!(host.state.saying(), Some(NOT_GIVEN), "without {left_out}");
        host.rest();
        assert_eq!((asked(&host).len(), store.current(), store.saves()), (before, kept, 0), "without {left_out}");
        assert_eq!((host.state.library.consent.clone(), followed(&host, "DaftPunk")), (waits_for("DaftPunk", false), Some(false)));
        let tokens = host.session.client().tokens();
        assert!(tokens.has_playback_controls() && tokens.has_playlist_editing());
        goes_on(&mut host);
    }
}

/// The token of the new sign-in is used up at once, and the next one allows less: before the new sign-in took the
/// place of the old, and after.
#[test]
fn nobody_is_followed_with_a_token_that_doesnt_allow_it() {
    for refreshes in [0, 1] {
        let (turn, wide) = (AtomicUsize::new(0), follows_too());
        let (mut host, store) = pressed_at_daft_punk(&Account::of(&["ABBA"]), move |request| {
            let renews = String::from_utf8_lossy(&request.body).contains("another-made-up");
            match () {
                _ if is_code(request) => token(&follows_too(), 1),
                _ if request.path == "/api/token" && renews => token(if turn.fetch_add(1, SeqCst) < refreshes { &wide } else { SCOPE }, 1),
                _ => None,
            }
        });
        host.session.allow(&mut host.state, true, come_back("code=made-up"));
        if refreshes == 1 {
            let deadline = Instant::now() + Duration::from_secs(5);
            while store.saves() == 0 {
                assert!(Instant::now() < deadline, "the new sign-in never came");
                std::thread::sleep(Duration::from_millis(5));
            }
            // Something else asks first.
            host.session.client().me().unwrap();
            assert!(!host.session.client().has_following_permission());
        }
        host.until("it is said", |host| host.state.saying().is_some());
        host.rest();
        assert_eq!((host.state.saying(), told(&host)), (Some(NOT_GIVEN), Vec::new()), "after {refreshes}");
        assert_eq!((host.state.library.consent.clone(), followed(&host, "DaftPunk")), (waits_for("DaftPunk", false), Some(false)));
        if refreshes == 0 {
            assert_eq!((store.current().unwrap().refresh_token.as_str(), store.saves()), ("made-up-refresh-token", 0));
        }
    }
}

/// The listener has been to the browser and back, and isn't sent there again for a moment's trouble.
#[test]
fn a_new_sign_in_outlives_a_moment_in_which_spotify_cant_say_whose_it_is() {
    type Trouble = fn() -> Option<Reply>;
    // What goes wrong, how often, and how often that is asked.
    let troubles: [(Trouble, usize, bool, usize); 6] = [
        (Reply::lost, 2, true, 3),
        (|| Reply::status(503), 2, true, 3),
        (|| Reply::status(429).map(|reply| Reply { wait: 1, ..reply }), 2, true, 3),
        (|| Reply::status(503), usize::MAX, false, 3),
        // No moment's trouble, either of them.
        (|| Reply::in_hours(10), usize::MAX, false, 1),
        (|| Reply::status(403), usize::MAX, false, 1),
    ];
    // Side by side, since each waits.
    std::thread::scope(|scope| {
        for (at, (trouble, times, comes, asks)) in troubles.into_iter().enumerate() {
            scope.spawn(move || {
                let (since, turn) = (Arc::new(AtomicBool::new(false)), AtomicUsize::new(0));
                let come = since.clone();
                let (mut host, store) = pressed_at_daft_punk(&Account::of(&["ABBA"]), move |request| {
                    if is_code(request) {
                        come.store(true, SeqCst);
                        return token(&follows_too(), 3600);
                    }
                    let fails = request.path == "/v1/me" && come.load(SeqCst) && turn.fetch_add(1, SeqCst) < times;
                    if fails { trouble() } else { None }
                });
                let before = host.to("GET", "/v1/me").len();
                host.session.allow(&mut host.state, true, come_back("code=made-up"));
                host.until("it is said", |host| host.session.rests() && host.state.saying().is_some());
                assert_eq!(host.to("GET", "/v1/me").len() - before, asks, "trouble {at}");
                assert_eq!((followed(&host, "DaftPunk"), told(&host).len(), store.saves()), (Some(comes), usize::from(comes), usize::from(comes)), "trouble {at}");
                assert_eq!(host.state.library.consent, if comes { None } else { waits_for("DaftPunk", false) }, "trouble {at}");
            });
        }
    });
}

/// The browser takes its time, and the listener goes on: each artist they pressed meanwhile is followed or let go
/// after it, once, the way they were pressed last.
#[test]
fn everybody_pressed_while_the_browser_asks_is_followed_after_it() {
    let account = Account::of(&["ABBA", "Air"]);
    let (mut host, _) = pressed_at_daft_punk(&account, |request| if is_code(request) { token(&follows_too(), 3600) } else { None });
    let (send, came) = mpsc::channel::<String>();
    host.session.allow(&mut host.state, true, move |page| send.send(page.to_owned()).is_ok());
    for (name, follows) in [("ABBA", false), ("Zaz", true), ("DaftPunk", true), ("Zaz", true)] {
        open(&mut host, Route::Artist(id(name)));
        host.rest_but_for_the_browser(name);
        press(&mut host, name, follows);
        assert_eq!(host.state.library.consent.as_ref().map(|consent| (consent.artist.clone(), consent.asking)), Some((uri_of(name), true)));
    }
    // Two are followed on a phone meanwhile, and wanted no longer, and one of them is let go there too.
    for name in ["Moby", "Burial"] {
        open(&mut host, Route::Artist(id(name)));
        host.rest_but_for_the_browser(name);
        press(&mut host, name, true);
    }
    account.set(&["ABBA", "Air", "Burial", "Moby"]);
    open(&mut host, Route::Artists);
    host.until("the list", |host| followed(host, "Moby") == Some(true));
    press(&mut host, "Moby", false);
    press(&mut host, "Burial", false);
    account.set(&["ABBA", "Air", "Moby"]);
    host.act(Action::Artists);
    host.until("the list again", |host| followed(host, "Burial") == Some(false));
    assert!(told(&host).is_empty());

    assert!(come_back("code=made-up")(&came.recv().unwrap()));
    host.until("all of them", |host| host.session.rests() && told(host).len() >= 4);
    let mut sent = told(&host);
    sent.sort();
    let mut wanted = [("PUT", "DaftPunk"), ("PUT", "Zaz"), ("DELETE", "ABBA"), ("DELETE", "Moby")].map(|(how, name)| format!("{how} {}", uri_of(name)));
    wanted.sort();
    assert_eq!(sent, wanted);
    assert_eq!((shown(&host), &host.state.library.consent), (vec!["Air", "DaftPunk", "Zaz"], &None));
}

/// The sign-in there is goes on as if nothing had been asked.
fn goes_on(host: &mut Host) {
    let known = host.to("GET", "/v1/me/playlists").len();
    host.send(Intent::LoadLibrary);
    host.until("the library again", |host| host.to("GET", "/v1/me/playlists").len() == known + 1 && host.session.rests() && host.settled());
    assert!(!host.session.expired() && host.state.library.home.ready().is_some());
    assert_eq!(host.state.library.account, Some(tint_ui::model::Account::Connected));
    assert!(host.session.client().tokens().client_id().is_some() && !host.session.client().has_following_permission());
    assert!(told(host).is_empty());
}

#[test]
fn a_listener_who_says_no_in_the_browser_loses_nothing() {
    let mut host = at_daft_punk(&Account::of(&["ABBA"]), usize::MAX);
    press(&mut host, "DaftPunk", true);
    host.session.allow(&mut host.state, true, come_back("error=access_denied"));
    host.until("it is said", |host| host.state.saying().is_some());
    assert_eq!(host.state.saying(), Some("Spotify sign-in was cancelled."));
    // To be tried again from, or left alone.
    assert_eq!(host.state.library.consent, waits_for("DaftPunk", false));
    goes_on(&mut host);
    host.session.allow(&mut host.state, false, |_| true);
    assert_eq!(host.state.library.consent, None);
}

/// They had left the page of the one they pressed, whose note was gone from sight. That one waited on all the
/// same, and was followed with the next that Spotify was asked for, whether that was pressed after the no or before it.
#[test]
fn whoever_was_pressed_before_a_no_in_the_browser_isnt_followed_with_somebody_else() {
    for before in [false, true] {
        let mut host = at_daft_punk(&Account::of(&["ABBA"]), usize::MAX);
        press(&mut host, "DaftPunk", true);
        let (send, came) = mpsc::channel::<String>();
        host.session.allow(&mut host.state, true, move |page| send.send(page.to_owned()).is_ok());
        open(&mut host, Route::Artist(id("Air")));
        host.rest_but_for_the_browser("Air");
        if before {
            press(&mut host, "Air", true);
        }
        assert!(come_back("error=access_denied")(&came.recv().unwrap()));
        host.until("it is said", |host| host.state.saying().is_some());
        if !before {
            press(&mut host, "Air", true);
        }
        assert_eq!(host.state.library.consent, waits_for("Air", false));
        host.session.allow(&mut host.state, true, come_back("code=made-up"));
        host.until("somebody is followed", |host| host.session.rests() && !told(host).is_empty());
        assert_eq!(told(&host), [format!("PUT {}", uri_of("Air"))]);
    }
}

#[test]
fn a_sign_in_given_up_here_loses_nothing_and_opens_the_same_page_again_until_then() {
    let mut host = at_daft_punk(&Account::of(&["ABBA"]), usize::MAX);
    press(&mut host, "DaftPunk", true);
    let pages = Arc::new(Mutex::new(Vec::new()));
    let browse = || {
        let pages = pages.clone();
        move |page: &str| {
            pages.lock().unwrap().push(page.to_owned());
            true
        }
    };
    host.session.allow(&mut host.state, true, browse());
    host.until("the browser", |_| pages.lock().unwrap().len() == 1);
    // It was closed there.
    host.session.allow(&mut host.state, true, browse());
    host.until("the browser again", |_| pages.lock().unwrap().len() == 2);
    assert!(pages.lock().unwrap().windows(2).all(|two| two[0] == two[1]), "it was another page");
    // The page is left meanwhile, and Spotify still asks.
    open(&mut host, Route::Home);
    assert_eq!(host.state.library.consent, waits_for("DaftPunk", true));
    host.session.allow(&mut host.state, false, browse());
    host.rest();
    assert_eq!((&host.state.library.consent, host.state.saying()), (&None, None));
    goes_on(&mut host);
}

#[test]
fn another_account_in_the_browser_isnt_taken_for_the_listeners() {
    let mut host = at_daft_punk(&Account::of(&["ABBA"]), 1);
    press(&mut host, "DaftPunk", true);
    host.session.allow(&mut host.state, true, come_back("code=made-up"));
    host.until("it is said", |host| host.state.saying().is_some());
    assert_eq!(host.state.saying(), Some("The browser is signed in to another Spotify account. Choose the one Tint uses there."));
    assert_eq!((host.state.library.consent.clone(), followed(&host, "DaftPunk")), (waits_for("DaftPunk", false), Some(false)));
    goes_on(&mut host);
}

#[test]
fn a_note_nobody_pressed_goes_with_its_page() {
    let mut host = at_daft_punk(&Account::of(&["ABBA"]), usize::MAX);
    press(&mut host, "DaftPunk", true);
    open(&mut host, Route::Home);
    assert_eq!(host.state.library.consent, None);
    // With nothing asked for there is nothing to open.
    host.session.allow(&mut host.state, true, |_| panic!("the browser was opened"));
    host.rest();
}

/// The session has no browser of its own: the window's is sent there.
#[test]
fn the_press_reaches_the_computers_browser() {
    #[derive(Default)]
    struct Browser(Mutex<Vec<String>>);
    impl Computer for Browser {
        fn soloist(&self, _: Option<std::path::PathBuf>) -> Option<String> {
            None
        }

        fn browse(&self, page: &str) -> bool {
            self.0.lock().unwrap().push(page.to_owned());
            true
        }
    }
    let mut host = at_daft_punk(&Account::of(&["ABBA"]), usize::MAX);
    press(&mut host, "DaftPunk", true);
    let Host { spotify: _spotify, session, mut state, woken } = host;
    let computer = Arc::new(Browser::default());
    let mut live = Live::on(computer.clone(), session, Vault::default(), Arc::new(|| {}));
    live.send(&mut state, Intent::Library(Action::Allow(true)));
    let deadline = Instant::now() + Duration::from_secs(5);
    while computer.0.lock().unwrap().is_empty() {
        assert!(Instant::now() < deadline, "the browser was never opened");
        let _ = woken.recv_timeout(Duration::from_millis(20));
    }
    live.send(&mut state, Intent::Library(Action::Allow(false)));
    assert_eq!(state.library.consent, None);
}
