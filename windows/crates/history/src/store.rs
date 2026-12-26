use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;

use crate::play::Play;

/// Plays kept. At fifty songs a day that is over a year, and about 4 MB on disk.
pub const LIMIT: usize = 20_000;

/// What Tint has played, on this PC only: Spotify's own history holds fifty
/// songs and says nothing of how long each was listened to, and a mix can only
/// leave out what you've heard if something remembers it. One JSON line per
/// play, appended as songs play; a play that goes on is written again, and the
/// later line wins. A song writes a line or two (when it counts, and when it
/// is paused or left), never on a clock.
///
/// Every call may touch the file: call it off the interface's thread.
#[derive(Debug)]
pub struct History {
    file: Option<PathBuf>,
    /// Oldest first. Read from the file on first use.
    plays: Option<Vec<Play>>,
    handle: Option<File>,
}

impl History {
    /// Without a file, history lives for the run only (tests, a folder that can't be written).
    pub fn new(file: Option<PathBuf>) -> History {
        History { file, plays: None, handle: None }
    }

    /// Adds a play, or replaces the one of the same song and start with its newer length.
    pub fn record(&mut self, play: Play) {
        let all = self.loaded();
        if let Some(index) = all.iter().rposition(|known| known.uri == play.uri && known.played_at == play.played_at) {
            all[index] = play.clone();
        } else {
            all.push(play.clone());
        }
        self.append(&play);
    }

    /// Newest first, back to `since` (seconds since 1970).
    pub fn plays_since(&mut self, since: f64) -> Vec<Play> {
        self.loaded().iter().rev().take_while(|play| play.played_at >= since).cloned().collect()
    }

    /// Every play kept, newest first.
    pub fn plays(&mut self) -> Vec<Play> {
        self.plays_since(f64::NEG_INFINITY)
    }

    /// Every song ever played here, by URI.
    pub fn heard(&mut self) -> HashSet<String> {
        self.loaded().iter().map(|play| play.uri.clone()).collect()
    }

    pub fn clear(&mut self) {
        self.plays = Some(Vec::new());
        self.handle = None;
        if let Some(file) = &self.file {
            let _ = fs::remove_file(file);
        }
    }

    fn loaded(&mut self) -> &mut Vec<Play> {
        if self.plays.is_none() {
            let mut all: Vec<Play> = Vec::new();
            let mut lines = 0;
            if let Some(bytes) = self.file.as_ref().and_then(|file| fs::read(file).ok()) {
                let mut index: HashMap<(String, u64), usize> = HashMap::new();
                for line in bytes.split(|&byte| byte == b'\n').filter(|line| !line.is_empty()) {
                    lines += 1;
                    let Ok(play) = serde_json::from_slice::<Play>(line) else { continue };
                    let key = (play.uri.clone(), play.played_at.to_bits());
                    if let Some(&at) = index.get(&key) {
                        all[at] = play;
                    } else {
                        index.insert(key, all.len());
                        all.push(play);
                    }
                }
            }
            if all.len() > LIMIT {
                all.drain(..all.len() - LIMIT);
            }
            // Rewritten once it holds a good deal more lines than plays: updates and old plays past the limit.
            if lines > all.len() + all.len() / 4 + 64 {
                self.rewrite(&all);
            }
            self.plays = Some(all);
        }
        self.plays.as_mut().expect("loaded above")
    }

    fn append(&mut self, play: &Play) {
        let Some(file) = &self.file else { return };
        let Ok(mut line) = serde_json::to_vec(play) else { return };
        line.push(b'\n');
        if self.handle.is_none() {
            if let Some(folder) = file.parent() {
                let _ = fs::create_dir_all(folder);
            }
            self.handle = OpenOptions::new().create(true).read(true).append(true).open(file).ok();
            if self.handle.as_mut().is_some_and(is_torn) {
                line.insert(0, b'\n');
            }
        }
        if let Some(handle) = &mut self.handle {
            // One write of the whole line, so a crash leaves at most one damaged line.
            if handle.write_all(&line).is_err() {
                // Part of it may be there. The next play looks before it writes.
                self.handle = None;
            }
        }
    }

    /// Written beside the file and moved over it, so a crash leaves the old one whole.
    fn rewrite(&mut self, all: &[Play]) {
        let Some(file) = &self.file else { return };
        let mut bytes = Vec::with_capacity(all.len() * 200);
        for play in all {
            if let Ok(line) = serde_json::to_vec(play) {
                bytes.extend_from_slice(&line);
                bytes.push(b'\n');
            }
        }
        self.handle = None;
        let fresh = file.with_extension("jsonl.new");
        if fs::write(&fresh, &bytes).is_ok() {
            let _ = fs::rename(&fresh, file);
        }
    }
}

/// The file ends in the middle of a line, which the next one would be glued to
/// and lost with.
fn is_torn(file: &mut File) -> bool {
    let mut last = [0];
    file.seek(SeekFrom::End(-1)).is_ok() && file.read_exact(&mut last).is_ok() && last != *b"\n"
}

#[cfg(test)]
mod tests {
    //! HistoryTests.storeChecks.
    use super::*;

    fn play(id: &str, at: f64, seconds: i64) -> Play {
        Play {
            uri: format!("spotify:track:{id}"),
            name: format!("Song {id}"),
            artists: vec!["Artist".into()],
            artist_uris: vec!["spotify:artist:a".into()],
            album: Some("Album".into()),
            cover: Some(format!("https://i.scdn.co/image/{id}")),
            duration_ms: 200_000,
            played_at: 1_800_000_000.0 + at,
            listened_seconds: seconds,
        }
    }

    #[test]
    fn the_file() {
        let folder = std::env::temp_dir().join(format!("tint-history-{}", std::process::id()));
        let file = folder.join("deep/plays.jsonl");
        let _ = fs::remove_dir_all(&folder);
        let start = 1_800_000_000.0;

        let mut history = History::new(Some(file.clone()));
        history.record(play("a", 0.0, 31));
        history.record(play("a", 0.0, 180));
        history.record(play("b", 300.0, 60));
        history.record(play("a", 600.0, 60));
        let plays = history.plays();
        assert_eq!(plays.iter().map(|play| play.uri.as_str()).collect::<Vec<_>>(), ["spotify:track:a", "spotify:track:b", "spotify:track:a"]);
        assert_eq!(plays.last().unwrap().listened_seconds, 180, "a play that went on must replace its earlier self");
        assert_eq!(history.plays_since(start + 200.0).len(), 2, "plays since a moment must leave out the earlier ones");
        assert_eq!(history.heard(), HashSet::from(["spotify:track:a".to_owned(), "spotify:track:b".to_owned()]));

        // A new launch reads the same history from the file.
        let mut history = History::new(Some(file.clone()));
        let plays = history.plays();
        assert_eq!(plays.len(), 3, "the history must survive a restart");
        assert_eq!(plays.last().unwrap().listened_seconds, 180);
        assert_eq!(plays.last().unwrap().cover.as_deref(), Some("https://i.scdn.co/image/a"));
        assert_eq!(plays[0].played_at, start + 600.0, "dates must come back exact");

        // Past the limit the oldest go, and the file is rewritten without them.
        for i in 0..LIMIT + 500 {
            history.record(play(&format!("n{i}"), 1000.0 + i as f64, 60));
        }
        let mut history = History::new(Some(file.clone()));
        let kept = history.plays();
        assert_eq!(kept.len(), LIMIT, "only the newest plays up to the limit are kept");
        assert_eq!(kept[0].uri, format!("spotify:track:n{}", LIMIT + 499));
        assert!(!kept.iter().any(|play| play.uri == "spotify:track:b"));

        // A song left playing is written again and again; once the file holds a
        // quarter more lines than plays, the next launch writes it out clean.
        for seconds in 31..6000 {
            history.record(play("z", 90_000.0, seconds));
        }
        let mut history = History::new(Some(file.clone()));
        let last = history.plays().into_iter().next().unwrap();
        let lines = fs::read_to_string(&file).unwrap().lines().count();
        assert!(lines <= LIMIT, "a file grown well past its plays must be rewritten ({lines} lines)");
        assert_eq!((last.uri.as_str(), last.listened_seconds), ("spotify:track:z", 5999), "the rewrite must keep each play's last word");

        // A damaged line costs that play and no other.
        OpenOptions::new().append(true).open(&file).unwrap().write_all(b"{ not a play\n").unwrap();
        let mut history = History::new(Some(file.clone()));
        history.record(play("y", 90_100.0, 60));
        let after = history.plays();
        assert_eq!(after[0].uri, "spotify:track:y");
        assert_eq!(after[1].uri, "spotify:track:z", "a damaged line must cost only itself");

        // So does one that was cut short, as by a full disk.
        OpenOptions::new().append(true).open(&file).unwrap().write_all(b"{\"uri\":\"spotify:tr").unwrap();
        let mut history = History::new(Some(file.clone()));
        history.record(play("x", 90_200.0, 60));
        let mut history = History::new(Some(file.clone()));
        assert_eq!(history.plays()[0].uri, "spotify:track:x", "the play after half a line must not be lost with it");

        history.clear();
        assert!(History::new(Some(file.clone())).plays().is_empty(), "a cleared history must stay empty");
        let mut memory = History::new(None);
        memory.record(play("m", 0.0, 60));
        assert_eq!(memory.plays().len(), 1, "without a file the history still holds for the run");
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn reads_the_macs_lines() {
        // A line as the Mac's JSONEncoder writes it (dates as seconds since 1970, nil left out).
        let line = br#"{"uri":"spotify:track:x","name":"N","artists":["A"],"artistURIs":["spotify:artist:a"],"durationMs":1000,"playedAt":1800000000.5,"listenedSeconds":31}"#;
        let play: Play = serde_json::from_slice(line).unwrap();
        assert_eq!((play.played_at, play.album, play.listened_seconds), (1_800_000_000.5, None, 31));
    }
}
