//! Every system but Windows: the same `Tap`, which never starts.

use std::convert::Infallible;
use std::sync::Arc;

use super::TapError;
use crate::feed::Feed;

pub struct Tap(Infallible);

impl Tap {
    pub fn start(_process_id: u32, _feed: Arc<Feed>, _rates: &[u32]) -> Result<Tap, TapError> {
        Err(TapError::Unsupported)
    }

    pub fn sample_rate(&self) -> u32 {
        match self.0 {}
    }

    pub fn is_running(&self) -> bool {
        match self.0 {}
    }

    pub fn frames_captured(&self) -> u64 {
        match self.0 {}
    }

    pub fn sounding_deliveries(&self) -> u64 {
        match self.0 {}
    }

    pub fn stop(self) -> Result<(), TapError> {
        match self.0 {}
    }
}
