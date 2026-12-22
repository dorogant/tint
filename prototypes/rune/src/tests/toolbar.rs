//! The toolbar and what it opens, clicked through over the made-up session.

use super::{FRAME, builds, centre, close, counting, log, open, playing, rect, settle, tap};
use crate::fixture::Fixture;
use rune::{Key, KeyEvent, Mods, Runtime};
use tint_ui::app::{Intent, MIN_SIZE, SIZE, State, TOOLBAR, Tint};
use tint_ui::fx::Metal;
use tint_ui::model::{Connect, ConnectSection, Device};
use tint_ui::navigation::{Route, Service, Surface};
use tint_ui::settings::{Language, Size};
use tint_ui::stats::Period;
use tint_ui::transport::{Command, Playback};

#[test]
fn the_queue_keeps_two_copies_of_one_song_apart() {
    let mut runtime = open(SIZE, 1.0);
    assert!(runtime.find("connect-panel").is_none());
    tap(&mut runtime, "tool-queue");
    assert!(runtime.find("connect-panel").is_some());
    assert!(runtime.find("queue-0").is_some() && runtime.find("queue-1").is_some());
    assert_eq!(runtime.state.connect.queue[0].uri, runtime.state.connect.queue[1].uri);
    let second = runtime.state.connect.queue[1].uri.clone();
    let following = runtime.state.connect.queue[2].uri.clone();
    assert_ne!(second, following);
    log(&mut runtime);
    tap(&mut runtime, "queue-1");
    assert_eq!(log(&mut runtime), [Intent::PlayQueued { position: 1 }]);
    assert_eq!(runtime.state.player.transport.playback, Playback::Playing);
    assert_eq!(playing(&runtime), second);
    assert_eq!(runtime.state.connect.current, runtime.state.player.track);
    assert_eq!(runtime.state.connect.queue[0].uri, following);
    tap(&mut runtime, "connect-refresh");
    assert_eq!(runtime.state.connect.queue[0].uri, following);
    runtime.update(|app, tx| app.send(tx, Intent::Transport(Command::Next)));
    runtime.frame(FRAME);
    assert_eq!(playing(&runtime), following);
    assert_eq!(runtime.state.connect.current, runtime.state.player.track);
}

#[test]
fn a_restricted_device_cannot_be_chosen_and_another_can() {
    let mut runtime = open(SIZE, 1.0);
    tap(&mut runtime, "tool-devices");
    let active = |id: &str, devices: &[Device]| {
        assert_eq!(devices.iter().filter(|item| item.active).map(|item| item.id.as_str()).collect::<Vec<_>>(), [id]);
    };
    active("tint", &runtime.state.connect.devices);
    log(&mut runtime);
    tap(&mut runtime, "device-car");
    assert_eq!(log(&mut runtime), [], "a restricted device has no action");
    tap(&mut runtime, "device-phone");
    assert_eq!(log(&mut runtime), [Intent::Transfer { device: "phone".into() }]);
    active("phone", &runtime.state.connect.devices);
    assert_eq!(runtime.state.connect.transferring, None);
    tap(&mut runtime, "connect-refresh");
    active("phone", &runtime.state.connect.devices);
    tap(&mut runtime, "tool-devices");
    tap(&mut runtime, "tool-devices");
    active("phone", &runtime.state.connect.devices);
    tap(&mut runtime, "connect-play");
    active("tint", &runtime.state.connect.devices);
    assert_eq!(runtime.state.player.transport.playback, Playback::Playing);
    assert!(runtime.find("connect-play").is_none(), "it plays here, and here is where it's offered to be brought");
}

#[test]
fn the_panel_closes_on_its_button_and_on_escape_and_asks_before_it_shows_songs() {
    let mut runtime = open(SIZE, 1.0);
    runtime.state.backend::<Fixture>().expect("the fixture").connect_allowed = false;
    tap(&mut runtime, "tool-queue");
    assert!(runtime.find("connect-grant").is_some());
    assert!(runtime.find("queue-0").is_none());
    tap(&mut runtime, "connect-grant");
    assert!(runtime.find("queue-0").is_some());
    assert!(runtime.state.connect.permitted);
    tap(&mut runtime, "tool-queue");
    assert!(runtime.find("connect-panel").is_none());
    tap(&mut runtime, "tool-devices");
    runtime.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    runtime.frame(FRAME);
    assert_eq!(runtime.state.toolbar.open, None);
    assert!(runtime.find("connect-panel").is_none());
    // Opening one section does not pretend to be the other, and the panel stays where it is: its
    // corner by the bar doesn't jump sideways by the width of a button.
    let corner = |runtime: &mut Runtime<Tint>| {
        settle(runtime);
        let [left, top, width, height] = rect(runtime, "connect-panel");
        [left + width, top + height]
    };
    tap(&mut runtime, "tool-queue");
    let queue = corner(&mut runtime);
    tap(&mut runtime, "tool-devices");
    assert_eq!(runtime.state.toolbar.open, Some(ConnectSection::Devices));
    assert!(runtime.find("device-phone").is_some());
    assert_eq!(corner(&mut runtime), queue);
}

#[test]
fn queue_loading_empty_and_unplayable_rows_take_no_actions() {
    let mut runtime = open(SIZE, 1.0);
    tap(&mut runtime, "tool-queue");
    log(&mut runtime);
    runtime.update(|app, _| app.connect.queue[0].playable = false);
    runtime.frame(FRAME);
    tap(&mut runtime, "queue-0");
    // With nothing there yet it says that it is on its way, and with nothing to come that there is none.
    runtime.update(|app, _| {
        app.connect.loading = true;
        app.connect.current = None;
        app.connect.queue.clear();
    });
    runtime.frame(FRAME);
    assert!(runtime.find("connect-loading").is_some() && runtime.find("queue-empty").is_none());
    tap(&mut runtime, "connect-refresh");
    runtime.update(|app, _| app.connect.loading = false);
    runtime.frame(FRAME);
    assert!(runtime.find("queue-empty").is_some() && runtime.find("connect-loading").is_none());
    assert!(log(&mut runtime).is_empty());
}

/// Each song of a list played through asks for the queue again, and so does Refresh.
#[test]
fn what_the_panel_shows_stays_where_it_is_while_it_is_asked_for_again() {
    let mut runtime = open(SIZE, 1.0);
    for (button, row) in [("tool-queue", "queue-1"), ("tool-devices", "device-phone")] {
        tap(&mut runtime, button);
        settle(&mut runtime);
        log(&mut runtime);
        let place = |runtime: &Runtime<Tint>| (runtime.presented("connect-panel").unwrap(), runtime.presented(row).unwrap());
        let before = place(&runtime);
        assert!(runtime.find("connect-waits").is_none());
        runtime.update(|app, _| app.connect.loading = true);
        runtime.frame(FRAME);
        assert_eq!(place(&runtime), before, "{row} moved or was dimmed");
        assert!(runtime.find("connect-waits").is_some() && runtime.find("connect-loading").is_none());
        // A press now would be for a list that may be another by the time it is heard.
        tap(&mut runtime, row);
        assert!(log(&mut runtime).is_empty());
        runtime.update(|app, _| app.connect.loading = false);
        runtime.frame(FRAME);
        tap(&mut runtime, row);
        assert_eq!(log(&mut runtime).len(), 1);
    }
}

/// What the next poll brings, as another thread's answer would.
fn arrives(runtime: &mut Runtime<Tint>, change: impl FnOnce(&mut State) + 'static) {
    runtime.state.backend::<Fixture>().expect("the fixture").arrives = Some(Box::new(change));
    runtime.frame(FRAME);
}

/// Spotify answers some time after the press, often while the panel is still on its way from
/// the queue to the devices, and its answer is nobody's press.
#[test]
fn an_answer_comes_into_the_open_panel_as_what_a_press_brings_does() {
    for (button, row) in [("tool-queue", "queue-1"), ("tool-devices", "device-phone")] {
        let mut runtime = open(SIZE, 1.0);
        tap(&mut runtime, button);
        settle(&mut runtime);
        let (answer, whole) = (runtime.state.connect.clone(), rect(&runtime, "connect-panel")[3]);
        runtime.update(|app, _| {
            let Connect { permitted, available, remote, .. } = app.connect;
            app.connect = Connect { permitted, available, remote, loading: true, ..Connect::default() };
        });
        settle(&mut runtime);
        assert!(runtime.find("connect-loading").is_some() && rect(&runtime, "connect-panel")[3] < whole - 20.0);

        arrives(&mut runtime, move |state| state.connect = answer);
        let (_, strength) = runtime.presented(row).expect("the answer");
        let ([.., tall], _) = runtime.presented("connect-panel").expect("the panel");
        assert!(strength < 0.5, "{row} is there at once, at {strength}");
        assert!(tall < whole - 10.0, "the panel is {tall} of {whole} tall in the first picture");
        settle(&mut runtime);
        let (_, strength) = runtime.presented(row).expect("the answer");
        assert!(strength == 1.0 && close(rect(&runtime, "connect-panel")[3], whole));
    }
}

/// Somebody else put a song before the one that is being pressed.
#[test]
fn a_song_queued_under_the_pointer_cancels_the_press() {
    let mut runtime = open(SIZE, 1.0);
    tap(&mut runtime, "tool-queue");
    let ([left, top, width, height], _) = runtime.presented("queue-1").unwrap();
    runtime.pointer_down(left + width / 2.0, top + height / 2.0);
    runtime.frame(FRAME);
    log(&mut runtime);
    runtime.update(|app, _| {
        let other = app.connect.queue.pop().unwrap();
        app.connect.queue.insert(1, other);
    });
    runtime.frame(FRAME);
    runtime.pointer_up(left + width / 2.0, top + height / 2.0);
    runtime.frame(FRAME);
    assert!(log(&mut runtime).is_empty(), "the song under the pointer changed");
}

#[test]
fn a_queue_advance_under_the_pointer_cancels_the_press() {
    let mut runtime = open(SIZE, 1.0);
    tap(&mut runtime, "tool-queue");
    let ([left, top, width, height], _) = runtime.presented("queue-1").unwrap();
    runtime.pointer_down(left + width / 2.0, top + height / 2.0);
    runtime.frame(FRAME);
    runtime.update(|app, tx| app.send(tx, Intent::Transport(Command::Next)));
    runtime.frame(FRAME);
    log(&mut runtime);
    runtime.pointer_up(left + width / 2.0, top + height / 2.0);
    runtime.frame(FRAME);
    assert!(log(&mut runtime).is_empty(), "the song under the pointer changed");
}

#[test]
fn a_click_outside_closes_connect_without_playing_or_navigating() {
    let mut runtime = open(MIN_SIZE, 2.0);
    tap(&mut runtime, "tool-queue");
    tap(&mut runtime, "tool-devices");
    assert!(runtime.find("device-phone").is_some());
    log(&mut runtime);
    tap(&mut runtime, "playlist-3");
    assert!(runtime.find("connect-panel").is_none());
    assert_eq!(runtime.state.nav.current(), &Route::Home);
    assert!(log(&mut runtime).is_empty());
    tap(&mut runtime, "playlist-3");
    assert_eq!(runtime.state.nav.current(), &Route::Playlist("3".into()));
}

#[test]
fn connect_is_spotify_only_for_both_browsing_and_playback() {
    let mut runtime = open(SIZE, 1.0);
    tap(&mut runtime, "tool-queue");
    runtime.state.nav.show_service(Service::YouTubeMusic);
    runtime.frame(FRAME);
    assert_eq!(runtime.state.toolbar.open, None);
    assert!(runtime.find("tool-queue").is_none());
    assert!(runtime.find("connect-panel").is_none());
    runtime.state.player.service = Service::YouTubeMusic;
    runtime.state.nav.show_service(Service::Spotify);
    runtime.frame(FRAME);
    assert!(runtime.find("tool-devices").is_none());
}

#[test]
fn the_queue_scrolls_inside_the_smallest_window_at_large_size() {
    let mut runtime = open(MIN_SIZE, 1.0);
    runtime.update(|app, _| app.settings.size = Size::Large);
    runtime.frame(FRAME);
    tap(&mut runtime, "tool-queue");
    let [_, top, _, height] = rect(&runtime, "connect-panel");
    let [_, bar, ..] = rect(&runtime, "bar");
    assert!(top >= 0.0 && top + height <= bar, "panel at {top}, height {height}, over a bar at {bar}");
    assert!(runtime.scroll_max_f64("queue").unwrap().1 > 0.0);
}

#[test]
fn a_failed_refresh_does_not_leave_stale_queue_actions() {
    let mut runtime = open(MIN_SIZE, 1.0);
    tap(&mut runtime, "tool-queue");
    runtime.state.backend::<Fixture>().unwrap().connect_error = Some("Offline".into());
    tap(&mut runtime, "connect-refresh");
    assert!(runtime.find("connect-reconnect").is_some());
    assert!(runtime.find("queue-0").is_none());
    tap(&mut runtime, "connect-refresh");
    assert!(runtime.find("connect-reconnect").is_none());
    assert!(runtime.find("queue-0").is_some());
}

// MARK: Beside the volume

/// The words, what comes next and where it plays stood in the toolbar, a window away from the song.
#[test]
fn the_bar_has_room_for_all_of_it_at_every_window_and_interface_size() {
    let line = ["shuffle", "previous", "play", "next", "repeat", "open-player", "progress", "bar-lyrics", "tool-queue", "tool-devices", "mute", "volume"];
    for size in [MIN_SIZE, SIZE, (1920.0, 1080.0)] {
        for interface in Size::ALL {
            let mut runtime = open(size, 1.0);
            runtime.update(|app, _| app.settings.size = *interface);
            settle(&mut runtime);
            let bar = rect(&runtime, "bar");
            let mut edge = bar[0] + interface.scale().px(16.0) - 0.5;
            for key in line {
                let [x, y, w, h] = rect(&runtime, key);
                assert!(x >= edge, "{interface:?} at {size:?}: {key} starts at {x}, over what ends at {edge}");
                assert!(y >= bar[1] && y + h <= bar[1] + bar[3], "{interface:?} at {size:?}: {key} leaves the bar");
                edge = x + w - 0.5;
            }
            let end = bar[0] + bar[2] - interface.scale().px(16.0);
            assert!(edge <= end, "{interface:?} at {size:?}: the volume ends at {edge}, and there is room up to {end}");
            // The song is in the middle of the window wherever there is room for that.
            let song = centre(&runtime, "bar-song");
            assert!(size == MIN_SIZE || close(song, size.0 / 2.0), "{interface:?} at {size:?}: {song}");
            assert!(rect(&runtime, "bar-song")[2] >= 230.0, "{interface:?} at {size:?}: no room for a name");
        }
    }
}

/// Spotify forgets a device ten minutes after a pause, and then how loud it is. The words that stand where the
/// slider was are shorter, and the three buttons beside it went 63 points aside each time, and back with the next song.
#[test]
fn the_buttons_beside_the_volume_stay_where_they_are_when_the_device_falls_asleep() {
    for size in [MIN_SIZE, SIZE] {
        for interface in Size::ALL {
            let mut runtime = open(size, 1.0);
            // The longer words of the two.
            runtime.update(|app, _| (app.settings.size, app.settings.language) = (*interface, Language::Ukrainian));
            settle(&mut runtime);
            let places = |runtime: &Runtime<Tint>| ["bar-lyrics", "tool-queue", "tool-devices", "bar-song"].map(|key| rect(runtime, key));
            let awake = places(&runtime);
            runtime.update(|app, _| app.player.volume_available = false);
            settle(&mut runtime);
            assert!(runtime.find("volume").is_none());
            assert_eq!(places(&runtime), awake, "{interface:?} at {size:?}");
            let ([x, _, w, _], [left, _, wide, _]) = (rect(&runtime, "device-volume"), rect(&runtime, "bar"));
            assert!(x >= awake[2][0] + awake[2][2] && x + w <= left + wide, "{interface:?} at {size:?}: its words are at {x}, {w} wide");
        }
    }
}

/// "Slow Mo… · Mira Vale": the title gave way and the artist, who is named on every other page too, kept all of theirs.
#[test]
fn the_song_keeps_its_title_in_the_bar_for_as_long_as_its_artists_have_room_to_give() {
    let song = |size: (f32, f32), interface: Size, title: &str, artist: &str| {
        let mut runtime = open(size, 1.0);
        runtime.update(|app, _| {
            app.settings.size = interface;
            let track = app.player.track.as_mut().expect("a song");
            (track.name, track.artists[0].name) = (title.into(), artist.into());
        });
        settle(&mut runtime);
        (rect(&runtime, "bar-title"), rect(&runtime, "bar-artists"), rect(&runtime, "like"))
    };
    let long = "A Song About the Whole of a Very Long Winter and What Came After It";
    // Room for both: each as wide as it wants, one after the other.
    let (title, artists, _) = song((1920.0, 1080.0), Size::Large, "Slow Motion", "Mira Vale");
    let wanted = (title[2], artists[2]);
    let (title, artists, like) = song(MIN_SIZE, Size::Large, "Slow Motion", "Mira Vale and Others");
    assert!(close(title[2], wanted.0), "the title is {} wide and wants {}", title[2], wanted.0);
    assert!(artists[0] + artists[2] <= like[0] + 0.5);
    for interface in Size::ALL {
        let (title, artists, like) = song(MIN_SIZE, *interface, long, "Mira Vale");
        assert!(title[0] + title[2] <= like[0] + 0.5 && artists[2] < 1.0, "{interface:?}: {title:?} {artists:?} {like:?}");
    }
}

#[test]
fn with_the_queue_open_the_player_stays_in_sight_and_goes_on_working() {
    for size in [MIN_SIZE, SIZE] {
        for (surface, controls) in [("library", &["play", "next", "volume"][..]), ("now-playing", &["cover", "stage-song", "progress-stage", "play", "next", "volume"][..])] {
            let mut runtime = open(size, 1.0);
            tap(&mut runtime, surface);
            settle(&mut runtime);
            tap(&mut runtime, "tool-queue");
            settle(&mut runtime);
            let [left, top, width, height] = rect(&runtime, "connect-panel");
            assert!(left >= 0.0 && top >= 0.0 && left + width <= size.0 && top + height <= size.1, "{surface} at {size:?}");
            for key in controls {
                let [x, y, w, h] = rect(&runtime, key);
                // The song's line is as wide as its column. What is written in it isn't.
                let (x, w) = if *key == "stage-song" { (x + w / 2.0, 0.0) } else { (x, w) };
                let clear = x + w <= left || x >= left + width || y + h <= top || y >= top + height;
                assert!(clear, "{surface} at {size:?}: the panel lies on {key}");
            }
            // The next song comes on, and the list it was in moves up.
            let next = runtime.state.connect.queue[0].uri.clone();
            tap(&mut runtime, "next");
            assert_eq!(playing(&runtime), next);
            assert_eq!(runtime.state.toolbar.open, Some(ConnectSection::Queue));
            tap(&mut runtime, "play");
            tap(&mut runtime, "mute");
            assert_eq!(runtime.state.player.volume, 0.0);
            assert_eq!(runtime.state.toolbar.open, Some(ConnectSection::Queue));
        }
    }
}

/// Without the words the player stands in the middle of the page. Where its side was a little too
/// narrow for the panel, that jumped across and lay on all of it.
#[test]
fn the_queue_keeps_to_the_side_of_a_player_in_the_middle() {
    for (size, interface) in [(SIZE, Size::Standard), ((1374.0, 811.0), Size::Large), ((1100.0, 700.0), Size::Standard)] {
        let mut runtime = open(size, 1.0);
        runtime.state.settings.size = interface;
        runtime.state.settings.split_lyrics = false;
        tap(&mut runtime, "now-playing");
        settle(&mut runtime);
        tap(&mut runtime, "tool-queue");
        settle(&mut runtime);
        let [left, _, width, _] = rect(&runtime, "connect-panel");
        assert!(left + width <= size.0 && left > size.0 / 2.0, "{interface:?} at {size:?}: the panel begins at {left}");
        for key in ["play", "next", "volume", "tool-queue"] {
            let [x, _, w, _] = rect(&runtime, key);
            assert!(x + w <= left, "{interface:?} at {size:?}: the panel at {left} lies on {key}, which ends at {}", x + w);
        }
        tap(&mut runtime, "tool-devices");
        settle(&mut runtime);
        assert_eq!(runtime.state.toolbar.open, Some(ConnectSection::Devices), "the other button is still there to press");
    }
}

#[test]
fn the_words_are_a_press_away_in_the_bar_and_so_is_the_library_from_them() {
    let mut runtime = open(SIZE, 1.0);
    tap(&mut runtime, "playlist-3");
    tap(&mut runtime, "bar-lyrics");
    assert_eq!(runtime.state.nav.surface(), Surface::Lyrics);
    settle(&mut runtime);
    tap(&mut runtime, "bar-lyrics");
    assert_eq!((runtime.state.nav.surface(), runtime.state.nav.current()), (Surface::Library, &Route::Playlist("3".into())));
}

// MARK: The surface switch

#[test]
fn the_switch_shows_each_surface_and_its_swell_lands_on_it() {
    for size in [MIN_SIZE, SIZE] {
        let mut runtime = open(size, 2.0);
        // On the first frame the swell is already on Library: nothing slides in.
        assert_eq!(centre(&runtime, "blob-1"), centre(&runtime, "library"));
        for (key, surface) in [("lyrics", Surface::Lyrics), ("now-playing", Surface::NowPlaying), ("library", Surface::Library)] {
            let (from, to) = (centre(&runtime, "blob-1"), centre(&runtime, key));
            tap(&mut runtime, key);
            assert_eq!(runtime.state.nav.surface(), surface);
            // One frame after the press it is on its way, not there yet.
            let now = centre(&runtime, "blob-1");
            assert!(from.min(to) < now && now < from.max(to), "{key}: from {from} to {to}, now {now}");
            settle(&mut runtime);
            assert!(close(centre(&runtime, "blob-1"), to), "{key}: rests at {}", centre(&runtime, "blob-1"));
            // The light on the choice went with it, and both stay once the pointer has left.
            runtime.pointer_move(size.0 / 2.0, size.1 - 160.0);
            settle(&mut runtime);
            assert!(close(centre(&runtime, "blob-1"), to));
            assert!(close(centre(&runtime, "control-lit-1"), to));
            // The swell is as wide as its tab and stays inside the strip.
            let ([_, top, wide, tall], [_, _, tab, _]) = (rect(&runtime, "blob-1"), rect(&runtime, key));
            assert!(close(wide, tab) && top >= 0.0 && top + tall <= TOOLBAR);
        }
    }
}

#[test]
fn the_toolbar_fits_both_window_sizes_at_every_interface_size() {
    let line = ["back", "library", "now-playing", "lyrics", "tool-visuals", "tool-appearance", "tool-settings", "search-field"];
    for size in [MIN_SIZE, SIZE] {
        for interface in Size::ALL {
            let mut runtime = open(size, 2.0);
            runtime.update(|app, _| app.settings.size = *interface);
            settle(&mut runtime);
            let strip = interface.scale().px(TOOLBAR);
            let mut edge = 0.0;
            for key in line {
                let [x, y, w, h] = rect(&runtime, key);
                assert!(x >= edge - 0.5, "{interface:?} at {size:?}: {key} starts at {x}, over what ends at {edge}");
                assert!(y >= 0.0 && y + h <= strip, "{interface:?} at {size:?}: {key} leaves the strip");
                edge = x + w;
            }
            // On Windows the window's own buttons stand there.
            let end = size.0 - runtime.chrome_insets().trailing;
            assert!(edge <= end, "{interface:?} at {size:?}: Search ends at {edge}, and there is room up to {end}");
        }
        // With room for it, the switch sits in the middle of the window. Windows' buttons leave
        // none in the smallest one, and it stands right beside the tools.
        let runtime = open(size, 2.0);
        let ([start, ..], [x, _, w, _]) = (rect(&runtime, "library"), rect(&runtime, "lyrics"));
        if cfg!(windows) && size == MIN_SIZE {
            assert!(close(x + w + 12.0, rect(&runtime, "tools")[0]));
        } else {
            assert!(close((start + x + w) / 2.0, size.0 / 2.0));
        }
    }
}

#[test]
fn the_swell_goes_to_the_pointer_and_back_without_a_view_build() {
    let mut runtime = counting(SIZE);
    let home = centre(&runtime, "library");
    let [x, y, w, h] = rect(&runtime, "lyrics");
    let before = builds();
    runtime.pointer_move(x + w / 2.0 - 30.0, y + h / 2.0);
    settle(&mut runtime);
    // The swell keeps its width, so over the last tab it stops at the pill's end.
    let reach = x + w - rect(&runtime, "blob-1")[2] / 2.0;
    assert!(close(centre(&runtime, "blob-1"), (x + w / 2.0 - 30.0).min(reach)), "at {}", centre(&runtime, "blob-1"));
    // The light stays on the surface that is showing.
    assert!(close(centre(&runtime, "control-lit-1"), home));
    runtime.pointer_move(x + w / 2.0, y + 200.0);
    settle(&mut runtime);
    assert!(close(centre(&runtime, "blob-1"), home));
    assert_eq!(builds(), before, "following the pointer built the view");
    assert_eq!(runtime.state.nav.surface(), Surface::Library);
}

#[test]
fn with_motion_off_the_swell_is_simply_there() {
    let mut runtime = open(SIZE, 2.0);
    runtime.update(|app, _| app.settings.reduce_motion = true);
    runtime.frame(FRAME);
    for key in ["lyrics", "library", "now-playing"] {
        tap(&mut runtime, key);
        assert!(close(centre(&runtime, "blob-1"), centre(&runtime, key)), "{key}");
        assert!(close(centre(&runtime, "control-lit-1"), centre(&runtime, key)), "{key}");
    }
    // And it does not chase the pointer.
    let [x, y, w, h] = rect(&runtime, "library");
    runtime.pointer_move(x + w / 2.0, y + h / 2.0);
    settle(&mut runtime);
    assert!(close(centre(&runtime, "blob-1"), centre(&runtime, "now-playing")));
}

// MARK: Appearance

#[test]
fn appearance_picks_the_metal_and_flips_its_switches() {
    for size in [MIN_SIZE, SIZE] {
        let mut runtime = open(size, 2.0);
        assert!(runtime.find("appearance-panel").is_none());
        tap(&mut runtime, "tool-appearance");
        settle(&mut runtime);
        // It hangs under its tool, inside the window.
        let ([x, y, w, h], tool) = (rect(&runtime, "appearance-panel"), rect(&runtime, "tool-appearance"));
        assert!(y >= tool[1] + tool[3] && x >= 0.0 && x + w <= size.0 && y + h <= size.1);
        assert!(close(centre(&runtime, "control-lit-26"), centre(&runtime, "metal-chrome")));
        for (key, metal) in [("metal-gunmetal", Metal::Gunmetal), ("metal-chrome", Metal::Chrome)] {
            tap(&mut runtime, key);
            assert_eq!(runtime.state.settings.metal, metal);
            settle(&mut runtime);
            assert!(close(centre(&runtime, "control-lit-26"), centre(&runtime, key)), "{key}");
        }
        // On from the start.
        tap(&mut runtime, "accent-from-cover");
        assert!(!runtime.state.settings.accent_from_cover);
        tap(&mut runtime, "reduce-motion");
        assert!(runtime.state.settings.reduce_motion);
        // With motion off the light is simply on the metal that was picked.
        tap(&mut runtime, "metal-gunmetal");
        assert!(close(centre(&runtime, "control-lit-26"), centre(&runtime, "metal-gunmetal")));
        tap(&mut runtime, "reduce-motion");
        assert!(!runtime.state.settings.reduce_motion);
        // A press anywhere else closes it and presses nothing underneath. The tile's own end is
        // anywhere else: on Windows the tools stand further left, and so does what they open.
        let route = runtime.state.nav.current().clone();
        let [x, y, _, h] = rect(&runtime, "tile-0");
        let beside = (x + 12.0, y + h / 2.0);
        assert!(beside.0 < rect(&runtime, "appearance-panel")[0]);
        runtime.pointer_down(beside.0, beside.1);
        runtime.pointer_up(beside.0, beside.1);
        runtime.frame(FRAME);
        assert!(!runtime.state.toolbar.appearance);
        assert_eq!(runtime.state.nav.current(), &route);
        settle(&mut runtime);
        assert!(runtime.find("appearance-panel").is_none());
    }
}

#[test]
fn one_popover_is_open_at_a_time_and_escape_closes_it_first() {
    let mut runtime = open(SIZE, 1.0);
    tap(&mut runtime, "now-playing");
    for (tool, panel) in [
        ("tool-appearance", "appearance-panel"),
        ("tool-visuals", "visuals-panel"),
        ("tool-queue", "connect-panel"),
        ("tool-appearance", "appearance-panel"),
        ("tool-devices", "connect-panel"),
    ] {
        tap(&mut runtime, tool);
        settle(&mut runtime);
        for other in ["appearance-panel", "visuals-panel", "connect-panel"] {
            assert_eq!(runtime.find(other).is_some(), other == panel, "{other} after {tool}");
        }
    }
    runtime.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    runtime.frame(FRAME);
    assert!(!runtime.state.toolbar.is_open());
    assert_eq!(runtime.state.nav.surface(), Surface::NowPlaying);
    // The tool closes what it opened.
    tap(&mut runtime, "tool-appearance");
    tap(&mut runtime, "tool-appearance");
    assert!(!runtime.state.toolbar.is_open());
}

/// The smallest window is lower than the backgrounds, their presets and the switch below them are high
/// at the large size. The switch is a wheel's turn away then, and all of it in sight in any other.
#[test]
fn every_choice_of_a_background_can_be_reached_in_the_smallest_window() {
    for (size, interface) in [(MIN_SIZE, Size::Large), (SIZE, Size::Large), (MIN_SIZE, Size::Compact)] {
        let mut runtime = open(size, 1.0);
        runtime.update(move |app, _| app.settings.size = interface);
        settle(&mut runtime);
        tap(&mut runtime, "tool-visuals");
        settle(&mut runtime);
        let [_, y, _, h] = rect(&runtime, "visuals-panel");
        assert!(y >= 0.0 && y + h <= size.1, "the panel ends at {} of {}", y + h, size.1);
        let within = |runtime: &Runtime<Tint>| {
            let [_, top, _, tall] = rect(runtime, "auto-preset");
            top >= y && top + tall <= y + h
        };
        if (size, interface) == (MIN_SIZE, Size::Large) {
            let [x, y, w, h] = rect(&runtime, "visuals-choices");
            runtime.wheel(x + w / 2.0, y + h / 2.0, -400.0);
            settle(&mut runtime);
        }
        assert!(within(&runtime), "{size:?} at {interface:?}: the switch is at {:?}", rect(&runtime, "auto-preset"));
        let on = runtime.state.settings.background.automatic;
        tap(&mut runtime, "auto-preset");
        assert_ne!(runtime.state.settings.background.automatic, on);
    }
}

/// The sheet has the keyboard and the presses, so what opened beside it could not be used.
#[test]
fn a_tool_opens_nothing_while_the_sheet_of_playlists_is_open() {
    for tool in ["tool-visuals", "tool-appearance", "tool-queue", "tool-devices", "tool-settings"] {
        let mut runtime = open(SIZE, 1.0);
        // The song is saved, so its tick opens the sheet of where.
        let uri = playing(&runtime).to_owned();
        runtime.update(|app, tx| app.send(tx, Intent::SetLiked { uri, liked: true }));
        settle(&mut runtime);
        tap(&mut runtime, "like");
        settle(&mut runtime);
        assert!(runtime.find("save-sheet").is_some());
        let opened = |app: &Tint| app.toolbar.is_open() || app.preferences.open.is_some();
        tap(&mut runtime, tool);
        settle(&mut runtime);
        assert!(!opened(&runtime.state), "{tool} opened something under the sheet");
        assert!(runtime.find("save-sheet").is_none(), "{tool}: a press outside closes the sheet");
        tap(&mut runtime, tool);
        assert!(opened(&runtime.state), "{tool} opens nothing with the sheet gone");
    }
}

// MARK: The switch on the Stats page

#[test]
fn the_period_picker_changes_the_period_and_its_swell_follows() {
    for (size, scale) in [(MIN_SIZE, 1.0), (SIZE, 2.0)] {
        let mut runtime = open(size, scale);
        tap(&mut runtime, "stats-link");
        settle(&mut runtime);
        assert!(close(centre(&runtime, "blob-2"), centre(&runtime, "period-week")));
        for period in [Period::All, Period::Today, Period::Month, Period::Week] {
            let key = format!("period-{}", period.key());
            let (from, to) = (centre(&runtime, "blob-2"), centre(&runtime, &key));
            tap(&mut runtime, &key);
            assert_eq!(runtime.state.settings.stats_period, period);
            let now = centre(&runtime, "blob-2");
            assert!(from.min(to) < now && now < from.max(to), "{key}: from {from} to {to}, now {now}");
            settle(&mut runtime);
            assert!(close(centre(&runtime, "blob-2"), to), "{key}");
            assert!(close(centre(&runtime, "control-lit-2"), to), "{key}");
        }
        for key in ["listening-chart", "top-artists", "top-songs"] {
            assert!(runtime.find(key).is_some(), "missing {key}");
        }
    }
}
