import SwiftUI

/// A song dragged out of a track list. The pasteboard carries only its URI, as
/// text; which row of which list it came from stays here, for a reorder to find
/// the row again (a playlist can hold the same song twice).
@MainActor
enum TrackDrag {
    struct Current {
        /// The list the row belongs to (its `ListMotion`, one per list).
        let list: ObjectIdentifier?
        let entryID: Int
        let uri: String
    }

    static var current: Current?

    /// Called by `onDrag` when a drag begins, not when the row is drawn.
    static func begin(_ entry: TrackEntry, list: ListMotion?) -> NSItemProvider {
        current = Current(list: list.map(ObjectIdentifier.init), entryID: entry.id, uri: entry.track.uri)
        return NSItemProvider(object: entry.track.uri as NSString)
    }

    /// A reorder dropped and waiting for the drop's text.
    private static var pendingDrop: (uri: String, gap: Int, perform: (Int) -> Void)?

    /// Reorders once the drop's text proves it's the drag that began here: a
    /// drag that ended outside any target leaves `current` behind.
    static func finishDrop(_ provider: NSItemProvider, uri: String, gap: Int, perform: @escaping (Int) -> Void) {
        pendingDrop = (uri, gap, perform)
        load(provider)
    }

    /// Built outside the main actor: the item provider calls back on a queue of
    /// its own, and only the text crosses back.
    private nonisolated static func load(_ provider: NSItemProvider) {
        _ = provider.loadObject(ofClass: NSString.self) { object, _ in
            let text = (object as? NSString).map { $0 as String }
            Task { @MainActor in dropped(text) }
        }
    }

    private static func dropped(_ text: String?) {
        if let pending = pendingDrop, text == pending.uri { pending.perform(pending.gap) }
        pendingDrop = nil
        current = nil
    }

    /// The songs named in dropped text: Spotify URIs, or open.spotify.com links
    /// dragged in from a browser.
    static func uris(in texts: [String]) -> [String] {
        texts.flatMap { $0.split(whereSeparator: \.isWhitespace) }.compactMap { word in
            let text = String(word)
            if text.hasPrefix("spotify:track:") { return text }
            guard let url = URL(string: text), url.host == "open.spotify.com" else { return nil }
            let parts = url.pathComponents.filter { $0 != "/" }
            guard let index = parts.firstIndex(of: "track"), index + 1 < parts.count else { return nil }
            return "spotify:track:\(parts[index + 1])"
        }
    }
}

/// What follows the pointer: the song's title on a dark plate.
struct TrackDragPreview: View {
    let track: Track
    @Environment(\.interfaceScale) private var scale

    var body: some View {
        HStack(spacing: scale(6)) {
            Image(systemName: "music.note")
            Text(track.name).lineLimit(1)
        }
        .floeFont(size: 12, weight: .medium)
        .foregroundStyle(.white)
        .padding(.horizontal, scale(10))
        .frame(height: scale(26))
        .background(Color(white: 0.18), in: Capsule())
        .frame(maxWidth: scale(260))
    }
}

/// Where a row dragged within a list would land. Observed by the insertion
/// line alone, so dragging redraws one thin view, not the list.
@MainActor
@Observable
final class ReorderDrop {
    /// The gap above row `gap`; `count` is the gap below the last row.
    var gap: Int?
    /// Rows start below the list's header.
    @ObservationIgnored var headerHeight: CGFloat = 0
}

/// One drop target over the whole list, not one per row: rows have a fixed
/// height, so the gap under the pointer is arithmetic, and a row scrolling in
/// carries nothing extra.
struct ReorderTarget: ViewModifier {
    let enabled: Bool
    let drop: ReorderDrop
    let list: ObjectIdentifier
    let rowHeight: CGFloat
    let count: Int
    let perform: (Int) -> Void

    func body(content: Content) -> some View {
        // Always attached, so turning reordering on or off (a filter typed, a
        // sort chosen) doesn't rebuild the list.
        content
            .onDrop(of: [.utf8PlainText, .plainText],
                    delegate: ReorderDelegate(enabled: enabled, drop: drop, list: list, rowHeight: rowHeight,
                                              count: count, perform: perform))
            .overlay(alignment: .topLeading) { ReorderLine(drop: drop, rowHeight: rowHeight) }
    }
}

private struct ReorderDelegate: DropDelegate {
    let enabled: Bool
    let drop: ReorderDrop
    let list: ObjectIdentifier
    let rowHeight: CGFloat
    let count: Int
    let perform: (Int) -> Void

    private var fromThisList: Bool { enabled && TrackDrag.current?.list == list }

    func gap(at location: CGPoint) -> Int {
        let rows = ((location.y - drop.headerHeight) / max(rowHeight, 1)).rounded()
        return min(max(Int(rows), 0), count)
    }

    func validateDrop(info: DropInfo) -> Bool { fromThisList }

    func dropEntered(info: DropInfo) { if fromThisList { set(gap(at: info.location)) } }

    func dropUpdated(info: DropInfo) -> DropProposal? {
        guard fromThisList else { return DropProposal(operation: .forbidden) }
        set(gap(at: info.location))
        return DropProposal(operation: .move)
    }

    func dropExited(info: DropInfo) { set(nil) }

    func performDrop(info: DropInfo) -> Bool {
        defer { set(nil) }
        guard fromThisList, let current = TrackDrag.current,
              let provider = info.itemProviders(for: [.utf8PlainText, .plainText]).first else { return false }
        TrackDrag.finishDrop(provider, uri: current.uri, gap: gap(at: info.location), perform: perform)
        return true
    }

    /// Writes only a change: the pointer moving within one gap redraws nothing.
    private func set(_ gap: Int?) {
        if drop.gap != gap { drop.gap = gap }
    }
}

/// The accent line between rows where a dragged row would land.
private struct ReorderLine: View {
    let drop: ReorderDrop
    let rowHeight: CGFloat
    @Environment(\.coverPalette) private var palette
    @Environment(\.interfaceScale) private var scale

    var body: some View {
        if let gap = drop.gap {
            HStack(spacing: 0) {
                Circle().strokeBorder(palette.highlight, lineWidth: 2).frame(width: scale(8), height: scale(8))
                Rectangle().fill(palette.highlight).frame(height: 2)
            }
            .padding(.horizontal, scale.plate)
            .offset(y: drop.headerHeight + CGFloat(gap) * rowHeight - scale(4))
            .allowsHitTesting(false)
            .accessibilityHidden(true)
        }
    }
}
