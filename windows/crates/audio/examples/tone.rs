//! Something for `tap_probe` to hear on a Windows machine: a 440 Hz sine of
//! amplitude 0.25 on the default output.
//!
//!     tone [seconds, 5 if left out]
//!
//! Prints its process id first. Exit code 0: played. 1: an error, printed.
//! 2: no audio device. On any system but Windows it plays nothing and says so.

use std::process::ExitCode;

fn main() -> ExitCode {
    let seconds = std::env::args().nth(1).and_then(|text| text.parse::<f64>().ok()).unwrap_or(5.0).clamp(0.1, 600.0);
    println!("process {}", std::process::id());
    play(seconds)
}

#[cfg(not(windows))]
fn play(_seconds: f64) -> ExitCode {
    println!("the tone is only played on Windows");
    ExitCode::from(1)
}

#[cfg(windows)]
fn play(seconds: f64) -> ExitCode {
    use wasapi::{DeviceEnumerator, Direction, SampleType, StreamMode, WasapiError, WaveFormat};

    const RATE: usize = 44_100;
    const FREQUENCY: f64 = 440.0;
    const AMPLITUDE: f64 = 0.25;

    enum Trouble {
        NoDevice(WasapiError),
        Other(WasapiError),
    }

    fn sound(seconds: f64) -> Result<(), Trouble> {
        // Whatever stops the default output from being opened, the machine has
        // no sound device this can play on.
        let device = DeviceEnumerator::new().and_then(|devices| devices.get_default_device(Direction::Render)).map_err(Trouble::NoDevice)?;
        let mut client = device.get_iaudioclient().map_err(Trouble::NoDevice)?;
        let format = WaveFormat::new(32, 32, SampleType::Float, RATE, 2, None);
        let (period, _) = client.get_device_period().map_err(Trouble::NoDevice)?;
        let mode = StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: period };
        client.initialize_client(&format, Direction::Render, mode, None).map_err(Trouble::NoDevice)?;
        let event = client.set_get_eventhandle().map_err(Trouble::Other)?;
        let render = client.get_audiorenderclient().map_err(Trouble::Other)?;

        let total = (seconds * RATE as f64) as usize;
        let mut bytes = Vec::new();
        let mut write = |from: usize, frames: usize| -> Result<(), WasapiError> {
            bytes.clear();
            for n in from..from + frames {
                let turn = (FREQUENCY * n as f64 / RATE as f64).fract();
                let sample = if n < total { (AMPLITUDE * (std::f64::consts::TAU * turn).sin()) as f32 } else { 0.0 };
                bytes.extend_from_slice(&sample.to_le_bytes());
                bytes.extend_from_slice(&sample.to_le_bytes());
            }
            render.write_to_device(&bytes, None)
        };
        // The buffer is filled before the stream starts, as Microsoft's notes on
        // rendering ask, so it starts with the tone and not with a gap.
        let buffer = client.get_available_space_in_frames().map_err(Trouble::Other)? as usize;
        write(0, buffer).map_err(Trouble::Other)?;
        let mut written = buffer;
        client.start_stream().map_err(Trouble::Other)?;
        // A buffer past the end, of silence, so the last of the tone is played out.
        while written < total + buffer {
            event.wait_for_event(2000).map_err(Trouble::Other)?;
            let room = client.get_available_space_in_frames().map_err(Trouble::Other)? as usize;
            write(written, room).map_err(Trouble::Other)?;
            written += room;
        }
        client.stop_stream().map_err(Trouble::Other)
    }

    let com = wasapi::initialize_mta();
    if com.is_err() {
        println!("COM could not be started: {}", com.message());
        return ExitCode::from(1);
    }
    println!("playing {FREQUENCY} Hz for {seconds} s");
    match sound(seconds) {
        Ok(()) => {
            println!("played");
            ExitCode::SUCCESS
        }
        Err(Trouble::NoDevice(error)) => {
            println!("no audio device: {error}");
            ExitCode::from(2)
        }
        Err(Trouble::Other(error)) => {
            println!("the tone failed: {error}");
            ExitCode::from(1)
        }
    }
}
