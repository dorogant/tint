import SwiftUI
import WebKit

struct YouTubeConnectView: View {
    @Environment(MusicAccounts.self) private var accounts
    @Environment(\.interfaceScale) private var scale

    var body: some View {
        let player = accounts.youtube
        VStack(alignment: .leading, spacing: scale(20)) {
            SignInHeader(service: .youtubeMusic, busy: player.clearing)
            Text("Browse and play music on YouTube Music’s own site inside Tint. No extra software or browser import needed.")
                .foregroundStyle(Theme.secondary)
            SignInInstruction(number: 1, text: "Open the player and sign in on Google’s page to see your library. Older Tint logins don’t carry over.")
            SignInInstruction(number: 2, text: "For live visuals and EQ, allow System Audio Recording when macOS asks. Music still plays without it.")
            HStack {
                Button("Open YouTube Music") { player.open() }
                    .buttonStyle(.borderedProminent)
                    .disabled(player.clearing)
                Button("Open in Browser") { player.openInBrowser() }
            }
            Text("If Google won’t sign in here, use your browser. Browser playback is separate from Tint.")
                .floeFont(size: 12)
                .foregroundStyle(Theme.secondary)
        }
        .fixedSize(horizontal: false, vertical: true)
        .padding(scale(28))
        .frame(width: scale(540))
        .glassPanel(cornerRadius: scale(24))
    }
}

struct YouTubeLibrary: View {
    let player: YouTubePlayback
    @Environment(Navigator.self) private var navigator
    @Environment(\.interfaceScale) private var scale

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: scale(12)) {
                Button { navigator.show(.spotify) } label: {
                    Label("Spotify", systemImage: "chevron.left")
                }
                .help("Show the \(MusicService.spotify.name) library (⌘\(1))")
                Text(verbatim: player.host).foregroundStyle(Theme.secondary).lineLimit(1)
                Spacer(minLength: 0)
                if player.failed {
                    Text("Couldn’t load YouTube Music.").foregroundStyle(.orange)
                } else if player.audioStatus == .unavailable {
                    Button("Retry audio effects") { player.retryAudio?() }
                        .help("Check System Audio Recording access for Tint. Effects also require an isolated player output.")
                } else if player.audioStatus == .active {
                    Image(systemName: "waveform").accessibilityLabel("Audio effects active")
                }
                Button { player.reload() } label: { Label("Reload", systemImage: "arrow.clockwise") }
                    .labelStyle(.iconOnly).help("Reload")
                Button("Open in Browser") { player.openInBrowser() }
                Menu {
                    Button("Sign Out of YouTube Music") { Task { await player.signOut() } }
                } label: { Label("Account", systemImage: "ellipsis.circle") }
                .labelStyle(.iconOnly).menuIndicator(.hidden).fixedSize()
            }
            .controlSize(.small)
            .floeFont(size: 12)
            .padding(.horizontal, scale(14))
            .padding(.vertical, scale(9))
            YouTubeBrowser(player: player)
        }
        .clipShape(RoundedRectangle(cornerRadius: scale.corner, style: .continuous))
        .glassPanel()
    }
}

/// The site's thumbs-up for the playing song, where Tint's controls stand in
/// for the site's bar. A click presses it there, and the site says back
/// whether the song is liked.
struct YouTubeLikeButton: View {
    /// The symbol's size and the side of the square that takes the click, in Compact points.
    var size: CGFloat = 13
    var side: CGFloat = 22
    @Environment(MusicAccounts.self) private var accounts: MusicAccounts?
    @Environment(\.coverPalette) private var palette
    @Environment(\.interfaceScale) private var scale
    @ReducedMotion private var reduceMotion
    /// Bounces on the user's click, not when the site reports the state.
    @ViewState private var presses = 0

    var body: some View {
        let liked = accounts?.youtube.liked ?? false
        Button {
            presses += 1
            accounts?.youtube.toggleLike()
        } label: {
            Image(systemName: liked ? "hand.thumbsup.fill" : "hand.thumbsup")
                .floeFont(size: size)
                .contentTransition(.symbolEffect(.replace))
                .symbolEffect(.bounce, value: reduceMotion ? 0 : presses)
                .foregroundStyle(liked ? palette.highlight : Theme.tertiary)
                .frame(width: scale(side), height: scale(side))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(liked ? "Remove like" : "Like")
    }
}

private struct YouTubeBrowser: NSViewRepresentable {
    let player: YouTubePlayback

    final class Host: NSView {
        weak var browser: WKWebView?

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            guard let browser else { return }
            if window == nil {
                if browser.superview === self { browser.removeFromSuperview() }
            } else if browser.superview !== self {
                browser.frame = bounds
                browser.autoresizingMask = [.width, .height]
                addSubview(browser)
            }
        }
    }

    func makeNSView(context: Context) -> Host {
        let host = Host()
        host.browser = player.webView()
        return host
    }

    func updateNSView(_ view: Host, context: Context) {}
}
