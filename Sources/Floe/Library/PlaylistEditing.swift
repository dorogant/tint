import Foundation

// The parts of playlist editing that are plain arithmetic on lists: the
// recency order, the Add-to-playlist sheet's staged changes, the index math of
// a reorder and the in-memory cache of which songs each playlist holds. Kept
// apart from the models and views so `scripts/test-library.sh` can check them
// without a window or a network.

// MARK: - Recency

/// Spotify's "Recents" order for the sidebar: pinned playlists first, in pin
/// order; then playlists by their latest date, newest first; then the ones
/// without a date, in the order the Web API listed them.
enum PlaylistOrder {
    static func recent(_ playlists: [PlaylistRef], pinned: [String] = [], dates: [String: Date]) -> [PlaylistRef] {
        let byID = Dictionary(playlists.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        let pinnedSet = Set(pinned)
        let top = pinned.compactMap { byID[$0] }
        // Enumerated so equal dates keep the API's order: a stable sort.
        let rest = playlists.enumerated().filter { !pinnedSet.contains($0.element.id) }
        let dated = rest.filter { dates[$0.element.id] != nil }.sorted { a, b in
            let (da, db) = (dates[a.element.id]!, dates[b.element.id]!)
            return da != db ? da > db : a.offset < b.offset
        }
        let undated = rest.filter { dates[$0.element.id] == nil }
        return top + (dated + undated).map(\.element)
    }

    /// The playlist a context URI names, if it names one.
    static func playlistID(of contextURI: String?) -> String? {
        guard let contextURI, let id = MusicService(uri: contextURI).id(in: contextURI, "playlist") else { return nil }
        return id.isEmpty ? nil : id
    }
}

/// When each playlist was last played from in Tint, added to through Tint, or
/// named as a context by `me/player/recently-played`: one date per playlist,
/// the latest. A small JSON file in Application Support (not the Keychain, not
/// UserDefaults, which the tests mustn't touch); without a file, memory only.
struct PlaylistRecency: Sendable {
    private(set) var dates: [String: Date] = [:]
    let file: URL?

    static var defaultFile: URL? { defaultFile(for: .spotify) }

    /// One file per service; Spotify's keeps the name it had before there were two.
    static func defaultFile(for service: MusicService) -> URL? {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first?
            .appendingPathComponent(service == .spotify ? "Floe/playlist-recency.json" : "Floe/playlist-recency-\(service.scheme).json")
    }

    init(file: URL?) {
        self.file = file
        if let file, let data = try? Data(contentsOf: file),
           let stored = try? JSONDecoder.recency.decode([String: Date].self, from: data) {
            dates = stored
        }
    }

    /// Keeps the later date. True when something changed, so the caller re-sorts
    /// and writes only then.
    @discardableResult
    mutating func note(_ id: String, at date: Date) -> Bool {
        if let known = dates[id], known >= date { return false }
        dates[id] = date
        return true
    }

    /// Writes the file. A few hundred bytes, so atomically and in place.
    func save() {
        guard let file else { return }
        try? FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        if let data = try? JSONEncoder.recency.encode(dates) { try? data.write(to: file, options: .atomic) }
    }
}

private extension JSONDecoder {
    static var recency: JSONDecoder {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return decoder
    }
}

private extension JSONEncoder {
    static var recency: JSONEncoder {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        encoder.outputFormatting = .sortedKeys
        return encoder
    }
}

// MARK: - The Add-to-playlist sheet's staged changes

/// What the sheet's ticks say, against what was true when it opened. Ticking
/// only stages; Done sends `adds` and `removes`. Liked Songs is one more target,
/// `PlaylistStaging.liked`.
struct PlaylistStaging: Equatable, Sendable {
    static let liked = "liked-songs"

    /// Targets that held the song when the sheet opened, or when their
    /// contents arrived after it opened.
    private(set) var initial: Set<String>
    private(set) var ticked: Set<String>

    init(saved: Set<String>) {
        initial = saved
        ticked = saved
    }

    func isTicked(_ id: String) -> Bool { ticked.contains(id) }
    /// "Saved in" holds what held the song before the sheet changed anything;
    /// a row doesn't move between sections while it's being ticked.
    func isSavedIn(_ id: String) -> Bool { initial.contains(id) }

    mutating func toggle(_ id: String) {
        if !ticked.insert(id).inserted { ticked.remove(id) }
    }

    /// A playlist's contents arrived after the sheet opened. A tick the user
    /// already placed on it stays.
    mutating func learned(_ id: String, contains: Bool) {
        guard contains, initial.insert(id).inserted else { return }
        ticked.insert(id)
    }

    /// A target that now holds the song for real (a new playlist, a change
    /// already sent): ticked, and no longer a change to send.
    mutating func settled(_ id: String, contains: Bool) {
        if contains { initial.insert(id); ticked.insert(id) } else { initial.remove(id); ticked.remove(id) }
    }

    var adds: Set<String> { ticked.subtracting(initial) }
    var removes: Set<String> { initial.subtracting(ticked) }
    var hasChanges: Bool { initial != ticked }
}

// MARK: - Reordering

/// Spotify's reorder request moves `range_length` items starting at
/// `range_start` to sit before the item that was at `insert_before`, both
/// counted in the playlist as it was before the move.
struct PlaylistMove: Equatable, Sendable {
    let rangeStart: Int
    let insertBefore: Int
    var rangeLength = 1

    /// A row dragged from `index` to the gap above row `gap` (0…count, where
    /// count is the gap below the last row). Nil when the row would land where
    /// it already is.
    static func dragging(from index: Int, toGap gap: Int, count: Int) -> PlaylistMove? {
        guard index >= 0, index < count, gap >= 0, gap <= count, gap != index, gap != index + 1 else { return nil }
        return PlaylistMove(rangeStart: index, insertBefore: gap)
    }

    /// Where the moved range starts once the move is made.
    var destination: Int { insertBefore > rangeStart ? insertBefore - rangeLength : insertBefore }

    /// The same move made on a local copy.
    func apply<T>(to items: inout [T]) {
        guard rangeStart >= 0, rangeLength > 0, rangeStart + rangeLength <= items.count,
              insertBefore >= 0, insertBefore <= items.count,
              insertBefore < rangeStart || insertBefore > rangeStart + rangeLength else { return }
        let moved = Array(items[rangeStart..<rangeStart + rangeLength])
        items.removeSubrange(rangeStart..<rangeStart + rangeLength)
        items.insert(contentsOf: moved, at: destination)
    }

    /// Undoes `apply`, to put a list back when Spotify refuses the move.
    var inverse: PlaylistMove {
        let start = destination
        return PlaylistMove(rangeStart: start,
                            insertBefore: insertBefore > rangeStart ? rangeStart : rangeStart + rangeLength,
                            rangeLength: rangeLength)
    }
}

// MARK: - Which songs each playlist holds

/// The songs of one playlist at one version.
struct PlaylistContents: Equatable, Sendable {
    var snapshotID: String
    var uris: [String]
}

/// In memory only, keyed by playlist and good for as long as the playlist's
/// `snapshot_id` is the one it was read at: Spotify changes the snapshot with
/// every edit, so an unchanged snapshot means unchanged songs. Local edits move
/// the cached copy along to the snapshot their answer names.
struct PlaylistContentsCache: Sendable {
    private(set) var entries: [String: PlaylistContents] = [:]

    /// The cached songs, if they are for this snapshot.
    func fresh(_ id: String, snapshot: String?) -> PlaylistContents? {
        guard let entry = entries[id], let snapshot, entry.snapshotID == snapshot else { return nil }
        return entry
    }

    func contains(_ uri: String, in id: String) -> Bool {
        entries[id]?.uris.contains(uri) ?? false
    }

    /// Playlists known to hold the song.
    func playlists(containing uri: String) -> Set<String> {
        Set(entries.filter { $0.value.uris.contains(uri) }.keys)
    }

    /// Every song in every cached playlist, for the save buttons.
    var allURIs: Set<String> {
        entries.values.reduce(into: Set<String>()) { $0.formUnion($1.uris) }
    }

    mutating func store(_ id: String, _ contents: PlaylistContents) { entries[id] = contents }
    mutating func forget(_ id: String) { entries[id] = nil }
    mutating func clear() { entries = [:] }

    /// Songs appended (or inserted at `position`). Only a copy that was current
    /// before the edit is kept; anything else is dropped and read again later.
    mutating func added(_ uris: [String], to id: String, at position: Int? = nil, from old: String?, to new: String) {
        guard var entry = entries[id], old == nil || entry.snapshotID == old else { entries[id] = nil; return }
        let index = min(max(position ?? entry.uris.count, 0), entry.uris.count)
        entry.uris.insert(contentsOf: uris, at: index)
        entry.snapshotID = new
        entries[id] = entry
    }

    /// Spotify's remove-by-URI drops every occurrence of the song.
    mutating func removed(_ uris: Set<String>, from id: String, from old: String?, to new: String) {
        guard var entry = entries[id], old == nil || entry.snapshotID == old else { entries[id] = nil; return }
        entry.uris.removeAll { uris.contains($0) }
        entry.snapshotID = new
        entries[id] = entry
    }

    mutating func moved(_ move: PlaylistMove, in id: String, from old: String?, to new: String) {
        guard var entry = entries[id], old == nil || entry.snapshotID == old else { entries[id] = nil; return }
        move.apply(to: &entry.uris)
        entry.snapshotID = new
        entries[id] = entry
    }
}

/// A name for a playlist made from the sheet: the song's title, as Spotify
/// does, or "My Playlist #n" without one.
enum NewPlaylistName {
    static func make(songTitle: String?, existing: [String]) -> String {
        if let title = songTitle?.trimmingCharacters(in: .whitespacesAndNewlines), !title.isEmpty { return title }
        let taken = Set(existing)
        var number = existing.count + 1
        while taken.contains(numbered(number)) { number += 1 }
        return numbered(number)
    }

    static func numbered(_ number: Int) -> String { L10n.string("My Playlist #\(number)") }
}
