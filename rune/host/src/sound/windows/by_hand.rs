//! The equalizer on a real PC, where nothing else sounds meanwhile:
//! `cargo test --release -p tint-rune by_hand -- --ignored --nocapture --test-threads=1`.
//! The player is this program once more, with a tone of -50 dB that is hardly to be heard. What
//! leaves the output is recorded and measured. Nothing here is set that isn't put back.

use super::super::*;
use super::{Windows, com, equalizer, rate};
use std::f64::consts::{SQRT_2, TAU};
use std::process::{Child, Command, Stdio};
use wasapi::{AudioClient, DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};

const PITCH: f64 = 1000.0;
const LOUD: f64 = 0.003;

fn client(direction: Direction, rate: u32) -> AudioClient {
    let mut client = DeviceEnumerator::new().unwrap().get_default_device(Direction::Render).unwrap().get_iaudioclient().unwrap();
    let format = WaveFormat::new(32, 32, SampleType::Float, rate as usize, 2, None);
    client.initialize_client(&format, direction, StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: 200_000 }, None).unwrap();
    client
}

/// The player, for `Player`: until it is ended.
#[test]
#[ignore = "the player of the other tests here"]
fn by_hand_player() {
    if std::env::var_os("TINT_TONE").is_none() {
        return;
    }
    com();
    let rate = rate();
    let client = client(Direction::Render, rate);
    let (event, output) = (client.set_get_eventhandle().unwrap(), client.get_audiorenderclient().unwrap());
    client.start_stream().unwrap();
    let mut at = 0u32;
    loop {
        let mut bytes = Vec::new();
        for _ in 0..client.get_available_space_in_frames().unwrap() {
            let sample = (LOUD * (f64::from(at % rate) / f64::from(rate) * PITCH * TAU).sin()) as f32;
            bytes.extend([sample.to_le_bytes(), sample.to_le_bytes()].concat());
            at += 1;
        }
        output.write_to_device(&bytes, None).unwrap();
        let _ = event.wait_for_event(200);
    }
}

struct Player(Child);

impl Player {
    fn start() -> Player {
        let mut again = Command::new(std::env::current_exe().unwrap());
        again.args(["by_hand_player", "--ignored", "--test-threads=1"]).env("TINT_TONE", "1").stdout(Stdio::null()).stderr(Stdio::null());
        let player = Player(again.spawn().unwrap());
        let began = Instant::now();
        while !equalizer::plays(player.0.id()) {
            assert!(began.elapsed() < Duration::from_secs(10), "the player never opened the output");
            std::thread::sleep(Duration::from_millis(20));
        }
        player
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// What leaves the output, all of it.
struct Room {
    sound: Arc<Mutex<Vec<f32>>>,
    ends: Arc<AtomicBool>,
    rate: u32,
}

impl Room {
    fn new() -> Room {
        let room = Room { sound: Arc::default(), ends: Arc::default(), rate: rate() };
        let (sound, ends, rate) = (room.sound.clone(), room.ends.clone(), room.rate);
        std::thread::spawn(move || {
            com();
            let client = client(Direction::Capture, rate);
            let (event, input) = (client.set_get_eventhandle().unwrap(), client.get_audiocaptureclient().unwrap());
            client.start_stream().unwrap();
            let mut bytes = vec![0; rate as usize * 8];
            while !ends.load(Ordering::Relaxed) {
                while input.get_next_packet_size().unwrap().is_some_and(|frames| frames > 0) {
                    let (frames, _) = input.read_from_device(&mut bytes).unwrap();
                    let left = bytes[..frames as usize * 8].as_chunks::<8>().0.iter().map(|frame| f32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]));
                    sound.lock().unwrap().extend(left);
                }
                let _ = event.wait_for_event(100);
            }
        });
        room
    }

    /// The tone in the last `seconds`, in decibels over what the player plays, and everything else beside it.
    fn tone(&self, seconds: f64) -> (f64, f64) {
        let sound = self.sound.lock().unwrap();
        let frames = (seconds * f64::from(self.rate)) as usize;
        let part = &sound[sound.len() - frames..];
        let wave = |n: usize| ((n as u32 % self.rate) as f64 / f64::from(self.rate) * PITCH * TAU).sin_cos();
        let sum = |which: fn((f64, f64)) -> f64| part.iter().enumerate().map(|(n, sample)| f64::from(*sample) * which(wave(n))).sum::<f64>() * 2.0 / frames as f64;
        let (a, b) = (sum(|wave| wave.0), sum(|wave| wave.1));
        let rest: f64 = part.iter().enumerate().map(|(n, sample)| (f64::from(*sample) - a * wave(n).0 - b * wave(n).1).powi(2)).sum();
        let (level, noise) = (a.hypot(b), (rest / frames as f64).sqrt() * SQRT_2);
        (20.0 * (level / LOUD).max(1e-9).log10(), 20.0 * (noise / level.max(1e-12)).max(1e-9).log10())
    }

    /// Since `from`: the loudest there was against the player's own, and the longest silence in milliseconds.
    fn since(&self, from: usize) -> (f64, f64) {
        let sound = self.sound.lock().unwrap();
        let (mut loudest, mut quiet, mut longest) = (0f64, 0usize, 0usize);
        for sample in &sound[from..] {
            loudest = loudest.max(f64::from(sample.abs()) / LOUD);
            quiet = if f64::from(sample.abs()) < LOUD * 0.05 { quiet + 1 } else { 0 };
            longest = longest.max(quiet);
        }
        (loudest, longest as f64 * 1000.0 / f64::from(self.rate))
    }

    fn mark(&self) -> usize {
        self.sound.lock().unwrap().len()
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        self.ends.store(true, Ordering::Relaxed);
    }
}

fn wait(seconds: f64) {
    std::thread::sleep(Duration::from_secs_f64(seconds));
}

fn sound() -> Sound {
    Sound::new(Box::new(Windows::default()), Ears { hear: Box::new(|_| {}), relief: SharedRelief::default(), remember: Box::new(|_| {}), known: true, wake: Arc::new(|| {}) })
}

fn wants(process: u32, level: f32) -> Wants {
    let mut equalizer = Voice { on: true, ..Voice::default() };
    equalizer.tone.trim(level);
    Wants { source: Some(Source::Process(process)), playing: true, sounding: true, song: 1, equalizer, ..Wants::default() }
}

#[test]
#[ignore = "plays on this computer: by hand"]
fn by_hand_the_equalizer_has_the_player_and_gives_it_back() {
    com();
    let (player, room) = (Player::start(), Room::new());
    wait(1.0);
    println!("the player by itself      {:.2?}", room.tone(0.5));
    let (mut sound, mark) = (sound(), room.mark());
    sound.want(wants(player.0.id(), -3.0));
    wait(1.5);
    println!("taken over, 3 dB less     {:.2?}  {:?}  loudest and longest silence on the way {:.3?}", room.tone(0.5), sound.standing(), room.since(mark));
    assert_eq!(sound.standing(), Shaping::On);
    let (level, rest) = room.tone(0.5);
    assert!((level + 3.0).abs() < 0.1 && rest < -60.0);
    let mark = room.mark();
    for turn in 0..10 {
        wait(1.0);
        let (level, rest) = room.tone(1.0);
        assert!((level + 3.0).abs() < 0.1 && rest < -60.0, "second {turn}: {level} {rest}");
    }
    println!("ten seconds of it         loudest and longest silence {:.3?}", room.since(mark));
    // Somebody turns the player up behind Tint's back.
    let mark = room.mark();
    equalizer::by_hand::up(player.0.id());
    wait(1.0);
    println!("turned up by another      {:.2?}  {:.3?}", room.tone(0.3), room.since(mark));
    assert!((room.tone(0.3).0 + 3.0).abs() < 0.1 && room.since(mark).0 < 2.0);
    let mark = room.mark();
    sound.want(Wants { equalizer: Voice::default(), ..wants(player.0.id(), 0.0) });
    wait(1.5);
    println!("switched off              {:.2?}  {:.3?}", room.tone(0.5), room.since(mark));
    assert!(room.tone(0.5).0.abs() < 0.1);
    assert_eq!(equalizer::by_hand::levels(player.0.id()), [1.0, 1.0]);
    sound.want(wants(player.0.id(), -3.0));
    wait(1.0);
    drop(sound);
    wait(0.5);
    assert_eq!(equalizer::by_hand::levels(player.0.id()), [1.0, 1.0], "Tint quits");
}

/// Windows keeps the level by the program's file. The next player has it a moment after it began.
#[test]
#[ignore = "plays on this computer: by hand"]
fn by_hand_a_player_left_turned_down_is_put_right_at_the_next_start() {
    com();
    let player = Player::start();
    equalizer::by_hand::leave(player.0.id());
    wait(2.0);
    drop(player);
    wait(1.0);
    let (player, room) = (Player::start(), Room::new());
    wait(1.5);
    println!("left turned down, the next one has {:?} and is heard at {:.1?}", equalizer::by_hand::levels(player.0.id()), room.tone(0.5));
    let mut sound = sound();
    sound.want(Wants { equalizer: Voice::default(), ..wants(player.0.id(), 0.0) });
    wait(3.0);
    println!("after three seconds of playing     {:?}, {:.1?}", equalizer::by_hand::levels(player.0.id()), room.tone(0.5));
    assert_eq!(equalizer::by_hand::levels(player.0.id()), [1.0, 1.0]);
    assert!(room.tone(0.5).0.abs() < 0.1);
    drop((sound, player));
    wait(1.5);
    let player = Player::start();
    wait(1.5);
    assert_eq!(equalizer::by_hand::levels(player.0.id()), [1.0, 1.0], "and so it stays");
}
