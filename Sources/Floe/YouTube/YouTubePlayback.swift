import Foundation
import os

/// The songs downloaded from YouTube Music (`YouTubeCatalog.audioDirectory`).
/// A song in it starts at once and seeks without the network.
actor SongCache {
    /// About 130 four-minute songs at 256 kbps (7.5 MB each).
    static let limitBytes = 1 << 30

    private let directory: URL
    private let download: @Sendable (_ id: String, _ directory: URL) async throws -> URL
    private var downloads: [String: Task<URL, Error>] = [:]

    init(directory: URL,
         download: @escaping @Sendable (_ id: String, _ directory: URL) async throws -> URL) {
        self.directory = directory
        self.download = download
    }

    /// The song's file, downloaded first if it isn't here. Two callers share one download.
    func file(for id: String) async throws -> URL {
        let url = directory.appendingPathComponent("\(id).m4a")
        if FileManager.default.fileExists(atPath: url.path) {
            // Read lately, so the last to be pruned.
            try? FileManager.default.setAttributes([.modificationDate: Date()], ofItemAtPath: url.path)
            return url
        }
        if let running = downloads[id] { return try await running.value }
        let task = Task { [download, directory] in try await download(id, directory) }
        downloads[id] = task
        defer { downloads[id] = nil }
        let file = try await task.value
        prune(keeping: file)
        return file
    }

    /// Deletes the songs played longest ago until the cache fits its limit.
    private func prune(keeping kept: URL) {
        let keys: Set<URLResourceKey> = [.fileSizeKey, .contentModificationDateKey]
        guard let files = try? FileManager.default.contentsOfDirectory(at: directory, includingPropertiesForKeys: Array(keys)) else { return }
        var entries = files.compactMap { url -> (url: URL, size: Int, date: Date)? in
            guard let values = try? url.resourceValues(forKeys: keys), let size = values.fileSize else { return nil }
            return (url, size, values.contentModificationDate ?? .distantPast)
        }
        var total = entries.reduce(0) { $0 + $1.size }
        entries.sort { $0.date < $1.date }
        for entry in entries where total > Self.limitBytes && entry.url != kept {
            try? FileManager.default.removeItem(at: entry.url)
            total -= entry.size
        }
    }
}

/// Plays YouTube Music: Tint's own queue, songs downloaded a song ahead, and
/// the same `CoreEvent`s Spotify's engines send, so `PlayerModel` follows
/// either without knowing which.
@MainActor
final class YouTubePlayback {
    var onEvent: ((CoreEvent) -> Void)?

    private let catalog: YouTubeCatalog
    private let cache: SongCache
    private let player = SongPlayer()
    private(set) var queue: PlayQueue?
    /// Bumped by every load and skip, so a download that finishes late starts nothing.
    private var generation = 0
    private var wantsPlaying = false
    private var isLoading = false
    private var starting: Task<Void, Never>?
    private var preparing: Task<Void, Never>?
    private var clock: Task<Void, Never>?
    /// Each start of a song in the player has a number; these say which song of the queue it was.
    private var lastToken = 0
    private var handed: [Int: Int] = [:]
    private var failures = 0
    /// Where `PlayerModel` thinks the song is, to correct it only when it has drifted.
    private var anchor: (ms: Double, date: Date)?
    private var random = SystemRandomNumberGenerator()
    private let log = Logger(subsystem: "com.antonchurchyn.floe", category: "youtube")

    var shuffle = false
    var repeatMode = RepeatMode.off
    /// Songs past the next one whose addresses are looked up as a song starts.
    static let lookedUpAhead = 2

    init(catalog: YouTubeCatalog) {
        self.catalog = catalog
        cache = SongCache(directory: catalog.audio) { [catalog] id, directory in
            URL(fileURLWithPath: try await catalog.fetch(id, into: directory).path)
        }
        player.onEvent = { [weak self] event in self?.handle(event) }
    }

    /// The songs after the current one, for the queue panel.
    var upcoming: [Track] { queue?.upcoming ?? [] }
    var current: Track? { queue?.current }

    var volume: Float {
        get { player.volume }
        set { player.volume = newValue }
    }

    var equalizer: Equalizer {
        get { player.equalizer }
        set { player.equalizer = newValue }
    }

    // MARK: - Transport

    func load(_ request: PlayRequest) {
        generation += 1
        let generation = generation
        cancelWork()
        player.stop()
        shuffle = request.shuffle
        repeatMode = RepeatMode(rawValue: request.repeatMode) ?? .off
        wantsPlaying = request.startPlaying
        isLoading = true
        anchor = nil
        emit(.loading(positionMs: Double(request.positionMs ?? 0)))
        // The chosen song's download starts now, beside the listing of what
        // plays after it (up to 1.5 s for a playlist not listed lately).
        if let id = request.startURI.flatMap({ MusicService.youtubeMusic.id(in: $0, "track") }) {
            Task { [cache] in _ = try? await cache.file(for: id) }
        }
        starting = Task {
            do {
                let (tracks, start) = try await songs(for: request)
                guard generation == self.generation else { return }
                // Shuffle with no song chosen starts anywhere.
                let chosen = start ?? (request.shuffle ? Int.random(in: tracks.indices, using: &random) : 0)
                guard var queue = PlayQueue(tracks: tracks, start: chosen, shuffled: request.shuffle, using: &random) else {
                    return fail(uri: request.startURI ?? request.contextURI ?? "")
                }
                queue.repeatMode = repeatMode
                self.queue = queue
                failures = 0
                startCurrent(atMs: Double(request.positionMs ?? 0))
            } catch {
                guard generation == self.generation else { return }
                log.error("Couldn't list songs to play: \(error.localizedDescription, privacy: .public)")
                fail(uri: request.startURI ?? request.contextURI ?? "")
            }
        }
    }

    func play() {
        wantsPlaying = true
        guard !isLoading else { return }
        guard let position = player.position else {
            // The list ran out and the player let go of it: Play starts it over.
            if queue != nil { restartCurrent() }
            return
        }
        player.play()
        report(.playing(positionMs: position.ms), at: position.ms)
        runClock(true)
    }

    func pause() {
        wantsPlaying = false
        runClock(false)
        guard !isLoading, let position = player.position else { return }
        player.pause()
        report(.paused(positionMs: position.ms), at: nil)
    }

    func next() {
        guard queue?.advance(manual: true) == true else { return }
        wantsPlaying = true
        restartCurrent()
    }

    func previous() {
        guard queue?.goBack() == true else { return }
        restartCurrent()
    }

    func seek(toMs ms: Double) {
        guard !isLoading else { return }
        player.seek(toMs: ms)
        anchor = wantsPlaying ? (ms, Date()) : nil
    }

    func setShuffle(_ on: Bool) {
        shuffle = on
        queue?.setShuffle(on, using: &random)
        prepareNext()
    }

    func setRepeat(_ mode: RepeatMode) {
        repeatMode = mode
        queue?.repeatMode = mode
        if let queue { emit(.navigation(uri: queue.current.uri, hasPrevious: queue.hasPrevious)) }
        prepareNext()
    }

    /// Plays the song after the current one. False if nothing is playing to follow.
    func addToQueue(_ uri: String) -> Bool {
        guard queue != nil, let id = MusicService.youtubeMusic.id(in: uri, "track") else { return false }
        Task {
            guard let track = try? await catalog.track(id) else { return }
            queue?.addNext(track)
            prepareNext()
        }
        return true
    }

    /// Lets go of the sound and the queue: another service is taking over.
    func stop() {
        generation += 1
        cancelWork()
        player.stop()
        queue = nil
        wantsPlaying = false
        isLoading = false
        anchor = nil
    }

    // MARK: - Starting songs

    /// What a request plays, and which of them first (nil when it names no song).
    ///
    /// A page sends its context and the songs on screen around the chosen one
    /// (Spotify's Web API takes no more). Tint's own queue has no such limit:
    /// the whole context plays when it holds the chosen song, the songs sent
    /// otherwise (a filtered or sorted list, an artist's songs past the first fifty).
    private func songs(for request: PlayRequest) async throws -> ([Track], Int?) {
        let service = MusicService.youtubeMusic
        var tracks: [Track] = []
        if let context = request.contextURI {
            if let id = service.id(in: context, "playlist") {
                tracks = try await catalog.playlistTracks(id)
            } else if let id = service.id(in: context, "album") {
                tracks = try await catalog.album(id).tracks.items
            } else if let id = service.id(in: context, "artist") {
                tracks = try await catalog.artistSongs(id)
            }
            tracks.removeAll { $0.isPlayable == false }
            if let uri = request.startURI, !tracks.contains(where: { $0.uri == uri }) { tracks = [] }
        }
        var listed = false
        if tracks.isEmpty, let uris = request.tracks {
            listed = true
            for uri in uris {
                guard let id = service.id(in: uri, "track") else { continue }
                if let track = try? await catalog.track(id) { tracks.append(track) }
            }
        } else if tracks.isEmpty, let uri = request.startURI, let id = service.id(in: uri, "track") {
            tracks = [try await catalog.track(id)]
        }
        tracks.removeAll { $0.isPlayable == false }
        var start = request.startURI.flatMap { uri in tracks.firstIndex { $0.uri == uri } }
        // The index counts in the songs sent, not in the context.
        if start == nil, listed, let index = request.startIndex, tracks.indices.contains(index) { start = index }
        return (tracks, start)
    }

    private func restartCurrent() {
        generation += 1
        cancelWork()
        player.stop()
        startCurrent(atMs: 0)
    }

    private func startCurrent(atMs: Double) {
        guard let queue else { return }
        let track = queue.current, index = queue.currentIndex
        let generation = generation
        isLoading = true
        anchor = nil
        emit(.track(TrackInfo(track)))
        emit(.navigation(uri: track.uri, hasPrevious: queue.hasPrevious))
        emit(.loading(positionMs: atMs))
        starting = Task {
            do {
                let file = try await cache.file(for: track.id ?? "")
                guard generation == self.generation else { return }
                lastToken += 1
                handed = [lastToken: index]
                try player.start(file, token: lastToken, atMs: atMs, playing: wantsPlaying)
                isLoading = false
                failures = 0
                report(wantsPlaying ? .playing(positionMs: atMs) : .paused(positionMs: atMs), at: wantsPlaying ? atMs : nil)
                runClock(wantsPlaying)
                prepareNext()
            } catch {
                guard generation == self.generation else { return }
                log.error("Couldn't play \(track.uri, privacy: .public): \(error.localizedDescription, privacy: .public)")
                fail(uri: track.uri)
            }
        }
    }

    /// A song that can't be played is skipped; after three in a row, playback stops.
    private func fail(uri: String) {
        isLoading = false
        emit(.unavailable(uri: uri))
        failures += 1
        if failures < 3, queue?.advance(manual: true) == true {
            startCurrent(atMs: 0)
        } else {
            wantsPlaying = false
            runClock(false)
            emit(.stopped(uri: uri))
        }
    }

    /// Downloads the song after this one and hands it to the player, which runs
    /// into it without a gap. Called again whenever the order changes.
    private func prepareNext() {
        preparing?.cancel()
        player.cancelNext()
        guard let queue, !isLoading, let index = queue.following(manual: false) else { return }
        let track = queue.tracks[index]
        // The two after it have their addresses looked up, so Next pressed
        // twice or three times still lands on a song about to start.
        let later = queue.upcoming(Self.lookedUpAhead + 1).dropFirst().map(\.uri)
        let generation = generation
        preparing = Task {
            guard let file = try? await cache.file(for: track.id ?? ""),
                  generation == self.generation, !Task.isCancelled else { return }
            lastToken += 1
            handed[lastToken] = index
            player.queueNext(file, token: lastToken)
            await catalog.anticipate(Array(later), pointed: false)
        }
    }

    private func handle(_ event: SongDecoder.Event) {
        switch event {
        case let .advanced(token):
            // The player ran into the next song by itself.
            guard let index = handed[token], var queue else { return }
            queue.jump(to: index)
            self.queue = queue
            handed = [token: index]
            let position = player.position?.ms ?? 0
            emit(.endOfTrack)
            emit(.track(TrackInfo(queue.current)))
            emit(.navigation(uri: queue.current.uri, hasPrevious: queue.hasPrevious))
            report(.playing(positionMs: position), at: position)
            prepareNext()
        case .finished:
            // The sound ran out: the list ended, or the next song wasn't here in time.
            emit(.endOfTrack)
            if queue?.advance(manual: false) == true {
                generation += 1
                cancelWork()
                startCurrent(atMs: 0)
            } else {
                wantsPlaying = false
                runClock(false)
                let uri = queue?.current.uri
                player.stop()
                // Back at the first song, for a Play after the end.
                if var rewound = queue, let first = rewound.order.first {
                    rewound.jump(to: first)
                    queue = rewound
                }
                emit(.stopped(uri: uri))
            }
        }
    }

    private func cancelWork() {
        starting?.cancel()
        preparing?.cancel()
        starting = nil
        preparing = nil
        runClock(false)
    }

    // MARK: - Events

    private func emit(_ event: CoreEvent) { onEvent?(event) }

    private func report(_ event: CoreEvent, at ms: Double?) {
        anchor = ms.map { ($0, Date()) }
        emit(event)
    }

    /// `PlayerModel` moves the position by the wall clock between events. Every
    /// two seconds while playing, the player's own count of frames is compared
    /// with that, and corrected only if they are over 80 ms apart (the output
    /// stalled, or its clock runs off the wall clock's).
    private func runClock(_ on: Bool) {
        clock?.cancel()
        clock = nil
        guard on else { return }
        clock = Task { [weak self] in
            while (try? await Task.sleep(for: .seconds(2))) != nil {
                guard let self, self.wantsPlaying, !self.isLoading, let position = self.player.position else { continue }
                if let anchor = self.anchor {
                    let expected = anchor.ms + Date().timeIntervalSince(anchor.date) * 1000
                    if abs(expected - position.ms) < 80 { continue }
                }
                self.report(.position(positionMs: position.ms), at: position.ms)
            }
        }
    }
}
