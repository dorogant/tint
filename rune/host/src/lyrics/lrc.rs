//! Reads LRC: lines of words with the times they are sung at. What a stranger
//! wrote is cut at a length no song needs.

use tint_ui::model::Line;

const MAX_LINES: usize = 512;
const MAX_LINE_BYTES: usize = 1024;
const MAX_TEXT_BYTES: usize = 48 * 1024;

pub(super) fn plain(text: &str) -> Vec<String> {
    let text = text.trim();
    text[..text.floor_char_boundary(MAX_TEXT_BYTES)]
        .lines().take(MAX_LINES).map(str::to_owned).collect()
}

pub(super) fn parse(text: &str) -> Vec<Line> {
    let mut offset = 0;
    let mut lines = Vec::new();
    let mut remaining = MAX_TEXT_BYTES;
    for raw in text.split(['\r', '\n']) {
        let mut tail = raw.trim_start_matches('\u{feff}').trim();
        let mut times = Vec::new();
        while let Some((tag, rest)) = tail.strip_prefix('[').and_then(|inner| inner.split_once(']')) {
            if let Some(value) = tag.strip_prefix("offset:").and_then(|value| value.trim().parse::<i32>().ok()) {
                offset = value;
            } else if times.len() + lines.len() < MAX_LINES && let Some(ms) = timestamp(tag) {
                times.push(ms);
            }
            tail = rest;
        }
        if times.is_empty() {
            continue;
        }
        let text = without_word_tags(tail);
        let text = text.trim();
        let text = &text[..text.floor_char_boundary(MAX_LINE_BYTES)];
        for at_ms in times {
            if text.len() > remaining {
                break;
            }
            remaining -= text.len();
            lines.push(Line { at_ms, text: text.to_owned() });
        }
    }
    for line in &mut lines {
        line.at_ms = (line.at_ms - f64::from(offset)).max(0.0);
    }
    lines.sort_by(|first, second| first.at_ms.total_cmp(&second.at_ms));
    lines
}

fn timestamp(tag: &str) -> Option<f64> {
    let (minutes, seconds) = tag.split_once(':')?;
    let (seconds, fraction) = match seconds.split_once('.') {
        Some((seconds, fraction)) if !fraction.is_empty() && fraction.bytes().all(|digit| digit.is_ascii_digit()) => (seconds, fraction),
        Some(_) => return None,
        None => (seconds, ""),
    };
    if !minutes.bytes().all(|digit| digit.is_ascii_digit()) || !seconds.bytes().all(|digit| digit.is_ascii_digit()) {
        return None;
    }
    let minutes = minutes.parse::<u32>().ok()?;
    let seconds = seconds.parse::<u32>().ok()?;
    if minutes > 60 || seconds >= 60 {
        return None;
    }
    let mut millis = minutes * 60_000 + seconds * 1000;
    for (digit, place) in fraction.bytes().zip([100, 10, 1]) {
        millis += u32::from(digit - b'0') * place;
    }
    Some(f64::from(millis))
}

fn without_word_tags(text: &str) -> String {
    let mut plain = String::new();
    for part in text.split_inclusive('>') {
        if let Some((words, tag)) = part.strip_suffix('>').and_then(|part| part.rsplit_once('<')) && timestamp(tag).is_some() {
            plain.push_str(words);
        } else {
            plain.push_str(part);
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;
    use tint_ui::model::Lyrics;

    #[test]
    fn offsets_repeated_tags_word_timings_gaps_and_backward_seeks() {
        let lines = parse("\u{feff}[00:10.45][00:01.2]<00:01.30>Hello <00:01.50>world <3\r\n[00:05.0010]\n[00:65]bad\n[00:10.45]Last\n[offset:+200]");
        assert_eq!(lines.iter().map(|line| line.at_ms).collect::<Vec<_>>(), [1000.0, 4801.0, 10250.0, 10250.0]);
        assert_eq!(lines[0].text, "Hello world <3");
        assert_eq!(lines[1].text, "");
        assert_eq!(lines[2].text, lines[0].text);
        assert_eq!(lines[3].text, "Last");
        let lyrics = Lyrics::Synced(lines);
        assert_eq!(lyrics.active(999.0), None);
        assert_eq!(lyrics.active(10250.0), Some(3));
        assert_eq!(lyrics.active(4801.0), Some(1));
        assert_eq!(parse("[offset:-500]\n[00:00.1]Late")[0].at_ms, 600.0);
        assert_eq!(parse("[00:00.1]Early\n[offset:500]")[0].at_ms, 0.0);
    }

    #[test]
    fn malformed_times_and_repetition_are_bounded() {
        assert!(parse("[00:NaN]Bad\n[00:12.]Bad\n[also:bad]\n[-01:12]Bad").is_empty());
        let long = format!("{}{}", "[00:01]".repeat(900), "字".repeat(500));
        let lines = parse(&long);
        assert!(lines.iter().map(|line| line.text.len()).sum::<usize>() <= MAX_TEXT_BYTES);
        assert_eq!(lines[0].text.len(), 1023);
        assert_eq!(parse(&("[00:01]".repeat(900) + "Short")).len(), MAX_LINES);
        assert_eq!(plain(&"word\n".repeat(900)).len(), MAX_LINES);
    }
}
