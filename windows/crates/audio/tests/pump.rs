//! The analysis thread's tick, and the tap on a system that has none.

mod signals;

use std::sync::Arc;

use tint_audio::{Feed, Pump, Tap, TapError};
use tint_signal::SpectrumFrame;

fn tone(frames: usize) -> Vec<f32> {
    (0..frames).map(|n| (0.5 * signals::sine(440.0 * n as f64 / signals::RATE)) as f32).collect()
}

#[test]
fn a_tick_analyses_what_the_feed_gathered() {
    let feed = Feed::new();
    feed.set_enabled(true);
    let mut pump = Pump::new();
    pump.tick(&feed);
    let sound = tone(signals::BLOCK * 10);
    let mut frame = SpectrumFrame::QUIET;
    for block in sound.chunks(signals::BLOCK) {
        feed.capture(block, block);
        frame = pump.tick(&feed);
        assert_eq!(pump.frames_read(), signals::BLOCK);
    }
    assert!(frame.rms > 0.3, "the tone must be heard ({})", frame.rms);
    assert!((frame.partials.frequency[0] - 440.0).abs() < 2.5);
}

#[test]
fn a_new_generation_starts_the_analysis_afresh() {
    let feed = Feed::new();
    feed.set_enabled(true);
    let mut pump = Pump::new();
    let sound = tone(signals::BLOCK);
    for _ in 0..10 {
        feed.capture(&sound, &sound);
        pump.tick(&feed);
    }
    // Another song: what was captured for the old one is thrown away with
    // everything the analyzer had learned, in the same tick.
    feed.capture(&sound, &sound);
    feed.reset();
    let frame = pump.tick(&feed);
    assert_eq!(pump.frames_read(), 0);
    assert_eq!((frame.rms, frame.bands, frame.levels), (0.0, [0.0; 48], [0.0; 48]));
    assert_eq!((frame.layers.tempo, frame.layers.beats), (0.0, 0.0));
    // The layers' envelopes are not zero on this frame, here as on the Mac: a
    // reset keeps the last frame's unsmoothed levels, and with no samples to
    // replace them the new song's first frame is made of what is left of them.
    // `tests/fixtures/irregular.json` holds that frame to the Swift one.
    assert!(frame.layers.mid > 0.0);
}

#[test]
fn a_late_tick_gets_the_newest_window_and_no_more() {
    let feed = Feed::new();
    feed.set_enabled(true);
    let mut pump = Pump::new();
    pump.tick(&feed);
    let sound = tone(signals::BLOCK);
    for _ in 0..3 {
        feed.capture(&sound, &sound);
    }
    pump.tick(&feed);
    assert_eq!(pump.frames_read(), tint_audio::analyzer::SIZE);
    pump.tick(&feed);
    assert_eq!(pump.frames_read(), 0);
}

#[cfg(not(windows))]
#[test]
fn there_is_no_tap_but_on_windows() {
    let feed = Arc::new(Feed::new());
    assert_eq!(Tap::start(std::process::id(), feed.clone()).err(), Some(TapError::Unsupported));
    assert_eq!(Tap::start_at(std::process::id(), feed, 48_000).err(), Some(TapError::Unsupported));
}

/// On Windows the tap either starts or says why not; on a machine without a
/// sound device that is `NoAudioDevice`, and neither is a failure of this test.
#[cfg(windows)]
#[test]
fn the_tap_starts_or_says_why_not() {
    let feed = Arc::new(Feed::new());
    feed.set_enabled(true);
    match Tap::start(std::process::id(), feed) {
        Ok(tap) => {
            println!("the tap runs at {} Hz", tap.sample_rate());
            assert!(tap.is_running());
            std::thread::sleep(std::time::Duration::from_millis(200));
            println!("{} frames in 200 ms", tap.frames_captured());
            assert_eq!(tap.stop(), Ok(()));
        }
        Err(error) => {
            println!("no tap on this machine: {error}");
            assert_ne!(error, TapError::Unsupported);
        }
    }
}
