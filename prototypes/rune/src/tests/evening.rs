//! What an evening leaves behind. Pages, covers, songs and backgrounds come and go by the hundred,
//! and what the window holds after the last of them has to be what it held after the first few.

use super::backdrop::{Screen, TURN, behind};
use super::*;
use rune::{Key, KeyEvent, Mods, Pixels};
use tint_ui::backdrop::Backdrop;
use tint_ui::model::{AlbumRef, ArtId, Collection, CollectionKind, Entry, Palette, Track};
use tint_ui::navigation::{Route, Surface};
use tint_ui::transport::Command;

/// What the real session lets the covers take (`artwork.rs`), and the pages it keeps.
const COVERS: usize = 48 * 1024 * 1024;
const KEPT: usize = 12;

/// A cover nobody has seen before, decoded for a place `side` pixels across.
fn cover(app: &mut Tint, number: usize, side: u32) -> ArtId {
    let id = ArtId::from(format!("evening-{number}-{side}").as_str());
    let pixel = |at: u32| [(at % side * 255 / side) as u8, (at / side * 255 / side) as u8, (number * 37 % 256) as u8, 255];
    app.art.insert_sized(id.clone(), Pixels::from_rgba(side, side, (0..side * side).flat_map(pixel).collect()), side);
    id
}

fn song(app: &mut Tint, number: usize, side: u32) -> Track {
    Track {
        uri: format!("spotify:track:evening-{number}"),
        name: format!("Song {number}"),
        artists: Vec::new(),
        album: Some(AlbumRef { name: format!("Album {}", number / 9), uri: None }),
        duration_ms: 240_000.0,
        explicit: false,
        art: Some(cover(app, number, side)),
        playable: true,
    }
}

/// What the process holds, in megabytes: its footprint on a Mac, which counts the graphics
/// chip's share too, and what it has to itself on Windows.
fn held() -> f64 {
    let usage = procwatch::memory_usage();
    usage.footprint.or(usage.private_commit).unwrap_or(0) as f64 / 1_048_576.0
}

/// Four hours of songs, and somebody who can't leave the pages alone: 240 of them with 40 covers each.
/// What it settles at is the covers' share over what the window took before the first page, and
/// what the graphics driver keeps once Chladni's sand has been drawn. Not run with the others: it
/// takes a minute optimised, and minutes otherwise.
#[test]
#[ignore = "takes a minute, optimised"]
fn an_evening_leaves_nothing_behind() {
    const PAGES: usize = 240;
    const ROWS: usize = 40;
    let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut runtime = open(SIZE, 2.0);
    runtime.update(|app, tx| app.send(tx, Intent::Transport(Command::TogglePlayPause)));
    let Some(mut screen) = Screen::over(runtime, SIZE, 2.0) else { return };
    // As a window says once it has its graphics chip: no copy of the pictures is kept beside the chip's.
    screen.runtime.set_renderer_kind(rune::RendererKind::Gpu);
    let draw = |screen: &mut Screen, frames: usize| (0..frames).for_each(|_| drop(screen.render(1.0 / 30.0, false)));
    let kinds = Backdrop::ALL;
    draw(&mut screen, 90);
    let (before, mut after) = (held(), Vec::new());
    for page in 0..PAGES {
        // A playlist nobody has opened yet, each of its rows with a cover of its own.
        screen.runtime.update(|app, _| {
            let uri = |page: usize| format!("spotify:playlist:evening-{page}");
            let art = Some(cover(app, 1_000_000 + page, 400));
            let entries = (0..ROWS).map(|row| Entry::new(row as u64, song(app, page * ROWS + row, 80))).collect();
            let list = Collection { art, entries, ..Collection::new(uri(page), CollectionKind::Playlist, format!("Evening {page}")) };
            app.library.collections.insert(uri(page), Loadable::Ready(list));
            app.library.collections.remove(&uri(page.wrapping_sub(KEPT)));
            app.nav.select(Route::Playlist(format!("evening-{page}")));
        });
        draw(&mut screen, 6);
        for _ in 0..3 {
            screen.runtime.wheel(900.0, 500.0, -600.0);
            draw(&mut screen, 4);
        }
        if page % 4 == 1 {
            // The next song, on the surfaces that show it large.
            screen.runtime.update(|app, _| {
                let track = song(app, 2_000_000 + page, 900);
                let art = track.art.clone().expect("it was given one");
                let shade = (page * 6_151 % 0x100_0000) as u32;
                app.art.set_palette(art, Palette { colors: [shade, !shade & 0xff_ffff, shade / 2, shade / 3], accent: 0xaa_bbff, neutral: false });
                app.player.generation += 1;
                app.player.track = Some(track);
                app.nav.show(Surface::NowPlaying);
            });
            draw(&mut screen, 24);
            screen.runtime.update(|app, _| app.nav.show(Surface::Lyrics));
            draw(&mut screen, 12);
            screen.runtime.update(|app, _| app.nav.show(Surface::Library));
        }
        if page % 12 == 5 {
            screen.runtime.update(|app, _| app.settings.background = behind(kinds[page / 12 % kinds.len()]));
            draw(&mut screen, 12);
            tap(&mut screen.runtime, "tool-visuals");
            draw(&mut screen, 12);
            screen.runtime.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
            draw(&mut screen, 12);
        }
        // As the host's poll does: what was asked for is taken, which is what makes the other covers older.
        screen.runtime.update(|app, _| {
            app.art.take_wanted();
            app.art.trim(COVERS);
        });
        if (page + 1) % (PAGES / 10) == 0 {
            // The same place every time, and long enough for all that was leaving to have left.
            screen.runtime.update(|app, _| {
                app.nav.select(Route::Home);
                app.settings.background = behind(Backdrop::Mercury);
            });
            draw(&mut screen, 90);
            after.push(held());
        }
    }
    println!("{before:.0} MB before the first page; after each tenth of the evening {after:.0?}");
    // Once the covers have reached their share there is only the system's own coming and going.
    let mean = |tenths: &[f64]| tenths.iter().sum::<f64>() / tenths.len() as f64;
    let (early, late) = (mean(&after[2..5]), mean(&after[7..]));
    assert!(late < early + 25.0, "{early:.0} MB early in the evening and {late:.0} at its end");
}
