//! Keeping songs, putting them in playlists and looking through a long list,
//! pressed through over the made-up session.

use super::*;
use rune::PopupItem;
use tint_ui::library::Action;
use tint_ui::model::{Collection, CollectionKind, CoverStage, Crop, Entry, Kept, Library};

/// "On Repeat", a playlist the listener made.
const OWN: &str = "spotify:playlist:3";

fn write(runtime: &mut Runtime<Tint>, words: &str) {
    key(runtime, Key::Text(words.into()));
}

/// What the backend was asked of the library since the last look, nothing else.
pub(super) fn edits(runtime: &mut Runtime<Tint>) -> Vec<Action> {
    log(runtime).into_iter().filter_map(|intent| if let Intent::Library(action) = intent { Some(action) } else { None }).collect()
}

fn item<'a>(runtime: &'a Runtime<Tint>, id: &str) -> &'a PopupItem {
    runtime.state.browse.song_menu().and_then(|menu| menu.find(id)).unwrap_or_else(|| panic!("{id} isn't among {:?}", offered(runtime)))
}

fn songs(runtime: &Runtime<Tint>, list: &str) -> Vec<String> {
    runtime.state.entries(list).expect("the list").iter().map(|entry| entry.track.uri.clone()).collect()
}

#[test]
fn the_playlist_cover_is_the_owners_even_when_somebody_else_can_edit_songs() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "playlist-3");
    settle(&mut runtime);
    assert_eq!(rect(&runtime, "change-cover"), rect(&runtime, "library-cover"));
    runtime.update(|app, _| {
        let Some(Loadable::Ready(page)) = app.library.collections.get_mut(OWN) else { panic!("the list") };
        assert!(page.editable);
        page.owned = false;
    });
    runtime.frame(FRAME);
    assert!(runtime.find("change-cover").is_none());
    tap(&mut runtime, "library-cover");
    assert!(runtime.file_dialog().is_none());
}

#[test]
fn the_owner_renames_a_playlist_where_its_name_stands() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "playlist-3");
    settle(&mut runtime);
    log(&mut runtime);
    // The old name is selected, and typing takes its place.
    tap(&mut runtime, "collection-rename");
    settle(&mut runtime);
    write(&mut runtime, "Rainy days");
    key(&mut runtime, Key::Enter);
    let renamed = |name: &str| Action::Rename { playlist: OWN.into(), name: name.into() };
    assert_eq!(edits(&mut runtime), [renamed("Rainy days")]);
    assert_eq!(runtime.state.library.collection(OWN).ready().unwrap().title, "Rainy days");
    assert!(runtime.find("rename").is_none());
    // Escape, an empty field and another page leave it as it is.
    tap(&mut runtime, "collection-rename");
    settle(&mut runtime);
    write(&mut runtime, "No");
    key(&mut runtime, Key::Escape);
    tap(&mut runtime, "collection-rename");
    settle(&mut runtime);
    write(&mut runtime, " ");
    tap(&mut runtime, "rename-save");
    tap(&mut runtime, "collection-rename");
    settle(&mut runtime);
    turn(&mut runtime, "playlist-0");
    settle(&mut runtime);
    assert!(runtime.find("collection-rename").is_none(), "it is somebody else's");
    turn(&mut runtime, "playlist-3");
    settle(&mut runtime);
    assert!(runtime.find("rename").is_none() && edits(&mut runtime).is_empty());
}

#[test]
fn the_playlist_cover_picker_accepts_a_handle_and_asks_once_before_saving() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "playlist-3");
    settle(&mut runtime);
    log(&mut runtime);
    tap(&mut runtime, "change-cover");
    assert!(runtime.file_dialog_handles() && !runtime.file_dialog_multiple());
    assert_eq!(runtime.file_dialog().unwrap().1.filters[0].1, ["jpg", "jpeg", "png"]);
    runtime.resolve_file_dialog_handle(None).unwrap();
    runtime.frame(FRAME);
    assert!(edits(&mut runtime).is_empty());
    runtime.update(|_, tx| tx.focus("change-cover", true));
    runtime.frame(FRAME);
    key(&mut runtime, Key::Enter);
    runtime.resolve_file_dialog_handle(Some(rune::FileHandle::from_bytes("sky.png", vec![1]))).unwrap();
    settle(&mut runtime);
    assert!(matches!(&edits(&mut runtime)[..], [Action::ChooseCover { playlist, file }]
        if playlist == OWN && file.0.name() == "sky.png"));
    assert!(runtime.find("cover-note").is_some());
    tap(&mut runtime, "cover-save");
    assert_eq!(runtime.state.library.cover_edit.as_ref().unwrap().stage, CoverStage::Asking);
    assert!(runtime.find("cover-zoom").is_none());
    tap(&mut runtime, "cover-save");
    key(&mut runtime, Key::Escape);
    assert_eq!(edits(&mut runtime), [Action::SaveCover, Action::SaveCover, Action::CancelCover]);
    assert!(runtime.state.library.cover_edit.is_none());
    assert!(runtime.state.library.uploaded.is_empty());
    assert_eq!(runtime.state.nav.current(), &Route::Playlist("3".into()));
}

#[test]
fn a_dropped_playlist_cover_can_be_zoomed_moved_and_saved() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "playlist-3");
    settle(&mut runtime);
    log(&mut runtime);
    let [left, top, width, height] = rect(&runtime, "change-cover");
    let at = Some((left + width / 2.0, top + height / 2.0));
    runtime.drop_file_handles(vec![rune::FileHandle::from_bytes("photo.txt", vec![1])], at);
    runtime.frame(FRAME);
    assert!(edits(&mut runtime).is_empty());
    runtime.drop_file_handles(vec![rune::FileHandle::from_bytes("photo.JPG", vec![2])], at);
    settle(&mut runtime);
    assert!(matches!(&edits(&mut runtime)[..], [Action::ChooseCover { playlist, file }]
        if playlist == OWN && file.0.name() == "photo.JPG"));
    runtime.update(|app, _| app.library.cover_edit.as_mut().unwrap().needs_permission = false);
    runtime.frame(FRAME);
    assert!(runtime.find("cover-note").is_none());
    tap(&mut runtime, "cover-zoom");
    let crop = |runtime: &Runtime<Tint>| runtime.state.library.cover_edit.as_ref().unwrap().crop;
    assert_eq!(crop(&runtime), Crop { zoom: 2.0, ..Crop::default() });
    let [left, top, side, height] = rect(&runtime, "cover-preview");
    assert_eq!(side, height);
    carry(&mut runtime, "cover-preview", (left + 20.0 + side / 4.0, top - side));
    assert_eq!(crop(&runtime), Crop { x: 0.25, y: 1.0, zoom: 2.0 });
    let [across, down, wide, tall] = rect(&runtime, "cover-image");
    assert!(close(across, left - side / 4.0) && close(down, top - side));
    assert!(close(wide, side * 2.0) && close(tall, wide));
    runtime.update(|_, tx| tx.focus("cover-preview", true));
    runtime.frame(FRAME);
    key(&mut runtime, Key::Down);
    assert!(crop(&runtime).y < 1.0);
    tap(&mut runtime, "cover-save");
    assert_eq!(edits(&mut runtime), [Action::SaveCover]);
    assert!(runtime.state.library.cover_edit.is_none());
    assert!(runtime.state.library.uploaded.contains_key(OWN));
}

#[test]
fn the_playlist_cover_stays_put_while_saving_and_can_be_retried_after_an_error() {
    let mut runtime = open(MIN_SIZE, 1.0);
    runtime.update(|app, _| {
        app.settings.language = Language::Ukrainian;
        app.settings.size = Size::Huge;
        app.nav.select(Route::Playlist("3".into()));
        let mut edit = fixture::cover(OWN.into());
        edit.stage = CoverStage::Saving;
        app.library.cover_edit = Some(edit);
    });
    settle(&mut runtime);
    log(&mut runtime);
    tap(&mut runtime, "cover-save");
    tap(&mut runtime, "cover-cancel");
    key(&mut runtime, Key::Escape);
    assert!(edits(&mut runtime).is_empty());
    assert!(runtime.find("cover-editor").is_some());
    runtime.update(|app, _| {
        let edit = app.library.cover_edit.as_mut().unwrap();
        edit.stage = CoverStage::Ready;
        edit.error = Some("Не вдалося зберегти обкладинку. Спробуйте ще раз.".into());
    });
    runtime.frame(FRAME);
    assert!(runtime.find("cover-error").is_some());
    let [left, top, width, height] = rect(&runtime, "cover-editor");
    assert!(left >= 0.0 && top >= 0.0 && left + width <= MIN_SIZE.0 && top + height <= MIN_SIZE.1);
    tap(&mut runtime, "cover-cancel");
    assert_eq!(edits(&mut runtime), [Action::CancelCover]);
}

/// Carries the element keyed `key` to `(x, y)` and lets go there.
fn carry(runtime: &mut Runtime<Tint>, key: &str, to: (f32, f32)) {
    let [x, y, _, h] = rect(runtime, key);
    let from = (x + 20.0, y + h / 2.0);
    runtime.pointer_down(from.0, from.1);
    runtime.frame(FRAME);
    for step in 1..=8 {
        let part = step as f32 / 8.0;
        runtime.pointer_move(from.0 + (to.0 - from.0) * part, from.1 + (to.1 - from.1) * part);
        runtime.frame(FRAME);
    }
    runtime.pointer_up(to.0, to.1);
    runtime.frame(FRAME);
}

/// A playlist of `total` songs of which `here` have loaded.
fn part(here: usize, total: usize) -> Collection {
    let song = |index: usize| crate::fixture::playlist(1).entries[index % 12].track.clone();
    Collection {
        entries: (0..here).map(|index| Entry::new(index as u64, song(index))).collect(),
        total: Some(total),
        more: here < total,
        ..Collection::new("spotify:playlist:1", CollectionKind::Playlist, "Long")
    }
}

#[test]
fn a_song_is_kept_from_its_row_and_a_kept_one_shows_where() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "playlist-1");
    log(&mut runtime);
    // The first song of the page is in Liked Songs, the second is nowhere.
    let (kept, loose) = ("spotify:track:1", "spotify:track:2");
    assert_eq!((runtime.state.saved.get(kept), runtime.state.saved.get(loose)), (Some(Kept::Liked), Some(Kept::Nowhere)));
    tap(&mut runtime, "row-101-keep");
    assert_eq!(log(&mut runtime), [Intent::SetLiked { uri: loose.into(), liked: true }]);
    assert_eq!(runtime.state.saved.get(loose), Some(Kept::Liked));
    assert!(runtime.find("save-sheet").is_none());
    // Pressed again it doesn't lose the song: it asks where the song should be.
    tap(&mut runtime, "row-101-keep");
    assert_eq!(edits(&mut runtime), [Action::Locate { song: loose.into() }]);
    assert!(runtime.find("save-sheet").is_some());
    key(&mut runtime, Key::Escape);
    assert!(runtime.find("save-sheet").is_none());
    assert_eq!(runtime.state.saved.get(loose), Some(Kept::Liked));
    assert_eq!(runtime.state.nav.current(), &Route::Playlist("1".into()));
}

#[test]
fn a_right_click_offers_what_can_be_done_with_a_song_wherever_it_is() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "playlist-1");
    // In the middle of the row lies the album's link, which has no menu of its own.
    right(&mut runtime, "row-100");
    assert_eq!(offered(&runtime), ["queue", "unlike", "add", "album", "artist-0", "copy"]);
    pick(&mut runtime, "queue");
    assert_eq!(edits(&mut runtime), [Action::Queue { song: "spotify:track:1".into() }]);
    // The dots at the row's end open the same one.
    let [x, y, _, h] = rect(&runtime, "row-101");
    runtime.pointer_move(x + 200.0, y + h / 2.0);
    run(&mut runtime, 0.4);
    tap(&mut runtime, "row-101-more");
    assert_eq!(offered(&runtime), ["queue", "like", "add", "album", "artist-0", "copy"]);
    pick(&mut runtime, "copy");
    assert_eq!(runtime.state.saying(), Some("Link copied"));

    // The listener's own playlist can lose it.
    turn(&mut runtime, "playlist-3");
    right(&mut runtime, "row-302");
    assert!(item(&runtime, "remove").is_destructive());
    log(&mut runtime);
    let gone = songs(&runtime, OWN)[2].clone();
    pick(&mut runtime, "remove");
    assert_eq!(edits(&mut runtime), [Action::Remove { playlist: OWN.into(), song: gone.clone() }]);
    assert!(!songs(&runtime, OWN).contains(&gone));

    // A file of the listener's own has nothing else to offer, and nothing to set that apart from.
    runtime.update(|app, _| {
        let Some(Loadable::Ready(page)) = app.library.collections.get_mut(OWN) else { panic!("the list") };
        let track = &mut page.entries[0].track;
        (track.uri, track.album, track.playable) = ("spotify:local:Somebody::A+file:200".into(), None, false);
        track.artists.iter_mut().for_each(|artist| artist.uri = None);
    });
    runtime.frame(FRAME);
    right(&mut runtime, "row-300");
    let menu = runtime.state.browse.song_menu().or_else(|| runtime.popup_menu()).expect("a menu");
    assert!(matches!(menu.entries(), [PopupEntry::Item(only)] if only.id() == "remove"), "{} entries", menu.entries().len());
    key(&mut runtime, Key::Escape);

    // The bar's song, the queue's and Home's have the same menu, without a list to be taken from.
    for place in ["bar-song", "recent-1"] {
        turn(&mut runtime, "home-link");
        right(&mut runtime, place);
        assert_eq!(offered(&runtime).first().map(String::as_str), Some("queue"), "{place}");
        assert!(!offered(&runtime).contains(&"remove".to_owned()), "{place}");
        pick(&mut runtime, "artist-0");
        assert!(matches!(runtime.state.nav.current(), Route::Artist(_)), "{place}");
    }
}

/// On an album's page "Go to Album" would do nothing, as an artist's name on theirs would.
#[test]
fn a_songs_menu_leaves_out_the_page_it_is_opened_on() {
    let mut runtime = open(SIZE, 1.0);
    let menu = |runtime: &mut Runtime<Tint>, row: &str| {
        right(runtime, row);
        let menu = offered(runtime);
        key(runtime, Key::Escape);
        assert!(runtime.state.browse.song_menu().is_none());
        menu
    };
    let first = |runtime: &Runtime<Tint>, list: &str| format!("row-{}", runtime.state.entries(list).unwrap()[0].id);
    runtime.state.nav.select(Route::Album("1".into()));
    run(&mut runtime, 0.6);
    let row = first(&runtime, "spotify:album:1");
    assert_eq!(menu(&mut runtime, &row), ["queue", "unlike", "add", "artist-0", "copy"]);
    let artist = runtime.state.entries("spotify:album:1").unwrap()[0].track.artists[0].uri.clone().unwrap();
    assert!(runtime.state.nav.open(&artist));
    run(&mut runtime, 0.6);
    let row = first(&runtime, &artist);
    let there = menu(&mut runtime, &row);
    assert!(there.contains(&"album".to_owned()) && !there.contains(&"artist-0".to_owned()), "offered {there:?}");
    // From another view the same words lead back to it.
    let playing = runtime.state.entries(&artist).unwrap()[0].track.clone();
    runtime.state.player.track = Some(playing);
    turn(&mut runtime, "bar-lyrics");
    assert!(menu(&mut runtime, "bar-song").contains(&"artist-0".to_owned()));
}

#[test]
fn without_a_device_a_song_cant_be_queued() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "playlist-1");
    arrives(&mut runtime, |state| state.connect.available = false);
    right(&mut runtime, "row-100");
    assert!(!item(&runtime, "queue").is_enabled() && item(&runtime, "unlike").is_enabled());
    log(&mut runtime);
    tap(&mut runtime, "song-action-queue");
    assert!(edits(&mut runtime).is_empty());
    assert!(runtime.state.browse.song_menu().is_some());
}

#[test]
fn the_song_menu_takes_the_keys_and_an_outside_click_only_dismisses_it() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "playlist-1");
    right(&mut runtime, "row-101");
    log(&mut runtime);
    key(&mut runtime, Key::Right);
    tap(&mut runtime, "row-100");
    assert!(runtime.state.browse.song_menu().is_none());
    assert!(log(&mut runtime).is_empty());
    right(&mut runtime, "row-101");
    key(&mut runtime, Key::End);
    key(&mut runtime, Key::Down);
    key(&mut runtime, Key::Enter);
    assert_eq!(edits(&mut runtime), [Action::Queue { song: "spotify:track:2".into() }]);
    assert!(runtime.state.browse.song_menu().is_none());
}

#[test]
fn a_long_song_menu_fits_and_scrolls_to_the_last_action() {
    let mut runtime = open(MIN_SIZE, 1.0);
    runtime.update(|app, _| {
        app.settings.size = Size::Large;
        let artists = &mut app.player.track.as_mut().unwrap().artists;
        artists.resize(24, artists[0].clone());
    });
    run(&mut runtime, 0.4);
    right(&mut runtime, "bar-song");
    key(&mut runtime, Key::End);
    run(&mut runtime, 0.6);
    let [left, top, width, height] = rect(&runtime, "song-menu");
    assert!(left >= 0.0 && top >= 0.0 && left + width <= MIN_SIZE.0 && top + height <= MIN_SIZE.1);
    let [_, last, _, tall] = rect(&runtime, "song-action-copy");
    assert!(last >= top && last + tall <= top + height, "{last} + {tall} outside {top} + {height}");
    runtime.update(|app, tx| tint_ui::app::on_focus(app, false, tx));
    assert!(runtime.state.browse.song_menu().is_none());
}

#[test]
fn the_queues_menu_leads_out_of_its_panel_and_its_sheet_outlives_the_row() {
    let mut runtime = open(SIZE, 1.0);
    tap(&mut runtime, "tool-queue");
    run(&mut runtime, 0.4);
    right(&mut runtime, "queue-1");
    pick(&mut runtime, "album");
    assert!(matches!(runtime.state.nav.current(), Route::Album(_)));
    assert!(runtime.find("connect-panel").is_none());
    // The row it was opened from goes with its song; the sheet stays where it is.
    tap(&mut runtime, "tool-queue");
    run(&mut runtime, 0.4);
    right(&mut runtime, "queue-1");
    pick(&mut runtime, "add");
    run(&mut runtime, 0.4);
    let at = rect(&runtime, "save-sheet");
    arrives(&mut runtime, |state| state.connect.queue = Default::default());
    run(&mut runtime, 0.4);
    assert!(runtime.find("queue-1").is_none());
    assert_eq!(rect(&runtime, "save-sheet"), at);
    tap(&mut runtime, "save-cancel");
    assert!(runtime.find("save-sheet").is_none());
}

#[test]
fn library_motion_reserves_done_without_moving_cancel_or_sending_a_tick() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "playlist-1");
    turn(&mut runtime, "row-100-keep");
    log(&mut runtime);
    let cancel = rect(&runtime, "save-cancel");
    let place = "save-spotify:playlist:3";
    tap(&mut runtime, place);
    runtime.frame(0.04);
    let (during, opacity) = runtime.presented("save-done").unwrap();
    assert!(opacity > 0.0 && opacity < 1.0);
    run(&mut runtime, 0.3);
    assert_eq!(rect(&runtime, "save-cancel"), cancel);
    assert!(rect(&runtime, "save-done")[2] > during[2]);
    tap(&mut runtime, place);
    assert!(runtime.find("save-done").is_none());
    run(&mut runtime, 0.2);
    assert!(runtime.presented("save-done").is_none());
    assert_eq!(rect(&runtime, "save-cancel"), cancel);
    runtime.update(|_, tx| tx.focus(place, true));
    runtime.frame(FRAME);
    key(&mut runtime, Key::Enter);
    assert_eq!(runtime.presented("save-done").unwrap().1, 1.0);
    assert!(edits(&mut runtime).is_empty());
}

#[test]
fn the_sheet_gathers_its_ticks_and_sends_them_together() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "playlist-1");
    let song = "spotify:track:1";
    let sheet = |runtime: &mut Runtime<Tint>| {
        tap(runtime, "row-100-keep");
        run(runtime, 0.4);
        log(runtime);
    };
    sheet(&mut runtime);
    // Until something is ticked there is nothing to be done with.
    assert!(runtime.find("save-done").is_none());
    let (in_it, out) = ("spotify:playlist:3", "spotify:playlist:5");
    let held = |runtime: &Runtime<Tint>, list: &str| runtime.state.library.places.list.iter().find(|place| place.uri == list).and_then(|place| place.holds);
    assert_eq!((held(&runtime, in_it), held(&runtime, out)), (Some(true), Some(false)));
    tap(&mut runtime, &format!("save-{in_it}"));
    tap(&mut runtime, &format!("save-{out}"));
    assert!(edits(&mut runtime).is_empty(), "a tick was sent by itself");
    tap(&mut runtime, "save-done");
    assert_eq!(edits(&mut runtime), [Action::Keep { song: song.into(), places: vec![(in_it.into(), false), (out.into(), true)] }]);
    assert!(songs(&runtime, out).contains(&song.to_owned()) && !songs(&runtime, in_it).contains(&song.to_owned()));
    assert_eq!(runtime.state.saying(), Some("Saved 2 changes"));

    // Cancel and Escape drop what was ticked.
    for leave in ["cancel", "escape"] {
        sheet(&mut runtime);
        tap(&mut runtime, &format!("save-{out}"));
        if leave == "cancel" { tap(&mut runtime, "save-cancel") } else { key(&mut runtime, Key::Escape) }
        assert!(runtime.find("save-sheet").is_none(), "{leave} left it open");
        assert_eq!(edits(&mut runtime), [], "{leave}");
    }

    // The field has the keyboard: a name narrows the list and Enter is Done.
    sheet(&mut runtime);
    write(&mut runtime, "no such playlist");
    assert!(runtime.find("save-none").is_some() && runtime.find(&format!("save-{out}")).is_none());
    tap(&mut runtime, "save-find-clear");
    tap(&mut runtime, &format!("save-{out}"));
    tap(&mut runtime, "save-find");
    key(&mut runtime, Key::Enter);
    assert_eq!(edits(&mut runtime), [Action::Keep { song: song.into(), places: vec![(out.into(), false)] }]);
    assert!(runtime.find("save-sheet").is_none());
    assert!(!songs(&runtime, out).contains(&song.to_owned()));

    // One made here is named after the song and has it, and is seen at once whatever was looked for. It stays made, so
    // there is nothing to cancel.
    sheet(&mut runtime);
    write(&mut runtime, "no such playlist");
    assert!(says(&runtime, "Cancel") && !says(&runtime, "Done"));
    let name = runtime.state.entries("spotify:playlist:1").unwrap()[0].track.name.clone();
    tap(&mut runtime, "save-new");
    assert_eq!(edits(&mut runtime), [Action::Create { name: name.clone(), song: Some(song.into()) }]);
    let made = &runtime.state.library.places.list[1];
    assert_eq!((made.title.as_str(), made.holds), (name.as_str(), Some(true)));
    let made = made.uri.clone();
    run(&mut runtime, 0.4);
    assert!(runtime.find(&format!("save-{made}")).is_some(), "the new playlist can't be seen");
    assert!(says(&runtime, "Done") && !says(&runtime, "Cancel"));
}

#[test]
fn a_list_is_searched_and_sorted_and_plays_on_in_that_order() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "playlist-1");
    let row = |runtime: &Runtime<Tint>, id: usize| runtime.find(&format!("row-{id}")).is_some();
    let named = |runtime: &Runtime<Tint>, id: usize| runtime.state.entries("spotify:playlist:1").unwrap()[id - 100].track.name.clone();
    // Found by the first letters of its name, whatever their case.
    let wanted = named(&runtime, 104);
    tap(&mut runtime, "collection-find");
    write(&mut runtime, &wanted.to_uppercase());
    assert!(row(&runtime, 104) && !row(&runtime, 100), "“{wanted}” didn't narrow the list");
    log(&mut runtime);
    tap(&mut runtime, "row-104-number");
    let sent = log(&mut runtime);
    let [Intent::Play(Play::Among { page, songs: among, at, track })] = &sent[..] else { panic!("sent {sent:?}") };
    assert_eq!((page.as_str(), among[*at].as_str(), track.name.as_str()), ("spotify:playlist:1", track.uri.as_str(), wanted.as_str()));
    // The cross empties the field for something else to be typed.
    tap(&mut runtime, "collection-find-clear");
    write(&mut runtime, "nothing like it");
    assert!(runtime.find("collection-nothing").is_some() && runtime.find("tracks").is_none());
    // So does Escape, and the page stays.
    key(&mut runtime, Key::Escape);
    assert!(row(&runtime, 100) && runtime.find("collection-nothing").is_none());
    write(&mut runtime, &wanted);
    assert!(row(&runtime, 104) && !row(&runtime, 100), "what was typed after Escape went nowhere");
    key(&mut runtime, Key::Escape);

    tap(&mut runtime, "collection-sort");
    pick(&mut runtime, "Title");
    let mut names: Vec<(String, usize)> = (100..112).map(|id| (named(&runtime, id), id)).collect();
    names.sort();
    let places: Vec<f32> = names.iter().filter_map(|(_, id)| runtime.presented(&format!("row-{id}")).map(|(at, _)| at[1])).collect();
    assert!(places.len() > 5 && places.windows(2).all(|pair| pair[0] < pair[1]), "the rows stand at {places:?}");
    log(&mut runtime);
    tap(&mut runtime, &format!("row-{}-number", names[1].1));
    let sent = log(&mut runtime);
    let [Intent::Play(Play::Among { songs: among, at: 1, .. })] = &sent[..] else { panic!("sent {sent:?}") };
    let uri = |id: usize| runtime.state.entries("spotify:playlist:1").unwrap()[id - 100].track.uri.clone();
    assert_eq!(among, &names.iter().map(|(_, id)| uri(*id)).collect::<Vec<_>>());
    // Another page and back: the list is as it was left.
    turn(&mut runtime, "home-link");
    turn(&mut runtime, "back");
    assert!(rect(&runtime, &format!("row-{}", names[0].1))[1] < rect(&runtime, &format!("row-{}", names[1].1))[1]);
}

/// Rows keep the place of the one being read when others come or go above it. At the top of
/// the page there is none: a list put in another order from there is read from its head.
#[test]
fn an_order_and_a_search_leave_the_page_at_its_top() {
    let mut runtime = open(SIZE, 1.0);
    let list = "spotify:playlist:1";
    runtime.state.library.collections.insert(list.into(), Loadable::Ready(part(100, 100)));
    turn(&mut runtime, "playlist-1");
    settle(&mut runtime);
    let named = |runtime: &Runtime<Tint>, id: usize| runtime.state.entries(list).unwrap()[id].track.name.clone();
    let line = rect(&runtime, "collection-line");
    tap(&mut runtime, "collection-sort");
    pick(&mut runtime, "Title");
    settle(&mut runtime);
    assert_eq!(rect(&runtime, "collection-line"), line, "the page followed a song to its new place");
    tap(&mut runtime, "collection-sort");
    pick(&mut runtime, "Custom order");
    let (last, first) = (named(&runtime, 11), named(&runtime, 0));
    tap(&mut runtime, "collection-find");
    write(&mut runtime, &last);
    settle(&mut runtime);
    assert!(runtime.find("row-11").is_some() && runtime.find("row-0").is_none(), "“{last}” and “{first}”");
    key(&mut runtime, Key::Escape);
    settle(&mut runtime);
    assert_eq!(rect(&runtime, "collection-line"), line, "the page stayed with a song that was found");
    // Further down the row that is being read stays where it is.
    let [x, y, ..] = line;
    runtime.wheel(x + 200.0, y + 60.0, -2000.0);
    settle(&mut runtime);
    let read = (0..100).find(|id| runtime.presented(&format!("row-{id}")).is_some_and(|(at, _)| at[1] > y)).expect("a row in view");
    let before = rect(&runtime, &format!("row-{read}"));
    arrives(&mut runtime, |state| {
        let Some(Loadable::Ready(list)) = state.library.collections.get_mut("spotify:playlist:1") else { return };
        list.entries.insert(0, Entry::new(500, list.entries[3].track.clone()));
        list.revision += 1;
    });
    settle(&mut runtime);
    assert_eq!(rect(&runtime, &format!("row-{read}")), before);
}

#[test]
fn a_long_list_asks_for_more_as_its_end_nears_and_for_all_of_it_to_be_searched() {
    let mut runtime = open(SIZE, 1.0);
    let list = "spotify:playlist:1";
    runtime.state.library.collections.insert(list.into(), Loadable::Ready(part(100, 260)));
    turn(&mut runtime, "playlist-1");
    assert_eq!(edits(&mut runtime), [], "songs were asked for that nobody is near");
    let [x, y, ..] = rect(&runtime, "row-3");
    runtime.wheel(x + 200.0, y, -100_000.0);
    settle(&mut runtime);
    let more = |all| Action::More { list: list.into(), all };
    let sent = edits(&mut runtime);
    assert!(!sent.is_empty() && sent.iter().all(|action| action == &more(false)), "sent {sent:?}");
    // While they are on their way nothing more is asked for, and there are places for them.
    arrives(&mut runtime, |state| {
        let Some(Loadable::Ready(list)) = state.library.collections.get_mut("spotify:playlist:1") else { return };
        list.loading = true;
        list.revision += 1;
    });
    runtime.wheel(x + 200.0, y, 300.0);
    settle(&mut runtime);
    runtime.wheel(x + 200.0, y, -100_000.0);
    settle(&mut runtime);
    assert_eq!(edits(&mut runtime), []);
    assert!(runtime.find("row-next-0").is_some());
    // To be searched it has to be here whole, and once the search is over it hasn't.
    runtime.wheel(x + 200.0, y, 100_000.0);
    settle(&mut runtime);
    tap(&mut runtime, "collection-find");
    write(&mut runtime, "zzz");
    assert_eq!(edits(&mut runtime), [more(true)]);
    assert!(runtime.find("collection-reading").is_some() && runtime.find("collection-nothing").is_some());
    key(&mut runtime, Key::Escape);
    assert_eq!(edits(&mut runtime), [more(false)]);
}

/// The host lets a page go once a dozen others have been opened, and what it was looked
/// through for stays. Come back to, the list asks for the rest of itself again.
#[test]
fn a_searched_list_that_comes_back_in_part_asks_for_the_rest_of_it() {
    let mut runtime = open(SIZE, 1.0);
    let list = "spotify:playlist:1";
    let more = |all| Action::More { list: list.into(), all };
    let loads = |runtime: &mut Runtime<Tint>| {
        arrives(runtime, |state| drop(state.library.collections.insert("spotify:playlist:1".into(), Loadable::Ready(part(100, 260)))));
    };
    loads(&mut runtime);
    turn(&mut runtime, "playlist-1");
    tap(&mut runtime, "collection-find");
    write(&mut runtime, "zzz");
    assert_eq!(edits(&mut runtime), [more(true)]);
    turn(&mut runtime, "home-link");
    arrives(&mut runtime, |state| drop(state.library.collections.insert("spotify:playlist:1".into(), Loadable::Loading)));
    turn(&mut runtime, "back");
    assert_eq!(edits(&mut runtime), []);
    loads(&mut runtime);
    settle(&mut runtime);
    assert!(runtime.find("collection-nothing").is_some());
    assert_eq!(edits(&mut runtime), [more(true)], "nobody is looking through the rest");
    // An order wants all of it as well, and coming near its end doesn't call that off.
    tap(&mut runtime, "collection-find-clear");
    tap(&mut runtime, "collection-sort");
    pick(&mut runtime, "Title");
    settle(&mut runtime);
    edits(&mut runtime);
    let [x, y, ..] = rect(&runtime, "collection-tools");
    runtime.wheel(x + 200.0, y, -100_000.0);
    settle(&mut runtime);
    let sent = edits(&mut runtime);
    assert!(!sent.is_empty() && sent.iter().all(|action| action == &more(true)), "sent {sent:?}");
}

#[test]
fn a_pinned_playlist_stands_at_the_head_of_the_sidebar() {
    let mut runtime = open(SIZE, 1.0);
    let playlist = "spotify:playlist:4";
    let (first, before) = (rect(&runtime, "playlist-0"), rect(&runtime, "playlist-4"));
    right(&mut runtime, "playlist-4");
    assert_eq!(offered(&runtime), ["play", "shuffle", "pin"]);
    pick(&mut runtime, "pin");
    assert!(edits(&mut runtime).contains(&Action::Pin { playlist: playlist.into(), pinned: true }));
    settle(&mut runtime);
    assert!(close(rect(&runtime, "playlist-4")[1], first[1]) && rect(&runtime, "playlist-0")[1] > first[1], "it isn't on top");
    turn(&mut runtime, "playlist-4");
    settle(&mut runtime);
    let (row, plate) = (rect(&runtime, "playlist-4"), rect(&runtime, "library-selection"));
    assert!(close(row[1], plate[1]) && close(row[3], plate[3]), "the plate is at {plate:?} and the row at {row:?}");
    assert_eq!(runtime.state.nav.section(), &Route::Playlist("4".into()));
    // Its page can let it go again.
    log(&mut runtime);
    tap(&mut runtime, "collection-pin");
    assert_eq!(edits(&mut runtime), [Action::Pin { playlist: playlist.into(), pinned: false }]);
    settle(&mut runtime);
    assert!(close(rect(&runtime, "playlist-4")[1], before[1]), "it didn't go back to its place");
    assert!(close(rect(&runtime, "library-selection")[1], before[1]));
}

#[test]
fn a_song_is_carried_to_a_playlist_or_to_another_place_in_its_own() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "playlist-3");
    settle(&mut runtime);
    log(&mut runtime);
    let before = songs(&runtime, OWN);
    // Over one that is somebody else's nothing happens.
    let [x, y, w, h] = rect(&runtime, "playlist-1");
    carry(&mut runtime, "row-301", (x + w / 2.0, y + h / 2.0));
    assert_eq!(edits(&mut runtime), []);
    runtime.update(|_, tx| tx.scroll_center("playlist-9"));
    settle(&mut runtime);
    let [x, y, w, h] = rect(&runtime, "playlist-9");
    carry(&mut runtime, "row-303", (x + w / 2.0, y + h / 2.0));
    assert_eq!(edits(&mut runtime), [Action::Add { playlist: "spotify:playlist:9".into(), song: before[3].clone() }]);
    runtime.frame(0.04);
    let strength = runtime.presented("drop-spotify:playlist:9").unwrap().1;
    assert!(strength > 0.0 && strength < 1.0);
    // Below the fourth row: the gap before the fifth.
    let [x, y, _, h] = rect(&runtime, "row-303");
    carry(&mut runtime, "row-300", (x + 200.0, y + h - 4.0));
    assert_eq!(edits(&mut runtime), [Action::Move { playlist: OWN.into(), id: 300, gap: 4 }]);
    let after = songs(&runtime, OWN);
    assert_eq!((&after[..3], &after[3]), (&before[1..4], &before[0]));
    // Let go where it was, it stays.
    let [x, y, _, h] = rect(&runtime, "row-302");
    carry(&mut runtime, "row-302", (x + 220.0, y + h / 2.0));
    assert_eq!(edits(&mut runtime), []);
    assert!(runtime.find("tracks-gap").is_none(), "the line stayed after the drag");
    // One that can't be played here has its place in the list like any other.
    runtime.update(|app, _| {
        let Some(Loadable::Ready(own)) = app.library.collections.get_mut(OWN) else { panic!("no such list") };
        own.entries.iter_mut().find(|entry| entry.id == 302).unwrap().track.playable = false;
    });
    let [x, y, _, h] = rect(&runtime, "row-305");
    carry(&mut runtime, "row-302", (x + 200.0, y + h - 4.0));
    assert!(matches!(&edits(&mut runtime)[..], [Action::Move { id: 302, .. }]));
    // A list in another order has no places to be moved to.
    tap(&mut runtime, "collection-sort");
    pick(&mut runtime, "Title");
    let [x, y, _, h] = rect(&runtime, "row-305");
    carry(&mut runtime, "row-302", (x + 200.0, y + h));
    assert_eq!(edits(&mut runtime), []);
}

/// To put a song last the hand goes past the last one, and lets it go there. It went back to where it had been.
#[test]
fn a_song_let_go_under_the_last_row_goes_to_the_end() {
    let mut runtime = open(SIZE, 1.0);
    let short = Collection { editable: true, uri: OWN.into(), ..part(3, 3) };
    runtime.state.library.collections.insert(OWN.into(), Loadable::Ready(short));
    turn(&mut runtime, "playlist-3");
    settle(&mut runtime);
    log(&mut runtime);
    let [x, y, _, h] = rect(&runtime, "row-2");
    carry(&mut runtime, "row-0", (x + 200.0, y + h + 20.0));
    assert_eq!(edits(&mut runtime), [Action::Move { playlist: OWN.into(), id: 0, gap: 3 }]);
}

/// The page runs on beneath the bar. A song held just above the bar, where the list can be
/// seen to end, is taken further down it.
#[test]
fn a_song_is_carried_past_the_last_row_in_view() {
    let mut runtime = open(SIZE, 1.0);
    let long = Collection { editable: true, uri: OWN.into(), ..part(80, 80) };
    runtime.state.library.collections.insert(OWN.into(), Loadable::Ready(long));
    turn(&mut runtime, "playlist-3");
    settle(&mut runtime);
    log(&mut runtime);
    let top = |runtime: &Runtime<Tint>| rect(runtime, "collection-line")[1];
    let edge = rect(&runtime, "bar-song")[1] - 24.0;
    let last = (0..80).rev().find(|id| runtime.presented(&format!("row-{id}")).is_some_and(|(at, _)| at[1] < edge)).expect("a row in view");
    let [x, y, _, h] = rect(&runtime, "row-1");
    // By degrees, as a hand goes there, and then still. How far the list goes by meanwhile.
    let mut from = y + h / 2.0;
    let mut hold = |runtime: &mut Runtime<Tint>, to: f32, seconds: f64| {
        for step in 1..=10 {
            runtime.pointer_move(x + 220.0, from + (to - from) * step as f32 / 10.0);
            runtime.frame(FRAME);
        }
        from = to;
        let before = top(runtime);
        run(runtime, seconds);
        before - top(runtime)
    };
    runtime.pointer_down(x + 20.0, y + h / 2.0);
    runtime.frame(FRAME);
    assert_eq!(hold(&mut runtime, SIZE.1 / 2.0, 0.5), 0.0, "the middle of the page is no edge");
    assert!(hold(&mut runtime, edge, 3.0) > 300.0, "the list stayed where it was");
    assert_eq!(hold(&mut runtime, SIZE.1 / 2.0, 0.5), 0.0);
    // Nothing covers the upper end: there a song can be let go among the first rows in view
    // without the list running off, and only at the very edge is it taken further up.
    let page = format!("page:{}:{:?}", Service::Spotify.scheme(), runtime.state.nav.current());
    let head = rect(&runtime, &page)[1];
    assert_eq!(hold(&mut runtime, head + 80.0, 0.5), 0.0, "the list ran off from under the song");
    assert!(hold(&mut runtime, head + 8.0, 0.3) < -20.0, "the list stayed where it was");
    assert!(hold(&mut runtime, edge, 3.0) > 300.0, "the list stayed where it was the second time");
    hold(&mut runtime, edge, 0.0);
    runtime.pointer_up(x + 220.0, edge);
    runtime.frame(FRAME);
    let sent = edits(&mut runtime);
    assert!(matches!(&sent[..], [Action::Move { id: 1, gap, .. }] if *gap > last + 1), "sent {sent:?}, with row {last} the last in view");
}

/// A list says itself when its rows are other ones, so that they needn't all be asked. One
/// that has as many as before is the case it could keep quiet about.
#[test]
fn rows_follow_a_change_that_leaves_as_many_as_there_were() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "playlist-3");
    settle(&mut runtime);
    // The rows from the top down, and the songs they should be, as far as both can be seen.
    let shown = |runtime: &Runtime<Tint>, ids: &[u64]| {
        let mut rows: Vec<(f32, u64)> =
            ids.iter().filter_map(|id| Some((runtime.presented(&format!("row-{id}"))?.0[1], *id))).collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        rows.into_iter().map(|(_, id)| id).take(5).collect::<Vec<_>>()
    };
    let ids = |runtime: &Runtime<Tint>| runtime.state.entries(OWN).unwrap().iter().map(|entry| entry.id).collect::<Vec<_>>();
    let before = ids(&runtime);
    assert_eq!(shown(&runtime, &before), before[..5]);
    let [x, y, _, h] = rect(&runtime, "row-303");
    carry(&mut runtime, "row-300", (x + 200.0, y + h - 4.0));
    settle(&mut runtime);
    let moved = ids(&runtime);
    assert!(moved != before && moved.len() == before.len());
    assert_eq!(shown(&runtime, &moved), moved[..5]);
    // From one order straight to another, which has them all as well.
    let sorted = |runtime: &Runtime<Tint>, by: fn(&Entry, &Entry) -> std::cmp::Ordering| {
        let mut entries = runtime.state.entries(OWN).unwrap().to_vec();
        entries.sort_by(by);
        entries.into_iter().map(|entry| entry.id).take(5).collect::<Vec<_>>()
    };
    let title = sorted(&runtime, |a, b| a.track.name.to_lowercase().cmp(&b.track.name.to_lowercase()));
    let duration = sorted(&runtime, |a, b| a.track.duration_ms.total_cmp(&b.track.duration_ms));
    for (order, rows) in [("Title", title), ("Duration", duration)] {
        tap(&mut runtime, "collection-sort");
        pick(&mut runtime, order);
        settle(&mut runtime);
        assert_eq!(shown(&runtime, &moved), rows, "by {order}");
    }
}

#[test]
fn library_motion_fades_only_the_playlist_that_received_a_drop() {
    for reduced in [false, true] {
        let mut runtime = open(SIZE, 1.0);
        runtime.update(|app, tx| {
            app.settings.reduce_motion = reduced;
            app.settings.shelving = tint_ui::settings::Shelving::Name;
            tx.scroll_center("playlist-9");
        });
        settle(&mut runtime);
        let [left, top, width, height] = rect(&runtime, "playlist-9");
        let at = Some((left + width / 2.0, top + height / 2.0));
        let ring = "drop-spotify:playlist:9";
        let strength = |runtime: &Runtime<Tint>| runtime.presented(ring).map_or(0.0, |(_, opacity)| opacity);
        runtime.drag_text(at);
        runtime.frame(FRAME);
        assert_eq!(strength(&runtime), 1.0);
        runtime.drag_text(None);
        runtime.frame(FRAME);
        assert_eq!(strength(&runtime), 0.0);
        runtime.drag_text(at);
        runtime.frame(FRAME);
        runtime.drop_text("spotify:track:7", at);
        run(&mut runtime, 0.05);
        assert!(strength(&runtime) > 0.0 && strength(&runtime) < 1.0);
        run(&mut runtime, 0.08);
        assert_eq!(strength(&runtime) == 0.0, reduced);
        run(&mut runtime, 0.1);
        assert_eq!(strength(&runtime), 0.0);
        runtime.drag_text(at);
        runtime.frame(FRAME);
        assert_eq!(strength(&runtime), 1.0);
        runtime.drag_text(None);
        runtime.frame(FRAME);
        assert_eq!(strength(&runtime), 0.0);
    }
}

#[test]
fn links_dropped_on_a_playlist_are_added_to_it() {
    let mut runtime = open(SIZE, 1.0);
    log(&mut runtime);
    runtime.update(|_, tx| tx.scroll_center("playlist-9"));
    settle(&mut runtime);
    let [x, y, w, h] = rect(&runtime, "playlist-9");
    let text = "spotify:track:7";
    let at = Some((x + w / 2.0, y + h / 2.0));
    runtime.drag_text(at);
    runtime.frame(FRAME);
    runtime.drop_text(text, at);
    runtime.frame(FRAME);
    assert_eq!(edits(&mut runtime), [Action::AddLinks { playlist: "spotify:playlist:9".into(), text: text.into() }]);
    assert!(songs(&runtime, "spotify:playlist:9").contains(&text.to_owned()));
}

#[test]
fn a_shelf_goes_on_a_screenful_and_stops_at_its_ends() {
    let mut runtime = open(MIN_SIZE, 1.0);
    runtime.update(|_, tx| tx.scroll_center("shelf-0"));
    settle(&mut runtime);
    let first = rect(&runtime, "shelf-0-card-0")[0];
    let enabled = |runtime: &Runtime<Tint>, key: &str| runtime.elements().iter().any(|element| element.key.as_deref() == Some(key) && !element.disabled);
    assert!(!enabled(&runtime, "shelf-0-back") && enabled(&runtime, "shelf-0-on"));
    tap(&mut runtime, "shelf-0-on");
    settle(&mut runtime);
    assert!(rect(&runtime, "shelf-0-card-0")[0] < first - 100.0 && enabled(&runtime, "shelf-0-back"));
    for _ in 0..6 {
        tap(&mut runtime, "shelf-0-on");
        settle(&mut runtime);
    }
    assert!(!enabled(&runtime, "shelf-0-on"), "there is more after the end");
    for _ in 0..6 {
        tap(&mut runtime, "shelf-0-back");
        settle(&mut runtime);
    }
    assert!(close(rect(&runtime, "shelf-0-card-0")[0], first) && !enabled(&runtime, "shelf-0-back"));
}

#[test]
fn names_lead_to_their_pages() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "playlist-1");
    // The album stands in the middle of the row, the artist under the title.
    tap(&mut runtime, "row-102");
    assert!(matches!(runtime.state.nav.current(), Route::Album(_)), "{:?}", runtime.state.nav.current());
    turn(&mut runtime, "back");
    let [x, y, _, h] = rect(&runtime, "row-102");
    let words = x + 40.0 + 40.0 + 12.0 + 8.0;
    runtime.pointer_down(words, y + h * 0.68);
    runtime.pointer_up(words, y + h * 0.68);
    run(&mut runtime, 0.5);
    assert!(matches!(runtime.state.nav.current(), Route::Artist(_)), "{:?}", runtime.state.nav.current());
    assert_eq!(log(&mut runtime).iter().filter(|intent| matches!(intent, Intent::Play(_))).count(), 0);
}

#[test]
fn an_artists_page_opens_with_a_few_songs_and_shows_the_rest_when_asked() {
    let mut runtime = open(SIZE, 1.0);
    runtime.state.nav.select(Route::Artist("0".into()));
    run(&mut runtime, 0.6);
    let ids: Vec<u64> = runtime.state.entries("spotify:artist:0").unwrap().iter().map(|entry| entry.id).collect();
    let shown = |runtime: &Runtime<Tint>| ids.iter().filter(|id| runtime.find(&format!("row-{id}")).is_some()).count();
    assert_eq!((ids.len(), shown(&runtime)), (9, 5));
    let [left, top, width, height] = rect(&runtime, &format!("row-{}", ids[4]));
    let [button, below, wide, _] = rect(&runtime, "popular-more");
    assert!(below >= top + height, "Show more should follow the last song");
    assert!(close(button + wide, left + width), "Show more should line up with the right edge of the list");
    tap(&mut runtime, "popular-more");
    settle(&mut runtime);
    assert_eq!(shown(&runtime), 9);
    assert!(runtime.find("popular-more").is_none() && runtime.find("collection-releases").is_some());
}

/// Spotify's first answer can be the same few songs over again, of which each is shown once.
#[test]
fn show_more_asks_for_more_where_all_that_came_is_shown() {
    let mut runtime = open(SIZE, 1.0);
    let list = "spotify:artist:0";
    let few = Collection { more: true, entries: part(4, 4).entries, ..Collection::new(list, CollectionKind::Artist, "Few") };
    runtime.state.library.collections.insert(list.into(), Loadable::Ready(few));
    runtime.state.nav.select(Route::Artist("0".into()));
    run(&mut runtime, 0.6);
    log(&mut runtime);
    tap(&mut runtime, "popular-more");
    assert_eq!(edits(&mut runtime), [Action::More { list: list.into(), all: false }], "the button did nothing");
}

#[test]
fn what_was_done_is_said_for_a_moment_and_takes_no_press() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "playlist-1");
    runtime.take_announcements();
    right(&mut runtime, "row-100");
    pick(&mut runtime, "queue");
    run(&mut runtime, 0.5);
    assert!(runtime.find("said").is_some());
    assert_eq!(runtime.take_announcements().len(), 1, "a screen reader hears it once");
    let [x, y, w, h] = rect(&runtime, "said");
    let bar = rect(&runtime, "bar-song");
    assert!(y + h <= bar[1], "it lies on the bar: {y} + {h} over {}", bar[1]);
    log(&mut runtime);
    runtime.pointer_down(x + w / 2.0, y + h / 2.0);
    runtime.pointer_up(x + w / 2.0, y + h / 2.0);
    runtime.frame(FRAME);
    assert!(!log(&mut runtime).is_empty() || runtime.state.nav.current() != &Route::Playlist("1".into()), "the press didn't reach the row under it");
    run(&mut runtime, 3.0);
    assert!(runtime.find("said").is_none());
}

#[test]
fn the_account_can_be_left_from_the_sidebar() {
    for (id, sent) in [("reload", Intent::LoadLibrary), ("leave", Intent::DisconnectAccount), ("out", Intent::LogOut)] {
        let mut runtime = open(SIZE, 1.0);
        log(&mut runtime);
        right(&mut runtime, "service-spotify");
        pick(&mut runtime, id);
        assert_eq!(log(&mut runtime), [sent]);
    }
}

#[test]
fn liking_a_song_puts_it_on_top_of_liked_songs() {
    let mut runtime = open(SIZE, 1.0);
    let at = runtime.state.library.home.ready().unwrap().shortcuts.iter().position(|card| card.uri == Library::SONGS).unwrap();
    turn(&mut runtime, &format!("tile-{at}"));
    let before = songs(&runtime, Library::SONGS);
    right(&mut runtime, "bar-song");
    pick(&mut runtime, "like");
    let after = songs(&runtime, Library::SONGS);
    assert_eq!((after[0].as_str(), &after[1..]), (playing(&runtime), &before[..]));
    right(&mut runtime, "bar-song");
    pick(&mut runtime, "unlike");
    assert_eq!(songs(&runtime, Library::SONGS), before);
}

/// Whether anything in the window is called that.
fn says(runtime: &Runtime<Tint>, name: &str) -> bool {
    runtime.accessibility_tree().nodes.iter().any(|(_, node)| node.label() == Some(name))
}

#[test]
fn an_album_is_saved_from_its_page_and_from_its_menu() {
    let mut runtime = open(SIZE, 1.0);
    turn(&mut runtime, "albums-link");
    let album = "spotify:album:2";
    let saved = |runtime: &Runtime<Tint>| runtime.state.library.albums.ready().unwrap().iter().any(|card| card.uri == album);
    right(&mut runtime, "album-2");
    assert_eq!(offered(&runtime), ["play", "shuffle", "save"]);
    log(&mut runtime);
    pick(&mut runtime, "save");
    assert_eq!(edits(&mut runtime), [Action::Save { album: album.into(), saved: false }]);
    assert!(!saved(&runtime));
    // Its page can put it back, on top of the others, and take it out again.
    runtime.update(|app, _| _ = app.nav.open(album));
    settle(&mut runtime);
    log(&mut runtime);
    turn(&mut runtime, "collection-save");
    assert_eq!(edits(&mut runtime), [Action::Save { album: album.into(), saved: true }]);
    assert_eq!(runtime.state.library.albums.ready().unwrap()[0].uri, album);
    turn(&mut runtime, "collection-save");
    assert!(!saved(&runtime));
    // While nobody knows whether it is, nothing says so.
    runtime.update(|app, _| app.library.albums = Loadable::Loading);
    runtime.frame(FRAME);
    assert!(runtime.find("collection-save").is_none());
    // A playlist is no album.
    turn(&mut runtime, "playlist-1");
    assert!(runtime.find("collection-save").is_none());
}

#[test]
fn a_release_saved_on_its_artists_page_is_listed_with_whose_it_is() {
    let mut runtime = open(SIZE, 1.0);
    runtime.update(|app, _| _ = app.nav.open("spotify:artist:0"));
    settle(&mut runtime);
    let page = runtime.state.library.collection("spotify:artist:0").ready().expect("an artist's page");
    let (artist, release) = (page.title.clone(), page.releases.all().next().expect("a release").card.clone());
    runtime.update(|app, tx| app.send(tx, Intent::Library(Action::Save { album: release.uri.clone(), saved: true })));
    let first = &runtime.state.library.albums.ready().unwrap()[0];
    assert_eq!((&first.uri, first.subtitle.as_deref()), (&release.uri, Some(artist.as_str())));
}
