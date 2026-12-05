//! The window's own keys (Space, Down, Escape) and TV mode's two rules: the
//! pointer moving into the bottom of the window brings the controls back, and
//! the window is full screen while they are away.
//!
//! The keys are taken from winit before Slint sees them (`App::listen_to_keys`):
//! Slint hands a key only to the control with the keyboard and its parents, and
//! most of the time nothing has it, so a Space pressed after a click on a cover
//! went nowhere. Taking it first is also what the Mac does (`SpaceToPlay`, a
//! local key monitor), so a button that has the keyboard can't keep Space from
//! playing. A text field with the caret keeps every key.

/// The keys the window answers itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Space,
    Down,
    Escape,
}

/// What the window shows, as far as the keys care.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    Library,
    NowPlaying,
    Lyrics,
}

#[derive(Clone, Copy, Debug)]
pub struct Context {
    /// A text field has the caret: it keeps every key.
    pub typing: bool,
    /// Ctrl, Alt, Shift or the Windows key is held.
    pub modified: bool,
    /// Playback is set up: before, the first-run card has the window.
    pub ready: bool,
    pub shown: Shown,
    /// The controls are put away (`Playing.controls-hidden`); TV mode is that
    /// on Now Playing or Lyrics.
    pub controls_hidden: bool,
    /// A panel, menu or Settings is open over the window.
    pub panel_open: bool,
}

impl Context {
    pub fn tv(&self) -> bool {
        self.controls_hidden && self.shown != Shown::Library
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    TogglePlay,
    ClosePanel,
    /// Brings the controls back, as "Show controls" does.
    LeaveTv,
    /// Now Playing's chevron: back to where the listener came from.
    GoBack,
}

/// What `key` does, or `None` when Slint should have it.
pub fn route(key: Key, context: &Context) -> Option<Action> {
    if context.typing || context.modified || !context.ready {
        return None;
    }
    match key {
        Key::Space => Some(Action::TogglePlay),
        // A panel's own controls may want the arrows.
        Key::Down if context.panel_open => None,
        Key::Escape if context.panel_open => Some(Action::ClosePanel),
        // In TV mode both first bring the controls back, as Escape does on the Mac.
        Key::Down | Key::Escape if context.tv() => Some(Action::LeaveTv),
        // The Mac's Escape on Now Playing is its chevron's (NowPlayingView's
        // LeaveButton, `.cancelAction`); Down presses the same chevron here.
        Key::Down | Key::Escape if context.shown == Shown::NowPlaying => Some(Action::GoBack),
        Key::Down | Key::Escape => None,
    }
}

/// Where the controls sit when they show: the bottom quarter of the window,
/// all the way across. `at` is the pointer's height in the window, 0 at the
/// top and 1 at the bottom.
pub fn in_bottom_zone(at: f32) -> bool {
    at >= 0.75
}

/// TV mode's pointer rule. A move into the bottom of the window brings the
/// controls back, but only a move from outside it since TV mode began: a
/// pointer already resting down there when it began (TV mode was asked for
/// from somewhere else, or the pointer drifted) mustn't undo it at once.
#[derive(Debug, Default)]
pub struct TvPointer {
    /// The pointer has been seen outside the bottom zone since TV mode began.
    armed: bool,
}

impl TvPointer {
    pub fn began(&mut self) {
        self.armed = false;
    }

    /// The pointer moved to `at` (see `in_bottom_zone`) during TV mode: true
    /// when that should end it.
    pub fn moved(&mut self, at: f32) -> bool {
        if !in_bottom_zone(at) {
            self.armed = true;
            return false;
        }
        self.armed
    }
}

/// TV mode makes the window full screen and puts it back as it was. The
/// position, the size and whether it was maximised are kept by winit, which
/// saves the window's placement when it goes full screen and restores it
/// when it leaves (`SetWindowPlacement`). What is kept here is whether TV mode
/// made it full screen at all: a window that was full screen already stays so.
#[derive(Debug, Default)]
pub struct TvScreen {
    /// TV mode is on; whether the window was full screen when it began.
    began_full: Option<bool>,
}

impl TvScreen {
    pub fn is_on(&self) -> bool {
        self.began_full.is_some()
    }

    /// TV mode is now `tv`, with the window full screen or not: the full
    /// screen state to ask the window for, if it should change.
    pub fn follow(&mut self, tv: bool, full_now: bool) -> Option<bool> {
        match (tv, self.began_full) {
            (true, None) => {
                self.began_full = Some(full_now);
                (!full_now).then_some(true)
            }
            (false, Some(began_full)) => {
                self.began_full = None;
                // Left full screen some other way meanwhile: nothing to undo.
                (!began_full && full_now).then_some(false)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(shown: Shown) -> Context {
        Context { typing: false, modified: false, ready: true, shown, controls_hidden: false, panel_open: false }
    }

    #[test]
    fn space_plays_anywhere_but_in_a_text_field() {
        for shown in [Shown::Library, Shown::NowPlaying, Shown::Lyrics] {
            assert_eq!(route(Key::Space, &context(shown)), Some(Action::TogglePlay));
            assert_eq!(route(Key::Space, &Context { panel_open: true, ..context(shown) }), Some(Action::TogglePlay));
            assert_eq!(route(Key::Space, &Context { controls_hidden: true, ..context(shown) }), Some(Action::TogglePlay));
            assert_eq!(route(Key::Space, &Context { typing: true, ..context(shown) }), None);
            assert_eq!(route(Key::Space, &Context { modified: true, ..context(shown) }), None);
        }
        // The first-run card has buttons and fields of its own.
        assert_eq!(route(Key::Space, &Context { ready: false, ..context(Shown::Library) }), None);
    }

    #[test]
    fn down_and_escape_press_now_playings_chevron() {
        let now_playing = context(Shown::NowPlaying);
        assert_eq!(route(Key::Down, &now_playing), Some(Action::GoBack));
        assert_eq!(route(Key::Escape, &now_playing), Some(Action::GoBack));
        assert_eq!(route(Key::Down, &Context { typing: true, ..now_playing }), None);
        assert_eq!(route(Key::Down, &Context { modified: true, ..now_playing }), None);
        // Elsewhere Down stays the page's, and Escape has nothing to leave.
        for shown in [Shown::Library, Shown::Lyrics] {
            assert_eq!(route(Key::Down, &context(shown)), None);
            assert_eq!(route(Key::Escape, &context(shown)), None);
        }
    }

    #[test]
    fn an_open_panel_takes_escape_first_and_keeps_the_arrows() {
        for shown in [Shown::Library, Shown::NowPlaying, Shown::Lyrics] {
            let open = Context { panel_open: true, controls_hidden: true, ..context(shown) };
            assert_eq!(route(Key::Escape, &open), Some(Action::ClosePanel));
            assert_eq!(route(Key::Down, &open), None);
        }
    }

    #[test]
    fn tv_mode_is_left_before_anything_else() {
        for shown in [Shown::NowPlaying, Shown::Lyrics] {
            let tv = Context { controls_hidden: true, ..context(shown) };
            assert_eq!(route(Key::Down, &tv), Some(Action::LeaveTv));
            assert_eq!(route(Key::Escape, &tv), Some(Action::LeaveTv));
        }
        // The controls stay "hidden" while the Library shows, but that isn't TV mode.
        let library = Context { controls_hidden: true, ..context(Shown::Library) };
        assert_eq!(route(Key::Escape, &library), None);
        assert_eq!(route(Key::Down, &library), None);
    }

    #[test]
    fn the_bottom_quarter_is_where_the_controls_sit() {
        assert!(!in_bottom_zone(0.0));
        assert!(!in_bottom_zone(0.5));
        assert!(!in_bottom_zone(0.749));
        assert!(in_bottom_zone(0.75));
        assert!(in_bottom_zone(1.0));
    }

    #[test]
    fn only_a_move_into_the_bottom_brings_the_controls_back() {
        let mut pointer = TvPointer::default();
        pointer.began();
        // Resting down there when TV mode began: moving about there does nothing.
        assert!(!pointer.moved(0.9));
        assert!(!pointer.moved(0.85));
        // Up and back down is a move into it.
        assert!(!pointer.moved(0.4));
        assert!(pointer.moved(0.8));

        // Starting from the top (the hide button is there), moving about above
        // does nothing until the pointer goes down.
        pointer.began();
        assert!(!pointer.moved(0.05));
        assert!(!pointer.moved(0.6));
        assert!(pointer.moved(0.76));

        // A new TV mode starts unarmed again.
        pointer.began();
        assert!(!pointer.moved(0.9));
    }

    #[test]
    fn tv_mode_makes_the_window_full_screen_and_gives_it_back() {
        let mut screen = TvScreen::default();
        // Windowed or maximised: full screen in, out again (winit restores the placement).
        assert_eq!(screen.follow(true, false), Some(true));
        // Asked again while on (the surface changed, the window was resized): nothing.
        assert_eq!(screen.follow(true, true), None);
        assert_eq!(screen.follow(false, true), Some(false));
        assert_eq!(screen.follow(false, false), None);
    }

    #[test]
    fn a_window_full_screen_before_tv_mode_stays_full_screen() {
        let mut screen = TvScreen::default();
        assert_eq!(screen.follow(true, true), None);
        assert_eq!(screen.follow(false, true), None);
        // And the next TV mode from a window is handled afresh.
        assert_eq!(screen.follow(true, false), Some(true));
        assert_eq!(screen.follow(false, true), Some(false));
    }

    #[test]
    fn a_window_that_left_full_screen_by_itself_is_left_alone() {
        let mut screen = TvScreen::default();
        assert_eq!(screen.follow(true, false), Some(true));
        assert_eq!(screen.follow(false, false), None);
    }
}
