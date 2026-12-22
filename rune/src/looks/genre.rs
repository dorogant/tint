//! Which ready-made look suits a song, from the genres Spotify has for its artist
//! (`GenrePresets.swift` on the Mac, rule for rule).
//!
//! Spotify's genres are free words, thousands of them ("deep house", "ukrainian
//! hip hop", "russian post-punk"), so keywords are looked for and not names. A
//! keyword counts at a word's start or end only ("rock" in "krautrock", "metal" in
//! "metalcore"), never buried inside one ("rap" in "scrapcore").

use crate::settings::Preset;

/// What an artist's genres come to.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Match {
    pub preset: Preset,
    /// The genre that decided it, as Spotify wrote it.
    pub genre: String,
    /// False for one that says only "mainstream": how the song sounds may say more.
    pub specific: bool,
}

/// The first keyword found decides, so what is an exception to a broad one stands
/// before it. Written as `plain` leaves a genre: small letters, spaces for hyphens.
const RULES: &[(Preset, &[&str])] = &[
    // A genre that names the mood outranks the one that names the sound: "sad rap", "sad lo-fi".
    (Preset::Rainy, &["sad", "slowcore", "melanchol", "heartbreak"]),
    // The exceptions: trip hop is no hip-hop, rap rock isn't either, and dancehall is no house.
    (Preset::Chill, &["lo fi", "lofi", "trip hop", "electronica", "dream pop"]),
    (Preset::HipHop, &["emo rap", "jazz rap"]),
    (Preset::Rock, &["rap rock", "rap metal", "trap metal", "nu metal", "garage rock"]),
    (Preset::HipHop, &["dancehall"]),
    (Preset::Rock, &["folk rock", "folk metal", "folk punk", "blues rock", "country rock"]),
    (Preset::Club, &["hardcore techno", "happy hardcore"]),
    // Slow and soft, more texture than beat.
    (
        Preset::Chill,
        &["chill", "ambient", "downtempo", "new age", "soundtrack", "score", "meditation", "sleep", "lounge", "vaporwave", "drone"],
    ),
    // 808s and half-time grooves.
    (
        Preset::HipHop,
        &["hip hop", "rap", "trap", "drill", "phonk", "grime", "boom bap", "r&b", "rnb", "reggaeton", "urbano", "afroswing"],
    ),
    // A kick on every beat, and bass music.
    (
        Preset::Club,
        &[
            "house", "techno", "edm", "trance", "drum and bass", "dnb", "jungle", "dubstep", "electro", "dance", "hardstyle", "garage", "breakbeat",
            "bass music", "big room", "disco", "eurobeat", "synthwave", "hyperpop", "rave",
        ],
    ),
    // Guitars, live drums, cymbals.
    (
        Preset::Rock,
        &["rock", "metal", "punk", "grunge", "emo", "post hardcore", "shoegaze", "britpop", "hardcore", "djent", "screamo"],
    ),
    // Few drums, little bass: the playing's own dynamics.
    (
        Preset::Acoustic,
        &[
            "acoustic", "folk", "classical", "jazz", "singer songwriter", "piano", "bossa nova", "blues", "country", "bluegrass", "orchestra", "opera",
            "choral", "baroque", "chamber", "string quartet", "flamenco", "fado", "bard", "chanson", "bandura", "a cappella", "romance",
        ],
    ),
];

/// Genres that say only "mainstream". The look stays Balanced.
const MAINSTREAM: &[&str] = &["pop", "indie", "alternative", "estrada", "schlager", "soul", "funk", "afrobeats", "latin"];

/// The look one genre asks for, and whether it is a specific one.
fn preset(genre: &str) -> Option<(Preset, bool)> {
    let genre = plain(genre);
    let has = |words: &&[&str]| words.iter().any(|word| says(&genre, word));
    match RULES.iter().find(|(_, words)| has(words)) {
        Some((preset, _)) => Some((*preset, true)),
        None => has(&MAINSTREAM).then_some((Preset::Balanced, false)),
    }
}

/// The look an artist's genres ask for. Each has a vote. Spotify lists the most
/// characteristic ones first, so the earlier count a little more and win a draw,
/// and a mainstream one has a say only where no other has.
pub(super) fn suits(genres: &[String]) -> Option<Match> {
    let mut votes: Vec<(Preset, f64, &str)> = Vec::new();
    let mut mainstream = None;
    for (index, genre) in genres.iter().enumerate() {
        match preset(genre) {
            Some((preset, true)) => {
                let weight = 1.0 + 0.5 / (index + 1) as f64;
                match votes.iter_mut().find(|(voted, ..)| *voted == preset) {
                    Some((_, sum, _)) => *sum += weight,
                    None => votes.push((preset, weight, genre)),
                }
            }
            Some((preset, false)) if mainstream.is_none() => mainstream = Some(Match { preset, genre: genre.clone(), specific: false }),
            _ => {}
        }
    }
    // In the order the genres came, so the first of equals is the one whose genre came first.
    let ahead = votes.iter().copied().reduce(|best, next| if next.1 > best.1 { next } else { best });
    ahead.map(|(preset, _, genre)| Match { preset, genre: genre.to_owned(), specific: true }).or(mainstream)
}

/// "Lo-Fi Hip-Hop" as "lo fi hip hop".
fn plain(genre: &str) -> String {
    genre.to_lowercase().replace(['-', '_'], " ")
}

/// Whether `word` stands at the start or the end of a word of `genre`.
fn says(genre: &str, word: &str) -> bool {
    genre.match_indices(word).any(|(at, _)| {
        let starts = !genre[..at].ends_with(char::is_alphabetic);
        let ends = !genre[at + word.len()..].starts_with(char::is_alphabetic);
        starts || ends
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Mac's own table of genres (`Tests/AutoPresetTests.swift`).
    #[test]
    fn a_genre_asks_for_the_look_it_does_on_the_mac() {
        let specific = [
            (Preset::Club, "deep house, tech house, melodic techno, edm, progressive trance, psytrance, drum and bass, dubstep, uk garage, nu disco, ukrainian electronic"),
            (Preset::HipHop, "hip hop, Hip-Hop, rap, trap, uk drill, drift phonk, grime, ukrainian hip hop, russian trap, russian drill, russian emo rap"),
            (Preset::HipHop, "ukrainian trap, contemporary r&b, jazz rap, reggaeton, dancehall"),
            (Preset::Rock, "rock, alternative metal, pop punk, grunge, indie rock, krautrock, metalcore, russian post-punk, ukrainian rock, rap rock, nu metal"),
            (Preset::Rock, "garage rock, folk rock, emo"),
            (Preset::Chill, "ambient, lo-fi beats, lofi hip hop, chillwave, downtempo, new age, trip hop, soundtrack, video game score, electronica"),
            (Preset::Rainy, "sad lo-fi, sadcore, slowcore, sad rap, melancholia"),
            (Preset::Acoustic, "acoustic pop, indie folk, ukrainian folk, classical, neoclassical, jazz, singer-songwriter, russian bard, bossa nova"),
        ];
        for (wanted, genres) in specific {
            for genre in genres.split(", ") {
                assert_eq!(preset(genre), Some((wanted, true)), "{genre}");
            }
        }
        for genre in ["liquid funk", "crusade pop", "pop", "ukrainian pop", "russian pop", "k-pop", "indie", "neo soul"] {
            assert_eq!(preset(genre), Some((Preset::Balanced, false)), "{genre}");
        }
        for genre in ["polka", "", "scrapcore"] {
            assert_eq!(preset(genre), None, "{genre:?}");
        }
    }

    /// An artist's list, with the look it asks for and the genre that decided.
    type Artist = (&'static [&'static str], Option<(Preset, &'static str)>);

    /// Lists as Spotify has returned them for real artists, from the same tests.
    #[test]
    fn an_artists_genres_vote_and_the_one_that_decided_is_named() {
        let artists: [Artist; 12] = [
            (&["french house", "filter house", "electro"], Some((Preset::Club, "french house"))),
            (&["ukrainian hip hop", "ukrainian pop"], Some((Preset::HipHop, "ukrainian hip hop"))),
            (&["russian hip hop", "russian trap", "russian pop"], Some((Preset::HipHop, "russian hip hop"))),
            (&["ukrainian rock", "ukrainian pop", "ukrainian indie"], Some((Preset::Rock, "ukrainian rock"))),
            (&["pop", "dance pop"], Some((Preset::Club, "dance pop"))),
            (&["art pop", "pop"], Some((Preset::Balanced, "art pop"))),
            (&["indie pop", "chill pop", "bedroom pop"], Some((Preset::Chill, "chill pop"))),
            (&["alternative rock", "modern rock", "permanent wave", "rock"], Some((Preset::Rock, "alternative rock"))),
            (&["rap", "hip hop", "pop rap", "trap", "rock"], Some((Preset::HipHop, "rap"))),
            // A draw goes to the genre that is listed first.
            (&["rock", "trap"], Some((Preset::Rock, "rock"))),
            (&[], None),
            (&["polka"], None),
        ];
        for (genres, wanted) in artists {
            let genres: Vec<String> = genres.iter().map(|genre| (*genre).to_owned()).collect();
            let found = suits(&genres);
            assert_eq!(found.as_ref().map(|found| (found.preset, found.genre.as_str())), wanted, "{genres:?}");
        }
        assert!(!suits(&["pop".to_owned()]).unwrap().specific);
    }
}
