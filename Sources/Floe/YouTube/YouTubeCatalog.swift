import Foundation

/// One browser cookie of the YouTube Music sign-in, as Tint keeps it and hands it to the helper.
struct YouTubeCookie: Codable, Hashable, Sendable {
    var name: String
    var value: String
    var domain: String
    var path: String
    /// Seconds since 1970; 0 for a session cookie.
    var expires: Double
    var secure: Bool

    /// YouTube signs each request with this cookie; without it there's no sign-in.
    static let signInName = "__Secure-3PAPISID"

    static func holdSignIn(_ cookies: [YouTubeCookie]) -> Bool {
        cookies.contains { $0.name == signInName && !$0.value.isEmpty }
    }
}

/// YouTube Music as a catalog: the library, search and pages, answered by
/// Tint's helper in the Web API's shapes.
///
/// The sign-in is the cookies of music.youtube.com (there is no official
/// sign-in for YouTube Music), kept in `CredentialStore` and sent to the helper
/// each time it starts.
final class YouTubeCatalog: MusicCatalog {
    let service = MusicService.youtubeMusic

    private let transport: any YouTubeTransport
    private let session: Session
    private let decoder: JSONDecoder
    let songs = ListedSongs()
    private let ahead = LookAhead()

    /// The songs downloaded, in Caches beside the covers and Spotify's audio:
    /// macOS may empty it when the disk fills, and it stays out of backups.
    static let audioDirectory = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0]
        .appendingPathComponent("com.antonchurchyn.floe/YouTubeAudio")
    let audio: URL

    /// Shows the sign-in window and returns the cookies it ended with. The app sets it.
    typealias SignIn = @MainActor @Sendable () async throws -> [YouTubeCookie]

    init(transport: any YouTubeTransport, store: CredentialStore? = .shared, audio: URL = YouTubeCatalog.audioDirectory,
         signIn: SignIn? = nil) {
        self.transport = transport
        self.audio = audio
        session = Session(store: store, signIn: signIn)
        decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
    }

    // MARK: - The account

    var isAuthorized: Bool { get async { await session.cookies != nil } }

    func setSignIn(_ signIn: @escaping SignIn) async { await session.setSignIn(signIn) }

    func authorize() async throws {
        guard let present = await session.signIn else { throw YouTubeError.signInNeeded(L10n.string("Sign in to YouTube Music first.")) }
        let cookies = try await present()
        try await signIn(with: cookies)
    }

    /// Checks the cookies with YouTube Music and keeps them if they hold a sign-in.
    func signIn(with cookies: [YouTubeCookie]) async throws {
        guard YouTubeCookie.holdSignIn(cookies) else {
            throw YouTubeError.signInNeeded(L10n.string("That didn't sign in to YouTube Music. Try again."))
        }
        _ = try await transport.call("sign_in", arguments: Self.json(["cookies": cookies.map(\.dictionary)]))
        await session.keep(cookies, launch: transport.launches)
    }

    /// The YouTube cookies of a browser this Mac is already signed in with
    /// (`chrome`, `safari`, `firefox`, `brave`, `edge`…), read by yt-dlp.
    func cookies(fromBrowser browser: String) async throws -> [YouTubeCookie] {
        struct Answer: Decodable { let cookies: [YouTubeCookie] }
        let data = try await transport.call("import_cookies", arguments: Self.json(["browser": browser]))
        return try JSONDecoder().decode(Answer.self, from: data).cookies
    }

    func signOut() async {
        await session.forget()
        _ = try? await transport.call("sign_out", arguments: nil)
    }

    func setAuthorizationExpiredHandler(_ handler: @escaping @MainActor @Sendable () -> Void) async {
        await session.setExpired(handler)
    }

    // MARK: - The library

    func me() async throws -> UserProfile { try await ask("profile") }
    func myPlaylists() async throws -> [PlaylistRef] { try await ask("playlists") }

    func savedTracks(offset: Int) async throws -> Paging<SavedTrack> {
        let page: Paging<SavedTrack> = try await ask("liked", ["offset": offset, "limit": 50])
        await songs.remember(page.items.map(\.track))
        if offset == 0 { await anticipate(top: page.items.map(\.track)) }
        return page
    }

    func savedTrackCount() async throws -> Int {
        let page: Paging<SavedTrack> = try await ask("liked", ["offset": 0, "limit": 1])
        return page.total ?? 0
    }

    func savedAlbums() async throws -> [AlbumRef] { try await ask("saved_albums") }

    func recentlyPlayed() async throws -> [PlayHistory] {
        let history: [PlayHistory] = try await ask("history")
        await songs.remember(history.map(\.track))
        return history
    }

    /// YouTube Music has no ranking to ask for; the artists followed stand in on Home.
    func topArtists() async throws -> [Artist] { try await ask("library_artists") }
    func topArtists(over range: TopRange, limit: Int) async throws -> [Artist] { throw UnsupportedByService(service: service) }
    func topTracks(over range: TopRange, limit: Int) async throws -> [Track] { throw UnsupportedByService(service: service) }

    func libraryContains(_ uris: [String]) async throws -> [String: Bool] {
        let ids = uris.compactMap { service.id(in: $0, "track") }
        guard !ids.isEmpty else { return [:] }
        let flags: [String: Bool] = try await ask("liked_state", ["ids": ids])
        return Dictionary(uniqueKeysWithValues: flags.map { (service.uri("track", $0.key), $0.value) })
    }

    func saveToLibrary(_ uris: [String]) async throws { try await rate(uris, like: true) }
    func removeFromLibrary(_ uris: [String]) async throws { try await rate(uris, like: false) }

    private func rate(_ uris: [String], like: Bool) async throws {
        let ids = uris.compactMap { service.id(in: $0, "track") }
        guard !ids.isEmpty else { return }
        let _: Empty = try await ask("rate", ["ids": ids, "like": like])
    }

    // MARK: - The catalogue

    func search(_ text: String, offset: Int) async throws -> SearchResults {
        let found: SearchResults = try await ask("search", ["query": text, "offset": offset], signedIn: false)
        await songs.remember(found.tracks?.items ?? [])
        if offset == 0 { await anticipate(top: found.tracks?.items ?? []) }
        return found
    }

    func playlist(_ id: String) async throws -> PlaylistRef { try await ask("playlist", ["id": id], signedIn: false) }

    func playlistItems(_ id: String, offset: Int) async throws -> Paging<PlaylistItem> {
        let page: Paging<PlaylistItem> = try await ask("playlist_items", ["id": id, "offset": offset, "limit": 100], signedIn: false)
        await songs.remember(page.items.compactMap(\.track))
        if offset == 0 { await anticipate(top: page.items.compactMap(\.track)) }
        return page
    }

    /// Every song of a playlist, in order: what the play queue is made from.
    func playlistTracks(_ id: String) async throws -> [Track] {
        let all: [Track] = try await ask("playlist_tracks", ["id": id], signedIn: false)
        await songs.remember(all)
        return all
    }

    func album(_ id: String) async throws -> Album {
        let album: Album = try await ask("album", ["id": id], signedIn: false)
        await songs.remember(album.tracks.items)
        await anticipate(top: album.tracks.items)
        return album
    }

    /// An album arrives whole, so there's never a further page.
    func albumTracks(_ id: String, offset: Int) async throws -> Paging<Track> {
        try decoder.decode(Paging<Track>.self, from: Data(#"{"items":[]}"#.utf8))
    }

    func track(_ id: String) async throws -> Track {
        if let known = await songs[service.uri("track", id)] { return known }
        let track: Track = try await ask("track", ["id": id], signedIn: false)
        await songs.remember([track])
        return track
    }

    func artist(_ id: String) async throws -> Artist { try await ask("artist", ["id": id], signedIn: false) }
    func artistAlbums(_ id: String) async throws -> [AlbumRef] { try await ask("artist_albums", ["id": id], signedIn: false) }

    func artistSongs(_ id: String) async throws -> [Track] {
        let found: [Track] = try await ask("artist_songs", ["id": id], signedIn: false)
        await songs.remember(found)
        await anticipate(top: found)
        return found
    }

    /// YouTube Music lists an artist's best-known songs in one go.
    func extending(_ songs: PopularSongs, by artist: Artist) async throws -> PopularSongs {
        var songs = songs
        let found = songs.tracks.isEmpty ? try await artistSongs(artist.id) : []
        songs.add(found, pages: 1)
        return songs
    }

    // MARK: - Playlist edits (not built for YouTube Music yet)

    func playlistURIs(_ id: String) async throws -> [String] { try await playlistTracks(id).map(\.uri) }
    func addToPlaylist(_ id: String, uris: [String], position: Int?) async throws -> String { throw UnsupportedByService(service: service) }
    func removeFromPlaylist(_ id: String, uris: [String], snapshot: String?) async throws -> String { throw UnsupportedByService(service: service) }
    func reorderPlaylist(_ id: String, _ move: PlaylistMove, snapshot: String?) async throws -> String { throw UnsupportedByService(service: service) }
    func createPlaylist(named name: String) async throws -> PlaylistRef { throw UnsupportedByService(service: service) }

    // MARK: - Songs to play

    struct Download: Decodable, Sendable {
        let path: String
        let durationMs: Int
        let format: String?
        let kbps: Double?
    }

    /// Downloads a song's sound into `directory`. Timed with Premium, a
    /// 256 kbps song: 0.3-0.6 s when its address was looked up ahead
    /// (`anticipate`), 2.4-3.4 s when the lookup starts with the click.
    func fetch(_ id: String, into directory: URL) async throws -> Download {
        try await ask("fetch", ["id": id, "dir": directory.path], signedIn: false)
    }

    /// The helper looks the songs' addresses up while it answers, so this
    /// returns in a millisecond or two.
    func anticipate(_ uris: [String], pointed: Bool) async {
        let ids = uris.compactMap { service.id(in: $0, "track") }
        let wanted = await ahead.take(ids, pointed: pointed, downloadedTo: audio)
        guard !wanted.isEmpty else { return }
        let _: Empty? = try? await ask("resolve", ["ids": wanted, "dir": audio.path], signedIn: false)
    }

    /// A page opens with these songs: its first ones are the likeliest clicked.
    private func anticipate(top tracks: [Track]) async {
        let playable = tracks.lazy.filter { $0.isPlayable != false }.prefix(LookAhead.top)
        await anticipate(playable.map(\.uri), pointed: false)
    }

    // MARK: - Asking

    private struct Empty: Decodable {}

    /// `signedIn: false` for what YouTube Music answers to anyone; a saved
    /// sign-in is still sent first, so Premium and the library's flags apply.
    private func ask<T: Decodable>(_ operation: String, _ arguments: [String: Any] = [:], signedIn: Bool = true) async throws -> T {
        let body = arguments.isEmpty ? nil : try Self.json(arguments)
        do {
            try await restoreSignIn(required: signedIn)
            let answer = try await transport.call(operation, arguments: body)
            return try decoder.decode(T.self, from: answer)
        } catch let error as YouTubeError {
            if case .signInNeeded = error, signedIn, await session.cookies != nil { await session.reportExpired() }
            throw error
        }
    }

    /// A helper that has just started knows nothing of the sign-in.
    private func restoreSignIn(required: Bool) async throws {
        guard let cookies = await session.cookies else {
            if required { throw YouTubeError.signInNeeded(L10n.string("Sign in to YouTube Music first.")) }
            return
        }
        // The first request starts the helper; only then is its number known.
        if await transport.launches == 0 { _ = try? await transport.call("hello", arguments: nil) }
        let launch = await transport.launches
        guard await session.needsSignIn(for: launch) else { return }
        let body = try Self.json(["cookies": cookies.map(\.dictionary)])
        do {
            // A library loads with five requests at once: they share one sign-in.
            try await session.signingIn(launch: launch) { [transport] in
                _ = try await transport.call("sign_in", arguments: body)
            }
        } catch let error as YouTubeError {
            if case .signInNeeded = error { await session.reportExpired() }
            if required { throw error }
        }
    }

    private static func json(_ object: [String: Any]) throws -> Data {
        try JSONSerialization.data(withJSONObject: object)
    }

    /// The sign-in and which start of the helper has it.
    private actor Session {
        private let store: CredentialStore?
        private var loaded = false
        private var stored: [YouTubeCookie]?
        private var signedInLaunch: Int?
        private var restoring: (launch: Int, task: Task<Void, Error>)?
        private var expired: (@MainActor @Sendable () -> Void)?
        private(set) var signIn: SignIn?

        init(store: CredentialStore?, signIn: SignIn?) {
            self.store = store
            self.signIn = signIn
        }

        var cookies: [YouTubeCookie]? {
            if !loaded {
                loaded = true
                stored = store?.read(.youtubeCookies).flatMap { try? JSONDecoder().decode([YouTubeCookie].self, from: $0) }
            }
            return stored
        }

        func setSignIn(_ signIn: @escaping SignIn) { self.signIn = signIn }
        func setExpired(_ handler: @escaping @MainActor @Sendable () -> Void) { expired = handler }
        func needsSignIn(for launch: Int) -> Bool { signedInLaunch != launch }

        /// Runs `signIn` for this start of the helper, or waits for the one already running.
        func signingIn(launch: Int, _ signIn: @escaping @Sendable () async throws -> Void) async throws {
            if let restoring, restoring.launch == launch { return try await restoring.task.value }
            let task = Task { try await signIn() }
            restoring = (launch, task)
            defer { if restoring?.launch == launch { restoring = nil } }
            try await task.value
            signedInLaunch = launch
        }

        func keep(_ cookies: [YouTubeCookie], launch: Int) {
            loaded = true
            stored = cookies
            signedInLaunch = launch
            if let data = try? JSONEncoder().encode(cookies) { store?.write(data, account: .youtubeCookies) }
        }

        func forget() {
            loaded = true
            stored = nil
            signedInLaunch = nil
            store?.delete(.youtubeCookies)
        }

        func reportExpired() {
            guard let expired else { return }
            Task { @MainActor in expired() }
        }
    }
}

private extension YouTubeCookie {
    var dictionary: [String: Any] {
        ["name": name, "value": value, "domain": domain, "path": path, "expires": expires, "secure": secure]
    }
}

/// Which songs are worth telling the helper about ahead of a click.
actor LookAhead {
    /// How many of a page's first songs are looked up as it opens. Each lookup
    /// is three requests to YouTube, so not the whole page.
    static let top = 2
    /// The pointer has to rest on a row this long (after the 30 ms that light
    /// it): moving down a list lights a row every 50 ms or so, and the helper
    /// looks up one song a second.
    static let rest = Duration.milliseconds(120)
    /// The helper keeps an address up to four hours; within this long the same
    /// song isn't named to it again.
    static let again = Duration.seconds(600)

    private var named: [String: ContinuousClock.Instant] = [:]
    private var pointing = 0

    /// The songs of `ids` to name now: not downloaded and not named lately.
    /// For the pointer's row, none if it has moved on to another within `rest`.
    func take(_ ids: [String], pointed: Bool, downloadedTo directory: URL) async -> [String] {
        if pointed {
            pointing += 1
            let mine = pointing
            try? await Task.sleep(for: Self.rest)
            guard mine == pointing else { return [] }
        }
        let now = ContinuousClock.now
        let wanted = ids.filter { id in
            if let last = named[id], now - last < Self.again { return false }
            return !FileManager.default.fileExists(atPath: directory.appendingPathComponent("\(id).m4a").path)
        }
        if named.count > 1000 { named.removeAll() }
        for id in wanted { named[id] = now }
        return wanted
    }
}

/// The songs YouTube Music has listed lately, by address. A play request names
/// songs by address only, and asking YouTube for each one's title and cover
/// again would take about half a second a song.
actor ListedSongs {
    private var tracks: [String: Track] = [:]
    private var order: [String] = []
    /// About 1 KB a song.
    private static let capacity = 3000

    subscript(uri: String) -> Track? { tracks[uri] }

    func remember(_ found: [Track]) {
        for track in found where tracks.updateValue(track, forKey: track.uri) == nil {
            order.append(track.uri)
        }
        if order.count > Self.capacity {
            let extra = order.count - Self.capacity
            for uri in order.prefix(extra) { tracks[uri] = nil }
            order.removeFirst(extra)
        }
    }
}
