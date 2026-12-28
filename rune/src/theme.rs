//! Tint's colours, type and the ruler every view measures with. The Swift names
//! are kept (`Theme`, `InterfaceScale`, `FloeMotion`) so a view can be read next
//! to the one it was ported from.

use crate::cut;
use crate::fx::{self, On};
use crate::words;
use rune::{Color, Curve, Easing, El, HelpLook, Icon, Shadow, Spring, TextStyle, Transition, col, icon, text};
use std::borrow::Cow;
use std::cell::Cell;

pub const WHITE: Color = Color::WHITE;
pub const BLACK: Color = Color::BLACK;

/// `Theme.secondary` and `Theme.tertiary`: quieter text, as white at these opacities.
pub const SECONDARY: f32 = 0.62;
pub const TERTIARY: f32 = 0.4;

/// The colour of what went wrong or is missing: the Mac's `.orange` on a dark ground.
pub const TROUBLE: u32 = 0xff9f0a;
/// What is written on the accent. White would be lost on the pale ones a cover gives.
pub const INK: u32 = 0x06101c;

thread_local! {
    /// What the window is wearing: the accent, and how much its glass hides. Set
    /// at the start of every view build, so the helpers below need not be handed
    /// the settings, and views built outside a window (a test's) get the defaults.
    static WORN: Cell<(u32, f32, Eyes)> = const { Cell::new((0x56aaff, DESIGNED_GLASS, Eyes { solid: false, strong: false })) };
}

/// The glass opacity the panels' own numbers below were chosen at: the Mac's default.
const DESIGNED_GLASS: f32 = 0.62;

pub(crate) fn wear(accent: u32, glass: f32, eyes: Eyes) {
    WORN.set((accent, glass, eyes));
}

/// What the listener asks every app for in the system's settings, to see better. The Mac app's glass
/// is the system's and does it by itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Eyes {
    /// Nothing is to show through what words stand on: Reduce Transparency on a Mac, Transparency
    /// Effects switched off in Windows. Glass is a plate then.
    pub solid: bool,
    /// Words, glyphs and edges are to stand out more: Increase Contrast, or one of Windows' contrast
    /// themes. Those would have the system's own colours used as well, which this doesn't.
    pub strong: bool,
}

impl Eyes {
    pub fn new(solid: bool, strong: bool) -> Eyes {
        // As the Mac has it: more contrast switches the other on with it.
        Eyes { solid: solid || strong, strong }
    }
}

pub(crate) fn eyes() -> Eyes {
    WORN.get().2
}

/// White at `opacity`, as words and glyphs are drawn. Where more contrast is asked for, what is quiet
/// is hardly quieter than the rest any more; what is fainter than any words (0.36 and less: a button that
/// can't be pressed, what a field says while it is empty) stays the faintest.
pub(crate) fn ink(opacity: f32) -> Color {
    WHITE.alpha(match opacity {
        _ if !eyes().strong => opacity,
        faint if faint <= 0.36 => faint * 1.5,
        quiet => 0.8 + (quiet - 0.36) * 0.3125,
    })
}

/// A plate of `opacity` that says something of what lies on it: that it is chosen, or under the pointer.
fn lit(opacity: f32) -> Color {
    WHITE.alpha(if eyes().strong { opacity * 2.4 } else { opacity })
}

/// The light on the choice of a switch, which marks it alone where the glass doesn't swell round it.
pub(crate) fn choice() -> Color {
    lit(if eyes().solid { 0.14 } else { 0.08 })
}

/// An edge of `opacity`, or one that is plainly seen.
pub(crate) fn hairline(opacity: f32) -> Color {
    WHITE.alpha(if eyes().strong { 0.55 } else { opacity })
}

pub fn accent() -> Color {
    Color::srgb(accent_hex())
}

/// How far words stand out from what they are on at the least, 1 to 21, as the web's rules have it for small ones.
const READS: f32 = 4.5;

/// The accent as the colour of words. Where more contrast is asked for, the row of the song on the player is lit up
/// (`selection`), and its title was lost on that: it stood out 2 or 3 to 1. There it goes towards white, as far as it
/// takes to be read and no further.
pub fn accent_ink() -> Color {
    let own = accent();
    if !eyes().strong {
        return own;
    }
    let row = Color::srgb(fx::between(fx::plate_color(veil(PANEL), false), 0xffffff, selection().a));
    let (has, needs) = (own.luminance(), READS * (row.luminance() + 0.05) - 0.05);
    own.mix(WHITE, ((needs - has) / (1.0 - has)).clamp(0.0, 1.0))
}

/// The accent as 0xRRGGBB, which is how a light (`fx::glow`, `fx::radar`) is told its colour.
pub fn accent_hex() -> u32 {
    WORN.get().0
}

/// The accent under the pointer: a fifth of the way to white.
pub fn accent_hover() -> Color {
    let lift = |shift: u32| {
        let channel = accent_hex() >> shift & 0xff;
        (channel + (0xff - channel) / 5) << shift
    };
    Color::srgb(lift(16) | lift(8) | lift(0))
}

/// A panel's veil at the listener's glass opacity.
fn veil(designed: f32) -> f32 {
    (designed * WORN.get().1 / DESIGNED_GLASS).clamp(0.0, 0.96)
}

/// `Theme.hover`, `Theme.selection` and `Theme.well`.
pub fn hover() -> Color {
    lit(0.06)
}

pub fn selection() -> Color {
    lit(0.1)
}

pub fn well() -> Color {
    lit(0.06)
}

/// `FloeMotion.hoverIn`, `.hoverOut`, `.press`, `.release` and `.glide`.
pub fn hover_in() -> Spring {
    Spring::new(0.16, 0.0)
}

pub fn hover_out() -> Spring {
    Spring::new(0.24, 0.0)
}

pub fn press() -> Spring {
    Spring::new(0.14, 0.0)
}

pub fn release() -> Spring {
    Spring::new(0.3, 0.12)
}

pub fn glide() -> Spring {
    Spring::new(0.3, 0.08)
}

/// The springs things move on when the layout changes under them: `snappy` for
/// what answers a press (a selection jumping to another tab), `smooth` for what
/// travels far (a cover flying to another page), `bouncy` for what arrives (a
/// tile added to a row). One of the three, not a new spring per view.
pub fn snappy() -> Spring {
    Spring::new(0.24, 0.0)
}

pub fn smooth() -> Spring {
    Spring::new(0.42, 0.0)
}

pub fn bouncy() -> Spring {
    Spring::new(0.42, 0.26)
}

/// `Support/InterfaceScale.swift`. Size literals in the views are Compact points and
/// pass through here; type, spacing and artwork grow rather than the window being
/// magnified, which would blur text and leave hit areas behind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    pub factor: f32,
    /// Window margin and the gap between panels.
    pub margin: f32,
    /// From a page panel's edge to its content.
    pub gutter: f32,
    /// How far a hover or selection plate reaches past what it holds.
    pub plate: f32,
    /// Between the sections of a page.
    pub section_gap: f32,
    /// From a section header to its content.
    pub header_gap: f32,
    /// Panels' corners.
    pub corner: f32,
}

impl Scale {
    /// Windows' own smallest, which no Mac shows.
    pub const TINY: Scale =
        Scale { factor: 0.8, margin: 6.0, gutter: 22.0, plate: 6.0, section_gap: 26.0, header_gap: 10.0, corner: 14.0 };
    /// Windows' Compact, and the Mac's smallest.
    pub const SMALL: Scale =
        Scale { factor: 0.89, margin: 7.0, gutter: 25.0, plate: 7.0, section_gap: 28.0, header_gap: 11.0, corner: 16.0 };
    pub const COMPACT: Scale =
        Scale { factor: 1.0, margin: 8.0, gutter: 28.0, plate: 8.0, section_gap: 32.0, header_gap: 12.0, corner: 18.0 };
    pub const STANDARD: Scale =
        Scale { factor: 1.12, margin: 9.0, gutter: 32.0, plate: 9.0, section_gap: 36.0, header_gap: 14.0, corner: 20.0 };
    pub const LARGE: Scale =
        Scale { factor: 1.25, margin: 10.0, gutter: 36.0, plate: 10.0, section_gap: 40.0, header_gap: 15.0, corner: 22.0 };
    pub const LARGER: Scale =
        Scale { factor: 1.4, margin: 11.0, gutter: 40.0, plate: 11.0, section_gap: 45.0, header_gap: 17.0, corner: 25.0 };
    pub const HUGE: Scale =
        Scale { factor: 1.5, margin: 12.0, gutter: 42.0, plate: 12.0, section_gap: 48.0, header_gap: 18.0, corner: 27.0 };
    /// The Mac's largest.
    pub const HUGEST: Scale =
        Scale { factor: 1.68, margin: 13.0, gutter: 47.0, plate: 13.0, section_gap: 54.0, header_gap: 20.0, corner: 30.0 };

    /// This ruler made shorter or longer, for a page whose parts shrink with its window.
    pub fn by(self, share: f32) -> Scale {
        Scale { factor: self.factor * share, ..self }
    }

    /// The whole of it so many times as long, for a large screen (`growth`): what stands between the panels and in
    /// their corners too, in whole points.
    pub fn grown(self, times: f32) -> Scale {
        if times == 1.0 {
            return self;
        }
        let whole = |points: f32| (points * times).round();
        Scale {
            factor: self.factor * times,
            margin: whole(self.margin),
            gutter: whole(self.gutter),
            plate: whole(self.plate),
            section_gap: whole(self.section_gap),
            header_gap: whole(self.header_gap),
            corner: whole(self.corner),
        }
    }

    /// A Compact length at this size, in whole points so edges stay sharp.
    pub fn px(self, points: f32) -> f32 {
        if self.factor == 1.0 { points } else { (points * self.factor).round() }
    }

    /// A Compact type size at this size, in half points.
    pub fn type_size(self, size: f32) -> f32 {
        if self.factor == 1.0 { size } else { (size * self.factor * 2.0).round() / 2.0 }
    }

    /// Text in white at `opacity`. Large titles tighten as the system font does.
    pub fn label(self, value: impl Into<String>, size: f32, weight: f32, opacity: f32) -> El {
        label(value, self.type_size(size), weight, opacity)
    }

    /// The name a page is headed with, as large as it fits `width` on one line. A name too
    /// long for that at the smallest size goes on two; what is cut even so is read on hover.
    pub fn headline(self, name: &str, width: f32, opacity: f32) -> El {
        let fits = |size: &f32| self.wide(name, *size, 800.0) <= width;
        let title = match [40.0, 34.0].into_iter().find(fits) {
            Some(size) => self.label(name, size, 800.0, opacity),
            None => self.lines(name, 28.0, 800.0, opacity, width, 2),
        };
        title.w_full().role("heading")
    }

    /// `label` for a name that has one line of `width` points and may be longer: it is cut there. In a list
    /// it is always this one and not `label` with `truncate`, which costs twenty times as much (`cut`).
    pub fn line(self, name: &str, size: f32, weight: f32, opacity: f32, width: f32) -> El {
        let end = self.end(name, size, weight, width);
        if end == name.len() {
            return self.label(name, size, weight, opacity).max_w(width).truncate();
        }
        // As wide as its room and not as what is left of it, so what comes after it stays in its place.
        self.label(cut::shown(name, end), size, weight, opacity).label(name).w(width).truncate()
    }

    /// `line` with the whole name under the pointer where it is cut.
    pub fn told(self, name: &str, size: f32, weight: f32, opacity: f32, width: f32) -> El {
        let line = self.line(name, size, weight, opacity, width);
        if self.end(name, size, weight, width) < name.len() { line.help(name) } else { line.help_when_truncated(name) }
    }

    /// `told` for words that have so many `lines`, one under the other.
    pub fn lines(self, words: &str, size: f32, weight: f32, opacity: f32, width: f32, lines: usize) -> El {
        let end = self.end_of(words, size, weight, width, lines);
        if end == words.len() {
            return self.label(words, size, weight, opacity).max_lines(lines).help_when_truncated(words);
        }
        self.label(cut::shown(words, end), size, weight, opacity).label(words).max_lines(lines).help(words)
    }

    /// How much of `name` such a line shows, in bytes.
    pub fn end(self, name: &str, size: f32, weight: f32, width: f32) -> usize {
        cut::end(name, style(self.type_size(size), weight), width)
    }

    /// The same of `lines`.
    pub fn end_of(self, words: &str, size: f32, weight: f32, width: f32, lines: usize) -> usize {
        cut::end_of(words, style(self.type_size(size), weight), width, lines)
    }

    /// How wide `words` are on one line, in points.
    pub fn wide(self, words: &str, size: f32, weight: f32) -> f32 {
        rune::text::measure(words, &[], style(self.type_size(size), weight), None).0
    }

    /// Figures that keep their width as they change: times, counts.
    pub fn digits(self, value: impl Into<String>, size: f32, weight: f32, opacity: f32) -> El {
        text(value.into()).font(self.even(size, weight)).color(ink(opacity))
    }

    /// How wide such figures are, in points.
    pub fn figures(self, value: &str, size: f32, weight: f32) -> f32 {
        rune::text::measure(value, &[], self.even(size, weight), None).0
    }

    fn even(self, size: f32, weight: f32) -> TextStyle {
        TextStyle::new(self.type_size(size), weight).features("'tnum' 1")
    }

    pub fn symbol(self, glyph: &'static Icon, size: f32, opacity: f32) -> El {
        symbol(glyph, self.px(size), opacity)
    }

    /// A page panel: the frosted glass the library, the player and the lyrics sit on.
    pub fn panel(self) -> El {
        self.page(fx::sheet(On::BACKGROUND, veil(PANEL)))
    }

    /// `panel` for what keeps clear of its corners by itself, and is not cut to them. Once a list that
    /// scrolls is cut round, Rune can't tell which of the window's shapes are, and draws every one with
    /// the shader that can do anything: a dark veil over the window took an M3 1.1 ms instead of 0.4.
    pub fn uncut(self) -> El {
        col().radius(self.corner).child(fx::under(fx::sheet(On::BACKGROUND, veil(PANEL)), self.corner))
    }

    /// A page with nothing to it but its place. Now Playing is one: over a live background it is
    /// a view onto it and has no glass of its own. What moves there is seen as it is, only a
    /// little darker, and that out to the window's edges (`dusk`), for a pane as large as the page
    /// showed its rim wherever a light crossed it.
    pub fn bare(self) -> El {
        col().radius(self.corner).clip_rounded(self.corner)
    }

    /// A page of words over a live background, on lightly frosted glass: what moves behind it keeps its
    /// shapes, and a crest of light is held where a line waiting its turn is not lost against it.
    pub fn reading(self) -> El {
        self.page(words(On::BACKGROUND, self.corner))
    }

    fn page(self, glass: El) -> El {
        self.bare().child(fx::under(glass, self.corner))
    }

    /// Glass that floats over what it stands `on` and lets it show through, blurred: the bar.
    pub fn floating(self, on: On) -> El {
        col().radius(self.corner).child(fx::under(fx::sheet(on, veil(0.65)), self.corner))
    }

    /// What a button opens over the page. A plate and not glass: its rows are small, and
    /// what they would lie over is a page of covers. It comes and goes quicker than Rune would
    /// have it (0.3 s and 0.24 s): for as long as it does, the page's words show through its own.
    pub fn popover(self) -> El {
        let (arrive, leave) = (Curve::tween(0.16, Easing::EASE_OUT), Curve::tween(0.1, Easing::EASE_IN));
        col()
            .radius(self.corner)
            .clip_rounded(self.corner)
            .fill(Color::srgb(0x181e27))
            .shadow(5.0, 24.0, BLACK.alpha(0.3))
            .border(1.0, hairline(0.0))
            .transition(Transition::opacity())
            .transition_motion(arrive, leave)
    }

    /// What a button is for, shown while the pointer rests on it: a plate as a popover's, only
    /// lighter, for it lies on those too. Rune's own is a flat grey card, which Windows showed.
    pub fn hint(self) -> HelpLook {
        let shadow = Shadow { y: 3.0, blur: 14.0, color: BLACK.alpha(0.35), ..Shadow::default() };
        HelpLook::system(true)
            .fill(Color::srgb(0x2a313d))
            .ink(WHITE.alpha(0.92))
            .ring(1.0, hairline(0.08))
            .radius(self.px(8.0))
            .padding(self.px(9.0), self.px(5.0))
            .font(style(self.type_size(11.5), 500.0).lh(self.px(15.0)))
            .max_width(Some(self.px(300.0)))
            .gap(self.px(6.0))
            .margin(self.px(8.0))
            .shadows([shadow])
            .fade(0.12, 0.08, 0.96)
            .skip_delay(0.3)
    }
}

/// How dark the pages' own glass is: the frosted panel, the view onto a live background and
/// the sheet that words sit on.
const PANEL: f32 = 0.68;
const PANE: f32 = 0.2;
const WORDS: f32 = 0.32;

/// How much the window darkens a live background behind Now Playing. That page has no plate: the
/// background is what it is there to show.
pub(crate) fn dusk() -> f32 {
    if eyes().solid { 0.6 } else { veil(PANE) }
}

/// The pane of lightly frosted glass words sit on over a live background.
fn words(on: On, corner: f32) -> El {
    fx::under(fx::sheer(on, veil(WORDS)), corner)
}

/// `words` for those beside the player, on its `Scale::pane`. Keyed by what it is made of, which another background may
/// change: one then fades into the other, as the backgrounds do.
pub(crate) fn slab(live: bool, corner: f32) -> El {
    words(on_pane(live), corner).key(if live { "slab-glass" } else { "slab-plate" })
}

/// What the glass on `Scale::pane` stands on, and what stands on `words`, on a page of their own
/// (`Scale::reading`) or beside the player. Without a live background those pages have a soft
/// copy of the cover on them (`playing::depth`).
pub(crate) fn on_pane(live: bool) -> On {
    if live { On::BACKGROUND } else { On::SOFT }
}

pub(crate) fn on_words(live: bool) -> On {
    on_pane(live).sheer(veil(WORDS))
}

/// Unscaled text, for callers that already hold a size in points.
pub fn label(value: impl Into<String>, size: f32, weight: f32, opacity: f32) -> El {
    let value = value.into();
    let words = match words::apart(&value) {
        Cow::Owned(marked) => text(marked).label(value),
        Cow::Borrowed(_) => text(value),
    };
    words.font(style(size, weight)).color(ink(opacity))
}

fn style(size: f32, weight: f32) -> TextStyle {
    if size >= TITLE && weight >= 700.0 { crate::faces::title(size) } else { TextStyle::new(size, weight) }
}

/// From this many points on, bold words are a title.
const TITLE: f32 = 20.0;

pub fn symbol(glyph: &'static Icon, size: f32, opacity: f32) -> El {
    icon(glyph, size).color(ink(opacity))
}

/// `Format.duration(ms:)`: minutes and seconds, the minutes running past 59 as the Mac's do.
pub fn duration(ms: f64) -> String {
    let seconds = (ms.max(0.0) / 1000.0) as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fx::{channels, plate_color};
    use crate::settings::{Accent, Settings};

    /// How bright a colour is where the web's rules of contrast count, 0.05 to 1.05.
    fn light(channels: [f32; 3]) -> f32 {
        let linear = channels.map(|channel| match channel / 255.0 {
            dark if dark <= 0.04045 => dark / 12.92,
            rest => ((rest + 0.055) / 1.055).powf(2.4),
        });
        0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2] + 0.05
    }

    /// `ground` with white at `opacity` over it.
    fn under_white(ground: u32, opacity: f32) -> [f32; 3] {
        channels(ground).map(|channel| channel + (255.0 - channel) * opacity)
    }

    /// How far white at `opacity` stands out from `ground`, 1 to 21, as those rules have it.
    fn stands_out(opacity: f32, ground: u32) -> f32 {
        light(under_white(ground, opacity)) / light(channels(ground))
    }

    /// What is between the panels grows with what is on them, and every edge stays sharp.
    #[test]
    fn the_whole_ruler_grows_to_whole_points() {
        for own in [Scale::SMALL, Scale::COMPACT, Scale::STANDARD, Scale::LARGE] {
            assert_eq!(own.grown(1.0), own, "on a laptop it is the one that was chosen");
            for times in [1.05, 1.3, 2.0, 2.2] {
                let grown = own.grown(times);
                assert!((grown.factor / own.factor - times).abs() < 0.001);
                let lengths = |s: Scale| [s.margin, s.gutter, s.plate, s.section_gap, s.header_gap, s.corner];
                for (before, after) in lengths(own).into_iter().zip(lengths(grown)) {
                    assert!((after - before * times).abs() <= 0.5 && after == after.round(), "{before} is {after} at {times} times");
                }
            }
        }
    }

    #[test]
    fn where_more_contrast_is_asked_for_quiet_words_can_be_read_on_every_plate() {
        assert_eq!(ink(TERTIARY).a, TERTIARY, "words change for a listener who asked for nothing");
        wear(0x56aaff, DESIGNED_GLASS, Eyes::new(false, true));
        let (asked, quietest, disabled) = (eyes(), ink(TERTIARY).a, ink(0.3).a);
        wear(0x56aaff, DESIGNED_GLASS, Eyes::default());
        assert!(asked.solid, "something shows through what words stand on, with more contrast asked for");
        for veil in [0.0, 0.2, 0.35, veil(WORDS), veil(0.65), veil(PANEL)] {
            for stands_on_a_page in [false, true] {
                let plate = plate_color(veil, stands_on_a_page);
                let (quietest, disabled) = (stands_out(quietest, plate), stands_out(disabled, plate));
                assert!(quietest > 7.0, "quiet words stand out {quietest:.1} to 1 from {plate:06x}");
                assert!(disabled < quietest * 0.6, "a button that can't be pressed looks like one that can on {plate:06x}");
            }
        }
    }

    /// The row of the song on the player is lit up there, and its title is in the accent.
    #[test]
    fn where_more_contrast_is_asked_for_words_in_the_accent_can_be_read_on_a_lit_row() {
        let (thinnest, thickest) = Settings::GLASS.into_inner();
        // Tint's own accents, and what covers gave: a dim blue, a red and a yellow that needs no help.
        for own in Accent::ALL.iter().map(|accent| accent.color()).chain([0x5286d6, 0xff453a, 0xffe08a]) {
            for glass in [thinnest, Settings::DEFAULT_GLASS, thickest] {
                wear(own, glass, Eyes::default());
                assert_eq!(accent_ink(), accent(), "words change for a listener who asked for nothing");
                wear(own, glass, Eyes::new(false, true));
                let row = light(under_white(plate_color(veil(PANEL), false), selection().a));
                let [before, now] = [accent(), accent_ink()].map(|ink| (ink.luminance() + 0.05) / row);
                assert!(now >= READS * 0.99, "words in {own:06x} stand out {now:.2} to 1 from a lit row, at a glass of {glass}");
                assert!(now <= before.max(READS * 1.01), "{own:06x} is {now:.2} to 1 and no longer the accent, where {before:.2} was enough");
            }
        }
        wear(0x56aaff, DESIGNED_GLASS, Eyes::default());
    }
}
