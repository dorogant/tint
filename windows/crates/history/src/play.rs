use serde::{Deserialize, Serialize};

/// One song listened to in Tint: enough to show it again, count it, and start
/// a mix from it without asking Spotify. Written with the Mac's names, so a
/// history file reads the same on both.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Play {
    pub uri: String,
    pub name: String,
    pub artists: Vec<String>,
    /// Only the artists that had one: unless there are as many as `artists`,
    /// there's no telling whose is whose.
    #[serde(rename = "artistURIs", default)]
    pub artist_uris: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    #[serde(rename = "durationMs", default)]
    pub duration_ms: i64,
    /// When it started, in seconds since 1970. With `uri`, what tells one play
    /// from another.
    #[serde(rename = "playedAt")]
    pub played_at: f64,
    #[serde(rename = "listenedSeconds")]
    pub listened_seconds: i64,
}

/// An artist as the player names them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credit {
    pub name: String,
    pub uri: Option<String>,
}

/// The song the player has loaded, as the tracker needs it.
#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    pub uri: String,
    pub name: String,
    pub artists: Vec<Credit>,
    pub album: Option<String>,
    pub cover: Option<String>,
    pub duration_ms: f64,
}

/// Decides when a song counts as listened to and for how long. A song counts
/// after thirty seconds of it, or half of it if it's shorter than a minute, so
/// skipping through a list leaves no trace. On repeat, each time through is a
/// play of its own. Fed every change of song and of playing; time only runs
/// while playing.
#[derive(Debug, Default)]
pub struct Tracker {
    song: Option<Song>,
    started_at: f64,
    listened: f64,
    playing_since: Option<f64>,
    /// Seconds in the last play handed out for this song, to hand out a longer one later.
    reported: i64,
}

impl Tracker {
    /// The play to store now, if any: a song that has just counted, or one that
    /// counted before and has gone on since (the same `played_at`, more seconds).
    pub fn update(&mut self, song: Option<&Song>, playing: bool, now: f64) -> Option<Play> {
        if let Some(since) = self.playing_since {
            self.listened += (now - since).max(0.0);
        }
        // Played through and still on: what is over is of the next time.
        let over = self.left().filter(|left| *left <= 0.0).map(|left| -left);
        self.listened -= over.unwrap_or(0.0);
        let result = self.play();
        let same = song.map(|song| song.uri.as_str()) == self.song.as_ref().map(|song| song.uri.as_str());
        if !same || over.is_some() {
            self.song = song.cloned();
            self.listened = over.filter(|_| same).unwrap_or(0.0);
            self.started_at = now - self.listened;
            self.reported = 0;
        } else if result.is_some() {
            self.reported = self.listened as i64;
        }
        self.playing_since = if playing && self.song.is_some() { Some(now) } else { None };
        result
    }

    /// Seconds of playing until `update` has something new to say of the current
    /// song: it counts, and then it has been played through. `None` with nothing
    /// playing, and once a song of unknown length has counted.
    pub fn until_counted(&self) -> Option<f64> {
        let song = self.song.as_ref()?;
        self.playing_since?;
        if self.reported == 0 { Some((Self::threshold(song) - self.listened).max(0.0)) } else { self.left().map(|left| left.max(0.0)) }
    }

    /// Seconds of the song that are still to be listened to.
    fn left(&self) -> Option<f64> {
        let length = self.song.as_ref()?.duration_ms / 1000.0;
        (length > 0.0).then_some(length - self.listened)
    }

    fn play(&self) -> Option<Play> {
        let song = self.song.as_ref()?;
        if self.listened < Self::threshold(song) || self.listened as i64 <= self.reported {
            return None;
        }
        Some(Play {
            uri: song.uri.clone(),
            name: song.name.clone(),
            artists: song.artists.iter().map(|artist| artist.name.clone()).collect(),
            artist_uris: song.artists.iter().filter_map(|artist| artist.uri.clone()).collect(),
            album: song.album.clone(),
            cover: song.cover.clone(),
            duration_ms: song.duration_ms as i64,
            played_at: self.started_at,
            listened_seconds: self.listened as i64,
        })
    }

    pub fn threshold(song: &Song) -> f64 {
        if song.duration_ms > 0.0 { (song.duration_ms / 2000.0).min(30.0) } else { 30.0 }
    }
}

#[cfg(test)]
mod tests {
    //! HistoryTests.trackerChecks.
    use super::*;

    fn song(id: &str, seconds: f64) -> Song {
        Song {
            uri: format!("spotify:track:{id}"),
            name: format!("Song {id}"),
            artists: vec![Credit { name: "Artist".into(), uri: Some("spotify:artist:a".into()) }],
            album: Some("Album".into()),
            cover: None,
            duration_ms: seconds * 1000.0,
        }
    }

    #[test]
    fn what_counts_as_a_play() {
        let start = 1_800_000_000.0;
        let at = |seconds: f64| start + seconds;
        let mut tracker = Tracker::default();
        assert!(tracker.update(Some(&song("a", 200.0)), true, at(0.0)).is_none(), "a song that has just started isn't a play");
        assert_eq!(tracker.until_counted(), Some(30.0), "a long song counts after thirty seconds");
        assert!(tracker.update(Some(&song("a", 200.0)), true, at(10.0)).is_none(), "ten seconds aren't a play");
        assert!(tracker.update(Some(&song("b", 200.0)), true, at(12.0)).is_none(), "a song skipped after twelve seconds must leave no play");
        let counted = tracker.update(Some(&song("b", 200.0)), true, at(43.0)).expect("a play");
        assert_eq!((counted.uri.as_str(), counted.listened_seconds, counted.played_at), ("spotify:track:b", 31, at(12.0)));
        assert_eq!(tracker.until_counted(), Some(169.0), "then its end is waited for");
        assert!(tracker.update(Some(&song("b", 200.0)), true, at(43.5)).is_none(), "the same second isn't stored twice");
        let paused = tracker.update(Some(&song("b", 200.0)), false, at(60.0)).expect("the play so far");
        assert_eq!((paused.listened_seconds, paused.played_at), (48, at(12.0)), "a pause must store the play so far");
        assert!(tracker.update(Some(&song("b", 200.0)), true, at(120.0)).is_none(), "time paused isn't listened");
        let finished = tracker.update(Some(&song("c", 40.0)), true, at(180.0)).expect("the last song closed");
        assert_eq!((finished.uri.as_str(), finished.listened_seconds, finished.played_at), ("spotify:track:b", 108, at(12.0)));
        assert_eq!(tracker.until_counted(), Some(20.0), "a forty-second song counts at half");
        let short = tracker.update(None, false, at(201.0)).expect("a short song counts");
        assert_eq!((short.uri.as_str(), short.listened_seconds), ("spotify:track:c", 21));
        assert!(tracker.update(None, false, at(500.0)).is_none() && tracker.until_counted().is_none(), "nothing playing is nothing to store");
    }

    #[test]
    fn a_song_on_repeat_is_a_play_each_time_through() {
        let start = 1_800_000_000.0;
        let song = song("a", 200.0);
        let mut tracker = Tracker::default();
        let (mut now, mut plays) = (0.0, Vec::new());
        // Told when it says something is due, as the apps do it, for eleven minutes.
        while now < 660.0 {
            plays.extend(tracker.update(Some(&song), true, start + now).map(|play| (play.played_at - start, play.listened_seconds)));
            now += tracker.until_counted().unwrap_or(1000.0).max(1.0);
        }
        plays.extend(tracker.update(None, false, start + 660.0).map(|play| (play.played_at - start, play.listened_seconds)));
        assert_eq!(plays, [(0.0, 30), (0.0, 200), (200.0, 30), (200.0, 200), (400.0, 30), (400.0, 200), (600.0, 30), (600.0, 60)]);

        // The moment between two songs is no time through of the first.
        let mut tracker = Tracker::default();
        tracker.update(Some(&song), true, start);
        assert_eq!(tracker.update(None, false, start + 201.5).map(|play| play.listened_seconds), Some(200));
        assert!(tracker.update(Some(&song), true, start + 202.0).is_none());
    }
}
