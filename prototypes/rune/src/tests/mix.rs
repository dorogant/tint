//! The Mix page, pressed through over the made-up session.

use super::*;
use tint_ui::mix::{self, Ending, Energy, Length, Mix, Mood, Problem, Recipe, Saved, Source};
use tint_ui::model::Track;

fn mix(size: (f32, f32)) -> Runtime<Tint> {
    let mut runtime = open(size, 1.0);
    tap(&mut runtime, "mix-link");
    wait(&mut runtime);
    runtime
}

/// A page whose mix is playing.
fn mixed(size: (f32, f32)) -> Runtime<Tint> {
    let mut runtime = mix(size);
    press(&mut runtime, "mix-create");
    wait(&mut runtime);
    runtime
}

/// Long enough for whatever a press set moving. A window whose song plays never
/// comes to rest.
fn wait(runtime: &mut Runtime<Tint>) {
    for _ in 0..90 {
        runtime.frame(FRAME);
    }
}

fn press(runtime: &mut Runtime<Tint>, key: &str) {
    runtime.update(|_, tx| tx.scroll_center(key));
    wait(runtime);
    tap(runtime, key);
}

/// What the page asked the mix for since the last look.
fn asked(runtime: &mut Runtime<Tint>) -> Vec<mix::Action> {
    log(runtime).into_iter().filter_map(|intent| if let Intent::Mix(action) = intent { Some(action) } else { None }).collect()
}

fn uris(tracks: &[Track]) -> Vec<&str> {
    tracks.iter().map(|track| track.uri.as_str()).collect()
}

#[test]
fn what_is_chosen_is_kept_and_a_mix_of_it_plays() {
    for size in [MIN_SIZE, SIZE] {
        let mut runtime = mix(size);
        for key in ["mix-source-1", "mix-saved-1", "mix-heard-1", "mix-mood-4", "mix-energy-2", "mix-length-0"] {
            press(&mut runtime, key);
        }
        let wanted = Recipe { source: Source::Week, saved: Saved::Allow, unheard: false, mood: Mood::Happy, energy: Energy::Energetic, length: Length::HalfHour };
        assert_eq!(runtime.state.settings.mix, wanted);
        assert!(asked(&mut runtime).is_empty(), "an answer asks for nothing by itself");
        press(&mut runtime, "mix-create");
        assert_eq!(asked(&mut runtime), [mix::Action::Create]);
        wait(&mut runtime);
        assert!(runtime.find("mix-playing").is_some() && runtime.find("mix-questions").is_none());
        assert_eq!(runtime.state.mix.recipe, wanted);
        assert_eq!(playing(&runtime), runtime.state.mix.current.as_ref().unwrap().uri);
    }
}

/// A mix of liked songs alone is made of them: where it would start is not asked.
#[test]
fn a_mix_of_liked_songs_alone_doesnt_ask_where_to_start() {
    let mut runtime = mix(SIZE);
    press(&mut runtime, "mix-saved-2");
    wait(&mut runtime);
    press(&mut runtime, "mix-source-2");
    assert_eq!(runtime.state.settings.mix.source, Source::Today);
    press(&mut runtime, "mix-saved-0");
    wait(&mut runtime);
    press(&mut runtime, "mix-source-2");
    assert_eq!(runtime.state.settings.mix.source, Source::Liked);
}

#[test]
fn while_songs_are_chosen_the_answers_wait_and_it_can_be_called_off() {
    let mut runtime = mix(SIZE);
    runtime.update(|app, _| app.mix.stage = mix::Stage::Choosing);
    wait(&mut runtime);
    assert!(runtime.find("mix-create").is_none());
    press(&mut runtime, "mix-mood-0");
    assert_eq!(runtime.state.settings.mix.mood, Mood::Any);
    press(&mut runtime, "mix-cancel");
    assert_eq!(asked(&mut runtime), [mix::Action::Stop]);
    wait(&mut runtime);
    assert!(runtime.find("mix-create").is_some());
}

/// Each press sends every answer, so one can't undo another that is on its way.
#[test]
fn a_running_mix_is_steered_by_whole_answers_and_the_questions_keep_theirs() {
    let mut runtime = mixed(MIN_SIZE);
    asked(&mut runtime);
    let mut wanted = Recipe::default();
    for key in ["mix-live-mood-1", "mix-live-energy-0", "mix-no-saved", "mix-unheard"] {
        press(&mut runtime, key);
        match key {
            "mix-live-mood-1" => wanted.mood = Mood::Mellow,
            "mix-live-energy-0" => wanted.energy = Energy::Calm,
            "mix-no-saved" => wanted.saved = Saved::Allow,
            _ => wanted.unheard = false,
        }
        assert_eq!(asked(&mut runtime), [mix::Action::Steer(wanted)], "{key}");
        wait(&mut runtime);
    }
    assert_eq!(runtime.state.settings.mix, Recipe::default());
}

#[test]
fn a_song_is_taken_out_and_the_ones_spotify_holds_are_not() {
    let mut runtime = mixed(SIZE);
    let (held, next) = (runtime.state.mix.queued[0].uri.clone(), runtime.state.mix.upcoming[1].uri.clone());
    assert!(runtime.find(&format!("mix-song-{held}")).is_some());
    assert!(runtime.find(&format!("mix-out-{held}")).is_none());
    asked(&mut runtime);
    press(&mut runtime, &format!("mix-out-{next}"));
    assert_eq!(asked(&mut runtime), [mix::Action::Remove(next.clone())]);
    wait(&mut runtime);
    assert!(!uris(&runtime.state.mix.upcoming).contains(&next.as_str()));
    assert!(runtime.find(&format!("mix-song-{next}")).is_none());
    assert!(runtime.find(&format!("mix-block-{next}")).is_none());
}

/// A right click on a song offers what its cross does, where it has one.
#[test]
fn a_songs_menu_takes_it_out_of_the_mix() {
    let mut runtime = mixed(SIZE);
    let (held, chosen) = (runtime.state.mix.queued[0].uri.clone(), runtime.state.mix.upcoming[0].uri.clone());
    let row = |runtime: &mut Runtime<Tint>, uri: &str| {
        let key = format!("mix-song-{uri}");
        runtime.update(|_, tx| tx.scroll_center(key.as_str()));
        wait(runtime);
        right(runtime, &key);
        offered(runtime)
    };
    assert!(!row(&mut runtime, &held).contains(&"unmix".to_owned()), "Spotify already holds it");
    runtime.resolve_popup(None).expect("a menu is open");
    assert_eq!(row(&mut runtime, &chosen).last().map(String::as_str), Some("unmix"));
    asked(&mut runtime);
    pick(&mut runtime, "unmix");
    assert_eq!(asked(&mut runtime), [mix::Action::Remove(chosen)]);
    // Elsewhere it is a song like any other.
    let song = runtime.state.mix.upcoming[0].clone();
    turn(&mut runtime, "home-link");
    runtime.state.player.track = Some(song);
    runtime.frame(FRAME);
    right(&mut runtime, "bar-song");
    assert!(!offered(&runtime).contains(&"unmix".to_owned()));
}

#[test]
fn the_mix_moves_on_with_the_player_and_another_song_ends_it() {
    let mut runtime = mixed(SIZE);
    let first = runtime.state.mix.current.clone().unwrap();
    let second = runtime.state.mix.queued[0].uri.clone();
    tap(&mut runtime, "next");
    wait(&mut runtime);
    assert_eq!(playing(&runtime), second);
    let mix = &runtime.state.mix;
    assert_eq!((mix.current.as_ref().unwrap().uri.as_str(), mix.queued.len()), (second.as_str(), 2));
    assert_eq!(mix.played_ms, first.duration_ms);
    assert!(runtime.find("mix-block-played").is_some());

    tap(&mut runtime, "home-link");
    wait(&mut runtime);
    tap(&mut runtime, "tile-0");
    wait(&mut runtime);
    let other = (0..).map(|row| format!("row-{row}")).find(|key| {
        let id = key.trim_start_matches("row-");
        runtime.state.entries("spotify:playlist:0").unwrap().iter().any(|entry| {
            entry.id.to_string() == id && !uris(&runtime.state.mix.queued).contains(&entry.track.uri.as_str()) && playing(&runtime) != entry.track.uri
        })
    });
    tap(&mut runtime, &format!("{}-number", other.unwrap()));
    tap(&mut runtime, "mix-link");
    wait(&mut runtime);
    assert_eq!((runtime.state.mix.stage, runtime.state.mix.ending), (mix::Stage::Idle, Some(Ending::Replaced)));
    assert!(runtime.find("mix-ending").is_some() && runtime.find("mix-create").is_some());
}

#[test]
fn a_mix_that_is_stopped_lets_the_song_go_on() {
    let mut runtime = mixed(MIN_SIZE);
    let on = playing(&runtime).to_owned();
    press(&mut runtime, "mix-stop");
    wait(&mut runtime);
    assert_eq!(runtime.state.mix, Mix::default());
    assert!(runtime.find("mix-questions").is_some());
    assert_eq!((playing(&runtime), runtime.state.player.transport.playback), (on.as_str(), Playback::Playing));
}

#[test]
fn a_mix_that_ran_short_can_look_again() {
    let mut runtime = mixed(MIN_SIZE);
    runtime.update(|app, _| app.mix.problem = Some(Problem::Busy));
    wait(&mut runtime);
    asked(&mut runtime);
    press(&mut runtime, "mix-retry");
    assert_eq!(asked(&mut runtime), [mix::Action::Retry]);
    wait(&mut runtime);
    assert!(runtime.find("mix-problem").is_none());
}

/// The strip fills with the song and its clock counts, and neither builds a view:
/// a mix is left on this page for an hour.
#[test]
fn the_strip_and_its_clock_move_without_building_a_view() {
    let mut runtime = counting(SIZE);
    tap(&mut runtime, "mix-link");
    wait(&mut runtime);
    press(&mut runtime, "mix-create");
    wait(&mut runtime);
    let filled = |runtime: &Runtime<Tint>| rect(runtime, "mix-filled")[2];
    let (before, wide) = (builds(), filled(&runtime));
    for _ in 0..600 {
        runtime.frame(FRAME);
    }
    assert_eq!(builds(), before);
    assert!(filled(&runtime) > wide, "the song's block fills");
}
