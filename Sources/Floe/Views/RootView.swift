import AppKit
import SwiftUI

/// Onboarding until both logins exist, then the main window. YouTube Music's
/// library needs neither: only its own sign-in.
struct RootView: View {
    @Environment(Navigator.self) private var navigator
    @Environment(MusicAccounts.self) private var accounts: MusicAccounts?
    @Environment(PlayerModel.self) private var player
    @Environment(LibraryModel.self) private var library
    @Environment(\.interfaceScale) private var scale
    @ReducedMotion private var still
    /// Set once the sign-in card has shown: from then on it stays up, looking
    /// busy, instead of giving way to a spinner between its two steps.
    @ViewState private var signingIn = false

    private enum Phase: Equatable { case blank, waiting, onboarding, youtube, main }

    private var phase: Phase {
        if navigator.service == .youtubeMusic, let accounts {
            return accounts.youtube.opened ? .main : .youtube
        }
        if !player.hasConnected {
            if signingIn { return .onboarding }
            if player.session == .connecting { return .waiting }
            // Until the saved login has been read nobody knows whether this is a first run.
            return player.hasCheckedStoredSession ? .onboarding : .blank
        }
        if library.connection != .connected {
            if signingIn { return .onboarding }
            return library.connection == .checking ? .waiting : .onboarding
        }
        return .main
    }

    var body: some View {
        ZStack {
            Backdrop()
            switch phase {
            case .blank:
                EmptyView()
            case .waiting:
                ProgressView("Connecting to Spotify…").controlSize(.small)
                    .transition(.opacity)
            case .youtube:
                YouTubeConnectView()
                    .transition(still ? .opacity : .opacity.combined(with: .scale(scale: 0.97)))
            case .onboarding:
                // One view for both steps, so step 1's tick and step 2's button can animate.
                OnboardingView(step: player.hasConnected ? .library : .playback)
                    .onAppear { signingIn = true }
                    .transition(still ? .opacity : .opacity.combined(with: .scale(scale: 0.97)))
            case .main:
                // Only a fade: the pages make their own entrance.
                MainView()
                    .transition(.opacity)
            }
        }
        // The app arriving, on the spring the surfaces move on.
        .animation(still ? FloeMotion.fade : FloeMotion.surface, value: phase)
        .preferredColorScheme(.dark)
        .frame(minWidth: scale(940), minHeight: scale(600))
    }
}

struct MainView: View {
    @Environment(Navigator.self) private var navigator
    @Environment(PlayerModel.self) private var player
    /// Optional: the offscreen harnesses draw the window with one library.
    @Environment(MusicAccounts.self) private var accounts: MusicAccounts?

    @Namespace private var hero
    @ViewState private var showingConnect: ConnectSection?
    @ViewState private var showingVisuals = false
    @AppStorage("accentFromCover") private var accentFromCover = false
    @AppStorage("reduceMotion") private var reduceMotion = false
    @ReducedMotion private var still
    @Environment(\.interfaceScale) private var scale
    @Environment(\.windowVisible) private var windowVisible

    var body: some View {
        VStack(spacing: scale.margin) {
            if navigator.service == .spotify { PlaybackStatusView() }
            ZStack {
                // Library and Lyrics share the bottom MiniPlayer inside a fixed layout;
                // Now Playing rises over both at full height so neither Library nor
                // Now Playing resizes during the transition.
                VStack(spacing: scale.margin) {
                    ZStack {
                        // Library stays mounted under Now Playing and Lyrics, so raising one never
                        // rebuilds it, and coming back is instant and keeps its scroll position.
                        libraryPanel
                            .opacity(navigator.surface == .library ? 1 : 0)
                            .allowsHitTesting(navigator.surface == .library)
                            .accessibilityHidden(navigator.surface != .library)
                            .environment(\.isOnstage, navigator.surface == .library && windowVisible)
                        if navigator.surface == .lyrics {
                            LyricsView(controlsHidden: navigator.controlsHidden)
                                .frame(maxWidth: scale(780)).frame(maxWidth: .infinity)
                                .glassPanel(clear: navigator.controlsHidden)
                                .overlay(alignment: .topTrailing) {
                                    // Stays mounted while the controls are away, so ⇧⌘H brings them back.
                                    ControlsToggle(hidden: false, shortcut: ControlsToggle.shortcut) {
                                        navigator.controlsHidden.toggle()
                                    }
                                    .padding(2 * scale.margin)
                                    .opacity(navigator.controlsHidden ? 0 : 1)
                                    .allowsHitTesting(!navigator.controlsHidden)
                                    .accessibilityHidden(navigator.controlsHidden)
                                }
                                .environment(\.isOnstage, windowVisible)
                                .transition(SurfaceTransition(still: still))
                        }
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    // Away under Now Playing, and with the controls on Lyrics. It keeps
                    // its room there, so the lyric list isn't resized under a line's glide.
                    let barAway = navigator.surface == .nowPlaying || navigator.controlsHidden
                    // YouTube Music's page has a bar of its own, with more on it
                    // than this one, and two bars stacked read as a mistake. This
                    // one stays under that page only for a Spotify song, which the
                    // site's bar can't control.
                    let siteBar = navigator.webLibrary && player.displayTrack.map { MusicService(uri: $0.uri) != .spotify } ?? true
                    if !siteBar {
                        MiniPlayerView().frame(height: scale(MiniPlayerView.height)).glassPanel()
                            .opacity(barAway ? 0 : 1)
                            .offset(y: barAway && !still ? scale(MiniPlayerView.height) : 0)
                            .allowsHitTesting(!barAway)
                            .accessibilityHidden(barAway)
                            .environment(\.isOnstage, !barAway && windowVisible)
                    }
                }
                if navigator.surface == .nowPlaying {
                    NowPlayingView().glassPanel(clear: navigator.controlsHidden)
                        .environment(\.isOnstage, windowVisible)
                        .transition(.asymmetric(
                            insertion: AnyTransition(SurfaceTransition(still: still)),
                            removal: AnyTransition(SurfaceTransition(still: still))
                                .animation(still ? FloeMotion.fade : FloeMotion.exit)
                        ))
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .padding([.horizontal, .bottom], scale.margin)
        .environment(\.heroNamespace, hero)
        .animation(still ? FloeMotion.fade : FloeMotion.surface, value: navigator.surface)
        .animation(still ? FloeMotion.fade : FloeMotion.enter, value: navigator.controlsHidden)
        // A status banner's room opens on the same spring it drops in on.
        .animation(still ? nil : FloeMotion.enter, value: PlaybackStatusView.key(player))
        .toolbar { toolbarContent }
        // The one search field: the toolbar's own, trailing, so it's there on every surface.
        .modifier(ToolbarSearch())
        .toolbarBackgroundVisibility(.hidden, for: .windowToolbar)
        .modifier(HiddenControlsChrome())
    }

    @ViewBuilder private var libraryPanel: some View {
        if navigator.service == .youtubeMusic, let accounts {
            YouTubeLibrary(player: accounts.youtube)
        } else {
            spotifyPanel
        }
    }

    private var spotifyPanel: some View {
        HStack(spacing: scale.margin) {
            SidebarView().frame(width: scale(240)).glassPanel()
            ZStack {
                // Every page starts on the same guides: content on the
                // gutter, plates and full-bleed shelves reaching past it.
                ScrollView {
                    page.padding(.horizontal, scale.gutter).padding(.top, scale.gutter - 1).padding(.bottom, scale(32))
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .environment(\.revealsAtOnce, navigator.arrival == .instant)
                }
                // A scroll view touching the toolbar's edge reaches up under
                // it and insets its content to match. When a banner or a
                // transition moved the panel, that inset changed mid-flight
                // and left the page resting a few points scrolled. One point
                // of room (taken back from the top padding) keeps it out.
                .padding(.top, 1)
                // Each account's Home (or Songs, or Albums) is a page of its own.
                .id(PageKey(service: navigator.service, route: navigator.current))
                // A fade only: the page's sections rise in on their own
                // (`reveal`), and moving the scroll view itself left it
                // resting a few points scrolled, off the page's guides.
                .transition(.opacity)
            }
            // Shelves scroll to the panel's edge; keep them inside its corners.
            .clipShape(RoundedRectangle(cornerRadius: scale.corner, style: .continuous))
            .glassPanel()
            // A page returned to (Back, ⌘[) or reached from the keyboard is simply
            // there: no crossfade, and its sections don't make their entrance again.
            .animation(navigator.arrival == .instant ? nil : (still ? FloeMotion.fade : .spring(duration: 0.24, bounce: 0)),
                       value: navigator.current)
        }
    }

    /// A standard unified toolbar: macOS supplies the glass grouping, overflow
    /// menu and alignment with the window controls.
    @ToolbarContentBuilder private var toolbarContent: some ToolbarContent {
        @Bindable var navigator = navigator
        ToolbarItem(placement: .navigation) {
            Button {
                if navigator.webLibrary { accounts?.youtube.back() } else { navigator.back() }
            } label: { Label("Back", systemImage: "chevron.left") }
                .disabled(navigator.webLibrary ? accounts?.youtube.canGoBack != true : !navigator.canGoBack)
                .help("Back")
        }
        ToolbarItem(placement: .principal) {
            SurfaceSwitcher(selection: $navigator.surface)
        }
        ToolbarItemGroup(placement: .primaryAction) {
            Button { showingVisuals.toggle() } label: {
                Label { Text("Live background") } icon: { ToolbarSymbol(systemImage: "water.waves", open: showingVisuals) }
            }
            .help("Live background")
            .popover(isPresented: $showingVisuals) { BackgroundControls() }
            if !player.showingYouTube && navigator.service == .spotify {
                ForEach(ConnectSection.allCases) { section in
                    connectButton(section)
                }
            }
            Menu {
                Toggle("Accent from cover", isOn: $accentFromCover)
                Toggle("Reduce motion", isOn: $reduceMotion)
            } label: { Label("Appearance", systemImage: "paintpalette") }
            .menuIndicator(.hidden)
            .help("Appearance")
            SettingsLink { Label("Settings", systemImage: "gearshape") }
                .help("Settings")
        }
    }

    private func connectButton(_ section: ConnectSection) -> some View {
        Button { showingConnect = section } label: {
            Label { Text(LocalizedStringKey(section.title)) } icon: {
                ToolbarSymbol(systemImage: section.symbol, open: showingConnect == section)
            }
        }
        .help(LocalizedStringKey(section.title))
        .popover(isPresented: Binding(
            get: { showingConnect == section },
            set: { if !$0, showingConnect == section { showingConnect = nil } }
        )) { ConnectPanel(section: section) }
    }

    @ViewBuilder
    private var page: some View {
        switch navigator.current {
        case .home: HomeView()
        case .search: SearchView()
        case .songs: SongsView()
        case .albums: AlbumsView()
        case .mix: MixView()
        case .stats: StatsView()
        case let .playlist(id): PlaylistView(id: id)
        case let .album(id): AlbumView(id: id)
        case let .artist(id): ArtistView(id: id)
        }
    }
}

/// A page's identity: the same route in another account is another page.
private struct PageKey: Hashable {
    let service: MusicService
    let route: Route
}

/// What the window shows while Now Playing's or Lyrics' controls are away:
/// nothing, until the pointer moves. Then the button that brings them back and
/// the window's own buttons show, and go again once the pointer has rested,
/// with the pointer itself. Escape (or Down, `DownToLeave`) brings the controls
/// back at any time, and so does moving the pointer into the bottom quarter of
/// the window, where the transport controls are (`TVMode.BottomZone`). The
/// window goes full screen for as long as they're away (`TVMode.FullScreen`).
private struct HiddenControlsChrome: ViewModifier {
    @Environment(Navigator.self) private var navigator
    @Environment(\.interfaceScale) private var scale
    @ViewState private var awake = false
    @ViewState private var rest = PointerRest()

    /// How long the pointer rests before the buttons go.
    private static let patience: Duration = .seconds(2.5)

    func body(content: Content) -> some View {
        let hidden = navigator.controlsHidden
        content
            .overlay(alignment: .topTrailing) {
                if hidden {
                    ControlsToggle(hidden: true, shortcut: .cancelAction) { navigator.controlsHidden = false }
                        .padding(3 * scale.margin)
                        .opacity(awake ? 1 : 0)
                        .allowsHitTesting(awake)
                        .transition(.opacity)
                }
            }
            .background(WindowChrome(toolbarHidden: hidden, buttonsHidden: hidden && !awake, tvMode: hidden))
            // Read only by the hover below, so it's kept where a resize redraws nothing.
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { height in
                rest.height = height
                rest.zone.resized()
            }
            .onContinuousHover { phase in
                guard navigator.controlsHidden else { return }
                switch phase {
                case let .active(location):
                    rest.inside = true
                    if rest.zone.moved(toY: location.y, height: rest.height) {
                        navigator.controlsHidden = false
                        return
                    }
                    wake()
                case .ended:
                    rest.inside = false
                    rest.zone.left()
                }
            }
            .onChange(of: hidden) {
                if hidden {
                    // The pointer is on the button that was just pressed, or,
                    // after ⇧⌘H, wherever it was; the bottom only counts once entered.
                    rest.inside = true
                    rest.zone.begin()
                    wake()
                } else {
                    rest.wait?.cancel()
                    rest.wait = nil
                    awake = false
                }
            }
            .animation(FloeMotion.fade, value: awake)
    }

    /// One task waits out the rest; each move only pushes its deadline on.
    private func wake() {
        rest.deadline = .now + Self.patience
        if !awake { awake = true }
        guard rest.wait == nil else { return }
        rest.wait = Task {
            while !Task.isCancelled, ContinuousClock.now < rest.deadline {
                try? await Task.sleep(until: rest.deadline)
            }
            guard !Task.isCancelled else { return }
            rest.wait = nil
            awake = false
            if rest.inside && NSApp.isActive { NSCursor.setHiddenUntilMouseMoves(true) }
        }
    }
}

/// When the pointer last moved and the task waiting for it to rest, and
/// whether it has earned the bottom of the window. A plain class: moving the
/// pointer redraws nothing.
@MainActor
private final class PointerRest {
    var deadline = ContinuousClock.now
    var inside = false
    var wait: Task<Void, Never>?
    var height: CGFloat = 0
    var zone = TVMode.BottomZone()
}

/// Hides the toolbar's items and fades the window's close, minimise and zoom
/// buttons. It stays mounted with the main view, so they always come back.
///
/// The toolbar itself stays (`NSToolbar.isVisible`, or SwiftUI's
/// `toolbarVisibility`, would take its room away too): when it returned, Back
/// was laid out on top of the window's buttons (seen in the layout renders).
/// Hiding the view that holds its items changes no layout at all, so nothing
/// moves when the controls go, and the buttons keep their place.
///
/// In full screen the titlebar moves to a window of its own, and there the
/// system gives it an opaque grey background, although the window's titlebar
/// is transparent: a strip across the top of the screen with the toolbar on
/// it, and the backdrop cut off beneath. That background is hidden for as
/// long as full screen lasts, so the toolbar floats on the backdrop as it
/// does in a window; while the controls are away the whole titlebar window
/// is invisible.
///
/// TV mode (`tvMode`) also takes the window to full screen, and back out if it
/// was what took it there (`TVMode.FullScreen` keeps that account): in a
/// window the menu bar and the Dock stayed in view around the cover.
private struct WindowChrome: NSViewRepresentable {
    let toolbarHidden: Bool
    let buttonsHidden: Bool
    let tvMode: Bool

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeNSView(context: Context) -> NSView {
        let view = NSView()
        context.coordinator.view = view
        context.coordinator.watchFullScreen()
        return view
    }

    func updateNSView(_ view: NSView, context: Context) {
        context.coordinator.toolbarHidden = toolbarHidden
        context.coordinator.buttonsHidden = buttonsHidden
        // The first update comes before the view has joined its window.
        DispatchQueue.main.async { [coordinator = context.coordinator, tvMode] in
            coordinator.setTVMode(tvMode)
            coordinator.apply()
        }
    }

    @MainActor
    final class Coordinator {
        weak var view: NSView?
        var toolbarHidden = false
        var buttonsHidden = false
        /// From the moment full screen is asked for until it's reached.
        private var entering = false
        /// The full-screen titlebar window made invisible here, to put back.
        private weak var hiddenStrip: NSWindow?
        private weak var hiddenTitlebar: NSView?
        private weak var hiddenBackground: NSView?
        private var watchers: [Task<Void, Never>] = []
        /// Whose full screen this window is in, TV mode's or the person's.
        private var fullScreen = TVMode.FullScreen()

        /// Entering full screen makes the titlebar's window anew, and leaving
        /// it brings the titlebar home, so both set things up again. The
        /// account of whose full screen it is follows this window only.
        func watchFullScreen() {
            let events: [(Notification.Name, @MainActor (Coordinator, Bool) -> Void)] = [
                (NSWindow.willEnterFullScreenNotification, { coordinator, ours in
                    coordinator.handBackButtons()
                    if ours { coordinator.fullScreen.willEnter() }
                }),
                (NSWindow.didEnterFullScreenNotification, { coordinator, ours in
                    coordinator.entering = false
                    if ours, coordinator.fullScreen.didEnter() { coordinator.toggleFullScreen() }
                    coordinator.apply()
                }),
                (NSWindow.willExitFullScreenNotification, { coordinator, ours in
                    if ours { coordinator.fullScreen.willExit() }
                }),
                (NSWindow.didExitFullScreenNotification, { coordinator, ours in
                    coordinator.entering = false
                    if ours, coordinator.fullScreen.didExit() { coordinator.toggleFullScreen() }
                    coordinator.apply()
                }),
            ]
            watchers = events.map { name, react in
                Task { [weak self] in
                    let windows = NotificationCenter.default.notifications(named: name)
                        .map { $0.object.map { ObjectIdentifier($0 as AnyObject) } }
                    for await window in windows {
                        guard let self else { return }
                        react(self, window != nil && window == self.view?.window.map(ObjectIdentifier.init))
                    }
                }
            }
        }

        /// TV mode began or ended (asked on every update; only a change does anything).
        func setTVMode(_ on: Bool) {
            // Only a window someone can see: the layout renders put an
            // offscreen window into TV mode, and it mustn't fill the screen.
            guard let window = view?.window, window.screen != nil,
                  NSScreen.screens.contains(where: { $0.frame.intersects(window.frame) })
            else { return }
            fullScreen.sync(fullScreen: window.styleMask.contains(.fullScreen))
            if fullScreen.setTVMode(on) { toggleFullScreen() }
        }

        private func toggleFullScreen() {
            view?.window?.toggleFullScreen(nil)
        }

        deinit { for watcher in watchers { watcher.cancel() } }

        private var buttons: [NSButton] {
            [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton]
                .compactMap { view?.window?.standardWindowButton($0) }
        }

        /// Full screen fades the window's buttons itself: out, so the
        /// toolbar's first item (Back) takes their place, and in with the
        /// menu bar. They go into it as the system expects them, opaque.
        private func handBackButtons() {
            entering = true
            for button in buttons { button.alphaValue = 1 }
        }

        func apply() {
            guard let window = view?.window else { return }
            let buttons = buttons
            // Found from a button, not from the window: in full screen the
            // titlebar isn't in this window.
            guard let titlebar = buttons.first?.superview else { return }
            let items = titlebar.subviews.first { "\(type(of: $0))".contains("ToolbarView") }
            if let items, items.isHidden != toolbarHidden { items.isHidden = toolbarHidden }
            let detached = titlebar.window.flatMap { $0 === window ? nil : $0 }
            let fullScreen = detached != nil || entering || window.styleMask.contains(.fullScreen)
            // Faded, not hidden, so the titlebar lays nothing out again. Only
            // in a window: in full screen their opacity is the system's, and
            // making them opaque there put the Close button over Back.
            if !fullScreen {
                for button in buttons { button.animator().alphaValue = buttonsHidden ? 0 : 1 }
            }
            // Full screen's grey strip: the titlebar's background view, and
            // the colour of the window that holds it.
            if let detached {
                let background = titlebar.superview?.subviews.first { "\(type(of: $0))".contains("TitlebarBackground") }
                if let background, !background.isHidden || background.alphaValue != 0 {
                    background.isHidden = true
                    background.alphaValue = 0
                    hiddenBackground = background
                }
                if detached.isOpaque { detached.isOpaque = false }
                if detached.backgroundColor != .clear { detached.backgroundColor = .clear }
            } else if let background = hiddenBackground {
                hiddenBackground = nil
                background.alphaValue = 1
                background.isHidden = false
            }
            // Full screen's titlebar window, toolbar and all. Never this window,
            // and nothing is put back that wasn't hidden here.
            if toolbarHidden, let detached {
                titlebar.superview?.isHidden = true
                detached.alphaValue = 0
                detached.ignoresMouseEvents = true
                (hiddenStrip, hiddenTitlebar) = (detached, titlebar.superview)
            } else {
                hiddenStrip?.alphaValue = 1
                hiddenStrip?.ignoresMouseEvents = false
                hiddenTitlebar?.isHidden = false
                (hiddenStrip, hiddenTitlebar) = (nil, nil)
            }
        }
    }
}

/// Library, Now Playing and Lyrics as one control: a pill glides to the chosen
/// view and the others brighten under the pointer. VoiceOver gets the
/// segmented picker it replaces.
///
/// The toolbar's glass capsule hugs an item exactly as tall as the platter
/// (36 pt) but centres a shorter one, which left the pill 3 pt from the sides
/// and 5 pt from the top and bottom. Filling the platter makes the inset the
/// same all round, and the pill, a capsule too, concentric with it. (Hiding
/// the shared glass to draw our own capsule was tried: SwiftUI glass and
/// translucent fills draw flat inside a bare toolbar item.)
private struct SurfaceSwitcher: View {
    @Binding var selection: Navigator.Surface
    @Namespace private var pill
    @ReducedMotion private var still

    /// Between the pill and the glass's edge, all round.
    static let inset: CGFloat = 4
    /// The toolbar's platter height, which the switcher fills.
    static let height: CGFloat = 36

    var body: some View {
        HStack(spacing: 0) {
            ForEach(Navigator.Surface.allCases, id: \.self) { surface in
                // With Reduce Motion each pill is its own, so they crossfade instead.
                SurfaceSegment(title: surface.title, selected: selection == surface, pill: pill,
                               pillID: still ? surface.rawValue : "pill") {
                    selection = surface
                }
            }
        }
        .padding(Self.inset)
        .animation(still ? FloeMotion.fade : FloeMotion.surface, value: selection)
        .accessibilityRepresentation {
            Picker("View", selection: $selection) {
                ForEach(Navigator.Surface.allCases, id: \.self) { surface in
                    Text(surface.title).tag(surface)
                }
            }
            .pickerStyle(.segmented)
        }
    }
}

private struct SurfaceSegment: View {
    let title: LocalizedStringKey
    let selected: Bool
    let pill: Namespace.ID
    let pillID: String
    let action: () -> Void
    @Environment(\.interfaceScale) private var scale
    @ViewState private var hovering = false

    var body: some View {
        Button(action: action) {
            // The toolbar flattens translucent text colours, so dim with opacity.
            // The platter keeps the system's height at every interface size, so
            // the text grows only a little, staying well inside the pill.
            Text(title)
                .font(.system(size: min(scale.text(12.5), 13.5), weight: .medium))
                .foregroundStyle(.white)
                .opacity(selected ? 1 : (hovering ? 0.88 : 0.6))
                .padding(.horizontal, 16)
                .frame(height: SurfaceSwitcher.height - 2 * SurfaceSwitcher.inset)
                .background {
                    if selected {
                        Capsule().fill(.white.opacity(0.15))
                            .overlay(HairlineCapsule().fill(.white.opacity(0.1), style: FillStyle(eoFill: true)))
                            .shadow(color: .black.opacity(0.18), radius: 3, y: 1)
                            .matchedGeometryEffect(id: pillID, in: pill)
                    } else {
                        Capsule().fill(Theme.hover).opacity(hovering ? 1 : 0)
                    }
                }
                .contentShape(Capsule())
        }
        .buttonStyle(TactileButtonStyle(pressedScale: 0.97))
        .onHover { hovering = $0 }
        .floeHover(hovering)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

/// The pill's 1 pt edge as a filled ring. A stroked capsule drew a sliver
/// beside each end of the pill in the toolbar.
private struct HairlineCapsule: Shape {
    func path(in rect: CGRect) -> Path {
        var path = Capsule().path(in: rect)
        path.addPath(Capsule().path(in: rect.insetBy(dx: 1, dy: 1)))
        return path
    }
}

private extension Navigator.Surface {
    var title: LocalizedStringKey {
        switch self {
        case .library: "Library"
        case .nowPlaying: "Now Playing"
        case .lyrics: "Lyrics"
        }
    }
}

/// A toolbar icon that answers its panel: it bounces as the panel opens and
/// takes the accent while it's up. The toolbar draws the hover highlight.
private struct ToolbarSymbol: View {
    let systemImage: String
    let open: Bool
    @Environment(\.coverPalette) private var palette
    @ReducedMotion private var still
    @ViewState private var opens = 0

    var body: some View {
        Image(systemName: systemImage)
            .symbolEffect(.bounce, options: .speed(1.3), value: opens)
            .foregroundStyle(open ? AnyShapeStyle(palette.highlight) : AnyShapeStyle(.primary))
            .onChange(of: open) { if open && !still { opens += 1 } }
            .animation(FloeMotion.fade, value: open)
    }
}
