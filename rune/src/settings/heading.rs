//! What is behind the heading of a list's page: which version of it the listener chose, and how that is set.

use super::{choices, held, known};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::ops::RangeInclusive;

choices! {
    /// What the pointer does to the ribbed glass there (`backdrop::behind`).
    Behind {
        #[default]
        Wave => "Wave",
        Strings => "Strings",
        Prism => "Prism",
        Blocks => "Blocks",
        Koi => "Koi",
        Record => "Record",
    }
}

/// Something about a version that can be set: its name, and from where to where. 1 is as it was designed.
pub type Knob = (&'static str, RangeInclusive<f32>);

impl Behind {
    /// The same in a sentence.
    pub fn about(self) -> &'static str {
        match self {
            Behind::Wave => "Your hand leaves a wave in the ribs of the glass.",
            Behind::Strings => "Each rib holds a string. Your hand pulls it along and lets it go, and it rings out.",
            Behind::Prism => "White light comes from the cover to your hand, and leaves it as a spectrum.",
            Behind::Blocks => "The glass is laid in blocks that float. Your hand presses them down, and the swell runs on.",
            Behind::Koi => "Something lives behind the glass. It swims up to your hand, and home under the cover when you leave.",
            Behind::Record => "The record slides out from behind the cover. Your hand can spin it.",
        }
    }

    /// Whether the page's cover is seen there as it is, and not only its light.
    pub fn uncovers(self) -> bool {
        matches!(self, Behind::Blocks | Behind::Record)
    }

    /// What can be set about this one alone.
    pub fn knobs(self) -> [Knob; 3] {
        match self {
            Behind::Wave => [("Height", 0.3..=2.0), ("Speed", 0.5..=1.6), ("Lasts", 0.4..=2.5)],
            Behind::Strings => [("Pull", 0.4..=1.6), ("Tone", 0.4..=2.0), ("Rings on", 0.3..=3.0)],
            Behind::Prism => [("Spread", 0.5..=1.8), ("Swing", 0.0..=2.5), ("Grain", 0.0..=2.0)],
            Behind::Blocks => [("Depth", 0.4..=1.6), ("Swell", 0.0..=2.5), ("Lasts", 0.4..=2.5)],
            Behind::Koi => [("Fish", 0.4..=2.0), ("Size", 0.6..=1.5), ("Speed", 0.5..=1.8)],
            Behind::Record => [("Comes out", 0.5..=1.25), ("Spin", 0.0..=2.5), ("Shine", 0.0..=2.0)],
        }
    }
}

/// The version the listener chose, and how all of them are set.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Heading {
    #[serde(deserialize_with = "known")]
    pub behind: Behind,
    /// How wide the ribs are, and how much light the pointer brings. Like the knobs, 1 as designed.
    pub ribs: f32,
    pub light: f32,
    /// The cover stirs it as it comes down on a page that opens.
    pub lands: bool,
    knobs: Knobs,
}

/// Each version's three, in the order of `Behind::ALL`. In a file are those that were turned, by the version's name.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Knobs([[f32; 3]; Behind::ALL.len()]);

const DESIGNED: [f32; 3] = [1.0; 3];

impl Serialize for Knobs {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(Behind::ALL.iter().zip(&self.0).filter(|(_, set)| **set != DESIGNED))
    }
}

impl<'de> Deserialize<'de> for Knobs {
    /// What this build knows of them. Another one's are left out, and all else is as designed.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Knobs, D::Error> {
        let mut knobs = Knobs([DESIGNED; Behind::ALL.len()]);
        if let serde_json::Value::Object(kept) = serde_json::Value::deserialize(deserializer)? {
            for (name, set) in kept {
                if let (Ok(behind), Ok(set)) = (serde_json::from_value::<Behind>(name.into()), serde_json::from_value(set)) {
                    knobs.0[behind as usize] = set;
                }
            }
        }
        Ok(knobs)
    }
}

impl Default for Heading {
    fn default() -> Heading {
        Heading { behind: Behind::default(), ribs: 1.0, light: 1.0, lands: true, knobs: Knobs([DESIGNED; Behind::ALL.len()]) }
    }
}

impl Heading {
    /// Wider than this, a busy cover breaks into bars and the ribs don't read as glass any more.
    pub const RIBS: RangeInclusive<f32> = 0.6..=1.8;
    pub const LIGHT: RangeInclusive<f32> = 0.0..=1.5;

    /// How the chosen one is set.
    pub fn knobs(&self) -> [f32; 3] {
        self.knobs_of(self.behind)
    }

    pub fn knobs_of(&self, behind: Behind) -> [f32; 3] {
        self.knobs.0[behind as usize]
    }

    /// Turns the chosen one's knob of that number.
    pub fn turn(&mut self, knob: usize, to: f32) {
        self.knobs.0[self.behind as usize][knob] = to;
    }

    /// Whether the chosen one is as it was designed, glass and light with it.
    pub fn is_as_designed(&self) -> bool {
        self.knobs() == DESIGNED && (self.ribs, self.light) == (1.0, 1.0)
    }

    pub fn as_designed(&mut self) {
        self.knobs.0[self.behind as usize] = DESIGNED;
        (self.ribs, self.light) = (1.0, 1.0);
    }

    pub(super) fn held(mut self) -> Heading {
        self.ribs = held(self.ribs, Self::RIBS, 1.0);
        self.light = held(self.light, Self::LIGHT, 1.0);
        for (behind, set) in Behind::ALL.iter().zip(&mut self.knobs.0) {
            for ((_, range), set) in behind.knobs().into_iter().zip(set) {
                *set = held(*set, range, 1.0);
            }
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(file: &str) -> Heading {
        serde_json::from_str::<Heading>(file).unwrap().held()
    }

    #[test]
    fn each_version_keeps_its_own_knobs() {
        let mut heading = Heading::default();
        heading.turn(0, 1.5);
        heading.behind = Behind::Blocks;
        assert!(heading.is_as_designed());
        heading.turn(1, 0.0);
        heading.ribs = 1.2;
        let kept = serde_json::to_string(&heading).unwrap();
        assert_eq!(kept, r#"{"behind":"blocks","ribs":1.2,"light":1.0,"lands":true,"knobs":{"wave":[1.5,1.0,1.0],"blocks":[1.0,0.0,1.0]}}"#);
        assert_eq!(open(&kept), heading);
        heading.as_designed();
        assert!(heading.is_as_designed() && heading.ribs == 1.0);
        heading.behind = Behind::Wave;
        assert_eq!(heading.knobs(), [1.5, 1.0, 1.0], "another one's knobs went with it");
    }

    #[test]
    fn what_a_file_has_too_much_of_or_misnames_is_as_designed() {
        assert_eq!(open("{}"), Heading::default());
        let heading = open(r#"{"behind":"volcano","ribs":40,"knobs":{"volcano":[1,2,3],"koi":[0.0,1.0,9.0],"wave":[1,2],"prism":7}}"#);
        assert_eq!((heading.behind, heading.ribs, heading.knobs()), (Behind::Wave, 1.8, [1.0; 3]));
        assert_eq!(Heading { behind: Behind::Koi, ..heading }.knobs(), [0.4, 1.0, 1.8]);
        assert_eq!(open(r#"{"knobs":"none"}"#), Heading::default());
    }

    /// Five were there for a day, and somebody may have chosen one of them.
    #[test]
    fn who_had_a_version_that_is_gone_has_the_wave_and_all_else_as_it_was() {
        for gone in ["ribbons", "sand", "liquid", "needles", "breath"] {
            let file = format!(r#"{{"behind":"{gone}","ribs":1.2,"light":0.5,"lands":false,"knobs":{{"{gone}":[1.1,1.2,1.3],"wave":[1.5,1.0,1.0]}}}}"#);
            let heading = open(&file);
            assert_eq!((heading.behind, heading.knobs()), (Behind::Wave, [1.5, 1.0, 1.0]), "{gone}");
            assert_eq!((heading.ribs, heading.light, heading.lands), (1.2, 0.5, false), "{gone}");
        }
    }

    #[test]
    fn as_it_was_designed_is_within_reach_of_every_knob() {
        for behind in Behind::ALL {
            assert!(behind.knobs().iter().all(|(name, range)| !name.is_empty() && range.contains(&1.0)), "{behind:?}");
            assert!(behind.about().ends_with('.'));
        }
    }
}
