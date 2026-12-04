//! The mix's parts without a session: the ReccoBeats client against answers
//! captured from the real service, the questionnaire's answers, seeds, filters,
//! ranking and the artist rules. Ported from Tests/MixTests.swift.

mod common;

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use common::fixtures::{self, POP};
use common::{lines, tid};
use tint_mix::answers::{failure, features, songs};
use tint_mix::*;

#[test]
fn client() {
    let answer = songs(fixtures::RECOMMENDATION.as_bytes()).unwrap();
    assert_eq!(answer.len(), 5, "a captured answer of five songs must give five");
    assert_eq!(
        answer[0],
        Song { id: "1IyV9GwfMVEVMymw8N4nsI".into(), title: "0801".into(), artists: vec!["Stray Kids".into()], duration_ms: 204_026 },
        "a song must come with its Spotify ID, title, artists and length"
    );
    assert_eq!(answer[0].uri(), "spotify:track:1IyV9GwfMVEVMymw8N4nsI", "a song's URI is built from its ID");
    assert!(
        answer.iter().all(|song| is_track_id(&song.id) && !song.title.is_empty() && !song.artists.is_empty() && song.duration_ms > 0),
        "every song of the answer must be complete"
    );

    let found = features(fixtures::FEATURES.as_bytes()).unwrap();
    assert!(found.len() == 3 && !found.contains_key("0000000000000000000000"), "an ID the service doesn't know is simply missing");
    assert_eq!(
        found["7qiZfU4dY1lWllzX7mPBI3"],
        Features { valence: 0.931, energy: 0.652, speechiness: 0.0802 },
        "features must carry valence and energy"
    );
    assert_eq!(features(fixtures::NOTHING.as_bytes()).unwrap(), HashMap::new(), "an empty answer is no features, not an error");
    assert_eq!(songs(b"<html>"), Err(Failure::Unreadable), "a body that isn't the answer must be an error");
    // One entry without a link costs only itself.
    let odd = r#"{"content":[{"trackTitle":"No link"},{"trackTitle":"Fine","artists":[{"name":"A"}],"durationMs":1000,"href":"https://open.spotify.com/track/7qiZfU4dY1lWllzX7mPBI3"},{"trackTitle":"Again","href":"https://open.spotify.com/track/7qiZfU4dY1lWllzX7mPBI3"}]}"#;
    assert_eq!(songs(odd.as_bytes()).unwrap().iter().map(|song| song.title.as_str()).collect::<Vec<_>>(), ["Fine"], "a broken entry and a repeated song are skipped");

    assert_eq!(failure(400, fixtures::UNKNOWN_SEEDS.as_bytes()), Failure::UnknownSeeds, "status 4002 means the seeds aren't known");
    assert_eq!(
        failure(400, fixtures::TOO_MANY_SEEDS.as_bytes()),
        Failure::Rejected("getRecommendation.seeds: size must be between 1 and 5".into()),
        "status 4004 carries what was wrong"
    );
    assert_eq!(
        failure(400, fixtures::SIZE_TOO_LARGE.as_bytes()),
        Failure::Rejected("getRecommendation.size: must be less than or equal to 100".into()),
        "a size over 100 is named too"
    );
    assert_eq!(failure(429, b""), Failure::Busy, "429 is the service being busy");
    assert_eq!(failure(503, b"gateway"), Failure::Server(503), "5xx is the server's fault");

    let seeds: Vec<String> = (0..7).map(|index| tid("seed", index)).collect();
    let mut asked = seeds.clone();
    asked.extend([seeds[0].clone(), "spotify:local:x".into(), String::new()]);
    let url = recommendation_url(&asked, SIZE_LIMIT, Some(0.35), None).unwrap();
    assert_eq!(
        url,
        format!("https://api.reccobeats.com/v1/track/recommendation?size=100&seeds={}&valence=0.35", seeds[..5].join(",")),
        "a request asks for 100 around at most five distinct track IDs"
    );
    assert_eq!(recommendation_url(&["not an id".into()], SIZE_LIMIT, None, None), None, "without a track ID there is no request");
    let both = recommendation_url(&seeds[..1], 500, Some(1.7), Some(0.25)).unwrap();
    assert!(both.ends_with(&format!("?size=100&seeds={}&valence=1.00&energy=0.25", seeds[0])), "size and targets stay inside what the service takes ({both})");
    let mut ids: Vec<String> = (0..93).map(|index| tid("f", index)).collect();
    ids.extend([tid("f", 3), "nope".into()]);
    let batches = feature_urls(&ids);
    let sizes: Vec<usize> = batches.iter().map(|url| url.split_once('?').unwrap().1.split(',').count()).collect();
    assert_eq!(sizes, [40, 40, 13], "features are asked for forty at a time, each ID once");
    assert!(batches[0].starts_with(&format!("https://api.reccobeats.com/v1/audio-features?ids={},", tid("f", 0))), "features go to the audio-features endpoint");
    assert!(feature_urls(&[]).is_empty(), "no IDs, no request");
    assert!(
        track_id("spotify:track:7qiZfU4dY1lWllzX7mPBI3") == Some("7qiZfU4dY1lWllzX7mPBI3")
            && track_id("https://open.spotify.com/track/7qiZfU4dY1lWllzX7mPBI3?si=1") == Some("7qiZfU4dY1lWllzX7mPBI3")
            && track_id("spotify:episode:7qiZfU4dY1lWllzX7mPBI3").is_none()
            && track_id("spotify:local:a:b:c:1").is_none(),
        "only catalogue tracks have an ID to send"
    );
}

type Answer = Box<dyn Fn(&str) -> (Vec<u8>, u16) + Send>;

/// Hands canned answers to the ReccoBeats client and keeps the requests.
struct StubTransport {
    requests: Mutex<Vec<String>>,
    answer: Mutex<Answer>,
}

impl Transport for StubTransport {
    fn get(&self, url: &str) -> Result<(Vec<u8>, u16), String> {
        self.requests.lock().unwrap().push(url.to_owned());
        Ok((self.answer.lock().unwrap())(url))
    }
}

#[test]
fn transport() {
    let client = ReccoBeats::with(StubTransport {
        requests: Mutex::new(Vec::new()),
        answer: Mutex::new(Box::new(|url: &str| {
            if url.contains("recommendation") { (fixtures::RECOMMENDATION.into(), 200) } else { (fixtures::FEATURES.into(), 200) }
        })),
    });
    let requests = || client.transport().requests.lock().unwrap().clone();
    let answer = client.recommendations(&[tid("s", 1)], None, Some(0.8)).unwrap();
    assert!(answer.len() == 5 && requests().last().unwrap().ends_with(&format!("?size=100&seeds={}&energy=0.80", tid("s", 1))), "the client sends one request and reads the songs");
    let ids: Vec<String> = (0..81).map(|index| tid("f", index)).collect();
    let found = client.features(&ids).unwrap();
    assert!(found.len() == 3 && requests().len() == 4, "81 songs take three feature requests");
    assert!(requests().iter().all(|url| url.starts_with("https://api.reccobeats.com/")), "everything goes to ReccoBeats");

    let fail = |status: u16, body: &'static str| {
        *client.transport().answer.lock().unwrap() = Box::new(move |_| (body.into(), status));
        client.recommendations(&[tid("s", 1)], None, None).err()
    };
    assert_eq!(fail(400, fixtures::UNKNOWN_SEEDS), Some(Failure::UnknownSeeds), "unknown seeds reach the caller as such");
    assert_eq!(
        fail(400, fixtures::TOO_MANY_SEEDS),
        Some(Failure::Rejected("getRecommendation.seeds: size must be between 1 and 5".into())),
        "a refused request reaches the caller with its reason"
    );
    assert_eq!(fail(200, "{}"), Some(Failure::Unreadable), "a 200 without songs is unreadable");
    assert_eq!(fail(502, ""), Some(Failure::Server(502)), "a server error reaches the caller");
}

#[test]
fn recipe() {
    let path = common::scratch("recipe").join("mix.json");
    let fresh = Recipe::load(&path);
    assert!(
        fresh.source == Source::Today && fresh.liked == Liked::LeaveOut && fresh.skip_heard && fresh.mood == Mood::Any && fresh.energy == Energy::Any && fresh.length == Length::Hour,
        "the questionnaire starts on today, no liked songs, nothing heard, any mood, any energy, an hour"
    );
    let recipe = Recipe { source: Source::Week, liked: Liked::Only, skip_heard: false, mood: Mood::Sad, energy: Energy::Energetic, length: Length::Endless };
    recipe.save(&path);
    assert_eq!(Recipe::load(&path), recipe, "answers must come back as they were saved");
    std::fs::write(&path, r#"{"mood":4,"length":"a fortnight","liked":"allow"}"#).unwrap();
    let partial = Recipe::load(&path);
    assert!(
        partial.mood == Mood::Happy && partial.liked == Liked::Allow && partial.length == Length::Hour && partial.source == Source::Today,
        "answers saved by another build keep what is understood and default the rest"
    );
    // The Mac's own encoding, field for field.
    assert_eq!(Recipe::from_json(r#"{"source":"week","liked":"leaveOut","skipHeard":false,"mood":0,"energy":2,"length":"twoHours"}"#),
        Recipe { source: Source::Week, liked: Liked::LeaveOut, skip_heard: false, mood: Mood::Sad, energy: Energy::Energetic, length: Length::TwoHours });
    assert!(
        Mood::Sad.sadder() == Mood::Sad && Mood::Sad.happier() == Mood::Mellow && Mood::Happy.happier() == Mood::Happy && Energy::Any.calmer() == Energy::Calm && Energy::Energetic.livelier() == Energy::Energetic,
        "the live controls move one stop and stop at the ends"
    );
    assert!(Length::HalfHour.milliseconds() == Some(1_800_000) && Length::Endless.milliseconds().is_none(), "lengths are half an hour, one, two, or none");
    assert!(!Recipe::default().steers() && recipe.steers(), "a recipe steers once a mood or an energy is asked for");
}

#[test]
fn seeds() {
    let (a, b, c, d) = (tid("a", 0), tid("b", 0), tid("c", 0), tid("d", 0));
    // Newest first: d once just now, c once before it, a three times earlier, b once at the start.
    let listened = [d.clone(), c.clone(), a.clone(), a.clone(), a.clone(), b.clone(), "spotify:local".into(), String::new()];
    let ordered: Vec<String> = Seeds::ordered(&listened).into_iter().map(|seed| seed.id).collect();
    assert_eq!(ordered, [a.clone(), d.clone(), c.clone(), b.clone()], "three plays outrank one newer play, then the newer first");
    assert_eq!(Seeds::ordered(&listened[..6])[0].plays, 3, "a seed knows how often it was played");

    let ids: Vec<String> = (0..12).map(|index| tid("s", index)).collect();
    let none = HashMap::new();
    let any = Recipe::default();
    let mut seeds = Seeds::new(&ids);
    let first = seeds.next(&any, &none, &[]);
    let second = seeds.next(&any, &none, &[]);
    let third = seeds.next(&any, &none, &[]);
    let fourth = seeds.next(&any, &none, &[]);
    assert!(first == ids[0..5] && second == ids[5..10], "each fetch takes the next five of the source");
    assert_eq!(third, [ids[10].clone(), ids[11].clone(), ids[0].clone(), ids[1].clone(), ids[2].clone()], "then the two never used and the three used longest ago");
    assert!(fourth.iter().all(|id| !third.contains(id)), "no two fetches in a row share a seed while the source allows");
    assert_eq!(seeds.ids(), ids.iter().cloned().collect::<HashSet<_>>(), "every song of the source is known, to keep it out of the mix");

    let mut small = Seeds::new(&ids[0..3]);
    assert!(small.next(&any, &none, &[]) == ids[0..3] && small.next(&any, &none, &[]).len() == 3, "a source of three gives all three every time");
    small.drop_unknown(&ids[0..2]);
    assert!(small.next(&any, &none, &[]) == [ids[2].clone()] && !small.is_empty(), "seeds the service doesn't know are never offered again");
    small.drop_unknown(&ids[2..3]);
    assert!(small.next(&any, &none, &[]).is_empty() && small.is_empty(), "with no seed left there is nothing to ask");
    assert!(Seeds::new(&[]).is_empty(), "an empty source has no seeds");

    // Steering: the songs of the source that already fit lead; without any, the stones.
    let sad = Recipe { mood: Mood::Sad, ..Recipe::default() };
    let features: HashMap<String, Features> = [
        (ids[7].clone(), Features::new(0.1, 0.3)),
        (ids[9].clone(), Features::new(0.3, 0.9)),
        (ids[0].clone(), Features::new(0.9, 0.9)),
    ]
    .into();
    let mut steering = Seeds::new(&ids);
    assert_eq!(steering.next(&sad, &features, &[]), [ids[7].clone(), ids[9].clone()], "a sad mix is seeded by the sad songs of the source");
    assert_eq!(steering.next(&sad, &features, &[tid("x", 1)]), [ids[7].clone(), ids[9].clone()], "and keeps to them while there are any");
    let stones: Vec<String> = (0..7).map(|index| tid("stone", index)).collect();
    let mut stepping = Seeds::new(&ids);
    let cheerful: HashMap<String, Features> = [(ids[0].clone(), Features::new(0.9, 0.9))].into();
    let step1 = stepping.next(&sad, &cheerful, &stones);
    let step2 = stepping.next(&sad, &cheerful, &stones);
    assert!(
        step1 == stones[0..5] && step2 == [stones[5].clone(), stones[6].clone(), stones[0].clone(), stones[1].clone(), stones[2].clone()],
        "with nothing sad in the source, the best-fitting songs found so far seed the next fetch, in rotation"
    );
    assert_eq!(stepping.next(&sad, &cheerful, &[]), ids[0..5], "with neither, the source as it is");
    assert!(stepping.next(&any, &features, &stones).iter().all(|id| ids.contains(id)), "a mix that doesn't steer always starts from the source");
}

fn candidate(id: &str, valence: Option<f64>, energy: f64, artists: Option<&[&str]>, batch: usize, order: usize, ms: i64) -> Candidate {
    Candidate {
        song: Song {
            id: id.into(),
            title: format!("Title {id}"),
            artists: artists.map_or_else(|| vec![format!("Artist {id}")], |names| names.iter().map(|name| (*name).into()).collect()),
            duration_ms: ms,
        },
        features: valence.map(|valence| Features::new(valence, energy)),
        batch,
        order,
    }
}

fn plain(id: &str, valence: Option<f64>) -> Candidate {
    candidate(id, valence, 0.5, None, 1, 0, 200_000)
}

#[test]
fn filters() {
    let (seed, played, liked, heard, fresh) = (tid("seed", 1), tid("played", 1), tid("liked", 1), tid("heard", 1), tid("plain", 1));
    let exclusions = Exclusions { ids: [seed.clone(), played.clone()].into(), liked: [liked.clone()].into(), heard: [heard.clone()].into() };
    // Talk isn't music, whatever was asked: a chapter of an audiobook is as
    // calm and as sad as anything, and a quiet mix used to rank it first.
    let spoken = |speechiness: f64| Candidate {
        song: Song { id: fresh.clone(), title: "Kapitel 14".into(), artists: vec!["Hörspiel".into()], duration_ms: 185_000 },
        features: Some(Features { valence: 0.2, energy: 0.2, speechiness }),
        batch: 0,
        order: 0,
    };
    let quiet = Recipe { mood: Mood::Sad, ..Recipe::default() };
    assert!(
        !allowed(&spoken(0.93), &quiet, &Exclusions::default()) && !allowed(&spoken(0.93), &Recipe::default(), &Exclusions::default()),
        "a track that is all speech must never play"
    );
    assert!(allowed(&spoken(0.4), &quiet, &Exclusions::default()), "a song with a lot of words is still a song");

    let mut recipe = Recipe::default();
    let check = |recipe: &Recipe, id: &str, valence: Option<f64>| allowed(&plain(id, valence), recipe, &exclusions);
    assert!(check(&recipe, &fresh, Some(0.5)), "a new song may play");
    assert!(!check(&recipe, &seed, Some(0.5)), "the songs the mix starts from are left out");
    assert!(!check(&recipe, &played, Some(0.5)), "a song already in the mix is left out");
    assert!(!check(&recipe, &liked, Some(0.5)) && !check(&recipe, &heard, Some(0.5)), "liked and heard songs are left out by default");
    recipe.liked = Liked::Allow;
    recipe.skip_heard = false;
    assert!(check(&recipe, &liked, Some(0.5)) && check(&recipe, &heard, Some(0.5)), "and let in when the answers say so");
    assert!(!check(&recipe, &seed, Some(0.5)) && !check(&recipe, &played, Some(0.5)), "the seeds and the songs already in the mix stay out whatever the answers");
    assert!(check(&recipe, &fresh, None), "a song without features plays when mood and energy are both Any");
    recipe.energy = Energy::Calm;
    assert!(!check(&recipe, &fresh, None), "and not once the mix steers by energy");
    recipe.energy = Energy::Any;
    recipe.mood = Mood::Mellow;
    assert!(!check(&recipe, &fresh, None) && check(&recipe, &fresh, Some(0.95)), "Mellow ranks a cheerful song low but doesn't refuse it");
    recipe.mood = Mood::Sad;
    assert!(check(&recipe, &fresh, Some(0.40)) && !check(&recipe, &fresh, Some(0.41)), "Sad refuses everything above 0.40");
    recipe.mood = Mood::Happy;
    assert!(check(&recipe, &fresh, Some(0.60)) && !check(&recipe, &fresh, Some(0.59)), "Happy refuses everything below 0.60");
    recipe.mood = Mood::Any;
    recipe.energy = Energy::Energetic;
    assert!(
        check(&recipe, &fresh, Some(0.5)) && !fits(Some(&Features::new(0.5, 0.5)), &recipe) && fits(Some(&Features::new(0.5, 0.6)), &recipe),
        "Energetic fits from 0.60 and refuses nothing"
    );
    assert!(fits(None, &Recipe::default()) && !fits(None, &recipe), "a song without features fits only a mix that doesn't steer");
    for (mood, low, high) in [(Mood::Sad, 0.0, 0.40), (Mood::Mellow, 0.15, 0.55), (Mood::Any, 0.0, 1.0), (Mood::Bright, 0.45, 0.85), (Mood::Happy, 0.60, 1.0)] {
        let fitting: Vec<f64> = (0..=100).map(|step| step as f64 / 100.0).filter(|valence| mood.fits(*valence)).collect();
        assert!((fitting[0] - low).abs() < 0.001 && (fitting[fitting.len() - 1] - high).abs() < 0.001, "{mood:?} fits {low}…{high}");
    }
}

fn pop_pool(with_features: bool) -> Vec<Candidate> {
    lines(&POP)
        .into_iter()
        .enumerate()
        .map(|(order, line)| Candidate {
            features: with_features.then(|| Features::new(line.valence, line.energy)),
            song: common::song(&line),
            batch: 1,
            order,
        })
        .collect()
}

#[test]
fn ranking() {
    let none = Exclusions::default();
    let mut recipe = Recipe::default();
    // Any: the latest fetch first, each in the order the service gave.
    let mixed = [
        candidate(&tid("a", 1), Some(0.9), 0.5, None, 1, 1, 200_000),
        candidate(&tid("b", 1), Some(0.1), 0.5, None, 2, 1, 200_000),
        candidate(&tid("c", 1), Some(0.5), 0.5, None, 2, 0, 200_000),
        candidate(&tid("d", 1), None, 0.5, None, 1, 0, 200_000),
    ];
    let order: String = ranked(&mixed, &recipe, &none).iter().map(|candidate| &candidate.song.id[..1]).collect();
    assert_eq!(order, "cbda", "with nothing asked the newest fetch leads, in the service's order");
    recipe.mood = Mood::Sad;
    recipe.energy = Energy::Calm;
    let pool = pop_pool(true);
    let sad = ranked(&pool, &recipe, &none);
    let distances: Vec<f64> = sad.iter().map(|candidate| distance(candidate.features.as_ref().unwrap(), &recipe)).collect();
    assert!(
        !sad.is_empty() && sad.len() < 30 && sad.iter().all(|candidate| candidate.features.unwrap().valence <= 0.40),
        "of 88 real pop songs only the sad ones are left for a sad mix ({})",
        sad.len()
    );
    assert!(distances.windows(2).all(|pair| pair[0] <= pair[1]), "and they come nearest to sad and calm first");
    assert!((distance(&Features::new(0.25, 0.45), &recipe) - 0.70).abs() < 0.0001, "distance adds the gaps in valence and in energy");
    assert!(fitting(&pool, &recipe, &none) < 5, "almost none of them is calm as well");
    recipe.mood = Mood::Any;
    recipe.energy = Energy::Energetic;
    let lively = ranked(&pool, &recipe, &none);
    assert!(
        lively.len() == 88
            && lively[0].features.unwrap().energy >= lively[87].features.unwrap().energy
            && lively[..15].iter().all(|candidate| candidate.features.unwrap().energy >= 0.6),
        "Energetic keeps all 88 and puts the liveliest first"
    );
    assert_eq!(distance(&Features::new(0.3, 0.9), &Recipe::default()), 0.0, "with nothing asked every song is equally near");
}

#[test]
fn artists() {
    let same_artist: Vec<Candidate> = (0..5).map(|index| candidate(&tid("x", index), Some(0.5), 0.5, Some(&["Bad Bunny"]), 1, index, 200_000)).collect();
    let others: Vec<Candidate> =
        (0..6).map(|index| candidate(&tid("y", index), Some(0.5), 0.5, Some(&[format!("Other {index}").as_str()]), 1, 10 + index, 200_000)).collect();
    let both: Vec<Candidate> = same_artist.iter().chain(&others).cloned().collect();
    let picked = pick(&both, 8, None, None);
    let names: Vec<&str> = picked.iter().map(|candidate| candidate.song.artists[0].as_str()).collect();
    assert_eq!(names.iter().filter(|name| **name == "Bad Bunny").count(), 2, "one artist gets two songs of a pick, not five ({names:?})");
    assert!(names.windows(2).all(|pair| pair[0] != pair[1]), "and never two in a row ({names:?})");
    assert!(picked[0].song.id == tid("x", 0) && picked.len() == 8, "the best-ranked still leads, and the pick is full");
    let after = pick(&both, 3, Some(&same_artist[4].song), None);
    assert_eq!(after[0].song.artists, ["Other 0"], "a pick doesn't open with the artist of the song before it");
    let featured = [
        candidate(&tid("f", 1), Some(0.5), 0.5, Some(&["A", "B"]), 1, 0, 200_000),
        candidate(&tid("f", 2), Some(0.5), 0.5, Some(&["C", "b "]), 1, 0, 200_000),
        candidate(&tid("f", 3), Some(0.5), 0.5, Some(&["D"]), 1, 0, 200_000),
        candidate(&tid("f", 4), Some(0.5), 0.5, Some(&["B"]), 1, 0, 200_000),
        candidate(&tid("f", 5), Some(0.5), 0.5, Some(&["E", "B"]), 1, 0, 200_000),
    ];
    let chosen: Vec<String> = pick(&featured, 5, None, None).iter().map(|candidate| format!("f{}", &candidate.song.id[21..])).collect();
    assert_eq!(chosen, ["f1", "f3", "f2"], "a featured artist counts, however the name is cased");
    assert_eq!(pick(&same_artist, 5, None, None).len(), 1, "with one artist only, one song is all a pick can take");
    let timed: Vec<Candidate> = (0..10).map(|index| candidate(&tid("t", index), Some(0.5), 0.5, None, 1, index, 240_000)).collect();
    assert_eq!(pick(&timed, 10, None, Some(600_000)).len(), 3, "a pick stops at the song that reaches the time left (3 × 4 min for 10 min)");
    assert!(pick(&timed, 10, None, Some(0)).is_empty() && pick(&timed, 0, None, None).is_empty(), "no time or no room, no pick");
    // The real answer has two artists twice; neither ends up back to back.
    let real = pick(&pop_pool(false), 88, None, None);
    let mut counts: HashMap<String, usize> = HashMap::new();
    for candidate in &real {
        for artist in candidate.song.artists.iter().map(|name| artist_key(name)).collect::<HashSet<_>>() {
            *counts.entry(artist).or_default() += 1;
        }
    }
    assert!(real.len() > 70 && counts.values().all(|count| *count <= 2), "a real answer keeps to two songs an artist ({} picked)", real.len());
    assert!(
        real.windows(2).all(|pair| {
            let first: HashSet<String> = pair[0].song.artists.iter().map(|name| artist_key(name)).collect();
            pair[1].song.artists.iter().all(|name| !first.contains(&artist_key(name)))
        }),
        "and never the same artist twice running"
    );
    let song = Song { id: tid("a", 1), title: "Blinding Lights".into(), artists: vec!["The Weeknd".into()], duration_ms: 1 };
    assert!(
        same(&song, "blinding lights ", &["Someone".into(), "the weeknd".into()]) && !same(&song, "Blinding Lights", &["A cover band".into()]),
        "a song is recognised under another ID by its title and an artist, not by its title alone"
    );
}
