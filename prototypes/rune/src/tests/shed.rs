//! The drop a saved song's plus lets go of, in the whole window.

use super::backdrop::{Screen, TURN, apart, behind, within};
use super::*;
use tint_ui::backdrop::Backdrop;
use tint_ui::model::Kept;

/// A playlist's page over a background that stands still, with its second song saved nowhere.
fn page(scene: impl FnOnce(&mut Tint)) -> Option<Screen> {
    let mut runtime = counting(SIZE);
    runtime.update(|app, _| {
        app.settings.background = behind(Backdrop::Gradient);
        app.nav.select(Route::Playlist("1".into()));
        scene(app);
    });
    settle(&mut runtime);
    let mut screen = Screen::over(runtime, SIZE, 1.0)?;
    screen.run(1.5);
    Some(screen)
}

fn there(screen: &Screen) -> bool {
    screen.runtime.find("shed").is_some()
}

/// It leaves from the plus that was pressed, the row takes its colour, and then the window is as it is with motion
/// off. On its way no view is built.
#[test]
fn a_saved_song_s_drop_runs_to_songs_and_leaves_nothing_behind() {
    let _turn = TURN.lock().unwrap_or_else(|gone| gone.into_inner());
    for plus in ["row-101-keep", "like"] {
        let shown = |moves: bool| {
            let mut screen = page(|app| app.settings.reduce_motion = !moves)?;
            let row = rect(&screen.runtime, "songs-link");
            let before = screen.draw(FRAME);
            tap(&mut screen.runtime, plus);
            assert_eq!(there(&screen), moves, "{plus}");
            // The row while it swallows it, against how it was.
            screen.run(0.1);
            let built = builds();
            let on_the_way: Vec<_> = (0..24).map(|_| screen.draw(FRAME)).collect();
            let builds = builds() - built;
            let most = on_the_way.iter().map(|picture| apart(&within(&screen, &before, row), &within(&screen, picture, row))).fold(0.0, f32::max);
            // Past its end, and past the hint at the pointer.
            screen.runtime.pointer_move(3.0, 3.0);
            screen.run(3.0);
            assert!(!there(&screen) && !screen.gfx.moves(), "{plus}: it is never over");
            Some((most, builds, screen.draw(FRAME)))
        };
        let Some((most, built, ends)) = shown(true) else { return };
        let (none, _, still) = shown(false).unwrap();
        assert!(most > 0.02 && none < 0.002, "{plus}: the row changes by {most}, and by {none} without it");
        assert!(built <= 1, "{plus}: {built} views are built on its way");
        let off = apart(&ends, &still);
        assert!(off < 0.0005, "{plus}: it leaves {off} behind");
    }
}

/// It has nowhere to run to there, and the song is saved all the same.
#[test]
fn on_now_playing_there_is_none_to_be_seen() {
    let _turn = TURN.lock().unwrap_or_else(|gone| gone.into_inner());
    let Some(mut screen) = page(|app| app.nav.show(Surface::NowPlaying)) else { return };
    let Some(plus) = ["like", "stage-like", "keep"].into_iter().find(|key| screen.runtime.presented(key).is_some()) else {
        panic!("no plus on the page")
    };
    let uri = screen.runtime.state.player.track.as_ref().unwrap().uri.clone();
    tap(&mut screen.runtime, plus);
    screen.run(0.2);
    assert_eq!(screen.runtime.state.saved.get(&uri), Some(Kept::Liked));
    assert!(!there(&screen), "a drop with nowhere to go");
}
