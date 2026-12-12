import Foundation

/// The order songs play in. Spotify keeps its own queue; for YouTube Music the
/// queue is Tint's: the list as it was given, or shuffled around the song that
/// was playing when shuffle came on.
struct PlayQueue: Sendable {
    /// The songs as listed. Only ever appended to, so an index stays good.
    private(set) var tracks: [Track]
    /// Indices into `tracks`, in the order they play.
    private(set) var order: [Int]
    /// Where in `order` the current song is.
    private(set) var position: Int
    private(set) var shuffled = false
    var repeatMode = RepeatMode.off

    /// `start` is an index into `tracks`. Shuffled, that song still plays first.
    init?(tracks: [Track], start: Int, shuffled: Bool = false, using generator: inout some RandomNumberGenerator) {
        guard !tracks.isEmpty else { return nil }
        self.tracks = tracks
        order = Array(tracks.indices)
        position = min(max(start, 0), tracks.count - 1)
        if shuffled { setShuffle(true, using: &generator) }
    }

    var current: Track { tracks[order[position]] }
    /// The index in `tracks` of the current song.
    var currentIndex: Int { order[position] }
    var upcoming: [Track] { order[(position + 1)...].map { tracks[$0] } }
    /// The first `count` of `upcoming`, without listing the rest.
    func upcoming(_ count: Int) -> [Track] { order[(position + 1)...].prefix(count).map { tracks[$0] } }
    var hasPrevious: Bool { position > 0 || (repeatMode == .context && order.count > 1) }

    /// The index in `tracks` of the song that follows: the one a skip goes to
    /// (`manual`), or the one that plays when the current song ends by itself,
    /// which under Repeat One is the same song again. Nil at the end of the list.
    func following(manual: Bool) -> Int? {
        if !manual, repeatMode == .track { return order[position] }
        if position + 1 < order.count { return order[position + 1] }
        return repeatMode == .off ? nil : order[0]
    }

    /// Moves on as `following` says. False at the end of the list.
    @discardableResult
    mutating func advance(manual: Bool) -> Bool {
        guard following(manual: manual) != nil else { return false }
        if !manual, repeatMode == .track { return true }
        position = position + 1 < order.count ? position + 1 : 0
        return true
    }

    /// Back one song; from the first, to the last when the list repeats.
    @discardableResult
    mutating func goBack() -> Bool {
        guard hasPrevious else { return false }
        position = position > 0 ? position - 1 : order.count - 1
        return true
    }

    /// Makes the song at `index` of `tracks` the current one, wherever it is in the order.
    mutating func jump(to index: Int) {
        if let place = order.firstIndex(of: index) { position = place }
    }

    /// Shuffle on: the songs not yet played are shuffled behind the current one.
    /// Off: the list is back in its own order, at the current song.
    mutating func setShuffle(_ on: Bool, using generator: inout some RandomNumberGenerator) {
        guard on != shuffled else { return }
        shuffled = on
        let playing = order[position]
        if on {
            var rest = order
            rest.remove(at: position)
            rest.shuffle(using: &generator)
            order = [playing] + rest
            position = 0
        } else {
            order = Array(tracks.indices)
            position = playing
        }
    }

    /// Plays `track` right after the current song.
    mutating func addNext(_ track: Track) {
        tracks.append(track)
        order.insert(tracks.count - 1, at: position + 1)
    }
}
