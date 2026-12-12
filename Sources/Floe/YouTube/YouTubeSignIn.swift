import AppKit
import WebKit

/// Google's own sign-in page in a window of Tint's, for YouTube Music. There is
/// no official sign-in for it, so the sign-in is what a browser would hold: the
/// cookies of youtube.com once the page has landed on music.youtube.com. Tint
/// never sees the password; the page is Google's.
///
/// The window's storage isn't kept: the cookies leave with `present()` and live
/// in `CredentialStore` only. Closing the window without signing in cancels.
@MainActor
final class YouTubeSignInWindow: NSObject, NSWindowDelegate, WKNavigationDelegate, WKHTTPCookieStoreObserver {
    private static var open: YouTubeSignInWindow?

    /// Google sends its sign-in on to youtube.com, which sets the cookies and lands on YouTube Music.
    private static let start = URL(string: "https://accounts.google.com/ServiceLogin?ltmpl=music&service=youtube&passive=true&continue=https%3A%2F%2Fwww.youtube.com%2Fsignin%3Faction_handle_signin%3Dtrue%26app%3Ddesktop%26next%3Dhttps%253A%252F%252Fmusic.youtube.com%252F")!
    /// Google refuses to sign in inside an app's web view that says it is one.
    private static let safari = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Safari/605.1.15"

    private let window: NSWindow
    private let web: WKWebView
    private var waiting: CheckedContinuation<[YouTubeCookie], Error>?

    static func present() async throws -> [YouTubeCookie] {
        // A second request replaces the window that is up.
        open?.finish(.failure(CancellationError()))
        let signIn = YouTubeSignInWindow()
        open = signIn
        defer { if open === signIn { open = nil } }
        return try await withCheckedThrowingContinuation { continuation in
            signIn.waiting = continuation
            signIn.show()
        }
    }

    private override init() {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        web = WKWebView(frame: NSRect(x: 0, y: 0, width: 520, height: 720), configuration: configuration)
        web.customUserAgent = Self.safari
        window = NSWindow(contentRect: web.frame, styleMask: [.titled, .closable, .resizable, .miniaturizable],
                          backing: .buffered, defer: true)
        super.init()
        window.title = L10n.string("Sign in to YouTube Music")
        window.contentView = web
        window.isReleasedWhenClosed = false
        window.delegate = self
        web.navigationDelegate = self
        configuration.websiteDataStore.httpCookieStore.add(self)
    }

    private func show() {
        web.load(URLRequest(url: Self.start))
        window.center()
        window.makeKeyAndOrderFront(nil)
        NSApp.activate()
    }

    private func finish(_ result: Result<[YouTubeCookie], Error>) {
        guard let waiting else { return }
        self.waiting = nil
        web.configuration.websiteDataStore.httpCookieStore.remove(self)
        web.stopLoading()
        window.delegate = nil
        window.close()
        waiting.resume(with: result)
    }

    /// Signed in once YouTube Music itself is showing and YouTube's sign-in cookie is there.
    private func check() {
        guard waiting != nil, web.url?.host == "music.youtube.com" else { return }
        Task {
            let cookies = await web.configuration.websiteDataStore.httpCookieStore.allCookies()
                .filter { $0.domain.hasSuffix("youtube.com") }
                .map {
                    YouTubeCookie(name: $0.name, value: $0.value, domain: $0.domain, path: $0.path,
                                  expires: $0.expiresDate?.timeIntervalSince1970 ?? 0, secure: $0.isSecure)
                }
            if YouTubeCookie.holdSignIn(cookies) { finish(.success(cookies)) }
        }
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) { check() }

    nonisolated func cookiesDidChange(in cookieStore: WKHTTPCookieStore) {
        Task { @MainActor in self.check() }
    }

    func windowWillClose(_ notification: Notification) {
        finish(.failure(CancellationError()))
    }
}
