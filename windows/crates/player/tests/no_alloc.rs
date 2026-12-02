//! Tint on Windows plays beside a game, so what happens many times a second must
//! not reach for memory: the engine's small events, the position asked every
//! frame, a volume drag, a seek, the tick. One test, so that nothing else in
//! this binary allocates on its thread while it counts.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use tint_player::{CoreEvent, DEFAULT_VOLUME, Engine, PlayRequest, Player, RepeatMode, TrackInfo};

struct Counting;

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static WATCHED: Cell<bool> = const { Cell::new(false) };
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if WATCHED.try_with(Cell::get).unwrap_or(false) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: the caller's contract is passed on unchanged.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: `pointer` came from `System.alloc` above with this layout.
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if WATCHED.try_with(Cell::get).unwrap_or(false) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: `pointer` came from `System.alloc` above with this layout.
        unsafe { System.realloc(pointer, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// An engine that does nothing, so that only the player's own work is counted.
/// What the real one does with a command (a few bytes of JSON) is tint-soloist's.
struct Silent;

impl Engine for Silent {
    fn start(&self, _: &str, _: u16) {}
    fn log_out(&self) {}
    fn load(&self, _: &PlayRequest) -> bool {
        true
    }
    fn play(&self) {}
    fn pause(&self) {}
    fn next(&self) {}
    fn previous(&self) {}
    fn seek(&self, _: u32) {}
    fn set_shuffle(&self, _: bool) {}
    fn set_repeat(&self, _: RepeatMode) {}
    fn set_volume(&self, volume: u16) -> u16 {
        volume
    }
    fn transfer_playback(&self) {}
    fn add_to_queue(&self, _: &str) -> bool {
        true
    }
}

const ROUNDS: usize = 200;

#[test]
fn events_position_and_drags_allocate_nothing() {
    let song = TrackInfo {
        uri: "spotify:track:first".into(),
        name: "Synthetic first".into(),
        artists: Vec::new(),
        album: Some("Synthetic album".into()),
        duration_ms: 180000.0,
        explicit: false,
        cover_url: Some("https://example.invalid/cover".into()),
    };
    let mut now = Instant::now();
    let mut player = Player::new(Silent, DEFAULT_VOLUME, now);
    player.connect_soloist("synthetic-key", now);
    player.apply(CoreEvent::Connected { username: "Synthetic listener".into() }, now);
    player.apply(CoreEvent::Track(song.clone()), now);
    player.apply(CoreEvent::Playing { position_ms: 0.0 }, now);

    // The events exist before the count starts: making them is the engine's
    // work, and what is measured is what the player does with them.
    let mut events = Vec::new();
    for round in 0..ROUNDS {
        let at = round as f64 * 100.0;
        events.push(CoreEvent::Position { position_ms: at });
        events.push(CoreEvent::Track(song.clone()));
        events.push(CoreEvent::Playing { position_ms: at + 1.0 });
        events.push(CoreEvent::Volume { volume: (round * 300) as u16 });
        events.push(CoreEvent::Shuffle { shuffle: round % 2 == 0 });
        events.push(CoreEvent::RepeatMode { mode: if round % 3 == 0 { RepeatMode::Context } else { RepeatMode::Off } });
        events.push(CoreEvent::Navigation { uri: song.uri.clone(), has_previous: round % 2 == 1 });
        events.push(CoreEvent::Paused { position_ms: at + 2.0 });
        events.push(CoreEvent::Loading { position_ms: at + 3.0 });
        events.push(CoreEvent::Stopped { uri: Some(song.uri.clone()) });
        events.push(CoreEvent::DeviceInactive);
        events.push(CoreEvent::Connecting);
        events.push(CoreEvent::Connected { username: "Synthetic listener".into() });
        events.push(CoreEvent::Playing { position_ms: at + 4.0 });
    }
    let mut events = events.into_iter();

    WATCHED.set(true);
    let mut heard = 0.0;
    let mut changed = 0_u32;
    for round in 0..ROUNDS {
        for event in events.by_ref().take(14) {
            changed += u32::from(player.apply(event, now).bits());
            now += Duration::from_millis(7);
            heard += player.position_ms(now);
        }
        let step = round as f64 / ROUNDS as f64;
        changed += u32::from(player.set_volume(step).bits());
        changed += u32::from(player.seek(step * 170_000.0, now).bits());
        changed += u32::from(player.pause(now).bits());
        changed += u32::from(player.resume().bits());
        changed += u32::from(player.toggle_play_pause(now).bits());
        changed += u32::from(player.toggle_shuffle().bits());
        changed += u32::from(player.cycle_repeat().bits());
        changed += u32::from(player.next().bits());
        changed += u32::from(player.dismiss_error().bits());
        changed += u32::from(player.tick(now).bits());
        heard += player.next_deadline().map_or(0.0, |_| 1.0);
        heard += player.state().position_ms(now);
    }
    WATCHED.set(false);

    assert!(heard > 0.0 && changed > 0, "the calls must have done their work ({heard}, {changed})");
    assert!(events.next().is_none());
    assert_eq!(ALLOCATIONS.load(Ordering::Relaxed), 0);
}
