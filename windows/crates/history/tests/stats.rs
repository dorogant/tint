//! The Stats page's own numbers against a history written by hand: every
//! figure of every period, where the periods begin in the listener's time zone
//! (across a clock change too), ties, and what the chart's bars cover. Ported
//! from the Mac's Tests/StatsTests.swift, with the same plays and answers.

use std::time::Instant;

use tint_history::{Calendar, History, LIMIT, ListeningStats, Period, Play, Step, Summary, Zone};

/// Kyiv: two hours ahead of UTC in winter, three in summer, clocks changing at
/// 01:00 UTC on the last Sundays of March and October, as the EU's do.
struct Kyiv;

fn days(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// The last Sunday of a 31-day month, at 01:00 UTC.
fn change(year: i64, month: u32) -> i64 {
    let last = days(year, month, 31);
    let sunday = last - (last + 3 - 6).rem_euclid(7);
    sunday * 86_400 + 3600
}

impl Zone for Kyiv {
    fn offset(&self, utc: i64) -> i64 {
        let year = 1970 + utc.div_euclid(86_400 * 365); // near enough to find the year's changes
        let year = if utc < days(year, 1, 1) * 86_400 { year - 1 } else { year };
        if (change(year, 3)..change(year, 10)).contains(&utc) { 3 * 3600 } else { 2 * 3600 }
    }
}

fn calendar() -> Calendar {
    Calendar::new(Kyiv, 0)
}

/// "2026-11-20 09:00" or "2026-11-20 09:00:59", on the listener's clock.
fn at(text: &str) -> f64 {
    let parts: Vec<i64> = text.split(['-', ' ', ':']).map(|part| part.parse().unwrap()).collect();
    let local = days(parts[0], parts[1] as u32, parts[2] as u32) * 86_400 + parts[3] * 3600 + parts[4] * 60 + parts.get(5).copied().unwrap_or(0);
    // Both offsets are tried; the one that maps back is the instant.
    [2 * 3600, 3 * 3600].into_iter().map(|offset| local - offset).find(|&utc| utc + Kyiv.offset(utc) == local).unwrap() as f64
}

fn play(id: &str, name: &str, artists: &[&str], uris: Option<&[&str]>, when: &str, seconds: i64) -> Play {
    Play {
        uri: format!("spotify:track:{id}"),
        name: name.into(),
        artists: artists.iter().map(|&artist| artist.into()).collect(),
        artist_uris: match uris {
            Some(uris) => uris.iter().map(|&uri| uri.into()).collect(),
            None => artists.iter().map(|artist| format!("spotify:artist:{}", artist.to_lowercase())).collect(),
        },
        album: Some(format!("Album {id}")),
        cover: Some(format!("https://i.scdn.co/image/{id}")),
        duration_ms: 200_000,
        played_at: at(when),
        listened_seconds: seconds,
    }
}

fn names<T>(items: &[T], name: impl Fn(&T) -> &str) -> Vec<&str> {
    items.iter().map(name).collect()
}

#[test]
fn kyiv_is_kyiv() {
    assert_eq!(at("2026-11-20 00:00"), (days(2026, 11, 19) * 86_400 + 22 * 3600) as f64, "winter: two hours ahead");
    assert_eq!(at("2026-10-22 00:00"), (days(2026, 10, 21) * 86_400 + 21 * 3600) as f64, "summer: three");
    assert_eq!(change(2026, 10), (days(2026, 10, 25) * 86_400 + 3600), "the clocks go back on 25 October 2026");
}

#[test]
fn periods() {
    let calendar = calendar();
    let now = at("2026-11-20 15:30");
    let mut plays = vec![
        play("a", "Alpha", &["X"], None, "2026-11-20 09:00", 200),
        play("a", "Alpha", &["X"], None, "2026-11-20 10:00", 100),         // the same song again
        play("b", "Beta", &["X", "Y"], None, "2026-11-20 00:00", 60),      // the first second of today
        play("c", "Gamma", &["Z"], Some(&[]), "2026-11-19 23:59:59", 300), // the last of yesterday, and it ran past midnight
        play("d", "Delta", &["Y"], None, "2026-11-14 00:00", 120),         // the first second of the seven days
        play("e", "Epsilon", &["W"], None, "2026-11-13 23:59:59", 500),    // one second too old for them
        play("f", "Zeta", &["W"], None, "2026-10-22 00:00", 30),           // the first second of the thirty days, in summer time
        play("g", "Eta", &["V"], None, "2026-10-21 23:59:59", 1000),       // one second too old for those
    ];
    // Order mustn't matter.
    plays.reverse();
    plays.swap(1, 5);
    let summary = Summary::new(&plays, now, &calendar);

    assert_eq!(ListeningStats::start(Period::Today, now, &calendar), at("2026-11-20 00:00"));
    assert_eq!(ListeningStats::start(Period::Week, now, &calendar), at("2026-11-14 00:00"));
    assert_eq!(ListeningStats::start(Period::Month, now, &calendar), at("2026-10-22 00:00"), "across the clock change too");

    let today = summary.get(Period::Today);
    assert_eq!((today.plays, today.seconds, today.songs, today.artists), (3, 360, 2, 2));
    assert_eq!(names(&today.top_songs, |song| &song.name), ["Alpha", "Beta"]);
    assert_eq!((today.top_songs[0].plays, today.top_songs[0].seconds), (2, 300), "a song played twice is one song with two plays");
    assert_eq!(names(&today.top_artists, |artist| &artist.name), ["X", "Y"]);
    assert_eq!((today.top_artists[0].seconds, today.top_artists[0].plays, today.top_artists[1].seconds), (360, 3, 60), "a featured artist is credited too");

    let week = summary.get(Period::Week);
    assert_eq!((week.plays, week.seconds, week.songs, week.artists), (5, 780, 4, 3));
    assert_eq!(names(&week.top_artists, |artist| &artist.name), ["X", "Z", "Y"], "artists go by time listened, not by plays");
    assert_eq!(week.top_artists.iter().map(|artist| artist.seconds).collect::<Vec<_>>(), [360, 300, 180]);
    assert_eq!(names(&week.top_songs, |song| &song.name), ["Alpha", "Gamma", "Delta", "Beta"], "songs go by plays, then by time");
    assert!(week.top_artists[1].uri.is_none() && week.top_artists[0].uri.as_deref() == Some("spotify:artist:x"), "an artist stored without a link has none");

    let month = summary.get(Period::Month);
    assert_eq!((month.plays, month.seconds, month.songs, month.artists), (7, 1310, 6, 4));
    assert_eq!((month.top_artists[0].name.as_str(), month.top_artists[0].seconds, month.top_artists[0].plays), ("W", 530, 2));

    let all = summary.get(Period::All);
    assert_eq!((all.plays, all.seconds, all.songs, all.artists, all.top_artists[0].name.as_str()), (8, 2310, 7, 5, "V"));
    assert_eq!(summary.since, Some(at("2026-10-21 23:59:59")), "counting since the oldest play");

    // The bars.
    assert_eq!((today.step, today.bars.len(), today.bars[0].start), (Step::Hour, 24, at("2026-11-20 00:00")));
    let filled: Vec<String> = today.bars.iter().enumerate().filter(|(_, bar)| bar.seconds > 0).map(|(index, bar)| format!("{index}:{}", bar.seconds)).collect();
    assert_eq!(filled, ["0:60", "9:200", "10:100"], "today is drawn by the hour");
    assert_eq!(week.step, Step::Day);
    assert_eq!(week.bars.iter().map(|bar| bar.start).collect::<Vec<_>>(), (14..=20).map(|day| at(&format!("2026-11-{day} 00:00"))).collect::<Vec<_>>());
    assert_eq!(week.bars.iter().map(|bar| bar.seconds).collect::<Vec<_>>(), [120, 0, 0, 0, 0, 300, 360]);
    assert_eq!(week.bars.iter().map(|bar| bar.plays).collect::<Vec<_>>(), [1, 0, 0, 0, 0, 1, 3]);
    assert_eq!((month.step, month.bars.len(), month.bars[0].start, month.bars[0].seconds), (Step::Day, 30, at("2026-10-22 00:00"), 30));
    assert_eq!((month.bars[22].start, month.bars[22].seconds, month.bars[29].seconds), (at("2026-11-13 00:00"), 500, 360), "midnights before and after the clocks changed");
    assert_eq!(month.bars.iter().map(|bar| bar.seconds).sum::<i64>(), month.seconds, "the bars add up to the totals");
    assert_eq!(month.bars.iter().map(|bar| bar.plays).sum::<i64>(), month.plays);
    assert_eq!((all.step, all.bars.len(), all.bars[0].start, all.bars[0].seconds), (Step::Day, 31, at("2026-10-21 00:00"), 1000), "a month of history by the day");

    // An empty history: zeros and empty bars, never a crash or a missing chart.
    let empty = Summary::new(&[], now, &calendar);
    assert!(empty.since.is_none());
    for period in Period::ALL {
        let stats = empty.get(period);
        assert!(stats.plays == 0 && stats.seconds == 0 && stats.songs == 0 && stats.artists == 0);
        assert!(stats.top_artists.is_empty() && stats.top_songs.is_empty() && stats.bars.iter().all(|bar| bar.seconds == 0 && bar.plays == 0));
    }
    assert_eq!(Period::ALL.map(|period| empty.get(period).bars.len()), [24, 7, 30, 7], "and still has its empty bars");

    // The first day of a history: all time is a week with one day in it.
    let first = Summary::new(&[play("a", "Alpha", &["X"], None, "2026-11-20 09:00", 45)], now, &calendar);
    assert_eq!(first.get(Period::All).bars.iter().map(|bar| bar.seconds).collect::<Vec<_>>(), [0, 0, 0, 0, 0, 0, 45]);
    assert_eq!(first.since, Some(at("2026-11-20 09:00")));
}

#[test]
fn ties() {
    let calendar = calendar();
    let now = at("2026-11-20 15:30");
    let plays = vec![
        play("z", "Zed", &["Quinn"], None, "2026-11-20 09:00", 100),
        play("y", "abe", &["paula"], None, "2026-11-20 10:00", 100),
        play("x", "Mid", &["Paula"], Some(&["spotify:artist:other"]), "2026-11-20 11:00", 100),
    ];
    let stats = ListeningStats::new(&plays, Period::Today, now, &calendar);
    assert_eq!(names(&stats.top_songs, |song| &song.name), ["abe", "Mid", "Zed"], "level songs go by name, whatever the case");
    assert_eq!(names(&stats.top_artists, |artist| &artist.id), ["spotify:artist:other", "spotify:artist:paula", "spotify:artist:quinn"], "namesakes by their links");
    let reversed: Vec<Play> = plays.iter().rev().cloned().collect();
    assert_eq!(stats, ListeningStats::new(&reversed, Period::Today, now, &calendar), "the order plays come in changes nothing");

    // One artist under two spellings of the name: the link decides, the newest play names them.
    let plays = vec![
        play("a", "One", &["Röyksopp"], Some(&["spotify:artist:r"]), "2026-11-20 09:00", 50),
        play("b", "Two", &["Royksopp"], Some(&["spotify:artist:r"]), "2026-11-20 10:00", 70),
        // Two artists and one link: nobody can say whose it is, so both go by name.
        play("c", "Three", &["Solo", "Guest"], Some(&["spotify:artist:guest"]), "2026-11-20 11:00", 40),
    ];
    let stats = ListeningStats::new(&plays, Period::Today, now, &calendar);
    assert_eq!(stats.artists, 3);
    let first = &stats.top_artists[0];
    assert_eq!((first.id.as_str(), first.name.as_str(), first.uri.as_deref(), first.seconds, first.plays), ("spotify:artist:r", "Royksopp", Some("spotify:artist:r"), 120, 2));
    assert!(stats.top_artists[1..].iter().all(|artist| artist.uri.is_none()));
    assert!(stats.top_songs.iter().find(|song| song.uri == "spotify:track:c").unwrap().artist_uris.is_empty(), "links that don't pair up are dropped");

    // More than the lists hold.
    let plays: Vec<Play> = (0..15).map(|index| play(&format!("s{index}"), &format!("Song {index}"), &[&format!("Artist {index}")], None, "2026-11-20 09:00", 30 + index)).collect();
    let stats = ListeningStats::new(&plays, Period::Today, now, &calendar);
    assert_eq!((stats.top_artists.len(), stats.top_songs.len(), stats.songs, stats.artists), (10, 10, 15, 15));
    assert_eq!(stats.top_artists[0].name, "Artist 14");
}

#[test]
fn charts() {
    let calendar = calendar();
    // The day the clocks go back has 25 hours, the day they go forward 23.
    let autumn = ListeningStats::new(&[play("a", "A", &["X"], None, "2026-10-25 12:00", 60)], Period::Today, at("2026-10-25 20:00"), &calendar);
    assert_eq!((autumn.bars.len(), autumn.bars.iter().map(|bar| bar.plays).sum::<i64>(), autumn.bars[13].plays), (25, 1, 1), "noon in the fourteenth");
    let spring = ListeningStats::new(&[], Period::Today, at("2026-03-29 20:00"), &calendar);
    assert_eq!(spring.bars.len(), 23);

    // Two months of history go by the week, from the week of the first play to this one.
    let now = at("2026-11-20 15:30"); // a Friday; weeks begin on Monday here
    let mut plays = vec![
        play("a", "A", &["X"], None, "2026-09-23 18:00", 100),
        play("b", "B", &["X"], None, "2026-11-20 09:00", 50),
        play("c", "C", &["X"], None, "2026-11-15 23:00", 25),
    ];
    let stats = ListeningStats::new(&plays, Period::All, now, &calendar);
    assert_eq!((stats.step, stats.bars.len()), (Step::Week, 9));
    assert_eq!((stats.bars[0].start, stats.bars[8].start), (at("2026-09-21 00:00"), at("2026-11-16 00:00")), "Monday to Monday");
    assert_eq!((stats.bars[0].seconds, stats.bars[8].seconds, stats.bars[7].seconds), (100, 50, 25), "each play in its week");
    assert_eq!(stats.bars.iter().map(|bar| bar.plays).sum::<i64>(), 3);

    // Over half a year goes by the month.
    plays.push(play("d", "D", &["X"], None, "2025-10-31 23:30", 75));
    let stats = ListeningStats::new(&plays, Period::All, now, &calendar);
    assert_eq!((stats.step, stats.bars.len()), (Step::Month, 14));
    assert_eq!((stats.bars[0].start, stats.bars[0].seconds), (at("2025-10-01 00:00"), 75));
    assert_eq!((stats.bars[13].start, stats.bars[13].seconds, stats.bars[11].seconds), (at("2026-11-01 00:00"), 75, 100));
    // The other periods keep their shape however old the history is.
    assert_eq!(ListeningStats::new(&plays, Period::Week, now, &calendar).bars.len(), 7);
}

/// Through the store itself: a play that goes on is written again, and counts once with its last length.
#[test]
fn history() {
    let calendar = calendar();
    let now = at("2026-11-20 15:30");
    let mut store = History::new(None);
    store.record(play("a", "Alpha", &["X"], None, "2026-11-20 09:00", 31));
    store.record(play("a", "Alpha", &["X"], None, "2026-11-20 09:00", 180));
    store.record(play("a", "Alpha", &["X"], None, "2026-11-20 09:10", 40));
    store.record(play("b", "Beta", &["Y"], None, "2026-11-19 22:00", 60));
    let summary = Summary::new(&store.plays(), now, &calendar);
    let today = summary.get(Period::Today);
    assert_eq!((today.plays, today.seconds, today.top_songs[0].plays), (2, 220, 2), "a play that went on counts once, at its full length");
    assert_eq!((summary.get(Period::Week).plays, summary.get(Period::Week).seconds, summary.since), (3, 280, Some(at("2026-11-19 22:00"))));

    // The size the history can reach: the page's whole summary must not take long.
    let many: Vec<Play> = (0..LIMIT)
        .map(|index| Play {
            uri: format!("spotify:track:t{}", index % 3000),
            name: format!("Song {}", index % 3000),
            artists: vec![format!("Artist {}", index % 400), format!("Guest {}", index % 37)],
            artist_uris: vec![format!("spotify:artist:a{}", index % 400), format!("spotify:artist:g{}", index % 37)],
            album: None,
            cover: None,
            duration_ms: 200_000,
            played_at: now - index as f64 * 1700.0,
            listened_seconds: 60 + (index % 200) as i64,
        })
        .collect();
    let started = Instant::now();
    let large = Summary::new(&many, now, &calendar);
    let took = started.elapsed();
    assert_eq!((large.get(Period::All).plays, large.get(Period::All).songs, large.get(Period::All).step), (LIMIT as i64, 3000, Step::Month));
    assert!(took.as_secs_f64() < 2.0, "a full history of 20,000 plays must be summarised quickly ({took:?})");
    println!("  20,000 plays, four periods: {:.0} ms", took.as_secs_f64() * 1000.0);
}
