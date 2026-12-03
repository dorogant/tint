//! The Queue and Devices panel: the port of Sources/Floe/Playback/ConnectModel.swift.
//! Requests run only while the panel is open, and the order of a remote queue
//! stays Spotify's.

use crate::client::Client;
use crate::error::{ApiError, SignInError};
use crate::models::Track;
use crate::playback::{ConnectDevice, PlaybackQueue};

/// The panel's two halves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConnectSection {
    Queue,
    Devices,
}

/// Why the panel has nothing to show.
#[derive(Clone, Debug, PartialEq)]
pub enum ConnectError {
    /// The Mac's "Spotify authorization expired. Reconnect Queue and Devices."
    AuthorizationExpired,
    /// The Mac's "Spotify refused access. Reconnect Queue and Devices, or
    /// check your developer app's permissions." (a 403)
    Refused,
    Api(ApiError),
    SignIn(SignInError),
}

impl From<ApiError> for ConnectError {
    fn from(error: ApiError) -> ConnectError {
        match error {
            ApiError::NotAuthorized | ApiError::Token { .. } => ConnectError::AuthorizationExpired,
            ApiError::Http { status: 403, .. } => ConnectError::Refused,
            other => ConnectError::Api(other),
        }
    }
}

/// A request for one half of the panel. Made by `Connect::refresh`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConnectRequest {
    section: ConnectSection,
    epoch: u64,
}

/// What a `ConnectRequest` brought back.
#[derive(Clone, Debug, PartialEq)]
pub enum ConnectLoaded {
    /// The sign-in doesn't cover playback; nothing was asked.
    NeedsPermission,
    Queue(Box<PlaybackQueue>),
    Devices(Vec<ConnectDevice>),
}

impl ConnectRequest {
    pub fn section(&self) -> ConnectSection {
        self.section
    }

    /// Asks Spotify. Blocks; run it off the interface thread.
    pub fn run(&self, client: &Client) -> Result<ConnectLoaded, ApiError> {
        if !client.has_playback_permission() {
            return Ok(ConnectLoaded::NeedsPermission);
        }
        match self.section {
            ConnectSection::Queue => client.playback_queue().map(|queue| ConnectLoaded::Queue(Box::new(queue))),
            ConnectSection::Devices => client.playback_devices().map(ConnectLoaded::Devices),
        }
    }
}

/// A move of playback to another device. Made by `Connect::begin_transfer`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferRequest {
    device_id: String,
    epoch: u64,
}

impl TransferRequest {
    /// Tells Spotify. Blocks; run it off the interface thread.
    pub fn run(&self, client: &Client) -> Result<(), ApiError> {
        client.transfer(&self.device_id)
    }
}

/// The panel's state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Connect {
    queue: Vec<Track>,
    devices: Vec<ConnectDevice>,
    current: Option<Track>,
    needs_permission: bool,
    is_loading: bool,
    error: Option<ConnectError>,
    transferring: bool,
    /// Goes up with every request; an answer to an earlier one is dropped.
    generation: u64,
}

impl Connect {
    /// The panel shows this much of the queue.
    pub const QUEUE_SHOWN: usize = 100;

    pub fn new() -> Connect {
        Connect::default()
    }

    /// What plays after the current song.
    pub fn queue(&self) -> &[Track] {
        &self.queue
    }

    /// The devices that can be chosen.
    pub fn devices(&self) -> &[ConnectDevice] {
        &self.devices
    }

    pub fn current(&self) -> Option<&Track> {
        self.current.as_ref()
    }

    /// True when the sign-in has to be widened first (`Access::LibraryAndPlayback`).
    pub fn needs_permission(&self) -> bool {
        self.needs_permission
    }

    pub fn is_loading(&self) -> bool {
        self.is_loading
    }

    pub fn error(&self) -> Option<&ConnectError> {
        self.error.as_ref()
    }

    pub fn is_transferring(&self) -> bool {
        self.transferring
    }

    /// The panel opened on a half, or it is time to look again.
    pub fn refresh(&mut self, section: ConnectSection) -> ConnectRequest {
        self.generation += 1;
        self.is_loading = true;
        self.error = None;
        ConnectRequest { section, epoch: self.generation }
    }

    /// Takes in an answer. Returns false when a later request overtook it.
    pub fn finish(&mut self, request: ConnectRequest, loaded: Result<ConnectLoaded, ApiError>) -> bool {
        if request.epoch != self.generation {
            return false;
        }
        self.is_loading = false;
        match loaded {
            Ok(ConnectLoaded::NeedsPermission) => self.needs_permission = true,
            Ok(ConnectLoaded::Queue(playing)) => {
                self.needs_permission = false;
                self.current = playing.currently_playing;
                self.queue = playing.queue;
                self.queue.truncate(Self::QUEUE_SHOWN);
            }
            Ok(ConnectLoaded::Devices(mut devices)) => {
                self.needs_permission = false;
                devices.retain(|device| device.id.is_some());
                self.devices = devices;
            }
            Err(error) => {
                self.needs_permission = false;
                self.error = Some(error.into());
            }
        }
        true
    }

    /// "Connect" was pressed: the app runs a sign-in with
    /// `Access::LibraryAndPlayback`. False while something is loading.
    pub fn begin_authorizing(&mut self) -> bool {
        if self.is_loading {
            return false;
        }
        self.generation += 1;
        self.is_loading = true;
        self.error = None;
        true
    }

    /// How that sign-in ended. Returns the request for the half that is open
    /// when it went well.
    pub fn finish_authorizing(&mut self, result: Result<(), SignInError>, section: ConnectSection) -> Option<ConnectRequest> {
        self.is_loading = false;
        match result {
            Ok(()) => Some(self.refresh(section)),
            Err(SignInError::Cancelled) => None,
            Err(error) => {
                self.error = Some(ConnectError::SignIn(error));
                None
            }
        }
    }

    /// A device was chosen. `None` for one that takes no commands, or while
    /// another move is on its way.
    pub fn begin_transfer(&mut self, device: &ConnectDevice) -> Option<TransferRequest> {
        let id = device.id.as_ref().filter(|_| !device.is_restricted && !self.transferring)?;
        self.transferring = true;
        self.error = None;
        Some(TransferRequest { device_id: id.clone(), epoch: self.generation })
    }

    /// How the move went. Returns the request that reads the devices again
    /// when it went well and nothing else was asked meanwhile.
    pub fn finish_transfer(&mut self, request: TransferRequest, result: Result<(), ApiError>) -> Option<ConnectRequest> {
        self.transferring = false;
        if request.epoch != self.generation {
            return None;
        }
        match result {
            Ok(()) => Some(self.refresh(ConnectSection::Devices)),
            Err(error) => {
                self.error = Some(error.into());
                None
            }
        }
    }
}
