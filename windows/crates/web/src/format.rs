//! The words-free part of the Mac's `Format` (Sources/Floe/Views/Components.swift).
//! Anything with a word in it ("1 hr 12 min", "12 songs") is the interface's,
//! in its own language; this hands it the numbers.

/// `3:07`, for a row and the progress bar.
pub fn duration(ms: u32) -> String {
    let seconds = ms / 1000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// A list's running time in whole hours and minutes, for "1 hr 12 min" or
/// "48 min" (`hours` is zero).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Total {
    pub hours: u64,
    pub minutes: u64,
}

/// How long a list runs. Seconds are dropped, as on the Mac.
pub fn total(ms: u64) -> Total {
    let minutes = ms / 60_000;
    Total { hours: minutes / 60, minutes: minutes % 60 }
}

/// A playlist's description as text: Spotify sends an HTML snippet with links
/// and a handful of escaped characters.
pub fn plain_text(html: &str) -> String {
    const ENTITIES: [(&str, char); 6] = [("&amp;", '&'), ("&quot;", '"'), ("&#x27;", '\''), ("&#39;", '\''), ("&lt;", '<'), ("&gt;", '>')];
    let mut text = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find(['<', '&']) {
        text.push_str(&rest[..at]);
        rest = &rest[at..];
        if rest.starts_with('<') {
            // A tag is `<`, at least one character and `>`; a lone `<` or `<>` is text.
            match rest[1..].find('>') {
                Some(end) if end > 0 => rest = &rest[end + 2..],
                _ => {
                    text.push('<');
                    rest = &rest[1..];
                }
            }
        } else if let Some((entity, character)) = ENTITIES.iter().find(|(entity, _)| rest.starts_with(entity)) {
            text.push(*character);
            rest = &rest[entity.len()..];
        } else {
            text.push('&');
            rest = &rest[1..];
        }
    }
    text.push_str(rest);
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_are_minutes_and_two_digits_of_seconds() {
        assert_eq!(duration(0), "0:00");
        assert_eq!(duration(999), "0:00");
        assert_eq!(duration(187_400), "3:07");
        assert_eq!(duration(3_600_000), "60:00");
    }

    #[test]
    fn totals_split_into_hours_and_minutes() {
        assert_eq!(total(59_999), Total { hours: 0, minutes: 0 });
        assert_eq!(total(48 * 60_000 + 30_000), Total { hours: 0, minutes: 48 });
        assert_eq!(total(72 * 60_000), Total { hours: 1, minutes: 12 });
    }

    #[test]
    fn descriptions_lose_their_markup() {
        assert_eq!(plain_text(""), "");
        assert_eq!(plain_text("Plain"), "Plain");
        assert_eq!(plain_text(r#"By <a href="spotify:user:someone">Someone</a> &amp; friends"#), "By Someone & friends");
        assert_eq!(plain_text("&quot;Hi&quot; &#x27;there&#39; &lt;3 &gt;"), "\"Hi\" 'there' <3 >");
        assert_eq!(plain_text("a <> b, R&B, 1 < 2, <unfinished"), "a <> b, R&B, 1 < 2, <unfinished");
        assert_eq!(plain_text("1 < 2 and 3 > 2"), "1  2", "the Mac's pattern takes this for a tag too");
        assert_eq!(plain_text("&amp;lt;"), "&lt;", "an entity is read once");
        assert_eq!(plain_text("Пісні <b>для</b> дороги"), "Пісні для дороги");
    }
}
