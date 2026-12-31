//! The small controls: the kit on its own, and the player's (transport, the
//! playhead, volume) over the made-up session.

use super::{FRAME, built, centre, close, open, press, rect, run, settle, tap, turn};
use rune::{Cx, El, Env, Key, Runtime, WheelEvent, col};
use tint_ui::app::{Intent, SIZE, Tint};
use tint_ui::controls::{Kit, Slide, chip, slider, toggle};

/// A window of the kit's controls alone, over a state of its own: the kit asks
/// nothing of `Tint`.
#[derive(Default)]
struct Bench {
    on: bool,
    chosen: bool,
    level: f32,
    slide: Slide,
    heard: Vec<(f32, bool)>,
}

fn bench(state: &Bench, _: &mut Cx<Bench>) -> El {
    built();
    let kit = Kit::PLAIN;
    col()
        .px(20.0)
        .py(20.0)
        .gap(20.0)
        .child(toggle(kit, "control-toggle", "Crossfade", state.on, |state: &mut Bench, on, _| state.on = on))
        .child(chip(kit, "control-chip", "Bouncy", state.chosen, |state: &mut Bench, _| state.chosen = !state.chosen))
        .child(slider(kit, "control-slider", "Flow", &state.slide, state.level, 200.0, |state: &mut Bench, level, held, _| {
            state.level = level;
            state.heard.push((level, held));
        }))
}

fn bench_runtime() -> Runtime<Bench> {
    let state = Bench { level: 0.25, ..Bench::default() };
    let mut runtime = Runtime::new(state, bench, (320.0, 240.0), Env { system_dark: true, scale: 2.0 });
    runtime.check_live_only(false);
    runtime.frame(0.0);
    runtime.frame(FRAME);
    runtime
}

#[test]
fn a_toggle_flips_and_its_ball_crosses() {
    let mut runtime = bench_runtime();
    let (middle, off) = (centre(&runtime, "control-toggle"), centre(&runtime, "control-toggle-ball"));
    assert!(off < middle);
    tap(&mut runtime, "control-toggle");
    assert!(runtime.state.on);
    // The ball is on its way a frame later, and ends as far past the middle as it began short of it.
    let now = centre(&runtime, "control-toggle-ball");
    settle(&mut runtime);
    let on = centre(&runtime, "control-toggle-ball");
    assert!(off < now && now < on && on > middle, "off {off}, now {now}, on {on}");
    assert!(close(on - middle, middle - off));
    tap(&mut runtime, "control-toggle");
    assert!(!runtime.state.on);
}

#[test]
fn a_chip_is_pressed() {
    let mut runtime = bench_runtime();
    tap(&mut runtime, "control-chip");
    assert!(runtime.state.chosen);
    tap(&mut runtime, "control-chip");
    assert!(!runtime.state.chosen);
}

#[test]
fn a_slider_follows_the_hand() {
    let mut runtime = bench_runtime();
    let [x, y, w, h] = rect(&runtime, "control-slider");
    let ball = rect(&runtime, "control-slider-ball")[2];
    // It starts a quarter of the way along.
    let at = |level: f32| x + ball / 2.0 + level * (w - ball);
    assert!(close(centre(&runtime, "control-slider-ball"), at(0.25)));
    runtime.pointer_down(at(0.5), y + h / 2.0);
    runtime.frame(FRAME);
    for step in 1..=10 {
        runtime.pointer_move(at(0.5 + 0.03 * step as f32), y + h / 2.0);
        runtime.frame(FRAME);
    }
    assert!(close(centre(&runtime, "control-slider-ball"), at(0.8)));
    runtime.pointer_up(at(0.8), y + h / 2.0);
    runtime.frame(FRAME);
    // Every value on the way was heard, and the last one as let go.
    let (last, on_the_way) = runtime.state.heard.split_last().expect("the drag was heard");
    assert!(on_the_way.len() >= 11 && on_the_way.iter().all(|(_, held)| *held));
    let (level, held) = *last;
    assert!(!held && (level - 0.8).abs() < 0.01 && (runtime.state.level - 0.8).abs() < 0.01);
    // Past the end it stops at the end.
    runtime.pointer_down(x + w - 1.0, y + h / 2.0);
    runtime.pointer_move(x + w + 80.0, y + h / 2.0);
    runtime.pointer_up(x + w + 80.0, y + h / 2.0);
    settle(&mut runtime);
    assert_eq!(runtime.state.level, 1.0);
    assert!(close(centre(&runtime, "control-slider-ball"), at(1.0)));
}

#[test]
fn the_wheel_over_the_volume_turns_it_up_and_down() {
    let mut runtime = open(SIZE, 2.0);
    settle(&mut runtime);
    let [x, y, w, h] = rect(&runtime, "volume");
    let turn = |runtime: &mut Runtime<Tint>, wheel: WheelEvent| {
        let before = runtime.state.player.volume;
        runtime.wheel_event(wheel.at(x + w / 2.0, y + h / 2.0));
        runtime.frame(FRAME);
        ((runtime.state.player.volume - before) * 100.0).round() as i32
    };
    // A notch is as much as an arrow key, and away from the hand is louder.
    let notch = |by: f32| WheelEvent::new(0.0, by * 100.0).ticks(Some(by));
    assert_eq!((turn(&mut runtime, notch(1.0)), turn(&mut runtime, notch(-2.0))), (5, -10));
    // Where what is scrolled goes along with the fingers, up is a scroll down.
    runtime.state.scrolls_along = true;
    assert_eq!((turn(&mut runtime, notch(-1.0)), turn(&mut runtime, notch(1.0))), (5, -5));
    // A trackpad goes by points, and what a flick goes on by afterwards doesn't count.
    assert_eq!(turn(&mut runtime, WheelEvent::new(0.0, -40.0)), 10);
    assert_eq!(turn(&mut runtime, WheelEvent::new(0.0, -400.0).momentum(true)), 0);
    // It ends at the ends, over the speaker too, which shows that there is no sound.
    let [sx, sy, sw, sh] = rect(&runtime, "mute");
    runtime.wheel_event(notch(30.0).at(sx + sw / 2.0, sy + sh / 2.0));
    settle(&mut runtime);
    assert_eq!(runtime.state.player.volume, 0.0);
    assert!(runtime.accessibility_tree().nodes.iter().any(|(_, node)| node.label() == Some("Unmute")));
}

/// Only a press on the speaker noted how loud it was. Turned down to nothing any other way, the music came back at the
/// 60 % that Tint begins with, however quiet it had been. A wheel, a trackpad and the arrows go a step at a time, and
/// once the level before each of them was noted, it came back as next to nothing.
#[test]
fn the_speaker_brings_the_music_back_as_loud_as_it_was_however_it_was_turned_off() {
    const BEFORE: f32 = 0.3;
    for way in ["the wheel", "a trackpad", "a drag", "the arrows", "the menu's keys", "the speaker"] {
        let mut runtime = open(SIZE, 2.0);
        runtime.set_key_platform(rune::KeyPlatform::Mac);
        runtime.update(|app, tx| app.send(tx, Intent::Volume(BEFORE)));
        settle(&mut runtime);
        let [x, y, w, h] = rect(&runtime, "volume");
        let mut turn = |wheel: WheelEvent, times: usize| {
            for _ in 0..times {
                runtime.wheel_event(wheel.at(x + w / 2.0, y + h / 2.0));
                run(&mut runtime, 0.05);
            }
        };
        match way {
            "the wheel" => turn(WheelEvent::new(0.0, -100.0).ticks(Some(-1.0)), 6),
            "a trackpad" => turn(WheelEvent::new(0.0, -4.0), 30),
            "a drag" => {
                runtime.pointer_down(x + w * BEFORE, y + h / 2.0);
                for step in 0..32 {
                    runtime.pointer_move(x + w * (BEFORE - 0.01 * step as f32), y + h / 2.0);
                    runtime.frame(FRAME);
                }
                runtime.pointer_up(x - 10.0, y + h / 2.0);
            }
            "the arrows" => {
                runtime.update(|_, tx| tx.focus("volume", true));
                (0..6).for_each(|_| press(&mut runtime, Key::Left, rune::Mods::NONE));
            }
            "the menu's keys" => (0..3).for_each(|_| press(&mut runtime, Key::Down, rune::Mods::CMD)),
            _ => tap(&mut runtime, "mute"),
        }
        settle(&mut runtime);
        assert_eq!(runtime.state.player.volume, 0.0, "{way}");
        tap(&mut runtime, "mute");
        let level = runtime.state.player.volume;
        assert!((level - BEFORE).abs() < 0.005, "turned off with {way} at {BEFORE} it comes back at {level}");
    }
}

/// Turned down and left there for a while, that is how loud it was. And the speaker, pressed right after a turn, keeps what
/// it turned off.
#[test]
fn what_the_music_was_turned_down_to_is_as_loud_as_it_was() {
    let level = |runtime: &Runtime<Tint>| (runtime.state.player.volume * 100.0).round() as i32;
    let mut runtime = open(SIZE, 2.0);
    settle(&mut runtime);
    let [x, y, w, h] = rect(&runtime, "volume");
    let notches = |by: f32| WheelEvent::new(0.0, by * 100.0).ticks(Some(by)).at(x + w / 2.0, y + h / 2.0);
    runtime.update(|app, tx| app.send(tx, Intent::Volume(0.5)));
    settle(&mut runtime);
    runtime.wheel_event(notches(-4.0));
    run(&mut runtime, 0.2);
    tap(&mut runtime, "mute");
    tap(&mut runtime, "mute");
    assert_eq!(level(&runtime), 30, "the speaker brings back something else than it turned off");
    run(&mut runtime, 2.0);
    runtime.wheel_event(notches(-4.0));
    run(&mut runtime, 3.0);
    runtime.wheel_event(notches(-4.0));
    run(&mut runtime, 0.2);
    assert_eq!(level(&runtime), 0);
    tap(&mut runtime, "mute");
    assert_eq!(level(&runtime), 10, "it was listened to at 10 % for three seconds");
}

/// Over the bar and over the controls of Now Playing, for they are the last thing in the window, and
/// on the cover there, for under it is the playhead.
#[test]
fn a_hint_opens_away_from_the_rest_of_the_player() {
    let mut runtime = open(SIZE, 2.0);
    let said = |runtime: &mut Runtime<Tint>, key: &str| {
        let button = rect(runtime, key);
        runtime.pointer_move(button[0] + button[2] / 2.0, button[1] + button[3] / 2.0);
        for _ in 0..60 {
            runtime.frame(FRAME);
        }
        let (_, hint) = runtime.core_mut().help_tooltip().unwrap_or_else(|| panic!("{key} doesn't say what it is for"));
        (button, hint)
    };
    let over = |runtime: &mut Runtime<Tint>, key: &str| {
        let (button, hint) = said(runtime, key);
        assert!(hint[1] >= 0.0 && hint[1] + hint[3] <= button[1], "{key} is at {button:?}, and its hint at {hint:?}");
        assert!(hint[0] >= 0.0 && hint[0] + hint[2] <= SIZE.0, "{key}'s hint is at {hint:?}");
    };
    for key in ["play", "next", "like", "bar-lyrics", "open-player", "mute", "volume", "bar-open"] {
        over(&mut runtime, key);
    }
    turn(&mut runtime, "open-player");
    for key in ["shuffle", "play", "next", "like", "tool-queue", "tool-devices", "mute", "volume"] {
        over(&mut runtime, key);
    }
    for beside in [true, false] {
        runtime.update(move |app, _| app.settings.split_lyrics = beside);
        settle(&mut runtime);
        let (cover, hint) = said(&mut runtime, "cover");
        assert!(hint[1] >= cover[1] && hint[1] + hint[3] <= cover[1] + cover[3], "the cover is at {cover:?}, and its hint at {hint:?}");
    }
}
