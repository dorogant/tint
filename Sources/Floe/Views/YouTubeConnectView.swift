import SwiftUI

/// YouTube Music's sign-in card, in place of its library until it is signed
/// in. Laid out as Spotify's (`OnboardingView`): what the sign-in runs on,
/// then the sign-in itself on Google's own page, each with its how-to.
struct YouTubeConnectView: View {
    @Environment(\.coverPalette) private var palette
    @Environment(LibraryModel.self) private var library
    @Environment(MusicAccounts.self) private var accounts
    /// Python and a JavaScript runtime as found on this Mac; nil while looking.
    @ViewState private var tools: YouTubeEnvironment.Tools?

    /// The browsers yt-dlp reads a sign-in from, by the names it knows them by.
    private static let browsers = [("Chrome", "chrome"), ("Safari", "safari"), ("Firefox", "firefox"),
                                   ("Brave", "brave"), ("Edge", "edge")]

    /// `tools` set: the offscreen harness draws the card in a state of its choosing.
    init(tools: YouTubeEnvironment.Tools? = nil) { _tools = ViewState(wrappedValue: tools) }

    var body: some View {
        let busy = library.connection == .connecting
        let ready = tools?.ready == true
        VStack(alignment: .leading, spacing: 22) {
            SignInHeader(service: .youtubeMusic, busy: busy)
            Text("Tint shows your YouTube Music library and plays its songs itself, with the same live backgrounds, lyrics and equalizer. You sign in on Google's own page; Tint never sees your password.")
                .foregroundStyle(Theme.secondary)
                .fixedSize(horizontal: false, vertical: true)

            VStack(alignment: .leading, spacing: 14) {
                SignInStep(number: 1, title: "Tools",
                           detail: "Two open-source tools reach YouTube Music for Tint. They run on Python and a JavaScript runtime.",
                           done: ready, busy: tools == nil, error: nil, actionTitle: "Check Again", action: look)
                if let tools, !tools.ready { toolsGuide(tools) }
            }
            VStack(alignment: .leading, spacing: 14) {
                SignInStep(number: 2, title: "Sign in",
                           detail: busy ? status : "Opens Google's sign-in page in a window of its own.",
                           done: false, busy: busy, error: failure, enabled: ready,
                           action: { Task { await accounts.connectYouTube() } })
                if ready { signInGuide.disabled(busy) }
            }
        }
        .padding(30)
        .frame(width: 540)
        .glassPanel(cornerRadius: 24)
        .floeAnimation(value: tools)
        .animation(FloeMotion.fade, value: busy)
        .task { if tools == nil { tools = await accounts.setup.findTools() } }
    }

    private func look() {
        tools = nil
        Task { tools = await accounts.setup.findTools() }
    }

    private var failure: String? {
        if case let .failed(message) = library.connection { message } else { nil }
    }

    // MARK: - Step 1

    private func toolsGuide(_ tools: YouTubeEnvironment.Tools) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            if tools.python {
                found("Python is installed.")
            } else {
                SignInInstruction(number: 1, text: "Install Python 3.10 or newer from [python.org/downloads](https://www.python.org/downloads/), or with Homebrew:")
                command("brew install python")
            }
            if tools.javaScript != nil {
                found("A JavaScript runtime is installed.")
            } else {
                SignInInstruction(number: 2, text: "Install Node.js from [nodejs.org](https://nodejs.org), or with Homebrew. YouTube gives a song's address only to a player that runs its script, and this is what runs it.")
                command("brew install node")
            }
            Text("Then press Check Again.").foregroundStyle(Theme.secondary)
        }
        .font(.system(size: 12.5))
        .padding(.leading, 42)
        .transition(.opacity)
    }

    private func found(_ text: LocalizedStringKey) -> some View {
        HStack(spacing: 6) {
            Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
            Text(text)
        }
    }

    private func command(_ text: String) -> some View {
        HStack(spacing: 8) {
            Text(verbatim: text)
                .font(.system(size: 11.5, design: .monospaced))
                .textSelection(.enabled)
            CopyButton(text: text)
        }
        .padding(.leading, 16)
    }

    // MARK: - Step 2

    private var signInGuide: some View {
        VStack(alignment: .leading, spacing: 10) {
            SignInInstruction(number: 1, text: "Press Connect. The first time, Tint installs the two tools (ytmusicapi and yt-dlp) into its own folder, which takes about half a minute.")
            SignInInstruction(number: 2, text: "In the window that opens, sign in with the Google account you use for YouTube Music. Closing the window calls the sign-in off.")
            SignInInstruction(number: 3, text: "The window closes by itself once YouTube Music has loaded, and your library appears.")
            VStack(alignment: .leading, spacing: 6) {
                // For when Google won't sign in inside the window: a browser that already is.
                Text("If Google won't sign in there, take the sign-in from a browser where you already use YouTube Music:")
                    .fixedSize(horizontal: false, vertical: true)
                Menu("Use a Browser's Sign-In") {
                    ForEach(Self.browsers, id: \.1) { name, key in
                        Button(name) { Task { await accounts.connectYouTube(fromBrowser: key) } }
                    }
                }
                .fixedSize()
            }
            Text("With YouTube Music Premium, songs play at 256 kbps. Without it they play at 128 kbps, and each takes a few seconds longer to start.")
                .foregroundStyle(Theme.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
        .font(.system(size: 12.5))
        .padding(.leading, 42)
        .transition(.opacity)
    }

    private var status: LocalizedStringKey {
        switch accounts.setup.phase {
        case .installing: "Installing what YouTube Music needs…"
        case .signingIn: "Waiting for you to sign in…"
        case .checking: "Checking the sign-in…"
        case .idle: "Loading your library…"
        }
    }
}
