import AVFoundation
import Foundation
import Synchronization

/// YouTube Music without YouTube: the helper's answers (shaped by its own
/// Python from recorded ones) decoded into Tint's models, the catalog's
/// sign-in handling over a scripted transport, the play queue's order, and
/// the player's ring, decoder and audio graph rendered offline from tone files.
@main
@MainActor
struct YouTubeTests {
    static var checks = 0

    static func main() async {
        let shaped = URL(fileURLWithPath: CommandLine.arguments[1])
        shapeChecks(shaped)
        await catalogChecks(shaped)
        queueChecks()
        ringChecks()
        ringThreadChecks()
        playerChecks()
        print("PASS: \(checks) YouTube Music checks (shaped answers, sign-in, queue, ring, threads, gapless player)")
    }

    // MARK: - The helper's answers as Tint's models

    static let decoder: JSONDecoder = {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        return decoder
    }()

    static func load<T: Decodable>(_ type: T.Type, _ name: String, from folder: URL) -> T {
        do {
            return try decoder.decode(T.self, from: Data(contentsOf: folder.appendingPathComponent(name + ".json")))
        } catch { fail("\(name).json must decode as \(T.self): \(error)") }
    }

    static func shapeChecks(_ folder: URL) {
        let found = load(SearchResults.self, "search", from: folder)
        let songs = found.tracks?.items ?? []
        check(songs.count == 4, "search must list the songs found (\(songs.count))")
        for song in songs {
            check(song.uri == "ytmusic:track:\(song.id ?? "")" && song.isCatalogTrack, "a song's address must be YouTube Music's (\(song.uri))")
            check(song.durationMs > 30_000 && !song.artists.isEmpty && !song.name.isEmpty, "\(song.name) must have a length and an artist")
            check(song.artists.allSatisfy { $0.uri == $0.id.map { "ytmusic:artist:\($0)" } }, "\(song.name)'s artists must have addresses")
            let sizes = (song.album?.images ?? []).compactMap(\.width)
            check(sizes == sizes.sorted() && sizes.last == 1200, "\(song.name)'s covers must run up to 1200 px (\(sizes))")
            check(TrackInfo(song).coverURL?.absoluteString.contains("=w1200-h1200") == true, "Now Playing must get the large cover")
            check(song.album?.images?.best(forPixels: 80).map { $0.absoluteString.contains("=w120-h120") } == true, "a row must get a small cover")
        }
        check(songs[0].album?.name == "Random Access Memories" && songs[0].album?.uri.hasPrefix("ytmusic:album:MPREb_") == true,
              "a song must name its album (\(songs[0].album?.name ?? "nil"))")
        check((found.artists?.items.count ?? 0) >= 1 && found.artists?.items.first?.name == "Daft Punk", "search must list artists, the top result among them")
        check((found.albums?.items.count ?? 0) == 2 && found.albums?.items.first?.year == "2013", "search must list albums with their year")
        check((found.playlists?.items.count ?? 0) >= 1 && found.playlists?.items.allSatisfy { !$0.id.hasPrefix("VL") && $0.uri == "ytmusic:playlist:\($0.id)" } == true,
              "search must list playlists by their own ids")

        let album = load(Album.self, "album", from: folder)
        check(album.tracks.items.count == 13 && album.totalTracks == 13 && album.tracks.next == nil, "an album must arrive whole (\(album.tracks.items.count) songs)")
        check(album.tracks.items.map(\.trackNumber) == Array(1...13), "an album's songs must be numbered")
        check(album.tracks.items.allSatisfy { $0.album?.id == album.id && $0.album?.images?.isEmpty == false },
              "an album's songs must carry the album and its cover (the page lists them without one)")
        check(album.albumType == "album" && album.artists.first?.name == "Daft Punk" && album.ref.year == "2013", "an album must say what it is")

        let artist = load(Artist.self, "artist", from: folder)
        check(artist.uri == "ytmusic:artist:\(artist.id)" && artist.name == "Daft Punk" && artist.images?.isEmpty == false, "an artist must have a name and a picture")
        let popular = load([Track].self, "artist_songs", from: folder)
        check(popular.count == 3 && popular.allSatisfy { $0.album?.name.isEmpty == false }, "an artist's songs must name their albums")
        let discography = load([AlbumRef].self, "artist_albums", from: folder)
        check(discography.count == 6 && Set(discography.map(\.id)).count == 6, "an artist's albums and singles must be listed once each")
        check(discography.filter { $0.albumType == "single" }.count == 3 && discography.allSatisfy { $0.artists?.first?.name == "Daft Punk" },
              "singles must be told from albums, and both name the artist")

        let playlist = load(PlaylistRef.self, "playlist", from: folder)
        check(playlist.id == "PLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI" && playlist.itemCount == 182 && playlist.owner.displayName == "Music",
              "a playlist must have its id, size and author")
        let items = load(Paging<PlaylistItem>.self, "playlist_items", from: folder)
        check(items.items.count == 3 && items.next == "more" && items.total == 5 && items.offset == 0, "a playlist must page (\(items.items.count) of \(items.total ?? 0))")
        let videos = items.items.compactMap(\.track)
        check(videos.count == 3 && videos.allSatisfy { $0.album?.id == "" && $0.album?.images?.isEmpty == false },
              "a video with no album must still have its picture, on an album with nothing to open")
        let rest = load(Paging<PlaylistItem>.self, "playlist_items_rest", from: folder)
        check(rest.items.count == 2 && rest.next == nil && rest.offset == 3, "a playlist's last page must say it is the last")

        let profile = load(UserProfile.self, "profile", from: folder)
        check(profile.id == "me" && profile.displayName == "Test Listener" && profile.images?.count == 1, "the account must have a name and a picture")
    }

    // MARK: - The catalog over a scripted helper

    /// Answers from files, and remembers what was asked.
    final class Script: YouTubeTransport, Sendable {
        private struct State {
            var asked: [String] = []
            var launches = 1
            var refused: Set<String> = []
            var named: [[String]] = []
        }
        private let folder: URL
        private let state = Mutex(State())

        init(folder: URL) { self.folder = folder }

        var asked: [String] { state.withLock { $0.asked } }
        var launches: Int { state.withLock { $0.launches } }
        func restart() { state.withLock { $0.launches += 1 } }
        func refuse(_ operation: String) { state.withLock { _ = $0.refused.insert(operation) } }
        func clear() { state.withLock { $0.asked = [] } }
        /// The songs named ahead of a click, a list per request. Kept apart from
        /// `asked`: pages name their first songs as a side effect.
        var named: [[String]] { state.withLock { $0.named } }

        func call(_ operation: String, arguments: Data?) async throws -> Data {
            if operation == "resolve" {
                let ids = (try JSONSerialization.jsonObject(with: arguments ?? Data()) as? [String: Any])?["ids"] as? [String] ?? []
                state.withLock { $0.named.append(ids) }
                return Data("{}".utf8)
            }
            let refused = state.withLock { state in
                state.asked.append(operation)
                return state.refused.contains(operation)
            }
            if refused { throw YouTubeError.signInNeeded("refused") }
            // Long enough for requests made at once to overlap it.
            if operation == "sign_in" { try? await Task.sleep(for: .milliseconds(20)) }
            switch operation {
            case "sign_in", "profile": return try Data(contentsOf: folder.appendingPathComponent("profile.json"))
            case "search": return try Data(contentsOf: folder.appendingPathComponent("search.json"))
            case "artist_songs": return try Data(contentsOf: folder.appendingPathComponent("artist_songs.json"))
            case "playlists": return Data("[]".utf8)
            case "liked_state":
                let ids = (try JSONSerialization.jsonObject(with: arguments ?? Data()) as? [String: Any])?["ids"] as? [String] ?? []
                return try JSONSerialization.data(withJSONObject: Dictionary(uniqueKeysWithValues: ids.map { ($0, $0 == "liked") }))
            default: return Data("{}".utf8)
            }
        }
    }

    static func catalogChecks(_ folder: URL) async {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent("floe-youtube-\(getpid())")
        defer { try? FileManager.default.removeItem(at: directory) }
        let store = CredentialStore(directory: directory, legacy: .init(read: { _ in nil }, delete: { _ in }))
        let script = Script(folder: folder)
        let audio = directory.appendingPathComponent("audio")
        try? FileManager.default.createDirectory(at: audio, withIntermediateDirectories: true)
        let catalog = YouTubeCatalog(transport: script, store: store, audio: audio)

        // Signed out: what anyone may ask works, the library doesn't, and nothing is sent to sign in.
        check(await !catalog.isAuthorized, "a fresh catalog must be signed out")
        let found = try? await catalog.search("daft punk")
        check(found?.tracks?.items.count == 4, "search must work without a sign-in")
        await expectSignInNeeded("the library must need a sign-in") { _ = try await catalog.myPlaylists() }
        check(script.asked == ["search"], "nothing but the search may have been asked (\(script.asked))")

        // Songs that may be clicked are named to the helper, which looks their addresses up.
        let listed = (found?.tracks?.items ?? []).compactMap(\.id)
        check(script.named == [Array(listed.prefix(2))], "a page must name its first two songs (\(script.named))")
        _ = try? await catalog.search("daft punk")
        check(script.named.count == 1, "songs named a moment ago must not be named again")
        await catalog.anticipate(["ytmusic:track:\(listed[0])", "spotify:track:abc", "ytmusic:track:\(listed[2])", "ytmusic:album:xyz"], pointed: false)
        check(script.named.last == [listed[2]], "only YouTube Music's songs not yet named go to the helper (\(script.named))")
        FileManager.default.createFile(atPath: audio.appendingPathComponent("here.m4a").path, contents: Data())
        await catalog.anticipate(["ytmusic:track:here"], pointed: false)
        check(script.named.count == 2, "a downloaded song needs no address")
        // The pointer crossing rows names one song, and only once it has rested.
        let began = ContinuousClock.now
        async let crossed: Void = catalog.anticipate(["ytmusic:track:row1"], pointed: true)
        async let rested: Void = catalog.anticipate(["ytmusic:track:row2"], pointed: true)
        _ = await (crossed, rested)
        check(script.named.count == 3 && script.named.last?.count == 1 && ContinuousClock.now - began >= LookAhead.rest,
              "of two rows pointed at in a row, one is named, after the pointer rested (\(script.named))")

        // A song listed once is known by its address, without asking again.
        script.clear()
        let known = try? await catalog.track(found?.tracks?.items.first?.id ?? "")
        check(known?.name == found?.tracks?.items.first?.name, "a listed song must be remembered")
        check(script.asked.isEmpty, "a remembered song must not be asked for again")

        // Cookies without YouTube's sign-in cookie are turned down before the helper sees them.
        let stray = YouTubeCookie(name: "PREF", value: "x", domain: ".youtube.com", path: "/", expires: 0, secure: true)
        await expectSignInNeeded("cookies with no sign-in must be refused") { try await catalog.signIn(with: [stray]) }
        let kept = await catalog.isAuthorized
        check(script.asked.isEmpty && !kept, "refused cookies must not reach the helper or be kept")

        let good = stray, key = YouTubeCookie(name: YouTubeCookie.signInName, value: "secret", domain: ".youtube.com", path: "/", expires: 2_000_000_000, secure: true)
        do { try await catalog.signIn(with: [good, key]) } catch { fail("good cookies must sign in: \(error)") }
        check(await catalog.isAuthorized && script.asked == ["sign_in"], "signing in must ask the helper once")
        _ = try? await catalog.myPlaylists()
        _ = try? await catalog.me()
        check(script.asked == ["sign_in", "playlists", "profile"], "a signed-in helper must not be signed in again (\(script.asked))")

        // A helper that started afresh has to be told the sign-in again, once.
        script.restart()
        script.clear()
        _ = try? await catalog.myPlaylists()
        _ = try? await catalog.myPlaylists()
        check(script.asked == ["sign_in", "playlists", "playlists"], "a restarted helper must get the sign-in first (\(script.asked))")

        // A library loads with several requests at once: they share one sign-in.
        script.restart()
        script.clear()
        await withTaskGroup(of: Void.self) { group in
            for _ in 0..<5 { group.addTask { _ = try? await catalog.myPlaylists() } }
        }
        check(script.asked.filter { $0 == "sign_in" }.count == 1 && script.asked.filter { $0 == "playlists" }.count == 5,
              "requests at once must share one sign-in (\(script.asked))")

        // The sign-in is kept: another catalog on the same store starts signed in and tells its helper.
        let later = Script(folder: folder)
        let reopened = YouTubeCatalog(transport: later, store: store)
        check(await reopened.isAuthorized, "the sign-in must survive a relaunch")
        _ = try? await reopened.search("x")
        check(later.asked == ["sign_in", "search"], "a saved sign-in must go to the helper before a search (\(later.asked))")

        let flags = try? await catalog.libraryContains(["ytmusic:track:liked", "ytmusic:track:other", "spotify:track:zzz"])
        check(flags == ["ytmusic:track:liked": true, "ytmusic:track:other": false], "liked songs must be answered by address, Spotify's left out (\(String(describing: flags)))")

        var popular = PopularSongs()
        popular = (try? await catalog.extending(popular, by: Artist(id: "a", uri: "ytmusic:artist:a", name: "A", images: nil, genres: nil))) ?? popular
        check(popular.tracks.count == 3 && popular.hasMore, "an artist's songs must arrive in one go")
        script.clear()
        popular = (try? await catalog.extending(popular, by: Artist(id: "a", uri: "ytmusic:artist:a", name: "A", images: nil, genres: nil))) ?? popular
        check(!popular.hasMore && popular.tracks.count == 3 && script.asked.isEmpty, "asking for more must end the list without another request")

        do {
            _ = try await catalog.createPlaylist(named: "x")
            fail("editing playlists isn't built for YouTube Music")
        } catch { check(error is UnsupportedByService, "an edit must say YouTube Music doesn't offer it (\(error))") }

        // YouTube turning the saved sign-in down is reported once to whoever shows it.
        let expired = Mutex(0)
        await catalog.setAuthorizationExpiredHandler { expired.withLock { $0 += 1 } }
        script.refuse("playlists")
        await expectSignInNeeded("a refused request must fail") { _ = try await catalog.myPlaylists() }
        try? await Task.sleep(for: .milliseconds(50))
        check(expired.withLock { $0 } == 1, "an expired sign-in must be reported")

        await catalog.signOut()
        check(await !catalog.isAuthorized && store.read(.youtubeCookies) == nil, "signing out must forget the cookies")
        check(script.asked.last == "sign_out", "signing out must tell the helper")
    }

    static func expectSignInNeeded(_ message: String, _ work: () async throws -> Void) async {
        do {
            try await work()
            fail(message)
        } catch let error as YouTubeError {
            if case .signInNeeded = error { checks += 1 } else { fail("\(message) (\(error))") }
        } catch { fail("\(message) (\(error))") }
    }

    // MARK: - The queue

    static func song(_ name: String) -> Track {
        Track(id: name, uri: "ytmusic:track:\(name)", name: name, durationMs: 1000, explicit: false, artists: [],
              album: nil, trackNumber: nil, discNumber: nil, isLocal: false, isPlayable: true)
    }

    static func queueChecks() {
        var random = SystemRandomNumberGenerator()
        let names = ["a", "b", "c", "d", "e"]
        check(PlayQueue(tracks: [], start: 0, using: &random) == nil, "an empty list makes no queue")
        guard var queue = PlayQueue(tracks: names.map(song), start: 1, using: &random) else { fail("five songs must make a queue") }
        check(queue.current.name == "b" && queue.upcoming.map(\.name) == ["c", "d", "e"] && queue.hasPrevious, "a queue must start at the chosen song")
        check(queue.upcoming(2).map(\.name) == ["c", "d"] && queue.upcoming(9).count == 3, "the next few songs must be listed without the rest")
        check(queue.advance(manual: false) && queue.current.name == "c", "a song that ends must hand over to the next")
        check(queue.goBack() && queue.goBack() && queue.current.name == "a" && !queue.hasPrevious && !queue.goBack(), "going back must stop at the first song")

        queue.jump(to: 4)
        check(queue.current.name == "e" && queue.following(manual: true) == nil && !queue.advance(manual: false) && queue.current.name == "e",
              "the list must end at its last song")
        queue.repeatMode = .context
        check(queue.following(manual: false) == 0 && queue.advance(manual: false) && queue.current.name == "a" && queue.hasPrevious,
              "a repeated list must start over")
        check(queue.goBack() && queue.current.name == "e", "going back from the first song of a repeated list must reach the last")
        queue.repeatMode = .track
        check(queue.following(manual: false) == 4 && queue.advance(manual: false) && queue.current.name == "e", "Repeat One must play the song again when it ends")
        check(queue.following(manual: true) == 0 && queue.advance(manual: true) && queue.current.name == "a", "a skip under Repeat One must still move on")
        queue.repeatMode = .off

        queue.jump(to: 2)
        queue.setShuffle(true, using: &random)
        check(queue.current.name == "c" && queue.position == 0 && Set(queue.upcoming.map(\.name)) == ["a", "b", "d", "e"],
              "shuffle must keep the song playing first and every other song once after it")
        queue.advance(manual: true)
        let playing = queue.current.name
        queue.setShuffle(false, using: &random)
        check(queue.current.name == playing && queue.order == Array(0..<5), "shuffle off must restore the list at the song playing")

        queue.jump(to: 0)
        queue.addNext(song("x"))
        check(queue.upcoming.map(\.name) == ["x", "b", "c", "d", "e"] && queue.tracks.count == 6, "a queued song must play next")
        queue.advance(manual: false)
        check(queue.current.name == "x" && queue.currentIndex == 5, "the queued song must keep its place in the list of songs")

        // Shuffled from the start, the chosen song still plays first.
        let shuffled = PlayQueue(tracks: names.map(song), start: 3, shuffled: true, using: &random)
        check(shuffled?.current.name == "d" && shuffled?.upcoming.count == 4, "a shuffled start must begin with the chosen song")
    }

    // MARK: - The ring

    static func ringChecks() {
        let ring = PlaybackRing()
        var ramp = [Float](repeating: 0, count: 3000)
        var outLeft = [Float](repeating: 0, count: 4096), outRight = outLeft
        var next: Float = 0
        func write(_ frames: Int) {
            for i in 0..<frames { ramp[i] = next; next += 1 }
            ring.write(left: ramp, right: ramp, frames: frames)
        }
        check(ring.free == PlaybackRing.capacity && ring.read(left: &outLeft, right: &outRight, frames: 512) == 0, "an empty ring must give nothing")
        write(3000)
        check(ring.read(left: &outLeft, right: &outRight, frames: 1000) == 1000 && outLeft[0] == 0 && outRight[999] == 999, "the ring must give back what was written, in order")
        check(ring.framesPlayed == 1000 && ring.framesWritten == 3000 && ring.free == PlaybackRing.capacity - 2000, "the ring must count what was played")
        // A seek: what waits is dropped, and the reader goes on with what is written after.
        ring.discard()
        check(ring.framesPlayed == 3000, "after a discard the listener is at what comes next")
        check(ring.free == PlaybackRing.capacity - 2000, "the dropped frames stay the reader's until it lets go of them")
        write(500)
        check(ring.read(left: &outLeft, right: &outRight, frames: 512) == 500 && outLeft[0] == 3000 && ring.free == PlaybackRing.capacity,
              "after a discard the reader must skip to the new sound (\(outLeft[0]))")
        // Round the end of the storage many times.
        var expected: Float = 3500
        for _ in 0..<60 {
            write(2999)
            var read = 0
            while read < 2999 {
                let count = ring.read(left: &outLeft, right: &outRight, frames: 777)
                for i in 0..<count where outLeft[i] != expected + Float(i) || outRight[i] != outLeft[i] { fail("the ring lost its place at \(expected + Float(i))") }
                expected += Float(count)
                read += count
            }
        }
        checks += 1
    }

    /// A writer and a reader on their own threads: every frame must arrive once, in order.
    static func ringThreadChecks() {
        let ring = PlaybackRing()
        let total = 3_000_000
        let done = DispatchSemaphore(value: 0)
        let wrong = Atomic<Int>(0)
        Thread.detachNewThread {
            var chunk = [Float](repeating: 0, count: 2048)
            var next = 0
            while next < total {
                let count = min(chunk.count, total - next, ring.free)
                guard count > 0 else { continue }
                // Whole numbers a Float holds exactly; the count wraps, the order doesn't.
                for i in 0..<count { chunk[i] = Float((next + i) % 1_000_000) }
                ring.write(left: chunk, right: chunk, frames: count)
                next += count
            }
        }
        Thread.detachNewThread {
            var left = [Float](repeating: 0, count: 512), right = left
            var next = 0
            while next < total {
                let count = ring.read(left: &left, right: &right, frames: 512)
                for i in 0..<count where left[i] != Float((next + i) % 1_000_000) || right[i] != left[i] { wrong.add(1, ordering: .relaxed) }
                next += count
            }
            done.signal()
        }
        check(done.wait(timeout: .now() + 30) == .success, "the threads must finish")
        check(wrong.load(ordering: .relaxed) == 0, "no frame may be lost or repeated between the threads (\(wrong.load(ordering: .relaxed)) wrong)")
    }

    // MARK: - The player, rendered offline

    static let rate = 44_100.0

    /// A stereo tone in a file the decoder reads, as a downloaded song would be.
    static func toneFile(_ frequency: Double, seconds: Double, in folder: URL) -> URL {
        let url = folder.appendingPathComponent("\(Int(frequency)).caf")
        let format = AVAudioFormat(standardFormatWithSampleRate: rate, channels: 2)!
        let frames = AVAudioFrameCount(seconds * rate)
        let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: frames)!
        buffer.frameLength = frames
        for i in 0..<Int(frames) {
            let sample = Float(0.5 * sin(2 * .pi * frequency * Double(i) / rate))
            buffer.floatChannelData![0][i] = sample
            buffer.floatChannelData![1][i] = sample
        }
        do {
            let file = try AVAudioFile(forWriting: url, settings: format.settings)
            try file.write(from: buffer)
        } catch { fail("a tone file must be written: \(error)") }
        return url
    }

    /// The real graph and decoder, with this in place of the output device and the decoder's clock.
    @MainActor final class Rig {
        let events = EventLog()
        let decoder: SongDecoder
        let engine = AVAudioEngine()
        let playing = PlayFlag()
        let unit: AVAudioUnitEQ
        private let buffer: AVAudioPCMBuffer
        /// Every frame that came out, silence included.
        private(set) var heard: [Float] = []

        init() {
            let events = events
            decoder = SongDecoder { event in events.list.withLock { $0.append(event) } }
            pushed.store(0, ordering: .relaxed)
            unit = SongOutput.build(engine, ring: decoder.ring, playing: playing, sampleRate: rate, analysis: countPush)
            let format = AVAudioFormat(standardFormatWithSampleRate: rate, channels: 2)!
            do {
                try engine.enableManualRenderingMode(.offline, format: format, maximumFrameCount: 512)
                try engine.start()
            } catch { fail("the song graph must start offline: \(error)") }
            buffer = AVAudioPCMBuffer(pcmFormat: engine.manualRenderingFormat, frameCapacity: 512)!
            playing.value.store(true, ordering: .relaxed)
        }

        /// Renders `seconds`, topping the ring up as the decoder's clock would.
        func render(_ seconds: Double) {
            for block in 0..<Int((seconds * rate / 512).rounded()) {
                if block % 8 == 0 { decoder.fill() }
                do {
                    guard try engine.renderOffline(512, to: buffer) == .success else { fail("the graph must render") }
                } catch { fail("the graph must render: \(error)") }
                heard += UnsafeBufferPointer(start: buffer.floatChannelData![0], count: Int(buffer.frameLength))
            }
        }

        var seen: [SongDecoder.Event] { events.list.withLock { $0 } }

        /// The pitch between two moments of what was heard, from its zero crossings.
        func pitch(from start: Double, to end: Double) -> Double {
            let slice = heard[Int(start * rate)..<Int(end * rate)]
            var crossings = 0
            var last: Float = 0
            for sample in slice {
                if last <= 0, sample > 0 { crossings += 1 }
                if sample != 0 { last = sample }
            }
            return Double(crossings) / (end - start)
        }

        /// The longest run of silence between two moments, in frames.
        func longestSilence(from start: Double, to end: Double) -> Int {
            var longest = 0, run = 0
            for sample in heard[Int(start * rate)..<Int(end * rate)] {
                run = abs(sample) < 1e-4 ? run + 1 : 0
                longest = max(longest, run)
            }
            return longest
        }
    }

    static func playerChecks() {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("floe-youtube-tones-\(getpid())")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let low = toneFile(440, seconds: 0.75, in: folder), high = toneFile(880, seconds: 0.75, in: folder)
        var flat = Equalizer()
        flat.isOn = false

        // Two songs in a row: the second must follow the first with no gap.
        do {
            let rig = Rig()
            SongOutput.apply(flat, to: rig.unit, sampleRate: rate)
            guard (try? rig.decoder.start(low, token: 1, atMs: 0)) == rate else { fail("a song must start at its own rate") }
            rig.decoder.queueNext((high, 2))
            check(rig.decoder.position.map { $0.token == 1 && $0.ms == 0 && abs($0.durationMs - 750) < 1 } == true, "a started song must be at its beginning")
            rig.render(0.5)
            check(rig.decoder.position.map { $0.token == 1 && abs($0.ms - 500) < 15 } == true, "half a second in, the position must say so (\(rig.decoder.position?.ms ?? -1))")
            check(rig.seen.isEmpty, "nothing has happened yet (\(rig.seen))")
            rig.render(0.5)
            check(rig.decoder.position.map { $0.token == 2 && abs($0.ms - 250) < 15 } == true, "a second in, the next song must be a quarter through (\(String(describing: rig.decoder.position)))")
            check(rig.seen == [.advanced(token: 2)], "running into the next song must be reported (\(rig.seen))")
            rig.render(0.75)
            check(rig.seen == [.advanced(token: 2), .finished], "the sound running out must be reported (\(rig.seen))")
            check(abs(rig.pitch(from: 0.1, to: 0.7) - 440) < 4 && abs(rig.pitch(from: 0.8, to: 1.4) - 880) < 4,
                  "the first song and then the second must be heard (\(rig.pitch(from: 0.1, to: 0.7)) Hz, \(rig.pitch(from: 0.8, to: 1.4)) Hz)")
            // A 440 Hz tone is silent for no longer than a sample or two at each crossing.
            check(rig.longestSilence(from: 0.01, to: 1.49) <= 3, "the two songs must join without a gap (\(rig.longestSilence(from: 0.01, to: 1.49)) silent frames)")
            check(rig.longestSilence(from: 1.52, to: 1.74) > 5000, "after the last song there must be silence")
            let played = Int(1.5 * rate)
            check(pushed.load(ordering: .relaxed) == played, "the analysis must be handed every frame played and no silence (\(pushed.load(ordering: .relaxed)) of \(played))")
            check(rig.decoder.position.map { $0.token == 2 && abs($0.ms - 750) < 1 } == true, "at the end the position must be the song's length")
        }

        // Paused, nothing is taken from the ring and the position stands still.
        do {
            let rig = Rig()
            _ = try? rig.decoder.start(low, token: 1, atMs: 0)
            rig.render(0.2)
            let before = rig.decoder.position?.ms ?? -1
            rig.playing.value.store(false, ordering: .relaxed)
            rig.render(0.3)
            check(rig.decoder.position?.ms == before && rig.longestSilence(from: 0.25, to: 0.45) > 8000, "a paused song must be silent and stay where it is")
            rig.playing.value.store(true, ordering: .relaxed)
            rig.render(0.2)
            check(abs((rig.decoder.position?.ms ?? 0) - before - 200) < 15, "a resumed song must go on from where it paused")
        }

        // A seek, and a start part-way in.
        do {
            let rig = Rig()
            _ = try? rig.decoder.start(low, token: 1, atMs: 0)
            rig.render(0.1)
            rig.decoder.seek(toMs: 600)
            check(abs((rig.decoder.position?.ms ?? 0) - 600) < 1, "a seek must move the position at once (\(rig.decoder.position?.ms ?? -1))")
            rig.render(0.3)
            check(rig.seen == [.finished] && abs((rig.decoder.position?.ms ?? 0) - 750) < 1, "after a seek near the end the song must end (\(rig.seen))")
            check(rig.longestSilence(from: 0.12, to: 0.24) <= 600, "a seek must not leave more than a moment of silence (\(rig.longestSilence(from: 0.12, to: 0.24)) frames)")
            _ = try? rig.decoder.start(high, token: 7, atMs: 500)
            check(rig.decoder.position.map { $0.token == 7 && abs($0.ms - 500) < 1 } == true, "a song can start part-way in")
            rig.render(0.3)
            check(rig.seen == [.finished, .finished], "a song started in place of another must end by itself, unannounced as an advance (\(rig.seen))")
        }

        // A seek back while the next song is already being read behind the one heard.
        do {
            let rig = Rig()
            _ = try? rig.decoder.start(low, token: 1, atMs: 0)
            rig.decoder.queueNext((high, 2))
            rig.render(0.3)
            rig.decoder.seek(toMs: 100)
            check(rig.decoder.position.map { $0.token == 1 && abs($0.ms - 100) < 1 } == true, "the seek must be in the song heard, not the one being read ahead (\(String(describing: rig.decoder.position)))")
            rig.render(0.5)
            check(abs(rig.pitch(from: 0.35, to: 0.75) - 440) < 6 && rig.seen.isEmpty, "the first song must play on from where the seek went (\(rig.pitch(from: 0.35, to: 0.75)) Hz)")
            rig.render(1.0)
            check(rig.seen == [.advanced(token: 2), .finished], "the next song must still follow (\(rig.seen))")
            check(abs(rig.pitch(from: 1.1, to: 1.6) - 880) < 6, "and be the one heard (\(rig.pitch(from: 1.1, to: 1.6)) Hz)")
        }

        // The order changed before the hand-over: the song queued first is dropped for another.
        do {
            let rig = Rig()
            let other = toneFile(660, seconds: 0.5, in: folder)
            // Long enough that the decoder hasn't reached its end when the order changes.
            let long = toneFile(330, seconds: 2.5, in: folder)
            _ = try? rig.decoder.start(long, token: 1, atMs: 0)
            rig.decoder.queueNext((high, 2))
            rig.render(0.3)
            rig.decoder.queueNext((other, 3))
            rig.render(2.8)
            check(rig.seen == [.advanced(token: 3), .finished], "the song queued last must be the one that follows (\(rig.seen))")
            rig.decoder.stop()
            check(rig.decoder.position == nil, "a stopped player has no position")
        }
    }

    static func check(_ condition: Bool, _ message: @autoclosure () -> String) {
        checks += 1
        if !condition { fail(message()) }
    }

    nonisolated static func fail(_ message: String) -> Never {
        print("FAIL: \(message)")
        exit(1)
    }
}

/// What the decoder reported, written from wherever it reports.
final class EventLog: Sendable {
    let list = Mutex<[SongDecoder.Event]>([])
}

/// Frames handed to the analysis by the graph under test.
let pushed = Atomic<Int>(0)
let countPush: AnalysisPush = { _, _, frames in pushed.add(Int(frames), ordering: .relaxed) }

extension SongDecoder.Event: Equatable {
    public static func == (a: Self, b: Self) -> Bool {
        switch (a, b) {
        case let (.advanced(x), .advanced(y)): x == y
        case (.finished, .finished): true
        default: false
        }
    }
}
