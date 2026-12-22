import Foundation

@main @MainActor
struct Reference {
    static func main() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false)
        defer { try? FileManager.default.removeItem(at: directory) }
        let file = directory.appendingPathComponent("plays.jsonl")
        try FileManager.default.copyItem(at: URL(fileURLWithPath: CommandLine.arguments[1]), to: file)
        let history = ListeningHistory(file: file)
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .gmt
        calendar.firstWeekday = 2
        let now = Date(timeIntervalSince1970: 1_797_789_600)
        let summary = ListeningSummary(plays: await history.plays(), now: now, calendar: calendar)
        var expected: [String: Any] = [:]
        for period in ListeningStats.Period.allCases {
            let stats = summary[period]
            let values: [String: Any] = [
                "counts": [stats.plays, stats.seconds, stats.songs, stats.artists],
                "bars": stats.bars.map { [Int($0.start.timeIntervalSince1970), $0.plays, $0.seconds] },
                "songs": stats.topSongs.map(\.uri),
                "artists": stats.topArtists.map(\.id)
            ]
            expected[period.rawValue] = values
        }
        let nav = Navigator()
        var trace: [[String]] = []
        for action in CommandLine.arguments.dropFirst(2) {
            switch action {
            case "stats": nav.select(.stats)
            case "search": nav.select(.search)
            case "close": nav.closeSearch()
            case "player": nav.surface = .nowPlaying
            case "lyrics": nav.surface = .lyrics
            case "hide": nav.controlsHidden = true
            case "spotify": nav.show(.spotify)
            case "back": nav.back()
            default: nav.open(uri: action)
            }
            trace.append(["\(nav.surface)", "\(nav.service)", "\(nav.current)", "\(nav.section)", "\(nav.arrival)",
                          "\(nav.controlsHidden)", "\(nav.canGoBack)", "\(nav.searchFocusRequest)"].map { $0.lowercased() })
        }
        expected["navigation"] = trace
        FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject: expected))
    }
}
