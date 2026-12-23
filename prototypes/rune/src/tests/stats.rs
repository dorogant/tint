//! The Stats page, pressed through over the made-up session.

use super::backdrop::{Screen, TURN, apart, behind, within};
use super::*;
use tint_ui::backdrop::Backdrop;
use tint_ui::model::Account;
use tint_ui::settings::Range;
use tint_ui::stats::{Calendar, FixedZone, Own, Play, Stats};

fn stats(size: (f32, f32)) -> Runtime<Tint> {
    let mut runtime = open(size, 1.0);
    tap(&mut runtime, "stats-link");
    settle(&mut runtime);
    runtime
}

/// Scrolls to `key`. True when there is such a thing on the page.
fn reach(runtime: &mut Runtime<Tint>, key: &str) -> bool {
    runtime.update(|_, tx| tx.scroll_center(key));
    settle(runtime);
    runtime.find(key).is_some()
}

fn press(runtime: &mut Runtime<Tint>, key: &str) {
    assert!(reach(runtime, key), "missing {key}");
    tap(runtime, key);
}

fn names(runtime: &Runtime<Tint>, context: &str) -> Vec<String> {
    runtime.state.entries(context).expect("a list").iter().map(|entry| entry.track.uri.clone()).collect()
}

/// The row of Spotify's song at `place`.
fn ranked(runtime: &Runtime<Tint>, place: usize) -> String {
    format!("row-{}", runtime.state.entries(Stats::SPOTIFY).unwrap()[place].id)
}

#[test]
fn a_song_in_either_list_plays_and_the_next_one_is_the_next_in_that_list() {
    for size in [MIN_SIZE, SIZE] {
        for context in [Stats::OWN, Stats::SPOTIFY] {
            let mut runtime = stats(size);
            let songs = names(&runtime, context);
            // The middle of a row is the way to its album.
            let row = if context == Stats::OWN { "top-song-1".into() } else { format!("{}-number", ranked(&runtime, 1)) };
            press(&mut runtime, &row);
            assert_eq!(playing(&runtime), songs[1], "{context}");
            tap(&mut runtime, "next");
            assert_eq!(playing(&runtime), songs[2], "{context}");
            assert_eq!(runtime.state.nav.current(), &Route::Stats);
        }
    }
}

#[test]
fn an_artist_opens_their_page_and_one_without_an_address_is_looked_for() {
    // The study's plays name their artists and no more, as an older version of Tint wrote them.
    let mut runtime = stats(SIZE);
    let period = runtime.state.settings.stats_period;
    let first = runtime.state.stats.own.as_ref().unwrap().numbers(period).top_artists[0].name.clone();
    press(&mut runtime, "top-artist-0");
    assert_eq!(runtime.state.nav.current(), &Route::Search);
    assert_eq!(runtime.state.search.field.text, first);
    assert!(log(&mut runtime).iter().any(|intent| matches!(intent, Intent::Search(_))));
    tap(&mut runtime, "back");
    assert_eq!(runtime.state.nav.current(), &Route::Stats);

    let now = 1_797_789_600.0;
    let play = Play {
        uri: "spotify:track:1".into(),
        name: "Song".into(),
        artists: vec!["Aether Lines".into()],
        artist_uris: vec!["spotify:artist:3".into()],
        album: None,
        cover: None,
        duration_ms: 200_000,
        played_at: now - 60.0,
        listened_seconds: 45,
    };
    runtime.state.stats.own = Some(Own::new(&[play], now, Calendar::new(FixedZone(0), 0)));
    settle(&mut runtime);
    log(&mut runtime);
    press(&mut runtime, "top-artist-0");
    assert_eq!(runtime.state.nav.current(), &Route::Artist("3".into()));
    assert_eq!(log(&mut runtime)[0], Intent::Expect(Route::Artist("3".into())));
}

#[test]
fn another_stretch_asks_for_spotifys_ranking_of_it_and_starts_with_ten_songs() {
    let mut runtime = stats(MIN_SIZE);
    let (tenth, last) = (ranked(&runtime, 9), ranked(&runtime, names(&runtime, Stats::SPOTIFY).len() - 1));
    assert!(reach(&mut runtime, &tenth) && !reach(&mut runtime, &last));
    press(&mut runtime, "ranking-more");
    settle(&mut runtime);
    assert!(runtime.find("ranking-more").is_none());
    assert!(reach(&mut runtime, &last));
    log(&mut runtime);

    let first = names(&runtime, Stats::SPOTIFY)[0].clone();
    press(&mut runtime, "range-2");
    assert_eq!(runtime.state.settings.stats_range, Range::Year);
    assert_eq!(log(&mut runtime).iter().filter(|intent| matches!(intent, Intent::LoadRanking)).count(), 1);
    assert_ne!(names(&runtime, Stats::SPOTIFY)[0], first);
    let last = ranked(&runtime, names(&runtime, Stats::SPOTIFY).len() - 1);
    assert!(reach(&mut runtime, "ranking-more") && !reach(&mut runtime, &last));
}

#[test]
fn a_ranking_that_failed_can_be_tried_again_and_one_nobody_signed_in_for_says_so() {
    let mut runtime = stats(MIN_SIZE);
    runtime.state.stats.rankings[0] = Loadable::Failed("Spotify couldn't be reached. Check your connection.".into());
    settle(&mut runtime);
    assert!(reach(&mut runtime, "ranking-failed") && !reach(&mut runtime, "tracks"));
    log(&mut runtime);
    press(&mut runtime, "ranking-again");
    assert!(matches!(log(&mut runtime).as_slice(), [Intent::LoadRanking]));

    runtime.state.library.account = Some(Account::SignedOut(None));
    assert!(reach(&mut runtime, "ranking-signed-out") && !reach(&mut runtime, "ranking-failed"));
    // What was played here needs nobody signed in.
    assert!(reach(&mut runtime, "top-songs"));
}

/// The bars and the dates of one period were taken for the next one's, and for a third of a second
/// they crossed the lists below on their way to the places of what they had become.
#[test]
fn a_periods_chart_never_leaves_its_place() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut runtime = open(SIZE, 1.0);
    // A background that stands still, and no song: nothing else in the window changes.
    runtime.update(|app, _| app.settings.background = behind(Backdrop::Gradient));
    turn(&mut runtime, "stats-link");
    let Some(mut screen) = Screen::over(runtime, SIZE, 1.0) else { return };
    screen.run(1.0);
    // The headings of the two lists, which every period has where they are.
    let [x, y, w, _] = rect(&screen.runtime, "top-artists");
    let [far, _, wide, _] = rect(&screen.runtime, "top-songs");
    let headings = |screen: &Screen, pixels: &[u8]| within(screen, pixels, [x, y, far + wide - x, 25.0]);
    assert!(w > 0.0);
    for period in ["period-month", "period-today", "period-all", "period-week"] {
        let before = screen.compose(0.0, true);
        tap(&mut screen.runtime, period);
        for frame in 1..=24 {
            let now = screen.draw(FRAME);
            let off = apart(&headings(&screen, &before), &headings(&screen, &now));
            assert!(off < 0.002, "{period}: something of the chart crosses the headings below it, {off} at frame {frame}");
        }
    }
}

/// The dots of one period go to their places in the next one's, and nothing but the first press builds a view.
#[test]
fn a_period_s_dots_walk_to_the_next_one_s_and_rest_there() {
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let shown = |moves: bool| {
        let mut runtime = open(SIZE, 1.0);
        runtime.update(|app, _| {
            app.settings.background = behind(Backdrop::Gradient);
            app.settings.reduce_motion = !moves;
        });
        turn(&mut runtime, "stats-link");
        let mut screen = Screen::over(runtime, SIZE, 1.0)?;
        screen.run(1.0);
        let chart = rect(&screen.runtime, "listening-chart");
        let before = screen.draw(FRAME);
        tap(&mut screen.runtime, "period-month");
        let mut pictures = Vec::new();
        for _ in 0..60 {
            let picture = screen.draw(FRAME);
            pictures.push(within(&screen, &picture, chart));
        }
        Some((within(&screen, &before, chart), pictures))
    };
    let (Some((before, walked)), Some((_, still))) = (shown(true), shown(false)) else { return };
    let steps: Vec<f32> = walked.windows(2).map(|pair| apart(&pair[0], &pair[1])).collect();
    assert!(apart(&before, &walked[2]) < 0.01, "they jump off: {}", apart(&before, &walked[2]));
    assert!(steps[8..24].iter().all(|step| *step > 0.0) && steps[46..].iter().all(|step| *step == 0.0), "{steps:?}");
    assert!(walked[59] == still[59], "they don't end where the board is without motion: {}", apart(&walked[59], &still[59]));
}
