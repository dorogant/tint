//! Web API objects, the port of Sources/Floe/API/Models.swift. Only the fields
//! Tint shows.
//!
//! Decoding is lenient where Spotify is loose: lists hold `null` entries, local
//! files come without IDs, and since 2026 a playlist says `items`/`item` where
//! older answers said `tracks`/`track`. An entry that can't be used is skipped
//! and the rest of the page is kept.
//!
//! The skipping reads an entry's text twice (once to find where it ends, once to
//! decode it), which needs the text itself: decode these with
//! `serde_json::from_str` or `from_slice`, not `from_value` or `from_reader`.

use serde::de::Deserializer;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use url::Url;

/// `null`, a missing key and a value of the wrong shape all give `None`.
pub(crate) fn lossy<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    let raw = Option::<&'de RawValue>::deserialize(deserializer)?;
    Ok(raw.and_then(|raw| serde_json::from_str(raw.get()).ok()))
}

/// A list without the entries that can't be used. Something that isn't a list
/// is still an error, so an answer of the wrong shape is noticed.
pub(crate) fn lossy_list<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    let raw = Option::<Vec<&'de RawValue>>::deserialize(deserializer)?;
    Ok(usable(raw.unwrap_or_default()))
}

/// As `lossy_list`, and anything that isn't a list is an empty one. For
/// decoration (covers), where nothing is worth losing the object over.
pub(crate) fn lenient_list<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    let raw = Option::<&'de RawValue>::deserialize(deserializer)?;
    let entries = raw.and_then(|raw| serde_json::from_str::<Vec<&'de RawValue>>(raw.get()).ok());
    Ok(usable(entries.unwrap_or_default()))
}

fn usable<'de, T: Deserialize<'de>>(entries: Vec<&'de RawValue>) -> Vec<T> {
    entries.into_iter().filter_map(|raw| serde_json::from_str(raw.get()).ok()).collect()
}

/// `null` for a value that has an obvious "nothing" (`false`, an empty list).
pub(crate) fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// A name, on one line. A local file's is whatever its tags say, and a row has room for no more.
pub(crate) fn one_line<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let name = String::deserialize(deserializer)?;
    // These two break a line too, and are no control characters.
    let breaks = |letter: char| letter.is_control() || matches!(letter, '\u{2028}' | '\u{2029}');
    if !name.contains(breaks) {
        return Ok(name);
    }
    Ok(name.split(|letter: char| breaks(letter) || letter.is_whitespace()).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" "))
}

/// One size of a cover. The address stays text until the cover is asked for.
/// Sizes are `null` for covers a person uploaded and for playlist mosaics.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct Image {
    pub url: String,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
}

/// The address of the smallest image at least `pixels` wide, else of the
/// largest there is. Sizes Spotify doesn't state count as zero, and of equals
/// the last wins, as on the Mac (`Array<SpotifyImage>.best(forPixels:)`).
pub fn best_image(images: &[Image], pixels: u32) -> Option<&str> {
    let mut fits: Option<(&str, u32)> = None;
    let mut largest: Option<(&str, u32)> = None;
    for image in images {
        let width = image.width.unwrap_or(0);
        if width >= pixels && width < fits.map_or(u32::MAX, |(_, width)| width) {
            fits = Some((&image.url, width));
        }
        if width >= largest.map_or(0, |(_, width)| width) {
            largest = Some((&image.url, width));
        }
    }
    fits.or(largest).map(|(url, _)| url)
}

/// A moment Spotify reports (`added_at`), as seconds since 1970 in UTC.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(i64);

impl Timestamp {
    pub const fn from_unix_seconds(seconds: i64) -> Timestamp {
        Timestamp(seconds)
    }

    pub const fn unix_seconds(self) -> i64 {
        self.0
    }

    /// Reads `2024-03-01T12:34:56Z`. Spotify sends whole seconds in UTC;
    /// fractions (dropped) and `+02:00` offsets are read too.
    pub fn parse(text: &str) -> Option<Timestamp> {
        let bytes = text.as_bytes();
        let separators = bytes.len() >= 20
            && bytes[4] == b'-'
            && bytes[7] == b'-'
            && matches!(bytes[10], b'T' | b't' | b' ')
            && bytes[13] == b':'
            && bytes[16] == b':';
        if !separators {
            return None;
        }
        let number = |from: usize, to: usize| -> Option<i64> {
            bytes[from..to].iter().try_fold(0i64, |sum, byte| byte.is_ascii_digit().then(|| sum * 10 + i64::from(byte - b'0')))
        };
        let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
        let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
        // 60 is a leap second, which Unix time folds into the next minute.
        if !(1..=12).contains(&month) || day < 1 || day > days_in(year, month) || hour > 23 || minute > 59 || second > 60 {
            return None;
        }
        // The first nineteen bytes are ASCII by now, so this is a character boundary.
        let mut rest = &text[19..];
        if let Some(fraction) = rest.strip_prefix('.') {
            let digits = fraction.bytes().take_while(u8::is_ascii_digit).count();
            if digits == 0 {
                return None;
            }
            rest = &fraction[digits..];
        }
        let offset = match rest.as_bytes() {
            b"Z" | b"z" => 0,
            [sign @ (b'+' | b'-'), h1, h2, b':', m1, m2] if [h1, h2, m1, m2].iter().all(|byte| byte.is_ascii_digit()) => {
                let seconds = (i64::from(h1 - b'0') * 10 + i64::from(h2 - b'0')) * 3600 + (i64::from(m1 - b'0') * 10 + i64::from(m2 - b'0')) * 60;
                if *sign == b'+' { seconds } else { -seconds }
            }
            _ => return None,
        };
        Some(Timestamp(days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second - offset))
    }
}

impl<'de> Deserialize<'de> for Timestamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Timestamp, D::Error> {
        // Owned, because a borrowed string can't be had from text with escapes in it.
        let text = String::deserialize(deserializer)?;
        Timestamp::parse(&text).ok_or_else(|| serde::de::Error::custom("not an ISO 8601 date"))
    }
}

fn days_in(year: i64, month: i64) -> i64 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 31,
    }
}

/// Days from 1970-01-01 to a date of the Gregorian calendar (Howard Hinnant's
/// `days_from_civil`), which keeps a date library out of the dependencies.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let day_of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The account, for the greeting and the sidebar.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct UserProfile {
    pub id: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default, deserialize_with = "lenient_list")]
    pub images: Vec<Image>,
}

/// An artist as a song or an album credits it. A local file's artist has a
/// name and nothing else.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct ArtistRef {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub uri: Option<String>,
    #[serde(deserialize_with = "one_line")]
    pub name: String,
}

/// An album as a song, a shelf or a search result carries it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct AlbumRef {
    pub id: String,
    pub uri: String,
    #[serde(deserialize_with = "one_line")]
    pub name: String,
    #[serde(default, deserialize_with = "lenient_list")]
    pub images: Vec<Image>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub artists: Vec<ArtistRef>,
    /// `2019`, `2019-05` or `2019-05-31`, as precise as Spotify knows it.
    #[serde(default)]
    pub release_date: Option<String>,
    #[serde(default)]
    pub total_tracks: Option<u32>,
    /// `album`, `single` or `compilation`.
    #[serde(default)]
    pub album_type: Option<String>,
}

impl AlbumRef {
    /// The release year, for a card's second line.
    pub fn year(&self) -> Option<&str> {
        let date = self.release_date.as_deref()?;
        Some(date.char_indices().nth(4).map_or(date, |(end, _)| &date[..end]))
    }

    /// The artists' names, as a card shows them.
    pub fn artist_line(&self) -> String {
        artist_line(&self.artists)
    }
}

/// A song.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct Track {
    /// `None` for a local file.
    #[serde(default)]
    pub id: Option<String>,
    pub uri: String,
    #[serde(deserialize_with = "one_line")]
    pub name: String,
    pub duration_ms: u32,
    #[serde(default, deserialize_with = "null_as_default")]
    pub explicit: bool,
    pub artists: Vec<ArtistRef>,
    /// `None` on an album's own list of tracks (`Track::with_album` puts it
    /// back) and for a local file, whose album has a name but no ID.
    #[serde(default, deserialize_with = "lossy")]
    pub album: Option<AlbumRef>,
    #[serde(default)]
    pub track_number: Option<u32>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub is_local: bool,
    /// Only stated when Spotify relinked the song for the account's market.
    #[serde(default)]
    pub is_playable: Option<bool>,
}

impl Track {
    /// The artists' names, as a row shows them.
    pub fn artist_line(&self) -> String {
        artist_line(&self.artists)
    }

    /// Liking and context playback only make sense for catalogue tracks.
    pub fn is_catalog_track(&self) -> bool {
        crate::uri::is_catalog_track(&self.uri)
    }

    /// Album tracks come without their album; this attaches it, for menus and
    /// Now Playing.
    pub fn with_album(mut self, album: AlbumRef) -> Track {
        self.album = Some(album);
        self
    }
}

fn artist_line(artists: &[ArtistRef]) -> String {
    let mut line = String::new();
    for artist in artists {
        if !line.is_empty() {
            line.push_str(", ");
        }
        line.push_str(&artist.name);
    }
    line
}

/// Who a playlist belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct PlaylistOwner {
    pub id: String,
    #[serde(default)]
    pub display_name: Option<String>,
}

/// A playlist without its songs.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(from = "RawPlaylist")]
pub struct PlaylistRef {
    pub id: String,
    pub uri: String,
    pub name: String,
    /// An HTML snippet; `format::plain_text` makes it text.
    pub description: Option<String>,
    pub images: Vec<Image>,
    pub owner: PlaylistOwner,
    pub collaborative: Option<bool>,
    /// From `{ total }` under `items` (2026 on) or `tracks` (before).
    pub item_count: Option<u32>,
    /// The playlist's version: every edit names the one it was made against,
    /// and what Tint knows of the songs in it is kept per version.
    pub snapshot_id: Option<String>,
}

#[derive(Deserialize)]
struct RawPlaylist {
    id: String,
    uri: String,
    #[serde(deserialize_with = "one_line")]
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default, deserialize_with = "lenient_list")]
    images: Vec<Image>,
    owner: PlaylistOwner,
    #[serde(default)]
    collaborative: Option<bool>,
    #[serde(default, deserialize_with = "lossy")]
    items: Option<Count>,
    #[serde(default, deserialize_with = "lossy")]
    tracks: Option<Count>,
    #[serde(default, deserialize_with = "lossy")]
    snapshot_id: Option<String>,
}

#[derive(Deserialize)]
struct Count {
    #[serde(default)]
    total: Option<u32>,
}

impl From<RawPlaylist> for PlaylistRef {
    fn from(raw: RawPlaylist) -> PlaylistRef {
        let count = |count: Option<Count>| count.and_then(|count| count.total);
        PlaylistRef {
            id: raw.id,
            uri: raw.uri,
            name: raw.name,
            // The word is what a playlist has that was made by an app that sent no description, as Tint did until 0.5.32.
            description: raw.description.filter(|text| text != "null"),
            images: raw.images,
            owner: raw.owner,
            collaborative: raw.collaborative,
            item_count: count(raw.items).or(count(raw.tracks)),
            snapshot_id: raw.snapshot_id,
        }
    }
}

/// One entry of a playlist. `track` is `None` for what Tint can't show as a
/// song: an entry Spotify has removed (`null`) or one of a shape it doesn't know.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(from = "RawPlaylistItem")]
pub struct PlaylistItem {
    pub added_at: Option<Timestamp>,
    pub track: Option<Track>,
}

#[derive(Deserialize)]
struct RawPlaylistItem {
    #[serde(default, deserialize_with = "lossy")]
    added_at: Option<Timestamp>,
    #[serde(default, deserialize_with = "lossy")]
    item: Option<Track>,
    #[serde(default, deserialize_with = "lossy")]
    track: Option<Track>,
}

impl From<RawPlaylistItem> for PlaylistItem {
    fn from(raw: RawPlaylistItem) -> PlaylistItem {
        PlaylistItem { added_at: raw.added_at, track: raw.item.or(raw.track) }
    }
}

/// One of Liked Songs.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SavedTrack {
    #[serde(default, deserialize_with = "lossy")]
    pub added_at: Option<Timestamp>,
    pub track: Track,
}

/// One saved album, as `me/albums` wraps it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SavedAlbum {
    /// When it was saved. With when it was last played from, what orders the albums.
    #[serde(default, deserialize_with = "lossy")]
    pub added_at: Option<Timestamp>,
    pub album: AlbumRef,
}

/// An artist with a portrait and genres. Development Mode may leave the
/// genres out.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct Artist {
    pub id: String,
    pub uri: String,
    #[serde(deserialize_with = "one_line")]
    pub name: String,
    #[serde(default, deserialize_with = "lenient_list")]
    pub images: Vec<Image>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub genres: Vec<String>,
}

/// Enough of an artist to list and un-hide it in Settings without a request.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize, Serialize)]
pub struct HiddenArtist {
    pub uri: String,
    pub name: String,
}

/// An album with the first page of its songs.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Album {
    pub id: String,
    pub uri: String,
    #[serde(deserialize_with = "one_line")]
    pub name: String,
    #[serde(default, deserialize_with = "lenient_list")]
    pub images: Vec<Image>,
    pub artists: Vec<ArtistRef>,
    #[serde(default)]
    pub release_date: Option<String>,
    #[serde(default)]
    pub album_type: Option<String>,
    #[serde(default)]
    pub total_tracks: Option<u32>,
    pub tracks: Paging<Track>,
}

impl Album {
    /// The album as its songs carry it.
    pub fn as_ref(&self) -> AlbumRef {
        AlbumRef {
            id: self.id.clone(),
            uri: self.uri.clone(),
            name: self.name.clone(),
            images: self.images.clone(),
            artists: self.artists.clone(),
            release_date: self.release_date.clone(),
            total_tracks: self.total_tracks,
            album_type: self.album_type.clone(),
        }
    }
}

/// Where a recently played song was played from.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct PlayContext {
    /// `playlist`, `album`, `artist` or `collection`.
    #[serde(rename = "type")]
    pub kind: String,
    pub uri: String,
}

/// One recently played song.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PlayHistory {
    pub track: Track,
    /// `None` when the song was played by itself (from search, say).
    #[serde(default, deserialize_with = "lossy")]
    pub context: Option<PlayContext>,
    /// When it was played; what orders the playlists by recency at launch.
    #[serde(default, deserialize_with = "lossy")]
    pub played_at: Option<Timestamp>,
}

/// One page of a list. `items` is without the entries that were `null` or
/// couldn't be decoded, so it can be shorter than the page Spotify sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paging<T> {
    pub items: Vec<T>,
    /// The address of the next page, if Spotify says there is one.
    pub next: Option<String>,
    pub total: Option<u32>,
    pub offset: Option<u32>,
}

/// The page as Spotify sends it. A derived struct would also take a JSON array
/// for its fields in order, and an answer of another shape would then show as an
/// empty list instead of an error; `Paging` takes only an object.
#[derive(Deserialize)]
#[serde(bound(deserialize = "T: Deserialize<'de>"))]
struct WirePage<T> {
    #[serde(default, deserialize_with = "lossy_list")]
    items: Vec<T>,
    #[serde(default)]
    next: Option<String>,
    #[serde(default)]
    total: Option<u32>,
    #[serde(default)]
    offset: Option<u32>,
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Paging<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Paging<T>, D::Error> {
        struct Object<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> serde::de::Visitor<'de> for Object<T> {
            type Value = WirePage<T>;
            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a page object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, map: A) -> Result<WirePage<T>, A::Error> {
                WirePage::deserialize(serde::de::value::MapAccessDeserializer::new(map))
            }
        }
        let page = deserializer.deserialize_map(Object(std::marker::PhantomData))?;
        Ok(Paging { items: page.items, next: page.next, total: page.total, offset: page.offset })
    }
}

impl<T> Paging<T> {
    /// Where the next page begins. That is Spotify's to say: an entry left out of `items` has its place in the list too.
    /// None at the end of the list, and where the page named next doesn't lead on or lies past the last place. Followed,
    /// a list that always names another page would never end.
    pub(crate) fn next_offset(&self) -> Option<usize> {
        let next = Url::parse(self.next.as_deref()?).ok()?;
        let offset: usize = next.query_pairs().find(|(name, _)| name == "offset")?.1.parse().ok()?;
        let leads_on = offset > self.offset.unwrap_or(0) as usize && self.total.is_none_or(|total| offset < total as usize);
        leads_on.then_some(offset)
    }
}

impl<T> Default for Paging<T> {
    fn default() -> Paging<T> {
        Paging { items: Vec::new(), next: None, total: None, offset: None }
    }
}

/// One page of the artists an account follows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FollowedArtists {
    /// Without the entries that couldn't be read.
    pub artists: Vec<Artist>,
    /// What to ask for the next page with. None on the last.
    pub after: Option<String>,
    /// How many the account follows.
    pub total: Option<u32>,
}

impl<'de> Deserialize<'de> for FollowedArtists {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<FollowedArtists, D::Error> {
        #[derive(Default, Deserialize)]
        struct Cursors {
            #[serde(default)]
            after: Option<String>,
        }
        #[derive(Deserialize)]
        struct Page {
            #[serde(default, deserialize_with = "lossy_list")]
            items: Vec<Artist>,
            #[serde(default)]
            next: Option<String>,
            #[serde(default)]
            cursors: Option<Cursors>,
            #[serde(default)]
            total: Option<u32>,
        }
        #[derive(Deserialize)]
        struct Answer {
            artists: Page,
        }
        let Page { items, next, cursors, total } = Answer::deserialize(deserializer)?.artists;
        // The list ends where `next` is null. Where it isn't, there is more, and an answer that doesn't say
        // from where on is no answer: taken for the end, it would say of everybody after it that they aren't followed.
        let named = |next: &str| Url::parse(next).ok()?.query_pairs().find(|(name, _)| name == "after").map(|(_, after)| after.into_owned());
        let own = cursors.and_then(|cursors| cursors.after).filter(|after| !after.is_empty());
        let after = next.as_deref().map(|next| own.or_else(|| named(next)).filter(|after| !after.is_empty()));
        if after == Some(None) {
            return Err(serde::de::Error::custom("a next page that doesn't say where it begins"));
        }
        let after = after.flatten();
        Ok(FollowedArtists { artists: items, after, total })
    }
}

/// What a search found, a page of each kind that was asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct SearchResults {
    #[serde(default)]
    pub tracks: Option<Paging<Track>>,
    #[serde(default)]
    pub artists: Option<Paging<Artist>>,
    #[serde(default)]
    pub albums: Option<Paging<AlbumRef>>,
    #[serde(default)]
    pub playlists: Option<Paging<PlaylistRef>>,
}

/// A song for tests, called `name` everywhere it has one.
#[cfg(test)]
pub(crate) fn song(name: &str) -> Track {
    Track {
        id: Some(name.into()),
        uri: format!("spotify:track:{name}"),
        name: name.into(),
        duration_ms: 1000,
        explicit: false,
        artists: Vec::new(),
        album: None,
        track_number: None,
        is_local: false,
        is_playable: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_read_to_the_second() {
        assert_eq!(Timestamp::parse("1970-01-01T00:00:00Z"), Some(Timestamp(0)));
        assert_eq!(Timestamp::parse("2024-03-01T12:34:56Z").unwrap().unix_seconds(), 1_709_296_496);
        assert_eq!(Timestamp::parse("2000-02-29T23:59:59Z").unwrap().unix_seconds(), 951_868_799);
        assert_eq!(Timestamp::parse("2024-03-01T12:34:56.789Z"), Timestamp::parse("2024-03-01T12:34:56Z"));
        assert_eq!(Timestamp::parse("2024-03-01T14:34:56+02:00"), Timestamp::parse("2024-03-01T12:34:56Z"));
        assert_eq!(Timestamp::parse("2024-03-01T07:04:56-05:30"), Timestamp::parse("2024-03-01T12:34:56Z"));
        assert_eq!(Timestamp::parse("1969-12-31T23:59:59Z"), Some(Timestamp(-1)));
    }

    #[test]
    fn what_is_not_a_date_is_refused() {
        for text in [
            "", "2024", "2024-03-01", "2024-03-01T12:34:56", "2024-13-01T00:00:00Z", "2023-02-29T00:00:00Z",
            "2024-03-01T24:00:00Z", "2024-03-01T12:34:56.Z", "2024-03-01T12:34:56+0200", "2024-03-01T12:34:5éZ",
            "éééé-03-01T12:34:56Z", "2024-03-01T12:34:56Zjunk",
        ] {
            assert_eq!(Timestamp::parse(text), None, "{text}");
        }
    }

    fn image(url: &str, width: Option<u32>) -> Image {
        Image { url: url.into(), width, height: width }
    }

    #[test]
    fn the_image_nearest_above_the_display_size_is_chosen() {
        let images = [image("large", Some(640)), image("medium", Some(300)), image("small", Some(64))];
        assert_eq!(best_image(&images, 64), Some("small"));
        assert_eq!(best_image(&images, 65), Some("medium"));
        assert_eq!(best_image(&images, 300), Some("medium"));
        assert_eq!(best_image(&images, 301), Some("large"));
        assert_eq!(best_image(&images, 2000), Some("large"), "nothing is large enough, so the largest");
        assert_eq!(best_image(&[], 64), None);
    }

    #[test]
    fn images_without_sizes_count_as_zero_and_the_last_of_equals_wins() {
        let unsized_ = [image("first", None), image("second", None)];
        assert_eq!(best_image(&unsized_, 64), Some("second"));
        assert_eq!(best_image(&unsized_, 0), Some("first"), "every image fits a size of zero; the first is kept");
        let mixed = [image("unknown", None), image("known", Some(300))];
        assert_eq!(best_image(&mixed, 640), Some("known"));
        let equal = [image("a", Some(300)), image("b", Some(300))];
        assert_eq!(best_image(&equal, 640), Some("b"));
        assert_eq!(best_image(&equal, 100), Some("a"));
    }

    #[test]
    fn the_year_is_the_first_four_characters() {
        let mut album: AlbumRef = serde_json::from_str(r#"{"id":"a","uri":"spotify:album:a","name":"A","release_date":"2019-05-31"}"#).unwrap();
        assert_eq!(album.year(), Some("2019"));
        album.release_date = Some("201".into());
        assert_eq!(album.year(), Some("201"));
        album.release_date = None;
        assert_eq!(album.year(), None);
    }
}
