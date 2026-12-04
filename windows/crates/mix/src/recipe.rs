//! What was asked for: the questionnaire's answers, and while a mix plays, its
//! live controls. Saved as the Mac saves them (`mixRecipe`), field by field.

use std::path::Path;

use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Source {
    #[default]
    Today,
    Week,
    Liked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Liked {
    #[default]
    LeaveOut,
    Allow,
    Only,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Length {
    HalfHour,
    #[default]
    Hour,
    TwoHours,
    Endless,
}

impl Length {
    /// `None` keeps going.
    pub fn milliseconds(self) -> Option<i64> {
        match self {
            Length::HalfHour => Some(30 * 60_000),
            Length::Hour => Some(60 * 60_000),
            Length::TwoHours => Some(120 * 60_000),
            Length::Endless => None,
        }
    }
}

/// Five stops from sad to happy. Each has the valence it aims at and the band
/// that counts as fitting it:
///
/// ```text
/// Sad     aims at 0 (the sadder the better), fits up to 0.40, and refuses everything above
/// Mellow  aims at 0.35, fits 0.15…0.55
/// Any     no aim
/// Bright  aims at 0.65, fits 0.45…0.85
/// Happy   aims at 1, fits from 0.60, and refuses everything below
/// ```
///
/// Only the two ends refuse: a mix asked to be sad never plays a cheerful song,
/// however little else there is. The stops between rank by distance and take
/// the nearest, so they always have something to play.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Mood {
    Sad,
    Mellow,
    #[default]
    Any,
    Bright,
    Happy,
}

impl Mood {
    pub const ALL: [Mood; 5] = [Mood::Sad, Mood::Mellow, Mood::Any, Mood::Bright, Mood::Happy];

    pub fn target(self) -> Option<f64> {
        match self {
            Mood::Sad => Some(0.0),
            Mood::Mellow => Some(0.35),
            Mood::Any => None,
            Mood::Bright => Some(0.65),
            Mood::Happy => Some(1.0),
        }
    }

    pub fn fits(self, valence: f64) -> bool {
        match self {
            Mood::Sad => valence <= 0.40,
            Mood::Mellow => (0.15..=0.55).contains(&valence),
            Mood::Any => true,
            Mood::Bright => (0.45..=0.85).contains(&valence),
            Mood::Happy => valence >= 0.60,
        }
    }

    pub fn refuses_misfits(self) -> bool {
        matches!(self, Mood::Sad | Mood::Happy)
    }

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn from_index(index: i64) -> Option<Mood> {
        usize::try_from(index).ok().and_then(|index| Mood::ALL.get(index).copied())
    }

    pub fn sadder(self) -> Mood {
        Mood::from_index(self.index() as i64 - 1).unwrap_or(self)
    }

    pub fn happier(self) -> Mood {
        Mood::from_index(self.index() as i64 + 1).unwrap_or(self)
    }
}

/// Calm aims at an energy of 0 (the calmer the better) and fits up to 0.50;
/// Energetic aims at 1 and fits from 0.60. Neither refuses: they rank and take
/// the nearest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Energy {
    Calm,
    #[default]
    Any,
    Energetic,
}

impl Energy {
    pub const ALL: [Energy; 3] = [Energy::Calm, Energy::Any, Energy::Energetic];

    pub fn target(self) -> Option<f64> {
        match self {
            Energy::Calm => Some(0.0),
            Energy::Any => None,
            Energy::Energetic => Some(1.0),
        }
    }

    pub fn fits(self, energy: f64) -> bool {
        match self {
            Energy::Calm => energy <= 0.50,
            Energy::Any => true,
            Energy::Energetic => energy >= 0.60,
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn from_index(index: i64) -> Option<Energy> {
        usize::try_from(index).ok().and_then(|index| Energy::ALL.get(index).copied())
    }

    pub fn calmer(self) -> Energy {
        Energy::from_index(self.index() as i64 - 1).unwrap_or(self)
    }

    pub fn livelier(self) -> Energy {
        Energy::from_index(self.index() as i64 + 1).unwrap_or(self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recipe {
    pub source: Source,
    pub liked: Liked,
    pub skip_heard: bool,
    pub mood: Mood,
    pub energy: Energy,
    pub length: Length,
}

impl Default for Recipe {
    fn default() -> Self {
        Recipe { source: Source::Today, liked: Liked::LeaveOut, skip_heard: true, mood: Mood::Any, energy: Energy::Any, length: Length::Hour }
    }
}

const SOURCES: [(Source, &str); 3] = [(Source::Today, "today"), (Source::Week, "week"), (Source::Liked, "liked")];
const LIKED: [(Liked, &str); 3] = [(Liked::LeaveOut, "leaveOut"), (Liked::Allow, "allow"), (Liked::Only, "only")];
const LENGTHS: [(Length, &str); 4] = [(Length::HalfHour, "halfHour"), (Length::Hour, "hour"), (Length::TwoHours, "twoHours"), (Length::Endless, "endless")];

fn named<T: Copy + PartialEq>(table: &[(T, &str)], value: Option<&Value>) -> Option<T> {
    let name = value?.as_str()?;
    table.iter().find(|(_, key)| *key == name).map(|(value, _)| *value)
}

fn name<T: Copy + PartialEq>(table: &[(T, &'static str)], value: T) -> &'static str {
    table.iter().find(|(candidate, _)| *candidate == value).map_or("", |(_, key)| key)
}

impl Recipe {
    /// Whether songs have to be judged by how they sound.
    pub fn steers(&self) -> bool {
        self.mood != Mood::Any || self.energy != Energy::Any
    }

    /// Lenient, so answers saved by an older build still load: a field that's
    /// missing or no longer understood takes its default.
    pub fn from_json(text: &str) -> Recipe {
        let fallback = Recipe::default();
        let Ok(Value::Object(values)) = serde_json::from_str::<Value>(text) else { return fallback };
        Recipe {
            source: named(&SOURCES, values.get("source")).unwrap_or(fallback.source),
            liked: named(&LIKED, values.get("liked")).unwrap_or(fallback.liked),
            skip_heard: values.get("skipHeard").and_then(Value::as_bool).unwrap_or(fallback.skip_heard),
            mood: values.get("mood").and_then(Value::as_i64).and_then(Mood::from_index).unwrap_or(fallback.mood),
            energy: values.get("energy").and_then(Value::as_i64).and_then(Energy::from_index).unwrap_or(fallback.energy),
            length: named(&LENGTHS, values.get("length")).unwrap_or(fallback.length),
        }
    }

    pub fn to_json(&self) -> String {
        let mut values = Map::new();
        values.insert("source".into(), name(&SOURCES, self.source).into());
        values.insert("liked".into(), name(&LIKED, self.liked).into());
        values.insert("skipHeard".into(), self.skip_heard.into());
        values.insert("mood".into(), self.mood.index().into());
        values.insert("energy".into(), self.energy.index().into());
        values.insert("length".into(), name(&LENGTHS, self.length).into());
        Value::Object(values).to_string()
    }

    pub fn load(path: &Path) -> Recipe {
        std::fs::read_to_string(path).map(|text| Recipe::from_json(&text)).unwrap_or_default()
    }

    /// Written whole to a neighbour and moved over, so a crash leaves the old answers.
    pub fn save(&self, path: &Path) {
        let fresh = path.with_extension("json.new");
        if std::fs::write(&fresh, self.to_json()).is_ok() {
            let _ = std::fs::rename(&fresh, path);
        }
    }
}
