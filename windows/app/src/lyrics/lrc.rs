#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Line {
    pub ms: u64,
    pub text: String,
}

const MAX_LINES: usize = 512;
const MAX_LINE_BYTES: usize = 1024;
const MAX_TEXT_BYTES: usize = 48 * 1024;

pub(super) fn parse(text: &str) -> Vec<Line> {
    let mut offset = 0i64;
    let mut lines = Vec::new();
    let mut remaining = MAX_TEXT_BYTES;
    for raw in text.trim_start_matches('\u{feff}').lines() {
        let mut tail = raw.trim();
        let mut times = Vec::new();
        while let Some((tag, rest)) = tail.strip_prefix('[').and_then(|inner| inner.split_once(']')) {
            if let Some(value) = tag.strip_prefix("offset:").and_then(|value| value.trim().parse::<i64>().ok()) {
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
        for ms in times {
            if text.len() > remaining {
                break;
            }
            remaining -= text.len();
            lines.push(Line { ms, text: text.to_owned() });
        }
    }
    for line in &mut lines {
        line.ms = if offset >= 0 { line.ms.saturating_sub(offset as u64) } else { line.ms.saturating_add(offset.unsigned_abs()) };
    }
    lines.sort_by_key(|line| line.ms);
    lines
}

fn timestamp(tag: &str) -> Option<u64> {
    let (minutes, seconds) = tag.split_once(':')?;
    let (seconds, fraction) = match seconds.split_once('.') {
        Some((seconds, fraction)) if !fraction.is_empty() && fraction.bytes().all(|digit| digit.is_ascii_digit()) => (seconds, fraction),
        Some(_) => return None,
        None => (seconds, ""),
    };
    if !minutes.bytes().all(|digit| digit.is_ascii_digit()) || !seconds.bytes().all(|digit| digit.is_ascii_digit()) {
        return None;
    }
    let minutes = minutes.parse::<u64>().ok()?;
    let seconds = seconds.parse::<u64>().ok()?;
    if minutes > 60 || seconds >= 60 {
        return None;
    }
    let mut millis = 0;
    for (digit, place) in fraction.bytes().zip([100, 10, 1]) {
        millis += u64::from(digit - b'0') * place;
    }
    Some(minutes * 60_000 + seconds * 1000 + millis)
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

pub(super) fn active_index(lines: &[Line], ms: f64) -> Option<usize> {
    lines.partition_point(|line| line.ms as f64 <= ms).checked_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_repeated_tags_word_tags_and_instrumental_gaps() {
        let lines = parse("\u{feff}[ar:Artist]\r\n[00:10.45][00:01.2]<00:01.30>Hello <00:01.50>world <3\r\n[00:05.0010]\n[00:65]bad\n[offset:+200]");
        assert_eq!(lines.iter().map(|line| line.ms).collect::<Vec<_>>(), [1000, 4801, 10_250]);
        assert_eq!(lines[0].text, "Hello world <3");
        assert_eq!(lines[1].text, "");
        assert_eq!(lines[2].text, lines[0].text);
        assert_eq!(active_index(&lines, 999.0), None);
        assert_eq!(active_index(&lines, 1000.0), Some(0));
        assert_eq!(active_index(&lines, 11_000.0), Some(2));
        assert_eq!(active_index(&lines, 4801.0), Some(1));
        assert_eq!(parse("[offset:-500]\n[00:00.1]Late")[0].ms, 600);
    }

    #[test]
    fn malformed_times_and_unusually_large_repetitions_are_bounded() {
        assert!(parse("[00:NaN]Bad\n[00:12.]Bad\n[also:bad]\n[-01:12]Bad").is_empty());
        let long = format!("{}{}", "[00:01]".repeat(900), "💚".repeat(300));
        let lines = parse(&long);
        assert_eq!(lines.len(), MAX_TEXT_BYTES / MAX_LINE_BYTES);
        assert_eq!(lines[0].text.len(), MAX_LINE_BYTES);
        assert_eq!(parse(&("[00:01]".repeat(900) + "Short")).len(), MAX_LINES);
    }
}
