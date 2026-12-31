//! Names that are too long for their place, wherever there is a list.

use super::*;
use rune::ElementInfo;
use tint_ui::app::State;
use tint_ui::cut;
use tint_ui::model::{Card, Collection, Entry, Shelf, Track};
use tint_ui::search::{History, Past};

type Change = fn(&mut String);

/// More than any place has room for, and in three scripts.
fn longer(name: &mut String) {
    let short = std::mem::take(name);
    *name = format!("{short} (Original Motion Picture Soundtrack) [2023 Remaster], музика з кінофільму, 夜に駆ける, the second part of {short} with all that was left out of the first");
}

fn song(track: &mut Track, change: Change) {
    change(&mut track.name);
    track.artists.iter_mut().for_each(|artist| change(&mut artist.name));
    if let Some(album) = &mut track.album {
        change(&mut album.name);
    }
}

fn songs(entries: &mut [Entry], change: Change) {
    entries.iter_mut().for_each(|entry| song(&mut entry.track, change));
}

fn card(card: &mut Card, change: Change) {
    change(&mut card.title);
    if let Some(subtitle) = &mut card.subtitle {
        change(subtitle);
    }
}

fn shelves(shelves: &mut [Shelf], change: Change) {
    shelves.iter_mut().flat_map(|shelf| &mut shelf.cards).for_each(|one| card(one, change));
}

fn page(page: &mut Collection, change: Change) {
    change(&mut page.title);
    change(&mut page.byline);
    change(&mut page.about);
    page.artists.iter_mut().for_each(|artist| change(&mut artist.name));
    page.genres.iter_mut().for_each(change);
    songs(&mut page.entries, change);
    page.revision += 1;
    let releases = page.releases.kinds.iter_mut().flat_map(|kind| &mut kind.items).chain(&mut page.releases.popular);
    releases.for_each(|release| card(&mut release.card, change));
}

/// Gives everything that is listed, played or found another name.
fn rename(app: &mut Tint, change: Change) {
    let State { library, player, connect, search, stats, .. } = &mut **app;
    for cards in [&mut library.albums, &mut library.artists, &mut library.playlists] {
        if let Loadable::Ready(cards) = cards {
            cards.iter_mut().for_each(|one| card(one, change));
        }
    }
    if let Loadable::Ready(home) = &mut library.home {
        home.shortcuts.iter_mut().for_each(|one| card(one, change));
        home.recent.iter_mut().for_each(|recent| song(&mut recent.track, change));
        shelves(&mut home.shelves, change);
    }
    for open in library.collections.values_mut() {
        if let Loadable::Ready(open) = open {
            page(open, change);
        }
    }
    library.places.list.iter_mut().for_each(|place| change(&mut place.title));
    let heard = player.track.iter_mut().chain(&mut connect.current).chain(&mut connect.queue);
    heard.for_each(|track| song(track, change));
    if let Loadable::Ready(results) = &mut search.results {
        songs(&mut results.songs, change);
        shelves(&mut results.shelves, change);
    }
    search.history = History::of(
        search.history.past().iter().cloned().map(|mut past| {
            match &mut past {
                Past::Words(words) => change(words),
                Past::Card(found) => card(found, change),
                Past::Song(track) => song(track, change),
            }
            past
        }).collect(),
    );
    for ranking in &mut stats.rankings {
        if let Loadable::Ready(ranking) = ranking {
            ranking.artists.cards.iter_mut().for_each(|one| card(one, change));
            songs(&mut ranking.songs, change);
        }
    }
}

/// A window at rest on `scene`, with other names.
fn renamed(scene: &str, size: (f32, f32), scale: f32, change: Change) -> Runtime<Tint> {
    let mut runtime = open(size, scale);
    let set = SCENES.iter().find(|(name, _)| *name == scene).expect("a scene").1;
    runtime.update(|app, _| {
        app.settings.reduce_motion = true;
        set(app);
    });
    // Its songs come with an answer, and have their own names until then.
    run(&mut runtime, 0.2);
    runtime.update(|app, _| rename(app, change));
    run(&mut runtime, 0.2);
    runtime
}

/// What has words in it on `scene`, all names there too long.
fn written(scene: &str, size: (f32, f32), scale: f32) -> Vec<ElementInfo> {
    let mut runtime = renamed(scene, size, scale, longer);
    if scene == "playlist" {
        // And the sheet that asks where a song goes, over it: once to like the song, once to ask.
        tap(&mut runtime, "row-0-keep");
        tap(&mut runtime, "row-0-keep");
        runtime.update(|app, _| app.library.places.list.iter_mut().for_each(|place| longer(&mut place.title)));
        runtime.frame(FRAME);
        runtime.frame(FRAME);
        assert!(runtime.find("save-sheet").is_some());
    }
    runtime.elements().into_iter().filter(|element| element.text.is_some()).collect()
}

/// Wherever songs, albums, artists and playlists are listed.
const LISTS: [&str; 19] = [
    "home", "large", "albums", "artists", "songs", "playlist", "playlist-long", "playlist-own", "album", "artist", "releases", "releases-covers", "releases-failed",
    "search", "search-recent", "stats", "queue", "queue-shown", "card",
];

/// Where those few are that Rune still cuts: they stand alone on their page, and how much room they have
/// hangs on the button beside them.
fn alone(scene: &str, at: [f32; 4]) -> bool {
    scene.starts_with("releases") && at[1] < 300.0
}

#[test]
fn long_names_are_cut_where_rune_would_cut_them_and_not_by_rune() {
    for (size, scale) in [((1360.0, 860.0), 2.0), ((960.0, 640.0), 1.25)] {
        let mut cuts = 0;
        for scene in LISTS {
            cut::leave(true);
            let theirs = written(scene, size, scale);
            cut::leave(false);
            let ours = written(scene, size, scale);
            assert_eq!(theirs.len(), ours.len(), "{scene} has another number of names");
            for (theirs, ours) in theirs.iter().zip(&ours) {
                let what = format!("{scene} at {size:?}, {:?} {:?}: {:?} and not {:?}", ours.key, ours.text, ours.rect, theirs.rect);
                assert!(!ours.text_cut || alone(scene, ours.rect), "Rune cuts {what}");
                cuts += usize::from(theirs.text_cut && !ours.text_cut);
                // Rune lets a line go half a pixel past its room, which is more of a point on a coarse display:
                // a letter less is shown there. A line lower on the page may be a pixel off.
                let (letter, pixel) = (ours.text_style.as_ref().map_or(13.0, |style| style.size) * 1.5, 1.0 / scale + 0.01);
                let [x, y, wide, _] = [0, 1, 2, 3].map(|side| theirs.rect[side] - ours.rect[side]);
                assert!(x.abs() < 0.6 && y.abs() <= pixel && (-0.6..letter).contains(&wide), "{what}");
                let shown = |element: &ElementInfo| element.text_size.map_or(0.0, |size| size[0]);
                assert!((-0.6..letter).contains(&(shown(theirs) - shown(ours))), "{what}: {} wide and not {}", shown(ours), shown(theirs));
                assert_eq!(theirs.accessible_name, ours.accessible_name, "{scene}");
                assert_eq!(theirs.help, ours.help, "{what}");
            }
        }
        assert!(cuts > 400, "only {cuts} were too long at {size:?}");
    }
}

/// They stood at the right of whatever room they had, away from their covers, and a playlist's owner had the
/// figures behind the name change places.
#[test]
fn names_read_from_the_right_stand_where_all_others_do() {
    const SIZE: (f32, f32) = (1360.0, 860.0);
    for scene in ["playlist-own", "albums", "releases", "queue-shown", "search-recent"] {
        let runtime = renamed(scene, SIZE, 1.0, |name| *name = "شخص يشبهني".into());
        let Some(mut screen) = super::backdrop::Screen::over(runtime, SIZE, 1.0) else { return };
        let picture = screen.draw(FRAME);
        let mut seen = 0;
        for name in screen.runtime.elements().iter().filter(|element| element.text.as_deref().is_some_and(|text| text.contains("شخص"))) {
            let ([x, y, w, h], [long, _]) = (name.rect, name.text_size.unwrap());
            // One with no room to spare says nothing, nor does one that is under the bar.
            if w < long + 20.0 || y < 0.0 || y + h > 760.0 {
                continue;
            }
            // White, or the accent's blue where it plays. No cover's light behind a title is as bright.
            let bright = |x: usize, y: usize| picture[(y * SIZE.0 as usize + x) * 4..][..3].iter().map(|part| u32::from(*part)).sum::<u32>() > 360;
            let lit = |x: &usize| (y as usize..(y + h) as usize).any(|y| bright(*x, y));
            // The last of a list fades out at its end.
            let Some(first) = (x as usize..(x + w) as usize).find(lit) else { continue };
            seen += 1;
            assert!(first as f32 - x < 12.0, "{scene}: {:?} in {:?} begins at {first}", name.text, name.rect);
        }
        assert!(seen > 3, "{scene}: only {seen} have room to spare");
    }
}
