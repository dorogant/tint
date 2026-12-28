//! Starting playback through the Web API, for what Soloist's one-URI `play`
//! can't say: `PlaybackStart(request)` and `startRemotely` of the Mac's
//! Sources/Floe/Core/FloeCore.swift, with `PlaybackStarter` from App/FloeApp.swift.

use tint_soloist::{PlayRequest, RemoteStart};
use tint_web::{Client, PlaybackStart, PlaybackStarter};

/// What `PUT me/player/play` is sent for `request`: an album or a playlist at
/// the chosen song, or a list of songs at one of them. `None` when one URI says
/// it all (a whole context, a single song), which Soloist plays by itself.
pub fn playback_start(request: &PlayRequest) -> Option<PlaybackStart> {
    // A negative index names no row, as `startIndex` below zero does on the Mac.
    let start_index = request.start_index.and_then(|index| usize::try_from(index).ok());
    PlaybackStart::new(request.context_uri.as_deref(), request.tracks.as_deref(), request.start_uri.as_deref(), start_index, request.position_ms)
}

/// Starts on Tint's device through the Web API. Give it to the Soloist backend
/// with `set_remote_start`. Without the playback scopes in the sign-in it
/// refuses with `StartError::NotPermitted`. Soloist then plays the chosen song
/// alone, and the `Player` queues the others of the list after it.
pub struct WebStart {
    client: Client,
    starter: PlaybackStarter,
}

impl WebStart {
    pub fn new(client: Client) -> WebStart {
        WebStart { client, starter: PlaybackStarter::new() }
    }
}

impl RemoteStart for WebStart {
    fn takes(&self, request: &PlayRequest) -> bool {
        playback_start(request).is_some()
    }

    fn start(&self, request: &PlayRequest, device_name: &str, _: &dyn Fn() -> bool) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let playback = playback_start(request).ok_or("the request names nothing for the Web API to start")?;
        Ok(self.starter.start(&self.client, &playback, device_name)?)
    }
}
