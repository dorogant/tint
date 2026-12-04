//! Choosing songs for a mix: what may play, how well it fits, and in which
//! order. Pure, so every rule is tested without a network or a player.

use std::collections::{HashMap, HashSet};

use crate::reccobeats::SEED_LIMIT;
use crate::recipe::Recipe;
use crate::song::{Features, Song, is_track_id};

/// A song a mix could play: where it came from and, once asked for, how it sounds.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub song: Song,
    pub features: Option<Features>,
    /// Which fetch brought it; later ones were seeded differently.
    pub batch: usize,
    /// Its place in that fetch's answer.
    pub order: usize,
}

/// What a mix leaves out whatever the mood.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Exclusions {
    /// Track IDs: the songs the mix started from, the songs it has played or
    /// queued, and the ones removed by hand.
    pub ids: HashSet<String>,
    /// Track IDs of liked songs, left out when the recipe says so.
    pub liked: HashSet<String>,
    /// Track IDs of songs Tint has played before, left out when the recipe says so.
    pub heard: HashSet<String>,
}

/// How far a song is from what was asked: the gaps in valence and in energy,
/// added. Zero when nothing was asked.
pub fn distance(features: &Features, recipe: &Recipe) -> f64 {
    recipe.mood.target().map_or(0.0, |target| (features.valence - target).abs())
        + recipe.energy.target().map_or(0.0, |target| (features.energy - target).abs())
}

/// Inside the bands of the mood and the energy asked for. A song nobody has
/// features for fits only a recipe that doesn't steer.
pub fn fits(features: Option<&Features>, recipe: &Recipe) -> bool {
    match features {
        Some(features) => recipe.mood.fits(features.valence) && recipe.energy.fits(features.energy),
        None => !recipe.steers(),
    }
}

/// Whether a song may play at all.
pub fn allowed(candidate: &Candidate, recipe: &Recipe, exclusions: &Exclusions) -> bool {
    let id = &candidate.song.id;
    if exclusions.ids.contains(id) {
        return false;
    }
    if recipe.liked == crate::recipe::Liked::LeaveOut && exclusions.liked.contains(id) {
        return false;
    }
    if recipe.skip_heard && exclusions.heard.contains(id) {
        return false;
    }
    // Can't be judged, so it plays only when nothing is being judged.
    let Some(features) = &candidate.features else { return !recipe.steers() };
    // A mix is music: a chapter of an audiobook isn't a quiet song.
    if features.is_spoken() {
        return false;
    }
    !(recipe.mood.refuses_misfits() && !recipe.mood.fits(features.valence))
}

/// The songs that may play, best first: nearest to the mood and energy, then
/// from the latest fetch (new neighbours before old leftovers), then in the
/// order the service gave.
pub fn ranked(pool: &[Candidate], recipe: &Recipe, exclusions: &Exclusions) -> Vec<Candidate> {
    let mut scored: Vec<(f64, &Candidate)> = pool
        .iter()
        .filter(|candidate| allowed(candidate, recipe, exclusions))
        .map(|candidate| (candidate.features.as_ref().map_or(0.0, |features| distance(features, recipe)), candidate))
        .collect();
    scored.sort_by(|(a_distance, a), (b_distance, b)| {
        a_distance.total_cmp(b_distance).then(b.batch.cmp(&a.batch)).then(a.order.cmp(&b.order))
    });
    scored.into_iter().map(|(_, candidate)| candidate.clone()).collect()
}

/// How many of the songs that may play sit inside the bands asked for.
pub fn fitting(pool: &[Candidate], recipe: &Recipe, exclusions: &Exclusions) -> usize {
    pool.iter().filter(|candidate| allowed(candidate, recipe, exclusions) && fits(candidate.features.as_ref(), recipe)).count()
}

/// The most songs one artist gets in a pick.
pub const PER_ARTIST: usize = 2;

/// Up to `count` songs from `ranked`, kept in rank order except where that
/// would put one artist twice in a row; no artist gets more than two. `after`
/// is the song the first pick follows. With a `budget_ms`, picking stops at
/// the song that reaches it, so a mix runs a little over its length, not under.
pub fn pick(ranked: &[Candidate], count: usize, after: Option<&Song>, budget_ms: Option<i64>) -> Vec<Candidate> {
    if budget_ms.is_some_and(|budget| budget <= 0) {
        return Vec::new();
    }
    let mut remaining: Vec<&Candidate> = ranked.iter().collect();
    let mut picked = Vec::new();
    let mut songs: HashMap<String, usize> = HashMap::new();
    let mut last: HashSet<String> = after.map(|song| song.artists.iter().map(|name| artist_key(name)).collect()).unwrap_or_default();
    let mut spent = 0;
    while picked.len() < count {
        // The best song left that neither repeats the artist before it nor is a third by its artist.
        let Some(index) = remaining.iter().position(|candidate| {
            !candidate.song.artists.iter().map(|name| artist_key(name)).any(|artist| last.contains(&artist) || songs.get(&artist).copied().unwrap_or(0) >= PER_ARTIST)
        }) else {
            break;
        };
        let next = remaining.remove(index);
        let artists: HashSet<String> = next.song.artists.iter().map(|name| artist_key(name)).collect();
        for artist in &artists {
            *songs.entry(artist.clone()).or_default() += 1;
        }
        last = artists;
        spent += next.song.duration_ms;
        picked.push(next.clone());
        if budget_ms.is_some_and(|budget| spent >= budget) {
            break;
        }
    }
    picked
}

pub fn artist_key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// The song playing as one a mix handed out, when Spotify plays it under
/// another ID (the same recording licensed for another country): same title
/// and at least one artist in common.
pub fn same(song: &Song, title: &str, artists: &[String]) -> bool {
    if song.title.is_empty() || artist_key(&song.title) != artist_key(title) {
        return false;
    }
    let theirs: HashSet<String> = artists.iter().map(|name| artist_key(name)).collect();
    song.artists.iter().any(|name| theirs.contains(&artist_key(name)))
}

/// One song a mix can start from, with how much it was listened to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seed {
    pub id: String,
    /// Times it appears in the source.
    pub plays: usize,
}

/// The songs a mix starts from and which of them seed each fetch.
///
/// ReccoBeats answers with songs around the seeds and ignores the mood asked
/// for, so the seeds are how a mix gets anywhere: while it steers, the songs
/// of the source that already fit are the seeds, and when none does, the
/// nearest songs found so far are ("stones": each fetch steps further toward
/// the mood). Every fetch takes the seeds used longest ago, so no two in a row
/// ask about the same neighbourhood.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seeds {
    /// Best first.
    pub source: Vec<Seed>,
    /// The fetch each seed last went into; never used is 0.
    last_used: HashMap<String, usize>,
    /// Seeds the service said it doesn't know.
    pub unknown: HashSet<String>,
    round: usize,
}

impl Seeds {
    /// `listened` is every play, newest first; a song played more than once
    /// appears more than once.
    pub fn new(listened: &[String]) -> Seeds {
        Seeds { source: Self::ordered(listened), ..Seeds::default() }
    }

    pub fn is_empty(&self) -> bool {
        !self.source.iter().any(|seed| !self.unknown.contains(&seed.id))
    }

    /// Every song of the source, for leaving them out of the mix.
    pub fn ids(&self) -> HashSet<String> {
        self.source.iter().map(|seed| seed.id.clone()).collect()
    }

    /// The most listened and the most recent first: a song scores its number
    /// of plays plus up to two points for recency (2 for the latest, 1 for the
    /// one before, ⅔, ½ …), so three plays this morning outrank one play just
    /// now, and among songs played once the latest leads.
    pub fn ordered(listened: &[String]) -> Vec<Seed> {
        let mut plays: HashMap<&str, usize> = HashMap::new();
        let mut first_seen: Vec<&str> = Vec::new();
        for id in listened.iter().map(String::as_str).filter(|id| is_track_id(id)) {
            let count = plays.entry(id).or_default();
            if *count == 0 {
                first_seen.push(id);
            }
            *count += 1;
        }
        let score = |recency: usize, id: &str| plays[id] as f64 + 2.0 / (1 + recency) as f64;
        let mut order: Vec<(usize, &str)> = first_seen.into_iter().enumerate().collect();
        order.sort_by(|&(a_recency, a), &(b_recency, b)| score(b_recency, b).total_cmp(&score(a_recency, a)).then(a_recency.cmp(&b_recency)));
        order.into_iter().map(|(_, id)| Seed { id: id.to_owned(), plays: plays[id] }).collect()
    }

    /// Up to five seeds for the next fetch; empty when the service knows none
    /// of the source. `features` are the source's, as far as they're known, and
    /// `stones` the songs the mix has found nearest to what's asked, nearest first.
    pub fn next(&mut self, recipe: &Recipe, features: &HashMap<String, Features>, stones: &[String]) -> Vec<String> {
        let known: Vec<&String> = self.source.iter().map(|seed| &seed.id).filter(|id| !self.unknown.contains(*id)).collect();
        if known.is_empty() {
            return Vec::new();
        }
        let mut candidates = known.clone();
        if recipe.steers() {
            let fitting: Vec<&String> = known.iter().copied().filter(|id| features.get(*id).is_some_and(|features| fits(Some(features), recipe))).collect();
            let stepping: Vec<&String> = stones.iter().filter(|id| !self.unknown.contains(*id)).collect();
            if !fitting.is_empty() {
                candidates = fitting;
            } else if !stepping.is_empty() {
                candidates = stepping;
            }
        }
        self.round += 1;
        let mut order: Vec<(usize, &String)> = candidates.into_iter().enumerate().collect();
        order.sort_by_key(|&(offset, id)| (self.last_used.get(id).copied().unwrap_or(0), offset));
        let chosen: Vec<String> = order.into_iter().take(SEED_LIMIT).map(|(_, id)| id.clone()).collect();
        for id in &chosen {
            self.last_used.insert(id.clone(), self.round);
        }
        chosen
    }

    /// The service knows none of these.
    pub fn drop_unknown(&mut self, ids: &[String]) {
        self.unknown.extend(ids.iter().cloned());
    }
}
