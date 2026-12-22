//! What was searched for before, the latest first: the songs, artists, albums and playlists
//! that were picked from what a search found, and the words of those nothing was picked from.
//!
//! What is found comes up while the words are still being typed, so most searches end with half
//! a word in the field and a press on a cover. What was looked for is that cover then, and not
//! the half word. Words are kept when Return was pressed on them, or when what they found was
//! left as it was.

use crate::model::{Card, Track};
use serde::{Deserialize, Serialize};

/// How many are kept: whole lines of the page in two columns, in three and in four.
const KEPT: usize = 24;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Past {
    Words(String),
    /// A playlist, an album or an artist.
    Card(Card),
    Song(Track),
}

impl Past {
    /// The same for what is the same search again.
    pub fn key(&self) -> String {
        match self {
            Past::Words(words) => format!("words:{}", words.to_lowercase()),
            Past::Card(card) => card.uri.clone(),
            Past::Song(track) => track.uri.clone(),
        }
    }

    /// Whether its names say all that `words` do: each of them is the beginning of one there.
    fn says(&self, words: &str) -> bool {
        let names = match self {
            Past::Words(words) => words.clone(),
            Past::Card(card) => format!("{} {}", card.title, card.subtitle.as_deref().unwrap_or_default()),
            Past::Song(track) => format!("{} {}", track.name, track.artist_line()),
        };
        let apart = |text: &str| -> Vec<String> {
            text.to_lowercase().split(|letter: char| !letter.is_alphanumeric()).filter(|part| !part.is_empty()).map(str::to_owned).collect()
        };
        let names = apart(&names);
        apart(words).iter().all(|word| names.iter().any(|name| name.starts_with(word)))
    }
}

/// Whether `text` begins with `start`, in capitals or not.
fn begins(text: &str, start: &str) -> bool {
    text.to_lowercase().starts_with(&start.to_lowercase())
}

#[derive(Default)]
pub struct History {
    past: Vec<Past>,
    /// The longest of the words that were typed since the field was last empty and that there was
    /// an answer for. They are taken back a letter at a time as well, and a pause on the way is a
    /// search of its own that nobody meant.
    words: String,
    /// Those have come to something: they are among `past`, or what was picked from what they found is.
    over: bool,
    revision: u64,
}

impl History {
    /// As it was kept.
    pub fn of(past: Vec<Past>) -> History {
        History { past, ..History::default() }
    }

    pub fn past(&self) -> &[Past] {
        &self.past
    }

    /// Another number whenever `past` is another list: when to keep it.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Puts `past` first, and takes it from where it was.
    fn note(&mut self, past: Past) {
        let key = past.key();
        self.past.retain(|known| known.key() != key);
        self.past.insert(0, past);
        self.past.truncate(KEPT);
        self.revision += 1;
    }

    /// What was typed is up, or why it couldn't be looked for.
    pub(super) fn answered(&mut self, words: &str) {
        if begins(&self.words, words) {
            return;
        }
        if !begins(words, &self.words) {
            self.leave();
        }
        (self.words, self.over) = (words.to_owned(), false);
    }

    /// The words are meant as they stand: Return was pressed on them, or they weren't typed.
    pub(super) fn enter(&mut self, words: &str) {
        if words.is_empty() {
            return;
        }
        if !begins(words, &self.words) && !begins(&self.words, words) {
            self.leave();
        }
        (self.words, self.over) = (words.to_owned(), true);
        self.note(Past::Words(words.to_owned()));
    }

    /// `past` was picked from what `words` found.
    pub(super) fn pick(&mut self, past: Past, words: &str) {
        self.over = true;
        // Return was pressed on them before: beside the name they are the beginning of they say nothing.
        if past.says(words) {
            let words = Past::Words(words.to_owned()).key();
            self.past.retain(|known| known.key() != words);
        }
        self.note(past);
    }

    /// What was found is left with nothing picked from it.
    pub(super) fn leave(&mut self) {
        if !self.over && !self.words.is_empty() {
            self.over = true;
            self.note(Past::Words(self.words.clone()));
        }
    }

    /// Nothing is typed any more.
    pub(super) fn emptied(&mut self) {
        self.leave();
        self.words.clear();
    }

    pub(super) fn forget(&mut self, key: &str) {
        self.past.retain(|known| known.key() != key);
        self.revision += 1;
    }

    pub(super) fn clear(&mut self) {
        self.past.clear();
        self.revision += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ArtistRef;

    fn artist(name: &str) -> Past {
        Past::Card(Card { uri: format!("spotify:artist:{name}"), title: name.into(), subtitle: None, art: Some("300 https://covers.test/one".into()) })
    }

    fn song(name: &str, by: &str) -> Past {
        Past::Song(Track {
            uri: format!("spotify:track:{name}"),
            name: name.into(),
            artists: vec![ArtistRef { name: by.into(), uri: None }],
            album: None,
            duration_ms: 200_000.0,
            explicit: false,
            art: None,
            playable: true,
        })
    }

    fn words(text: &str) -> Past {
        Past::Words(text.into())
    }

    /// Typed with a pause after each of them.
    fn typed(history: &mut History, texts: &[&str]) {
        for text in texts {
            if text.is_empty() { history.emptied() } else { history.answered(text) }
        }
    }

    #[test]
    fn what_was_picked_is_kept_and_not_the_letters_it_was_found_by() {
        let mut history = History::default();
        typed(&mut history, &["da", "daf"]);
        history.pick(artist("Daft Punk"), "daf");
        // Taken back slowly, none of what is left on the way is a search of its own.
        typed(&mut history, &["da", "d", ""]);
        assert_eq!(history.past(), [artist("Daft Punk")]);
        // Two of what one search found are both what was looked for.
        typed(&mut history, &["wave"]);
        history.pick(song("Waves", "Shore"), "wave");
        history.pick(song("In Waves", "Shore"), "wave");
        typed(&mut history, &["wav", ""]);
        assert_eq!(history.past(), [song("In Waves", "Shore"), song("Waves", "Shore"), artist("Daft Punk")]);
    }

    #[test]
    fn words_nothing_was_picked_from_are_kept_whole_once_they_are_left() {
        let mut history = History::default();
        typed(&mut history, &["lo", "lofi", "lofi bea", "lofi beats"]);
        assert_eq!(history.past(), [], "they are still being typed");
        typed(&mut history, &["lofi b", "lo", ""]);
        assert_eq!(history.past(), [words("lofi beats")]);
        // Typed over: what is in the field now doesn't go on from what was.
        typed(&mut history, &["rain", "jazz"]);
        assert_eq!(history.past(), [words("rain"), words("lofi beats")]);
        // Another page was opened, and the field left as it is.
        history.leave();
        history.leave();
        typed(&mut history, &["jaz", ""]);
        assert_eq!(history.past(), [words("jazz"), words("rain"), words("lofi beats")]);
    }

    #[test]
    fn entered_words_are_kept_at_once_and_give_way_to_a_name_that_says_the_same() {
        let mut history = History::default();
        history.enter("");
        history.enter("Punk daft");
        assert_eq!(history.past(), [words("Punk daft")]);
        typed(&mut history, &["Punk daft"]);
        history.pick(artist("Daft Punk"), "Punk daft");
        assert_eq!(history.past(), [artist("Daft Punk")]);
        // These say something the song's name doesn't.
        history.enter("workout");
        history.pick(song("Run", "Shore"), "workout");
        typed(&mut history, &[""]);
        assert_eq!(history.past(), [song("Run", "Shore"), words("workout"), artist("Daft Punk")]);
        // Return before the answer, over other words that had one.
        typed(&mut history, &["rain"]);
        history.enter("jazz");
        assert_eq!(history.past()[..2], [words("jazz"), words("rain")]);
    }

    #[test]
    fn the_same_again_comes_first_and_only_so_many_are_kept() {
        let mut history = History::default();
        history.enter("rain");
        history.pick(artist("Shore"), "");
        history.enter("RAIN");
        assert_eq!(history.past(), [words("RAIN"), artist("Shore")]);
        let before = history.revision();
        (0..KEPT).for_each(|index| history.enter(&format!("search {index}")));
        assert_eq!((history.past().len(), &history.past()[KEPT - 1]), (KEPT, &words("search 0")));
        history.forget(&words("search 0").key());
        assert_eq!((history.past().len(), history.past().contains(&words("search 0"))), (KEPT - 1, false));
        history.clear();
        assert!(history.past().is_empty() && history.revision() > before);
    }

    #[test]
    fn it_reads_back_what_was_kept_of_it() {
        let mut history = History::default();
        history.pick(artist("Daft Punk"), "");
        history.pick(song("Waves", "Shore"), "");
        history.enter("lofi \"beats\"");
        let kept = serde_json::to_string(history.past()).expect("plain data");
        let again = History::of(serde_json::from_str(&kept).expect("its own format"));
        assert_eq!(again.past(), history.past());
    }
}
