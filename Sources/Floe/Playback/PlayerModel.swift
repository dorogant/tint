import Foundation
import Observation
import os

/// App-wide playback state: session, current track, transport, shuffle/repeat, volume.
/// Tint is a Spotify Connect device, so state can also change from other devices.
@MainActor
@Observable
final class PlayerModel {
    enum Session: Equatable {
        case loggedOut
        case authorizing
        case connecting
        case awaitingPairing(deviceName: String)
        case connected(username: String)
        case failed(String)
    }

    private(set) var session: Session = .loggedOut
    private(set) var engine: PlaybackEngine = .soloist
    /// True once a session came up; reconnects after that keep the main UI.
    private(set) var hasConnected = false
    /// False until the saved login has been looked for. Until then nobody knows
    /// whether this is a first run, so the sign-in card must not show: it
    /// flashed up for a few frames at every launch.
    private(set) var hasCheckedStoredSession = false
    private(set) var track: TrackInfo?
    /// Selected locally, before the engine confirms the loaded track.
    private(set) var pendingTrack: TrackInfo?
    var displayTrack: TrackInfo? { pendingTrack ?? track }
    var showingYouTube: Bool { displayTrack.map { MusicService(uri: $0.uri) == .youtubeMusic } ?? false }
    private(set) var isPlaying = false
    private(set) var isLoading = false
    private(set) var shuffle = false
    private(set) var repeatMode: RepeatMode = .off
    /// Slider position 0…1 (Spotify's volume / 65535).
    private(set) var volume: Double
    /// The context Tint last started, e.g. `spotify:playlist:…`, for highlighting.
    private(set) var contextURI: String?
    private(set) var lastError: String?
    private(set) var activeConfiguration: PlaybackConfiguration?
    @ObservationIgnored private var requestedConfiguration = PlaybackConfiguration.default
    @ObservationIgnored private var connectingConfiguration: PlaybackConfiguration?
    @ObservationIgnored private var pendingPlayback: PlayRequest?
    @ObservationIgnored private var lastRequest: PlayRequest?
    @ObservationIgnored private var navigation: (uri: String, hasPrevious: Bool)?
    /// Spirc stops at an empty history. Recover only the just-issued local
    /// Previous for this exact track, without restarting after a Connect takeover.
    @ObservationIgnored private var previousRestart: (uri: String, request: PlayRequest, date: Date)?
    // A lock in the store protects the files, but detached jobs can reach
    // that lock in the wrong order. Read, write and sign out in FIFO order.
    private static let credentials = DispatchQueue(label: "com.antonchurchyn.floe.playback-credentials", qos: .utility)
    @ObservationIgnored private var sessionRevision = 0
    @ObservationIgnored private var authorization: Task<Void, Never>?
    @ObservationIgnored private var reconnectTask: Task<Void, Never>?

    var isConnected: Bool {
        if case .connected = session { true } else { false }
    }

    /// YouTube Music holds the sound: its player needs no Spotify session, and
    /// what happens to that session meanwhile must leave the song alone.
    private var playsYouTube: Bool { core.source == .youtubeMusic }

    var username: String? {
        if case let .connected(name) = session { name } else { nil }
    }

    /// Unknown until the engine reports history for the loaded track.
    var hasPreviousTrack: Bool? {
        guard let navigation, navigation.uri == track?.uri else { return nil }
        return navigation.hasPrevious
    }

    /// Position is interpolated between core events instead of polled.
    private var anchorMs: Double = 0
    private var anchorDate = Date()

    @ObservationIgnored let core = FloeCore.shared
    @ObservationIgnored private let audio = AudioOutput()
    @ObservationIgnored private lazy var nowPlaying = NowPlayingController(model: self)
    @ObservationIgnored private var storedCredentials: Data?
    @ObservationIgnored private var soloistAPIKey: String?
    @ObservationIgnored private var reconnectAttempt = 0
    /// False once another device took over, so Play transfers playback back.
    @ObservationIgnored private var isActiveDevice = false
    @ObservationIgnored private var idleTask: Task<Void, Never>?
    /// Volumes sent to the core whose echo hasn't come back. The core reports
    /// local changes too; a late echo of an earlier drag step must not pull
    /// the slider back, nor redraw it a second time per step.
    @ObservationIgnored private var sentVolumes: [UInt16] = []
    @ObservationIgnored private let log = Logger(subsystem: "com.antonchurchyn.floe", category: "player")

    init() {
        let initialEngine = UserDefaults.standard.string(forKey: "playbackEngine").flatMap(PlaybackEngine.init) ?? .soloist
        engine = initialEngine
        volume = UserDefaults.standard.object(forKey: "volume") as? Double ?? 0.7
        core.engine = initialEngine
        audio.volume = FloeCore.amplitude(volume)
        core.onEvent = { [weak self] event in self?.handle(event) }
    }

    func positionMs(at date: Date) -> Double {
        let position = isPlaying ? anchorMs + date.timeIntervalSince(anchorDate) * 1000 : anchorMs
        return min(max(position, 0), track?.durationMs ?? .infinity)
    }

    /// Changes on pause, resume, seek and position correction. Lyrics use it to
    /// restart their clock without redrawing the whole list on every timer tick.
    var playbackAnchor: Date { anchorDate }

    // MARK: - Session

    /// Restores the previous session from `CredentialStore`, if there is one.
    func restoreSession() async {
        let revision = sessionRevision
        defer { hasCheckedStoredSession = true }
        guard session == .loggedOut else { return }
        let account: CredentialStore.Account = engine == .soloist ? .soloistAPIKey : .playbackSession
        let stored = await withCheckedContinuation { continuation in
            Self.credentials.async { continuation.resume(returning: CredentialStore.shared.read(account)) }
        }
        // A migration prompt can outlast a logout or even two engine switches.
        guard !Task.isCancelled, revision == sessionRevision, session == .loggedOut, let stored else { return }
        switch engine {
        case .soloist:
            guard let key = String(data: stored, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines),
                  !key.isEmpty else { return }
            soloistAPIKey = key
            session = .connecting
            core.startSoloist(apiKey: key, volume: spotifyVolume)
        case .librespot:
            storedCredentials = stored
            session = .connecting
            startSession(using: stored)
        }
    }

    private func supersedeSession() {
        sessionRevision += 1
        authorization?.cancel()
        authorization = nil
        reconnectTask?.cancel()
        previousRestart = nil
    }

    /// Starts Spotify Soloist with `apiKey` (saving the key securely to `CredentialStore`).
    func connectSoloist(apiKey: String) {
        let trimmed = apiKey.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        supersedeSession()
        rememberPlayback()
        engine = .soloist
        core.engine = .soloist
        UserDefaults.standard.set(PlaybackEngine.soloist.rawValue, forKey: "playbackEngine")
        soloistAPIKey = trimmed
        let data = Data(trimmed.utf8)
        Self.credentials.async { CredentialStore.shared.write(data, account: .soloistAPIKey) }
        session = .connecting
        core.startSoloist(apiKey: trimmed, volume: spotifyVolume)
    }

    /// Switches between Spotify Soloist and librespot cleanly.
    func switchEngine(to target: PlaybackEngine) {
        guard target != engine else { return }
        supersedeSession()
        navigation = nil
        pendingPlayback = nil
        audio.pause()
        if engine == .soloist {
            core.stopSoloist()
        } else {
            core.logOut()
        }
        engine = target
        core.engine = target
        UserDefaults.standard.set(target.rawValue, forKey: "playbackEngine")
        session = .loggedOut
        hasConnected = false
        if !playsYouTube {
            track = nil
            pendingTrack = nil
            contextURI = nil
            isLoading = false
            setAnchor(0, playing: false)
        }
        let revision = sessionRevision
        Task {
            guard revision == sessionRevision else { return }
            await restoreSession()
        }
    }

    func logIn() {
        if engine == .soloist {
            if let key = soloistAPIKey, !key.isEmpty {
                connectSoloist(apiKey: key)
            } else {
                session = .loggedOut
                hasConnected = false
            }
            return
        }
        guard session != .authorizing else { return }
        supersedeSession()
        rememberPlayback()
        session = .authorizing
        authorization = Task {
            guard !Task.isCancelled else { return }
            defer { if !Task.isCancelled { authorization = nil } }
            do {
                let token = try await SpotifyOAuth.authorize(.playbackSession(clientID: core.sessionClientID))
                try Task.checkCancellation()
                connectingConfiguration = requestedConfiguration
                core.logIn(accessToken: token.accessToken, volume: spotifyVolume)
            } catch {
                guard !Task.isCancelled else { return }
                session = error is CancellationError ? .loggedOut : .failed(error.localizedDescription)
            }
        }
    }

    func logOut() {
        supersedeSession()
        navigation = nil
        pendingPlayback = nil
        storedCredentials = nil
        soloistAPIKey = nil
        let account: CredentialStore.Account = engine == .soloist ? .soloistAPIKey : .playbackSession
        core.logOut()
        Self.credentials.async { CredentialStore.shared.delete(account) }
    }

    // MARK: - Transport

    /// Plays a context (playlist, album, artist, Liked Songs) or a track list,
    /// keeping the current shuffle and repeat settings.
    func play(_ request: PlayRequest, selectedTrack: Track? = nil) {
        previousRestart = nil
        var request = request
        request.shuffle = shuffle
        request.repeatMode = repeatMode.rawValue
        lastError = nil
        guard core.load(request) else {
            lastError = L10n.string("Couldn't start playback. Is Tint connected?")
            return
        }
        lastRequest = request
        pendingPlayback = nil
        navigation = nil
        contextURI = request.contextURI
        pendingTrack = selectedTrack.map(TrackInfo.init)
        isActiveDevice = true
        beginLoading(at: Double(request.positionMs ?? 0))
    }

    /// Starts a context with a deliberate shuffle state (page Play / Shuffle actions).
    func playContext(_ uri: String, shuffled: Bool) {
        if playsYouTube { shuffle = shuffled }
        else if shuffle != shuffled { toggleShuffle() }
        play(PlayRequest(contextURI: uri))
    }

    func togglePlayPause() {
        isPlaying || isLoading ? pause() : resume()
    }

    func pause() {
        previousRestart = nil
        if isLoading { lastRequest?.startPlaying = false }
        core.pause()
        setAnchor(positionMs(at: Date()), playing: false)
    }

    func resume() {
        previousRestart = nil
        if playsYouTube {
            core.play()
            return
        }
        // Without a session the core drops the command and no event follows.
        guard isConnected else { return }
        if core.usesLocalAudioOutput {
            audio.start()
            // Spirc can ignore a Play too (nothing to take over): give the engine
            // back unless playback starts. `setAnchor(_:playing: true)` cancels this.
            scheduleIdle(after: Self.unansweredPlay)
        }
        if isActiveDevice && track != nil {
            core.play()
        } else {
            core.transferPlayback() // take over from the phone or another computer
            isActiveDevice = true
        }
    }

    func next() {
        guard isConnected || playsYouTube else { return }
        pendingTrack = nil
        navigation = nil
        previousRestart = nil
        core.next()
        // A skip can be ignored at a context boundary or on an inactive device.
        // Only engine events establish loading and stop the playback clock.
    }

    /// Restart after 3 s or at the start of the playback history; otherwise go back.
    func previous() {
        guard isConnected || playsYouTube else { return }
        if positionMs(at: Date()) >= 3000 || hasPreviousTrack == false {
            seek(toMs: 0)
        } else if playsYouTube {
            pendingTrack = nil
            navigation = nil
            core.previous()
        } else {
            pendingTrack = nil
            navigation = nil
            previousRestart = nil
            if isActiveDevice, !isLoading, let track {
                var request = lastRequest ?? PlayRequest(tracks: [track.uri])
                request.startURI = track.uri
                request.startIndex = nil
                request.positionMs = 0
                request.startPlaying = isPlaying
                previousRestart = (track.uri, request, Date())
            }
            core.previous()
        }
    }

    func seek(toMs ms: Double) {
        previousRestart = nil
        let clamped = min(max(ms, 0), track?.durationMs ?? ms)
        core.seek(toMs: UInt32(clamped))
        setAnchor(clamped, playing: isPlaying)
    }

    func toggleShuffle() {
        guard !playsYouTube else { return }
        shuffle.toggle()
        core.setShuffle(shuffle)
    }

    func cycleRepeat() {
        guard !playsYouTube else { return }
        repeatMode = repeatMode.next
        core.setRepeat(repeatMode)
    }

    func setVolume(_ value: Double) {
        volume = min(max(value, 0), 1)
        audio.volume = FloeCore.amplitude(volume)
        UserDefaults.standard.set(volume, forKey: "volume")
        // Spirc skips an unchanged volume, so not every one comes back; keep a few.
        sentVolumes = sentVolumes.suffix(7) + [spotifyVolume]
        core.setVolume(spotifyVolume)
    }

    func addToQueue(_ uri: String) {
        if !core.addToQueue(uri) { lastError = L10n.string("Couldn't add this song to the queue.") }
    }

    func configurePlayback(_ configuration: PlaybackConfiguration) {
        requestedConfiguration = configuration
        core.configure(configuration)
    }

    /// Rebuild the playback session to apply codec settings, preserving context and position.
    func reconnectPlayback() {
        previousRestart = nil
        navigation = nil
        if engine == .soloist {
            guard let key = soloistAPIKey, !key.isEmpty else { logIn(); return }
            reconnectTask?.cancel()
            rememberPlayback()
            stopForReconnect()
            session = .connecting
            core.startSoloist(apiKey: key, volume: spotifyVolume)
            return
        }
        guard let credentials = storedCredentials else { logIn(); return }
        reconnectTask?.cancel()
        rememberPlayback()
        stopForReconnect()
        session = .connecting
        startSession(using: credentials)
    }

    /// Spotify's song stops while its session is rebuilt; YouTube Music's isn't part of that.
    private func stopForReconnect() {
        guard !playsYouTube else { return }
        core.pause()
        setAnchor(positionMs(at: Date()), playing: false)
        isLoading = false
    }

    private func startSession(using credentials: Data) {
        connectingConfiguration = requestedConfiguration
        core.logIn(storedCredentials: credentials, volume: spotifyVolume)
    }

    private func rememberPlayback() {
        // Only Spotify's song stops with its session; YouTube Music's plays on.
        guard !playsYouTube, let track = displayTrack, pendingPlayback == nil else { return }
        var request = lastRequest ?? PlayRequest(tracks: [track.uri])
        request.startURI = track.uri
        request.positionMs = UInt32(clamping: Int(positionMs(at: Date())))
        request.startPlaying = isLoading ? request.startPlaying : isPlaying
        pendingPlayback = request
    }

    func dismissError() { lastError = nil }

    private var spotifyVolume: UInt16 { UInt16((volume * 65535).rounded()) }

    // MARK: - Events

    private func beginLoading(at ms: Double) {
        isLoading = true
        setAnchor(ms, playing: false)
        if core.usesLocalAudioOutput {
            audio.start()
            // A load the engine never answers must not leave the audio engine
            // rendering silence for good. A slow one only restarts it on `playing`.
            scheduleIdle(after: Self.unansweredLoad)
        }
    }

    private func setAnchor(_ ms: Double, playing: Bool) {
        anchorMs = ms
        anchorDate = Date()
        if isPlaying != playing { isPlaying = playing }
        if core.usesLocalAudioOutput {
            if playing {
                idleTask?.cancel()
                audio.start()
            } else {
                scheduleIdle()
            }
        }
        nowPlaying.update()
    }

    /// How long the audio engine waits for playback after a Play or a load
    /// before it stops again. A running engine wakes its render thread about
    /// 90 times a second and keeps the Mac from idle sleep, playing or not.
    static var unansweredPlay = Duration.seconds(10)
    static var unansweredLoad = Duration.seconds(30)

    /// Stops the audio engine shortly after playback stops (≈0% CPU when idle);
    /// the delay lets buffered audio play out and avoids churn on quick toggles.
    private func scheduleIdle(after delay: Duration = .seconds(2)) {
        idleTask?.cancel()
        idleTask = Task {
            try? await Task.sleep(for: delay)
            guard !Task.isCancelled, !isPlaying else { return }
            audio.pause()
        }
    }

    private func handle(_ event: CoreEvent) {
        switch event {
        case .connecting:
            if !isConnected { session = .connecting }
        case let .awaitingPairing(deviceName):
            session = .awaitingPairing(deviceName: deviceName)
        case let .connected(username):
            reconnectAttempt = 0
            hasConnected = true
            session = .connected(username: username)
            activeConfiguration = connectingConfiguration ?? requestedConfiguration
            if let request = pendingPlayback {
                pendingPlayback = nil
                play(request)
            }
        case let .credentials(blob):
            storedCredentials = blob
            Self.credentials.async { CredentialStore.shared.write(blob, account: .playbackSession) }
        case let .loginFailed(message, refused):
            log.error("Login failed: \(message, privacy: .public)")
            if refused {
                // A saved login Spotify no longer accepts was tried again every
                // 30 s for as long as Tint ran. Signing in again is the way out.
                reconnectTask?.cancel()
                reconnectAttempt = 0
                session = .failed(message)
            } else if hasConnected || reconnectAttempt > 0 {
                session = .connecting
                scheduleReconnect()
            } else {
                session = .failed(message)
            }
        case .disconnected where playsYouTube:
            log.notice("Spotify's session dropped under YouTube Music; reconnecting")
            isActiveDevice = false
            session = .connecting
            scheduleReconnect()
        case .loggedOut where playsYouTube:
            session = .loggedOut
            hasConnected = false
        case .disconnected:
            rememberPlayback()
            log.notice("Session dropped; reconnecting")
            isActiveDevice = false
            navigation = nil
            previousRestart = nil
            session = .connecting
            isLoading = false
            setAnchor(positionMs(at: Date()), playing: false)
            scheduleReconnect()
        case .loggedOut:
            session = .loggedOut
            hasConnected = false
            track = nil
            pendingTrack = nil
            contextURI = nil
            navigation = nil
            previousRestart = nil
            isLoading = false
            setAnchor(0, playing: false)
        case let .track(info):
            previousRestart = nil
            if playsYouTube {
                if !showingYouTube { audio.pause() }
                pendingPlayback = nil
                pendingTrack = nil
                contextURI = nil
                navigation = nil
                lastRequest = nil
            }
            // Preserve richer row/existing metadata if the engine sends a sparse update for the same URI.
            let prior = pendingTrack?.uri == info.uri ? pendingTrack : (track?.uri == info.uri ? track : nil)
            var merged = info
            if let prior {
                if merged.artists.isEmpty { merged.artists = prior.artists }
                if merged.album == nil || merged.album?.isEmpty == true { merged.album = prior.album }
                if merged.coverURL == nil { merged.coverURL = prior.coverURL }
                if merged.durationMs <= 0 { merged.durationMs = prior.durationMs }
            }
            track = merged
            if pendingTrack?.uri == info.uri { pendingTrack = nil }
            nowPlaying.update()
        case let .loading(ms):
            previousRestart = nil
            isLoading = true
            setAnchor(ms, playing: false)
        case let .playing(ms):
            previousRestart = nil
            isLoading = false
            pendingTrack = nil
            isActiveDevice = true
            lastError = nil
            setAnchor(ms, playing: true)
        case let .paused(ms):
            previousRestart = nil
            isLoading = false
            pendingTrack = nil
            setAnchor(ms, playing: false)
        case let .position(ms):
            // A late correction can belong to a seek before a second Previous.
            // Explicit local seeks cancel intent when dispatched instead.
            setAnchor(ms, playing: isPlaying)
        case let .stopped(uri):
            if playsYouTube { track = nil }
            let restart = previousRestart
            previousRestart = nil
            if let restart, isActiveDevice, restart.uri == uri, track?.uri == uri,
               Date().timeIntervalSince(restart.date) < 2 {
                isLoading = false
                isActiveDevice = false
                setAnchor(0, playing: false)
                play(restart.request)
                break
            }
            isLoading = false
            isActiveDevice = false
            navigation = nil
            pendingTrack = nil
            setAnchor(positionMs(at: Date()), playing: false)
        case .deviceInactive:
            previousRestart = nil
            navigation = nil
            isActiveDevice = false
        case .endOfTrack:
            break // Spirc moves on to the next track itself
        case .unavailable:
            previousRestart = nil
            isLoading = false
            pendingTrack = nil
            lastError = L10n.string("This track is unavailable. Try another song.")
        case let .navigation(uri, hasPrevious):
            navigation = (uri, hasPrevious)
        case let .shuffle(on):
            shuffle = on
        case let .repeatMode(mode):
            repeatMode = mode
        case let .volume(raw):
            if let echo = sentVolumes.firstIndex(of: raw) {
                sentVolumes.removeSubrange(...echo)
                break
            }
            volume = Double(raw) / 65535
            audio.volume = FloeCore.amplitude(volume)
        }
    }

    /// Back-off: 2, 4, 8, 16, 30, 30… seconds.
    private func scheduleReconnect() {
        reconnectTask?.cancel()
        if engine == .soloist {
            guard let key = soloistAPIKey, !key.isEmpty else {
                session = .loggedOut
                return
            }
            reconnectAttempt += 1
            let delay = min(pow(2, Double(reconnectAttempt)), 30)
            reconnectTask = Task {
                try? await Task.sleep(for: .seconds(delay))
                guard !Task.isCancelled, session == .connecting else { return }
                core.startSoloist(apiKey: key, volume: spotifyVolume)
            }
            return
        }
        guard let credentials = storedCredentials else {
            session = .loggedOut
            return
        }
        reconnectAttempt += 1
        let delay = min(pow(2, Double(reconnectAttempt)), 30)
        reconnectTask = Task {
            try? await Task.sleep(for: .seconds(delay))
            guard !Task.isCancelled, session == .connecting else { return }
            startSession(using: credentials)
        }
    }
}
