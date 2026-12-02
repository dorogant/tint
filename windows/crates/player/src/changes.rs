//! What a call to the `Player` changed, so the interface sets only those properties.

use std::fmt;
use std::ops::{BitOr, BitOrAssign};

/// A set of the parts of `PlayerState` that a call left different from before.
/// A part is in it only if its value really changed: the same song reported a
/// second time, or a volume echo, gives `NONE`.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Changes(u16);

impl Changes {
    pub const NONE: Changes = Changes(0);
    /// `session`, `has_connected`, `has_checked_stored_session`.
    pub const SESSION: Changes = Changes(1 << 0);
    /// `track` or `pending_track`, and so `display_track()`.
    pub const TRACK: Changes = Changes(1 << 1);
    pub const PLAYING: Changes = Changes(1 << 2);
    pub const LOADING: Changes = Changes(1 << 3);
    /// `position_ms(at)` answers differently for the same instant: a seek, a
    /// correction, a new song, or the clock starting or stopping. Whatever follows
    /// the song (a progress bar, lyrics) starts again from `position_ms`. Not set
    /// while the song merely plays on.
    pub const POSITION: Changes = Changes(1 << 4);
    pub const SHUFFLE: Changes = Changes(1 << 5);
    pub const REPEAT: Changes = Changes(1 << 6);
    pub const VOLUME: Changes = Changes(1 << 7);
    /// `context_uri`.
    pub const CONTEXT: Changes = Changes(1 << 8);
    /// `last_error`.
    pub const ERROR: Changes = Changes(1 << 9);
    /// `has_previous_track()`.
    pub const HISTORY: Changes = Changes(1 << 10);
    /// `Player::next_deadline()`: the app's one timer is to be set again, or dropped.
    pub const DEADLINE: Changes = Changes(1 << 11);
    /// Everything, for the first time an interface is filled in.
    pub const ALL: Changes = Changes((1 << 12) - 1);

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Every part of `other` is in this set.
    pub const fn contains(self, other: Changes) -> bool {
        self.0 & other.0 == other.0
    }

    /// Some part of `other` is in this set.
    pub const fn intersects(self, other: Changes) -> bool {
        self.0 & other.0 != 0
    }

    pub const fn bits(self) -> u16 {
        self.0
    }
}

impl BitOr for Changes {
    type Output = Changes;

    fn bitor(self, other: Changes) -> Changes {
        Changes(self.0 | other.0)
    }
}

impl BitOrAssign for Changes {
    fn bitor_assign(&mut self, other: Changes) {
        self.0 |= other.0;
    }
}

const NAMES: [(Changes, &str); 12] = [
    (Changes::SESSION, "SESSION"),
    (Changes::TRACK, "TRACK"),
    (Changes::PLAYING, "PLAYING"),
    (Changes::LOADING, "LOADING"),
    (Changes::POSITION, "POSITION"),
    (Changes::SHUFFLE, "SHUFFLE"),
    (Changes::REPEAT, "REPEAT"),
    (Changes::VOLUME, "VOLUME"),
    (Changes::CONTEXT, "CONTEXT"),
    (Changes::ERROR, "ERROR"),
    (Changes::HISTORY, "HISTORY"),
    (Changes::DEADLINE, "DEADLINE"),
];

/// By name, so a failed test says which parts differed.
impl fmt::Debug for Changes {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_empty() {
            return formatter.write_str("NONE");
        }
        let mut first = true;
        for (flag, name) in NAMES {
            if self.contains(flag) {
                if !first {
                    formatter.write_str(" | ")?;
                }
                formatter.write_str(name)?;
                first = false;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_combine_and_name_their_parts() {
        let both = Changes::TRACK | Changes::POSITION;
        assert!(both.contains(Changes::TRACK) && both.contains(Changes::POSITION));
        assert!(!both.contains(Changes::TRACK | Changes::VOLUME));
        assert!(both.intersects(Changes::TRACK | Changes::VOLUME));
        assert!(!both.intersects(Changes::VOLUME));
        assert_eq!(format!("{both:?}"), "TRACK | POSITION");
        assert_eq!(format!("{:?}", Changes::NONE), "NONE");
    }

    #[test]
    fn all_is_every_named_part() {
        let named = NAMES.iter().fold(Changes::NONE, |all, (flag, _)| all | *flag);
        assert_eq!(named, Changes::ALL);
    }
}
