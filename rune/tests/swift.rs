//! The same questions put to the Mac app's own Swift models, compiled here from
//! its sources, and their answers compared with this crate's.

#![cfg(target_os = "macos")]

use serde_json::{Value, json};
use std::{fs::File, path::Path, process::Command};
use tint_ui::navigation::{Navigator, Route, Service, Surface};
use tint_ui::stats::{self, Calendar, FixedZone, Own, Period};

#[test]
fn compare_with_production_swift_models() {
    let executable = Path::new(env!("CARGO_TARGET_TMPDIR")).join("tint-reference");
    let status = Command::new("swiftc")
        .args(["-swift-version", "6", "tests/Reference.swift"])
        .args([
            "../Sources/Floe/API/Models.swift",
            "../Sources/Floe/API/MusicService.swift",
            "../Sources/Floe/Core/CoreEvent.swift",
            "../Sources/Floe/Library/ListeningHistory.swift",
            "../Sources/Floe/Library/Navigator.swift",
            "../Sources/Floe/Stats/ListeningStats.swift",
        ])
        .arg("-o")
        .arg(&executable)
        .status()
        .unwrap();
    assert!(status.success());

    let actions = [
        "spotify:playlist:first", "stats", "player", "hide", "lyrics", "back", "back", "search", "search",
        "spotify:artist:second", "search", "close", "back", "ytmusic:album:third", "spotify", "back", "back",
    ];
    let fixture = "../prototypes/rune/plays.jsonl";
    let output = Command::new(executable).arg(fixture).args(actions).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let reference: Value = serde_json::from_slice(&output.stdout).unwrap();
    let now = 1_797_789_600.0;
    let history = stats::read(File::open(fixture).unwrap(), now).unwrap();
    let own = Own::new(&history.plays, now, Calendar::new(FixedZone(0), 0));
    for period in Period::ALL {
        let numbers = own.numbers(period);
        let bars: Vec<_> = numbers.bars.iter().map(|bar| [bar.start as i64, bar.plays, bar.seconds]).collect();
        let songs: Vec<_> = numbers.top_songs.iter().map(|song| &song.uri).collect();
        let artists: Vec<_> = numbers.top_artists.iter().map(|artist| &artist.id).collect();
        let actual = json!({
            "counts": [numbers.plays, numbers.seconds, numbers.songs, numbers.artists],
            "bars": bars, "songs": songs, "artists": artists,
        });
        assert_eq!(actual, reference[period.key()], "{period:?}");
    }
    let mut nav = Navigator::default();
    for (index, action) in actions.iter().enumerate() {
        match *action {
            "stats" => nav.select(Route::Stats),
            "search" => nav.select(Route::Search),
            "close" => nav.close_search(),
            "player" => nav.show(Surface::NowPlaying),
            "lyrics" => nav.show(Surface::Lyrics),
            "hide" => nav.set_controls_hidden(true),
            "spotify" => nav.show_service(Service::Spotify),
            "back" => nav.back(),
            uri => assert!(nav.open(uri)),
        }
        let state = [
            format!("{:?}", nav.surface()), format!("{:?}", nav.service()), format!("{:?}", nav.current()),
            format!("{:?}", nav.section()), format!("{:?}", nav.arrival()), nav.controls_hidden().to_string(),
            nav.can_go_back().to_string(), nav.search_focus_request().to_string(),
        ].map(|field| field.to_lowercase());
        assert_eq!(json!(state), reference["navigation"][index], "step {index}: {action}");
    }
}
