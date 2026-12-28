//! The interface's words in the listener's language.
//!
//! English is the key, as in the Mac app, and the Mac's own Ukrainian file is
//! the table: a sentence both apps say is translated once. What only this
//! interface says, or says better, is in `words/*.uk.strings`, whose lines take
//! the place of the Mac's. A sentence in none of them is shown as it is: a name,
//! or words another program sent.

use crate::settings::Language;
use rune::Direction;
use rune::text::first_strong_char;
use std::borrow::Cow;
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::OnceLock;

/// In the Mac app's format: `"English" = "Ukrainian";`, one to a line.
const TABLES: &[&str] = &[
    include_str!("../../Support/Localizations/uk.lproj/Localizable.strings"),
    include_str!("words/interface.uk.strings"),
    include_str!("words/look.uk.strings"),
    include_str!("words/looks.uk.strings"),
    include_str!("words/host.uk.strings"),
    include_str!("words/menus.uk.strings"),
    include_str!("words/youtube.uk.strings"),
    include_str!("words/welcome.uk.strings"),
    include_str!("words/updates.uk.strings"),
    include_str!("words/equalizer.uk.strings"),
    include_str!("words/behind.uk.strings"),
];

thread_local! {
    /// What the window speaks. Set at the start of every view build, like the
    /// accent, so no view has to be handed it.
    static UKRAINIAN: Cell<bool> = const { Cell::new(false) };
}

/// `system` is the computer's languages, the one it prefers first. True when
/// the window spoke another before.
pub(crate) fn speak(language: Language, system: &[String]) -> bool {
    let is = |tag: &str, language: &str| tag.split(['-', '_']).next().is_some_and(|first| first.eq_ignore_ascii_case(language));
    let ukrainian = match language {
        Language::English => false,
        Language::Ukrainian => true,
        Language::System => system.iter().find(|tag| is(tag, "uk") || is(tag, "en")).is_some_and(|tag| is(tag, "uk")),
    };
    UKRAINIAN.replace(ukrainian) != ukrainian
}

fn table() -> &'static HashMap<String, String> {
    static TABLE: OnceLock<HashMap<String, String>> = OnceLock::new();
    TABLE.get_or_init(|| TABLES.iter().flat_map(|file| file.lines()).filter_map(entry).collect())
}

/// `"key" = "value";`. Anything else is a comment or a blank line.
fn entry(line: &str) -> Option<(String, String)> {
    let (key, rest) = quoted(line.trim_start())?;
    let (value, _) = quoted(rest.trim_start().strip_prefix('=')?.trim_start())?;
    Some((key, value))
}

/// The text of the quoted string `text` begins with, and what follows it.
fn quoted(text: &str) -> Option<(String, &str)> {
    let mut words = String::new();
    let mut rest = text.strip_prefix('"')?.char_indices();
    while let Some((at, letter)) = rest.next() {
        match letter {
            '"' => return Some((words, &text[at + 2..])),
            '\\' => match rest.next()?.1 {
                'n' => words.push('\n'),
                other => words.push(other),
            },
            other => words.push(other),
        }
    }
    None
}

/// The sentence in the window's language.
pub fn t(english: &str) -> &str {
    if !UKRAINIAN.get() {
        return english;
    }
    let found = table().get(english);
    #[cfg(test)]
    if found.is_none() {
        MISSED.with_borrow_mut(|missed| missed.insert(english.to_owned()));
    }
    found.map_or(english, String::as_str)
}

/// A sentence in Ukrainian whatever the window speaks, on any thread.
pub(crate) fn in_ukrainian(english: &str) -> Option<String> {
    table().get(english).cloned()
}

#[cfg(test)]
thread_local! {
    static MISSED: std::cell::RefCell<std::collections::BTreeSet<String>> = Default::default();
}

/// Runs `work` in Ukrainian and gives back the sentences it asked for that no
/// table has. For a test over a whole view, whose sentences reach `t` through
/// the form's helpers and so are not next to it in the source.
#[cfg(test)]
pub(crate) fn untranslated(work: impl FnOnce()) -> Vec<String> {
    MISSED.with_borrow_mut(|missed| missed.clear());
    speak(Language::Ukrainian, &[]);
    work();
    speak(Language::English, &[]);
    MISSED.with_borrow_mut(std::mem::take).into_iter().collect()
}

/// `words` as they go among others. A name in Arabic or Hebrew had all of its line read from the right with it: the
/// figures behind it changed places ("songs · 50 min 13"), and a title stood at the far end of its page. Between these
/// two marks, which nobody sees, it is read its own way and the line keeps to the window's.
pub(crate) fn apart(words: &str) -> Cow<'_, str> {
    match first_strong_char(words, false) {
        Some(Direction::Rtl) => format!("\u{2068}{words}\u{2069}").into(),
        _ => words.into(),
    }
}

/// A sentence with places in it (`%@`, `%lld`, or `%2$@` for the second part
/// wherever it stands), in the window's language, filled in.
pub fn fill(english: &str, parts: &[&str]) -> String {
    let mut filled = String::new();
    let mut rest = t(english);
    let mut next = 0;
    while let Some(at) = rest.find('%') {
        filled.push_str(&rest[..at]);
        let place = &rest[at + 1..];
        let numbered = place.split_once('$').and_then(|(number, after)| Some((number.parse::<usize>().ok()? - 1, after)));
        let (index, kind) = numbered.unwrap_or((next, place));
        match kind.strip_prefix('@').or_else(|| kind.strip_prefix("lld")) {
            Some(after) => {
                filled.push_str(&apart(parts.get(index).copied().unwrap_or_default()));
                next += 1;
                rest = after;
            }
            None => {
                filled.push('%');
                rest = place;
            }
        }
    }
    filled + rest
}

/// What the backend says went wrong, in the window's language. It comes as a
/// finished message with its numbers in place, sometimes two sentences in a row,
/// so it is looked up whole, then with the numbers taken out, then by sentence.
/// Words that came from another program are shown as they are.
pub(crate) fn relay(message: &str) -> String {
    if !UKRAINIAN.get() {
        return message.to_owned();
    }
    let ends = message.match_indices(". ").map(|(at, _)| message.split_at(at + 1));
    let known = |(first, rest): (&str, &str)| looked_up(first).map(|first| format!("{first} {}", relay(rest.trim_start())));
    looked_up(message).or_else(|| ends.into_iter().find_map(known)).unwrap_or_else(|| message.to_owned())
}

/// A finished message in the table, as it is or with its numbers taken out.
fn looked_up(message: &str) -> Option<String> {
    if let Some(known) = table().get(message) {
        return Some(known.clone());
    }
    let digit = |letter: char| letter.is_ascii_digit();
    let numbers: Vec<&str> = message.split(|letter| !digit(letter)).filter(|number| !number.is_empty()).collect();
    if !numbers.is_empty() {
        let sentence = numbers.iter().fold((String::new(), message), |(said, rest), number| {
            let at = rest.find(number).unwrap_or_default();
            (said + &rest[..at] + "%lld", &rest[at + number.len()..])
        });
        let sentence = sentence.0 + sentence.1;
        if table().contains_key(&sentence) {
            return Some(fill(&sentence, &numbers));
        }
    }
    None
}

/// The window speaks Ukrainian: for what is built from a language's own rules
/// and not looked up, dates above all.
pub fn ukrainian() -> bool {
    UKRAINIAN.get()
}

/// A length of listening: "3 hr 12 min", "48 min", and seconds under a minute,
/// so a first song isn't "0 min".
pub fn length(seconds: i64) -> String {
    let part = |number: i64| number.to_string();
    if seconds >= 3600 {
        fill("%lld hr %lld min", &[&part(seconds / 3600), &part(seconds % 3600 / 60)])
    } else if seconds >= 60 || seconds == 0 {
        fill("%lld min", &[&part(seconds / 60)])
    } else {
        fill("%lld s", &[&part(seconds)])
    }
}

/// A number with each language's own decimal mark: "4.5" in English, "4,5" in Ukrainian.
pub(crate) fn decimal(number: String) -> String {
    if UKRAINIAN.get() { number.replace('.', ",") } else { number }
}

/// A count with its thousands told apart: "1,204" in English, "1 204" in Ukrainian.
pub fn number(count: i64) -> String {
    let digits = count.to_string();
    let first = digits.len() % 3;
    let mut said = String::new();
    for (index, digit) in digits.char_indices() {
        if index > 0 && index % 3 == first {
            said.push(if UKRAINIAN.get() { '\u{a0}' } else { ',' });
        }
        said.push(digit);
    }
    said
}

/// "3 songs", by each language's own rule: `[one, many]` in English, and in
/// Ukrainian the forms for 1, 2 to 4, and the rest.
pub fn count(of: u64, english: [&str; 2], ukrainian: [&str; 3]) -> String {
    let word = if !UKRAINIAN.get() {
        english[usize::from(of != 1)]
    } else {
        match (of % 10, of % 100) {
            (_, 11..=14) => ukrainian[2],
            (1, _) => ukrainian[0],
            (2..=4, _) => ukrainian[1],
            _ => ukrainian[2],
        }
    };
    format!("{} {word}", number(of as i64))
}

pub fn songs(number: u64) -> String {
    count(number, ["song", "songs"], ["пісня", "пісні", "пісень"])
}

pub fn releases(number: u64) -> String {
    count(number, ["release", "releases"], ["реліз", "релізи", "релізів"])
}

pub fn albums(number: u64) -> String {
    count(number, ["album", "albums"], ["альбом", "альбоми", "альбомів"])
}

pub fn artists(number: u64) -> String {
    count(number, ["artist", "artists"], ["виконавець", "виконавці", "виконавців"])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn in_ukrainian<T>(work: impl FnOnce() -> T) -> T {
        speak(Language::Ukrainian, &[]);
        let done = work();
        speak(Language::English, &[]);
        done
    }

    #[test]
    fn the_language_is_the_one_chosen_or_the_first_of_the_computers_that_there_is() {
        let speaks = |language, system: &[&str]| {
            speak(language, &system.iter().map(|tag| (*tag).to_owned()).collect::<Vec<_>>());
            t("Queue") != "Queue"
        };
        assert!(speaks(Language::System, &["uk-UA", "en-US"]));
        assert!(speaks(Language::System, &["pl-PL", "uk", "en"]));
        assert!(!speaks(Language::System, &["en-UA", "uk-UA"]));
        assert!(!speaks(Language::System, &["pl-PL"]));
        assert!(speaks(Language::Ukrainian, &["en-US"]));
        assert!(!speaks(Language::English, &["uk-UA"]));
    }

    #[test]
    fn places_are_filled_in_the_order_the_language_wants() {
        assert_eq!(fill("%@ · from genre: %@", &["Rock", "indie"]), "Rock · from genre: indie");
        in_ukrainian(|| {
            assert_eq!(fill("%@ · from genre: %@", &["Rock", "indie"]), "Rock · за жанром: indie");
            assert_eq!(fill("Show the %@ library (⌘%lld)", &["Spotify", "1"]), "Показати медіатеку Spotify (⌘1)");
        });
        assert_eq!(fill("100% %@", &["sure"]), "100% sure");
        assert_eq!(t("Nobody has translated this."), "Nobody has translated this.");
    }

    #[test]
    fn a_number_takes_the_form_its_language_gives_it() {
        assert_eq!((songs(1), songs(0), songs(1204)), ("1 song".into(), "0 songs".into(), "1,204 songs".into()));
        in_ukrainian(|| {
            let said: Vec<String> = [1, 3, 5, 11, 12, 21, 22, 25, 111].into_iter().map(songs).collect();
            assert_eq!(said, ["1 пісня", "3 пісні", "5 пісень", "11 пісень", "12 пісень", "21 пісня", "22 пісні", "25 пісень", "111 пісень"]);
        });
    }

    #[test]
    fn lengths_and_counts_are_written_as_the_language_writes_them() {
        assert_eq!([0, 45, 60, 3600 * 3 + 60 * 12 + 5].map(length), ["0 min", "45 s", "1 min", "3 hr 12 min"]);
        assert_eq!([0, 999, 1_204, 12_340, 1_234_567].map(number), ["0", "999", "1,204", "12,340", "1,234,567"]);
        in_ukrainian(|| {
            assert_eq!([45, 60 * 48, 3600 * 3 + 60 * 12].map(length), ["45 с", "48 хв", "3 год 12 хв"]);
            assert_eq!(number(12_340), "12\u{a0}340");
        });
    }

    /// The sources under `folder` of this package, without their tests.
    fn sources(folder: &str) -> Vec<String> {
        fn visit(folder: &std::path::Path, found: &mut Vec<String>) {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    if !path.ends_with("tests") {
                        visit(&path, found);
                    }
                } else if path.extension().is_some_and(|kind| kind == "rs") && !path.ends_with("words.rs") && !path.ends_with("tests.rs") {
                    let source = std::fs::read_to_string(&path).unwrap();
                    found.push(source.split("\nmod tests {").next().unwrap().to_owned());
                }
            }
        }
        let mut found = Vec::new();
        visit(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(folder), &mut found);
        found
    }

    /// Every sentence that is asked for has a translation, or the listener who
    /// chose Ukrainian meets an English one.
    #[test]
    fn every_sentence_that_is_asked_for_is_in_a_table() {
        let mut said = Vec::new();
        for source in ["src", "host/src"].into_iter().flat_map(sources) {
            for call in ["t(\"", "fill(\""] {
                for (at, _) in source.match_indices(call) {
                    // `t("` ends other names too: `input("`, `insert("`.
                    let before = source[..at].chars().next_back();
                    if before.is_some_and(|letter| letter.is_alphanumeric() || letter == '_' || letter == '.') {
                        continue;
                    }
                    said.extend(quoted(&source[at + call.len() - 1..]).map(|(words, _)| words));
                }
            }
        }
        said.sort();
        said.dedup();
        assert!(said.len() > 150, "only {} of them", said.len());
        let missing: Vec<_> = said.into_iter().filter(|words| !table().contains_key(words)).collect();
        assert!(missing.is_empty(), "not in Ukrainian: {missing:#?}");
    }

    #[test]
    fn a_message_is_said_with_its_numbers_and_sentence_by_sentence() {
        assert_eq!(relay("Spotify returned HTTP 500. Try again."), "Spotify returned HTTP 500. Try again.");
        speak(Language::Ukrainian, &[]);
        assert_eq!(relay("Spotify returned HTTP 500. Try again."), "Spotify відповів помилкою HTTP 500. Спробуйте ще раз.");
        assert_eq!(relay("The rest couldn't be loaded. Spotify returned HTTP 502. Try again."), "Решту не вдалося завантажити. Spotify відповів помилкою HTTP 502. Спробуйте ще раз.");
        // A time of day keeps its noughts.
        assert_eq!(relay("Liked Songs wasn't changed. Spotify's request limit was reached. Try again at 01:05."), "Улюблені пісні не змінено. Вичерпано ліміт запитів до Spotify. Спробуйте після 01:05.");
        assert_eq!(relay("Only 100 of 150 songs were added. Spotify returned HTTP 502. Try again."), "Додано лише 100 пісень зі 150. Spotify відповів помилкою HTTP 502. Спробуйте ще раз.");
        // What another program said, alone or after words of ours.
        assert_eq!(relay("Error: 2 taps failed."), "Error: 2 taps failed.");
        assert_eq!(relay("Liked Songs wasn't changed. Nobody knows why."), "Улюблені пісні не змінено. Nobody knows why.");
        speak(Language::English, &[]);
    }

    /// What the host says went wrong is written there and shown here, so its
    /// sentences are looked for there: every whole one in its source.
    #[test]
    fn every_sentence_the_host_says_is_in_a_table() {
        let mut said = Vec::new();
        for source in sources("host/src") {
            for line in source.lines().filter(|line| !line.trim_start().starts_with("//")) {
                let mut rest = line;
                while let Some((words, after)) = rest.find('"').and_then(|at| quoted(&rest[at..])) {
                    rest = after;
                    // A number stands where one is written in, and what follows a whole sentence is a message of its own.
                    let words = words.trim_end_matches(" {}").split_inclusive('}').map(|part| part.split('{').next().unwrap().to_owned() + if part.ends_with('}') { "5" } else { "" }).collect::<String>();
                    if words.starts_with(char::is_uppercase) && words.contains(' ') && words.ends_with('.') {
                        said.push(words);
                    }
                }
            }
        }
        assert!(said.len() > 20, "only {said:?}");
        speak(Language::Ukrainian, &[]);
        let missing: Vec<_> = said.into_iter().filter(|words| relay(words) == *words).collect();
        speak(Language::English, &[]);
        assert!(missing.is_empty(), "not in Ukrainian: {missing:#?}");
    }

    /// A sentence that sends somebody to a button calls it what is written on it.
    #[test]
    fn a_button_in_a_sentence_is_called_what_it_says_itself() {
        // Folders of the computer, and a button on Google's own page.
        let elsewhere = ["Програми", "Завантаженнях", "Спробувати інший спосіб"];
        let names = table().values().flat_map(|words| words.split('«').skip(1)).filter_map(|rest| rest.split('»').next());
        let wrong: Vec<_> = names.filter(|name| !name.starts_with('%') && !elsewhere.contains(name) && !table().values().any(|words| words == name)).collect();
        assert!(wrong.is_empty(), "no button is called {wrong:?}");
    }

    #[test]
    fn every_line_of_a_table_is_read() {
        for file in TABLES {
            for line in file.lines().filter(|line| line.contains("\" = \"")) {
                assert!(entry(line).is_some_and(|(key, value)| !key.is_empty() && !value.is_empty()), "{line}");
            }
        }
    }
}
