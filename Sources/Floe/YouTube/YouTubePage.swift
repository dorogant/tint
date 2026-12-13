import Foundation

enum YouTubePage {
    static let home = URL(string: "https://music.youtube.com/")!

    /// What Tint 0.4.11 kept for its own YouTube Music player, which this one
    /// replaced: a copy of the browser's session cookies (twice), a Python
    /// environment (59 MB) and up to 1 GB of played songs. Nothing reads them
    /// now, and a copied sign-in shouldn't outlive its use.
    static func removeLeftovers(support: URL = .applicationSupportDirectory, caches: URL = .cachesDirectory) {
        for item in [support.appending(path: "Floe/YouTube"), support.appending(path: "Floe/Credentials/youtube-cookies"),
                     support.appending(path: "Floe/Credentials/youtube-cookies.migrated"),
                     support.appending(path: "Floe/playlist-recency-ytmusic.json"),
                     caches.appending(path: "com.antonchurchyn.floe/YouTubeAudio")] {
            try? FileManager.default.removeItem(at: item)
        }
    }

    static func allowed(_ url: URL, playerOnly: Bool = false) -> Bool {
        guard url.scheme == "https", url.user == nil, url.password == nil, url.port ?? 443 == 443,
              let host = url.host?.lowercased() else { return false }
        if host == home.host { return true }
        return !playerOnly && ["accounts.google.com", "accounts.youtube.com", "consent.youtube.com",
                               "consent.google.com", "www.youtube.com"].contains(host)
    }

    /// Google's own pages, which a sign-in passes through on its way back to the
    /// player: a recovery or security prompt on `gds.google.com` or
    /// `myaccount.google.com`, a country's `accounts.google.de`. The list in
    /// `allowed` stopped the sign-in there with nothing on screen. Only a
    /// redirect or a form may land on these; a link to them opens in the browser.
    static func google(_ url: URL) -> Bool {
        guard url.scheme == "https", url.user == nil, url.password == nil, url.port ?? 443 == 443,
              let host = url.host?.lowercased() else { return false }
        if host == "google.com" || host.hasSuffix(".google.com") || host.hasSuffix(".youtube.com") { return true }
        // accounts.google.<country>: one label, or com.xx and co.xx. Anything
        // longer could be somebody else's domain.
        guard host.hasPrefix("accounts.google.") else { return false }
        let country = host.dropFirst("accounts.google.".count).split(separator: ".", omittingEmptySubsequences: false)
        let letters = country.allSatisfy { $0.count >= 2 && $0.utf8.allSatisfy { (97...122).contains($0) } }
        return letters && (country.count == 1 && country[0].count == 2 ||
                           country.count == 2 && ["com", "co"].contains(country[0]) && country[1].count == 2)
    }

    enum Destination { case here, browser, nowhere }

    /// Where a page the player is asked for opens: in the player, in the
    /// user's browser (a link that leaves the site), or not at all.
    static func destination(_ url: URL, link: Bool) -> Destination {
        if allowed(url) || !link && google(url) { return .here }
        return link && url.scheme == "https" ? .browser : .nowhere
    }

    /// What the web view adds to its name so it reads as Safari's. A web view
    /// names only the engine ("AppleWebKit/605.1.15 (KHTML, like Gecko)"), and
    /// YouTube Music answers that with "not optimized for your browser, get
    /// Chrome": 2 KB against the 800 KB of the real site for the same request
    /// with Safari's name. It is the same engine, so the site works as in Safari.
    static func browserName(safari: String? = safariVersion) -> String {
        let system = ProcessInfo.processInfo.operatingSystemVersion
        let version = safari ?? "\(system.majorVersion).\(system.minorVersion)"
        return "Version/\(version) Safari/605.1.15"
    }

    /// The installed Safari's version; nil when it can't be read, and then the
    /// system's stands in (they have matched since macOS 26).
    static let safariVersion: String? = {
        let value = Bundle(path: "/Applications/Safari.app")?.infoDictionary?["CFBundleShortVersionString"] as? String
        guard let value, !value.isEmpty, value.utf8.count <= 12,
              value.utf8.allSatisfy({ (48...57).contains($0) || $0 == 46 }) else { return nil }
        return value
    }()

    static func cover(_ value: String) -> URL? {
        guard value.utf8.count <= 2048, let url = URL(string: value), url.scheme == "https",
              url.user == nil, url.password == nil, url.port ?? 443 == 443, let host = url.host,
              host.hasSuffix(".ytimg.com") || host.hasSuffix(".googleusercontent.com") || host == "yt3.ggpht.com"
        else { return nil }
        return url
    }

    struct Snapshot {
        enum State: String { case playing, paused, waiting, ended }
        let state: State
        let track: TrackInfo
        let position: Double
        let seeked: Bool
        /// What the site's own bar shows, for Tint's controls where they stand in for it.
        let repeatMode: RepeatMode
        let liked: Bool
        /// The site's page with the video, the queue and its lyrics is open.
        let pageOpen: Bool

        init?(_ body: Any) {
            guard let fields = body as? [String: Any], let raw = fields["state"] as? String,
                  let state = State(rawValue: raw), let seconds = fields["seconds"] as? Double,
                  let length = fields["length"] as? Double, (0...604800).contains(seconds),
                  (0...604800).contains(length) else { return nil }
            func text(_ key: String) -> String {
                String((fields[key] as? String ?? "").prefix(512)).trimmingCharacters(in: .whitespacesAndNewlines)
            }
            let id = text("id"), title = text("title"), artist = text("artist"), album = text("album")
            let validID = id.utf8.count == 11 && id.utf8.allSatisfy {
                (48...57).contains($0) || (65...90).contains($0) || (97...122).contains($0) || $0 == 45 || $0 == 95
            }
            self.state = state
            position = seconds * 1000
            seeked = fields["seeked"] as? Bool == true
            repeatMode = switch fields["repeat"] as? String {
            case "ALL": .context
            case "ONE": .track
            default: .off
            }
            liked = fields["like"] as? String == "LIKE"
            pageOpen = fields["page"] as? Bool == true
            track = TrackInfo(uri: validID ? "ytmusic:track:\(id)" : "ytmusic:player",
                              name: title.isEmpty ? "YouTube Music" : title,
                              artists: artist.isEmpty ? [] : [.init(name: artist, uri: nil)],
                              album: album.isEmpty ? nil : album, durationMs: length * 1000, explicit: false,
                              coverURL: cover(fields["art"] as? String ?? ""))
        }
    }

    struct Session {
        private(set) var track: TrackInfo?
        private(set) var state: Snapshot.State?
        /// Where the song was when Tint was last told, and when that was.
        private var told: (position: Double, date: Date)?
        /// How far the page may run from Tint's clock before Tint is corrected.
        /// The page reports once a second, and each correction restarts the
        /// progress bar's and the lyrics' clocks, so a song playing evenly
        /// sends none.
        static let drift = 400.0

        mutating func receive(_ frame: Snapshot, at date: Date = Date()) -> [CoreEvent] {
            guard state != nil || frame.state == .playing else { return [] }
            var events: [CoreEvent] = []
            let changed = frame.track.uri != track?.uri
            if track != frame.track {
                track = frame.track
                events.append(.track(frame.track))
            }
            if frame.state != state || changed {
                state = frame.state
                told = (frame.position, date)
                switch frame.state {
                case .playing: events.append(.playing(positionMs: frame.position))
                case .waiting: events.append(.loading(positionMs: frame.position))
                case .paused, .ended: events.append(.paused(positionMs: frame.position))
                }
            } else {
                let expected = told.map { $0.position + (frame.state == .playing ? date.timeIntervalSince($0.date) * 1000 : 0) }
                if frame.seeked || expected.map({ abs($0 - frame.position) > Self.drift }) ?? true {
                    told = (frame.position, date)
                    events.append(.position(positionMs: frame.position))
                }
            }
            return events
        }
    }

    static let bridge = #"""
    (() => {
        if (location.origin !== 'https://music.youtube.com' || window !== window.top) return;
        let active, last = -Infinity, waiting = false, yielded = false, watched;
        const send = body => window.webkit.messageHandlers.tintMusic.postMessage(body);
        const player = () => document.querySelector('ytmusic-player video') || document.querySelector('video.html5-main-video') || document.querySelector('video, audio');
        // The site's own bar: its buttons are pressed from Tint's controls where
        // those show (Now Playing, Lyrics, Spotify's pages), and it says what they hold.
        const controls = () => document.querySelector('ytmusic-player-bar');
        const advert = () => !!controls()?.hasAttribute('is-advertisement');
        const press = selector => controls()?.querySelector(selector)?.click();
        function report(event) {
            const media = event.target;
            if (!(media instanceof HTMLMediaElement) || media !== player()) return;
            const bar = controls();
            if (bar && bar !== watched) {
                // Repeat, a like and the open page change with no media event.
                watched = bar;
                new MutationObserver(() => report({type: 'controls', target: player()})).observe(bar, {
                    attributes: true, subtree: true, attributeFilter: ['repeat-mode', 'like-status', 'player-page-open']});
            }
            if (yielded) {
                if (!media.paused) media.pause();
                return;
            }
            if (event.type === 'playing') { active = media; waiting = false; }
            if (media !== active) return;
            if (event.type === 'waiting') waiting = true;
            if (event.type === 'timeupdate' && performance.now() - last < 1000) return;
            last = performance.now();
            const meta = navigator.mediaSession?.metadata;
            const art = meta?.artwork?.at(-1)?.src || bar?.querySelector('img')?.src || '';
            const link = bar?.querySelector('a[href*="watch?v="]')?.href;
            const id = art.match(/\/vi(?:_webp)?\/([\w-]{11})\//)?.[1] || new URL(link || location.href).searchParams.get('v') || '';
            const state = media.ended ? 'ended' : media.paused ? 'paused' : waiting ? 'waiting' : 'playing';
            send({state, id, art, seconds: media.currentTime, length: Number.isFinite(media.duration) ? media.duration : 0,
                  seeked: event.type === 'seeked', repeat: bar?.getAttribute('repeat-mode') || '',
                  like: bar?.querySelector('#like-button-renderer')?.getAttribute('like-status') || '',
                  page: !!bar?.hasAttribute('player-page-open'), title: meta?.title || bar?.querySelector('.title')?.textContent || '',
                  artist: meta?.artist || bar?.querySelector('.byline a')?.textContent || '', album: meta?.album || ''});
        }
        for (const name of ['playing','pause','waiting','ended','seeked','timeupdate','durationchange'])
            document.addEventListener(name, report, true);
        for (const name of ['pointerdown','keydown']) document.addEventListener(name, event => {
            if (event.isTrusted && yielded) { yielded = false; send('ready'); }
        }, true);
        window.tintControl = (action, value) => {
            if (action === 'yield') { yielded = true; active = null; player()?.pause(); return; }
            if (action === 'search') {
                document.querySelector('ytmusic-search-box input')?.focus(); return;
            }
            const media = player();
            if (!media || yielded) return;
            switch (action) {
                case 'play': return media.play();
                // An advertisement plays to its end: Tint's bar must not be a way past it.
                case 'seek': if (!advert() && Number.isFinite(media.duration)) media.currentTime = value; break;
                case 'volume': media.volume = value; break;
                case 'next': case 'previous': if (!advert()) press(`.${action}-button`); break;
                case 'shuffle': press('yt-icon-button.shuffle'); break;
                case 'repeat': for (let step = 0; step < value; step++) press('yt-icon-button.repeat'); break;
                case 'like': press('#like-button-renderer #button-shape-like button'); break;
                case 'page': press('.toggle-player-page-button'); break;
            }
        };
    })();
    """#
}
