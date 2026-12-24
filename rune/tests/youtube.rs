//! YouTube Music's page against a backend that only writes down what it is
//! asked: where the web view goes, which bar is under it, and what is sent.
//! There is no web view here. The slot one would sit in is laid out all the same.

use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, NativeView, Runtime};
use tint_ui::app::{self, Backend, Intent, State, Tint};
use tint_ui::model::{AlbumRef, Track};
use tint_ui::navigation::{Service, Surface};
use tint_ui::player::Notice;
use tint_ui::settings::{Language, Size};
use tint_ui::transport::Playback;
use tint_ui::youtube::{Action, Stage};

const FRAME: f64 = 1.0 / 60.0;

#[derive(Default)]
struct Recorder {
    log: Vec<Intent>,
    changed: bool,
}

impl Backend for Recorder {
    fn send(&mut self, _: &mut State, intent: Intent) {
        self.log.push(intent);
    }

    fn poll(&mut self, _: &mut State) -> bool {
        std::mem::take(&mut self.changed)
    }
}

/// Changes the state the way a backend does: between frames, saying so at the next poll.
fn arrive(runtime: &mut Runtime<Tint>, change: impl FnOnce(&mut State)) {
    change(&mut runtime.state);
    runtime.state.backend::<Recorder>().expect("the recorder").changed = true;
    runtime.frame(FRAME);
}

/// The window with YouTube Music chosen, before the site was ever opened.
fn chosen() -> Tint {
    let mut app = Tint::new(Recorder::default());
    app.settings.size = Size::Compact;
    app.nav.show_service(Service::YouTubeMusic);
    app
}

/// The site, loaded, with nothing left to ask about its look.
fn opened() -> Tint {
    let mut app = asked_for_a_look();
    app.settings.youtube_look_asked = true;
    app
}

/// The site, loaded for the first time.
fn asked_for_a_look() -> Tint {
    let mut app = chosen();
    app.youtube.stage = Stage::Ready;
    let slot = NativeView::new();
    // With the site in it, it can be given the keyboard.
    slot.set_occupied(true);
    app.youtube.slot = Some(slot);
    app.youtube.host = Some("music.youtube.com".into());
    app
}

fn runtime(init: fn() -> Tint) -> Runtime<Tint> {
    let spec = AppSpec { poll: Some(app::poll), on_key: Some(app::on_key), ..AppSpec::new("test", app::SIZE, init, app::view) };
    let mut runtime = App::new(spec).on_visibility(app::on_visibility).on_key_capture(app::on_key_capture).headless_runtime(app::SIZE, Env { system_dark: true, scale: 1.0 });
    runtime.frame(0.0);
    runtime.frame(FRAME);
    runtime
}

fn shows(runtime: &Runtime<Tint>, key: &str) -> bool {
    runtime.presented(key).is_some()
}

fn rect(runtime: &Runtime<Tint>, key: &str) -> [f32; 4] {
    runtime.presented(key).unwrap_or_else(|| panic!("missing {key}")).0
}

fn tap(runtime: &mut Runtime<Tint>, key: &str) {
    let [x, y, w, h] = rect(runtime, key);
    runtime.pointer_down(x + w / 2.0, y + h / 2.0);
    runtime.pointer_up(x + w / 2.0, y + h / 2.0);
    runtime.frame(FRAME);
}

fn press(runtime: &mut Runtime<Tint>, key: Key) {
    let mods = Mods { cmd: matches!(key, Key::Command(_)), ..Mods::default() };
    runtime.key(KeyEvent { key, mods });
    runtime.frame(FRAME);
}

/// Everything sent since the last look, but for the page announcements every window makes.
fn sent(runtime: &mut Runtime<Tint>) -> Vec<Intent> {
    let log = std::mem::take(&mut runtime.state.backend::<Recorder>().expect("the recorder").log);
    log.into_iter().filter(|intent| !matches!(intent, Intent::Show { .. })).collect()
}

fn asked(action: Action) -> Vec<Intent> {
    vec![Intent::YouTube(action)]
}

/// The words an element shows.
fn reads(runtime: &Runtime<Tint>, key: &str) -> String {
    let element = runtime.elements().into_iter().find(|element| element.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"));
    element.text.unwrap_or_default().to_string()
}

/// Lets one look give way to the other, which it does as any page to the next: the site is away for a blink,
/// and then has its new place at once, whole, for it is laid out again at every size it is given.
fn in_one_step(runtime: &mut Runtime<Tint>) {
    let mut places = Vec::new();
    for frame in 0..40 {
        let views = runtime.native_views();
        assert!(views.len() == 1 || views.is_empty() && frame < 8, "{} web views at frame {frame}", views.len());
        places.extend(views.iter().map(|view| view.rect));
        places.dedup();
        assert!(places.len() < 2, "frame {frame}: {places:?}");
        runtime.frame(FRAME);
    }
    assert!(runtime.native_views()[0].occluders.is_empty(), "nothing is left over it");
}

fn song(service: Service) -> impl FnOnce(&mut State) {
    move |state| {
        state.player.service = service;
        state.player.transport.playback = Playback::Playing;
        state.player.track = Some(Track {
            uri: format!("{}:track:a", service.scheme()),
            name: "A song".into(),
            artists: Vec::new(),
            album: None,
            duration_ms: 200_000.0,
            explicit: false,
            art: None,
            playable: true,
        });
    }
}

#[test]
fn the_card_beside_the_sidebar_signs_in_or_goes_on_without_an_account() {
    let mut runtime = runtime(chosen);
    assert!(shows(&runtime, "service-spotify") && shows(&runtime, "bar"));
    assert!(runtime.native_views().is_empty());
    for (button, action) in [("youtube-signin", Action::SignIn), ("youtube-open", Action::Open)] {
        tap(&mut runtime, button);
        assert_eq!(sent(&mut runtime), asked(action));
    }
    // Signed out a moment ago: what the site kept is still being removed.
    arrive(&mut runtime, |state| state.youtube.stage = Stage::Clearing);
    assert!(shows(&runtime, "youtube-clearing"));
    for button in ["youtube-signin", "youtube-open"] {
        tap(&mut runtime, button);
        assert!(sent(&mut runtime).is_empty(), "{button}");
    }
}

#[test]
fn the_first_run_goes_straight_to_googles_page() {
    let mut runtime = runtime(|| {
        let mut app = chosen();
        app.nav.show_service(Service::Spotify);
        app.nav.show(Surface::Lyrics);
        app
    });
    runtime.update(tint_ui::youtube::begin);
    runtime.frame(FRAME);
    assert_eq!((runtime.state.nav.surface(), runtime.state.nav.service()), (Surface::Library, Service::YouTubeMusic));
    assert_eq!(sent(&mut runtime), asked(Action::SignIn));
}

/// The strip above Google's pages: what to do, whose page it is, and the way back. Nothing else.
#[test]
fn over_googles_pages_there_is_one_thing_to_do_and_one_way_back() {
    let mut runtime = runtime(chosen);
    // From the press on, while the page is still on its way.
    arrive(&mut runtime, |state| {
        let slot = NativeView::new();
        slot.set_occupied(true);
        (state.youtube.stage, state.youtube.slot, state.youtube.signing_in) = (Stage::Loading, Some(slot), true);
    });
    assert_eq!(reads(&runtime, "youtube-title"), "Step 1 of 2 · Sign in with your Google account");
    assert!(shows(&runtime, "youtube-coming"));
    let place = runtime.native_views()[0].rect;
    arrive(&mut runtime, |state| (state.youtube.stage, state.youtube.host) = (Stage::Ready, Some("accounts.google.com".into())));
    assert!(!shows(&runtime, "youtube-coming"));
    assert_eq!(runtime.native_views()[0].rect, place, "Google's page is laid out once");
    assert_eq!(reads(&runtime, "youtube-host"), "accounts.google.com");
    for other in ["youtube-leave", "youtube-reload", "youtube-account", "youtube-look", "youtube-redraw", "service-spotify"] {
        assert!(!shows(&runtime, other), "{other}");
    }
    let mut told = |change: fn(&mut State)| {
        arrive(&mut runtime, change);
        (reads(&runtime, "youtube-title"), reads(&runtime, "youtube-about"))
    };
    let words = |title: &str, about: &str| (title.to_owned(), about.to_owned());
    assert_eq!(told(|state| state.youtube.passkey = true), words("Passkeys don’t work here", "Press “Try another way” on the page, then use your password or a code."));
    assert_eq!(told(|state| state.youtube.passkey = false).1, "This is Google’s own page. Tint never sees your password.");
    assert_eq!(told(|state| state.youtube.host = Some("consent.youtube.com".into())), words("Google asks about cookies", "Choose either one at the bottom of the page: the music comes next."));
    // Who has said how the site shall look has one step and no count of them.
    assert_eq!(told(|state| (state.youtube.host, state.settings.youtube_look_asked) = (Some("accounts.google.com".into()), true)).0, "Sign in with your Google account");
    tap(&mut runtime, "youtube-signin-back");
    assert_eq!(sent(&mut runtime), asked(Action::Leave));
    // A page that didn't come, over the one before it: said in the strip, which can ask for it again.
    arrive(&mut runtime, |state| state.youtube.stage = Stage::Failed);
    assert_eq!([reads(&runtime, "youtube-title"), reads(&runtime, "youtube-about")], ["Couldn’t load the page", "Check your connection, then try again."]);
    assert_eq!((runtime.native_views().len(), shows(&runtime, "youtube-number")), (1, false));
    tap(&mut runtime, "youtube-reload");
    assert_eq!(sent(&mut runtime), asked(Action::Reload));
    // And with nothing before it: said in the middle, with the way back where it was.
    arrive(&mut runtime, |state| state.youtube.host = None);
    assert!(runtime.native_views().is_empty() && shows(&runtime, "youtube-signin-back"));
    tap(&mut runtime, "youtube-retry");
    assert_eq!(sent(&mut runtime), asked(Action::Reload));
}

/// Once, at the first look at the site, and either answer is the last word.
#[test]
fn the_site_is_redrawn_or_left_as_it_is_by_one_press_and_never_asked_about_again() {
    for (button, original) in [("youtube-redraw", false), ("youtube-keep", true)] {
        let mut runtime = runtime(asked_for_a_look);
        arrive(&mut runtime, |state| state.youtube.came_in = true);
        assert_eq!(reads(&runtime, "youtube-title"), "Step 2 of 2 · Let Tint redraw YouTube Music");
        assert_eq!(reads(&runtime, "youtube-about"), "You’re in. You can switch back at any time.");
        tap(&mut runtime, button);
        assert_eq!((runtime.state.settings.youtube_original, runtime.state.settings.youtube_look_asked), (original, true));
        in_one_step(&mut runtime);
        assert!(!shows(&runtime, "youtube-step") && sent(&mut runtime).is_empty());
        assert_eq!((shows(&runtime, "service-spotify"), shows(&runtime, "youtube-look")), (!original, original), "{button}");
        // Back to YouTube's look by the menu, and the question doesn't come back with it.
        runtime.update(|app, _| tint_ui::youtube::redraw(app, false));
        runtime.frame(FRAME);
        in_one_step(&mut runtime);
        assert!(shows(&runtime, "youtube-look") && !shows(&runtime, "youtube-step"));
        tap(&mut runtime, "youtube-look");
        in_one_step(&mut runtime);
        assert!(tint_ui::youtube::dressed(&runtime.state) && shows(&runtime, "service-spotify"));
    }
}

#[test]
fn nobody_is_told_that_they_are_in_who_isnt_and_a_chosen_look_is_not_asked_about() {
    let mut runtime = runtime(asked_for_a_look);
    let offer = "Let Tint redraw YouTube Music";
    for (came_in, signed_in) in [(false, None), (false, Some(false)), (true, Some(false)), (false, Some(true))] {
        arrive(&mut runtime, |state| (state.youtube.came_in, state.youtube.signed_in) = (came_in, signed_in));
        assert_eq!(reads(&runtime, "youtube-title"), offer, "{came_in} {signed_in:?}");
    }
    // The strip keeps the way to the other service, whose sidebar the site has the room of.
    tap(&mut runtime, "youtube-leave");
    assert_eq!(runtime.state.nav.service(), Service::Spotify);
    press(&mut runtime, Key::Command('2'));
    // What went wrong is said first, and a site that has changed can't be redrawn.
    for change in [|state: &mut State| state.youtube.stage = Stage::Failed, |state: &mut State| (state.youtube.stage, state.youtube.strange) = (Stage::Ready, true)] {
        arrive(&mut runtime, change);
        assert!(!shows(&runtime, "youtube-step") && shows(&runtime, "youtube-host"));
    }
    // Chosen in Settings, before the question or instead of it.
    arrive(&mut runtime, |state| (state.youtube.strange, state.settings.youtube_original) = (false, false));
    assert!(!shows(&runtime, "youtube-step") && tint_ui::youtube::dressed(&runtime.state));
}

/// While the first page is on its way the room says so in its middle, in either look.
#[test]
fn the_room_of_the_site_says_what_is_on_its_way() {
    let mut runtime = runtime(asked_for_a_look);
    let place = runtime.native_views()[0].rect;
    for original in [true, false] {
        arrive(&mut runtime, |state| {
            state.settings.youtube_original = original;
            (state.youtube.stage, state.youtube.host) = (Stage::Loading, None);
        });
        let ([x, y, w, h], [left, top, width, height]) = (rect(&runtime, "youtube-coming"), runtime.native_views()[0].rect);
        assert!((x + w / 2.0 - left - width / 2.0).abs() < 1.0 && (y + h / 2.0 - top - height / 2.0).abs() < 1.0, "in the middle");
        // Windows' web view is a dark plate by then, and this is cut out of it: this and no more.
        let over: Vec<_> = runtime.native_views()[0].occluders.iter().map(|over| over.rect).collect();
        assert!(!over.is_empty() && over.iter().all(|over| over[0] >= x - 1.0 && over[1] >= y - 1.0 && over[0] + over[2] <= x + w + 1.0 && over[1] + over[3] <= y + h + 1.0), "{over:?}");
        if original {
            assert_eq!([left, top, width, height], place, "the room of the question is there from the start");
        }
        arrive(&mut runtime, |state| (state.youtube.stage, state.youtube.host) = (Stage::Ready, Some("music.youtube.com".into())));
        assert!(!shows(&runtime, "youtube-coming") && runtime.native_views()[0].occluders.is_empty());
    }
}

#[test]
fn the_site_has_the_sidebars_room_and_its_own_bar_until_a_spotify_song_needs_tints() {
    let mut runtime = runtime(opened);
    assert!(!shows(&runtime, "service-spotify") && !shows(&runtime, "bar"));
    let slot = runtime.state.youtube.slot.clone().unwrap();
    let whole = {
        let [view] = runtime.native_views() else { panic!("one web view") };
        assert_eq!((view.view_id, view.inert, view.occluders.len()), (slot.id(), false, 0));
        view.rect
    };
    let margin = runtime.state.scale().margin;
    assert_eq!((whole[0], whole[0] + whole[2]), (margin, app::SIZE.0 - margin));
    assert_eq!(whole[1] + whole[3], app::SIZE.1 - margin);
    // The site's own song: its bar is the one that controls it.
    arrive(&mut runtime, song(Service::YouTubeMusic));
    assert!(!shows(&runtime, "bar"));
    // A Spotify song, which the site's bar can't pause. The page makes room, or the bar would be a hole in it.
    arrive(&mut runtime, song(Service::Spotify));
    let bar = rect(&runtime, "bar");
    let shorter = {
        let [view] = runtime.native_views() else { panic!("one web view") };
        assert!(view.occluders.is_empty());
        assert!(view.rect[1] + view.rect[3] <= bar[1]);
        view.rect
    };
    // In one step, though the bar fades in: every size on the way would lay the site out again.
    for _ in 0..30 {
        runtime.frame(FRAME);
        assert_eq!(runtime.native_views()[0].rect, shorter);
    }
}

/// A view of the system's is over everything drawn, a sheet as well.
#[test]
fn the_site_makes_way_for_settings() {
    let mut runtime = runtime(opened);
    press(&mut runtime, Key::Command(','));
    assert!(shows(&runtime, "settings") && runtime.native_views().is_empty());
    // The page behind hears nothing meanwhile.
    press(&mut runtime, Key::Command('['));
    assert!(sent(&mut runtime).is_empty());
    press(&mut runtime, Key::Escape);
    assert_eq!(runtime.native_views().len(), 1);
}

#[test]
fn the_wave_that_play_sends_leaves_the_site_in_view() {
    let mut runtime = runtime(opened);
    arrive(&mut runtime, |state| {
        song(Service::Spotify)(state);
        state.player.transport.playback = Playback::Paused;
    });
    // It crosses the whole window, and whatever is drawn over a web view is cut out of
    // it. The button's own tip, a small thing at the page's foot, is all that may be.
    tap(&mut runtime, "play");
    for _ in 0..70 {
        let view = &runtime.native_views()[0];
        assert!(view.occluders.iter().all(|over| over.rect[2] < view.rect[2] / 4.0), "{:?}", view.occluders);
        runtime.frame(FRAME);
    }
    press(&mut runtime, Key::Command('1'));
    tap(&mut runtime, "play");
    assert!(shows(&runtime, "ripple"));
}

#[test]
fn the_web_view_is_kept_while_another_page_shows() {
    let mut runtime = runtime(opened);
    arrive(&mut runtime, song(Service::YouTubeMusic));
    let slot = runtime.state.youtube.slot.clone().unwrap();
    for leave in [Surface::NowPlaying, Surface::Lyrics] {
        arrive(&mut runtime, |state| state.nav.show(leave));
        assert!(runtime.native_views().is_empty());
        arrive(&mut runtime, |state| state.nav.show(Surface::Library));
        assert_eq!(runtime.native_views()[0].view_id, slot.id());
    }
    // Spotify's pages, under Tint's bar with the site's song in it.
    tap(&mut runtime, "youtube-leave");
    assert_eq!(runtime.state.nav.service(), Service::Spotify);
    assert!(runtime.native_views().is_empty() && shows(&runtime, "bar") && shows(&runtime, "service-youtube"));
    assert!(sent(&mut runtime).is_empty());
    // The bar comes in with the page.
    let fades = |runtime: &mut Runtime<Tint>| {
        for _ in 0..40 {
            runtime.frame(FRAME);
        }
    };
    fades(&mut runtime);
    // What the site plays next is on the site. Spotify's queue has a panel in the toolbar.
    tap(&mut runtime, "bar-queue");
    assert_eq!(sent(&mut runtime), asked(Action::Queue));
    arrive(&mut runtime, song(Service::Spotify));
    fades(&mut runtime);
    assert!(shows(&runtime, "bar-lyrics") && !shows(&runtime, "bar-queue"));
}

/// Everywhere else Tint's bar is what opens the player, and the site's page is without it.
#[test]
fn the_player_is_a_press_away_from_the_sites_page_whichever_bar_is_there() {
    let mut runtime = runtime(opened);
    let turns = |runtime: &mut Runtime<Tint>| (0..40).for_each(|_| _ = runtime.frame(FRAME));
    for (service, way, other) in [(Service::YouTubeMusic, "youtube-player", "bar-open"), (Service::Spotify, "bar-open", "youtube-player")] {
        arrive(&mut runtime, song(service));
        turns(&mut runtime);
        assert!(shows(&runtime, way) && !shows(&runtime, other), "{service:?}");
        tap(&mut runtime, way);
        assert!(runtime.state.nav.surface() == Surface::NowPlaying && runtime.native_views().is_empty(), "{service:?}");
        turns(&mut runtime);
        assert!(runtime.accessibility_tree().nodes.iter().any(|(_, node)| node.label() == Some("Back to YouTube Music")));
        tap(&mut runtime, "back");
        turns(&mut runtime);
        assert_eq!((runtime.state.nav.surface(), runtime.native_views().len()), (Surface::Library, 1), "{service:?}");
    }
}

/// Google's page puts the caret in its field, and nobody saw one there: what was typed went to Tint's window,
/// which opened the search at the first F of an address.
#[test]
fn who_is_sent_to_googles_page_types_there_at_once() {
    let mut runtime = runtime(chosen);
    let theirs = |runtime: &mut Runtime<Tint>| {
        let mut theirs = false;
        runtime.update(|_, tx| theirs = tx.focus_within("youtube-site"));
        theirs
    };
    let turn = |runtime: &mut Runtime<Tint>, change: fn(&mut State)| {
        arrive(runtime, change);
        runtime.frame(FRAME);
    };
    turn(&mut runtime, |state| {
        let slot = NativeView::new();
        slot.set_occupied(true);
        (state.youtube.stage, state.youtube.slot, state.youtube.signing_in) = (Stage::Loading, Some(slot), true);
    });
    assert!(!theirs(&mut runtime), "nothing is there to type in");
    let google: fn(&mut State) = |state| (state.youtube.stage, state.youtube.host) = (Stage::Ready, Some("accounts.google.com".into()));
    turn(&mut runtime, google);
    assert!(theirs(&mut runtime));
    // Taken to something else since, it isn't taken away again at the next step of the sign-in.
    runtime.update(|_, tx| tx.blur());
    turn(&mut runtime, |state| state.youtube.host = Some("gds.google.com".into()));
    assert!(!theirs(&mut runtime));
    press(&mut runtime, Key::Text("f".into()));
    assert!(sent(&mut runtime).is_empty() && !theirs(&mut runtime), "there is nothing to be looked for");
    // The site itself is Tint's as much as its own until it is clicked. The next sign-in begins anew.
    turn(&mut runtime, |state| (state.youtube.host, state.youtube.signing_in) = (Some("music.youtube.com".into()), false));
    assert!(!theirs(&mut runtime));
    press(&mut runtime, Key::Text("f".into()));
    assert_eq!(sent(&mut runtime), asked(Action::Search));
    runtime.update(|_, tx| tx.blur());
    turn(&mut runtime, google);
    assert!(theirs(&mut runtime));
}

#[test]
fn a_song_with_its_own_controls_keeps_tints_sidebar_and_player() {
    let mut runtime = runtime(opened);
    arrive(&mut runtime, |state| {
        song(Service::YouTubeMusic)(state);
        state.settings.youtube_original = false;
        state.youtube.site_bar = true;
    });
    in_one_step(&mut runtime);
    assert!(shows(&runtime, "youtube-home") && !shows(&runtime, "bar") && !shows(&runtime, "youtube-said"));
    tap(&mut runtime, "youtube-player");
    assert_eq!(runtime.state.nav.surface(), Surface::NowPlaying);
    arrive(&mut runtime, |state| {
        state.nav.show(Surface::Library);
        state.youtube.site_bar = false;
    });
    in_one_step(&mut runtime);
    assert!(shows(&runtime, "bar") && !shows(&runtime, "youtube-player"));
}

/// The press on "Redraw it" had nothing to show for it where the site isn't what the look was made for.
#[test]
fn a_site_that_cant_be_redrawn_says_so_and_no_other_does() {
    let mut runtime = runtime(opened);
    assert!(!shows(&runtime, "youtube-said"));
    arrive(&mut runtime, |state| (state.settings.youtube_original, state.youtube.strange) = (false, true));
    assert_eq!(reads(&runtime, "youtube-said"), "Using YouTube Music’s original look for now.");
    assert!(shows(&runtime, "youtube-back") && !shows(&runtime, "service-spotify"), "as it stands by itself");
    // Who has the site's own look misses nothing.
    arrive(&mut runtime, |state| state.settings.youtube_original = true);
    assert!(!shows(&runtime, "youtube-said"));
}

#[test]
fn the_line_above_the_site_has_room_in_the_smallest_window() {
    let spec = AppSpec { poll: Some(app::poll), ..AppSpec::new("test", app::MIN_SIZE, opened, app::view) };
    let mut runtime = App::new(spec).headless_runtime(app::MIN_SIZE, Env { system_dark: true, scale: 1.0 });
    let line = ["youtube-leave", "youtube-back", "youtube-host", "youtube-said", "youtube-reload", "youtube-look", "youtube-account", "youtube-player"];
    for size in Size::ALL {
        for language in [Language::English, Language::Ukrainian] {
            for changed in [false, true] {
                runtime.update(move |app, _| {
                    (app.settings.size, app.settings.language) = (*size, language);
                    (app.settings.youtube_original, app.youtube.strange) = (!changed, changed);
                    app.youtube.stage = if changed { Stage::Ready } else { Stage::Loading };
                });
                runtime.frame(FRAME);
                let mut edge = rect(&runtime, "youtube")[0];
                // What can't be redrawn doesn't offer it.
                for key in line.into_iter().filter(|key| !changed || *key != "youtube-look") {
                    let [x, _, w, _] = rect(&runtime, key);
                    let least = if changed && key == "youtube-said" { 200.0 } else { 20.0 };
                    assert!(x >= edge && w > least, "{size:?}, {language:?}, {changed}: {key} is {w} wide at {x}, after what ends at {edge}");
                    edge = x + w;
                }
                assert!(edge <= app::MIN_SIZE.0 - runtime.state.scale().margin, "{size:?}, {language:?}, {changed}: the line ends at {edge}");
            }
        }
    }
}

#[test]
fn a_song_of_the_sites_leads_to_the_site_and_never_to_an_album_page() {
    let mut runtime = runtime(chosen);
    arrive(&mut runtime, |state| {
        song(Service::YouTubeMusic)(state);
        state.player.track.as_mut().unwrap().album = Some(AlbumRef { name: "An album".into(), uri: None });
    });
    let [x, y, w, h] = rect(&runtime, "bar-song");
    runtime.secondary_down(x + w / 2.0, y + h / 2.0);
    runtime.secondary_up(x + w / 2.0, y + h / 2.0);
    runtime.frame(FRAME);
    let menu = runtime.state.browse.song_menu().expect("a song menu");
    assert_eq!(menu.find("album").map(|item| item.title()), Some("Open YouTube Music"));
    assert!(shows(&runtime, "song-action-album"));
}

#[test]
fn a_page_that_didnt_load_says_so_and_can_be_tried_again() {
    let mut runtime = runtime(opened);
    // A page is still there from before: it stays, and the line above it says what happened.
    arrive(&mut runtime, |state| state.youtube.stage = Stage::Failed);
    assert_eq!(runtime.native_views().len(), 1);
    assert!(shows(&runtime, "youtube-said") && !shows(&runtime, "youtube-retry"));
    tap(&mut runtime, "youtube-reload");
    assert_eq!(sent(&mut runtime), asked(Action::Reload));
    // Nothing is there: the page's own process ended, or the first one never came.
    arrive(&mut runtime, |state| state.youtube.host = None);
    assert!(runtime.native_views().is_empty());
    tap(&mut runtime, "youtube-retry");
    assert_eq!(sent(&mut runtime), asked(Action::Reload));
    // While it loads the slot is there again: a web view may need a window to be made in.
    arrive(&mut runtime, |state| state.youtube.stage = Stage::Loading);
    assert_eq!(runtime.native_views().len(), 1);
    assert!(shows(&runtime, "youtube-coming"));
}

#[test]
fn a_computer_with_no_web_view_is_told_where_to_get_one() {
    let mut runtime = runtime(chosen);
    arrive(&mut runtime, |state| state.youtube.stage = Stage::NoWebView);
    assert!(shows(&runtime, "service-spotify") && !shows(&runtime, "youtube-open") && !shows(&runtime, "youtube-signin"));
    for (button, action) in [("youtube-get", Action::GetWebView), ("youtube-retry", Action::Reload)] {
        tap(&mut runtime, button);
        assert_eq!(sent(&mut runtime), asked(action));
    }
}

#[test]
fn signing_out_takes_a_menu_and_a_pick() {
    let mut runtime = runtime(opened);
    tap(&mut runtime, "youtube-account");
    assert!(sent(&mut runtime).is_empty());
    runtime.resolve_popup(None).unwrap();
    runtime.frame(FRAME);
    assert!(sent(&mut runtime).is_empty());
    tap(&mut runtime, "youtube-account");
    runtime.resolve_popup(Some("sign-out")).unwrap();
    runtime.frame(FRAME);
    assert_eq!(sent(&mut runtime), asked(Action::SignOut));
    // Where nobody is signed in the same menu is the way in.
    arrive(&mut runtime, |state| state.youtube.signed_in = Some(false));
    tap(&mut runtime, "youtube-account");
    assert!(runtime.popup_menu().expect("a menu").find("sign-out").is_none());
    runtime.resolve_popup(Some("sign-in")).unwrap();
    runtime.frame(FRAME);
    assert_eq!(sent(&mut runtime), asked(Action::SignIn));
}

/// The row of the service in the sidebar has it wherever the sidebar is, whichever look the site has.
#[test]
fn the_menu_of_the_services_row_changes_the_look_and_who_is_signed_in() {
    let mut runtime = runtime(opened);
    press(&mut runtime, Key::Command('1'));
    // The sidebar comes in with the page.
    (0..40).for_each(|_| _ = runtime.frame(FRAME));
    let menu = |runtime: &mut Runtime<Tint>, item: &str| {
        let [x, y, w, h] = rect(runtime, "service-youtube");
        runtime.secondary_down(x + w / 2.0, y + h / 2.0);
        runtime.secondary_up(x + w / 2.0, y + h / 2.0);
        runtime.frame(FRAME);
        let title = runtime.popup_menu().expect("a menu").find(item).map(|item| item.title().to_owned());
        runtime.resolve_popup(title.is_some().then_some(item)).unwrap();
        runtime.frame(FRAME);
        title
    };
    for (title, original) in [("Use Tint’s look", false), ("Use YouTube’s look", true)] {
        assert_eq!(menu(&mut runtime, "look").as_deref(), Some(title));
        assert_eq!(runtime.state.settings.youtube_original, original);
    }
    assert!(sent(&mut runtime).is_empty());
    assert_eq!((menu(&mut runtime, "reload").as_deref(), sent(&mut runtime)), (Some("Reload"), asked(Action::Reload)));
    assert_eq!((menu(&mut runtime, "sign-in"), menu(&mut runtime, "sign-out").as_deref(), sent(&mut runtime)), (None, Some("Sign Out of YouTube Music"), asked(Action::SignOut)));
    arrive(&mut runtime, |state| state.youtube.signed_in = Some(false));
    assert_eq!((menu(&mut runtime, "sign-out"), menu(&mut runtime, "sign-in").as_deref(), sent(&mut runtime)), (None, Some("Sign In"), asked(Action::SignIn)));
}

#[test]
fn the_keys_go_to_the_site_where_the_site_is_and_to_tint_everywhere_else() {
    let mut runtime = runtime(opened);
    arrive(&mut runtime, song(Service::YouTubeMusic));
    press(&mut runtime, Key::Command('['));
    assert_eq!(sent(&mut runtime), asked(Action::Back));
    press(&mut runtime, Key::Command('f'));
    assert_eq!(sent(&mut runtime), asked(Action::Search));
    // The site plays and pauses by itself while it has the keyboard, as it has since its search was asked
    // for; both of them doing it would leave the song as it was.
    press(&mut runtime, Key::Text(" ".into()));
    assert!(sent(&mut runtime).is_empty());
    // It hears nothing before it was clicked or after something else was: then the song is Tint's to pause.
    runtime.update(|_, tx| tx.blur());
    runtime.frame(FRAME);
    press(&mut runtime, Key::Text(" ".into()));
    assert!(matches!(sent(&mut runtime)[..], [Intent::Transport(_)]));

    press(&mut runtime, Key::Command('1'));
    assert_eq!(runtime.state.nav.service(), Service::Spotify);
    press(&mut runtime, Key::Text(" ".into()));
    assert!(matches!(sent(&mut runtime)[..], [Intent::Transport(_)]));

    // From Now Playing both the site's search and its library come back to its page.
    for (key, asks) in [('2', Vec::new()), ('f', asked(Action::Search))] {
        press(&mut runtime, Key::Command('2'));
        arrive(&mut runtime, |state| state.nav.show(Surface::NowPlaying));
        press(&mut runtime, Key::Command('['));
        assert_eq!((runtime.state.nav.surface(), sent(&mut runtime)), (Surface::Library, Vec::new()));
        arrive(&mut runtime, |state| state.nav.show(Surface::NowPlaying));
        press(&mut runtime, Key::Command(key));
        assert_eq!((runtime.state.nav.surface(), runtime.state.nav.service()), (Surface::Library, Service::YouTubeMusic));
        assert_eq!(sent(&mut runtime), asks);
    }
}

#[test]
fn spotifys_troubles_are_told_on_spotifys_pages() {
    let mut runtime = runtime(opened);
    arrive(&mut runtime, |state| state.player.notice = Some(Notice::Message("Made up.".into())));
    assert!(!shows(&runtime, "dismiss-message"));
    press(&mut runtime, Key::Command('1'));
    assert!(shows(&runtime, "dismiss-message"));
}
