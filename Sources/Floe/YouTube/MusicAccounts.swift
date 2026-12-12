import Foundation
import Observation

/// The accounts Tint can show: one library and one search per service, both
/// kept once loaded, so switching between them shows what was there at once.
/// Which one is showing is `Navigator.service`; which one is playing is the
/// song's own address (`MusicService(uri:)`), so music from one account plays
/// on while the other's library is browsed.
@MainActor
@Observable
final class MusicAccounts {
    @ObservationIgnored let spotify: LibraryModel
    @ObservationIgnored let youtube: LibraryModel
    @ObservationIgnored private let searches: [MusicService: SearchModel] = [.spotify: SearchModel(), .youtubeMusic: SearchModel()]
    @ObservationIgnored let youtubeCatalog: YouTubeCatalog
    let setup: YouTubeSetup

    init(spotify: LibraryModel, youtubeCatalog: YouTubeCatalog, setup: YouTubeSetup) {
        self.spotify = spotify
        self.youtubeCatalog = youtubeCatalog
        self.setup = setup
        youtube = LibraryModel(api: youtubeCatalog)
    }

    func library(_ service: MusicService) -> LibraryModel {
        switch service {
        case .spotify: spotify
        case .youtubeMusic: youtube
        }
    }

    /// The library a song, album, artist or playlist with this address belongs to.
    func library(of uri: String) -> LibraryModel { library(MusicService(uri: uri)) }

    func search(_ service: MusicService) -> SearchModel { searches[service]! }

    /// Installs what YouTube Music needs if it's missing, shows the sign-in
    /// window and loads the library. Errors land in the library's `connection`.
    func connectYouTube() async {
        await youtube.connect()
        setup.phase = .idle
    }

    /// Signs in with the cookies of a browser that is already signed in to YouTube.
    func connectYouTube(fromBrowser browser: String) async {
        setup.browser = browser
        await youtube.connect()
        setup.browser = nil
        setup.phase = .idle
    }
}

/// What the YouTube Music sign-in is doing, for its card to say. The work
/// itself is `signIn`, which `YouTubeCatalog.authorize()` runs.
@MainActor
@Observable
final class YouTubeSetup {
    enum Phase: Equatable { case idle, installing, signingIn, checking }
    var phase = Phase.idle
    /// Set for one sign-in to take the cookies from this browser instead of asking.
    @ObservationIgnored var browser: String?

    @ObservationIgnored private let environment: YouTubeEnvironment
    /// Looked up when asked, so the catalog can be made before this is.
    @ObservationIgnored var catalog: YouTubeCatalog?

    init(environment: YouTubeEnvironment = .standard) { self.environment = environment }

    /// Looks for the Python and the JavaScript runtime the sign-in needs.
    func findTools() async -> YouTubeEnvironment.Tools {
        let environment = environment
        return await Task.detached(priority: .userInitiated) { environment.tools() }.value
    }

    /// The cookies of a fresh sign-in: from the window, or from a browser.
    func signIn() async throws -> [YouTubeCookie] {
        if !environment.isInstalled {
            phase = .installing
            let environment = environment
            // pip takes about half a minute; not on the main thread.
            try await Task.detached(priority: .userInitiated) { try environment.install() }.value
        }
        if let browser, let catalog {
            phase = .checking
            return try await catalog.cookies(fromBrowser: browser)
        }
        phase = .signingIn
        let cookies = try await YouTubeSignInWindow.present()
        phase = .checking
        return cookies
    }
}
