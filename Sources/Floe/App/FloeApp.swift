import AppKit
import os
import SwiftUI

@main
struct FloeApp: App {
    @ViewState private var player = PlayerModel()
    /// Spotify's and YouTube Music's libraries; the window shows `library`.
    @ViewState private var accounts: MusicAccounts
    @ViewState private var connect: ConnectModel
    @ViewState private var settings = AppSettings()
    @ViewState private var navigator = Navigator(
        service: UserDefaults.standard.string(forKey: FloeApp.serviceKey).flatMap(MusicService.init(rawValue:)) ?? .spotify)
    @ViewState private var lyrics = LyricsModel()
    @ViewState private var visualization: VisualizationModel
    @ViewState private var visuals: VisualSettings
    @ViewState private var autoPreset: AutoPresetController
    @ViewState private var presence = WindowPresence()
    @ViewState private var listening = ListeningRecorder()
    @ViewState private var mix: MixModel
    @ViewState private var stats: StatsModel
    @ViewState private var updates = UpdateModel()
    @Environment(\.accessibilityReduceMotion) private var systemReduceMotion
    @AppStorage("reduceMotion") private var reduceMotion = false
    @ViewState private var appearance = CoverAppearance()
    @AppStorage("accentFromCover") private var accentFromCover = false

    /// The account showing when Tint was last open.
    private static let serviceKey = "activeService"

    /// The library the pages show, and its search.
    private var library: LibraryModel { accounts.library(navigator.service) }
    private var search: SearchModel { accounts.search(navigator.service) }

    init() {
        let api = WebAPI(user: UserTokenProvider())
        let stats = StatsModel()
        _stats = ViewState(wrappedValue: stats)
        // YouTube Music: nothing of it runs (no helper process, no audio) until
        // its library is opened or one of its songs is played.
        let setup = YouTubeSetup()
        let youtube = YouTubeCatalog(transport: YouTubeHelper(), signIn: { try await setup.signIn() })
        setup.catalog = youtube
        FloeCore.shared.youtube = YouTubePlayback(catalog: youtube)
        _accounts = ViewState(wrappedValue: MusicAccounts(
            spotify: LibraryModel(api: api, onAccountReset: stats.clearRankings), youtubeCatalog: youtube, setup: setup))
        _mix = ViewState(wrappedValue: MixModel(catalog: ReccoBeats(), library: MixSpotifyLibrary(api: api, history: .shared)))
        let connect = ConnectModel(api: api)
        connect.localQueue = {
            guard FloeCore.shared.source == .youtubeMusic, let player = FloeCore.shared.youtube else { return nil }
            return (player.current, player.upcoming)
        }
        _connect = ViewState(wrappedValue: connect)
        let starter = PlaybackStarter(api: api)
        FloeCore.shared.startRemotely = { try await starter.start($0, onDeviceNamed: $1) }
        let visualization = VisualizationModel(), visuals = VisualSettings(), genres = ArtistGenres(api: api)
        let autoPreset = AutoPresetController(settings: visuals, genres: { await genres.genres(for: $0) }) {
            UserDefaults.standard.bool(forKey: "reduceMotion") || NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        }
        // Listens only while a song still needs its sound classified.
        autoPreset.setListening = { [weak autoPreset, weak visualization] on in
            guard let autoPreset, let visualization else { return }
            visualization.setFrameListener(for: autoPreset, on ? { [weak autoPreset, weak visualization] in
                if let visualization { autoPreset?.hear(visualization.frame) }
            } : nil)
        }
        _visualization = ViewState(wrappedValue: visualization)
        _visuals = ViewState(wrappedValue: visuals)
        _autoPreset = ViewState(wrappedValue: autoPreset)
    }

    /// The auto preset only chooses while there's a live background to show it.
    private var autoPresetActive: Bool { visuals.autoPreset && visuals.liveBackground }

    private static let log = Logger(subsystem: "com.antonchurchyn.floe", category: "effects")

    private var needsAnalysis: Bool {
        player.isPlaying && ((presence.isActive && presence.isVisible) || SelfTest.isEnabled)
            && !reduceMotion && !systemReduceMotion
            && (visuals.liveBackground || (visuals.showVisualizer && navigator.surface == .nowPlaying))
    }

    var body: some Scene {
        Window("Tint", id: "main") {
            RootView()
                .environment(player)
                .environment(library)
                .environment(accounts)
                .environment(navigator)
                .environment(search)
                .environment(lyrics)
                .environment(appearance)
                .environment(visualization)
                .environment(visuals)
                .environment(settings)
                .environment(connect)
                .environment(listening)
                .environment(mix)
                .environment(stats)
                .environment(updates)
                .environment(\.locale, settings.locale)
                .environment(\.interfaceScale, settings.interfaceSize.scale)
                .environment(\.windowVisible, presence.isVisible || SelfTest.isEnabled)
                .environment(\.appActive, presence.isActive || SelfTest.isEnabled)
                .environment(\.coverPalette, accentFromCover ? appearance.palette : CoverPalette.fixed(settings.fixedAccent))
                .onChange(of: needsAnalysis, initial: true) {
                    // In the system log, so a report of visuals standing still can be told
                    // apart: switched off here (and by which of these), or on and not drawing.
                    Self.log.notice("Live effects \(needsAnalysis ? "on" : "off", privacy: .public): playing \(player.isPlaying), in front \(presence.isActive), visible \(presence.isVisible)")
                    visualization.setRunning(needsAnalysis)
                    FloeCore.shared.setSoloistTapRunning(needsAnalysis)
                }
                .onChange(of: settings.playbackConfiguration, initial: true) { player.configurePlayback(settings.playbackConfiguration) }
                .onChange(of: settings.engine) { player.switchEngine(to: settings.engine) }
                .onChange(of: settings.equalizer, initial: true) { FloeCore.shared.equalizer = settings.equalizer }
                // The daily update check rides on coming to the front, so no timer runs for it.
                .onChange(of: presence.isActive, initial: true) {
                    if presence.isActive, !SelfTest.isEnabled { updates.checkIfDue() }
                }
                .task(id: "\(player.displayTrack?.coverURL?.absoluteString ?? "")#\(visuals.backgroundBlur)") {
                    await appearance.load(player.displayTrack?.coverURL, blur: visuals.backgroundBlur)
                }
                .task(id: player.displayTrack.map(LyricsRequest.init)) { await lyrics.load(player.displayTrack) }
                // An account's library loads when it is first shown, then stays.
                .task(id: navigator.service) {
                    UserDefaults.standard.set(navigator.service.rawValue, forKey: Self.serviceKey)
                    await library.start()
                }
                // A mix follows the player: each change of song, or of playing, is its
                // cue to hand Spotify the next song, or to let go when something else plays.
                .onChange(of: "\(player.track?.uri ?? "")#\(player.isPlaying)") { mix.playerChanged(player.mixNowPlaying) }
                // The listening history: told of every change of song and of playing, and
                // once more when the song playing has been heard long enough to count.
                .task(id: "\(player.track?.uri ?? "")#\(player.isPlaying)") {
                    var wait = await listening.update(track: player.track, isPlaying: player.isPlaying)
                    while let seconds = wait, (try? await Task.sleep(for: .seconds(seconds + 0.5))) != nil {
                        wait = await listening.update(track: player.track, isPlaying: player.isPlaying)
                    }
                }
                // Playing with no window in sight is how Tint spends most of its time:
                // after half a minute of that, the covers kept for browsing (up to 48 MB) go.
                .task(id: presence.isVisible) {
                    guard !presence.isVisible, (try? await Task.sleep(for: .seconds(30))) != nil else { return }
                    ArtworkCache.shared.trim()
                }
                .task(id: "\(player.displayTrack?.uri ?? "")#\(autoPresetActive)") {
                    await autoPreset.update(player.displayTrack.map(AutoPresetController.Song.init), enabled: autoPresetActive)
                }
                .task {
                    mix.attach(player)
                    updates.reopen = { installed in
                        UpdateInstaller.relaunch(after: ProcessInfo.processInfo.processIdentifier, staging: installed.staging, app: Bundle.main.bundleURL)
                        NSApp.terminate(nil)
                    }
                    SpaceToPlay.install(player)
                    DownToLeave.install(navigator)
                    Snapshot.canCapture = { navigator.surface == .library || lyrics.isSynthetic }
                    Snapshot.installTrigger()
                    await player.restoreSession()
                    await accounts.spotify.start()
                    if SelfTest.isEnabled {
                        await SelfTest.run(player: player, library: accounts.spotify, navigator: navigator, search: accounts.search(.spotify), lyrics: lyrics, appearance: appearance, visualization: visualization, visuals: visuals, settings: settings, connect: connect)
                    } else if await accounts.youtubeCatalog.isAuthorized {
                        // Signed in to YouTube Music: its library loads too, after Spotify's,
                        // so the first switch to it shows it at once. This starts the helper
                        // (a 53 MB process of its own); without a sign-in nothing of it runs.
                        await accounts.youtube.start()
                    }
                }
        }
        .windowStyle(.hiddenTitleBar)
        .windowToolbarStyle(.unified(showsTitle: false))
        .defaultSize(width: 1220, height: 800)
        .commands {
            CommandGroup(after: .appInfo) { CheckForUpdatesCommand(updates: updates) }
            CommandGroup(after: .sidebar) {
                Button("Back") { navigator.back() }
                    .keyboardShortcut("[", modifiers: .command)
                Button("Search") { navigator.select(.search) }
                    .keyboardShortcut("f", modifiers: .command)
                Divider()
                // The accounts, in the order the sidebar lists them.
                ForEach(Array(MusicService.allCases.enumerated()), id: \.element) { index, service in
                    Button(L10n.string("\(service.name) Library")) { navigator.show(service) }
                        .keyboardShortcut(KeyEquivalent(Character("\(index + 1)")), modifiers: .command)
                }
            }
            CommandMenu("Playback") {
                Button("Play/Pause (Space)") { player.togglePlayPause() }
                Button("Next") { player.next() }
                    .keyboardShortcut(.rightArrow, modifiers: .command)
                Button("Previous") { player.previous() }
                    .keyboardShortcut(.leftArrow, modifiers: .command)
                Divider()
                Button("Volume Up") { player.setVolume(player.volume + 0.1) }
                    .keyboardShortcut(.upArrow, modifiers: .command)
                Button("Volume Down") { player.setVolume(player.volume - 0.1) }
                    .keyboardShortcut(.downArrow, modifiers: .command)
                Divider()
                Button("Shuffle") { player.toggleShuffle() }
                    .keyboardShortcut("s", modifiers: [.command, .option])
                Button("Repeat") { player.cycleRepeat() }
                    .keyboardShortcut("r", modifiers: [.command, .option])
            }
        }
        Settings {
            SettingsView()
                .environment(settings)
                .environment(visuals)
                .environment(player)
                .environment(accounts.spotify)
                .environment(accounts)
                .environment(visualization)
                .environment(updates)
                .environment(\.locale, settings.locale)
                .environment(\.coverPalette, accentFromCover ? appearance.palette : CoverPalette.fixed(settings.fixedAccent))
        }
        .defaultSize(width: 820, height: 600)
        .windowResizability(.contentMinSize)

    }
}

/// What a lyrics lookup depends on. The selected row's metadata hands over to the
/// engine's when playback starts; extra featured artists or another cover size
/// there must not restart the lookup (a loading flash and a cancelled request).
private struct LyricsRequest: Hashable {
    let uri: String
    let signature: LyricsService.Signature

    init(_ track: TrackInfo) {
        uri = track.uri
        signature = LyricsService.Signature(track)
    }
}

/// Space toggles playback unless a text field is being edited. A local event
/// monitor (not a key equivalent) so typing a space in Search still works.
@MainActor
enum SpaceToPlay {
    private static var installed = false

    static func install(_ player: PlayerModel) {
        guard !installed else { return }
        installed = true
        NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            let modifiers = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
            guard event.keyCode == 49, modifiers.isEmpty, NSApp.keyWindow?.title == "Tint",
                  !(NSApp.keyWindow?.firstResponder is NSText)
            else { return event }
            player.togglePlayPause()
            return nil
        }
    }
}

/// The bare Down arrow presses Now Playing's Leave button, as Escape does, and
/// brings hidden controls back first (`TVMode.DownArrow` has the rules). A
/// local monitor like `SpaceToPlay`'s, so a text field being edited keeps its
/// arrows and ⌘↓ still reaches the Playback menu's Volume Down.
@MainActor
enum DownToLeave {
    private static var installed = false

    static func install(_ navigator: Navigator) {
        guard !installed else { return }
        installed = true
        NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            // Arrow keys carry the function and numeric-pad flags themselves.
            guard event.keyCode == 125, NSApp.keyWindow?.title == "Tint" else { return event }
            let outcome = TVMode.DownArrow.outcome(
                nowPlaying: navigator.surface == .nowPlaying,
                lyrics: navigator.surface == .lyrics,
                controlsHidden: navigator.controlsHidden,
                otherModifiers: !event.modifierFlags.intersection([.command, .option, .control, .shift]).isEmpty,
                editingText: NSApp.keyWindow?.firstResponder is NSText,
                isRepeat: event.isARepeat)
            switch outcome {
            case .pass: return event
            case .swallow: return nil
            case .showControls: navigator.controlsHidden = false; return nil
            case .leave: navigator.back(); return nil
            }
        }
    }
}
