import Observation
import WebKit

@MainActor
@Observable
final class YouTubePlayback: NSObject, WKNavigationDelegate {
    enum AudioStatus { case idle, listening, active, unavailable }

    private static let storeID = UUID(uuidString: "C4D57744-C587-46BD-A5B3-31B6724D2680")!
    private static let openedKey = "youtubeWebPlayerOpened"
    private(set) var opened = UserDefaults.standard.bool(forKey: openedKey)
    private(set) var clearing = false
    private(set) var failed = false
    private(set) var canGoBack = false
    private(set) var host = YouTubePage.home.host ?? ""
    /// From the site's own bar, for Tint's controls where they stand in for it:
    /// Now Playing, Lyrics and Spotify's pages. On the site's page its bar is the only one.
    private(set) var repeatMode = RepeatMode.off
    private(set) var liked = false
    private(set) var pageOpen = false
    var audioStatus = AudioStatus.idle
    @ObservationIgnored var retryAudio: (() -> Void)?
    @ObservationIgnored var onStart: (() -> Void)?
    @ObservationIgnored var onSeek: (() -> Void)?
    @ObservationIgnored var onEvent: ((CoreEvent) -> Void)?
    @ObservationIgnored var volume: Float = 1 {
        didSet { if session.state != nil { command("volume", value: Double(volume)) } }
    }
    @ObservationIgnored private var page: WKWebView?
    @ObservationIgnored private var session = YouTubePage.Session()
    @ObservationIgnored private var yielded = false
    @ObservationIgnored private var history: NSKeyValueObservation?

    func open() {
        guard !clearing else { return }
        opened = true
        UserDefaults.standard.set(true, forKey: Self.openedKey)
    }

    func webView() -> WKWebView {
        if let page { return page }
        let view = makePage(store: WKWebsiteDataStore(forIdentifier: Self.storeID))
        view.load(URLRequest(url: YouTubePage.home))
        return view
    }

    func makePage(store: WKWebsiteDataStore) -> WKWebView {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = store
        configuration.applicationNameForUserAgent = YouTubePage.browserName()
        let controller = configuration.userContentController
        controller.add(Receiver(self), contentWorld: .defaultClient, name: "tintMusic")
        controller.addUserScript(WKUserScript(source: YouTubePage.bridge, injectionTime: .atDocumentStart,
                                              forMainFrameOnly: true, in: .defaultClient))
        let view = WKWebView(frame: .zero, configuration: configuration)
        view.navigationDelegate = self
        view.allowsBackForwardNavigationGestures = true
        page = view
        history = view.observe(\.canGoBack, options: [.new]) { [weak self] _, _ in
            Task { @MainActor in self?.canGoBack = self?.page?.canGoBack == true }
        }
        return view
    }

    func signOut() async {
        guard !clearing else { return }
        clearing = true
        opened = false
        UserDefaults.standard.removeObject(forKey: Self.openedKey)
        let data = page?.configuration.websiteDataStore ?? WKWebsiteDataStore(forIdentifier: Self.storeID)
        history = nil
        page?.navigationDelegate = nil
        page?.configuration.userContentController.removeScriptMessageHandler(forName: "tintMusic", contentWorld: .defaultClient)
        page?.stopLoading()
        page?.pauseAllMediaPlayback(completionHandler: nil)
        page?.loadHTMLString("", baseURL: nil)
        page = nil
        endSession()
        failed = false
        canGoBack = false
        host = YouTubePage.home.host ?? ""
        await data.removeData(ofTypes: WKWebsiteDataStore.allWebsiteDataTypes(), modifiedSince: .distantPast)
        clearing = false
    }

    func openInBrowser() { NSWorkspace.shared.open(YouTubePage.home) }
    func back() { page?.goBack() }
    func reload() {
        failed = false
        if page?.url == nil { page?.load(URLRequest(url: YouTubePage.home)) }
        else { page?.reload() }
    }

    func search() { command("search") }
    func play() { command("play") }
    func pause() { page?.pauseAllMediaPlayback(completionHandler: nil) }
    func next() { command("next") }
    func previous() { command("previous") }
    func seek(toMs position: Double) { command("seek", value: position / 1000) }
    /// The site shuffles what is queued; it has no shuffle that stays on.
    func shuffle() { command("shuffle") }
    /// The site's button steps off, all, one, as Tint's does.
    func cycleRepeat() { command("repeat", value: 1) }
    func toggleLike() { command("like") }
    /// The site's page for the playing song: its video or cover, what's up next, and related songs.
    func togglePage() { command("page") }

    func stop() {
        session = YouTubePage.Session()
        yielded = true
        command("yield")
        pause()
    }

    private func endSession() {
        let previous = session.track
        session = YouTubePage.Session()
        yielded = false
        if liked { liked = false }
        if pageOpen { pageOpen = false }
        if let previous { onEvent?(.stopped(uri: previous.uri)) }
    }

    private func command(_ action: String, value: Double = 0) {
        guard let page, let url = page.url, YouTubePage.allowed(url, playerOnly: true) else { return }
        page.callAsyncJavaScript("return window.tintControl?.(action, value)",
                                 arguments: ["action": action, "value": value], in: nil, in: .defaultClient,
                                 completionHandler: nil)
    }

    private final class Receiver: NSObject, WKScriptMessageHandler {
        weak var owner: YouTubePlayback?
        init(_ owner: YouTubePlayback) { self.owner = owner }

        func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
            let origin = message.frameInfo.securityOrigin
            guard let owner, let page = owner.page, message.webView === page, message.frameInfo.isMainFrame,
                  origin.protocol == "https", origin.host == YouTubePage.home.host, origin.port == 0 || origin.port == 443,
                  let url = page.url, YouTubePage.allowed(url, playerOnly: true) else { return }
            owner.receive(message.body)
        }
    }

    private func receive(_ body: Any) {
        if body as? String == "ready" { yielded = false; return }
        guard !yielded, let snapshot = YouTubePage.Snapshot(body) else { return }
        let starting = session.state == nil
        let events = session.receive(snapshot)
        if session.state != nil {
            // Set only on a change: each set redraws the bar's buttons.
            if repeatMode != snapshot.repeatMode { repeatMode = snapshot.repeatMode }
            if liked != snapshot.liked { liked = snapshot.liked }
            if pageOpen != snapshot.pageOpen { pageOpen = snapshot.pageOpen }
        }
        guard !events.isEmpty else { return }
        if starting {
            onStart?()
            command("volume", value: Double(volume))
        }
        if snapshot.seeked { onSeek?() }
        for event in events { onEvent?(event) }
    }

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy {
        guard webView === page, let url = action.request.url else { return .cancel }
        if action.targetFrame?.isMainFrame == false { return .allow }
        switch YouTubePage.destination(url, link: action.navigationType == .linkActivated) {
        case .here:
            if action.targetFrame != nil { return .allow }
            if action.navigationType == .linkActivated { webView.load(action.request) }
        case .browser: NSWorkspace.shared.open(url)
        case .nowhere: break
        }
        return .cancel
    }

    func webView(_ webView: WKWebView, decidePolicyFor response: WKNavigationResponse) async -> WKNavigationResponsePolicy {
        guard response.isForMainFrame else { return .allow }
        guard webView === page, let url = response.response.url,
              YouTubePage.destination(url, link: false) == .here else { return .cancel }
        return .allow
    }

    func webView(_ webView: WKWebView, didCommit navigation: WKNavigation!) {
        guard webView === page else { return }
        host = webView.url?.host ?? ""
        failed = false
        endSession()
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        if webView === page, (error as NSError).code != NSURLErrorCancelled { failed = true }
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        if webView === page, (error as NSError).code != NSURLErrorCancelled { failed = true }
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        guard webView === page else { return }
        endSession()
        failed = true
    }
}
