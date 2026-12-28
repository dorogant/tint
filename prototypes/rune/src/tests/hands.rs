//! Somebody with no plan at a window of Tint's: presses, drags, turns, keys, words and a window that is pulled about, in
//! any order. `astray.rs` here gives them the study's window, and the one in `rune/host` a window over a whole session.

use rune::{ElementInfo, Key, KeyEvent, KeyPlatform, Mods, PopupEntry, Runtime};
use std::cell::RefCell;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use tint_ui::app::{self, MIN_SIZE, SIZE, Tint};
use tint_ui::settings::{Language, Size};

pub const FRAME: f64 = 1.0 / 60.0;

/// SplitMix64: the same walk for the same number, on every computer.
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Dice {
        Dice(seed.wrapping_mul(0x5851_f42d_4c95_7f2d))
    }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, count: usize) -> usize {
        (self.next() % count.max(1) as u64) as usize
    }

    pub fn of<T: Copy>(&mut self, among: &[T]) -> T {
        among[self.below(among.len())]
    }

    pub fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * (self.next() % 10_000) as f32 / 10_000.0
    }

    pub fn one_in(&mut self, count: usize) -> bool {
        self.below(count) == 0
    }
}

thread_local! {
    /// What this thread's walk has done so far.
    static BEEN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// Where the latest panic was, and what it said.
    static FELL: RefCell<String> = const { RefCell::new(String::new()) };
}

pub fn note(what: impl Into<String>) {
    BEEN.with_borrow_mut(|been| been.push(what.into()));
}

/// What is typed, by those who mean no harm and by those who do.
const WORDS: [&str; 9] = [
    "a",
    "night drive",
    "Їжак у тумані",
    "مرحبا بالعالم",
    "👩‍👩‍👧‍👦🇺🇦",
    "e\u{301}\u{202e}abc",
    "   ",
    "\u{200b}",
    "LlanfairpwllgwyngyllgogerychwyrndrobwllllantysiliogogogochLlanfairpwllgwyngyllgogerychwyrndrobwllllantysiliogogogoch",
];

pub struct Hands {
    pub runtime: Runtime<Tint>,
    pub dice: Dice,
    pub size: (f32, f32),
    /// Told the window's clock after each frame.
    pub passed: Box<dyn FnMut(f64)>,
    /// What was in the window at the last look.
    inside: Inside,
}

/// What is in each element, all its words and names, by its parent and by what Rune calls it there: its key, or without
/// one its place among all its siblings, as "#3".
type Inside = HashMap<String, Vec<(String, String)>>;

fn inside(elements: &[ElementInfo]) -> Inside {
    let mut holds: HashMap<&str, String> = HashMap::new();
    for element in elements.iter().filter(|element| !element.exiting) {
        let mut path = Some(element.path.as_str());
        while let Some(at) = path {
            let all = holds.entry(at).or_default();
            // Its own key is what it is called, and not what is in it.
            let key = element.key.as_ref().filter(|_| at != element.path);
            let said = [&element.text, &element.label].into_iter().flatten().chain(key);
            if all.len() < 400 {
                all.extend(said.flat_map(|said| [said.as_str(), ";"]));
            }
            path = at.rsplit_once('/').map(|(parent, _)| parent);
        }
    }
    let mut inside = Inside::new();
    for (path, holds) in holds.into_iter().filter(|(_, holds)| !holds.is_empty()) {
        if let Some((parent, name)) = path.rsplit_once('/') {
            inside.entry(parent.to_owned()).or_default().push((name.to_owned(), holds));
        }
    }
    inside
}

impl Hands {
    /// A size for the window and a scale for its screen.
    pub fn window(dice: &mut Dice) -> ((f32, f32), f32) {
        (dice.of(&[SIZE, MIN_SIZE, (1100.0, 700.0), (1728.0, 1050.0), (2560.0, 1440.0)]), dice.of(&[1.0, 2.0, 1.25, 1.5]))
    }

    /// The settings that change every page there is.
    pub fn settle_in(app: &mut Tint, dice: &mut Dice) {
        app.settings.size = dice.of(Size::ALL);
        app.settings.language = dice.of(&[Language::English, Language::Ukrainian]);
        app.settings.reduce_motion = dice.one_in(6);
        note(format!("{:?}, {:?}, still {}", app.settings.size, app.settings.language, app.settings.reduce_motion));
    }

    /// At `runtime`'s window, before its first frame.
    pub fn at(mut runtime: Runtime<Tint>, mut dice: Dice, size: (f32, f32), passed: impl FnMut(f64) + 'static) -> Hands {
        runtime.set_key_platform(dice.of(&[KeyPlatform::Mac, KeyPlatform::Windows]));
        runtime.use_clipboard(&rune::clipboard::memory());
        let mut hands = Hands { runtime, dice, size, passed: Box::new(passed), inside: Inside::new() };
        hands.after(0.0);
        hands
    }

    /// One frame, this long after the last.
    pub fn after(&mut self, seconds: f64) -> bool {
        let more = if seconds > 1.0 { self.runtime.frame_after_gap(seconds) } else { self.runtime.frame(seconds) };
        (self.passed)(self.runtime.clock());
        more
    }

    pub fn frames(&mut self, count: usize) {
        for _ in 0..count {
            self.after(FRAME);
        }
    }

    /// What can be seen and pressed now: its path, and the middle of the part in sight.
    fn in_sight(&self) -> Vec<(String, f32, f32)> {
        let there = self.runtime.elements().into_iter().filter(|element| {
            let [_, _, w, h] = element.visible;
            element.focusable && !element.inert && !element.disabled && !element.exiting && element.opacity > 0.1 && w > 3.0 && h > 3.0
        });
        there.map(|element| (element.path, element.visible[0] + element.visible[2] / 2.0, element.visible[1] + element.visible[3] / 2.0)).collect()
    }

    /// Somewhere in the window: mostly on something that can be pressed.
    fn place(&mut self) -> (String, f32, f32) {
        let there = self.in_sight();
        if there.is_empty() || self.dice.one_in(6) {
            let (x, y) = (self.dice.between(0.0, self.size.0), self.dice.between(0.0, self.size.1));
            return (format!("{x:.0},{y:.0}"), x, y);
        }
        there[self.dice.below(there.len())].clone()
    }

    fn press(&mut self) {
        let (what, x, y) = self.place();
        let (over, held, times) = (self.dice.below(4), self.dice.below(12), if self.dice.one_in(8) { 2 } else { 1 });
        note(format!("press {what} x{times} held {held}"));
        self.runtime.pointer_move(x, y);
        self.frames(over);
        for _ in 0..times {
            self.runtime.pointer_down(x, y);
            self.frames(held);
            self.runtime.pointer_up(x, y);
            self.frames(1);
        }
    }

    fn drag(&mut self) {
        let ((what, x, y), (to, x1, y1)) = (self.place(), self.place());
        let steps = 1 + self.dice.below(12);
        let lost = self.dice.one_in(8);
        note(format!("drag {what} to {to} in {steps}{}", if lost { ", lost" } else { "" }));
        self.runtime.pointer_move(x, y);
        self.runtime.pointer_down(x, y);
        self.frames(1);
        for step in 1..=steps {
            let part = step as f32 / steps as f32;
            self.runtime.pointer_move(x + (x1 - x) * part, y + (y1 - y) * part);
            self.frames(1);
        }
        if lost { self.runtime.cancel_pointer() } else { self.runtime.pointer_up(x1, y1) }
        self.frames(1);
    }

    fn menu(&mut self) {
        let (what, x, y) = self.place();
        note(format!("right click {what}"));
        self.runtime.pointer_move(x, y);
        self.runtime.secondary_down(x, y);
        self.runtime.secondary_up(x, y);
        self.frames(2);
        self.answer_menu();
    }

    /// Rune's own menu is the system's: nothing else happens until something is picked or it is let go.
    pub fn answer_menu(&mut self) {
        let Some(menu) = self.runtime.popup_menu() else { return };
        let items: Vec<String> = menu.entries().iter().filter_map(|entry| match entry {
            PopupEntry::Item(item) => Some(item.id().to_owned()),
            _ => None,
        }).collect();
        let pick = (!items.is_empty() && !self.dice.one_in(3)).then(|| items[self.dice.below(items.len())].clone());
        note(format!("pick {pick:?}"));
        // One that can't be picked is grey there, and the menu stays.
        if self.runtime.resolve_popup(pick.as_deref()).is_err() {
            let _ = self.runtime.resolve_popup(None);
        }
        self.frames(1);
    }

    fn wheel(&mut self) {
        let (what, x, y) = self.place();
        let (dy, dx) = (self.dice.between(-900.0, 900.0), if self.dice.one_in(4) { self.dice.between(-900.0, 900.0) } else { 0.0 });
        let turns = 1 + self.dice.below(5);
        note(format!("wheel {dx:.0},{dy:.0} x{turns} over {what}"));
        self.runtime.pointer_move(x, y);
        for _ in 0..turns {
            self.runtime.wheel_xy(x, y, dx, dy);
            let between = self.dice.below(4);
            self.frames(between);
        }
    }

    fn key(&mut self) {
        let shift = Mods { shift: true, ..Mods::NONE };
        let plain = [
            Key::Tab, Key::Tab, Key::Enter, Key::Escape, Key::Escape, Key::Up, Key::Down, Key::Left, Key::Right, Key::Home, Key::End,
            Key::PageUp, Key::PageDown, Key::Backspace, Key::Delete, Key::Text(" ".into()), Key::Text("f".into()), Key::Function(11),
        ];
        let orders = ['1', '2', '3', '4', 'f', 'u', ',', '[', 's', 'r', 'a', 'c', 'v', 'z', 'x'].map(Key::Command);
        let (key, mods) = match self.dice.below(10) {
            0..6 => (plain[self.dice.below(plain.len())].clone(), Mods::NONE),
            6 => (plain[self.dice.below(plain.len())].clone(), shift),
            7 => (plain[self.dice.below(plain.len())].clone(), Mods::CMD),
            _ => (orders[self.dice.below(orders.len())].clone(), Mods::CMD),
        };
        note(format!("key {key:?} {}", if mods == Mods::CMD { "with cmd" } else if mods == shift { "with shift" } else { "" }));
        self.runtime.key(KeyEvent { key, mods });
        self.frames(1);
    }

    fn words(&mut self) {
        let words = self.dice.of(&WORDS);
        note(format!("type {words:?}"));
        for letter in words.chars().take(24) {
            self.runtime.key(KeyEvent { key: Key::Text(letter.to_string()), mods: Mods::NONE });
        }
        self.frames(1);
    }

    fn resize(&mut self) {
        let size = (self.dice.between(MIN_SIZE.0, 2600.0).round(), self.dice.between(MIN_SIZE.1, 1500.0).round());
        let scale = self.dice.of(&[1.0, 1.25, 1.5, 2.0]);
        note(format!("window {size:?} at {scale}"));
        self.size = size;
        self.runtime.set_viewport(size, scale);
        self.frames(1);
    }

    fn wait(&mut self) {
        let seconds = self.dice.of(&[0.1, 0.3, 1.0, 2.5]);
        note(format!("wait {seconds}"));
        self.frames((seconds / FRAME) as usize);
        if self.dice.one_in(5) {
            let gone = self.dice.of(&[4.0, 40.0, 4_000.0, 90_000.0]);
            note(format!("away for {gone}"));
            self.after(gone);
        }
    }

    fn leave(&mut self) {
        let (hidden, seconds) = (self.dice.one_in(2), self.dice.of(&[0.0, 0.2, 5.0, 600.0]));
        note(format!("{} for {seconds}", if hidden { "hidden" } else { "another program in front" }));
        self.runtime.window_focus(false);
        if hidden {
            self.runtime.update(|app, tx| app::on_visibility(app, false, tx));
        }
        self.frames(2);
        self.after(seconds);
        if hidden {
            self.runtime.update(|app, tx| app::on_visibility(app, true, tx));
        }
        self.runtime.window_focus(true);
        self.frames(1);
    }

    /// Whatever comes into somebody's hands next.
    pub fn step(&mut self) {
        match self.dice.below(90) {
            0..44 => self.press(),
            44..50 => self.menu(),
            50..56 => self.drag(),
            56..65 => self.wheel(),
            65..78 => self.key(),
            78..81 => self.words(),
            81..84 => self.resize(),
            84..88 => self.wait(),
            _ => self.leave(),
        }
        self.answer_menu();
        self.look();
    }

    /// What holds of any window at any time.
    pub fn look(&mut self) {
        let elements = self.runtime.elements();
        // Without a key an element is another one as soon as a sibling ahead of it comes or goes. It vanishes then and
        // fades in at the place it had, and what had the keyboard in it, or was scrolled, or moved, starts over.
        let now = inside(&elements);
        for (parent, children) in &now {
            let Some(before) = self.inside.get(parent) else { continue };
            for (name, holds) in children {
                let one = |all: &[(String, String)]| all.iter().filter(|(_, other)| other == holds).count() == 1;
                if !one(before) || !one(children) {
                    continue;
                }
                let was = &before.iter().find(|(_, other)| other == holds).expect("one is there").0;
                let keyed = !was.starts_with('#') && !name.starts_with('#');
                assert!(was == name || keyed, "{parent}: {was} is built anew as {name}, and wants a key. It holds {holds}");
            }
        }
        self.inside = now;
        for element in elements {
            let numbers = element.rect.iter().chain(&element.visible).chain([&element.opacity, &element.scale]);
            for number in numbers {
                assert!(number.is_finite() && number.abs() < 1e7, "{} is at {:?}", element.path, element.rect);
            }
        }
    }

    /// Whether nothing lies over the page.
    pub fn is_shut(&self) -> bool {
        let state = &self.runtime.state;
        state.preferences.open.is_none() && !state.toolbar.is_open() && state.browse.song_menu().is_none() && !state.away()
            && self.runtime.popup_menu().is_none() && self.runtime.find("save-sheet").is_none()
    }

    /// Escape, and the way home: whatever was opened can be left.
    pub fn goes_home(&mut self) {
        note("the way home");
        for _ in 0..8 {
            if self.is_shut() {
                break;
            }
            self.runtime.key(KeyEvent { key: Key::Escape, mods: Mods::NONE });
            self.frames(40);
        }
        let state = &self.runtime.state;
        let open = (state.preferences.open, state.toolbar.open, state.toolbar.visuals, state.toolbar.appearance, state.toolbar.cover, state.away());
        assert!(self.is_shut(), "Escape doesn't close it: {open:?}, a song's menu {}, the sheet {}",
            state.browse.song_menu().is_some(), self.runtime.find("save-sheet").is_some());
    }
}

/// Goes through the walks `usual`, `steps` steps each, and tells every one that fell before it fails itself. Those of
/// `TINT_ASTRAY=0..500` are gone through instead where that is set, with `TINT_ASTRAY_STEPS` steps each, on as many
/// threads as `TINT_ASTRAY_THREADS` says.
pub fn through(usual: std::ops::Range<u64>, steps: usize, walk: fn(u64, usize)) {
    let set = |name: &str, usual: usize| std::env::var(name).ok().and_then(|value| value.parse().ok()).unwrap_or(usual);
    let seeds = std::env::var("TINT_ASTRAY").ok();
    let bounds = seeds.as_deref().and_then(|seeds| seeds.split_once("..")).map(|(from, to)| from.parse().unwrap()..to.parse().unwrap());
    let seeds = bounds.unwrap_or(usual);
    let (steps, threads) = (set("TINT_ASTRAY_STEPS", steps), set("TINT_ASTRAY_THREADS", 4));
    let next = AtomicU64::new(seeds.start);
    let fell = Mutex::new(Vec::new());
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let said = info.payload_as_str().unwrap_or("?");
        let at = info.location().map(|at| format!("{}:{}", at.file(), at.line())).unwrap_or_default();
        FELL.with_borrow_mut(|fell| *fell = format!("{said}\n    at {at}"));
        hook(info);
    }));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| loop {
                let seed = next.fetch_add(1, Ordering::Relaxed);
                if seed >= seeds.end {
                    return;
                }
                BEEN.with_borrow_mut(Vec::clear);
                if catch_unwind(AssertUnwindSafe(|| walk(seed, steps))).is_err() {
                    let been = BEEN.with_borrow(|been| been.join("\n    "));
                    fell.lock().unwrap().push((seed, FELL.with_borrow(Clone::clone), been));
                }
            });
        }
    });
    let mut fell = fell.into_inner().unwrap();
    fell.sort();
    for (seed, said, been) in &fell {
        eprintln!("=== walk {seed} fell: {said}\n--- after\n    {been}\n");
    }
    assert!(fell.is_empty(), "{} of {} walks fell", fell.len(), seeds.end - seeds.start);
}
