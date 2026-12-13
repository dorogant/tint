import Foundation

/// The rules of TV mode that don't need a window: which Down presses leave Now
/// Playing, and when the pointer at the bottom brings the controls back. The
/// window side (the hover events) can only be judged on a real screen.
@main
@MainActor
struct TVModeTests {
    static var checks = 0

    static func main() {
        downArrow()
        bottomZone()
        print("PASS: \(checks) TV mode checks")
    }

    static func check(_ condition: Bool, _ message: String) {
        checks += 1
        precondition(condition, "FAIL: " + message)
    }

    static func downArrow() {
        typealias Down = TVMode.DownArrow
        func outcome(nowPlaying: Bool = false, lyrics: Bool = false, hidden: Bool = false,
                     modifiers: Bool = false, editing: Bool = false, repeated: Bool = false) -> Down {
            Down.outcome(nowPlaying: nowPlaying, lyrics: lyrics, controlsHidden: hidden,
                         otherModifiers: modifiers, editingText: editing, isRepeat: repeated)
        }
        check(outcome(nowPlaying: true) == .leave, "Down on Now Playing presses Leave")
        check(outcome(nowPlaying: true, hidden: true) == .showControls, "with the controls away, Down brings them back first")
        check(outcome(lyrics: true, hidden: true) == .showControls, "Lyrics' hidden controls come back with Down too")
        check(outcome(lyrics: true) == .pass, "Lyrics with its controls keeps Down for its list")
        check(outcome() == .pass, "the Library keeps Down for its lists")
        check(outcome(nowPlaying: true, modifiers: true) == .pass, "⌘↓ stays Volume Down")
        check(outcome(nowPlaying: true, hidden: true, modifiers: true) == .pass, "⌘↓ stays Volume Down in TV mode")
        check(outcome(nowPlaying: true, editing: true) == .pass, "a text field being edited keeps Down")
        check(outcome(nowPlaying: true, repeated: true) == .swallow, "a held Down leaves once, without beeping")
        check(outcome(lyrics: true, hidden: true, repeated: true) == .swallow, "a held Down shows the controls once")
        print("PASS: Down arrow")
    }

    static func bottomZone() {
        let height: CGFloat = 800
        check(!TVMode.BottomZone.contains(y: 599, height: height), "above the bottom quarter is outside")
        check(TVMode.BottomZone.contains(y: 600, height: height), "the bottom quarter starts at three quarters down")
        check(TVMode.BottomZone.contains(y: 800, height: height), "the window's bottom edge is inside")
        check(!TVMode.BottomZone.contains(y: 700, height: 0), "a window not yet measured has no zone")

        var zone = TVMode.BottomZone()
        zone.begin()
        check(!zone.moved(toY: 700, height: height), "a pointer already resting in the zone when TV mode began does nothing")
        check(!zone.moved(toY: 760, height: height), "nor does moving about inside it")
        check(!zone.moved(toY: 300, height: height), "leaving the zone does nothing by itself")
        check(zone.moved(toY: 650, height: height), "moving into the zone after that brings the controls back")

        zone.begin()
        check(!zone.moved(toY: 100, height: height), "the first move after TV mode began is above the zone")
        check(zone.moved(toY: 700, height: height), "then a move into the zone brings the controls back")

        zone.begin()
        check(!zone.moved(toY: 400, height: height), "the pointer starts above the zone")
        zone.resized()
        check(!zone.moved(toY: 1000, height: 1200), "full screen sliding the zone under the pointer doesn't count")
        check(zone.moved(toY: 500, height: 1200) == false && zone.moved(toY: 1000, height: 1200),
              "after a move out, moving back into the zone counts")

        zone.begin()
        check(!zone.moved(toY: 780, height: height), "a pointer in the zone at the start does nothing")
        zone.left()
        check(zone.moved(toY: 790, height: height), "coming back into the window through the zone counts")
        print("PASS: bottom zone")
    }
}
