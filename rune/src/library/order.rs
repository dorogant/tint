//! A list as the listener looks through it: in another order than its own, or
//! only the songs that hold what they typed (`TrackSort` and `ShownTracks` on the
//! Mac). The list itself is never touched, so a row keeps its identity.

use crate::model::{Collection, Entry};
use rune::TextEdit;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    /// As the service lists it.
    #[default]
    Custom,
    Title,
    Artist,
    Album,
    /// The latest first.
    Added,
    /// The shortest first.
    Duration,
}

impl Sort {
    pub const ALL: [Sort; 6] = [Sort::Custom, Sort::Title, Sort::Artist, Sort::Album, Sort::Added, Sort::Duration];

    pub fn label(self) -> &'static str {
        match self {
            Sort::Custom => "Custom order",
            Sort::Title => "Title",
            Sort::Artist => "Artist",
            Sort::Album => "Album",
            Sort::Added => "Date added",
            Sort::Duration => "Duration",
        }
    }

    /// Where in `entries` each row is. Equal rows keep the order they had.
    fn order(self, entries: &[Entry]) -> Vec<usize> {
        let mut rows: Vec<usize> = (0..entries.len()).collect();
        let by = |rows: &mut Vec<usize>, name: &dyn Fn(&Entry) -> String| {
            // Made once a row, not once a comparison.
            let names: Vec<String> = entries.iter().map(name).collect();
            rows.sort_by(|a, b| natural(&names[*a], &names[*b]));
        };
        match self {
            Sort::Custom => {}
            Sort::Title => by(&mut rows, &|entry| entry.track.name.clone()),
            Sort::Artist => by(&mut rows, &|entry| entry.track.artist_line()),
            Sort::Album => by(&mut rows, &|entry| entry.track.album.as_ref().map_or_else(String::new, |album| album.name.clone())),
            Sort::Added => rows.sort_by_key(|row| std::cmp::Reverse(entries[*row].added)),
            Sort::Duration => rows.sort_by(|a, b| entries[*a].track.duration_ms.total_cmp(&entries[*b].track.duration_ms)),
        }
        rows
    }
}

/// A Latin letter without its accent; any other letter as it is.
fn bare(letter: char) -> char {
    match letter {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'è'..='ë' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
        'ğ' => 'g',
        'ì'..='ï' | 'ī' | 'į' | 'ı' => 'i',
        'ł' => 'l',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ő' => 'o',
        'ř' => 'r',
        'ś' | 'ş' | 'š' | 'ș' => 's',
        'ţ' | 'ť' | 'ț' => 't',
        'ù'..='ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    }
}

/// A letter's place in its alphabet. Unicode keeps the Ukrainian letters Russian
/// has not got after я, where nobody looks for them.
fn place(letter: char) -> (u32, u8) {
    let letter = letter.to_lowercase().next().unwrap_or(letter);
    match letter {
        'ґ' => ('г' as u32, 1),
        'ё' => ('е' as u32, 1),
        'є' => ('е' as u32, 2),
        'і' => ('и' as u32, 1),
        'ї' => ('и' as u32, 2),
        letter => (bare(letter) as u32, 0),
    }
}

/// Names in the order a person expects: capitals and accents don't matter, and a
/// run of digits counts as its number, so "Track 2" comes before "Track 10".
pub(crate) fn natural(first: &str, second: &str) -> Ordering {
    let (mut a, mut b) = (first, second);
    loop {
        let (Some(x), Some(y)) = (a.chars().next(), b.chars().next()) else {
            return a.len().cmp(&b.len()).then_with(|| first.cmp(second));
        };
        let order = if x.is_ascii_digit() && y.is_ascii_digit() {
            let ((number_a, rest_a), (number_b, rest_b)) = (number(a), number(b));
            (a, b) = (rest_a, rest_b);
            // With no zeros in front, the longer number is the larger.
            number_a.len().cmp(&number_b.len()).then_with(|| number_a.cmp(number_b))
        } else {
            (a, b) = (&a[x.len_utf8()..], &b[y.len_utf8()..]);
            place(x).cmp(&place(y))
        };
        if order != Ordering::Equal {
            return order;
        }
    }
}

/// The number `text` begins with, without the zeros in front, and what follows it.
fn number(text: &str) -> (&str, &str) {
    let end = text.find(|letter: char| !letter.is_ascii_digit()).unwrap_or(text.len());
    (text[..end].trim_start_matches('0'), &text[end..])
}

/// `text` as it is compared with what was typed: "beyonce" finds "Beyoncé".
pub(crate) fn plain(text: &str) -> String {
    text.trim().chars().flat_map(char::to_lowercase).map(bare).collect()
}

fn holds(entry: &Entry, wanted: &str) -> bool {
    let has = |text: &str| plain(text).contains(wanted);
    has(&entry.track.name) || has(&entry.track.artist_line()) || entry.track.album.as_ref().is_some_and(|album| has(&album.name))
}

/// How one page's list is looked through. Kept while other pages are visited, so
/// going back finds the list as it was left.
#[derive(Default)]
pub(crate) struct Look {
    pub find: TextEdit,
    pub sort: Sort,
    /// Every song that has loaded is shown, on a page that opens with the first few.
    pub all: bool,
    worked_out: RefCell<Option<Order>>,
}

struct Order {
    /// What it was worked out from: the list's `revision` and length, and the two settings.
    list: (u64, usize),
    wanted: String,
    sort: Sort,
    rows: Rc<[usize]>,
}

impl Look {
    /// The list is as its service keeps it: nothing typed and no other order.
    pub fn is_plain(&self) -> bool {
        self.sort == Sort::Custom && self.find.text.trim().is_empty()
    }

    /// Where in `entries` each row in view is, or None when the rows are the
    /// entries. Worked out again only when the list or a setting has changed:
    /// a page is built far more often than that, and sorting thousands of songs
    /// takes milliseconds.
    pub fn rows(&self, collection: &Collection) -> Option<Rc<[usize]>> {
        if self.is_plain() {
            return None;
        }
        let entries = &collection.entries;
        let list = (collection.revision, entries.len());
        let mut worked_out = self.worked_out.borrow_mut();
        let wanted = plain(&self.find.text);
        if let Some(known) = worked_out.as_ref().filter(|known| known.list == list && known.sort == self.sort && known.wanted == wanted) {
            return Some(known.rows.clone());
        }
        let mut rows = self.sort.order(entries);
        if !wanted.is_empty() {
            rows.retain(|row| holds(&entries[*row], &wanted));
        }
        let rows: Rc<[usize]> = rows.into();
        *worked_out = Some(Order { list, wanted, sort: self.sort, rows: rows.clone() });
        Some(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AlbumRef, ArtistRef, CollectionKind, Track};

    fn entry(id: u64, name: &str, artist: &str, album: &str, seconds: f64, added: Option<i64>) -> Entry {
        let track = Track {
            uri: format!("spotify:track:{id}"),
            name: name.into(),
            artists: vec![ArtistRef { name: artist.into(), uri: None }],
            album: Some(AlbumRef { name: album.into(), uri: None }),
            duration_ms: seconds * 1000.0,
            explicit: false,
            art: None,
            playable: true,
        };
        Entry { added, ..Entry::new(id, track) }
    }

    fn list() -> Collection {
        let entries = vec![
            entry(1, "Track 10", "Björk", "Homogenic", 300.0, Some(20)),
            entry(2, "track 2", "Air", "Moon Safari", 200.0, None),
            entry(3, "Écoute", "Zaz", "Paris", 250.0, Some(30)),
            entry(4, "Track 2", "beach house", "Bloom", 100.0, Some(10)),
        ];
        Collection { entries, revision: 1, ..Collection::new("list", CollectionKind::Playlist, "List") }
    }

    fn look(find: &str, sort: Sort) -> Look {
        Look { find: TextEdit::new(find), sort, ..Look::default() }
    }

    #[test]
    fn each_order_puts_the_songs_as_a_person_would() {
        let list = list();
        let order = |sort| look("", sort).rows(&list).map(|rows| rows.iter().map(|row| list.entries[*row].id).collect::<Vec<_>>());
        assert_eq!(order(Sort::Custom), None, "the list as it is needs no order of its own");
        // Accents and capitals don't count, and 2 comes before 10. Equal titles go by what is left: the capital first.
        assert_eq!(order(Sort::Title).unwrap(), [3, 4, 2, 1]);
        assert_eq!(order(Sort::Artist).unwrap(), [2, 4, 1, 3]);
        assert_eq!(order(Sort::Album).unwrap(), [4, 1, 2, 3]);
        // The latest first, and what has no date after all that have.
        assert_eq!(order(Sort::Added).unwrap(), [3, 1, 4, 2]);
        assert_eq!(order(Sort::Duration).unwrap(), [4, 2, 3, 1]);
    }

    #[test]
    fn a_song_is_found_by_its_title_its_artists_or_its_album() {
        let list = list();
        let found = |find: &str| look(find, Sort::Custom).rows(&list).map(|rows| rows.to_vec());
        assert_eq!(found("TRACK"), Some(vec![0, 1, 3]));
        assert_eq!(found("bjork"), Some(vec![0]), "without the accent");
        assert_eq!(found(" paris "), Some(vec![2]));
        assert_eq!(found("nothing like it"), Some(vec![]));
        assert_eq!(found("   "), None, "spaces look for nothing");
        // Both at once: what is found, in the order asked for.
        assert_eq!(look("track", Sort::Duration).rows(&list).unwrap().to_vec(), [3, 1, 0]);
    }

    #[test]
    fn the_order_is_worked_out_again_when_the_list_changes() {
        let mut list = list();
        let look = look("", Sort::Duration);
        let before = look.rows(&list).unwrap();
        assert!(Rc::ptr_eq(&before, &look.rows(&list).unwrap()), "the same list costs nothing the second time");
        list.entries.swap(0, 3);
        list.revision += 1;
        assert_eq!(look.rows(&list).unwrap().to_vec(), [0, 1, 2, 3]);
    }

    /// і, ї, є and ґ stand in Unicode after я. A listener looks for them where the alphabet has them.
    #[test]
    fn ukrainian_names_are_in_the_order_of_the_alphabet() {
        let mut names = ["Яблуко", "Їжак", "Ґанок", "Єдність", "Йод", "Іскра", "Гора", "Дім", "Евкаліпт", "Ирій", "Жито"];
        names.sort_by(|a, b| natural(a, b));
        assert_eq!(names, ["Гора", "Ґанок", "Дім", "Евкаліпт", "Єдність", "Жито", "Ирій", "Іскра", "Їжак", "Йод", "Яблуко"]);
    }
}
