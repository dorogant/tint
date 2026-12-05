import Foundation

/// The rules of TV mode that don't need a window: which Down presses leave Now
/// Playing, when the pointer at the bottom brings the controls back, and when
/// TV mode may take the window out of full screen. The window side (AppKit's
/// full screen, the hover events) can only be judged on a real screen.
@main
@MainActor
struct TVModeTests {
    static var checks = 0

    static func main() {
        downArrow()
        bottomZone()
        fullScreen()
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

    static func fullScreen() {
        typealias Book = TVMode.FullScreen

        // The plain round trip: TV mode enters full screen and leaves it.
        var book = Book()
        book.sync(fullScreen: false)
        check(book.setTVMode(true), "TV mode in a window asks for full screen")
        check(book.ours, "and it's TV mode's full screen")
        book.willEnter()
        check(!book.didEnter(), "nothing more to do once in")
        check(!book.setTVMode(true), "telling it again asks nothing")
        check(book.setTVMode(false), "leaving TV mode leaves the full screen it entered")
        book.willExit()
        check(!book.didExit(), "nothing more to do once out")
        check(book.phase == .windowed && !book.ours, "back in a window, owning nothing")

        // Already full screen: TV mode leaves it alone, both ways.
        book = Book()
        book.sync(fullScreen: true)
        check(!book.setTVMode(true), "TV mode in full screen asks for nothing")
        check(!book.setTVMode(false), "and leaving TV mode doesn't leave a full screen it didn't enter")
        check(book.phase == .full, "the person's full screen stays")

        // Full screen entered by the person while TV mode was entering it isn't possible,
        // but entered by them later, after TV mode ended, isn't TV mode's either.
        book = Book()
        _ = book.setTVMode(true)
        book.willEnter()
        _ = book.didEnter()
        // The person leaves full screen themselves (green button, ⌃⌘F).
        book.willExit()
        check(!book.ours, "a full screen the person left is no longer TV mode's")
        check(!book.didExit(), "and TV mode stays, in the window")
        check(!book.setTVMode(false), "ending TV mode afterwards doesn't toggle full screen back on")
        check(book.phase == .windowed, "the window stays a window")

        // TV mode ends while full screen is still on its way in.
        book = Book()
        _ = book.setTVMode(true)
        book.willEnter()
        check(!book.setTVMode(false), "no toggle mid-way: AppKit would ignore it")
        check(book.didEnter(), "once in, full screen is left at once")
        book.willExit()
        check(!book.didExit(), "and that's the end of it")
        check(book.phase == .windowed && !book.ours, "back in a window")

        // TV mode ends before AppKit has even said full screen began.
        book = Book()
        _ = book.setTVMode(true)
        check(!book.setTVMode(false), "no second toggle before the first has begun")
        book.willEnter()
        check(book.didEnter(), "once in, full screen is left")

        // Off and on again before the way in began: one toggle only.
        book = Book()
        _ = book.setTVMode(true)
        _ = book.setTVMode(false)
        check(!book.setTVMode(true), "back on before it began asks for nothing more")
        book.willEnter()
        check(!book.didEnter(), "and full screen stays")
        check(book.ours, "TV mode's")
        check(book.setTVMode(false), "so leaving TV mode leaves it")

        // Off and on again on the way in: it stays.
        book = Book()
        _ = book.setTVMode(true)
        book.willEnter()
        _ = book.setTVMode(false)
        _ = book.setTVMode(true)
        check(!book.didEnter(), "a change of mind mid-way leaves full screen on")
        check(book.ours, "still TV mode's")

        // TV mode begins again while TV mode's full screen is on its way out.
        book = Book()
        _ = book.setTVMode(true)
        book.willEnter()
        _ = book.didEnter()
        _ = book.setTVMode(false)
        book.willExit()
        check(!book.setTVMode(true), "no toggle mid-way out")
        check(book.didExit(), "once out, full screen is entered again")
        check(book.ours, "as TV mode's")

        // On and off again while it's on its way out: it stays out.
        book = Book()
        _ = book.setTVMode(true)
        book.willEnter()
        _ = book.didEnter()
        _ = book.setTVMode(false)
        book.willExit()
        _ = book.setTVMode(true)
        _ = book.setTVMode(false)
        check(!book.didExit(), "a change of mind mid-way out leaves the window a window")

        // The person's own full screen, entered while TV mode was on in a window.
        book = Book()
        _ = book.setTVMode(true)
        book.willEnter()
        _ = book.didEnter()
        book.willExit()
        _ = book.didExit()
        book.willEnter()
        check(!book.didEnter(), "the person going full screen again needs nothing from TV mode")
        check(!book.ours, "and it's theirs")
        check(!book.setTVMode(false), "so ending TV mode leaves it on")

        // Full screen moving is never overwritten by what the window was found in.
        book = Book()
        _ = book.setTVMode(true)
        book.willEnter()
        book.sync(fullScreen: false)
        check(book.phase == .entering, "a sync mid-way doesn't forget the move")
        print("PASS: full screen bookkeeping")
    }
}
