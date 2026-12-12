import Foundation

/// What the pages ask a music service for. Both services answer in the Web
/// API's shapes (`Models.swift`): Spotify's are its own, YouTube Music's are
/// put into them by Tint's helper.
protocol MusicCatalog: Sendable {
    var service: MusicService { get }

    // The account
    var isAuthorized: Bool { get async }
    func authorize() async throws
    func signOut() async
    func setAuthorizationExpiredHandler(_ handler: @escaping @MainActor @Sendable () -> Void) async

    // The library
    func me() async throws -> UserProfile
    func myPlaylists() async throws -> [PlaylistRef]
    func savedTracks(offset: Int) async throws -> Paging<SavedTrack>
    func savedTrackCount() async throws -> Int
    func savedAlbums() async throws -> [AlbumRef]
    func recentlyPlayed() async throws -> [PlayHistory]
    func topArtists() async throws -> [Artist]
    func topArtists(over range: TopRange, limit: Int) async throws -> [Artist]
    func topTracks(over range: TopRange, limit: Int) async throws -> [Track]
    func libraryContains(_ uris: [String]) async throws -> [String: Bool]
    func saveToLibrary(_ uris: [String]) async throws
    func removeFromLibrary(_ uris: [String]) async throws

    // The catalogue
    func search(_ text: String, offset: Int) async throws -> SearchResults
    func playlist(_ id: String) async throws -> PlaylistRef
    func playlistItems(_ id: String, offset: Int) async throws -> Paging<PlaylistItem>
    func album(_ id: String) async throws -> Album
    func albumTracks(_ id: String, offset: Int) async throws -> Paging<Track>
    func track(_ id: String) async throws -> Track
    func artist(_ id: String) async throws -> Artist
    func artistAlbums(_ id: String) async throws -> [AlbumRef]
    func extending(_ songs: PopularSongs, by artist: Artist) async throws -> PopularSongs

    /// Songs that may be played in a moment: the row the pointer rests on
    /// (`pointed`), the top of a page, the songs after the next one. Spotify's
    /// players need no warning. YouTube Music finds out where each song's sound
    /// is, which is most of what a click would otherwise wait for.
    func anticipate(_ uris: [String], pointed: Bool) async

    // Playlist edits
    func playlistURIs(_ id: String) async throws -> [String]
    func addToPlaylist(_ id: String, uris: [String], position: Int?) async throws -> String
    func removeFromPlaylist(_ id: String, uris: [String], snapshot: String?) async throws -> String
    func reorderPlaylist(_ id: String, _ move: PlaylistMove, snapshot: String?) async throws -> String
    func createPlaylist(named name: String) async throws -> PlaylistRef
}

extension MusicCatalog {
    func anticipate(_ uris: [String], pointed: Bool) async {}
    func search(_ text: String) async throws -> SearchResults { try await search(text, offset: 0) }
    func topArtists(over range: TopRange) async throws -> [Artist] { try await topArtists(over: range, limit: 50) }
    func topTracks(over range: TopRange) async throws -> [Track] { try await topTracks(over: range, limit: 50) }
    func addToPlaylist(_ id: String, uris: [String]) async throws -> String {
        try await addToPlaylist(id, uris: uris, position: nil)
    }
}

/// A request the service has no answer for, such as rankings on YouTube Music.
struct UnsupportedByService: LocalizedError {
    let service: MusicService
    var errorDescription: String? { L10n.string("\(service.name) doesn't offer this in Tint.") }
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
