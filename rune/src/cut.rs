//! Names cut to the room they have.
//!
//! Rune cuts a line that is too long by trying how much of it fits, and for each try it sets its shaper up from
//! nothing, as it has to for a password: five or six tries to a name, each dearer than twenty names that fit. A
//! line of seven covers with long names took 18 ms to lay out where one with short names takes 0.7, and on a
//! laptop with Windows every fourth line of albums that was scrolled in came a picture late. So names are cut
//! here, to the same letter, with the shaper that is warm, and what Rune is handed fits.

use rune::TextStyle;
use rune::text::segmenter::grapheme_indices;
use rune::text::{measure, measure_lines, metrics_stamp};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

/// What stands for the rest of a name.
const REST: char = '…';

/// How far past its room a line may go, in points. Rune allows it half a pixel.
const OVER: f32 = 0.25;

/// So many names are remembered. A page shows a hundred or two.
const KEPT: usize = 4096;

#[derive(Default)]
struct Cuts {
    /// The fonts and all else the widths hang on.
    stamp: Option<(u64, u64)>,
    ends: HashMap<u64, usize>,
}

thread_local! {
    static CUTS: RefCell<Cuts> = RefCell::default();
    static LEFT: Cell<bool> = const { Cell::new(false) };
}

/// Leaves every name to Rune, or no longer does: how a test learns what a page is to look like.
pub fn leave(whether: bool) {
    LEFT.set(whether);
}

/// How much of `words` a line of `width` points shows, in bytes: all of it where it fits, else as many whole
/// letters as leave room for an ellipsis. One that hasn't the room for a letter is left to Rune, whole.
pub(crate) fn end(words: &str, style: TextStyle, width: f32) -> usize {
    remembered(words, style, width, 1, || found(words, style, width))
}

/// The same of words that go on over `lines` such lines.
pub(crate) fn end_of(words: &str, style: TextStyle, width: f32, lines: usize) -> usize {
    remembered(words, style, width, lines, || match measure_lines(words, style, Some(width)).get(lines.max(1) - 1..) {
        // The last line is filled to its end, where whole words left some of it empty. To `width` itself: where it
        // breaks lines Rune allows nothing `OVER` it, and cut one title in 65 once more.
        Some([(last, _), _, ..]) => last.start + found(&words[last.start..], style, width - OVER),
        _ => words.len(),
    })
}

fn remembered(words: &str, style: TextStyle, width: f32, lines: usize, find: impl FnOnce() -> usize) -> usize {
    if LEFT.get() {
        return words.len();
    }
    let mut hasher = DefaultHasher::new();
    (words, style, width.to_bits(), lines).hash(&mut hasher);
    let name = hasher.finish();
    // None while a font is on its way: what is measured now holds only until it is here.
    let stamp = metrics_stamp();
    let known = CUTS.with_borrow_mut(|cuts| {
        if cuts.stamp != stamp || cuts.ends.len() >= KEPT {
            cuts.ends.clear();
            cuts.stamp = stamp;
        }
        cuts.ends.get(&name).copied()
    });
    if let Some(end) = known.filter(|&end| words.is_char_boundary(end)) {
        return end;
    }
    let end = find();
    if stamp.is_some() {
        CUTS.with_borrow_mut(|cuts| cuts.ends.insert(name, end));
    }
    end
}

/// `words` as they are shown when only the first `end` bytes are.
pub(crate) fn shown(words: &str, end: usize) -> String {
    let mut shown = String::with_capacity(end + REST.len_utf8());
    shown.push_str(&words[..end]);
    shown.push(REST);
    shown
}

fn found(words: &str, style: TextStyle, width: f32) -> usize {
    let wide = |words: &str| measure(words, &[], style, None).0;
    let whole = wide(words);
    // A line that is broken by hand ends at its first break, and that is Rune's to find.
    if whole <= width + OVER || words.contains(['\n', '\r']) {
        return words.len();
    }
    let letters: Vec<usize> = grapheme_indices(words).map(|(at, _)| at).collect();
    let end = |count: usize| words[..letters[count]].trim_end().len();
    // As many as would fit if all were as wide as each other, and from there by what is over or left.
    let each = whole / letters.len() as f32;
    let (mut least, mut most) = (0, letters.len() - 1);
    let mut next = (width / each) as usize;
    while least < most {
        let count = next.clamp(least + 1, most);
        let left = width + OVER - wide(&shown(words, end(count)));
        let step = (left.abs() / each) as usize;
        if left >= 0.0 {
            least = count;
            next = count + step.max(1);
        } else {
            most = count - 1;
            next = count.saturating_sub(step.max(1));
        }
    }
    if least == 0 { words.len() } else { end(least) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, El, Env, Runtime, col, text};

    const NAMES: [&str; 12] = [
        "Golden Hour",
        "The Dark Side of the Moon (50th Anniversary Edition) [2023 Remaster]",
        "Guardians of the Galaxy Vol. 2: Awesome Mix Vol. 2 (Original Motion Picture Soundtrack)",
        "Хай нас знайде світанок (Live у Палаці спорту)",
        "iiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiWWWWWWWWWWWWWWWWWWWWWWWW",
        "WWWWWWWWWWWWWWWWWWWWWWWWiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiii",
        "A                                                             B, and on it goes",
        "Été 67 · Cœur à nu — l'intégrale des sessions, première partie",
        "Family 👨‍👩‍👧‍👦👨‍👩‍👧‍👦👨‍👩‍👧‍👦 and friends 🏳️‍🌈🏳️‍🌈🏳️‍🌈🏳️‍🌈 for ever",
        "夜に駆ける・群青・怪物・ハルジオン・もう少しだけ・三原色・大正浪漫",
        "أغاني فيروز الكاملة من مهرجانات بعلبك الدولية",
        "W",
    ];

    /// The width of what is drawn where Rune does the cutting, and where it is done here.
    fn both(name: &'static str, style: TextStyle, width: f32, scale: f32) -> [f32; 2] {
        struct Line(&'static str, TextStyle, f32);
        fn view(line: &Line, _: &mut Cx<Line>) -> El {
            let &Line(name, style, width) = line;
            let end = end(name, style, width);
            let ours = if end < name.len() { shown(name, end) } else { name.to_owned() };
            let of = |words: String| text(words).font(style).w(width).truncate();
            col().child(of(name.to_owned()).key("rune")).child(of(ours).key("ours"))
        }
        let mut runtime = Runtime::new(Line(name, style, width), view, (900.0, 200.0), Env { system_dark: true, scale });
        // A letter that isn't in the font has one looked for first.
        for _ in 0..4 {
            runtime.frame(1.0 / 60.0);
        }
        let elements = runtime.elements();
        let of = |key: &str| elements.iter().find(|element| element.key.as_deref() == Some(key)).unwrap();
        assert!(end(name, style, width) == name.len() || !of("ours").text_cut, "Rune had to cut {:?} again", of("ours").text);
        ["rune", "ours"].map(|key| of(key).text_size.unwrap()[0])
    }

    #[test]
    fn a_name_is_cut_at_the_letter_rune_would_cut_it_at() {
        crate::faces::load();
        let (mut same, mut all) = (0, 0);
        for name in NAMES {
            for (size, weight) in [(13.0, 600.0), (12.0, 400.0), (15.5, 600.0)] {
                for width in [40.0, 96.0, 156.0, 175.0, 260.5, 400.0] {
                    for scale in [1.0, 1.25, 1.5, 2.0] {
                        let [theirs, ours] = both(name, TextStyle::new(size, weight), width, scale);
                        all += 1;
                        same += usize::from((theirs - ours).abs() < 0.3);
                        // Half a pixel is more of a point on a coarse display: a letter that just fits there may be left out here.
                        assert!(ours <= theirs + 0.3 && theirs - ours < size * 1.5, "{name:?} in {width} at {scale}: {theirs} and {ours}");
                    }
                }
            }
        }
        assert!(same * 100 >= all * 97, "{same} of {all} are the same");
    }

    /// Whether Rune would cut `words` that have so many lines of `width`.
    fn too_long(words: String, style: TextStyle, width: f32, lines: usize) -> bool {
        struct Lines(String, TextStyle, f32, usize);
        fn view(of: &Lines, _: &mut Cx<Lines>) -> El {
            let &Lines(ref words, style, width, lines) = of;
            col().child(text(words.clone()).font(style).w(width).max_lines(lines).key("words"))
        }
        let mut runtime = Runtime::new(Lines(words, style, width, lines), view, (900.0, 400.0), Env { system_dark: true, scale: 2.0 });
        for _ in 0..4 {
            runtime.frame(1.0 / 60.0);
        }
        runtime.elements().iter().any(|element| element.text_cut)
    }

    #[test]
    fn a_text_of_several_lines_is_cut_no_earlier_than_it_has_to_be() {
        crate::faces::load();
        let style = TextStyle::new(24.0, 800.0);
        let mut cuts = 0;
        for name in NAMES {
            for (width, lines) in [(110.0, 2), (180.0, 2), (180.0, 3), (333.0, 2)] {
                let end = end_of(name, style, width, lines);
                if end == name.len() {
                    // A word that is longer than a line is broken by Rune, and cut by it.
                    let whole = !name.contains([' ', '・']);
                    assert!(whole || !too_long(name.to_owned(), style, width, lines), "{name:?} in {lines} of {width}");
                    continue;
                }
                cuts += 1;
                assert!(!too_long(shown(name, end), style, width, lines), "{name:?} in {lines} of {width}: {:?}", shown(name, end));
                let more: usize = grapheme_indices(&name[end..]).take(3).map(|(_, letter)| letter.len()).sum();
                assert!(too_long(shown(name, end + more), style, width, lines), "{name:?} in {lines} of {width}: only {:?}", shown(name, end));
            }
        }
        assert!(cuts > 20, "{cuts}");
    }

    #[test]
    fn what_fits_and_what_has_no_room_at_all_are_left_as_they_are() {
        let style = TextStyle::new(13.0, 600.0);
        assert_eq!(end("Golden Hour", style, 200.0), 11);
        assert_eq!(end("Golden Hour", style, 1.0), 11);
        assert_eq!(end("", style, 0.0), 0);
        assert_eq!(end("A song\nand its second line, which is a long one", style, 60.0), 47);
    }

    /// What was measured with one width, size or weight isn't taken for another's, and the second time costs no look.
    #[test]
    fn a_cut_is_remembered_by_all_it_hangs_on() {
        let name = NAMES[1];
        let cuts = [(13.0, 600.0, 156.0), (13.0, 600.0, 180.0), (12.0, 600.0, 156.0), (13.0, 400.0, 156.0)];
        let ends = cuts.map(|(size, weight, width)| end(name, TextStyle::new(size, weight), width));
        assert!(ends[1] > ends[0] && ends[2] > ends[0] && ends[3] >= ends[0], "{ends:?}");
        assert_eq!(cuts.map(|(size, weight, width)| end(name, TextStyle::new(size, weight), width)), ends);
        assert!(CUTS.with_borrow(|cuts| cuts.ends.len()) >= 4);
    }
}
