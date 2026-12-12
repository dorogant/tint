import Foundation
import Synchronization

// Playlist editing without a window or network: the recency order and its
// file, the Add-to-playlist sheet's staged changes, the reorder index math,
// the snapshot-keyed contents cache, and the bodies the edit endpoints send.
// Every playlist, song and ID here is invented.

// Disconnect deletes persisted login data in production. Never link the real
// store or browser consent flow into a test that switches accounts.
protocol TokenProvider: Sendable {
    func accessToken() async throws -> String
    func invalidate() async
}
enum TokenError: Error { case notAuthorized }
actor UserTokenProvider: TokenProvider {
    var isAuthorized = true
    var hasPlaylistEditing: Bool { isAuthorized }
    func setAuthorizationExpiredHandler(_ handler: @escaping @MainActor @Sendable () -> Void) {}
    func reportAuthorizationExpired() {}
    func authorize(playlistEditing: Bool = false) async throws { isAuthorized = true }
    func signOut() { isAuthorized = false }
    func accessToken() async throws -> String { "synthetic-test-token" }
    func invalidate() async {}
}

/// Records each request with its body and answers with a fixed JSON body.
private final class EditStub: URLProtocol, @unchecked Sendable {
    private struct Fixture {
        var requests: [URLRequest] = []
        var answer = Data()
        var status = 200
        var includeSharedPlaylist = false
        var hold = false
        var pending: [ObjectIdentifier: @Sendable () -> Void] = [:]
    }
    private static let fixture = Mutex(Fixture())

    static func reset(answer: String = #"{"snapshot_id":"snap-new"}"#, status: Int = 200,
                      hold: Bool = false, includeSharedPlaylist: Bool = false) {
        fixture.withLock {
            $0.requests = []
            $0.answer = Data(answer.utf8)
            $0.status = status
            $0.hold = hold
            $0.includeSharedPlaylist = includeSharedPlaylist
        }
    }

    static func captured() -> [URLRequest] { fixture.withLock { $0.requests } }

    static func waitForRequests(_ count: Int) async throws {
        for _ in 0..<400 {
            if captured().count == count { return }
            try await Task.sleep(for: .milliseconds(5))
        }
        preconditionFailure("Expected \(count) fixture requests, got \(captured().count)")
    }

    static func releaseReplies() {
        let replies = fixture.withLock {
            let replies = $0.pending
            $0.pending = [:]
            return replies
        }
        for reply in replies.values { reply() }
    }

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func startLoading() {
        var captured = request
        if captured.httpBody == nil, let stream = captured.httpBodyStream {
            stream.open()
            var data = Data(), bytes = [UInt8](repeating: 0, count: 4096)
            while stream.hasBytesAvailable {
                let count = stream.read(&bytes, maxLength: bytes.count)
                if count <= 0 { break }
                data.append(contentsOf: bytes.prefix(count))
            }
            stream.close()
            captured.httpBody = data
        }
        let immediate = Self.fixture.withLock { fixture -> (@Sendable () -> Void)? in
            fixture.requests.append(captured)
            let status = fixture.status
            let answer: Data
            if fixture.includeSharedPlaylist, request.httpMethod == "GET", request.url?.path == "/v1/me/playlists" {
                answer = Data(#"{"items":[{"id":"p1","uri":"spotify:playlist:p1","name":"Shared","owner":{"id":"owner"},"collaborative":true,"snapshot_id":"fresh","items":{"total":3}}]}"#.utf8)
            } else {
                answer = fixture.answer
            }
            let reply: @Sendable () -> Void = { [self] in
                let response = HTTPURLResponse(url: request.url!, statusCode: status, httpVersion: nil, headerFields: [:])!
                client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
                client?.urlProtocol(self, didLoad: answer)
                client?.urlProtocolDidFinishLoading(self)
            }
            guard fixture.hold else { return reply }
            fixture.pending[ObjectIdentifier(self)] = reply
            return nil
        }
        immediate?()
    }
    override func stopLoading() {
        Self.fixture.withLock { $0.pending[ObjectIdentifier(self)] = nil }
    }
}

private func playlist(_ id: String, owner: String = "owner-a", snapshot: String? = nil) -> PlaylistRef {
    var json: [String: Any] = ["id": id, "uri": "spotify:playlist:\(id)", "name": "Playlist \(id)",
                               "owner": ["id": owner], "collaborative": false, "items": ["total": 3]]
    if let snapshot { json["snapshot_id"] = snapshot }
    let decoder = JSONDecoder()
    decoder.keyDecodingStrategy = .convertFromSnakeCase
    return try! decoder.decode(PlaylistRef.self, from: JSONSerialization.data(withJSONObject: json))
}

private func body(_ request: URLRequest) -> [String: Any] {
    (try? JSONSerialization.jsonObject(with: request.httpBody ?? Data())) as? [String: Any] ?? [:]
}

@main
struct LibraryEditTests {
    static func main() async throws {
        recencyOrder()
        try recencyFile()
        staging()
        reorderMath()
        contentsCache()
        newPlaylistNames()
        try decoding()
        try await editRequests()
        try await overlappingRefreshes()
        try await accountChanges()
        print("PASS: library editing: recency order and file, staged changes, reorder math, snapshot cache, names, decoding, edit requests")
    }

    static func recencyOrder() {
        let lists = ["a", "b", "c", "d", "e", "f"].map { playlist($0) }
        let now = Date(timeIntervalSince1970: 2_000_000_000)
        // No dates: the API's order.
        precondition(PlaylistOrder.recent(lists, dates: [:]).map(\.id) == ["a", "b", "c", "d", "e", "f"])
        // Dated ones first, newest first; the rest after, in API order.
        let dates = ["e": now, "c": now.addingTimeInterval(-60), "f": now.addingTimeInterval(-3600)]
        precondition(PlaylistOrder.recent(lists, dates: dates).map(\.id) == ["e", "c", "f", "a", "b", "d"])
        // Pins on top in pin order, whatever their dates; a pin no longer listed is skipped.
        precondition(PlaylistOrder.recent(lists, pinned: ["d", "gone", "e"], dates: dates).map(\.id)
                     == ["d", "e", "c", "f", "a", "b"])
        // Equal dates keep the API's order.
        let tie = ["b": now, "a": now, "f": now]
        precondition(PlaylistOrder.recent(lists, dates: tie).map(\.id) == ["a", "b", "f", "c", "d", "e"])
        // Dates for playlists not in the list are ignored.
        precondition(PlaylistOrder.recent(lists, dates: ["zzz": now]).map(\.id) == ["a", "b", "c", "d", "e", "f"])
        precondition(PlaylistOrder.playlistID(of: "spotify:playlist:abc") == "abc")
        precondition(PlaylistOrder.playlistID(of: "spotify:album:abc") == nil)
        precondition(PlaylistOrder.playlistID(of: "spotify:playlist:") == nil)
        precondition(PlaylistOrder.playlistID(of: nil) == nil)
        print("PASS: playlists by recency: pins first, newest dated next, undated in API order, stable ties")
    }

    static func recencyFile() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("tint-recency-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        let file = folder.appendingPathComponent("Floe/playlist-recency.json")
        var recency = PlaylistRecency(file: file)
        precondition(recency.dates.isEmpty)
        let early = Date(timeIntervalSince1970: 1_900_000_000), late = early.addingTimeInterval(500)
        precondition(recency.note("p1", at: early))
        precondition(recency.note("p1", at: late))
        precondition(!recency.note("p1", at: early), "an older date doesn't replace a newer one")
        precondition(!recency.note("p1", at: late), "the same date is no change")
        precondition(recency.note("p2", at: early))
        recency.save()
        let reread = PlaylistRecency(file: file)
        precondition(reread.dates == ["p1": late, "p2": early], "\(reread.dates)")
        // A damaged file starts empty rather than failing.
        try Data("not json".utf8).write(to: file)
        precondition(PlaylistRecency(file: file).dates.isEmpty)
        // Without a file, memory only.
        var memory = PlaylistRecency(file: nil)
        memory.note("p3", at: late)
        memory.save()
        precondition(memory.dates == ["p3": late])
        print("PASS: recency file: keeps the latest date per playlist, survives a reread, shrugs off damage")
    }

    static func staging() {
        let liked = PlaylistStaging.liked
        var staged = PlaylistStaging(saved: [liked, "p1"])
        precondition(!staged.hasChanges && staged.adds.isEmpty && staged.removes.isEmpty)
        precondition(staged.isTicked(liked) && staged.isTicked("p1") && !staged.isTicked("p2"))
        staged.toggle("p2")
        staged.toggle(liked)
        precondition(staged.adds == ["p2"] && staged.removes == [liked] && staged.hasChanges)
        // Ticking back is no change at all: Done goes away again.
        staged.toggle("p2")
        staged.toggle(liked)
        precondition(!staged.hasChanges)
        // Sections don't move while ticking.
        staged.toggle("p3")
        precondition(!staged.isSavedIn("p3") && staged.isSavedIn("p1"))
        // Contents arriving late: a playlist found to hold the song ticks and moves to "Saved in"…
        staged.learned("p4", contains: true)
        precondition(staged.isTicked("p4") && staged.isSavedIn("p4") && !staged.removes.contains("p4"))
        // …one that doesn't changes nothing, and a tick already placed stays.
        staged.learned("p3", contains: false)
        precondition(staged.adds == ["p3"])
        // A playlist ticked by hand then found to hold the song: no add is sent.
        staged.learned("p3", contains: true)
        precondition(staged.adds.isEmpty && staged.isTicked("p3"))
        // A new playlist made from the sheet is settled, not a pending add.
        staged.settled("p5", contains: true)
        precondition(staged.isTicked("p5") && !staged.adds.contains("p5") && !staged.hasChanges)
        staged.toggle("p1")
        precondition(staged.removes == ["p1"])
        print("PASS: Add-to-playlist staging: adds, removes, Done only with changes, late contents, new playlists")
    }

    static func reorderMath() {
        // Spotify's own examples: the first item to the end, and the last to the front.
        precondition(PlaylistMove.dragging(from: 0, toGap: 10, count: 10) == PlaylistMove(rangeStart: 0, insertBefore: 10))
        precondition(PlaylistMove.dragging(from: 9, toGap: 0, count: 10) == PlaylistMove(rangeStart: 9, insertBefore: 0))
        // Dropping a row onto either edge of itself moves nothing.
        precondition(PlaylistMove.dragging(from: 3, toGap: 3, count: 10) == nil)
        precondition(PlaylistMove.dragging(from: 3, toGap: 4, count: 10) == nil)
        precondition(PlaylistMove.dragging(from: 3, toGap: 11, count: 10) == nil)
        precondition(PlaylistMove.dragging(from: 10, toGap: 0, count: 10) == nil)
        var items = ["a", "b", "c", "d", "e"]
        PlaylistMove(rangeStart: 1, insertBefore: 4).apply(to: &items)
        precondition(items == ["a", "c", "d", "b", "e"], "\(items)")
        PlaylistMove(rangeStart: 4, insertBefore: 0).apply(to: &items)
        precondition(items == ["e", "a", "c", "d", "b"], "\(items)")
        // Every move on a small list: the local copy lands where the gap said,
        // agrees with Spotify's definition, and the inverse puts it back.
        let start = Array(0..<7)
        for from in start.indices {
            for gap in 0...start.count {
                guard let move = PlaylistMove.dragging(from: from, toGap: gap, count: start.count) else {
                    precondition(gap == from || gap == from + 1)
                    continue
                }
                var moved = start
                move.apply(to: &moved)
                // Spotify: the item lands before the item that was at insert_before.
                var expected = start
                let item = expected.remove(at: from)
                expected.insert(item, at: gap > from ? gap - 1 : gap)
                precondition(moved == expected, "move \(from) → gap \(gap): \(moved) vs \(expected)")
                precondition(moved[move.destination] == from)
                var back = moved
                move.inverse.apply(to: &back)
                precondition(back == start, "inverse of \(from) → \(gap): \(back)")
            }
        }
        // Ranges longer than one.
        var range = Array(0..<6)
        let block = PlaylistMove(rangeStart: 1, insertBefore: 5, rangeLength: 2)
        block.apply(to: &range)
        precondition(range == [0, 3, 4, 1, 2, 5], "\(range)")
        block.inverse.apply(to: &range)
        precondition(range == Array(0..<6))
        print("PASS: reorder math: range_start / insert_before for every drag on a list, applied and undone")
    }

    static func contentsCache() {
        var cache = PlaylistContentsCache()
        cache.store("p1", PlaylistContents(snapshotID: "s1", uris: ["t:a", "t:b", "t:a"]))
        cache.store("p2", PlaylistContents(snapshotID: "x1", uris: ["t:c"]))
        precondition(cache.fresh("p1", snapshot: "s1") != nil)
        precondition(cache.fresh("p1", snapshot: "s2") == nil, "a new snapshot means the songs must be read again")
        precondition(cache.fresh("p1", snapshot: nil) == nil)
        precondition(cache.fresh("nope", snapshot: "s1") == nil)
        precondition(cache.playlists(containing: "t:a") == ["p1"] && cache.playlists(containing: "t:c") == ["p2"])
        precondition(cache.allURIs == ["t:a", "t:b", "t:c"])
        // Edits move the copy along to the snapshot Spotify answered with.
        cache.added(["t:d"], to: "p1", from: "s1", to: "s2")
        precondition(cache.fresh("p1", snapshot: "s2")?.uris == ["t:a", "t:b", "t:a", "t:d"])
        cache.added(["t:e"], to: "p1", at: 1, from: "s2", to: "s3")
        precondition(cache.entries["p1"]?.uris == ["t:a", "t:e", "t:b", "t:a", "t:d"])
        // Remove by URI drops every occurrence.
        cache.removed(["t:a"], from: "p1", from: "s3", to: "s4")
        precondition(cache.fresh("p1", snapshot: "s4")?.uris == ["t:e", "t:b", "t:d"])
        cache.moved(PlaylistMove(rangeStart: 0, insertBefore: 3), in: "p1", from: "s4", to: "s5")
        precondition(cache.fresh("p1", snapshot: "s5")?.uris == ["t:b", "t:d", "t:e"])
        // An edit made on a version the cache didn't have: the copy is dropped, not patched.
        cache.added(["t:z"], to: "p2", from: "x0", to: "x9")
        precondition(cache.entries["p2"] == nil && !cache.contains("t:c", in: "p2"))
        precondition(cache.allURIs == ["t:b", "t:d", "t:e"])
        // Edits to playlists never read leave nothing behind.
        cache.removed(["t:b"], from: "p9", from: nil, to: "y1")
        precondition(cache.entries["p9"] == nil)
        cache.clear()
        precondition(cache.entries.isEmpty)
        print("PASS: contents cache: per snapshot, moved along by edits, dropped when the version is unknown")
    }

    static func newPlaylistNames() {
        precondition(NewPlaylistName.make(songTitle: "  Paper Lanterns ", existing: []) == "Paper Lanterns")
        precondition(NewPlaylistName.make(songTitle: nil, existing: ["One", "Two"]) == NewPlaylistName.numbered(3))
        precondition(NewPlaylistName.make(songTitle: "", existing: [NewPlaylistName.numbered(1)]) == NewPlaylistName.numbered(2))
        let taken = [NewPlaylistName.numbered(2), "Other"]
        precondition(NewPlaylistName.make(songTitle: nil, existing: taken) == NewPlaylistName.numbered(3))
        precondition(NewPlaylistName.numbered(4).contains("4"))
        print("PASS: new playlist names: the song's title, else the next free \"My Playlist #n\"")
    }

    static func decoding() throws {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        decoder.dateDecodingStrategy = .custom { decoder in
            let text = try decoder.singleValueContainer().decode(String.self)
            if let date = try? Date(text, strategy: .iso8601) { return date }
            return try Date(text, strategy: Date.ISO8601FormatStyle(includingFractionalSeconds: true))
        }
        precondition(playlist("p", snapshot: "MTIz").snapshotID == "MTIz")
        precondition(playlist("p").snapshotID == nil)
        let history = #"""
        {"track": {"id": "t1", "uri": "spotify:track:t1", "name": "Invented Song", "duration_ms": 1000, "artists": []},
         "context": {"type": "playlist", "uri": "spotify:playlist:p7"}, "played_at": "2026-11-02T08:15:30.250Z"}
        """#
        let play = try decoder.decode(PlayHistory.self, from: Data(history.utf8))
        precondition(play.playedAt == Date(timeIntervalSince1970: 1_793_607_330.25), "\(String(describing: play.playedAt))")
        precondition(PlaylistOrder.playlistID(of: play.context?.uri) == "p7")
        print("PASS: decoding: a playlist's snapshot_id, a recent play's played_at")
    }

    @MainActor static func overlappingRefreshes() async throws {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [EditStub.self]
        let api = WebAPI(user: UserTokenProvider(), http: URLSession(configuration: config))
        let library = LibraryModel(api: api, recencyFile: nil)
        EditStub.reset(answer: #"{"id":"old-account","items":[]}"#, hold: true)
        let old = Task { await library.refresh() }
        try await EditStub.waitForRequests(5)
        EditStub.reset(answer: #"{"id":"current-account","items":[]}"#)
        await library.refresh()
        EditStub.releaseReplies()
        await old.value
        precondition(library.profile?.id == "current-account" && library.loadError == nil)
        print("PASS: an older refresh cannot overwrite the current library")
    }

    @MainActor static func accountChanges() async throws {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [EditStub.self]
        let api = WebAPI(user: UserTokenProvider(), http: URLSession(configuration: config))
        let stats = StatsModel(defaults: TestDefaults.make())
        let library = LibraryModel(api: api, recencyFile: nil, onAccountReset: stats.clearRankings)
        let uri = "spotify:track:local"
        let history = ListeningHistory(file: nil)
        await history.record(Play(uri: uri, name: "Local", artists: [], artistURIs: [], album: nil,
                                  cover: nil, durationMs: 120_000, playedAt: Date(), listenedSeconds: 42))
        await stats.load(history)

        EditStub.reset(answer: #"{"id":"first","items":[]}"#, includeSharedPlaylist: true)
        await library.start()
        precondition(library.profile?.id == "first" && library.playlist("p1")?.itemCount == 3)
        await stats.loadRanking(.weeks, api: api)
        EditStub.reset(status: 403)
        await stats.loadRanking(.months, api: api)
        precondition(stats.rankings[.weeks] != nil && stats.rankingErrors[.months] != nil)

        // Hold both the ranking and writes until the next account owns the
        // same playlist. A stale rollback is just as wrong as a stale success.
        EditStub.reset(answer: #"{"items":[],"snapshot_id":"stale"}"#, hold: true)
        let ranking = Task { await stats.loadRanking(.year, api: api) }
        let add = Task { await library.add(Array(repeating: uri, count: 101), to: "p1") }
        let move = Task { await library.move(PlaylistMove(rangeStart: 0, insertBefore: 2), in: "p1") }
        let remove = Task { await library.remove([uri], from: "p1", removedCount: 1) }
        var staged = PlaylistStaging(saved: [])
        staged.toggle(PlaylistStaging.liked)
        staged.toggle("p1")
        let apply = Task { await library.apply(staged, for: uri) }
        try await EditStub.waitForRequests(6)
        precondition(library.isLiked(uri) == true && library.playlist("p1")?.itemCount == 103)
        EditStub.reset(answer: #"{"id":"new","uri":"spotify:playlist:new","name":"Old","owner":{"id":"first"}}"#, hold: true)
        let create = Task { await library.createPlaylist(with: uri, songTitle: "Old") }
        try await EditStub.waitForRequests(1)
        await library.disconnect()
        precondition(stats.rankings.isEmpty && stats.rankingErrors.isEmpty && stats.loadingRanges.isEmpty)
        precondition(library.isLiked(uri) == nil && library.playlists.isEmpty && library.notice == nil)
        EditStub.reset(answer: #"{"id":"second","items":[]}"#, includeSharedPlaylist: true)
        await library.connect()
        precondition(library.profile?.id == "second")
        precondition(EditStub.captured().allSatisfy { $0.httpMethod == "GET" })
        library.markLiked([uri])
        let revision = library.contentsRevision
        EditStub.reset(answer: #"{"items":[{"id":"b","uri":"spotify:track:b","name":"B","duration_ms":120000,"artists":[]}]}"#)
        await stats.loadRanking(.year, api: api)
        EditStub.releaseReplies()
        await ranking.value
        let outcomes = await (add.value, move.value, remove.value, create.value, apply.value)
        precondition(!outcomes.0 && !outcomes.1 && !outcomes.2 && outcomes.3 == nil && outcomes.4 == nil)
        precondition(EditStub.captured().count == 2 && EditStub.captured().allSatisfy { $0.httpMethod == "GET" })
        precondition(stats.rankings[.year]?.tracks.first?.id == "b" && stats.rankingErrors.isEmpty)
        precondition(stats.summary?[.all].seconds == 42)
        let plays = await history.plays()
        precondition(plays.map(\.uri) == [uri])
        precondition(library.isLiked(uri) == true && library.likedRevision == 0 && library.notice == nil)
        precondition(library.contentsRevision == revision && library.contents.entries.isEmpty)
        precondition(library.playlists.count == 1 && library.playlist("p1")?.itemCount == 3 && library.snapshot(of: "p1") == "fresh")

        // A refusal in the *current* account must still roll back and explain itself.
        EditStub.reset(status: 403)
        await library.toggleLike(uri)
        precondition(library.isLiked(uri) == true && library.notice?.isError == true)
        EditStub.reset()
        let added = await library.add([uri], to: "p1")
        precondition(added && library.playlist("p1")?.itemCount == 4 && library.snapshot(of: "p1") == "snap-new")
        print("PASS: account changes stop playlist and like writes, discard Spotify rankings and retain Mac history")
    }

    static func editRequests() async throws {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [EditStub.self]
        let api = WebAPI(user: UserTokenProvider(), http: URLSession(configuration: config))
        for url in ["https://outside.invalid/v1/me", "https://api.spotify.com:444/v1/me", "https://[broken"] {
            EditStub.reset()
            do {
                try await api.send("GET", url)
                preconditionFailure("an invalid page must be refused")
            } catch let error as URLError { precondition(error.code == .badURL) }
            precondition(EditStub.captured().isEmpty)
        }
        EditStub.reset(answer: #"{"items":[],"next":"https://api.spotify.com/v1/me/playlists?offset=50"}"#)
        do {
            _ = try await api.myPlaylists()
            preconditionFailure("a repeated page must not be followed indefinitely")
        } catch let error as URLError { precondition(error.code == .badServerResponse) }
        precondition(EditStub.captured().count == 2)
        print("PASS: paging validates the origin and stops repeated links")

        EditStub.reset()
        let added = try await api.addToPlaylist("p1", uris: ["spotify:track:a", "spotify:track:b"])
        var request = EditStub.captured()[0]
        precondition(added == "snap-new")
        precondition(request.httpMethod == "POST" && request.url?.path == "/v1/playlists/p1/items")
        precondition(body(request)["uris"] as? [String] == ["spotify:track:a", "spotify:track:b"])
        precondition(body(request)["position"] == nil, "appending sends no position")

        // More than 100 songs go in pages of 100, each inserted after the last.
        EditStub.reset()
        let many = (0..<230).map { "spotify:track:\($0)" }
        _ = try await api.addToPlaylist("p1", uris: many, position: 5)
        let pages = EditStub.captured()
        precondition(pages.count == 3)
        precondition(pages.map { (body($0)["uris"] as? [String])?.count } == [100, 100, 30])
        precondition(pages.map { body($0)["position"] as? Int } == [5, 105, 205])

        EditStub.reset()
        _ = try await api.removeFromPlaylist("p1", uris: ["spotify:track:a"], snapshot: "snap-old")
        request = EditStub.captured()[0]
        precondition(request.httpMethod == "DELETE" && request.url?.path == "/v1/playlists/p1/items")
        precondition((body(request)["items"] as? [[String: String]]) == [["uri": "spotify:track:a"]],
                     "the 2026 body names the list `items`")
        precondition(body(request)["snapshot_id"] as? String == "snap-old")
        precondition(body(request)["tracks"] == nil)

        EditStub.reset()
        let reordered = try await api.reorderPlaylist("p1", PlaylistMove(rangeStart: 2, insertBefore: 7), snapshot: "snap-old")
        request = EditStub.captured()[0]
        precondition(reordered == "snap-new")
        precondition(request.httpMethod == "PUT" && request.url?.path == "/v1/playlists/p1/items")
        precondition(body(request)["range_start"] as? Int == 2 && body(request)["insert_before"] as? Int == 7
                     && body(request)["range_length"] as? Int == 1 && body(request)["snapshot_id"] as? String == "snap-old")
        precondition(body(request)["uris"] == nil, "a reorder never replaces the songs")

        EditStub.reset(answer: #"{"id": "new1", "uri": "spotify:playlist:new1", "name": "Paper Lanterns", "owner": {"id": "owner-a"}, "collaborative": false, "snapshot_id": "n0", "items": {"total": 0}}"#,
                       status: 201)
        let created = try await api.createPlaylist(named: "Paper Lanterns")
        request = EditStub.captured()[0]
        precondition(request.httpMethod == "POST" && request.url?.path == "/v1/me/playlists")
        precondition(body(request)["name"] as? String == "Paper Lanterns" && body(request)["public"] as? Bool == false)
        precondition(created.id == "new1" && created.snapshotID == "n0" && created.itemCount == 0)

        // A refusal surfaces as the HTTP failure, for the notice.
        EditStub.reset(answer: #"{"error": {"status": 403, "message": "Insufficient client scope"}}"#, status: 403)
        do {
            _ = try await api.removeFromPlaylist("p1", uris: ["spotify:track:a"], snapshot: nil)
            preconditionFailure("a 403 must throw")
        } catch let failure as WebAPI.Failure {
            precondition(failure.status == 403)
        }
        precondition(body(EditStub.captured()[0])["snapshot_id"] == nil)
        print("PASS: edit requests: add (paged, positioned), remove by items[], reorder, create, refusal")
    }
}
