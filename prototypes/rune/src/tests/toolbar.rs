//! The toolbar and what it opens, clicked through over the made-up session.

use super::{FRAME, arrives, centre, close, log, open, playing, press, rect, settle, tap, turn};
use crate::fixture::Fixture;
use rune::{ChromeInsets, Key, KeyEvent, Mods, Runtime};
use tint_ui::app::{Intent, MIN_SIZE, SIZE, TOOLBAR, Tint};
use tint_ui::fx::Metal;
use tint_ui::model::{Connect, ConnectSection, Device, Loadable};
use tint_ui::navigation::{Route, Service, Surface};
use tint_ui::settings::{Language, Size};
use tint_ui::stats::Period;
use tint_ui::transport::{Command, Playback};
use tint_ui::words::t;

#[test]
fn only_a_confirmed_device_lights_up() {
    let mut runtime = open(SIZE, 1.0);
    tap(&mut runtime, "tool-devices");
    settle(&mut runtime);
    let before = rect(&runtime, "device-phone");
    runtime.update(|app, _| {
        app.connect.transferring = Some("phone".into());
        app.connect.loading = true;
    });
    runtime.frame(FRAME);
    let light = |window: &Runtime<Tint>, key: &str| window.presented(key).unwrap_or_else(|| panic!("missing {key}")).1;
    assert_eq!(light(&runtime, "device-light-tint"), 1.0);
    assert_eq!(light(&runtime, "device-light-phone"), 0.0);
    arrives(&mut runtime, |state| {
        state.connect.loading = false;
        state.connect.transferring = None;
        for device in &mut state.connect.devices {
            device.active = device.id == "phone";
        }
    });
    runtime.frame(0.06);
    for key in ["device-light-tint", "device-light-phone"] {
        let alpha = light(&runtime, key);
        assert!(alpha > 0.0 && alpha < 1.0, "{key}: {alpha}");
    }
    assert_eq!(rect(&runtime, "device-phone"), before);
    assert_eq!(rect(&runtime, "device-light-phone"), before);
    settle(&mut runtime);
    assert_eq!(light(&runtime, "device-light-tint"), 0.0);
    assert_eq!(light(&runtime, "device-light-phone"), 1.0);
}

#[test]
fn tool_panels_grow_from_the_button_only_for_a_pointer() {
    for (tool, panel) in [("tool-appearance", "appearance-panel"), ("tool-visuals", "visuals-panel")] {
        let mut runtime = open(SIZE, 1.0);
        tap(&mut runtime, tool);
        runtime.frame(FRAME);
        let scale = runtime.presented_pose(panel).unwrap().scale;
        assert!((0.97..1.0).contains(&scale), "{panel}: {scale}");
        let [left, top, width, _] = rect(&runtime, panel);
        settle(&mut runtime);
        let [end, above, wide, _] = rect(&runtime, panel);
        assert!(left > end && close(left + width, end + wide) && close(top, above));
        super::key(&mut runtime, Key::Escape);
        assert!(runtime.find(panel).is_none());
        runtime.update(move |_, tx| tx.focus(tool, true));
        runtime.frame(FRAME);
        super::key(&mut runtime, Key::Enter);
        assert_eq!(runtime.presented_pose(panel).unwrap().scale, 1.0);
        assert_eq!(runtime.presented(panel).unwrap().1, 1.0);
        tap(&mut runtime, tool);
        runtime.update(|app, _| app.settings.reduce_motion = true);
        settle(&mut runtime);
        tap(&mut runtime, tool);
        assert_eq!(runtime.presented_pose(panel).unwrap().scale, 1.0);
    }
}

#[test]
fn browsing_motion_presses_only_the_queued_cover_and_releases_on_cancel() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "tool-queue");
    log(&mut runtime);
    for reduced in [false, true] {
        runtime.update(|app, _| app.settings.reduce_motion = reduced);
        settle(&mut runtime);
        let row = rect(&runtime, "queue-1");
        let cover = rect(&runtime, "queue-1-cover");
        let other = rect(&runtime, "queue-0-cover");
        runtime.pointer_down(row[0] + row[2] / 2.0, row[1] + row[3] / 2.0);
        super::run(&mut runtime, 0.18);
        assert_eq!(rect(&runtime, "queue-1"), row);
        assert_eq!(rect(&runtime, "queue-0-cover"), other);
        assert!(close(rect(&runtime, "queue-1-cover")[2], cover[2] * if reduced { 1.0 } else { 0.96 }));
        runtime.pointer_move(1.0, 1.0);
        runtime.pointer_up(1.0, 1.0);
        super::run(&mut runtime, 0.18);
        assert_eq!(rect(&runtime, "queue-1-cover"), cover);
    }
    assert!(log(&mut runtime).is_empty());
}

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

/// Most of the next song's queue is this one's. Put in its place as the devices are at a press, the whole list went dark
/// and came back with every song, and again as Spotify's answer moved it up.
#[test]
fn the_queue_stays_in_sight_as_one_song_follows_another() {
    let mut runtime = open(SIZE, 1.0);
    tap(&mut runtime, "tool-queue");
    settle(&mut runtime);
    let stays = |runtime: &Runtime<Tint>, song: &str| {
        let row = format!("/queued:{song}/");
        let elements = runtime.elements();
        let inside = elements.iter().filter(|element| !element.exiting && element.path.contains(&row)).map(|element| element.opacity);
        inside.reduce(f32::min).unwrap_or(0.0)
    };
    let still = runtime.state.connect.queue[3].uri.clone();
    assert_eq!(stays(&runtime, &still), 1.0);
    arrives(&mut runtime, |state| {
        state.player.generation += 1;
        state.player.track = Some(state.connect.queue[0].clone());
        state.connect.loading = true;
    });
    for frame in 0..20 {
        assert_eq!(stays(&runtime, &still), 1.0, "{frame} after the song");
        runtime.frame(FRAME);
    }
    arrives(&mut runtime, |state| {
        state.connect.current = Some(state.connect.queue.remove(0));
        state.connect.loading = false;
    });
    for frame in 0..20 {
        assert_eq!(stays(&runtime, &still), 1.0, "{frame} after the answer");
        runtime.frame(FRAME);
    }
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

/// The host opens the list for a song that has nowhere to go, and says of a device that was chosen
/// that it was: Spotify itself calls none the active one before something plays.
#[test]
fn the_list_of_devices_says_what_it_was_opened_for_and_where_the_music_will_go() {
    let mut runtime = open(SIZE, 1.0);
    let says = |runtime: &Runtime<Tint>, words: &str| runtime.elements().iter().filter(|element| element.text.as_deref() == Some(words)).count();
    let (ask, next) = (t("Choose where to play."), t("Will play here"));
    tap(&mut runtime, "tool-devices");
    assert_eq!((says(&runtime, ask), says(&runtime, next)), (0, 0));
    runtime.update(|app, _| {
        app.connect.choosing = true;
        app.connect.chosen = Some("phone".into());
    });
    runtime.frame(FRAME);
    assert_eq!((says(&runtime, ask), says(&runtime, next)), (1, 0), "another one is active");
    runtime.update(|app, _| app.connect.devices.iter_mut().for_each(|device| device.active = false));
    runtime.frame(FRAME);
    assert_eq!((says(&runtime, ask), says(&runtime, next)), (1, 1));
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

/// With the queue open each song asks for it again, and most answers are there in a quarter of a second: at each
/// song a mark flashed up and Refresh blinked.
#[test]
fn an_answer_that_comes_at_once_isnt_seen_to_have_been_waited_for() {
    let mut runtime = open(SIZE, 1.0);
    tap(&mut runtime, "tool-queue");
    settle(&mut runtime);
    runtime.update(|app, tx| {
        app.connect.loading = true;
        tx.animated();
    });
    let seen = |runtime: &Runtime<Tint>| ["connect-waits", "connect-refresh"].map(|key| runtime.presented(key).map_or(0.0, |(_, seen)| seen));
    for frame in 0..15 {
        runtime.frame(FRAME);
        let [mark, refresh] = seen(&runtime);
        assert!(mark < 0.05 && refresh > 0.85, "at {frame} the mark is seen at {mark} and Refresh at {refresh}");
    }
    settle(&mut runtime);
    let [mark, refresh] = seen(&runtime);
    assert!(mark > 0.95 && refresh < 0.5, "nothing says that it is waited for: {mark}, {refresh}");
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
    tap(&mut runtime, "playlist-0");
    assert!(runtime.find("connect-panel").is_none());
    assert_eq!(runtime.state.nav.current(), &Route::Home);
    assert!(log(&mut runtime).is_empty());
    tap(&mut runtime, "playlist-0");
    assert_eq!(runtime.state.nav.current(), &Route::Playlist("0".into()));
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

/// The refusal took the place of the list, and there was nothing to press but "Reconnect".
#[test]
fn a_device_that_is_refused_is_told_of_over_the_list_which_goes_on_working() {
    let mut runtime = open(MIN_SIZE, 1.0);
    tap(&mut runtime, "tool-devices");
    let row = rect(&runtime, "device-phone");
    runtime.update(|app, _| app.connect.error = Some("Couldn't switch to that device. Check that it is on and try again.".into()));
    settle(&mut runtime);
    assert!(runtime.find("connect-refused").is_some() && runtime.find("connect-reconnect").is_none());
    let moved = rect(&runtime, "device-phone");
    assert_eq!((row[0], row[2..].to_vec()), (moved[0], moved[2..].to_vec()));
    tap(&mut runtime, "device-phone");
    assert!(runtime.state.connect.devices.iter().any(|device| device.id == "phone" && device.active));
}

// MARK: Beside the volume

/// The words, what comes next and where it plays stood in the toolbar, a window away from the song.
#[test]
fn the_bar_has_room_for_all_of_it_at_every_window_and_interface_size() {
    let line = [
        "shuffle", "previous", "play", "next", "repeat", "open-player", "progress", "bar-lyrics", "tool-queue", "tool-devices", "mute", "volume", "bar-open",
    ];
    for size in [MIN_SIZE, SIZE, (1920.0, 1080.0)] {
        for interface in Size::ALL {
            let mut runtime = open(size, 1.0);
            runtime.update(|app, _| app.settings.size = *interface);
            settle(&mut runtime);
            let bar = rect(&runtime, "bar");
            let mut edge = bar[0] + runtime.state.scale().px(16.0) - 0.5;
            for key in line {
                let [x, y, w, h] = rect(&runtime, key);
                assert!(x >= edge, "{interface:?} at {size:?}: {key} starts at {x}, over what ends at {edge}");
                assert!(y >= bar[1] && y + h <= bar[1] + bar[3], "{interface:?} at {size:?}: {key} leaves the bar");
                edge = x + w - 0.5;
            }
            let end = bar[0] + bar[2] - runtime.state.scale().px(16.0);
            assert!(edge <= end, "{interface:?} at {size:?}: the last button ends at {edge}, and there is room up to {end}");
            // The song is in the middle of the window wherever there is room for that.
            let song = centre(&runtime, "bar-song");
            assert!(size == MIN_SIZE || size.0 / runtime.state.scale().factor < 928.0 || close(song, size.0 / 2.0), "{interface:?} at {size:?}: {song}");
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
        for (surface, controls) in [("library", &["play", "next", "volume"][..]), ("player", &["cover", "stage-song", "progress-stage", "play", "next", "volume"][..])] {
            let mut runtime = open(size, 1.0);
            if surface == "player" {
                tap(&mut runtime, "open-player");
            }
            settle(&mut runtime);
            tap(&mut runtime, "tool-queue");
            settle(&mut runtime);
            let [left, top, width, height] = rect(&runtime, "connect-panel");
            assert!(left >= 0.0 && top >= 0.0 && left + width <= size.0 && top + height <= size.1, "{surface} at {size:?}");
            for key in controls {
                let [x, y, w, h] = rect(&runtime, key);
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

/// Whatever stands over them: without the words the cover is in the middle of the page.
#[test]
fn the_queue_opens_over_the_controls_of_now_playing_and_at_their_end() {
    for (size, interface) in [(MIN_SIZE, Size::Large), (SIZE, Size::Standard), ((1374.0, 811.0), Size::Large), ((1100.0, 700.0), Size::Standard)] {
        let mut runtime = open(size, 1.0);
        runtime.state.settings.size = interface;
        runtime.state.settings.split_lyrics = false;
        tap(&mut runtime, "open-player");
        settle(&mut runtime);
        tap(&mut runtime, "tool-queue");
        settle(&mut runtime);
        let ([left, top, width, tall], [x, y, w, _]) = (rect(&runtime, "connect-panel"), rect(&runtime, "stage-deck"));
        assert!(top >= 0.0 && top + tall <= y + 0.5, "{interface:?} at {size:?}: from {top}, {tall} tall, over controls at {y}");
        assert!(close(left + width, x + w), "{interface:?} at {size:?}: it ends at {}, they at {}", left + width, x + w);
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

// MARK: The line at the top

/// The room the system takes for the window's own buttons: none in full screen, at the start on a Mac, at the end on Windows.
fn buttons() -> [ChromeInsets; 3] {
    let (none, mut mac, mut windows) = (ChromeInsets::default(), ChromeInsets::default(), ChromeInsets::default());
    (mac.leading, windows.trailing) = (70.0, 138.0);
    [none, mac, windows]
}

#[test]
fn the_toolbar_has_room_for_its_line_on_every_page_at_every_size() {
    let long = "Songs for the Whole of a Very Long Winter and What Came After It";
    for size in [MIN_SIZE, SIZE, (1920.0, 1080.0)] {
        let mut runtime = open(size, 1.0);
        runtime.update(move |app, _| {
            app.settings.reduce_motion = true;
            app.nav.select(Route::Playlist("3".into()));
        });
        settle(&mut runtime);
        runtime.update(move |app, _| {
            let Some(Loadable::Ready(page)) = app.library.collections.get_mut("spotify:playlist:3") else { panic!("the page hasn't loaded") };
            page.title = long.into();
        });
        for chrome in buttons() {
            for (interface, language) in Size::ALL.iter().flat_map(|size| [(*size, Language::English), (*size, Language::Ukrainian)]) {
                for (surface, line) in [
                    (Surface::Library, ["back", "search-field", "tools"]),
                    (Surface::NowPlaying, ["back", "stage-tools", "tools"]),
                    (Surface::Lyrics, ["back", "stage-tools", "tools"]),
                ] {
                    runtime.update(move |app, _| {
                        (app.settings.size, app.settings.language) = (interface, language);
                        app.nav.show(surface);
                    });
                    settle(&mut runtime);
                    // A window without a system round it forgets them when the strip's height changes.
                    runtime.set_chrome_insets(chrome);
                    settle(&mut runtime);
                    let case = format!("{surface:?} at {size:?}, {interface:?}, {language:?}, {chrome:?}");
                    let strip = runtime.state.scale().px(TOOLBAR);
                    // Eight points at the standard size, and seven at Windows' Compact, which is smaller
                    // than the Mac's.
                    let gap = runtime.state.scale().px(8.0) - 0.5;
                    let mut edge = chrome.leading;
                    for key in line {
                        let [x, y, w, h] = rect(&runtime, key);
                        assert!(x >= edge + gap, "{case}: {key} starts at {x}, right after what ends at {edge}");
                        assert!(y >= 0.0 && y + h <= strip, "{case}: {key} leaves the strip");
                        edge = x + w;
                    }
                    assert!(edge <= size.0 - chrome.trailing - gap, "{case}: the tools end at {edge}");
                    // On the window's centre line, as the song is in the bar, and wide enough to be seen as a field.
                    if surface == Surface::Library {
                        assert!((centre(&runtime, "search-field") - size.0 / 2.0).abs() <= 0.5, "{case}: {:?}", rect(&runtime, "search-field"));
                        assert!(rect(&runtime, "search-field")[2] >= 300.0, "{case}: {:?}", rect(&runtime, "search-field"));
                    }
                }
            }
        }
    }
}

/// What the toolbars of a Mac's own apps measure: one height for all of the glass, round the line the window's
/// buttons are on, each glyph in the middle of a place as wide as that, and even room round what is lit on it.
#[test]
fn the_toolbars_glass_measures_what_the_systems_does() {
    for &interface in Size::ALL {
        let mut runtime = open(SIZE, 1.0);
        runtime.update(move |app, _| app.settings.size = interface);
        settle(&mut runtime);
        let strip = runtime.state.scale().px(TOOLBAR);
        let [.., tall] = rect(&runtime, "tools");
        if cfg!(target_os = "macos") && interface == Size::Standard {
            assert_eq!(tall, 36.0);
        }
        // Each a slot as high, in whole points and with as much over it as under it.
        let stands = |runtime: &Runtime<Tint>, key: &str| {
            let [_, y, _, h] = rect(runtime, key);
            assert!(h == tall && y.fract() == 0.0 && y + h / 2.0 == strip / 2.0, "{interface:?}: {key} is {h} high, {y} down in {strip}");
        };
        ["back", "search-field", "tools"].iter().for_each(|key| stands(&runtime, key));
        let [left, top, wide, _] = rect(&runtime, "tools");
        let places = ["tool-visuals", "tool-appearance", "tool-settings"].map(|key| rect(&runtime, key));
        assert_eq!(places, [0.0, 1.0, 2.0].map(|at| [left + at * tall, top, tall, tall]), "{interface:?}");
        assert_eq!(wide, 3.0 * tall);

        tap(&mut runtime, "open-player");
        settle(&mut runtime);
        ["back", "stage-tools", "tools"].iter().for_each(|key| stands(&runtime, key));
        let ([left, top, wide, _], screen, [x, y, w, h]) = (rect(&runtime, "stage-tools"), rect(&runtime, "tv-mode"), rect(&runtime, "toggle-lyrics"));
        assert_eq!(screen, [left, top, tall, tall], "{interface:?}");
        let room = [x - (left + tall), y - top, left + wide - (x + w), top + tall - (y + h)];
        assert_eq!(room, [0.0, room[1], room[1], room[1]], "{interface:?}: the room round what is lit");
        assert!((2.0..=5.0).contains(&room[1]), "{interface:?}: {room:?}");
    }
}

/// The same line as over the library, so that nothing on it moves as the pages turn.
#[test]
fn back_and_the_tools_stay_where_they_are_from_page_to_page() {
    for size in [MIN_SIZE, SIZE] {
        let mut runtime = open(size, 1.0);
        turn(&mut runtime, "playlist-3");
        settle(&mut runtime);
        let places = |runtime: &Runtime<Tint>| (rect(runtime, "back")[..2].to_vec(), rect(runtime, "tools"));
        let before = places(&runtime);
        for page in ["open-player", "back", "bar-lyrics", "bar-lyrics"] {
            tap(&mut runtime, page);
            for frame in 0..60 {
                assert_eq!(places(&runtime), before, "{frame} frames after {page}");
                runtime.frame(FRAME);
            }
        }
    }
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
    turn(&mut runtime, "open-player");
    for (tool, panel) in [
        ("tool-appearance", "appearance-panel"),
        ("tool-visuals", "visuals-panel"),
        ("cover", "cover-panel"),
        ("tool-queue", "connect-panel"),
        ("cover", "cover-panel"),
        ("tool-appearance", "appearance-panel"),
        ("tool-devices", "connect-panel"),
    ] {
        tap(&mut runtime, tool);
        settle(&mut runtime);
        for other in ["appearance-panel", "visuals-panel", "connect-panel", "cover-panel"] {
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
    // Nor does the key of what comes next.
    let mut runtime = open(SIZE, 1.0);
    let uri = playing(&runtime).to_owned();
    runtime.update(|app, tx| app.send(tx, Intent::SetLiked { uri, liked: true }));
    settle(&mut runtime);
    tap(&mut runtime, "like");
    settle(&mut runtime);
    press(&mut runtime, Key::Command('u'), Mods::CMD);
    settle(&mut runtime);
    assert!(!runtime.state.toolbar.is_open() && runtime.find("save-sheet").is_some(), "the key opened something under the sheet");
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
