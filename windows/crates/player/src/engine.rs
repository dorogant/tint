//! Where the `Player`'s commands go. On the Mac this is `FloeCore`, which routes
//! each call to Soloist; here it is a trait, so the tests can stand in for Soloist
//! and the app can put its own routing in front of it.

use std::sync::Arc;

use tint_soloist::{PlayRequest, RepeatMode, SoloistBackend, protocol};

/// The playback engine as the `Player` uses it. Every call returns at once; what
/// came of it arrives later as a `CoreEvent`.
///
/// The methods take `&self` because `SoloistBackend`'s do: one backend can be
/// shared with whatever else needs it (the audio tap asks it for Soloist's
/// process), through `&E` or `Arc<E>`, which are engines too.
pub trait Engine {
    /// Starts the engine afresh with this key, stopping the one that was running.
    /// `volume` is Spotify's 0…65535.
    fn start(&self, api_key: &str, volume: u16);
    /// Stops the engine and forgets the session it had stored.
    fn log_out(&self);
    /// False for a request that names nothing to play, or when no session is up.
    fn load(&self, request: &PlayRequest) -> bool;
    fn play(&self);
    fn pause(&self);
    fn next(&self);
    fn previous(&self);
    fn seek(&self, position_ms: u32);
    fn set_shuffle(&self, on: bool);
    fn set_repeat(&self, mode: RepeatMode);
    /// `volume` is Spotify's 0…65535. Returns the volume the engine will report
    /// back for it, which is `volume` itself unless the engine keeps a coarser
    /// scale. The `Player` knows its own change by that echo.
    fn set_volume(&self, volume: u16) -> u16;
    /// Makes Tint the device that plays.
    fn transfer_playback(&self);
    /// False when the engine isn't there to take it.
    fn add_to_queue(&self, uri: &str) -> bool;
}

impl Engine for SoloistBackend {
    fn start(&self, api_key: &str, volume: u16) {
        SoloistBackend::start(self, api_key, volume);
    }

    fn log_out(&self) {
        SoloistBackend::log_out(self);
    }

    fn load(&self, request: &PlayRequest) -> bool {
        SoloistBackend::load(self, request)
    }

    fn play(&self) {
        SoloistBackend::play(self);
    }

    fn pause(&self) {
        SoloistBackend::pause(self);
    }

    fn next(&self) {
        SoloistBackend::next(self);
    }

    fn previous(&self) {
        SoloistBackend::previous(self);
    }

    fn seek(&self, position_ms: u32) {
        SoloistBackend::seek(self, position_ms);
    }

    fn set_shuffle(&self, on: bool) {
        SoloistBackend::set_shuffle(self, on);
    }

    fn set_repeat(&self, mode: RepeatMode) {
        SoloistBackend::set_repeat(self, mode);
    }

    fn set_volume(&self, volume: u16) -> u16 {
        SoloistBackend::set_volume(self, volume);
        soloist_echo(volume)
    }

    fn transfer_playback(&self) {
        SoloistBackend::transfer_playback(self);
    }

    fn add_to_queue(&self, uri: &str) -> bool {
        SoloistBackend::add_to_queue(self, uri)
    }
}

/// What Soloist reports after being told `volume`. It keeps whole percents, so
/// 46202 (70.5%) is sent as 70 and comes back as 45875. The arithmetic is
/// `spotify_volume` in tint-soloist's protocol, which tests/soloist.rs holds this to.
pub fn soloist_echo(volume: u16) -> u16 {
    (f64::from(protocol::percent(volume)) / 100.0 * 65535.0).round().clamp(0.0, 65535.0) as u16
}

macro_rules! forward_engine {
    ($pointer:ty) => {
        impl<E: Engine + ?Sized> Engine for $pointer {
            fn start(&self, api_key: &str, volume: u16) {
                (**self).start(api_key, volume);
            }

            fn log_out(&self) {
                (**self).log_out();
            }

            fn load(&self, request: &PlayRequest) -> bool {
                (**self).load(request)
            }

            fn play(&self) {
                (**self).play();
            }

            fn pause(&self) {
                (**self).pause();
            }

            fn next(&self) {
                (**self).next();
            }

            fn previous(&self) {
                (**self).previous();
            }

            fn seek(&self, position_ms: u32) {
                (**self).seek(position_ms);
            }

            fn set_shuffle(&self, on: bool) {
                (**self).set_shuffle(on);
            }

            fn set_repeat(&self, mode: RepeatMode) {
                (**self).set_repeat(mode);
            }

            fn set_volume(&self, volume: u16) -> u16 {
                (**self).set_volume(volume)
            }

            fn transfer_playback(&self) {
                (**self).transfer_playback();
            }

            fn add_to_queue(&self, uri: &str) -> bool {
                (**self).add_to_queue(uri)
            }
        }
    };
}

forward_engine!(&E);
forward_engine!(Arc<E>);
