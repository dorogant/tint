//! Another song on Now Playing, with its cover shown as a card: the last one is dealt off the window to the left, turning
//! over as it goes, and the next lies under it and comes forward. Previous is the same the other way round: the card that
//! went comes back from the left and lands on the one that lies there. So one that is still in the air can turn back.
//!
//! It flies over the whole window, for its page would cut it off. The view has it for as long as it takes. The
//! compositor moves it on once a frame, and no view is built for that.

use super::cover::{FOOT, INSET, turning};
use crate::app::Tint;
use crate::components;
use crate::model::ArtId;
use crate::theme::{BLACK, WHITE};
use rune::{El, Live, Transition, Tx, WakeKey, el};
use std::cell::{Cell, RefCell};
use std::f32::consts::{PI, TAU};

/// Seconds one takes over about once and a half its own width.
const FLIES: f32 = 0.52;
/// How far round it is by the time it has gone: past its back.
const TURNS: f32 = 1.2 * PI;
/// How much of its pace one that comes back has as it lands, and how much more the further it is away: softly, where one
/// that goes is the fastest as it leaves. Together it takes as long.
const LANDS: f32 = 0.4;
const COMES: f32 = 0.9;
/// How far it leans into its way by then, and how far it is lifted at the most, as a share of its size.
const LEANS: f32 = 0.12;
const LIFTS: f32 = 0.05;
/// How dark it is where it stands on edge, and how dark its back is.
const DARK: f32 = 0.5;
const BACK: f32 = 0.3;

/// How large the next one lies under it, and how dark in its shadow.
const UNDER: f32 = 0.88;
const SHADOW: f32 = 0.55;
/// The spring that brings that forward: how many seconds it takes to answer, and how much of it is left to swing past.
const ANSWERS: f32 = 0.5;
const DAMPED: f32 = 0.8;

/// So many in the air at a time.
const MOST: usize = 4;
/// How soon to look again whether they are gone, in seconds.
const AGAIN: f64 = 0.25;
const OVER: WakeKey = WakeKey::new(0x7469_6e74_000f);

/// How a card lies on the page: how far it is turned, how large and how dark it is, and how much of its reflection is
/// seen. One that is dealt before it has come all the way forward goes on from there.
#[derive(Clone, Copy)]
struct Lay {
    turn: f32,
    grown: f32,
    dark: f32,
    floor: f32,
}

/// As one lies there that nothing has happened to.
const FLAT: Lay = Lay { turn: 0.0, grown: 1.0, dark: 0.0, floor: 1.0 };

/// One on its way.
struct Card {
    /// Which it is, of all there have been.
    number: u32,
    art: ArtId,
    /// It comes back, and lands where the others lie.
    comes: bool,
    /// The middle of the cover it was or will be and its size, in points.
    from: [f32; 2],
    size: f32,
    lay: Lay,
    /// How much of its way off the window it is from there, in shares of the time that takes.
    share: f32,
    /// It has been drawn where it began.
    began: bool,
    at: Live<[f32; 2]>,
    lean: Live<f32>,
    grown: Live<f32>,
    front: Live<f32>,
    back: Live<f32>,
    dark: Live<f32>,
    /// How much of its reflection is seen.
    floor: Live<f32>,
}

impl Card {
    /// How far it has to go to be out of sight, with all that perspective adds to it.
    fn reach(&self) -> f32 {
        self.size * 0.62 + self.from[0]
    }

    /// Seconds until it is out of sight. A longer way takes longer, though not by as much.
    fn lasts(&self) -> f32 {
        FLIES * (self.reach() / (self.size * 1.35)).sqrt().clamp(0.9, 1.35)
    }

    /// On by `dt` seconds. False once it is out of sight; one that has landed stays until the page has it.
    fn step(&mut self, dt: f32, turn: f32) -> bool {
        // Drawn where it begins first, whatever the time since the last picture was.
        let on = if std::mem::replace(&mut self.began, true) { dt / self.lasts() } else { 0.0 };
        if self.comes {
            // The one it lands on goes on swaying.
            self.lay = Lay { turn, ..FLAT };
            let whole = (1.0 + COMES / LANDS).ln() / COMES;
            self.share = (self.share - on * whole * (LANDS + COMES * self.share)).max(0.0);
        } else {
            self.share = (self.share + on).min(1.0);
        }
        self.stand();
        self.comes || self.share < 1.0
    }

    fn flies(&self) -> bool {
        !self.comes || self.share > 0.0
    }

    fn stand(&self) {
        let share = self.share;
        let round = self.lay.turn - (TURNS + self.lay.turn) * share * (0.55 + 0.45 * share);
        // It answers the press at once, and is the fastest as it leaves.
        self.at.set([-self.reach() * share * (0.3 + 0.7 * share), -LIFTS * self.size * (PI * share).sin()]);
        self.lean.set(-LEANS * share);
        self.front.set(round);
        self.back.set(round + PI);
        let left = (1.0 - share * 4.0).max(0.0);
        self.grown.set(1.0 - (1.0 - self.lay.grown) * left);
        let turned = DARK * (round.sin().abs() - self.lay.turn.sin().abs()).max(0.0) + if round.cos() < 0.0 { BACK } else { 0.0 };
        self.dark.set(turned.max(self.lay.dark * left));
        self.floor.set(self.lay.floor * left);
    }
}

pub(crate) struct Deal {
    cards: RefCell<Vec<Card>>,
    dealt: Cell<u32>,
    /// The middle of the cover as it stands now, if somebody sees it.
    stood: Cell<Option<[f32; 2]>>,
    /// How large it was built.
    size: Cell<f32>,
    /// What the page goes on showing until those that come back have landed on it.
    covered: RefCell<Option<ArtId>>,
    /// How many cards have lain there.
    laid: Cell<u32>,
    /// The window has something on it that is only there for them.
    slot: Cell<bool>,
    /// The one that lies there: how far it has come forward, from 0 to 1, and how fast. It goes back from 1 to 0 as
    /// another lands on it.
    near: Cell<f32>,
    pace: Cell<f32>,
    /// What that makes of it: its size, how dark it is, and how much of its reflection is seen.
    grown: Live<f32>,
    dark: Live<f32>,
    floor: Live<f32>,
}

impl Default for Deal {
    fn default() -> Deal {
        Deal {
            cards: RefCell::default(),
            dealt: Cell::default(),
            stood: Cell::default(),
            size: Cell::default(),
            covered: RefCell::default(),
            laid: Cell::default(),
            slot: Cell::default(),
            near: Cell::new(1.0),
            pace: Cell::default(),
            grown: Live::new(1.0),
            dark: Live::new(0.0),
            floor: Live::new(1.0),
        }
    }
}

impl Deal {
    /// The middle of the cover on its page, in points, if it is a card that somebody sees.
    pub(crate) fn stands(&self, middle: Option<[f32; 2]>) {
        self.stood.set(middle);
    }

    pub(super) fn built(&self, size: f32) {
        self.size.set(size);
    }

    /// Another song: the card with `last`, which lies there turned by `turn`, is dealt off the window, or with `back` the
    /// one with `next` comes back onto it. False where there is none to be seen.
    pub(super) fn deal(&self, last: &ArtId, next: &ArtId, back: bool, turn: f32) -> bool {
        let Some(from) = self.stood.get() else { return false };
        let mut cards = self.cards.borrow_mut();
        if back {
            // The one that went last may still be in sight.
            let gone = cards.iter().rposition(|card| !card.comes && card.art == *next).map(|index| cards.remove(index));
            let card = gone.map(|card| Card { comes: true, ..card });
            let card = card.unwrap_or_else(|| self.card(next, from, Lay { turn, ..FLAT }, true));
            self.covered.borrow_mut().get_or_insert_with(|| last.clone());
            cards.push(card);
        } else if let Some(top) = cards.iter().rposition(|card| card.comes) {
            // It hasn't landed, or the page doesn't have it yet, and goes again. The one under it may be the next.
            cards[top].comes = false;
            if !cards.iter().any(|card| card.comes && card.art == *next) {
                cards.iter_mut().for_each(|card| card.comes = false);
                self.uncover();
            }
        } else {
            let lay = Lay { turn, grown: self.grown.get(), dark: self.dark.get(), floor: self.floor.get() };
            let card = self.card(last, from, lay, false);
            cards.push(card);
            self.laid.set(self.laid.get().wrapping_add(1));
            self.lies(0.0);
        }
        if cards.len() > MOST {
            let gone = cards.remove(0);
            if gone.comes {
                // The others land on it then.
                self.covered.replace(Some(gone.art));
                self.laid.set(self.laid.get().wrapping_add(1));
                self.lies(1.0);
            }
        }
        self.slot.set(true);
        self.comes();
        true
    }

    fn card(&self, art: &ArtId, from: [f32; 2], lay: Lay, comes: bool) -> Card {
        self.dealt.set(self.dealt.get().wrapping_add(1));
        let still = || Live::new(0.0);
        let card = Card {
            number: self.dealt.get(),
            art: art.clone(),
            comes,
            from,
            size: self.size.get(),
            lay,
            share: if comes { 1.0 } else { 0.0 },
            began: false,
            at: Live::new([0.0; 2]),
            lean: still(),
            grown: still(),
            front: still(),
            back: still(),
            dark: still(),
            floor: still(),
        };
        card.stand();
        card
    }

    /// The page shows the playing song's cover again.
    fn uncover(&self) {
        if self.covered.take().is_some() {
            self.laid.set(self.laid.get().wrapping_add(1));
        }
    }

    /// The one on the page is so far forward, and rests.
    fn lies(&self, near: f32) {
        self.near.set(near);
        self.pace.set(0.0);
    }

    fn comes(&self) {
        let near = self.near.get();
        self.grown.set(UNDER + (1.0 - UNDER) * near);
        self.dark.set(SHADOW * (1.0 - near).clamp(0.0, 1.0));
        self.floor.set(near.clamp(0.0, 1.0));
    }

    /// Moves on by `dt` seconds, or has them all gone at once where nobody sees them. `turn` is how the card on the page
    /// is turned now. True while anything moves.
    pub(crate) fn step(&self, dt: f32, seen: bool, turn: f32) -> bool {
        if !self.moves() {
            // One that has landed sways with the page until that has it.
            self.cards.borrow_mut().iter_mut().for_each(|card| _ = card.step(0.0, turn));
            return false;
        }
        let mut cards = self.cards.borrow_mut();
        let waits = cards.last().is_some_and(|card| !card.began);
        cards.retain_mut(|card| card.step(dt, turn) && seen);
        let to = self.to();
        let (mut near, mut pace) = (self.near.get(), self.pace.get());
        if !waits {
            let pull = TAU / ANSWERS;
            for _ in 0..4 {
                pace += (pull * pull * (to - near) - 2.0 * DAMPED * pull * pace) * dt / 4.0;
                near += pace * dt / 4.0;
            }
        }
        if !seen || ((near - to).abs() < 0.002 && pace.abs() < 0.02) {
            (near, pace) = (if seen { to } else { 1.0 }, 0.0);
        }
        self.near.set(near);
        self.pace.set(pace);
        self.comes();
        drop(cards);
        self.moves()
    }

    /// How far forward the one on the page is to come.
    fn to(&self) -> f32 {
        if self.covered.borrow().is_some() { 0.0 } else { 1.0 }
    }

    /// True once when all of it is over, or nobody sees it any more: the window is built once more without it. Asked at
    /// every poll, and until then there is always another to come: with the song paused nothing else would ask for one.
    pub(super) fn is_over(&self, seen: bool, tx: &mut Tx) -> bool {
        if !self.slot.get() {
            return false;
        }
        if seen && self.moves() {
            tx.wake_at_key(OVER, tx.clock() + AGAIN);
            return false;
        }
        // The page has what lies on it from now on.
        self.cards.borrow_mut().clear();
        self.uncover();
        self.lies(1.0);
        self.comes();
        self.slot.set(false);
        true
    }

    fn moves(&self) -> bool {
        // Under one that has landed nobody sees whether the last one still moves.
        self.cards.borrow().iter().any(Card::flies) || (self.covered.borrow().is_none() && self.near.get() != 1.0)
    }

    /// Which card lies on the page: one that is dealt leaves nothing of its picture on the one under it.
    pub(super) fn number(&self) -> u32 {
        self.laid.get()
    }

    /// What the page shows in place of the playing song's cover.
    pub(super) fn covered(&self) -> Option<ArtId> {
        self.covered.borrow().clone()
    }

    /// The card that lies on the page, as it comes forward from under another or goes back under it.
    pub(super) fn next(&self, card: El) -> El {
        if self.slot.get() { card.live_scale(&self.grown) } else { card }
    }

    /// Its reflection.
    pub(super) fn floor(&self, mirror: El) -> El {
        if self.slot.get() { mirror.live_opacity(&self.floor) } else { mirror }
    }

    /// The shadow on it of the one that goes.
    pub(super) fn shadow(&self, side: f32, corner: f32) -> Option<El> {
        self.slot.get().then(|| shade(side, corner, &self.dark))
    }
}

fn shade(side: f32, corner: f32, dark: &Live<f32>) -> El {
    el().absolute(0.0, 0.0).size(side, side).radius(corner).fill(BLACK).live_opacity(dark)
}

/// Those on their way, for the window to have over everything on its page.
pub(crate) fn flying(app: &Tint) -> Vec<El> {
    app.deal.cards.borrow().iter().map(|card| flown(app, card)).collect()
}

fn flown(app: &Tint, card: &Card) -> El {
    let ([x, y], size) = (card.from, card.size);
    let side = (size * INSET).round();
    let corner = side * 0.085;
    let tall = size * (1.0 + FOOT);
    let picture = || {
        el().size(side, side)
            .radius(corner)
            .clip_rounded(corner)
            .child(components::covering(app, Some(&card.art), side, corner, true).absolute(0.0, 0.0))
    };
    let lit = |face: El| {
        let edge = el().absolute(0.0, 0.0).size(side, side).radius(corner).border(1.0, WHITE.alpha(0.28));
        face.child(shade(side, corner, &card.dark)).child(edge)
    };
    let front = lit(picture().child(super::cover::glare(app, side)));
    // Rune shows nothing of what is turned away, so its back is a card of its own, turned the other way.
    let back = turning(size, &card.back, None, lit(picture())).absolute(0.0, 0.0);
    let front = turning(size, &card.front, Some(picture().live_opacity(&card.floor)), front).absolute(0.0, 0.0);
    el().key(format!("dealt-{}", card.number))
        .absolute(x - size / 2.0, y - tall / 2.0)
        .size(size, tall)
        .live_offset(&card.at)
        .live_rotation(&card.lean)
        .live_scale(&card.grown)
        // About the card's own middle, as it lies on the page.
        .origin(0.5, 0.5 / (1.0 + FOOT))
        .child(back)
        .child(front)
        // There at once, over the one it was, and gone out of sight.
        .mount_whole()
        .transition(Transition::none())
        .a11y_hidden()
        .inert()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1.0 / 60.0;

    /// A card where it lies in a window 1300 wide, dealt as `follow` does it: from song `last` to song `next`.
    fn deal(deal: &Deal, last: &str, next: &str, back: bool) {
        deal.built(400.0);
        deal.stands(Some([370.0, 300.0]));
        assert!(deal.deal(&last.into(), &next.into(), back, -0.21));
    }

    fn on(deal: &Deal) -> bool {
        deal.step(FRAME, true, -0.21)
    }

    fn over(deal: &Deal, seen: bool) -> bool {
        deal.is_over(seen, &mut Tx::default())
    }

    /// Where the last one that was dealt is, and how its two sides are turned.
    fn top(deal: &Deal) -> Option<([f32; 2], f32, f32)> {
        deal.cards.borrow().last().map(|card| (card.at.get(), card.front.get(), card.back.get()))
    }

    fn covered(deal: &Deal) -> Option<String> {
        deal.covered().map(|art| art.0.to_string())
    }

    #[test]
    fn it_leaves_from_where_it_lay_and_is_out_of_sight_when_it_is_let_go_of() {
        let all = Deal::default();
        deal(&all, "a", "b", false);
        assert!(on(&all));
        assert_eq!(top(&all).map(|(at, front, _)| (at, front)), Some(([0.0, 0.0], -0.21)), "it jumps off");
        let (mut last, mut frames, mut edges) = (top(&all).unwrap(), 0, 0);
        while let Some(now) = { on(&all); top(&all) } {
            assert!(now.0[0] < last.0[0] && now.1 < last.1, "it turns back");
            // One of its two sides is always the one to be seen.
            assert!((now.1.cos() > 0.0) != (now.2.cos() > 0.0));
            edges += usize::from(now.1.cos() * last.1.cos() < 0.0);
            (last, frames) = (now, frames + 1);
        }
        assert!((25..50).contains(&frames) && edges == 1, "{frames} frames, on edge {edges} times");
        // Half of it is 180 wide, and the next picture of it would have been further still.
        let edge = 370.0 + last.0[0] + 180.0 * last.1.cos().abs();
        assert!(edge < 100.0, "it was let go of at {edge}");
    }

    /// It comes from out of sight and lands softly just as the page has its card, which keeps the last cover until then.
    #[test]
    fn the_previous_one_comes_back_and_lands_as_it_will_lie() {
        let all = Deal::default();
        deal(&all, "b", "a", true);
        let laid = all.number();
        assert!(on(&all) && covered(&all).as_deref() == Some("b") && all.grown.get() == 1.0);
        let (mut last, mut frames, mut step) = (top(&all).unwrap(), 0, 0.0);
        assert!(370.0 + last.0[0] + 180.0 < 0.0, "it is in sight at once");
        while on(&all) {
            let now = top(&all).unwrap();
            (step, last, frames) = (now.0[0] - last.0[0], now, frames + 1);
            assert!(step > 0.0 && !over(&all, true) && all.number() == laid);
        }
        assert!((25..50).contains(&frames) && step < 8.0, "{frames} frames, the last over {step} points");
        assert!((UNDER - 0.02..UNDER + 0.02).contains(&all.grown.get()));
        // It sways with the page for as long as the page hasn't taken it.
        assert!(!all.step(FRAME, true, 0.1));
        assert_eq!(top(&all).map(|(at, front, _)| (at, front)), Some(([0.0, 0.0], 0.1)));
        {
            let cards = all.cards.borrow();
            assert_eq!((cards[0].grown.get(), cards[0].dark.get(), cards[0].floor.get(), cards[0].lean.get()), (1.0, 0.0, 1.0, 0.0));
        }
        assert!(over(&all, true) && covered(&all).is_none() && top(&all).is_none() && all.number() != laid);
        assert!(all.grown.get() == 1.0 && !on(&all) && !over(&all, true), "said once");
    }

    /// Next and then Previous have the same card turn back in the air, and so the other way round.
    #[test]
    fn one_in_the_air_turns_back_from_where_it_is() {
        for back in [false, true] {
            let all = Deal::default();
            let (first, second) = if back { ("b", "a") } else { ("a", "b") };
            deal(&all, first, second, back);
            (0..14).for_each(|_| _ = on(&all));
            let (was, number) = (top(&all).unwrap(), all.cards.borrow()[0].number);
            deal(&all, second, first, !back);
            on(&all);
            let now = top(&all).unwrap();
            assert!((now.0[0] - was.0[0]).abs() < 60.0 && (now.1 - was.1).abs() < 0.3, "it jumps from {was:?} to {now:?}");
            assert!((now.0[0] < was.0[0]) == back);
            let cards = all.cards.borrow().iter().map(|card| card.number).collect::<Vec<_>>();
            assert!(cards == [number] && covered(&all).as_deref() == (!back).then_some("b"));
            assert!((0..90).any(|_| !on(&all)) && over(&all, true));
        }
    }

    /// Two that come back lie one on the other, and one of them that goes again leaves the other.
    #[test]
    fn several_that_come_back_land_on_what_lay_there_first() {
        let all = Deal::default();
        for (last, next) in [("e", "d"), ("d", "c")] {
            deal(&all, last, next, true);
            (0..6).for_each(|_| _ = on(&all));
        }
        assert!(all.cards.borrow().len() == 2 && covered(&all).as_deref() == Some("e"));
        deal(&all, "c", "d", false);
        assert!(all.cards.borrow().iter().map(|card| card.comes).eq([true, false]) && covered(&all).as_deref() == Some("e"));
        for (last, next) in [("d", "c"), ("c", "b"), ("b", "a"), ("a", "z")] {
            deal(&all, last, next, true);
            on(&all);
        }
        // One had to go, and is what the page shows now.
        assert!(all.cards.borrow().len() == MOST && covered(&all).as_deref() == Some("d"));
        assert!((0..90).any(|_| !on(&all)) && over(&all, true) && covered(&all).is_none());
    }

    #[test]
    fn the_next_one_comes_forward_and_then_nothing_moves() {
        let all = Deal::default();
        assert!(!on(&all) && !over(&all, true));
        deal(&all, "a", "b", false);
        assert!(all.grown.get() == UNDER && all.floor.get() == 0.0);
        let mut frames = 0;
        while on(&all) {
            assert!(!over(&all, true) && all.grown.get() < 1.02);
            frames += 1;
        }
        assert!(frames < 80, "it takes {frames} frames");
        assert_eq!((all.grown.get(), all.dark.get(), all.floor.get()), (1.0, 0.0, 1.0));
        assert!(over(&all, true) && !over(&all, true), "said once");
    }

    /// Presses in a row have several in the air, each from where it lay, and never more than so many.
    #[test]
    fn one_that_is_dealt_as_it_comes_goes_on_from_there() {
        let all = Deal::default();
        for press in 0..6 {
            deal(&all, "a", "b", false);
            let grown = all.cards.borrow().last().unwrap().grown.get();
            assert!(if press == 0 { grown == 1.0 } else { (UNDER..1.0).contains(&grown) }, "press {press}: {grown}");
            (0..6).for_each(|_| _ = on(&all));
            assert!(all.cards.borrow().len() <= MOST);
        }
    }

    #[test]
    fn with_nobody_looking_there_is_none() {
        for back in [false, true] {
            let all = Deal::default();
            deal(&all, "a", "b", back);
            (0..9).for_each(|_| _ = on(&all));
            assert!(!all.step(FRAME, false, 0.0) && over(&all, true) && all.grown.get() == 1.0);
            // Out of sight no picture is drawn that would move it on.
            deal(&all, "a", "b", back);
            assert!(over(&all, false) && all.grown.get() == 1.0 && !over(&all, false) && covered(&all).is_none());
            all.stands(None);
            assert!(!all.deal(&"a".into(), &"b".into(), back, 0.0) && !over(&all, true));
        }
    }
}
