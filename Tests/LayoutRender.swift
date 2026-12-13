import AppKit
import IOSurface
import SwiftUI
import WebKit

/// Renders the real main window offscreen with a fixture library and writes
/// PNGs (2x) of each page, the toolbar and the sidebar, for layout review.
/// Nothing is shown on screen and nothing talks to Spotify. See scripts/test-layout.sh.
@main @MainActor
struct LayoutRender {
    static let size = CGSize(width: 1710, height: 1000)

    static func main() async {
        setvbuf(stdout, nil, _IOLBF, 0) // line by line, so a log being followed stays current
        let environment = ProcessInfo.processInfo.environment
        let output = URL(fileURLWithPath: environment["FLOE_LAYOUT_DIR"] ?? "/tmp/tint-layout", isDirectory: true)
        try? FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)
        let only = environment["FLOE_LAYOUT_ONLY"].map { Set($0.split(separator: ",").map(String.init)) }

        FixtureProtocol.install()
        // Flat glass (the snapshot path). Volatile, and the settings below live in
        // temporary plists, so the app's own preferences are untouched.
        // FLOE_LAYOUT_REAL_GLASS=1 keeps Liquid Glass, which renders in the toolbar but not in the content;
        // FLOE_LAYOUT_REDUCE_MOTION=1 renders with the app's Reduce Motion on.
        var defaults: [String: Any] = ["appLanguage": "en",
                                       "reduceMotion": environment["FLOE_LAYOUT_REDUCE_MOTION"] == "1"]
        if environment["FLOE_LAYOUT_REAL_GLASS"] != "1" { defaults["FloeSnapshotDir"] = output.path }
        // FLOE_LAYOUT_SIZE=compact|standard|large picks the interface size (default: the app's).
        if let size = environment["FLOE_LAYOUT_SIZE"] { defaults["interfaceSize"] = size }
        UserDefaults.standard.setVolatileDomain(defaults, forName: UserDefaults.argumentDomain)

        let app = NSApplication.shared
        app.setActivationPolicy(.prohibited)

        let player = PlayerModel()
        let api = WebAPI(user: UserTokenProvider(), tokens: FixtureTokens(), http: FixtureProtocol.session)
        let library = LibraryModel(api: api)
        // YouTube Music signed out: its plate shows in the sidebar's switcher and nothing is asked of it.
        let accounts = MusicAccounts(spotify: library)
        let navigator = Navigator()
        let search = SearchModel()
        let appearance = CoverAppearance()
        let visuals = VisualSettings(defaults: TestDefaults.make())
        // FLOE_LAYOUT_COVER=card draws Now Playing's cover as the card (default: the disc).
        if let cover = environment["FLOE_LAYOUT_COVER"].flatMap(VisualSettings.Cover.init(rawValue:)) { visuals.cover = cover }
        let settings = AppSettings(defaults: TestDefaults.make())

        await library.refresh()
        let nowPlaying = TrackInfo(Track(id: "np", uri: "spotify:track:np", name: "New Person, Same Old Mistakes",
                                         durationMs: 363_000, explicit: false,
                                         artists: [ArtistRef(id: "tame-impala", uri: "spotify:artist:tame-impala", name: "Tame Impala")],
                                         album: library.savedAlbums.first, trackNumber: 13, discNumber: 1,
                                         isLocal: false, isPlayable: true))
        FloeCore.shared.deliver(.connected(username: Fixture.userID))
        FloeCore.shared.deliver(.track(nowPlaying))
        FloeCore.shared.deliver(.paused(positionMs: 64_000))
        await appearance.load(nowPlaying.coverURL, blur: visuals.backgroundBlur)

        let root = ZStack {
            Backdrop()
            MainView()
        }
        .preferredColorScheme(.dark)
        .environment(player)
        .environment(library)
        .environment(accounts)
        .environment(navigator)
        .environment(search)
        .environment(LyricsModel())
        .environment(appearance)
        .environment(VisualizationModel())
        .environment(visuals)
        .environment(settings)
        .environment(ConnectModel(api: api))
        .environment(\.interfaceScale, settings.interfaceSize.scale)
        .environment(\.coverPalette, CoverPalette.fixed(settings.fixedAccent))
        // The harness can't activate without taking focus from whatever's in front;
        // FLOE_LAYOUT_ACTIVE=1 measures as if it were the frontmost app.
        .environment(\.appActive, environment["FLOE_LAYOUT_ACTIVE"] == "1")

        let window = OffscreenWindow(contentRect: NSRect(origin: CGPoint(x: -30_000, y: -30_000), size: size),
                                     styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                                     backing: .buffered, defer: false)
        window.titleVisibility = .hidden
        window.titlebarAppearsTransparent = true
        window.toolbarStyle = .unified
        window.title = "Tint"
        window.isReleasedWhenClosed = false
        let host = CountingHostingView(rootView: root)
        host.sceneBridgingOptions = [.toolbars]
        window.contentView = host
        window.orderFrontRegardless()
        window.setFrameOrigin(CGPoint(x: -30_000, y: -30_000))

        await settle(window)
        if environment["FLOE_LAYOUT_DUMP_TOOLBAR"] == "1", let frame = window.contentView?.superview {
            func dump(_ view: NSView, _ depth: Int) {
                let rect = view.convert(view.bounds, to: nil)
                print(String(repeating: "  ", count: depth) + "\(type(of: view)) \(Int(rect.minX)),\(Int(rect.minY)) \(Int(rect.width))x\(Int(rect.height))")
                for child in view.subviews where !(child is NSHostingView<AnyView>) { dump(child, depth + 1) }
            }
            for child in frame.subviews where "\(type(of: child))".contains("Titlebar") { dump(child, 0) }
        }
        var failures = 0
        func check(_ condition: Bool, _ name: String) {
            print(condition ? "  ✓ \(name)" : "  ✗ \(name)")
            if !condition { failures += 1 }
        }
        check(!(window.firstResponder is NSText), "the search field doesn't take focus on its own")
        if environment["FLOE_LAYOUT_DUMP_SCROLL"] == "1" {
            print("first Home:")
            dumpScrollViews(window.contentView!)
        }
        navigator.surface = .nowPlaying
        await settle(window, steps: 10)
        if only?.contains("now-playing") ?? true { write(capture(window), to: output.appendingPathComponent("now-playing.png")) }
        func pressEscape() {
            if let escape = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0,
                                             windowNumber: window.windowNumber, context: nil, characters: "\u{1B}",
                                             charactersIgnoringModifiers: "\u{1B}", isARepeat: false, keyCode: 53) {
                _ = window.performKeyEquivalent(with: escape)
            }
        }
        // Escape is the way back from Now Playing, as its chevron is.
        pressEscape()
        await settle(window, steps: 10)
        check(navigator.surface == .library, "Escape leaves Now Playing")
        navigator.surface = .nowPlaying
        await settle(window, steps: 10)
        // The controls put away: no toolbar, and once the pointer has rested, no buttons at all.
        check(toolbarItems(in: window)?.isHidden == false, "the toolbar shows on Now Playing")
        navigator.controlsHidden = true
        await settle(window, steps: 10)
        check(toolbarItems(in: window)?.isHidden == true, "hiding the controls hides the toolbar")
        if only?.contains("now-playing") ?? true {
            write(capture(window), to: output.appendingPathComponent("now-playing-hidden-awake.png"))
        }
        await settle(window, steps: 25)
        check(window.standardWindowButton(.closeButton)?.alphaValue == 0, "the window's buttons go once the pointer rests")
        if only?.contains("now-playing") ?? true {
            write(capture(window), to: output.appendingPathComponent("now-playing-hidden.png"))
        }
        pressEscape()
        await settle(window, steps: 10)
        check(!navigator.controlsHidden && navigator.surface == .nowPlaying, "Escape brings the controls back, and stays on Now Playing")
        navigator.controlsHidden = true
        navigator.surface = .lyrics
        check(!navigator.controlsHidden, "leaving Now Playing brings the controls back")
        await settle(window, steps: 10)
        check(toolbarItems(in: window)?.isHidden == false && window.standardWindowButton(.closeButton)?.alphaValue == 1,
              "the toolbar and the window's buttons are back")
        if only?.contains("lyrics") ?? true { write(capture(window), to: output.appendingPathComponent("lyrics.png")) }
        // Lyrics has the same view: the toolbar and the bottom bar go.
        navigator.controlsHidden = true
        await settle(window, steps: 35)
        check(navigator.controlsHidden && toolbarItems(in: window)?.isHidden == true, "Lyrics hides its controls too")
        if only?.contains("lyrics") ?? true { write(capture(window), to: output.appendingPathComponent("lyrics-hidden.png")) }
        navigator.surface = .library
        check(!navigator.controlsHidden, "the Library always has its controls")
        navigator.controlsHidden = true
        check(!navigator.controlsHidden, "and can't put them away")
        navigator.surface = .lyrics
        await settle(window, steps: 10)
        navigator.surface = .library
        await settle(window, steps: 10)
        check(!(window.firstResponder is NSText), "returning to Library doesn't focus the field either")

        let playlist = Route.playlist(library.playlists[4].id)
        let scenarios: [(String, @MainActor () async -> Void)] = [
            ("home", { navigator.select(.home) }),
            ("search", {
                // Open a playlist, go to Now Playing, ⌘F and type: results open over the playlist.
                navigator.select(playlist)
                await settle(window)
                check(searchField(in: window) != nil, "the search field is in the toolbar")
                navigator.surface = .nowPlaying
                await settle(window, steps: 10)
                check(searchField(in: window) != nil, "the search field stays in the toolbar on Now Playing")
                navigator.select(.search)
                await settle(window, steps: 10)
                check(window.firstResponder is NSText && navigator.surface == .library,
                      "⌘F from Now Playing focuses the toolbar field and brings Library back")
                search.text = "tame impala"
                check(navigator.stack == [playlist, .search], "results open over the page you were on")
            }),
            ("search-artist", {
                // Opening a result lets go of the keyboard; ⌘F comes back with the query selected.
                navigator.push(.artist("tame-impala"))
                await settle(window, steps: 5)
                check(!(window.firstResponder is NSText), "opening a result hands the keyboard back")
                check(navigator.section == .search, "Search stays the section under a result")
                navigator.select(.search)
                await settle(window, steps: 5)
                let editor = window.firstResponder as? NSTextView
                check(editor?.selectedRange() == NSRange(location: 0, length: search.text.utf16.count),
                      "⌘F refocuses the field with the query selected")
                check(navigator.stack == [playlist, .search], "⌘F returns to the results instead of stacking them")
                navigator.push(.artist("tame-impala"))
            }),
            ("search-empty", {
                navigator.select(.search)
                await settle(window, steps: 5)
                // Escape clears the query and goes back; ⌘F then shows the empty state.
                window.firstResponder?.tryToPerform(#selector(NSResponder.cancelOperation(_:)), with: nil)
                await settle(window, steps: 5)
                check(search.text.isEmpty && navigator.stack == [playlist], "Escape clears and returns to the page")
                check(!(window.firstResponder is NSText), "Escape lets go of the keyboard")
                // Click into the field on Lyrics and type: Library comes back with the results.
                navigator.surface = .lyrics
                await settle(window, steps: 10)
                if let field = searchField(in: window) { window.makeFirstResponder(field) }
                await settle(window, steps: 5)
                search.text = "tame"
                await settle(window, steps: 5)
                check(navigator.surface == .library && navigator.current == .search, "typing on Lyrics shows the results")
                window.firstResponder?.tryToPerform(#selector(NSResponder.cancelOperation(_:)), with: nil)
                await settle(window, steps: 10)
                check(search.text.isEmpty && navigator.current != .search, "Escape returns from those results too")
                navigator.select(.search)
            }),
            ("playlist", {
                navigator.select(playlist)
                await settle(window, steps: 5)
                check(!(window.firstResponder is NSText), "leaving Search hands the keyboard back")
            }),
            ("playlist-notice", {
                // A drop's confirmation, at the foot of the sidebar; held long enough to capture.
                LibraryModel.noticeSeconds = 120
                library.showNotice(L10n.string("Added to \(library.playlists[1].name)"))
            }),
            ("artist", { navigator.select(.artist("tame-impala")) }),
            ("album", { navigator.select(.album("currents")) }),
            ("songs", { navigator.select(.songs) }),
            ("albums", { navigator.select(.albums) }),
            ("status-banner", {
                navigator.select(.home)
                FloeCore.shared.deliver(.unavailable(uri: nowPlaying.uri))
            }),
            ("home-default-size", {
                player.dismissError()
                // A fresh page: the banner's spring can leave the old one up to 2 pt off (see below).
                navigator.select(.songs)
                await settle(window, steps: 5)
                navigator.select(.home)
                window.setContentSize(CGSize(width: 1220, height: 800))
            }),
            // RootView's minimum, which grows with the interface size.
            ("home-minimum-size", {
                let scale = settings.interfaceSize.scale
                window.setContentSize(CGSize(width: scale(940), height: scale(600)))
            }),
        ]
        for (name, setUp) in scenarios where only?.contains(name) ?? true {
            await setUp()
            await settle(window)
            write(capture(window), to: output.appendingPathComponent("\(name).png"))
            if environment["FLOE_LAYOUT_DUMP_SCROLL"] == "1" { dumpScrollViews(window.contentView!) }
            // Known: a banner's room opens on a spring, and AppKit rounds the page's
            // scroll offset to pixels on each frame of it, so it can end 1–2 pt off.
            guard name != "status-banner" else { continue }
            check(scrollViewsAtRest(window.contentView!), "\(name): pages and shelves rest unscrolled, on the guides")
        }
        if only?.contains("save") ?? true {
            await renderSaveControls(library: library, settings: settings, output: output, check: check)
        }
        if only?.contains("accounts") ?? true {
            let card = YouTubeConnectView()
                .environment(accounts)
                .environment(navigator)
                .environment(\.coverPalette, CoverPalette.fixed(settings.fixedAccent))
                .preferredColorScheme(.dark)
                .padding(24)
                .background(Color(white: 0.1))
            await renderStandalone(card, to: output.appendingPathComponent("youtube-connect.png"))
            // Spotify's card, with the same header and the switch to YouTube Music.
            let spotify = OnboardingView(step: .playback)
                .environment(player)
                .environment(library)
                .environment(settings)
                .environment(accounts)
                .environment(navigator)
                .environment(\.coverPalette, CoverPalette.fixed(settings.fixedAccent))
                .preferredColorScheme(.dark)
                .padding(24)
                .background(Color(white: 0.1))
            await renderStandalone(spotify, to: output.appendingPathComponent("spotify-connect.png"))
            let web = accounts.youtube.makePage(store: .nonPersistent())
            web.loadHTMLString("<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'\"><title>Offline library</title>",
                               baseURL: YouTubePage.home)
            navigator.surface = .library
            navigator.select(.albums)
            navigator.show(.youtubeMusic)
            await settle(window)
            check(navigator.current == .home && !navigator.canGoBack, "another account starts on its own Home")
            write(capture(window), to: output.appendingPathComponent("youtube-panel.png"))
            check(web.window === window && web.bounds.width > 600 && web.bounds.height > 260,
                  "the web library fills the panel above Tint's bar while a Spotify song is the one shown")
            // With the site's own song, its bar is the only one: Tint's leaves and the page takes the room.
            let under = web.bounds.height
            FloeCore.shared.deliver(.track(TrackInfo(uri: "ytmusic:track:01234abc-_Z", name: "Site song", artists: [], album: nil,
                                                     durationMs: 200_000, explicit: false, coverURL: nil)))
            await settle(window)
            write(capture(window), to: output.appendingPathComponent("youtube-panel-own-bar.png"))
            let room = settings.interfaceSize.scale(MiniPlayerView.height)
            check(web.bounds.height >= under + room, "Tint's bar leaves the site's page to its own bar: \(under) -> \(web.bounds.height)")
            navigator.surface = .lyrics
            await settle(window)
            navigator.surface = .library
            await settle(window)
            check(web.bounds.height >= under + room, "and stays away after a visit to Lyrics")
            FloeCore.shared.deliver(.track(nowPlaying))
            await settle(window)
            check(abs(web.bounds.height - under) < 1, "a Spotify song brings Tint's bar back")
            navigator.surface = .nowPlaying
            await settle(window)
            check(web.window === window, "Now Playing keeps the web player mounted")
            navigator.surface = .library
            navigator.show(.spotify)
            await settle(window)
            check(navigator.current == .albums, "coming back to an account shows the page it was left on")
            navigator.show(.youtubeMusic)
            await settle(window)
            check(web.window === window && web.title == "Offline library", "switching back restores the same web page")
            navigator.show(.spotify)
        }
        if environment["FLOE_LAYOUT_PERF"] == "1" {
            await measure(window: window, host: host, player: player, navigator: navigator, playlist: playlist)
        }
        window.close()
        print(failures == 0 ? "PASS: layout renders written to \(output.path)" : "FAIL: \(failures) check(s)")
        if failures > 0 { exit(1) }
    }

    /// FLOE_LAYOUT_ONLY=save: the save button's three looks and the
    /// Add-to-playlist sheet, drawn on their own (a popover is a window of its
    /// own, which the window capture doesn't include).
    static func renderSaveControls(library: LibraryModel, settings: AppSettings, output: URL,
                                   check: (Bool, String) -> Void) async {
        let liked = (Fixture.playlistTracks[0]["item"] as! [String: Any])["uri"] as! String
        let inPlaylist = (Fixture.playlistTracks[1]["item"] as! [String: Any])["uri"] as! String
        library.markLiked([liked])
        await library.loadContents()
        func environment(_ view: some View) -> some View {
            view
                .environment(library)
                .environment(settings)
                .environment(\.interfaceScale, settings.interfaceSize.scale)
                .environment(\.coverPalette, CoverPalette.fixed(settings.fixedAccent))
                .preferredColorScheme(.dark)
        }
        let buttons = environment(
            HStack(spacing: 24) {
                LikeButton(uri: "spotify:track:fixture-unsaved", size: 18, side: 34)
                LikeButton(uri: liked, size: 18, side: 34)
                LikeButton(uri: inPlaylist, size: 18, side: 34)
            }
            .padding(16)
            .background(Color(white: 0.12))
        )
        await renderStandalone(buttons, to: output.appendingPathComponent("save-buttons.png"))
        let sheet = environment(
            AddToPlaylistSheet(uri: liked, songTitle: "Invented Song", saved: library.savedTargets(for: liked)) {}
                .background(Color(white: 0.16))
        )
        await renderStandalone(sheet, to: output.appendingPathComponent("save-sheet.png"))
        check(library.isSaved(liked) == true, "a liked song's button shows it saved")
        check(library.isSaved(inPlaylist) == true, "a song in a cached playlist shows saved")
        check(library.isSaved("spotify:track:fixture-unsaved") != true, "a song saved nowhere shows ⊕")
        check(library.loadingContents.isEmpty && !library.contents.entries.isEmpty, "the sheet read the editable playlists")
    }

    static func renderStandalone(_ view: some View, to url: URL) async {
        let host = NSHostingView(rootView: view)
        host.appearance = NSAppearance(named: .darkAqua)
        let size = host.fittingSize
        host.frame = CGRect(origin: .zero, size: size)
        let window = NSWindow(contentRect: CGRect(origin: CGPoint(x: -30_000, y: -30_000), size: size),
                              styleMask: [.borderless], backing: .buffered, defer: false)
        // ARC owns it; released on close as well, it was freed twice.
        window.isReleasedWhenClosed = false
        window.appearance = NSAppearance(named: .darkAqua)
        window.contentView = host
        window.orderFrontRegardless()
        // Covers and the sheet's contents arrive over the fixture.
        for _ in 0..<20 {
            try? await Task.sleep(for: .milliseconds(100))
            host.layoutSubtreeIfNeeded()
        }
        if let rep = host.bitmapImageRepForCachingDisplay(in: host.bounds) {
            host.cacheDisplay(in: host.bounds, to: rep)
            write(rep, to: url)
        }
        window.close()
    }

    /// FLOE_LAYOUT_PERF=1: CPU and SwiftUI window layouts per second on each
    /// surface, paused and then playing, with effects off. Continuous SwiftUI
    /// motion shows up as one layout per frame; the progress bars tick once a second.
    static func measure(window: NSWindow, host: CountingHostingView<some View>, player: PlayerModel,
                        navigator: Navigator, playlist: Route) async {
        func cpu() -> Double {
            var usage = rusage()
            getrusage(RUSAGE_SELF, &usage)
            return Double(usage.ru_utime.tv_sec + usage.ru_stime.tv_sec)
                + Double(usage.ru_utime.tv_usec + usage.ru_stime.tv_usec) / 1_000_000
        }
        window.setContentSize(size)
        let seconds = Double(ProcessInfo.processInfo.environment["FLOE_LAYOUT_PERF_SECONDS"] ?? "") ?? 4
        let surfaces: [(String, () -> Void)] = [
            ("home", { navigator.surface = .library; navigator.select(.home) }),
            ("playlist", { navigator.select(playlist) }),
            ("now playing", { navigator.surface = .nowPlaying }),
            ("lyrics", { navigator.surface = .lyrics }),
        ]
        for playing in [false, true] {
            FloeCore.shared.deliver(playing ? .playing(positionMs: 64_000) : .paused(positionMs: 64_000))
            for (name, show) in surfaces {
                show()
                await settle(window, steps: 15)
                let before = cpu(), layouts = host.layouts, started = Date()
                try? await Task.sleep(for: .seconds(seconds))
                let elapsed = Date().timeIntervalSince(started)
                print(String(format: "PERF %@, %@: %.2f%% CPU, %.1f window layouts/s", name,
                             player.isPlaying ? "playing" : "paused", (cpu() - before) / elapsed * 100,
                             Double(host.layouts - layouts) / elapsed))
                if !player.isPlaying, let root = window.contentView?.superview?.layer {
                    print("  " + LayerCensus(root).summary)
                }
            }
        }
        FloeCore.shared.deliver(.paused(positionMs: 64_000))
        navigator.surface = .library
    }

    /// The toolbar's search field (the system's, inside the titlebar).
    /// The view holding the toolbar's items, a sibling of the window's buttons.
    static func toolbarItems(in window: NSWindow) -> NSView? {
        window.standardWindowButton(.closeButton)?.superview?.subviews.first { "\(type(of: $0))".contains("ToolbarView") }
    }

    static func searchField(in window: NSWindow) -> NSSearchField? {
        func find(_ view: NSView) -> NSSearchField? {
            if let field = view as? NSSearchField { return field }
            for child in view.subviews { if let field = find(child) { return field } }
            return nil
        }
        return window.contentView?.superview.flatMap(find)
    }

    /// Nothing has been scrolled in the harness, so every scroll view should sit
    /// at its origin. Animating a scroll view's frame used to leave it a few
    /// points off (pages under the toolbar, shelves sideways). Allow a pixel.
    static func scrollViewsAtRest(_ view: NSView) -> Bool {
        if let scroll = view as? NSScrollView {
            let origin = scroll.documentVisibleRect.origin
            if abs(origin.x + scroll.contentInsets.left) > 0.5 || abs(origin.y + scroll.contentInsets.top) > 0.5 {
                print("    \(scroll.convert(scroll.bounds, to: nil)) rests at \(origin)")
                return false
            }
        }
        return view.subviews.allSatisfy(scrollViewsAtRest)
    }

    /// Where each scroll view sits and how far it's scrolled, for chasing offsets.
    static func dumpScrollViews(_ view: NSView) {
        if let scroll = view as? NSScrollView {
            let frame = scroll.convert(scroll.bounds, to: nil)
            print("  scroll \(frame) visible \(scroll.documentVisibleRect) insets \(scroll.contentInsets)")
        }
        view.subviews.forEach(dumpScrollViews)
    }

    static func settle(_ window: NSWindow, steps: Int = 20) async {
        for _ in 0..<steps {
            window.contentView?.layoutSubtreeIfNeeded()
            try? await Task.sleep(for: .milliseconds(100))
        }
    }

    /// The content at 2x with the toolbar drawn on top (it lives in the
    /// titlebar, outside the content view), as `Snapshot.capture` does.
    static func capture(_ window: NSWindow) -> NSBitmapImageRep {
        let content = window.contentView!
        let rep = bitmap(for: content)
        content.cacheDisplay(in: content.bounds, to: rep)
        if let titlebar = content.superview?.subviews.first(where: { "\(type(of: $0))".contains("Titlebar") }) {
            let bar = bitmap(for: titlebar)
            titlebar.cacheDisplay(in: titlebar.bounds, to: bar)
            let origin = content.convert(content.bounds, to: nil).origin
            let frame = titlebar.convert(titlebar.bounds, to: nil).offsetBy(dx: -origin.x, dy: -origin.y)
            NSGraphicsContext.saveGraphicsState()
            NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
            bar.draw(in: frame)
            NSGraphicsContext.restoreGraphicsState()
        }
        return rep
    }

    static func bitmap(for view: NSView) -> NSBitmapImageRep {
        let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(view.bounds.width * 2),
                                   pixelsHigh: Int(view.bounds.height * 2), bitsPerSample: 8, samplesPerPixel: 4,
                                   hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0,
                                   bitsPerPixel: 0)!
        rep.size = view.bounds.size
        return rep
    }

    /// The area under the toolbar comes out transparent; lay it on the window's base colour.
    static func write(_ rep: NSBitmapImageRep, to url: URL) {
        let opaque = bitmap(for: NSView(frame: NSRect(origin: .zero, size: rep.size)))
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: opaque)
        NSColor(red: 0.045, green: 0.05, blue: 0.06, alpha: 1).setFill()
        NSRect(origin: .zero, size: rep.size).fill()
        rep.draw(in: NSRect(origin: .zero, size: rep.size), from: .zero, operation: .sourceOver, fraction: 1,
                 respectFlipped: false, hints: nil)
        NSGraphicsContext.restoreGraphicsState()
        try? opaque.representation(using: .png, properties: [:])?.write(to: url)
        print("[layout] \(url.path)")
    }
}

/// What the window's layers hold: how many, how much backing store their
/// contents take (estimated at their scale), and how many need an offscreen
/// pass (shadows without a path, masks, filters, group opacity).
struct LayerCensus {
    var layers = 0, withContents = 0, offscreen = 0
    /// Offscreen passes by cause: shadow, mask, filter, group opacity.
    var causes: [String: Int] = [:]
    var bytes = 0.0
    var largest: [(String, Double)] = []

    init(_ root: CALayer) {
        visit(root)
        largest = Array(largest.sorted { $0.1 > $1.1 }.prefix(5))
    }

    private mutating func visit(_ layer: CALayer) {
        layers += 1
        if layer.contents != nil {
            withContents += 1
            let size = layer.bounds.size, scale = layer.contentsScale
            // An image costs its own pixels however large it's drawn; drawn contents cost the layer's.
            let image = CFGetTypeID(layer.contents as CFTypeRef) == CGImage.typeID ? (layer.contents as! CGImage) : nil
            // SwiftUI's proxy images hide their pixels; they're images too, so don't guess from the layer.
            let proxy = "\(type(of: layer.contents as AnyObject))".contains("ProxyImage")
            let layerBytes = image.map { Double($0.width * $0.height * 4) }
                ?? (proxy ? 0 : Double(size.width * scale * size.height * scale * 4))
            bytes += layerBytes
            let owner = layer.delegate.map { " of \(type(of: $0))" } ?? ""
            largest.append(("\(type(of: layer))\(owner) \(Int(size.width))x\(Int(size.height))@\(Int(scale))x"
                            + (image.map { " image \($0.width)x\($0.height)" }
                               ?? " \(contentsKind(layer.contents!))"), layerBytes))
        }
        let cause = if layer.shadowOpacity > 0 && layer.shadowPath == nil {
                (layer.shadowColor?.alpha ?? 0) == 0 ? "invisible shadow" : "shadow"
            }
            else if layer.mask != nil { "mask" }
            else if !(layer.filters ?? []).isEmpty { layer.opacity == 0 ? "hidden filter" : "filter" }
            else if layer.allowsGroupOpacity && layer.opacity < 1 && !(layer.sublayers ?? []).isEmpty { "group opacity" }
            else { String?.none }
        if let cause {
            offscreen += 1
            causes[cause, default: 0] += 1
        }
        layer.sublayers?.forEach { visit($0) }
    }

    /// The contents' class, and an IOSurface's real size.
    private func contentsKind(_ contents: Any) -> String {
        if let surface = contents as? IOSurface { return "IOSurface \(surface.width)x\(surface.height)" }
        return String(describing: type(of: contents as AnyObject))
    }

    var summary: String {
        String(format: "layers %d, with contents %d (~%.1f MB), offscreen passes %d (%@); largest: %@", layers,
               withContents, bytes / 1_048_576, offscreen,
               causes.sorted { $0.key < $1.key }.map { "\($0.value) \($0.key)" }.joined(separator: ", "),
               largest.map { String(format: "%@ %.1f MB", $0.0, $0.1 / 1_048_576) }.joined(separator: ", "))
    }
}

/// Counts SwiftUI's passes over the window.
final class CountingHostingView<Content: View>: NSHostingView<Content> {
    private(set) var layouts = 0

    override func layout() {
        layouts += 1
        super.layout()
    }
}

/// Keeps its offscreen origin instead of being pulled back onto a display.
final class OffscreenWindow: NSWindow {
    override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect { frameRect }
}
