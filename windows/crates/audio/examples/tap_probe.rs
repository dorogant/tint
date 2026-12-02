//! Tries the tap on a real Windows machine: records what a process plays for a
//! few seconds, analyses it as the app would and prints what it heard.
//!
//!     tap_probe <process id> [seconds, 3 if left out] [rate in Hz]
//!
//! With `examples/tone.rs` playing in another process, the level should read
//! about 0.18 (a sine of amplitude 0.25) and the loudest tone 440 Hz. A rate
//! other than 44100 makes the tap take the stream at that rate and convert it
//! itself, which is the path it otherwise only takes when Windows refuses 44.1 kHz.
//!
//! Exit code 0: sound was heard. 1: an error, printed. 2: no audio device, the
//! usual state of a build machine. 3: the capture ran and heard only silence.

use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use tint_audio::{Feed, Pump, Tap, TapError};

fn main() -> ExitCode {
    let mut arguments = std::env::args().skip(1);
    let Some(process_id) = arguments.next().and_then(|text| text.parse::<u32>().ok()) else {
        eprintln!("usage: tap_probe <process id> [seconds] [rate in Hz]");
        return ExitCode::from(1);
    };
    let seconds = arguments.next().and_then(|text| text.parse::<f64>().ok()).unwrap_or(3.0).clamp(0.1, 600.0);
    let rate = arguments.next().and_then(|text| text.parse::<u32>().ok());

    let feed = Arc::new(Feed::new());
    feed.set_enabled(true);
    let started = match rate {
        Some(rate) => Tap::start_at(process_id, feed.clone(), rate),
        None => Tap::start(process_id, feed.clone()),
    };
    let tap = match started {
        Ok(tap) => tap,
        Err(TapError::NoAudioDevice(detail)) => {
            println!("no audio device: {detail}");
            return ExitCode::from(2);
        }
        Err(error) => {
            println!("{error}");
            return ExitCode::from(1);
        }
    };
    println!("capturing process {process_id} and its children at {} Hz for {seconds} s", tap.sample_rate());

    let mut pump = Pump::new();
    let begun = Instant::now();
    let ticks = (seconds * 30.0).round() as u32;
    let (mut loudest, mut read) = (0.0_f32, 0_u64);
    for tick in 0..ticks {
        // Each tick is timed from the start, so a late one doesn't push the rest back.
        if let Some(wait) = (Pump::INTERVAL * tick).checked_sub(begun.elapsed()) {
            std::thread::sleep(wait);
        }
        let frame = pump.tick(&feed);
        loudest = loudest.max(frame.rms);
        read += pump.frames_read() as u64;
        if tick % 3 == 2 {
            println!(
                "{:5.1} s  rms {:.4}  loudest tone {:7.1} Hz at {:.3}  bass {:.2} mid {:.2} high {:.2}",
                begun.elapsed().as_secs_f64(),
                frame.rms,
                frame.partials.frequency[0],
                frame.partials.amplitude[0],
                frame.layers.bass,
                frame.layers.mid,
                frame.layers.high,
            );
        }
    }
    let elapsed = begun.elapsed().as_secs_f64();
    let (captured, sounding, running) = (tap.frames_captured(), tap.sounding_deliveries(), tap.is_running());
    println!("frames analysed: {ticks} in {elapsed:.2} s ({:.1} a second)", ticks as f64 / elapsed);
    println!("captured {captured} stereo frames ({:.0} a second), {sounding} deliveries with sound in them", captured as f64 / elapsed);
    println!("the analysis read {read} of them at 44.1 kHz ({:.0} a second)", read as f64 / elapsed);
    println!("the capture thread was {} at the end", if running { "running" } else { "no longer running" });
    if let Err(error) = tap.stop() {
        println!("{error}");
        return ExitCode::from(1);
    }
    if loudest > 1e-4 {
        println!("heard sound: the level reached {loudest:.4}");
        ExitCode::SUCCESS
    } else {
        println!("heard only silence");
        ExitCode::from(3)
    }
}
