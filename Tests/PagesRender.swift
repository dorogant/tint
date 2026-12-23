import AppKit
import SwiftUI

/// Offscreen renders of Stats in English and Ukrainian, with a month of
/// history, with one day and with none. No Spotify, player or real settings.
@main
@MainActor
struct PagesRender {
    static let directory = URL(fileURLWithPath: ProcessInfo.processInfo.environment["FLOE_PAGES_DIR"] ?? "/tmp/tint-pages")

    static func main() async {
        _ = NSApplication.shared
        try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        FixtureProtocol.install()
        let api = WebAPI(user: UserTokenProvider(), tokens: FixtureTokens(), http: FixtureProtocol.session)
        let library = LibraryModel(api: api)
        await library.refresh()
        let player = PlayerModel()

        for (language, width) in [("en", 1100.0), ("uk", 700.0)] {
            // FloeSnapshotDir puts flat tints where Liquid Glass would be, which an offscreen render can't draw.
            UserDefaults.standard.setVolatileDomain(["appLanguage": language, "FloeSnapshotDir": directory.path], forName: UserDefaults.argumentDomain)
            func shoot(_ name: String, days: Int) async {
                let history = ListeningHistory(file: nil)
                await listen(days: days, history: history)
                let view = StatsView()
                    .padding(28)
                    .frame(width: width, alignment: .topLeading)
                    .environment(player)
                    .environment(library)
                    .environment(Navigator())
                    .environment(SearchModel())
                    .environment(ListeningRecorder(history: history))
                    .environment(StatsModel(defaults: TestDefaults.make()))
                    .environment(AppSettings(defaults: TestDefaults.make()))
                    .environment(\.locale, Locale(identifier: language))
                    .environment(\.isOnstage, true)
                    .environment(\.windowVisible, true)
                    .environment(\.interfaceScale, InterfaceSize.standard.scale)
                    .environment(\.coverPalette, CoverPalette.fixed("blue"))
                    .preferredColorScheme(.dark)
                    .background(Color(white: 0.09))
                let host = NSHostingView(rootView: view)
                host.appearance = NSAppearance(named: .darkAqua)
                let window = NSWindow(contentRect: CGRect(x: -30_000, y: -30_000, width: width, height: 900), styleMask: [.borderless], backing: .buffered, defer: false)
                window.appearance = NSAppearance(named: .darkAqua)
                // Closed by hand below; released by ARC, not a second time by the close.
                window.isReleasedWhenClosed = false
                window.contentView = host
                // Twice: the pages load in tasks that start once they're in a window.
                for _ in 0..<2 {
                    host.frame = CGRect(origin: .zero, size: CGSize(width: width, height: max(200, host.fittingSize.height)))
                    window.setContentSize(host.frame.size)
                    host.layoutSubtreeIfNeeded()
                    window.displayIfNeeded()
                    for _ in 0..<8 {
                        host.layoutSubtreeIfNeeded()
                        try? await Task.sleep(for: .milliseconds(80))
                    }
                }
                guard let rep = host.bitmapImageRepForCachingDisplay(in: host.bounds) else { return }
                host.cacheDisplay(in: host.bounds, to: rep)
                let url = directory.appendingPathComponent("\(name)-\(language)-\(Int(width)).png")
                try? rep.representation(using: .png, properties: [:])?.write(to: url)
                print(url.path, host.frame.size)
                window.close()
            }

            await shoot("stats-month", days: 30)
            await shoot("stats-day", days: 1)
            await shoot("stats-none", days: 0)
        }
    }

    static func listen(days: Int, history: ListeningHistory) async {
        func tid(_ prefix: String, _ number: Int) -> String {
            let tail = String(number)
            return prefix + String(repeating: "0", count: max(0, 22 - prefix.count - tail.count)) + tail
        }

        let artists = ["Tame Impala", "Röyksopp", "Океан Ельзи", "Radiohead", "Khruangbin", "ДахаБраха", "Air"]
        let calendar = Calendar.current
        let now = Date()
        var number = 0
        for day in 0..<days {
            let plays = days == 1 ? 6 : 3 + (day * 7) % 11
            for index in 0..<plays {
                number += 1
                let artist = artists[(number * number + day) % artists.count % (3 + number % 5)]
                let song = (number * 5 + day) % 9
                let at = calendar.date(byAdding: .minute, value: -(day * 24 * 60 + index * 47 + 30), to: now) ?? now
                await history.record(Play(uri: "spotify:track:\(tid("p\(artists.firstIndex(of: artist) ?? 0)s", song))", name: "Song \(song + 1)", artists: [artist],
                                          artistURIs: ["spotify:artist:\(tid("a", artists.firstIndex(of: artist) ?? 0))"], album: "Album", cover: nil,
                                          durationMs: 215_000, playedAt: at, listenedSeconds: 60 + (number * 37) % 160))
            }
        }
    }
}
