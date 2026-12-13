import Foundation

/// The rules of TV mode (Now Playing or Lyrics with the controls put away,
/// ⇧⌘H) that don't need a window, kept apart so `scripts/test-tvmode.sh` can
/// check them: which key presses the Leave button, and when the pointer brings
/// the controls back.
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
}
