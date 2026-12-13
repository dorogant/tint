import WebKit

@main @MainActor
enum YouTubeTests {
    static func main() async throws {
        precondition(YouTubePage.allowed(YouTubePage.home, playerOnly: true))
        let login = URL(string: "https://accounts.google.com/ServiceLogin")!
        precondition(YouTubePage.allowed(login) && !YouTubePage.allowed(login, playerOnly: true))
        for value in ["https://music.youtube.com.attacker.invalid/", "https://user@music.youtube.com/",
                      "https://music.youtube.com:5555/", "http://music.youtube.com/", "file:///tmp/other"] {
            precondition(!YouTubePage.allowed(URL(string: value)!))
        }
        // Sign-in's hops between Google's pages stay in the player; links out of the site don't.
        for value in ["https://gds.google.com/web/chip", "https://myaccount.google.com/signinoptions",
                      "https://accounts.google.de/accounts/SetSID", "https://accounts.google.com.ua/accounts/SetSID",
                      "https://accounts.google.co.uk/accounts/SetSID", "https://www.youtube.com/signin"] {
            precondition(YouTubePage.destination(URL(string: value)!, link: false) == .here, value)
        }
        for value in ["https://accounts.google.attacker.com/", "https://accounts.google.com.attacker.io/",
                      "https://notgoogle.com/", "https://google.com.attacker.invalid/", "http://gds.google.com/",
                      "https://accounts.google.c0/", "https://accounts.google./", "https://gds.google.com:8443/"] {
            precondition(YouTubePage.destination(URL(string: value)!, link: false) == .nowhere, value)
        }
        precondition(YouTubePage.destination(URL(string: "https://support.google.com/youtubemusic")!, link: true) == .browser)
        precondition(YouTubePage.destination(login, link: true) == .here)
        precondition(YouTubePage.destination(URL(string: "file:///tmp/other")!, link: true) == .nowhere)
        precondition(YouTubePage.browserName(safari: "27.1") == "Version/27.1 Safari/605.1.15")
        let system = ProcessInfo.processInfo.operatingSystemVersion
        precondition(YouTubePage.browserName(safari: nil) == "Version/\(system.majorVersion).\(system.minorVersion) Safari/605.1.15")
        precondition(YouTubePage.cover("https://i.ytimg.com/vi/music/art.jpg") != nil)
        precondition(YouTubePage.cover("https://notytimg.com/art.jpg") == nil)
        precondition(YouTubePage.cover("file:///tmp/art.jpg") == nil)
        precondition(YouTubePage.Snapshot(["seconds": Double.nan, "state": "playing", "length": 1.0]) == nil)
        precondition(YouTubePage.Snapshot(["seconds": 1.0, "state": "playing", "length": -1.0]) == nil)
        print("PASS: only the Music origin gets controls; artwork and time values are bounded")

        // The earlier player's copied sign-in, environment and songs go; everything else of Tint's stays.
        let files = FileManager.default
        let base = files.temporaryDirectory.appending(path: "tint-leftovers-\(UUID().uuidString)")
        let support = base.appending(path: "support"), caches = base.appending(path: "caches")
        let gone = ["support/Floe/YouTube/cookies.txt", "support/Floe/YouTube/venv/bin/python3", "support/Floe/Credentials/youtube-cookies",
                    "support/Floe/playlist-recency-ytmusic.json", "caches/com.antonchurchyn.floe/YouTubeAudio/song.m4a"]
        let kept = ["support/Floe/Credentials/web-api", "support/Floe/playlist-recency.json", "support/Floe/History/plays",
                    "caches/com.antonchurchyn.floe/Artwork/cover", "support/Other/YouTube/file"]
        for path in gone + kept {
            try files.createDirectory(at: base.appending(path: path).deletingLastPathComponent(), withIntermediateDirectories: true)
            try Data("x".utf8).write(to: base.appending(path: path))
        }
        YouTubePage.removeLeftovers(support: support, caches: caches)
        precondition(gone.allSatisfy { !files.fileExists(atPath: base.appending(path: $0).path) })
        precondition(!files.fileExists(atPath: support.appending(path: "Floe/YouTube").path))
        precondition(kept.allSatisfy { files.fileExists(atPath: base.appending(path: $0).path) })
        YouTubePage.removeLeftovers(support: support, caches: caches)
        try files.removeItem(at: base)
        print("PASS: the earlier player's sign-in copy, environment and song cache are removed, and nothing else")

        // What the site's bar holds, and a clock that is corrected only when the page runs away from it.
        func frame(_ seconds: Double, _ state: String = "playing", seeked: Bool = false, repeats: String = "NONE") -> YouTubePage.Snapshot {
            YouTubePage.Snapshot(["state": state, "seconds": seconds, "length": 240.0, "id": "01234abc-_Z", "title": "Song",
                                  "seeked": seeked, "repeat": repeats, "like": repeats == "ONE" ? "LIKE" : "INDIFFERENT",
                                  "page": repeats == "ALL"])!
        }
        precondition(frame(0).repeatMode == .off && !frame(0).liked && !frame(0).pageOpen)
        precondition(frame(0, repeats: "ALL").repeatMode == .context && frame(0, repeats: "ALL").pageOpen)
        precondition(frame(0, repeats: "ONE").repeatMode == .track && frame(0, repeats: "ONE").liked)
        var clock = YouTubePage.Session()
        let began = Date(timeIntervalSinceReferenceDate: 1000)
        func count(_ events: [CoreEvent]) -> Int { events.filter { if case .position = $0 { true } else { false } }.count }
        precondition(clock.receive(frame(10), at: began).count == 2)
        for second in 1...30 {
            // The page's reports land up to 0.3 s off the second.
            let events = clock.receive(frame(10 + Double(second) + (second % 2 == 0 ? 0.3 : -0.3)), at: began + Double(second))
            precondition(events.isEmpty, "an evenly playing song corrected Tint at \(second) s")
        }
        precondition(count(clock.receive(frame(43), at: began + 31)) == 1, "a page 2 s ahead corrects Tint")
        precondition(clock.receive(frame(44), at: began + 32).isEmpty, "and the correction holds")
        precondition(count(clock.receive(frame(44.1, seeked: true), at: began + 32.1)) == 1, "a seek always reports")
        precondition(clock.receive(frame(50, "paused"), at: began + 38).count == 1)
        precondition(clock.receive(frame(50, "paused"), at: began + 60).isEmpty, "a paused song doesn't drift")
        print("PASS: the site's repeat, like and page state are read; an even song sends no corrections, a drift or seek sends one")

        let ours = YouTubeAudio.Output(pid: 501, bundle: "com.apple.WebKit.GPU", owner: 42)
        let safari = YouTubeAudio.Output(pid: 502, bundle: ours.bundle, owner: 70)
        let other = YouTubeAudio.Output(pid: 503, bundle: "com.apple.WebKit.WebContent", owner: 42)
        let feedback = YouTubeAudio.Output(pid: 42, bundle: ours.bundle, owner: 42)
        let soloist = YouTubeAudio.Output(pid: 504, bundle: "soloist", owner: 42)
        precondition(YouTubeAudio.select([safari, feedback, soloist], host: 42) == nil)
        precondition(YouTubeAudio.select([ours, safari, feedback, soloist], host: 42) == ours.pid)
        precondition(YouTubeAudio.select([ours, other], host: 42) == nil)
        print("PASS: exclude Safari, other helpers, Tint’s EQ output and ambiguous WebKit processes")

        var monitor = YouTubeAudio.Monitor()
        func step(_ pid: pid_t?, _ samples: Int, _ reads: Int = 0, shaping: Bool = false) -> YouTubeAudio.Monitor.Action {
            monitor.step(output: pid, heard: samples, reads: reads, takingOver: shaping, wantsEQ: true)
        }
        for _ in 1...11 { precondition(step(nil, 0) == .wait) }
        precondition(step(nil, 0) == .unavailable)
        precondition(step(40, 100) == .listen(40))
        monitor.listening(after: 101)
        for _ in 1...9 { precondition(step(40, 101) == .hold) }
        precondition(step(40, 101) == .unavailable)
        precondition(step(41, 102) == .listen(41))
        precondition(step(41, 103) == .equalize(41))
        precondition(step(41, 104, 1, shaping: true) == .active)
        precondition(step(41, 105, 1, shaping: true) == .active)
        precondition(step(41, 106, 1, shaping: true) == .listen(41))
        precondition(step(41, 107, 1) == .active && monitor.eqFailed)
        monitor = YouTubeAudio.Monitor()
        precondition(step(42, 0) == .listen(42))
        precondition(step(42, 1) == .equalize(42))
        for turn in 1...3 { precondition(step(42, 1, turn, shaping: true) == .hold) }
        precondition(step(42, 1, 4, shaping: true) == .listen(42))
        print("PASS: bound missing-output retries, prove permission per PID and release EQ on silence or stalled output")

        NSApplication.shared.setActivationPolicy(.prohibited)
        let player = YouTubePlayback()
        let view = player.makePage(store: .nonPersistent())
        var starts = 0, seeks = 0
        var events: [String] = []
        player.onStart = { starts += 1 }
        player.onSeek = { seeks += 1 }
        player.onEvent = { event in
            switch event {
            case .track(let track): events.append(track.uri + ":" + track.name)
            case .playing(let position): events.append("playing:\(Int(position))")
            case .paused: events.append("paused")
            case .loading: events.append("waiting")
            case .position: events.append("position")
            case .stopped: events.append("stopped")
            default: preconditionFailure("Unexpected event")
            }
        }
        func load(_ url: URL) async throws {
            view.loadHTMLString("""
            <meta http-equiv="Content-Security-Policy" content="default-src 'none'">
            <ytmusic-player-bar repeat-mode="NONE"><span class="title">Test song</span><button class="next-button"></button>
              <yt-icon-button class="repeat"></yt-icon-button><yt-icon-button class="shuffle"></yt-icon-button>
              <i id="like-button-renderer" like-status="INDIFFERENT"><i id="button-shape-like"><button></button></i></i>
              <i class="toggle-player-page-button"></i></ytmusic-player-bar>
            <video></video>
            """, baseURL: url)
            for _ in 0..<150 {
                try await Task.sleep(for: .milliseconds(20))
                if !view.isLoading, view.url?.host == url.host { return }
            }
            preconditionFailure("Local WebKit fixture didn't load: \(String(describing: view.url))")
        }
        func script(_ text: String) async throws -> String {
            let result = try await view.evaluateJavaScript(text, in: nil, contentWorld: .defaultClient)
            return result as? String ?? ""
        }
        try await load(login)
        // YouTube Music turns away a web view that names only its engine.
        let name = try await script("navigator.userAgent")
        precondition(name.hasPrefix("Mozilla/5.0 (Macintosh;") && name.contains(" Version/")
                     && name.hasSuffix(" Safari/605.1.15"), name)
        let loginControl = try await script("typeof window.tintControl")
        precondition(loginControl == "undefined")
        try await load(URL(string: "https://music.youtube.com/watch?v=01234abc-_Z")!)
        let exposed = try await view.evaluateJavaScript("typeof window.tintControl") as? String
        precondition(exposed == "undefined")
        let installed = try await script("""
            const video = document.querySelector('video');
            Object.defineProperties(video, {
                paused: {value: false, writable: true}, duration: {value: 240},
                currentTime: {value: 1.25, writable: true}, volume: {value: 1, writable: true}
            });
            const fire = name => video.dispatchEvent(new Event(name));
            video.pause = () => { video.paused = true; fire('pause'); };
            video.play = () => { video.paused = false; fire('playing'); };
            document.querySelector('button').onclick = () => document.title = 'next';
            // The site's bar, as far as Tint presses it: repeat steps its mode, the others flip a mark.
            const bar = document.querySelector('ytmusic-player-bar'), like = bar.querySelector('#like-button-renderer');
            bar.querySelector('.repeat').onclick = () => bar.setAttribute('repeat-mode', {NONE: 'ALL', ALL: 'ONE', ONE: 'NONE'}[bar.getAttribute('repeat-mode')]);
            bar.querySelector('.shuffle').onclick = () => bar.dataset.shuffled = (Number(bar.dataset.shuffled) || 0) + 1;
            like.querySelector('button').onclick = () => like.setAttribute('like-status', like.getAttribute('like-status') === 'LIKE' ? 'INDIFFERENT' : 'LIKE');
            bar.querySelector('.toggle-player-page-button').onclick = () => bar.toggleAttribute('player-page-open');
            video.pause();
            typeof window.tintControl;
            """)
        precondition(installed == "function" && starts == 0 && events.isEmpty)
        _ = try await script("video.play(); fire('waiting'); fire('playing'); fire('seeked'); video.pause();")
        try await Task.sleep(for: .milliseconds(100))
        precondition(starts == 1 && seeks == 1)
        precondition(events == ["ytmusic:track:01234abc-_Z:Test song", "playing:1250", "waiting", "playing:1250", "position", "paused"], "\(events)")
        player.seek(toMs: 12500)
        player.volume = 0.25
        player.next()
        player.play()
        let result = try await script("[video.currentTime,video.volume,document.title,video.paused].join(',')")
        precondition(result == "12.5,0.25,next,false", result)
        precondition(player.webView() === view)
        print("PASS: isolated WebKit fixture reports songs, pauses, buffering and seeks, and accepts native controls")
        // The site's bar is pressed from Tint, and says back what it holds without waiting for the song.
        precondition(player.repeatMode == .off && !player.liked && !player.pageOpen)
        player.cycleRepeat(); player.toggleLike(); player.togglePage(); player.shuffle()
        try await Task.sleep(for: .milliseconds(150))
        precondition(player.repeatMode == .context && player.liked && player.pageOpen, "\(player.repeatMode) \(player.liked) \(player.pageOpen)")
        player.cycleRepeat(); player.toggleLike()
        try await Task.sleep(for: .milliseconds(150))
        precondition(player.repeatMode == .track && !player.liked)
        let shuffled = try await script("bar.dataset.shuffled")
        precondition(shuffled == "1", shuffled)
        // An advertisement plays to its end: neither a seek nor Next from Tint gets past it.
        _ = try await script("bar.setAttribute('is-advertisement', ''); document.title = ''; ''")
        player.seek(toMs: 99_000)
        player.next()
        let held = try await script("[video.currentTime, document.title].join(',')")
        precondition(held == "12.5,", held)
        _ = try await script("bar.removeAttribute('is-advertisement'); ''")
        player.next()
        let passed = try await script("document.title")
        precondition(passed == "next", passed)
        print("PASS: shuffle, repeat, like and the song's page are pressed on the site's bar and read back; an advertisement can't be skipped")
        player.stop()
        let yielded = try await script("video.play(); String(video.paused)")
        precondition(yielded == "true" && starts == 1)
        await player.signOut()
        precondition(!player.opened && !player.clearing && !player.canGoBack)
        print("PASS: Spotify handoff blocks late playback and sign-out discards the isolated page")
    }
}
