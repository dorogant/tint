import Foundation
import os

/// Spotify Web API client, authorised with Tint's own client ID (Development Mode).
final class WebAPI: Sendable {
    enum Failure: LocalizedError {
        case http(status: Int, message: String)
        case rateLimited(retryAfter: Double)

        var status: Int? {
            if case let .http(status, _) = self { status } else { nil }
        }

        var errorDescription: String? {
            switch self {
            case let .http(status, message): "Spotify returned \(status): \(message)"
            case let .rateLimited(seconds):
                L10n.string("Spotify is rate-limiting requests; try again in \(Int(seconds)) s.")
            }
        }
    }

    let user: UserTokenProvider
    private let base = URL(string: "https://api.spotify.com/v1/")!
    private let tokens: any TokenProvider
    private let http: URLSession
    private let decoder: JSONDecoder
    private let log = Logger(subsystem: "com.antonchurchyn.floe", category: "webapi")

    init(user: UserTokenProvider, tokens: (any TokenProvider)? = nil, http: URLSession? = nil) {
        self.user = user
        self.tokens = tokens ?? user
        // API responses aren't worth caching; ephemeral sessions still keep 500 KB in memory.
        let config = URLSessionConfiguration.ephemeral
        config.urlCache = nil
        config.timeoutIntervalForRequest = 20
        self.http = http ?? URLSession(configuration: config)
        decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        decoder.dateDecodingStrategy = .custom { decoder in
            // `added_at` has whole seconds; accept fractional ones too.
            let text = try decoder.singleValueContainer().decode(String.self)
            if let date = try? Date(text, strategy: .iso8601) { return date }
            return try Date(text, strategy: Date.ISO8601FormatStyle(includingFractionalSeconds: true))
        }
    }

    /// `path` is relative to /v1/ or an absolute `next` URL from a paging object.
    func get<T: Decodable>(_ path: String, _ query: [String: String] = [:]) async throws -> T {
        let data = try await send("GET", path, query)
        return try decoder.decode(T.self, from: data)
    }

    @discardableResult
    func send(_ method: String, _ path: String, _ query: [String: String] = [:], body: Data? = nil) async throws -> Data {
        // A paging URL comes from the response. Validate its origin before
        // asking for an access token or attaching it to a request.
        let url = path.contains("://") ? URL(string: path) : base.appendingPathComponent(path)
        guard let url, var components = URLComponents(url: url, resolvingAgainstBaseURL: false),
              components.scheme?.lowercased() == "https", components.host?.lowercased() == base.host,
              components.port == nil || components.port == 443,
              components.user == nil, components.password == nil, components.path.hasPrefix(base.path)
        else { throw URLError(.badURL) }
        if !query.isEmpty {
            components.queryItems = (components.queryItems ?? [])
                + query.sorted { $0.key < $1.key }.map { URLQueryItem(name: $0.key, value: $0.value) }
        }
        guard let destination = components.url else { throw URLError(.badURL) }
        var request = URLRequest(url: destination)
        request.httpMethod = method
        request.httpBody = body
        if body != nil { request.setValue("application/json", forHTTPHeaderField: "Content-Type") }

        for attempt in 0..<3 {
            try Task.checkCancellation()
            request.setValue("Bearer \(try await tokens.accessToken())", forHTTPHeaderField: "Authorization")
            try Task.checkCancellation()
            let (data, response) = try await http.data(for: request)
            try Task.checkCancellation()
            let status = (response as? HTTPURLResponse)?.statusCode ?? 0
            switch status {
            case 200..<300:
                return data
            case 401 where attempt == 0:
                await tokens.invalidate()
            case 401:
                await user.reportAuthorizationExpired()
                throw TokenError.notAuthorized
            case 429:
                // Invalid or non-finite delays cannot safely be converted to
                // a Duration or the integer in the localized message.
                let retryAfter = (response as? HTTPURLResponse)?
                    .value(forHTTPHeaderField: "Retry-After").flatMap(Double.init)
                    .flatMap { $0 >= 0 && $0 < Double(Int.max) ? $0 : nil } ?? 2
                guard attempt < 2, retryAfter <= 15 else { throw Failure.rateLimited(retryAfter: retryAfter) }
                log.notice("429 on \(path, privacy: .private); retrying in \(retryAfter) s")
                try await Task.sleep(for: .seconds(retryAfter))
            default:
                throw Failure.http(status: status, message: Self.message(in: data))
            }
        }
        throw Failure.http(status: 401, message: "unauthorized")
    }

    private static func message(in data: Data) -> String {
        struct Body: Decodable { struct E: Decodable { let message: String? }; let error: E? }
        return (try? JSONDecoder().decode(Body.self, from: data))?.error?.message
            ?? String(decoding: data.prefix(200), as: UTF8.self)
    }
}

// MARK: - Endpoints

extension WebAPI {
    func me() async throws -> UserProfile { try await get("me") }

    func myPlaylists() async throws -> [PlaylistRef] {
        try await all("me/playlists", ["limit": "50"])
    }

    /// Playlist metadata. Spotify-made playlists 404 for Development Mode apps.
    func playlist(_ id: String) async throws -> PlaylistRef {
        try await get("playlists/\(id)", [
            "fields": "id,uri,name,description,images,owner(id,display_name),collaborative,snapshot_id,items(total),tracks(total)",
        ])
    }

    /// One page of playlist tracks. Development Mode only returns these for
    /// playlists the user owns or collaborates on.
    func playlistItems(_ id: String, offset: Int) async throws -> Paging<PlaylistItem> {
        try await get("playlists/\(id)/items", ["limit": "100", "offset": "\(offset)", "additional_types": "track"])
    }

    func savedTracks(offset: Int) async throws -> Paging<SavedTrack> {
        try await get("me/tracks", ["limit": "50", "offset": "\(offset)"])
    }

    /// Every saved album. Only the newest hundred used to be asked for, so a
    /// larger library showed without the rest; an album is ~1 KB here.
    func savedAlbums() async throws -> [AlbumRef] {
        let saved: [SavedAlbum] = try await all("me/albums", ["limit": "50"])
        return saved.map(\.album)
    }

    func recentlyPlayed() async throws -> [PlayHistory] {
        let page: Paging<PlayHistory> = try await get("me/player/recently-played", ["limit": "50"])
        return page.items
    }

    /// More than the shelf shows, so it stays full when the user hides some.
    func topArtists() async throws -> [Artist] {
        let page: Paging<Artist> = try await get("me/top/artists", ["limit": "30", "time_range": "short_term"])
        return page.items
    }

    /// The account's top artists over a stretch, as Spotify ranks them (scope `user-top-read`).
    func topArtists(over range: TopRange, limit: Int = 50) async throws -> [Artist] {
        let page: Paging<Artist> = try await get("me/top/artists", ["limit": "\(limit)", "time_range": range.rawValue])
        return page.items
    }

    /// The account's top songs over a stretch, as Spotify ranks them.
    func topTracks(over range: TopRange, limit: Int = 50) async throws -> [Track] {
        let page: Paging<Track> = try await get("me/top/tracks", ["limit": "\(limit)", "time_range": range.rawValue])
        return page.items
    }

    /// Development Mode caps `limit` at 10.
    func search(_ text: String, offset: Int = 0) async throws -> SearchResults {
        try await get("search", [
            "q": text, "type": "track,artist,album,playlist",
            "limit": "10", "offset": "\(offset)",
        ])
    }

    func album(_ id: String) async throws -> Album {
        try await get("albums/\(id)")
    }

    func albumTracks(_ id: String, offset: Int) async throws -> Paging<Track> {
        try await get("albums/\(id)/tracks", ["limit": "50", "offset": "\(offset)"])
    }

    func track(_ id: String) async throws -> Track {
        try await get("tracks/\(id)")
    }

    func artist(_ id: String) async throws -> Artist {
        try await get("artists/\(id)")
    }

    /// An artist's songs as search ranks them, which is roughly by popularity:
    /// the nearest thing to the top tracks Development Mode refuses (403).
    /// Asked for ten, search answers with about five of them, and its `next`
    /// and `total` claim there's nothing further when there is (checked
    /// 2026-11-27), so `PopularSongs` pages by offset until nothing new comes.
    /// Songs by namesakes are dropped.
    func songs(by artist: Artist, offset: Int) async throws -> [Track] {
        let name = artist.name.replacingOccurrences(of: "\"", with: " ")
        let found: SearchResults = try await get("search", [
            "q": "artist:\"\(name)\"", "type": "track",
            "limit": "\(PopularSongs.pageSize)", "offset": "\(offset)",
        ])
        return (found.tracks?.items ?? []).filter { track in
            track.artists.contains { $0.id == artist.id || ($0.id == nil && $0.name == artist.name) }
        }
    }

    /// The next songs for an artist's Popular list: two pages asked for together.
    func extending(_ songs: PopularSongs, by artist: Artist) async throws -> PopularSongs {
        async let first = self.songs(by: artist, offset: songs.nextOffset)
        async let second = self.songs(by: artist, offset: songs.nextOffset + PopularSongs.pageSize)
        var songs = songs
        songs.add(try await first + second, pages: 2)
        return songs
    }

    func artistAlbums(_ id: String) async throws -> [AlbumRef] {
        try await all("artists/\(id)/albums",
                      ["include_groups": "album,single", "limit": "10"], max: 30) // Dev Mode max is 10
    }

    // Library (2026 URI-based endpoints; at most 40 URIs per call).

    func libraryContains(_ uris: [String]) async throws -> [String: Bool] {
        var result: [String: Bool] = [:]
        for chunk in uris.chunked(into: 40) {
            let flags: [Bool] = try await get("me/library/contains", ["uris": chunk.joined(separator: ",")])
            for (uri, flag) in zip(chunk, flags) { result[uri] = flag }
        }
        return result
    }

    func saveToLibrary(_ uris: [String]) async throws {
        try await send("PUT", "me/library", ["uris": uris.joined(separator: ",")])
    }

    func removeFromLibrary(_ uris: [String]) async throws {
        try await send("DELETE", "me/library", ["uris": uris.joined(separator: ",")])
    }

    // Playlist editing (scopes `playlist-modify-public` and `playlist-modify-private`).
    // The `…/items` paths replaced `…/tracks` in February 2026; each answers
    // with the playlist's new `snapshot_id`.

    /// The songs of a playlist, in order, as URIs: what the Add-to-playlist
    /// sheet needs to tick the playlists that hold a song. Only playlists the
    /// user owns or collaborates on answer in Development Mode.
    func playlistURIs(_ id: String) async throws -> [String] {
        let items: [PlaylistItem] = try await all("playlists/\(id)/items", ["limit": "50", "additional_types": "track"])
        return items.compactMap { $0.track?.uri }
    }

    /// Appends songs (or inserts them at `position`), at most 100 per call.
    func addToPlaylist(_ id: String, uris: [String], position: Int? = nil) async throws -> String {
        var snapshot = ""
        for (index, chunk) in uris.chunked(into: 100).enumerated() {
            var body: [String: Any] = ["uris": chunk]
            if let position { body["position"] = position + index * 100 }
            snapshot = try await snapshotID(send("POST", "playlists/\(id)/items", body: json(body)))
        }
        return snapshot
    }

    /// Spotify drops every occurrence of each song.
    func removeFromPlaylist(_ id: String, uris: [String], snapshot: String?) async throws -> String {
        var current = snapshot
        for chunk in uris.chunked(into: 100) {
            var body: [String: Any] = ["items": chunk.map { ["uri": $0] }]
            if let current { body["snapshot_id"] = current }
            current = try await snapshotID(send("DELETE", "playlists/\(id)/items", body: json(body)))
        }
        return current ?? ""
    }

    /// Moves `move.rangeLength` songs from `move.rangeStart` to before `move.insertBefore`.
    func reorderPlaylist(_ id: String, _ move: PlaylistMove, snapshot: String?) async throws -> String {
        var body: [String: Any] = ["range_start": move.rangeStart, "insert_before": move.insertBefore,
                                   "range_length": move.rangeLength]
        if let snapshot { body["snapshot_id"] = snapshot }
        return try await snapshotID(send("PUT", "playlists/\(id)/items", body: json(body)))
    }

    /// A new private playlist owned by the user (`POST me/playlists` since February 2026).
    func createPlaylist(named name: String) async throws -> PlaylistRef {
        let data = try await send("POST", "me/playlists", body: json(["name": name, "public": false]))
        return try decoder.decode(PlaylistRef.self, from: data)
    }

    /// How many songs are in Liked Songs, for the sheet's Liked Songs row.
    func savedTrackCount() async throws -> Int {
        let page: Paging<SavedTrack> = try await get("me/tracks", ["limit": "1"])
        return page.total ?? page.items.count
    }

    private func json(_ object: [String: Any]) throws -> Data {
        try JSONSerialization.data(withJSONObject: object, options: [.sortedKeys])
    }

    private func snapshotID(_ data: Data) -> String {
        struct Answer: Decodable { let snapshotId: String? }
        return (try? decoder.decode(Answer.self, from: data))?.snapshotId ?? ""
    }

    /// Every page, or pages until `max` items. The first page's `total` says
    /// which offsets remain, so those are asked for together (a few at a time):
    /// 300 playlists cost two round trips instead of six.
    private func all<T: Decodable & Sendable>(_ path: String, _ query: [String: String], max: Int = .max) async throws -> [T] {
        let first: Paging<T> = try await get(path, query)
        guard first.next != nil, first.items.count < max else { return first.items }
        guard let limit = query["limit"].flatMap(Int.init), limit > 0, let total = first.total else {
            return try await following(first, max: max)
        }
        var offsets = stride(from: limit, to: Swift.min(total, max), by: limit).makeIterator()
        var pages: [Int: [T]] = [:]
        try await withThrowingTaskGroup(of: (Int, [T]).self) { group in
            func ask(_ offset: Int) {
                group.addTask {
                    let page: Paging<T> = try await self.get(path, query.merging(["offset": "\(offset)"]) { $1 })
                    return (offset, page.items)
                }
            }
            for _ in 0..<Self.pagesAtOnce { if let offset = offsets.next() { ask(offset) } }
            while let (offset, items) = try await group.next() {
                pages[offset] = items
                if let offset = offsets.next() { ask(offset) }
            }
        }
        return pages.keys.sorted().reduce(into: first.items) { $0 += pages[$1]! }
    }

    /// Requests in flight for one list; Spotify rate-limits bursts.
    private static let pagesAtOnce = 4

    /// Follows `next` links one by one, for lists that don't say their size.
    private func following<T: Decodable & Sendable>(_ first: Paging<T>, max: Int) async throws -> [T] {
        var page = first
        var items = page.items
        var visited = Set<String>()
        while let next = page.next, items.count < max {
            guard visited.insert(next).inserted else { throw URLError(.badServerResponse) }
            page = try await get(next)
            items += page.items
        }
        return items
    }
}

/// The stretches Spotify ranks an account's top artists and songs over: about
/// the last four weeks, about the last six months, and about a year.
enum TopRange: String, CaseIterable, Identifiable, Sendable {
    case weeks = "short_term", months = "medium_term", year = "long_term"
    var id: Self { self }
}

/// An artist's best-known songs, gathered from search a few pages at a time.
struct PopularSongs: Sendable {
    /// Development Mode's largest search page.
    static let pageSize = 10
    /// The list stops here: further down, search's ranking is mostly noise.
    static let most = 50

    private(set) var tracks: [Track] = []
    private(set) var nextOffset = 0
    /// False once a load brought nothing new, or the list is full.
    private(set) var hasMore = true
    private var names: Set<String> = []

    /// Appends what's new. The same song from an album and from its deluxe
    /// edition has two URIs, so a name counts once.
    mutating func add(_ found: [Track], pages: Int) {
        let before = tracks.count
        for track in found where tracks.count < Self.most && names.insert(track.name.lowercased()).inserted {
            tracks.append(track)
        }
        nextOffset += pages * Self.pageSize
        hasMore = tracks.count > before && tracks.count < Self.most
    }
}

extension Array {
    func chunked(into size: Int) -> [[Element]] {
        stride(from: 0, to: count, by: size).map { Array(self[$0..<Swift.min($0 + size, count)]) }
    }
}
