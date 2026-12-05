//! Tint's playback engine on Windows: Spotify's official headless client `soloist`
//! (`soloist.exe`), launched as a child process and controlled over its loopback
//! WebSocket API. The Rust counterpart of three files of the Mac app, which stay
//! the reference:
//!
//! | here       | Mac app, Sources/Floe/Core                                         |
//! |------------|--------------------------------------------------------------------|
//! | `event`    | CoreEvent.swift: what the engine reports, and its JSON             |
//! | `protocol` | SoloistProtocol.swift: Soloist's messages to events, commands back |
//! | `backend`  | SoloistBackend.swift: the process, the socket, their lifecycle     |
//! | `paths`    | SoloistBackend.swift: where the binary and its folders are         |
//!
//! ```no_run
//! # async fn example() {
//! use tint_soloist::{SoloistBackend, SoloistConfig};
//!
//! let (soloist, mut events) = SoloistBackend::new(SoloistConfig::default());
//! soloist.start("the user's Soloist API key", 32768);
//! while let Some(event) = events.recv().await {
//!     println!("{}", event.to_json()); // what the interface is handed
//! }
//! # }
//! ```

pub mod backend;
pub mod event;
pub mod paths;
mod process;
pub mod protocol;

pub use backend::{ACTIVATION_TIMEOUT, DASHBOARD_URL, DOWNLOADS_URL, EXPIRED_EXIT_CODE, Events, PlayRequest, RemoteStart, SoloistBackend, SoloistConfig};
pub use event::{Artist, CoreEvent, RepeatMode, TrackInfo};
pub use paths::Environment;
pub use process::DEVICE_NAME;
