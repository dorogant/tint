import Foundation

// Playlist editing without a window or network: the recency order and its
// file, the Add-to-playlist sheet's staged changes, the reorder index math,
// the snapshot-keyed contents cache, and the bodies the edit endpoints send.
// Every playlist, song and ID here is invented.

private struct TestTokens: TokenProvider {
    func accessToken() async throws -> String { "synthetic-test-token" }
    func invalidate() async {}
}

/// Records each request with its body and answers with a fixed JSON body.
private final class EditStub: URLProtocol, @unchecked Sendable {
    static let lock = NSLock()
    nonisolated(unsafe) static var requests: [URLRequest] = []
    nonisolated(unsafe) static var answer = Data(#"{"snapshot_id":"snap-new"}"#.utf8)
    nonisolated(unsafe) static var status = 200

    static func reset(answer: String = #"{"snapshot_id":"snap-new"}"#, status: Int = 200) {
        lock.lock(); defer { lock.unlock() }
        requests = []
        self.answer = Data(answer.utf8)
        self.status = status
    }

    static func captured() -> [URLRequest] { lock.lock(); defer { lock.unlock() }; return requests }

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
        Self.lock.lock()
        Self.requests.append(captured)
        let (answer, status) = (Self.answer, Self.status)
        Self.lock.unlock()
        let response = HTTPURLResponse(url: request.url!, statusCode: status, httpVersion: nil, headerFields: [:])!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: answer)
        client?.urlProtocolDidFinishLoading(self)
    }
    override func stopLoading() {}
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

    static func editRequests() async throws {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [EditStub.self]
        let api = WebAPI(user: UserTokenProvider(), tokens: TestTokens(), http: URLSession(configuration: config))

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
