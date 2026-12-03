use std::cmp::Ordering;
use std::collections::HashMap;

use crate::calendar::Calendar;
use crate::play::Play;

/// A stretch of time; each ends now and starts on a day boundary of the
/// listener's own calendar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Period {
    /// Since midnight.
    Today,
    /// Today and the six days before it.
    Week,
    /// Today and the twenty-nine days before it.
    Month,
    All,
}

impl Period {
    pub const ALL: [Period; 4] = [Period::Today, Period::Week, Period::Month, Period::All];

    pub fn label(self) -> &'static str {
        match self {
            Period::Today => "Today",
            Period::Week => "7 days",
            Period::Month => "30 days",
            Period::All => "All time",
        }
    }

    /// The name it is saved under, as the Mac's `statsPeriod`.
    pub fn key(self) -> &'static str {
        match self {
            Period::Today => "today",
            Period::Week => "week",
            Period::Month => "month",
            Period::All => "all",
        }
    }

    pub fn from_key(key: &str) -> Option<Period> {
        Period::ALL.into_iter().find(|period| period.key() == key)
    }
}

/// What one bar of the chart covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Hour,
    Day,
    Week,
    Month,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatArtist {
    /// The Spotify URI, or the name where a play didn't carry one.
    pub id: String,
    pub name: String,
    pub uri: Option<String>,
    pub seconds: i64,
    pub plays: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StatSong {
    pub uri: String,
    pub name: String,
    pub artists: Vec<String>,
    /// Empty unless every artist of the play had one.
    pub artist_uris: Vec<String>,
    pub album: Option<String>,
    pub cover: Option<String>,
    pub duration_ms: i64,
    pub plays: i64,
    pub seconds: i64,
}

impl StatSong {
    pub fn artist_line(&self) -> String {
        self.artists.join(", ")
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    /// When it begins, in seconds since 1970.
    pub start: f64,
    pub seconds: i64,
    pub plays: i64,
}

impl Bar {
    fn new(start: f64) -> Bar {
        Bar { start, seconds: 0, plays: 0 }
    }
}

/// Places in each top list.
pub const TOP_COUNT: usize = 10;

/// The listener's own numbers for one stretch of time, worked out from what
/// Tint remembers playing. A play belongs to the moment it started: a song
/// begun at 23:58 counts for that day, however long it ran.
#[derive(Clone, Debug, PartialEq)]
pub struct ListeningStats {
    pub period: Period,
    /// Time listened.
    pub seconds: i64,
    pub plays: i64,
    /// Different songs and different artists.
    pub songs: usize,
    pub artists: usize,
    /// By time listened; an artist featured on a song is credited with all of it.
    pub top_artists: Vec<StatArtist>,
    /// By plays, then by time listened.
    pub top_songs: Vec<StatSong>,
    /// Oldest first, every step of the period, including the empty ones.
    pub bars: Vec<Bar>,
    pub step: Step,
}

impl ListeningStats {
    /// When `period` began.
    pub fn start(period: Period, now: f64, calendar: &Calendar) -> f64 {
        let today = calendar.day(now);
        match period {
            Period::Today => calendar.midnight(today),
            Period::Week => calendar.midnight(today - 6),
            Period::Month => calendar.midnight(today - 29),
            Period::All => f64::NEG_INFINITY,
        }
    }

    /// `plays` in any order; those before the period are left out.
    pub fn new(all: &[Play], period: Period, now: f64, calendar: &Calendar) -> ListeningStats {
        let start = Self::start(period, now, calendar);
        let mut plays: Vec<&Play> = all.iter().filter(|play| play.played_at >= start).collect();
        // The newest play of a song names it, so a retitled song shows its current title.
        plays.sort_by(|a, b| b.played_at.total_cmp(&a.played_at));

        let mut seconds = 0;
        let mut songs: HashMap<&str, StatSong> = HashMap::new();
        let mut artists: HashMap<String, StatArtist> = HashMap::new();
        for play in &plays {
            seconds += play.listened_seconds;
            // URIs were stored only for artists that had one; unless every one did, there's no telling whose is whose.
            let aligned = play.artist_uris.len() == play.artists.len();
            songs
                .entry(play.uri.as_str())
                .and_modify(|song| {
                    song.plays += 1;
                    song.seconds += play.listened_seconds;
                })
                .or_insert_with(|| StatSong {
                    uri: play.uri.clone(),
                    name: play.name.clone(),
                    artists: play.artists.clone(),
                    artist_uris: if aligned { play.artist_uris.clone() } else { Vec::new() },
                    album: play.album.clone(),
                    cover: play.cover.clone(),
                    duration_ms: play.duration_ms,
                    plays: 1,
                    seconds: play.listened_seconds,
                });
            for (index, name) in play.artists.iter().enumerate() {
                let uri = aligned.then(|| play.artist_uris[index].clone());
                let key = uri.clone().unwrap_or_else(|| format!("name:{}", name.to_lowercase()));
                let artist = artists
                    .entry(key.clone())
                    .or_insert_with(|| StatArtist { id: key, name: name.clone(), uri, seconds: 0, plays: 0 });
                artist.seconds += play.listened_seconds;
                artist.plays += 1;
            }
        }
        let song_count = songs.len();
        let artist_count = artists.len();
        let mut top_artists: Vec<StatArtist> = artists.into_values().collect();
        top_artists.sort_by(|a, b| (b.seconds, b.plays).cmp(&(a.seconds, a.plays)).then_with(|| before(&a.name, &b.name, &a.id, &b.id)));
        top_artists.truncate(TOP_COUNT);
        let mut top_songs: Vec<StatSong> = songs.into_values().collect();
        top_songs.sort_by(|a, b| (b.plays, b.seconds).cmp(&(a.plays, a.seconds)).then_with(|| before(&a.name, &b.name, &a.uri, &b.uri)));
        top_songs.truncate(TOP_COUNT);

        let oldest = plays.last().map(|play| play.played_at);
        let (step, mut bars) = Self::bars(period, oldest, now, calendar);
        for play in &plays {
            // The last bar that starts at or before the play.
            let after = bars.partition_point(|bar| bar.start <= play.played_at);
            if after > 0 {
                bars[after - 1].seconds += play.listened_seconds;
                bars[after - 1].plays += 1;
            }
        }
        ListeningStats {
            period,
            seconds,
            plays: plays.len() as i64,
            songs: song_count,
            artists: artist_count,
            top_artists,
            top_songs,
            bars,
            step,
        }
    }

    /// The empty bars of a period. Today goes by the hour, a week and a month
    /// by the day. All time goes by the day while that is a month's worth at
    /// most (never fewer than seven, so a history begun today is a week with
    /// one day in it rather than a single bar), then by the week up to half a
    /// year, then by the month.
    fn bars(period: Period, oldest: Option<f64>, now: f64, calendar: &Calendar) -> (Step, Vec<Bar>) {
        let today = calendar.day(now);
        let days = |count: i64| (0..count).rev().map(|back| Bar::new(calendar.midnight(today - back))).collect::<Vec<_>>();
        match period {
            Period::Today => {
                // Counted from midnight in real hours, so a day the clocks change has 23 or 25.
                let (from, to) = (calendar.midnight(today), calendar.midnight(today + 1));
                let hours = ((to - from) / 3600.0).ceil() as i64;
                (Step::Hour, (0..hours).map(|hour| Bar::new(from + hour as f64 * 3600.0)).collect())
            }
            Period::Week => (Step::Day, days(7)),
            Period::Month => (Step::Day, days(30)),
            Period::All => {
                let first = calendar.day(oldest.unwrap_or(now).min(now));
                let span = today - first + 1;
                if span <= 31 {
                    return (Step::Day, days(span.max(7)));
                }
                let by_week = span <= 182;
                let mut day = if by_week { calendar.week_of(first) } else { Calendar::month_of(first) };
                let mut bars = Vec::new();
                while calendar.midnight(day) <= now {
                    bars.push(Bar::new(calendar.midnight(day)));
                    day = if by_week { day + 7 } else { Calendar::next_month(day) };
                }
                (if by_week { Step::Week } else { Step::Month }, bars)
            }
        }
    }
}

/// Ties go by name, so a list doesn't reshuffle between two looks at it.
fn before(a: &str, b: &str, id_a: &str, id_b: &str) -> Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| id_a.cmp(id_b))
}

/// Every period at once, so changing the period on the page is instant.
#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    periods: [ListeningStats; 4],
    /// When the oldest play kept was listened to: since when Tint has been counting.
    pub since: Option<f64>,
}

impl Summary {
    pub fn new(plays: &[Play], now: f64, calendar: &Calendar) -> Summary {
        Summary {
            periods: Period::ALL.map(|period| ListeningStats::new(plays, period, now, calendar)),
            since: plays.iter().map(|play| play.played_at).min_by(f64::total_cmp),
        }
    }

    pub fn get(&self, period: Period) -> &ListeningStats {
        &self.periods[Period::ALL.iter().position(|known| *known == period).unwrap_or(0)]
    }
}
