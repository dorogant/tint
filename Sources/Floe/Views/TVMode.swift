import Foundation

/// The rules of TV mode (Now Playing or Lyrics with the controls put away,
/// ⇧⌘H) that don't need a window, kept apart so `scripts/test-tvmode.sh` can
/// check them: which key presses the Leave button, when the pointer brings the
/// controls back, and whose full screen it is.
enum TVMode {
    /// What a key press of the bare Down arrow does.
    enum DownArrow: Equatable {
        /// Not Down's to take: the event goes on as if nobody had looked.
        case pass
        /// Taken, and nothing done: a held key's repeats after the first press,
        /// which would otherwise beep at the end of Now Playing.
        case swallow
        case showControls
        case leave

        /// Down presses Now Playing's Leave button, the way Escape does; with the
        /// controls away it brings them back first, as Escape does then. On
        /// Lyrics, whose list may want the arrows, it only brings the controls back.
        static func outcome(nowPlaying: Bool, lyrics: Bool, controlsHidden: Bool,
                            otherModifiers: Bool, editingText: Bool, isRepeat: Bool) -> DownArrow {
            // ⌘↓ is Volume Down, and a text field moves its caret with Down.
            guard !otherModifiers, !editingText else { return .pass }
            if controlsHidden && (nowPlaying || lyrics) { return isRepeat ? .swallow : .showControls }
            guard nowPlaying else { return .pass }
            return isRepeat ? .swallow : .leave
        }
    }

    /// While the controls are away, moving the pointer into the bottom quarter
    /// of the window, where the transport controls normally are, brings them
    /// back. Only a move into it counts: a pointer that was already resting
    /// there when they went (put away with ⇧⌘H, say), or that a resize slid
    /// under it, must leave first.
    struct BottomZone {
        /// The share of the window's height, from the bottom, that counts.
        static let share: CGFloat = 0.25

        /// Whether the pointer has been seen outside the zone since the controls went.
        private(set) var armed = false

        static func contains(y: CGFloat, height: CGFloat) -> Bool {
            height > 0 && y >= height * (1 - share)
        }

        /// The controls just went: where the pointer rests isn't known yet.
        mutating func begin() { armed = false }

        /// The window changed size (full screen, mostly), so the zone moved
        /// under a pointer that may not have moved at all.
        mutating func resized() { armed = false }

        /// The pointer left the window: it comes back from outside the zone.
        mutating func left() { armed = true }

        /// The pointer moved to `y`, measured down from the top of a window
        /// `height` tall. True when that brings the controls back.
        mutating func moved(toY y: CGFloat, height: CGFloat) -> Bool {
            guard Self.contains(y: y, height: height) else {
                armed = true
                return false
            }
            return armed
        }
    }

    /// Putting the controls away takes the window to full screen, and bringing
    /// them back leaves it, but only if TV mode is what entered it. Full screen
    /// takes a moment each way and AppKit ignores a toggle while it moves, so a
    /// change of mind mid-way is kept and acted on when the move ends. A person
    /// leaving full screen by themselves (the green button, ⌃⌘F) keeps TV mode
    /// in the window, as it was before it went full screen, and it is then not
    /// TV mode's to leave.
    struct FullScreen {
        enum Phase: Equatable { case windowed, entering, full, exiting }

        private(set) var phase = Phase.windowed
        /// Whether TV mode put the window into full screen (or is putting it there).
        private(set) var ours = false
        private var tvMode = false
        /// A toggle asked for while full screen was moving, to make when it stops.
        private var pending = false

        /// What the window was found in, read when nothing is moving: full screen
        /// may have been entered before anyone here was watching.
        mutating func sync(fullScreen: Bool) {
            guard phase == .windowed || phase == .full else { return }
            phase = fullScreen ? .full : .windowed
        }

        /// TV mode began or ended. True when the window should toggle full screen now.
        mutating func setTVMode(_ on: Bool) -> Bool {
            guard on != tvMode else { return false }
            tvMode = on
            switch (on, phase) {
            // Back on before the way in had begun or ended: it simply goes on.
            case (true, .entering) where ours, (true, .windowed) where ours:
                pending = false
            case (true, .windowed):
                ours = true
                pending = false
                return true
            case (true, .exiting):
                pending = true
            case (false, .full) where ours:
                ours = false
                return true
            // Still windowed but ours: the toggle was asked for and AppKit hasn't
            // said it began. It will, and leaving waits for it to end.
            case (false, .entering) where ours, (false, .windowed) where ours:
                pending = true
            case (false, .exiting):
                pending = false
            default:
                break
            }
            return false
        }

        mutating func willEnter() { phase = .entering }

        /// True when full screen should be left again at once: TV mode ended on the way in.
        mutating func didEnter() -> Bool {
            phase = .full
            guard pending else { return false }
            pending = false
            ours = false
            return !tvMode
        }

        /// Anyone's exit but TV mode's own (which gives up `ours` as it asks)
        /// means the person took the window out of full screen.
        mutating func willExit() {
            phase = .exiting
            ours = false
        }

        /// True when full screen should be entered again: TV mode began on the way out.
        mutating func didExit() -> Bool {
            phase = .windowed
            ours = false
            guard pending else { return false }
            pending = false
            guard tvMode else { return false }
            ours = true
            return true
        }
    }
}
