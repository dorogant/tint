//! Tint's playback state on Windows: what is playing, where it is, and what the
//! listener has asked for that the engine hasn't confirmed yet. The Rust
//! counterpart of the Mac app's `PlayerModel`, which stays the reference:
//!
//! | here      | Mac app                                                                   |
//! |-----------|---------------------------------------------------------------------------|
//! | `state`   | what Sources/Floe/Playback/PlayerModel.swift publishes to the views       |
//! | `player`  | PlayerModel.swift: the state machine over `CoreEvent`s and the transport  |
//! | `engine`  | Sources/Floe/Core/FloeCore.swift: where commands go, here a trait         |
//! | `remote`  | FloeCore.swift's `startRemotely`: lists and chosen songs via the Web API  |
//! | `carried` | nothing: a list that Spotify wouldn't start, gone through song by song    |
//! | `changes` | what SwiftUI's observation does on the Mac: which properties to redraw    |
//!
//! No interface toolkit and no clock: every call that depends on time is handed
//! the time, and whatever the Mac does in a sleeping task waits for `tick`.
//!
//! ```no_run
//! # async fn example() {
//! use std::time::Instant;
//! use tint_player::{Changes, DEFAULT_VOLUME, Player};
//! use tint_soloist::{SoloistBackend, SoloistConfig};
//!
//! let (soloist, mut events) = SoloistBackend::new(SoloistConfig::default());
//! let mut player = Player::new(soloist, DEFAULT_VOLUME, Instant::now());
//! player.restore_session(Some("the key the app saved"));
//! while let Some(event) = events.recv().await {
//!     let changes = player.apply(event, Instant::now());
//!     if changes.contains(Changes::TRACK) {
//!         // show player.state().display_track()
//!     }
//!     if changes.contains(Changes::DEADLINE) {
//!         // set the one timer to player.next_deadline(), or drop it for `None`
//!     }
//! }
//! # }
//! ```
//!
//! # Cost
//!
//! Tint on Windows plays beside a game. Nothing here runs by itself: there is no
//! thread, no timer and no polling. `next_deadline` is `None` except while a
//! dropped session waits to be tried again or a list that Spotify wouldn't start
//! is gone through here (`carried`), so a player that is playing, paused or signed
//! out needs no timer at all. `position_ms` is arithmetic on two numbers.
//! Position, volume and the other small events, a volume drag and a seek allocate
//! nothing in this crate (tests/no_alloc.rs).

mod carried;
mod changes;
mod engine;
mod player;
mod remote;
mod state;

pub use changes::Changes;
pub use engine::{Engine, soloist_echo};
pub use player::{DEFAULT_VOLUME, Player};
pub use remote::{WebStart, playback_start};
pub use state::{Navigation, PlayerError, PlayerState, Session};
// What the `Player` takes and hands out, so an interface needs this crate alone.
pub use tint_soloist::{Artist, CoreEvent, PlayRequest, RepeatMode, TrackInfo};
