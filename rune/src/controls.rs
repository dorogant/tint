//! Small controls in the liquid look: a segmented switch whose glass bulges
//! round the choice, a toggle, a chip, a slider with a metal ball. Each is a
//! function from what it shows to an `El`, generic over the window's state where
//! it can be, so the Stats window and the pages share them.
//!
//! What they are made of follows the cost rule. A group gets one glass (the
//! segmented switch's pill); a control that comes one to a row (a toggle, a chip,
//! a slider) is drawn in plain translucent fills with a ball of liquid metal,
//! which costs one cheap draw. Every part also paints something of its own under
//! or over its material, so a window with no compositor still shows where the
//! choice is.

use crate::app::Tint;
use crate::faces::Face;
use crate::fx::{self, Metal, On};
use crate::theme::{INK, Scale, WHITE, accent, choice, hairline, ink, snappy};
use rune::{Color, Drag, El, Live, Phase, Spring, TextStyle, Tx, el, row, text};
use std::cell::Cell;
use std::rc::Rc;

/// What the kit needs to know about the window it draws in.
#[derive(Clone, Copy, Debug)]
pub struct Kit {
    pub scale: Scale,
    /// The trim: the ball of a toggle or a slider.
    pub metal: Metal,
    /// Motion is off: what would slide lands at once.
    pub still: bool,
}

impl Kit {
    /// For a window with no interface scale and no look of its own.
    pub const PLAIN: Kit = Kit { scale: Scale::COMPACT, metal: Metal::Chrome, still: false };

    /// The main window's, as its latest view build found it.
    pub fn of(app: &Tint) -> Kit {
        Kit { scale: app.scale(), metal: app.settings.metal, still: app.still.get() }
    }

    /// The spring a part travels on when its place changes between two view builds.
    fn travel(self) -> Spring {
        if self.still { Spring::NONE } else { snappy() }
    }
}

/// The light that comes up under the pointer on anything pressable that sits on
/// glass: the one hover treatment, so every control answers alike. It fills the
/// element it is added to, whose ancestor (or itself) is the hover group.
pub fn sheen(radius: f32) -> El {
    el().absolute(0.0, 0.0).w_full().h_full().radius(radius).fill(WHITE.alpha(0.1)).group_opacity(0.0, 1.0)
}

/// How far a pressed control gives: the one press treatment.
pub const PRESSED: f32 = 0.95;

/// One choice of a `segmented` switch.
pub struct Segment<T> {
    pub value: T,
    /// The element's key, window-wide like every key.
    pub key: String,
    pub label: String,
    /// In points, already at the interface's scale.
    pub width: f32,
    /// What it is a choice of, where that can be shown: a coin of the metal stands before the
    /// name, and a face is what the name is set in.
    metal: Option<Metal>,
    face: Option<Face>,
}

/// The coin before a segment's name, and the room between the two.
const COIN: (f32, f32) = (14.0, 6.0);

impl<T> Segment<T> {
    pub fn new(value: T, key: impl Into<String>, label: impl Into<String>, width: f32) -> Segment<T> {
        Segment { value, key: key.into(), label: label.into(), width, metal: None, face: None }
    }

    /// The same with a coin of `metal` before its name, and wider by that.
    pub fn with_coin(self, s: Scale, metal: Metal) -> Segment<T> {
        Segment { width: self.width + s.px(COIN.0) + s.px(COIN.1), metal: Some(metal), ..self }
    }

    /// The same with its name in `face` (`spelled`).
    pub fn set_in(self, face: Face) -> Segment<T> {
        Segment { face: Some(face), ..self }
    }
}

/// How the name of a face is written on its segment.
pub fn spelled(s: Scale, face: Face) -> TextStyle {
    face.words(s.type_size(13.0))
}

/// What a `segmented` switch whose glass follows the pointer keeps between view
/// builds. The handlers hold clones; no view reads it for what to show.
#[derive(Clone)]
pub struct Follow {
    /// Where the marker is drawn, from the switch's left edge.
    place: Live<[f32; 2]>,
    /// Where the pointer is along the switch, while it is over it.
    pointer: Rc<Cell<Option<f32>>>,
}

impl Default for Follow {
    fn default() -> Follow {
        Follow { place: Live::new([0.0; 2]), pointer: Default::default() }
    }
}

/// A switch between a few choices: one capsule of glass `height` tall whose
/// outline swells round the chosen segment, which is lit and brighter. The swell
/// is the invisible marker `blob-{blob}` the glass merges with; when the choice
/// changes it travels to the new segment on a spring, with one view build, and
/// with motion off it is simply there. Each segment is a button with `checked`.
///
/// With `follow`, the swell also goes to the pointer while it is over the switch
/// and flows back to the choice when it leaves, through a bound value and no
/// view build at all. The light stays on the choice throughout, and there a loupe
/// lies on the word, which slides over the others on its way to the next choice.
pub fn segmented<S: 'static, T: Copy + PartialEq + 'static>(
    kit: Kit,
    blob: u8,
    height: f32,
    segments: &[Segment<T>],
    selected: T,
    follow: Option<&Follow>,
    pick: impl Fn(&mut S, T, &mut Tx) + 'static,
) -> El {
    let s = kit.scale;
    let pick = Rc::new(pick);
    let width: f32 = segments.iter().map(|segment| segment.width).sum();
    let mut tabs = row().size(width, height);
    let (mut left, mut chosen) = (0.0, None);
    for segment in segments {
        let active = segment.value == selected;
        if active {
            chosen = Some((left, segment.width));
        }
        left += segment.width;
        let name = match segment.face {
            Some(face) => text(segment.label.clone()).font(spelled(s, face)).color(ink(1.0)),
            None => s.label(segment.label.clone(), 12.5, 600.0, 1.0),
        };
        let name = if active { name } else { name.color(WHITE.alpha(0.78)).group_color(WHITE.alpha(0.96)) };
        let face = match segment.metal {
            Some(metal) => {
                let side = s.px(COIN.0);
                row().center_y().gap(s.px(COIN.1)).child(fx::plate(fx::metal_own(metal), side, side, side / 2.0)).child(name)
            }
            None => name,
        };
        let (value, pick) = (segment.value, pick.clone());
        tabs = tabs.child(
            el().key(segment.key.clone())
                .size(segment.width, height)
                .radius(height / 2.0)
                .center()
                .role("button")
                .label(segment.label.clone())
                .focusable(true)
                .checked(active)
                .hover_group_pointer()
                .press_scale(PRESSED)
                .on_press(move |state: &mut S, tx: &mut Tx| pick(state, value, tx))
                .child(face),
        );
    }
    // One bright edge to a window: the surface switch's, which is the one that follows
    // the pointer and the one that stands in the toolbar, on nothing but the background.
    let glass = if follow.is_some() { fx::glass_blob(On::BACKGROUND, 0.35, blob) } else { fx::film_blob(0.35, blob) };
    // The plate under the glass is all a window without materials shows of the pill.
    let mut pill = el()
        .size(width, height)
        .radius(height / 2.0)
        .fill(WHITE.alpha(0.05))
        .child(fx::under(glass, height / 2.0));
    let Some((left, span)) = chosen else { return pill.child(tabs) };
    // A little light on the choice, which also marks it where no glass is drawn.
    let inset = (height * 0.11).round();
    let on_choice = |part: El| {
        part.absolute(left + inset, inset).size(span - inset * 2.0, height - inset * 2.0).radius(height / 2.0 - inset).motion(kit.travel())
    };
    let lit = on_choice(el().key(format!("control-lit-{blob}")).fill(choice()));
    // The marker is barely taller than the pill: where two shapes meet, the glass's own
    // merge already swells the outline by some five points.
    let bulge = (height * 0.03).round();
    let marker = fx::blob(blob).size(span, height + bulge * 2.0).motion(kit.travel());
    // A swell that chases the pointer is motion for its own sake: not with motion off.
    let loupe = follow.and_then(|_| fx::magnifier()).map(|glass| on_choice(glass.key(format!("loupe-{blob}"))));
    let Some(follow) = follow.filter(|_| !kit.still) else {
        return pill.child(lit).child(marker.absolute(left, -bulge)).child(tabs).children(loupe);
    };
    // The marker is laid out at the pill's start and a bound offset carries it: to the
    // pointer while it is over the switch, to the choice otherwise.
    let reach = width - span;
    let under = move |pointer: f32| (pointer - span / 2.0).clamp(0.0, reach);
    follow.place.set([follow.pointer.get().map_or(left, under), 0.0]);
    let (moved, gone) = (follow.clone(), follow.clone());
    tabs = tabs
        .on_pointer_move_any(move |pointer, tx| {
            moved.pointer.set(Some(pointer.x));
            moved.place.set([under(pointer.x), 0.0]);
            tx.live_only();
        })
        .on_hover_change_any(move |inside, tx| {
            if !inside {
                gone.pointer.set(None);
                gone.place.set([left, 0.0]);
            }
            tx.live_only();
        });
    pill = pill.child(lit).child(marker.absolute(0.0, -bulge).live_offset(follow.place.smooth(snappy())));
    pill.child(tabs).children(loupe)
}

/// A switch that is on or off: a ball of the trim metal that slides along a
/// track on a spring, the track in the accent while it is on. `flip` is given
/// what the switch should become.
pub fn toggle<S: 'static>(
    kit: Kit,
    key: impl Into<String>,
    name: &str,
    on: bool,
    flip: impl Fn(&mut S, bool, &mut Tx) + 'static,
) -> El {
    let s = kit.scale;
    // At Windows' Compact this would be 21 points high, too low to hit with ease.
    let (width, height) = (s.px(40.0).max(40.0), s.px(24.0).max(24.0));
    let ball = height - s.px(4.0);
    let inset = (height - ball) / 2.0;
    let track = if on { accent() } else { WHITE.alpha(0.14) };
    let key = key.into();
    let knob = fx::plate(fx::metal_own(kit.metal), ball, ball, ball / 2.0)
        .key(format!("{key}-ball"))
        .absolute(if on { width - ball - inset } else { inset }, inset)
        .shadow(1.0, 3.0, Color::BLACK.alpha(0.35))
        .motion(kit.travel());
    el().key(key)
        .size(width, height)
        .radius(height / 2.0)
        .fill(track)
        .border(1.0, hairline(if on { 0.22 } else { 0.1 }))
        .role("switch")
        .label(name.to_string())
        .focusable(true)
        .checked(on)
        .press_scale(PRESSED)
        .on_press(move |state: &mut S, tx: &mut Tx| flip(state, !on, tx))
        .child(knob)
}

/// A small capsule that is chosen or not: a filter, a tag, one of a few modes.
/// Chosen it is lit in the accent; otherwise it is a quiet outline that lights
/// under the pointer.
pub fn chip<S: 'static>(
    kit: Kit,
    key: impl Into<String>,
    name: &str,
    selected: bool,
    press: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    let s = kit.scale;
    let height = s.px(28.0);
    let face = if selected { accent().alpha(0.9) } else { WHITE.alpha(0.07) };
    let ink = if selected { Color::srgb(INK) } else { WHITE.alpha(0.86) };
    let name_el = s.label(name, 12.0, 600.0, 1.0).color(ink);
    let chip = row()
        .key(key.into())
        .h(height)
        .px(s.px(12.0))
        .radius(height / 2.0)
        .center_y()
        .fill(face)
        .border(1.0, hairline(if selected { 0.3 } else { 0.1 }))
        .role("button")
        .label(name.to_string())
        .focusable(true)
        .checked(selected)
        .hover_group_pointer()
        .press_scale(PRESSED)
        .on_press(press);
    // The same children chosen or not, so the label keeps its identity when it flips.
    chip.child(sheen(height / 2.0).opacity(if selected { 0.0 } else { 1.0 })).child(name_el)
}

/// What a `slider` keeps between view builds: where its ball and fill are
/// drawn. The drag moves these and builds no view.
#[derive(Clone)]
pub struct Slide {
    level: Live<f32>,
    ball: Live<[f32; 2]>,
    /// The hand holds the ball, so the value the view was built with is behind it.
    held: Rc<Cell<bool>>,
    /// The view shows more of the value than the ball does, so it is built at every step.
    shown: bool,
}

impl Default for Slide {
    fn default() -> Slide {
        Slide { level: Live::new(0.0), ball: Live::new([0.0; 2]), held: Default::default(), shown: false }
    }
}

impl Slide {
    /// For a slider whose value is read elsewhere while the hand moves it: a
    /// number beside it, or the glass it sets. The view is built at every step.
    pub fn shown() -> Slide {
        Slide { shown: true, ..Slide::default() }
    }
}

/// A slider `width` points long with a ball of the trim metal, for a `value`
/// from 0 to 1. `change` hears every value the hand passes, with `true` while it
/// still holds the ball and `false` for the one it lets go at. The ball follows
/// the hand through bound values, so a view is built on the press and on the
/// release only: show the number in something bound, or after the release.
pub fn slider<S: 'static>(
    kit: Kit,
    key: impl Into<String>,
    name: &str,
    slide: &Slide,
    value: f32,
    width: f32,
    change: impl Fn(&mut S, f32, bool, &mut Tx) + 'static,
) -> El {
    let s = kit.scale;
    // As high as a `toggle` at the least, for the same reason.
    let (hit, ball, bar) = (s.px(24.0).max(24.0), s.px(18.0), s.px(4.0));
    let travel = (width - ball).max(1.0);
    let value = value.clamp(0.0, 1.0);
    if !slide.held.get() {
        slide.level.set(value);
        slide.ball.set([value * travel, 0.0]);
    }
    let change = Rc::new(change);
    let (dragged, stepped) = (change.clone(), change);
    let hand = slide.clone();
    let drag = move |state: &mut S, drag: &mut Drag, tx: &mut Tx| {
        let level = ((drag.x - ball / 2.0) / travel).clamp(0.0, 1.0);
        let held = drag.phase != Phase::Up;
        hand.held.set(held);
        // Under the hand the ball jumps; only a value set from outside glides.
        hand.level.snap(level);
        hand.ball.snap([level * travel, 0.0]);
        if drag.phase == Phase::Move && !hand.shown {
            tx.live_only();
        }
        dragged(state, level, held, tx);
    };
    let capsule = |color: Color| el().size(width, bar).radius(bar / 2.0).fill(color).absolute(0.0, (hit - bar) / 2.0);
    let glide = |live: &Live<f32>| if kit.still { live.into() } else { live.smooth(snappy()) };
    let fill = capsule(accent()).origin(0.0, 0.5).live_w_frac(glide(&slide.level));
    let key = key.into();
    let knob = fx::plate(fx::metal_own(kit.metal), ball, ball, ball / 2.0)
        .key(format!("{key}-ball"))
        .absolute(0.0, (hit - ball) / 2.0)
        .shadow(1.0, 3.0, Color::BLACK.alpha(0.35))
        .live_offset(if kit.still { (&slide.ball).into() } else { slide.ball.smooth(snappy()) });
    el().key(key)
        .size(width, hit)
        .role("slider")
        .label(name.to_string())
        .a11y_value(format!("{}%", (value * 100.0).round() as i32))
        .range_value(f64::from(value * 100.0), 0.0, 100.0)
        .focusable(true)
        .on_drag(drag)
        .on_step(move |state: &mut S, steps: i32, tx: &mut Tx| {
            stepped(state, (value + steps as f32 * 0.05).clamp(0.0, 1.0), false, tx)
        })
        .child(capsule(WHITE.alpha(0.16)))
        .child(fill)
        .child(knob)
}
