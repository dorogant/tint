//! What Stats makes of a history: plays counted once, damaged lines passed
//! over, and the page that shows it.

use rune::{Env, Runtime};
use std::io::{self, Read};
use tint_ui::app::{self, Backend, Intent, State, Tint};
use tint_ui::navigation::Route;
use tint_ui::settings::Size;
use tint_ui::stats::{self, Calendar, FixedZone, Own, Period};

const NOW: f64 = 1_797_789_600.0;

/// The numbers a history comes to, and how many of its lines were none.
fn load(source: impl Read) -> io::Result<(Own, usize)> {
    let history = stats::read(source, NOW)?;
    Ok((Own::new(&history.plays, NOW, Calendar::new(FixedZone(0), 0)), history.skipped))
}

#[test]
fn updates_do_not_double_count_and_partial_lines_do_not_hide_good_data() {
    let data = r#"
        {"uri":"spotify:track:1","name":"Old","artists":["Guest","Lead"],"artistURIs":["spotify:artist:lead"],"playedAt":1797789000.123456,"listenedSeconds":32}
        {"uri":"spotify:track:1","name":"New","artists":["Guest","Lead"],"playedAt":1797789000.123456,"listenedSeconds":124}
        {"uri":"spotify:track:1","name":"New","artists":["Guest","Lead"],"playedAt":1797789300.1,"listenedSeconds":52}
        {"uri":"ytmusic:track:2","name":"Ще раз","artists":["Guest"],"playedAt":1797789300.1,"listenedSeconds":90}
        {"uri":"broken","name":"Malformed","artists":[],"playedAt":1e100,"listenedSeconds":-1}
        {"uri":"spotify:track:3"#;
    let (own, skipped) = load(data.as_bytes()).unwrap();
    assert_eq!(skipped, 2);
    let week = own.numbers(Period::Week);
    assert_eq!((week.plays, week.songs, week.artists, week.seconds), (3, 2, 2, 266));
    assert_eq!(week.top_songs[0].name, "New");
    assert_eq!(week.top_artists[0].seconds, 266);
    assert_eq!(week.top_artists[1].seconds, 176);
    assert_eq!(week.bars.last().unwrap().seconds, 266);
}

#[test]
fn unreadable_data_is_not_an_empty_history() {
    assert!(load(&b"{}\nnot a play"[..]).is_err());
    assert!(load(io::repeat(b' ').take(32 * 1024 * 1024 + 1)).is_err());
    let (empty, skipped) = load(io::empty()).unwrap();
    assert_eq!(empty.numbers(Period::Week).plays, 0);
    assert_eq!(skipped, 0);
}

#[test]
fn last_twenty_thousand_unique_plays_are_kept_even_with_late_updates() {
    let mut data = String::new();
    for index in (0..=20_000).chain([0, 20_000]) {
        let seconds = if index == 0 { 900 } else { 30 };
        data.push_str(&format!(
            "{{\"uri\":\"same\",\"name\":\"Title\",\"artists\":[],\"playedAt\":{},\"listenedSeconds\":{seconds}}}\n",
            NOW - 20_000.0 + f64::from(index),
        ));
    }
    let (own, _) = load(data.as_bytes()).unwrap();
    assert_eq!(own.numbers(Period::Week).plays, 20_000);
    assert_eq!(own.numbers(Period::Week).seconds, 600_000);
}

struct Nobody;

impl Backend for Nobody {
    fn send(&mut self, _: &mut State, _: Intent) {}
}

#[test]
fn no_history_and_no_recent_plays_render_different_states() {
    let older = br#"{"uri":"song","name":"Title","artists":["Band"],"playedAt":1700000000,"listenedSeconds":45}"#;
    for (data, message) in [(&b""[..], "empty-history"), (&older[..], "empty-period")] {
        let mut app = Tint::new(Nobody);
        app.settings.size = Size::Compact;
        app.stats.own = Some(load(data).unwrap().0);
        app.nav.select(Route::Stats);
        let mut runtime = Runtime::new(app, app::view, (940.0, 850.0), Env { system_dark: true, scale: 1.0 });
        runtime.frame(0.0);
        assert!(runtime.find(message).is_some());
        assert!(runtime.find("top-artists").is_none());
        let (left, top) = runtime.find("period-all").unwrap();
        runtime.pointer_down(left, top);
        runtime.pointer_up(left, top);
        runtime.frame(1.0 / 60.0);
        assert_eq!(runtime.state.settings.stats_period, Period::All);
        assert_eq!(runtime.find("top-songs").is_some(), !data.is_empty());
    }
}
