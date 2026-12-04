//! Whole mixes, driven by a fake player and stub sources: starting, following
//! the player, refills, steering, the length, letting go, where a mix starts,
//! only liked songs, failures and lookups. Ported from Tests/MixTests.swift.

mod common;

use std::collections::HashSet;

use common::fixtures::{CALM, POP};
use common::{Rig, lines, synthetic, tid, track};
use tint_mix::*;

fn ids(songs: &[Song]) -> Vec<String> {
    songs.iter().map(|song| song.id.clone()).collect()
}

#[test]
fn session() {
    let mut rig = Rig::new(|recipe| recipe.length = Length::Endless);
    assert!(rig.mix.state().phase == Phase::Idle && rig.seed_log().is_empty(), "nothing is asked of anyone before the button is pressed");
    rig.mix.create();
    assert_eq!(rig.mix.state().phase, Phase::Preparing, "pressing the button starts gathering");
    rig.settle();
    assert_eq!(rig.seed_log(), [rig.source[0..5].to_vec()], "one recommendation request, seeded by the five latest songs");
    assert_eq!(rig.catalog.get().target_log[0], (None, None), "with any mood no target is sent");
    let feature_log = rig.catalog.get().feature_log.clone();
    assert!(feature_log.len() == 1 && feature_log[0].len() == 90, "then features for the songs that came back");
    assert_eq!(rig.library.get().liked_checks.concat().len(), 90, "and which of them are liked, since liked songs are left out");
    assert!(
        rig.mix.state().phase == Phase::Starting && rig.player.started.len() == 1 && rig.player.queue.is_empty(),
        "the first song is started by itself and nothing is queued until it plays"
    );
    assert!(rig.upcoming().len() == AHEAD - 1 && rig.mix.state().origin == Some(Origin::Today), "twenty songs are chosen, from today's listening");
    let chosen: Vec<Song> = [rig.player.started[0].clone()].into_iter().chain(rig.upcoming()).collect();
    assert!(
        ids(&chosen).iter().collect::<HashSet<_>>().len() == chosen.len() && chosen.iter().all(|song| !rig.source.contains(&song.id)),
        "no song twice, and none of the songs it started from"
    );

    let now = rig.player.begin();
    rig.changed(now);
    assert!(rig.mix.state().phase == Phase::Running && rig.current().as_ref() == Some(&chosen[0]), "once the first song plays the mix is running");
    assert!(rig.player.queue == chosen[1..=2] && rig.queued() == rig.player.queue, "and the next two are in Spotify's queue, in order");
    assert_eq!(rig.upcoming(), chosen[3..], "the rest stays with the mix");

    // Song after song: the queue never holds more than two, and each change adds one.
    let mut order = vec![chosen[0].clone()];
    for step in 1..=6 {
        rig.next();
        order.push(rig.current().unwrap());
        assert!(rig.player.queue.len() == LOOKAHEAD && rig.queued() == rig.player.queue, "after song {step} the queue holds two again");
    }
    assert_eq!(order, chosen[0..=6], "songs play in the order they were chosen");
    assert_eq!(rig.mix.state().played_ms, 6 * 200_000, "the mix knows how much of it has played");
    assert_eq!(rig.player.started.len(), 1, "the mix starts playback once and never takes it again");

    // Pause and resume on the same song change nothing.
    let queued_before = rig.player.ever_queued.len();
    let mut paused = NowPlaying::new(rig.current().unwrap().uri());
    paused.is_playing = false;
    rig.changed(Some(paused.clone()));
    paused.is_playing = true;
    rig.changed(Some(paused));
    assert!(rig.player.ever_queued.len() == queued_before && rig.current().as_ref() == order.last(), "pausing and resuming adds nothing");

    // Previous: back to a song already played. What's queued is still owed, nothing is added.
    rig.changed(Some(NowPlaying::new(order[5].uri())));
    assert!(
        rig.current().as_ref() == Some(&order[5]) && rig.queued() == rig.player.queue && rig.player.ever_queued.len() == queued_before,
        "going back to an earlier song keeps the queue as it is"
    );
    // Skipping straight to the second queued song: the one passed over is done with.
    let skipped_to = rig.player.queue[1].clone();
    rig.player.advance();
    let now = rig.player.advance();
    rig.changed(now);
    assert!(
        rig.current() == Some(skipped_to) && rig.player.queue.len() == 2 && rig.queued() == rig.player.queue,
        "jumping over a queued song refills the queue to two"
    );

    // A row taken out by hand never plays.
    let unwanted = rig.upcoming()[2].clone();
    rig.mix.remove(&unwanted.id);
    assert!(!rig.upcoming().contains(&unwanted), "a removed song leaves what's next");
    rig.mix.remove(&rig.player.queue[0].id);
    assert_eq!(rig.queued().len(), 2, "a song already handed to Spotify can't be removed");
    for _ in 0..30 {
        rig.next();
    }
    assert!(!rig.player.ever_queued.contains(&unwanted), "and a removed song never comes back, through refills either");
    assert_eq!(ids(&rig.player.ever_queued).iter().collect::<HashSet<_>>().len(), rig.player.ever_queued.len(), "no song is queued twice in forty songs");
}

#[test]
fn refills() {
    let mut rig = Rig::new(|recipe| recipe.length = Length::Endless);
    rig.start();
    // 1 playing + 2 queued + 17 chosen. Another batch is due once fewer than ten remain unplayed.
    let mut fetched_at = Vec::new();
    for step in 1..=40 {
        let before = rig.seed_log().len();
        rig.next();
        if rig.seed_log().len() > before {
            fetched_at.push(step);
        }
        assert!(rig.player.queue.len() <= LOOKAHEAD, "the queue never holds more than two (step {step})");
        assert!(rig.queued().len() + rig.upcoming().len() >= LOW_WATER - 1, "the mix never runs low (step {step})");
    }
    assert_eq!(fetched_at.first(), Some(&10), "the first refill comes when nine songs remain ({fetched_at:?})");
    let log = rig.seed_log();
    assert!(log.len() >= 4 && log.iter().all(|seeds| seeds.len() == 5), "forty songs take several fetches, five seeds each ({})", log.len());
    assert!(log.windows(2).all(|pair| pair[0].iter().all(|seed| !pair[1].contains(seed))), "each fetch is seeded differently from the one before");
    assert_eq!(log.concat().into_iter().collect::<HashSet<_>>(), rig.source.iter().cloned().collect(), "and between them they use the whole source");
    assert!(rig.mix.state().phase == Phase::Running && rig.mix.state().problem.is_none(), "a mix that keeps going is still going after forty songs");
    // Songs from the newest fetch come next, ahead of leftovers from the first.
    let newest = log.len();
    assert!(rig.upcoming().last().unwrap().id.starts_with(&format!("b{newest}n")), "the newest songs join the end of what's next");

    // Songs heard before and liked songs are left out of what the service answers.
    let mut picky = Rig::new(|_| {});
    let first_batch = synthetic(1);
    picky.library.get().heard_ids = first_batch[0..10].iter().map(|line| line.id.clone()).collect();
    picky.library.get().liked_ids = first_batch[10..20].iter().map(|line| line.id.clone()).collect();
    picky.start();
    let offered: Vec<Song> = picky.player.started.iter().chain(&picky.player.queue).cloned().chain(picky.upcoming()).collect();
    {
        let library = picky.library.get();
        assert!(
            offered[0].id == first_batch[20].id && offered.iter().all(|song| !library.heard_ids.contains(&song.id) && !library.liked_ids.contains(&song.id)),
            "a mix opens with the first song that is neither heard nor liked"
        );
    }
    picky.steer(|recipe| recipe.skip_heard = false);
    assert_eq!(picky.upcoming()[0].id, first_batch[0].id, "switching 'nothing I've heard' off lets the heard songs in at once");
    picky.steer(|recipe| recipe.liked = Liked::Allow);
    assert!(picky.upcoming().iter().any(|song| song.id == first_batch[10].id), "and allowing liked songs lets those in");
    assert!(picky.player.started.len() == 1 && picky.player.queue.len() == 2, "neither switch touches what Spotify already has");

    // Liked songs allowed from the start: nobody is asked which songs are liked.
    let mut open = Rig::new(|recipe| recipe.liked = Liked::Allow);
    open.start();
    assert!(open.library.get().liked_checks.is_empty(), "with liked songs allowed their state is never asked for");
    open.steer(|recipe| recipe.liked = Liked::LeaveOut);
    assert_eq!(open.library.get().liked_checks.concat().len(), 87, "switching 'no liked songs' on asks about the candidates left");

    // Spotify can't say which songs are liked: the mix plays on and says so.
    let mut blind = Rig::new(|_| {});
    blind.library.get().spotify_fails = true;
    blind.start();
    assert!(blind.mix.state().phase == Phase::Running && blind.mix.state().liked_unchecked, "a mix still plays when liked songs can't be checked, and says so");
}

#[test]
fn steering() {
    // The source is pop; the service answers pop for it and quiet songs for anything quiet.
    let pop_ids: HashSet<String> = lines(&POP).into_iter().map(|line| line.id).collect();
    let mut rig = Rig::new(|recipe| recipe.length = Length::Endless);
    let source: HashSet<String> = rig.source.iter().cloned().collect();
    let in_source = source.clone();
    rig.catalog.respond(move |seeds, _| if seeds.iter().all(|seed| in_source.contains(seed)) { lines(&POP) } else { lines(&CALM) });
    rig.start();
    let handed_before = rig.player.queue.clone();
    let chosen_before = rig.upcoming();
    assert!(chosen_before.iter().all(|song| pop_ids.contains(&song.id)), "an unsteered mix plays what the service gave, in its order");

    rig.steer(|recipe| recipe.mood = recipe.mood.sadder().sadder());
    assert!(rig.mix.state().recipe.mood == Mood::Sad && rig.mix.state().draft.mood == Mood::Any, "a live control changes the running mix, not the questionnaire");
    assert!(
        rig.player.queue == handed_before && rig.queued() == handed_before && rig.player.started.len() == 1,
        "steering leaves the two songs Spotify already has"
    );
    let valence = |rig: &Rig, song: &Song| rig.features(song).map(|features| features.valence);
    assert!(
        !rig.upcoming().is_empty() && rig.upcoming().iter().all(|song| valence(&rig, song).unwrap_or(1.0) <= 0.40),
        "everything not yet handed out is chosen again: only sad songs are next"
    );
    assert_ne!(rig.upcoming(), chosen_before, "what was next before is replaced");
    let valences: Vec<f64> = rig.upcoming().iter().take(8).filter_map(|song| valence(&rig, song)).collect();
    assert_eq!(rig.seed_log().len(), 1, "enough of the songs already found are sad, so nothing is fetched");
    assert!(valences.windows(2).all(|pair| pair[0] <= pair[1]) && valences[0] < 0.1, "the saddest comes first ({valences:?})");

    // Calm as well: two of 88 pop songs are calm, so the mix has to look further.
    rig.steer(|recipe| recipe.energy = recipe.energy.calmer());
    let log = rig.seed_log();
    assert!(log.len() >= 2, "too few songs fit sad and calm, so more are fetched ({})", log.len());
    assert!(
        rig.catalog.get().feature_log.iter().any(|asked| !asked.is_empty() && asked.iter().all(|id| source.contains(id))),
        "the source's own features are asked for once the mix steers"
    );
    assert!(
        log[1].iter().all(|id| pop_ids.contains(id)) && log[1].len() <= 5,
        "with nothing sad and calm in the source, the best-fitting songs found so far are the seeds"
    );
    assert_eq!(rig.catalog.get().target_log.last(), Some(&(Some(0.0), Some(0.0))), "the targets are sent along");
    let calm_and_sad = |rig: &Rig, song: &Song| rig.features(song).is_some_and(|features| features.valence <= 0.40 && features.energy <= 0.50);
    let next: Vec<Song> = rig.upcoming().into_iter().take(10).collect();
    assert!(next.len() == 10 && next.iter().all(|song| calm_and_sad(&rig, song)), "and what's next is sad and calm");
    assert_eq!(rig.player.queue, handed_before, "still without touching Spotify's queue");
    // The change is heard after the two queued songs.
    rig.next();
    rig.next();
    rig.next();
    assert!(calm_and_sad(&rig, &rig.current().unwrap()), "the third song after the change is the first chosen under it");

    // Happier, all the way: cheerful songs only, and the sad ones gone.
    rig.steer(|recipe| {
        recipe.mood = Mood::Happy;
        recipe.energy = Energy::Any;
    });
    let upcoming = rig.upcoming();
    assert!(
        upcoming.len() >= 10 && upcoming.iter().all(|song| valence(&rig, song).unwrap_or(0.0) >= 0.60),
        "Happy leaves only cheerful songs next ({})",
        upcoming.len()
    );
    rig.steer(|recipe| {
        recipe.source = Source::Liked;
        recipe.length = Length::HalfHour;
        recipe.liked = Liked::Only;
    });
    let recipe = rig.mix.state().recipe;
    assert!(
        recipe.source == Source::Today && recipe.length == Length::Endless && recipe.liked == Liked::LeaveOut,
        "the source, the length and 'only liked songs' can't be changed while a mix plays"
    );

    // A source with a quiet song in it: that song seeds the calm mix, not the pop around it.
    let mut quiet = Rig::new(|recipe| recipe.energy = Energy::Calm);
    let quiet_seed = quiet.source[8].clone();
    {
        let mut catalog = quiet.catalog.get();
        for id in &quiet.source {
            let features = if *id == quiet_seed { Features::new(0.2, 0.2) } else { Features::new(0.7, 0.9) };
            catalog.features.insert(id.clone(), features);
        }
    }
    let calm_seed = quiet_seed.clone();
    quiet.catalog.respond(move |seeds, _| if seeds == [calm_seed.clone()] { lines(&CALM) } else { lines(&POP) });
    quiet.start();
    assert_eq!(quiet.seed_log()[0], [quiet_seed], "a calm mix is seeded by the calm song of the source");
    assert_eq!(
        quiet.catalog.get().feature_log[0].iter().cloned().collect::<HashSet<_>>(),
        quiet.source.iter().cloned().collect(),
        "after one request for the source's features"
    );
    let offered: Vec<Song> = quiet.player.started.iter().chain(&quiet.player.queue).cloned().chain(quiet.upcoming()).collect();
    assert!(offered.iter().all(|song| quiet.features(song).map_or(1.0, |features| features.energy) <= 0.50), "and plays calm songs from the first one");

    // A press while a fetch is still out: it applies, and the answer is chosen under it.
    let mut slow = Rig::new(|recipe| recipe.length = Length::Endless);
    slow.catalog.respond(|_, _| lines(&POP));
    slow.start();
    for _ in 0..9 {
        slow.next();
    }
    slow.catalog.get().holds = true;
    let now = slow.player.advance();
    slow.mix.player_changed(now.as_ref(), &mut slow.player);
    slow.catalog.wait_for_hold();
    assert!(slow.mix.state().is_choosing, "a refill under way shows");
    slow.mix.steer(|recipe| recipe.mood = Mood::Happy);
    let cheerful = |rig: &Rig| rig.upcoming().iter().all(|song| rig.features(song).map_or(0.0, |features| features.valence) >= 0.60);
    assert!(cheerful(&slow), "a press during a fetch re-chooses at once");
    slow.catalog.release();
    slow.settle();
    assert!(!slow.mix.state().is_choosing && cheerful(&slow), "and the songs that arrive are chosen under the new answers");
}

#[test]
fn length() {
    // Half an hour of 3:20 songs is nine songs.
    let mut rig = Rig::new(|recipe| recipe.length = Length::HalfHour);
    rig.start();
    assert_eq!(1 + rig.player.queue.len() + rig.upcoming().len(), 9, "half an hour is planned as nine songs");
    let mut played = 1;
    while rig.next() {
        played += 1;
    }
    assert!(
        played == 9 && rig.mix.state().length_reached() && rig.upcoming().is_empty() && rig.queued().is_empty(),
        "nine songs play and nothing is left ({played})"
    );
    assert_eq!(rig.seed_log().len(), 1, "a mix that fits in one batch fetches once");
    assert_eq!(rig.mix.state().phase, Phase::Running, "the last song is still the mix");
    let mut ended = NowPlaying::new(rig.current().unwrap().uri());
    ended.is_playing = false;
    rig.changed(Some(ended.clone()));
    assert_eq!(rig.mix.state().phase, Phase::Running, "pausing the last song doesn't end the mix");
    ended.at_end = true;
    rig.changed(Some(ended));
    assert!(rig.mix.state().phase == Phase::Idle && rig.mix.state().ending == Some(Ending::Complete), "the last song ending does");
    assert!(rig.player.ever_queued.len() == 8 && rig.player.started.len() == 1, "nine songs were handed out in all");

    // Whatever plays after the last song isn't a reason to call the mix interrupted.
    let mut other = Rig::new(|recipe| recipe.length = Length::HalfHour);
    other.start();
    while other.next() {}
    other.changed(Some(NowPlaying::new(format!("spotify:track:{}", tid("autoplay", 1)))));
    assert!(other.mix.state().phase == Phase::Idle && other.mix.state().ending == Some(Ending::Complete), "a song after the last one ends the mix as complete");

    // An hour is eighteen songs: one batch can't cover that with fewer than ten in hand, so a second comes.
    let mut hour = Rig::new(|_| {});
    hour.start();
    let mut count = 1;
    while hour.next() {
        count += 1;
    }
    assert!(count == 18 && hour.mix.state().length_reached(), "an hour of 3:20 songs is eighteen ({count})");
    assert_eq!(hour.mix.state().played_ms, 17 * 200_000, "seventeen of them are behind the last");
}

#[test]
fn letting_go() {
    let mut rig = Rig::new(|recipe| recipe.length = Length::Endless);
    rig.start();
    rig.next();
    let queued_before = rig.player.ever_queued.len();
    let fetches_before = rig.seed_log().len();
    // The listener plays an album: a song the mix never handed out.
    rig.changed(Some(NowPlaying {
        title: "Something else".into(),
        artists: vec!["Someone else".into()],
        ..NowPlaying::new(format!("spotify:track:{}", tid("album", 1)))
    }));
    assert!(rig.mix.state().phase == Phase::Idle && rig.mix.state().ending == Some(Ending::Replaced), "a song that isn't the mix's ends it");
    assert!(rig.upcoming().is_empty() && rig.queued().is_empty() && rig.current().is_none(), "and empties it");
    // The two songs Spotify still holds play later; the mix doesn't come back for them.
    for song in rig.player.queue.clone() {
        rig.changed(Some(NowPlaying::new(song.uri())));
    }
    assert!(
        rig.player.ever_queued.len() == queued_before && rig.player.started.len() == 1 && rig.seed_log().len() == fetches_before,
        "after letting go nothing is queued, started or fetched"
    );
    assert_eq!(rig.mix.state().phase, Phase::Idle, "its own leftover songs don't revive it");

    // Stop mix: the same, by hand.
    let mut stopped = Rig::new(|recipe| recipe.length = Length::Endless);
    stopped.start();
    stopped.mix.stop();
    assert!(
        stopped.mix.state().phase == Phase::Idle && stopped.mix.state().ending.is_none() && stopped.upcoming().is_empty(),
        "Stop returns to the questionnaire"
    );
    let before = stopped.player.ever_queued.len();
    while stopped.next() {}
    assert_eq!(stopped.player.ever_queued.len(), before, "and nothing is added to the queue afterwards");

    // The song from before the mix reports again while the first one loads: not a reason to end.
    let mut loading = Rig::new(|_| {});
    loading.player.playing_uri = Some(format!("spotify:track:{}", tid("before", 1)));
    loading.create();
    let mut old = NowPlaying::new(loading.player.playing_uri.clone().unwrap());
    old.is_playing = false;
    loading.changed(Some(old));
    assert_eq!(loading.mix.state().phase, Phase::Starting, "the song that was playing before doesn't end a mix that is starting");
    let now = loading.player.begin();
    loading.changed(now);
    assert!(loading.mix.state().phase == Phase::Running && loading.player.queue.len() == 2, "and the mix runs once its first song plays");

    // Spotify plays a queued song under another ID (the same recording, relinked).
    let owed = loading.player.queue[0].clone();
    loading.player.advance();
    let relinked = format!("spotify:track:{}", tid("relinked", 1));
    loading.changed(Some(NowPlaying { title: owed.title.to_uppercase(), artists: owed.artists.clone(), ..NowPlaying::new(relinked.clone()) }));
    assert!(
        loading.mix.state().phase == Phase::Running && loading.current() == Some(owed) && loading.player.queue.len() == 2,
        "a queued song played under another ID is still the mix's song"
    );
    loading.changed(Some(NowPlaying::new(relinked)));
    assert_eq!(loading.mix.state().phase, Phase::Running, "and is remembered under that ID");

    // Stopped while the first fetch is out: the answer is dropped.
    let mut early = Rig::new(|_| {});
    early.catalog.get().holds = true;
    early.mix.create();
    early.catalog.wait_for_hold();
    early.mix.stop();
    early.catalog.release();
    early.settle();
    assert!(
        early.mix.state().phase == Phase::Idle && early.player.started.is_empty() && early.upcoming().is_empty() && early.mix.state().problem.is_none(),
        "a mix stopped while gathering never starts"
    );
    early.start();
    assert!(early.mix.state().phase == Phase::Running && early.player.started.len() == 1, "and a new one can be made right after");
}

#[test]
fn sources() {
    // "Today" takes today's plays only. The rigs' clock is 08:00 UTC, and their
    // day starts at midnight UTC.
    let mut today = Rig::new(|_| {});
    today.library.get().plays = today.source.iter().enumerate().map(|(index, id)| (id.clone(), if index < 6 { 3600.0 } else { 30.0 * 3600.0 })).collect();
    today.create();
    assert!(
        today.mix.state().origin == Some(Origin::Today) && today.seed_log()[0].iter().collect::<HashSet<_>>() == today.source[0..5].iter().collect(),
        "today's mix starts from songs played since midnight"
    );
    let mut week = Rig::new(|recipe| recipe.source = Source::Week);
    {
        let mut library = week.library.get();
        library.plays = week.source.iter().enumerate().map(|(index, id)| (id.clone(), if index < 8 { (index + 1) as f64 * 86_400.0 * 0.8 } else { 30.0 * 86_400.0 })).collect();
        for _ in 0..3 {
            library.plays.push((week.source[5].clone(), 86_400.0));
        }
    }
    week.create();
    let log = week.seed_log();
    assert!(
        week.mix.state().origin == Some(Origin::Week) && log[0][0] == week.source[5] && !log[0].contains(&week.source[9]),
        "this week's mix starts from the last seven days, the most played first"
    );

    // Nothing played today: Spotify's recently played stands in, and the page can say so.
    let recent: Vec<String> = (0..8).map(|index| tid("rec", index)).collect();
    let mut empty = Rig::new(|_| {});
    {
        let mut library = empty.library.get();
        library.plays.clear();
        library.recent = recent.iter().cloned().chain([recent[0].clone()]).collect();
    }
    empty.start();
    assert!(
        empty.mix.state().origin == Some(Origin::RecentlyPlayed) && empty.mix.state().phase == Phase::Running,
        "an empty history falls back to Spotify's recently played"
    );
    assert_eq!(empty.seed_log()[0], recent[0..5], "seeded by its latest songs");
    assert!(empty.library.get().liked_pages_asked.is_empty(), "liked songs aren't read when recently played has enough");

    // Two songs today is too thin: they lead, and recently played fills in.
    let mut thin = Rig::new(|_| {});
    {
        let mut library = thin.library.get();
        library.plays = vec![(thin.source[0].clone(), 60.0), (thin.source[1].clone(), 120.0)];
        library.recent = recent.clone();
    }
    thin.create();
    assert!(
        thin.mix.state().origin == Some(Origin::RecentlyPlayed)
            && thin.seed_log()[0] == [thin.source[0].clone(), thin.source[1].clone(), recent[0].clone(), recent[1].clone(), recent[2].clone()],
        "a thin history keeps its own songs first and adds recently played"
    );

    // Neither: the newest liked songs.
    let mut liked = Rig::new(|_| {});
    {
        let mut library = liked.library.get();
        library.plays.clear();
        library.liked_tracks = (0..120).map(|index| track(&tid("lik", index), None, "Someone")).collect();
    }
    liked.start();
    assert!(liked.mix.state().origin == Some(Origin::Liked) && liked.mix.state().phase == Phase::Running, "with nothing played anywhere, liked songs are the start");
    assert!(
        liked.library.get().liked_pages_asked == [0, 50] && liked.seed_log()[0] == (0..5).map(|index| tid("lik", index)).collect::<Vec<_>>(),
        "the newest liked songs, and one more page of the library"
    );

    // Asked for liked songs outright.
    let mut asked = Rig::new(|recipe| recipe.source = Source::Liked);
    asked.library.get().liked_tracks = (0..30).map(|index| track(&tid("lik", index), None, "Someone")).collect();
    asked.create();
    assert!(
        asked.mix.state().origin == Some(Origin::Liked) && asked.library.get().liked_pages_asked == [0] && asked.seed_log()[0].iter().all(|id| id.starts_with("lik")),
        "'my liked songs' starts from them whatever was played today"
    );

    // Nothing at all.
    let mut nothing = Rig::new(|_| {});
    nothing.library.get().plays.clear();
    nothing.create();
    assert!(
        nothing.mix.state().phase == Phase::Idle && nothing.mix.state().problem == Some(Problem::NothingToStartFrom) && nothing.seed_log().is_empty(),
        "with no history, no recent plays and no liked songs the page says there's nothing to start from"
    );
    // Spotify unreachable, but Tint remembers three songs: enough to start.
    let mut offline = Rig::new(|recipe| recipe.liked = Liked::Allow);
    {
        let mut library = offline.library.get();
        library.plays = vec![(offline.source[0].clone(), 60.0), (offline.source[1].clone(), 120.0), (offline.source[2].clone(), 180.0)];
        library.spotify_fails = true;
    }
    offline.create();
    assert!(
        offline.mix.state().origin == Some(Origin::Today) && offline.mix.state().phase == Phase::Starting,
        "a thin history is still used when Spotify can't add to it"
    );

    // The service knows none of the first seeds: they're dropped and the next ones tried.
    let mut partial = Rig::new(|_| {});
    let unknown_first: HashSet<String> = partial.source[0..5].iter().cloned().collect();
    partial.catalog.get().unknown_seeds = unknown_first.clone();
    partial.start();
    let log = partial.seed_log();
    assert!(
        log.len() == 2 && log[1] == partial.source[5..10] && partial.mix.state().phase == Phase::Running,
        "seeds the service doesn't know are dropped and others tried ({:?})",
        log.iter().map(Vec::len).collect::<Vec<_>>()
    );
    for _ in 0..12 {
        partial.next();
    }
    assert!(partial.seed_log()[1..].iter().all(|seeds| seeds.iter().all(|seed| !unknown_first.contains(seed))), "and never sent again");
    let mut unknown = Rig::new(|_| {});
    unknown.catalog.get().unknown_seeds = unknown.source.iter().cloned().collect();
    unknown.create();
    assert!(
        unknown.mix.state().phase == Phase::Idle && unknown.mix.state().problem == Some(Problem::UnknownSongs) && unknown.player.started.is_empty(),
        "when it knows none of them the page says so ({:?})",
        unknown.mix.state().problem
    );
    assert_eq!(unknown.seed_log().len(), 3, "after trying every seed once");
}

#[test]
fn liked_only() {
    let mut rig = Rig::new(|recipe| {
        recipe.liked = Liked::Only;
        recipe.length = Length::Endless;
    });
    {
        let mut library = rig.library.get();
        library.liked_tracks = (0..230).map(|index| track(&tid("lik", index), Some(&format!("Liked {index}")), &format!("Artist {}", index % 60))).collect();
        library.heard_ids = [tid("lik", 0)].into();
    }
    {
        let mut catalog = rig.catalog.get();
        for index in 0..230 {
            catalog.features.insert(tid("lik", index), Features::new((index % 10) as f64 / 10.0, 0.5));
        }
    }
    rig.start();
    assert!(
        rig.mix.state().phase == Phase::Running && rig.seed_log().is_empty() && rig.catalog.get().feature_log.is_empty(),
        "only liked songs with any mood asks ReccoBeats nothing at all"
    );
    assert!(
        rig.library.get().liked_pages_asked == [0, 50] && rig.library.get().liked_checks.is_empty(),
        "it reads two pages of liked songs and doesn't ask which are liked"
    );
    let offered: Vec<Song> = rig.player.started.iter().chain(&rig.player.queue).cloned().chain(rig.upcoming()).collect();
    assert!(
        offered.iter().all(|song| song.id.starts_with("lik")) && !offered.iter().any(|song| song.id == tid("lik", 0)),
        "every song is a liked one, without the one already heard"
    );
    assert!(
        rig.mix.state().details.get(&offered[0].id).map(|track| track.name.clone()) == Some(offered[0].title.clone()) && rig.library.get().lookups.is_empty(),
        "liked songs come with their covers, so none is looked up"
    );
    rig.steer(|recipe| recipe.mood = Mood::Happy);
    assert!(
        rig.catalog.get().feature_log.concat().len() >= 97 && rig.seed_log().is_empty(),
        "steering asks for the features of the liked songs read so far, and still no recommendations"
    );
    assert!(
        !rig.upcoming().is_empty() && rig.upcoming().iter().all(|song| rig.features(song).map_or(0.0, |features| features.valence) >= 0.6),
        "and picks the cheerful ones"
    );
    for _ in 0..40 {
        rig.next();
    }
    let pages = rig.library.get().liked_pages_asked.clone();
    assert_eq!(pages.iter().copied().collect::<HashSet<_>>(), [0, 50, 100, 150, 200].into(), "more pages are read as the mix goes on, each once ({pages:?})");
    assert_eq!(pages.len(), 5, "no page is read twice");

    let mut none = Rig::new(|recipe| recipe.liked = Liked::Only);
    none.create();
    assert!(none.mix.state().phase == Phase::Idle && none.mix.state().problem == Some(Problem::NoLikedSongs), "with no liked songs the page says so");
    let mut few = Rig::new(|recipe| {
        recipe.liked = Liked::Only;
        recipe.mood = Mood::Sad;
    });
    few.library.get().liked_tracks = (0..6).map(|index| track(&tid("lik", index), None, "Someone")).collect();
    for index in 0..6 {
        few.catalog.get().features.insert(tid("lik", index), Features::new(0.9, 0.5));
    }
    few.create();
    assert!(
        few.mix.state().phase == Phase::Idle && few.mix.state().problem == Some(Problem::NothingFits),
        "six cheerful liked songs can't make a sad mix, and the page says nothing fits"
    );
}

#[test]
fn failures() {
    let mut offline = Rig::new(|_| {});
    offline.catalog.get().failure = Some(Failure::Unreachable("offline".into()));
    offline.create();
    assert!(matches!(offline.mix.state().problem, Some(Problem::Unreachable(_))), "no network is reported as unreachable");
    assert!(offline.mix.state().phase == Phase::Idle && offline.player.started.is_empty(), "and no mix starts");
    offline.catalog.get().failure = None;
    offline.start();
    assert!(offline.mix.state().phase == Phase::Running && offline.mix.state().problem.is_none(), "trying again once the network is back works");

    let mut busy = Rig::new(|_| {});
    busy.catalog.get().failure = Some(Failure::Busy);
    busy.create();
    assert_eq!(busy.mix.state().problem, Some(Problem::Busy), "a busy service is reported as busy");
    let mut refused = Rig::new(|_| {});
    refused.catalog.get().failure = Some(Failure::Rejected("getRecommendation.size: must be less than or equal to 100".into()));
    refused.create();
    assert_eq!(
        refused.mix.state().problem,
        Some(Problem::Service("getRecommendation.size: must be less than or equal to 100".into())),
        "a refused request carries its reason"
    );

    // The network drops while a mix plays: it keeps what it has, says so, and recovers.
    let mut rig = Rig::new(|recipe| recipe.length = Length::Endless);
    rig.start();
    for _ in 0..9 {
        rig.next();
    }
    rig.catalog.get().failure = Some(Failure::Unreachable("timed out".into()));
    rig.next();
    assert!(
        rig.mix.state().phase == Phase::Running && rig.mix.state().problem.is_some() && !rig.upcoming().is_empty(),
        "a failed refill leaves the mix playing what it has"
    );
    assert!(!rig.mix.state().is_choosing, "and isn't shown as still fetching");
    rig.catalog.get().failure = None;
    rig.mix.retry();
    rig.settle();
    assert!(rig.mix.state().problem.is_none() && rig.upcoming().len() >= LOW_WATER, "Try Again fetches and clears the message ({})", rig.upcoming().len());

    // Not connected: the first song can't start.
    let mut silent = Rig::new(|_| {});
    silent.player.connected = false;
    silent.create();
    assert!(silent.mix.state().phase == Phase::Idle && silent.mix.state().problem == Some(Problem::CannotPlay), "a player that refuses the first song is reported");
    // The connection drops mid-mix: songs stay with the mix until the queue takes them.
    let mut dropped = Rig::new(|recipe| recipe.length = Length::Endless);
    dropped.start();
    dropped.player.connected = false;
    let chosen = dropped.upcoming();
    dropped.next();
    assert!(dropped.upcoming() == chosen && dropped.queued().len() == 1, "a song the queue refused stays with the mix");
    dropped.player.connected = true;
    dropped.next();
    assert!(dropped.queued().len() == 2 && dropped.upcoming() == chosen[2..], "and is handed out when the queue takes songs again");

    // Nothing sad anywhere near: three fetches, then the page says nothing fits.
    let mut cheerful = Rig::new(|recipe| recipe.mood = Mood::Sad);
    cheerful.catalog.respond(|_, fetch| synthetic(fetch).into_iter().map(|line| common::Line { valence: 0.8, ..line }).collect());
    cheerful.create();
    assert!(
        cheerful.mix.state().phase == Phase::Idle && cheerful.mix.state().problem == Some(Problem::NothingFits) && cheerful.seed_log().len() == FETCHES_AT_ONCE,
        "a mood nothing fits is given up on after three fetches ({})",
        cheerful.seed_log().len()
    );

    // The questionnaire's answers are saved as they change, not the live ones.
    let mut saved = Rig::new(|recipe| {
        recipe.mood = Mood::Bright;
        recipe.length = Length::TwoHours;
    });
    let remembered = Recipe::load(&saved.recipe_path);
    assert!(remembered.mood == Mood::Bright && remembered.length == Length::TwoHours, "answers are remembered as they're given");
    saved.start();
    saved.steer(|recipe| recipe.mood = Mood::Sad);
    assert_eq!(Recipe::load(&saved.recipe_path).mood, Mood::Bright, "steering a running mix doesn't rewrite the remembered answers");
}

#[test]
fn details() {
    let mut rig = Rig::new(|_| {});
    rig.start();
    assert!(rig.library.get().lookups.is_empty() && rig.mix.state().details.is_empty(), "no song is looked up on Spotify until a row asks");
    let shown: Vec<Song> = [rig.current().unwrap()].into_iter().chain(rig.queued()).chain(rig.upcoming().into_iter().take(3)).collect();
    for song in shown.iter().chain(&shown) {
        rig.mix.want_details(&song.id);
    }
    rig.settle();
    assert_eq!(rig.library.get().lookups, ids(&shown), "the rows on screen are looked up once each, in order");
    assert!(shown.iter().all(|song| rig.mix.state().details.contains_key(&song.id)), "and kept");
    rig.mix.want_details(&shown[0].id);
    rig.settle();
    assert_eq!(rig.library.get().lookups.len(), shown.len(), "a song looked up once isn't asked for again");
    rig.library.get().spotify_fails = true;
    let missing = rig.upcoming()[5].clone();
    rig.mix.want_details(&missing.id);
    rig.settle();
    rig.library.get().spotify_fails = false;
    rig.mix.want_details(&missing.id);
    rig.settle();
    assert!(
        !rig.mix.state().details.contains_key(&missing.id) && rig.library.get().lookups.len() == shown.len(),
        "a lookup that failed isn't retried on every redraw"
    );
}
