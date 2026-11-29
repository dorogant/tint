import SwiftUI

struct LyricsView: View {
    var controlsHidden = false
    @Environment(LyricsModel.self) private var lyrics
    @Environment(PlayerModel.self) private var player
    @Environment(\.interfaceScale) private var scale
    @ViewState private var follow = true
    @ReducedMotion private var still

    var body: some View {
        ZStack {
            content
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                // New content gets a fresh line clock; it never reuses the old lines.
                .id(phaseKey)
                .transition(still ? .opacity : AnyTransition(.blurReplace))
        }
        // Synced lines rest at 40% of the height under a faded edge, so only
        // messages and untimed lyrics need this inset from the panel's top.
        .padding(.vertical, scale(24))
        .overlay(alignment: .bottom) {
            if !follow, case .loaded(.synced) = lyrics.state {
                Button { follow = true } label: {
                    Label("Follow lyrics", systemImage: "text.line.first.and.arrowtriangle.forward")
                }
                .buttonStyle(.glass)
                .controlSize(.large)
                .padding(.bottom, scale(48))
                .transition(still ? .opacity : .move(edge: .bottom).combined(with: .opacity))
            }
        }
        .floeAnimation(value: phaseKey, duration: 0.3)
        .floeAnimation(value: follow, duration: 0.3)
        .onChange(of: player.displayTrack?.uri) { follow = true }
    }

    @ViewBuilder private var content: some View {
        switch lyrics.state {
        case .idle: note(MessageView(systemImage: "text.quote", message: L10n.string("Pick a song to see its lyrics.")))
        case .loading: LoadingView()
        case let .failed(message):
            VStack {
                MessageView(systemImage: "wifi.exclamationmark", message: message)
                Button("Try Again") { Task { await lyrics.load(player.displayTrack) } }
            }
        case .loaded(.instrumental):
            note(MessageView(systemImage: "pianokeys", message: L10n.string("Instrumental")))
        case .loaded(.missing):
            note(MessageView(systemImage: "text.quote", message: L10n.string("No lyrics found for this song.")))
        case let .loaded(.plain(text)):
            PlainLyricsView(text: text)
        case let .loaded(.synced(lines)):
            SyncedLyricsView(lines: lines, follow: $follow)
        }
    }

    /// Keep the panel's layout while empty messages fade with the controls.
    private func note(_ message: MessageView) -> some View {
        message.opacity(controlsHidden ? 0 : 1)
            .accessibilityHidden(controlsHidden)
            .animation(FloeMotion.fade, value: controlsHidden)
    }

    /// Cheap animation key: which song and which state, never the lyric text itself.
    private var phaseKey: String {
        let phase = switch lyrics.state {
        case .idle: "idle"
        case .loading: "loading"
        case .loaded: "loaded"
        case .failed: "failed"
        }
        return "\(lyrics.trackURI ?? "")|\(phase)|\(lyrics.isSynthetic)"
    }
}

/// Untimed lyrics, a row per line. As one `Text` the whole song drew into a
/// single layer as tall as the song (30 MB for 80 lines); rows draw only
/// what's on screen. Line spacing between rows matches the text's own.
private struct PlainLyricsView: View {
    let text: String
    @Environment(\.interfaceScale) private var scale

    var body: some View {
        let lines = text.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline)
        ScrollView {
            VStack(alignment: .leading, spacing: scale(16)) {
                Text("These lyrics have no timing.").floeFont(size: 12).foregroundStyle(Theme.tertiary)
                LazyVStack(alignment: .leading, spacing: scale(10)) {
                    ForEach(lines.indices, id: \.self) { index in
                        // A blank line keeps its height, as it did inside the text.
                        Text(lines[index].isEmpty ? " " : String(lines[index]))
                            .floeFont(size: 22, weight: .semibold, design: .rounded).lineSpacing(scale(10))
                            .foregroundStyle(.white.opacity(0.85))
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
            }
            .padding(.horizontal, scale(24))
        }
    }
}

/// Wakes only when the next line is due, so SwiftUI updates once per line.
/// One frosted pill glides between lines while the list eases into place.
private struct SyncedLyricsView: View {
    let lines: [LyricLine]
    @Binding var follow: Bool
    @Environment(PlayerModel.self) private var player
    @Environment(\.interfaceScale) private var scale
    @Environment(\.windowVisible) private var windowVisible
    @ReducedMotion private var still
    @ViewState private var active: Int?
    @ViewState private var position = ScrollPosition(idType: Int.self)
    /// While following, the list is drawn `jumped - glided` below where it
    /// scrolled to, easing to zero on each line's glide. See `advance(to:animated:)`.
    @ViewState private var jumped: CGFloat = 0
    @ViewState private var glided: CGFloat = 0
    @ViewState private var layout = ListLayout()
    @ViewState private var motion = ListMotion()

    /// Lines switch slightly early so the glide lands with the vocal.
    private static let lead: TimeInterval = 0.15
    /// The current line rests a little above the middle, leaving room to read ahead.
    private static let anchor = UnitPoint(x: 0.5, y: 0.4)
    /// The list easing a new line into place, and back to it on Follow.
    fileprivate static let glide = FloeMotion.lyricGlide
    private nonisolated static let list = "lyrics"
    /// Most songs have under 100 lines; 300 open in about 150 ms.
    private static let eagerLines = 300

    var body: some View {
        GeometryReader { geometry in
            let fontSize = min(scale.text(34), max(scale.text(22), geometry.size.width * scale.factor / 18))
            ScrollView {
                stack {
                    ForEach(lines) { line in
                        // Decoder rounding can report a position just before the tag when paused.
                        // Only a gap's "…" cares whether music plays. Equatable rows
                        // skip their body when nothing they show changed.
                        LyricRow(line: line, distance: distance(of: line), fontSize: fontSize,
                                 softened: follow && !still, still: still,
                                 playing: line.text.isEmpty && player.isPlaying) {
                            player.seek(toMs: line.time * 1000 + 50)
                        }
                        .equatable()
                        .onGeometryChange(for: CGRect.self) { $0.frame(in: .named(Self.list)) } action: {
                            layout.rows[line.id] = $0
                        }
                    }
                }
                .coordinateSpace(.named(Self.list))
                // Drawn in the list, not matched across rows in the window, so
                // the pill scrolls with the rows on every frame.
                .backgroundPreferenceValue(PillBounds.self) { bounds in
                    GeometryReader { proxy in
                        if let bounds {
                            let frame = proxy[bounds]
                            LyricPill()
                                #if LYRICS_FOLLOW_TESTING
                                .overlay { LyricsFollowProbe(kind: .pill(active ?? -1)) }
                                #endif
                                .frame(width: frame.width, height: frame.height)
                                .offset(x: frame.minX, y: frame.minY)
                        }
                    }
                }
                // Two offsets: `jumped` never animates, so a new glide adds to one
                // still in flight instead of cutting it short.
                .offset(y: jumped)
                .offset(y: -glided)
                .padding(.horizontal, scale(12))
                .padding(.top, geometry.size.height * Self.anchor.y)
                .padding(.bottom, geometry.size.height * (1 - Self.anchor.y))
            }
            .scrollPosition($position)
            .scrollIndicators(.hidden)
            .environment(\.listMotion, motion)
            .mask(edgeFade)
            .onScrollPhaseChange { _, phase in
                if phase == .interacting {
                    follow = false
                    holdGlide()
                }
                if phase != .idle { motion.moved() }
                layout.settled = phase == .idle
            }
            .onChange(of: follow) {
                guard follow, let active else { return }
                withAnimation(still ? nil : Self.glide) {
                    jumped = 0
                    glided = 0
                    position.scrollTo(id: active, anchor: Self.anchor)
                }
            }
            .onChange(of: geometry.size) { reanchor(settling: [.milliseconds(50)]) }
        }
        // Open on the current line, so a newly shown list never lands on line 0
        // and then jumps mid-transition.
        .onAppear {
            let now = player.positionMs(at: Date()) / 1000 + Self.lead
            advance(to: LRC.activeIndex(in: lines, at: now), animated: false)
            // Again once the new song's list has blurred in: scrolled while it
            // scales in, the line can land a few points off.
            reanchor(settling: [.milliseconds(50), .milliseconds(600)])
        }
        .task(id: FollowClock(anchor: player.playbackAnchor, visible: windowVisible)) {
            guard windowVisible else { return }
            await followPlayback()
        }
    }

    private struct FollowClock: Equatable {
        let anchor: Date
        let visible: Bool
    }

    /// Eager up to `eagerLines`: a lazy stack's estimated heights made Follow
    /// stop short of a far line, then jump. Each line costs about half a
    /// millisecond to open, so a longer list (a mix, a broken file) is lazy.
    @ViewBuilder private func stack(@ViewBuilder rows: () -> some View) -> some View {
        if lines.count <= Self.eagerLines {
            VStack(alignment: .leading, spacing: scale(2), content: rows).scrollTargetLayout()
        } else {
            LazyVStack(alignment: .leading, spacing: scale(2), content: rows).scrollTargetLayout()
        }
    }

    private var edgeFade: some View {
        LinearGradient(stops: [.init(color: .clear, location: 0), .init(color: .black, location: 0.1),
                               .init(color: .black, location: 0.88), .init(color: .clear, location: 1)],
                       startPoint: .top, endPoint: .bottom)
    }

    /// Clamped, so lines far from the current one don't redraw on every change.
    private func distance(of line: LyricLine) -> Int {
        guard let active else { return min(6, line.id + 1) }
        return max(-6, min(6, line.id - active))
    }

    private func followPlayback() async {
        var observedPlayback = false
        while !Task.isCancelled {
            let now = player.positionMs(at: Date()) / 1000 + Self.lead
            let index = LRC.activeIndex(in: lines, at: now)
            if index != active {
                // Neighbouring lines glide, including the natural arrival after
                // an intro. Initial positioning and long seeks still jump.
                let near = if let index, let active { abs(index - active) <= 8 }
                    else { observedPlayback && index != nil }
                advance(to: index, animated: near)
            }
            observedPlayback = true
            guard player.isPlaying else { return }
            let next = (index ?? -1) + 1
            guard next < lines.count else { return }
            // Seek, pause and playback corrections replace playbackAnchor and
            // restart this task. Long gaps need at most one wake per minute;
            // ordinary line timings need no polling between tags.
            let wait = min(max(lines[next].time - now, 0.02), 60)
            do { try await Task.sleep(for: .seconds(wait)) } catch { return }
        }
    }

    private func advance(to index: Int?, animated: Bool) {
        // The scroll view runs its animated scrolls on a slower clock than
        // SwiftUI's animations, so the text stepped behind the pill while
        // following. Instead the list jumps to the line, is drawn back where it
        // was, and glides there on the pill's transaction.
        if animated, !still, follow, layout.settled, !layout.resizing, let index, let active,
           let from = layout.rows[active], let to = layout.rows[index] {
            let distance = Self.restingPoint(of: to) - Self.restingPoint(of: from)
            // No animation, but not `disablesAnimations`: that would also finish
            // a glide still in flight at once.
            withTransaction(Transaction()) {
                jumped += distance
                position.scrollTo(id: index, anchor: Self.anchor)
            }
            withAnimation(Self.glide) {
                self.active = index
                glided += distance
            }
            motion.moved()
            // With layer opacity (no per-frame text redraw), the first frame
            // shows about one frame after this.
            layout.glides.append((Date(timeIntervalSinceNow: 1.0 / 60), distance))
            return
        }
        var transaction = Transaction(animation: animated && !still ? Self.glide : nil)
        transaction.disablesAnimations = !animated || still
        withTransaction(transaction) {
            active = index
            if follow, let index { position.scrollTo(id: index, anchor: Self.anchor) }
        }
    }

    /// A scroll began: what's left of the glides in flight stays where it's
    /// drawn now, so from here the list moves by the scroll alone. Follow
    /// eases it away.
    private func holdGlide() {
        let left = layout.glidesLeft(at: Date())
        layout.glides.removeAll()
        guard jumped != glided || left != 0 else { return }
        var transaction = Transaction()
        transaction.disablesAnimations = true
        withTransaction(transaction) {
            jumped = left
            glided = 0
        }
    }

    /// The list just appeared or its viewport changed size: rows measured
    /// before no longer add up with the ones after, so any glide ends at once
    /// and, after each of `settling`, once the rows have been measured again,
    /// the line comes back to the anchor. Glides wait for that.
    private func reanchor(settling: [Duration]) {
        layout.glides.removeAll()
        layout.resizing = true
        var transaction = Transaction()
        transaction.disablesAnimations = true
        withTransaction(transaction) {
            jumped = 0
            glided = 0
            if follow, let active { position.scrollTo(id: active, anchor: Self.anchor) }
        }
        layout.generation += 1
        let generation = layout.generation
        Task { @MainActor in
            var waited = Duration.zero
            for delay in settling {
                try? await Task.sleep(for: delay - waited)
                waited = delay
                guard generation == layout.generation else { return }
                withTransaction(transaction) {
                    if follow, let active { position.scrollTo(id: active, anchor: Self.anchor) }
                }
                layout.resizing = false
            }
        }
    }

    /// The point of a row that rests on the anchor.
    private static func restingPoint(of row: CGRect) -> CGFloat { row.minY + row.height * anchor.y }
}

/// Where each row sits in the list, whether the list is still, and the
/// glides in flight; kept out of SwiftUI's state, so measuring never redraws.
@MainActor private final class ListLayout {
    var rows: [Int: CGRect] = [:]
    var settled = true
    /// The viewport changed size and the line hasn't been brought back yet;
    /// `generation` tells one resize's catch-up from the next.
    var resizing = false
    var generation = 0
    /// When each glide still in flight set out, and how far it goes.
    var glides: [(start: Date, distance: CGFloat)] = []

    /// How much of the glides' travel is still to come, which is how far the
    /// list is drawn from where it scrolled to.
    func glidesLeft(at now: Date) -> CGFloat {
        glides.reduce(0) { left, glide in
            left + glide.distance * (1 - FloeMotion.lyricGlideProgress(after: now.timeIntervalSince(glide.start)))
        }
    }
}

/// The current line sits on the frosted pill; the rest dim, shrink and soften with distance.
/// Under the pointer a line previews itself: it sharpens, brightens, grows a
/// little toward the current line's size and shows the time it seeks to.
private struct LyricRow: View, Equatable {
    let line: LyricLine
    /// 0 is the current line, negative already sung, positive upcoming.
    let distance: Int
    let fontSize: CGFloat
    let softened: Bool
    let still: Bool
    let playing: Bool
    let seek: () -> Void
    @Environment(\.coverPalette) private var palette
    @Environment(\.interfaceScale) private var scale
    @Environment(\.listMotion) private var motion
    @ViewState private var hovering = false

    /// With Reduce Motion, hover and press only fade.
    fileprivate static let stillFade = Animation.easeOut(duration: 0.15)

    /// `seek` is left out: it only ever seeks to `line`, and a closure never
    /// compares equal, which made every visible row redraw on each line change.
    nonisolated static func == (a: Self, b: Self) -> Bool {
        a.line == b.line && a.distance == b.distance && a.fontSize == b.fontSize && a.softened == b.softened
            && a.still == b.still && a.playing == b.playing
    }

    var body: some View {
        let current = distance == 0
        let shape = RoundedRectangle(cornerRadius: scale(18), style: .continuous)
        // The sung line glows softly, tinted toward the cover.
        let glow = current ? palette.highlight.mix(with: .white, by: 0.6) : .clear
        Button(action: seek) {
            label
                .font(.system(size: fontSize, weight: .bold, design: .rounded))
                // Opaque white dimmed with `.opacity` instead of an animated translucent
                // foreground colour: animating colour re-rasterizes the text on the CPU
                // every frame of hover and line changes, while layer opacity fades in CA.
                .foregroundStyle(.white)
                .opacity(opacity)
                .shadow(color: .white.opacity(current ? 0.35 : 0), radius: current ? 2 : 0)
                .shadow(color: glow.opacity(current ? 0.6 : 0), radius: current ? 12 : 0)
                .multilineTextAlignment(.leading)
                .lineSpacing(2)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, scale(18))
                .padding(.vertical, scale(11))
                .scaleEffect(current || still ? 1 : (hovering ? 0.955 : 0.94), anchor: .leading)
                .blur(radius: blur)
                #if LYRICS_FOLLOW_TESTING
                .overlay { LyricsFollowProbe(kind: .row(line.id)) }
                #endif
                .anchorPreference(key: PillBounds.self, value: .bounds) { current ? $0 : nil }
                .background {
                    if !current && hovering {
                        shape.fill(.white.opacity(0.045))
                            .overlay(shape.strokeBorder(.white.opacity(0.05)))
                    }
                }
                .overlay(alignment: .topTrailing) {
                    if hovering {
                        seekTime
                            .padding(.top, scale(11) + max(0, fontSize * 1.2 - scale(22)) / 2)
                            .padding(.trailing, scale(12))
                            .transition(.opacity.combined(with: .offset(x: still ? 0 : -4)))
                    }
                }
                .contentShape(shape)
        }
        .buttonStyle(LyricPressStyle(still: still))
        .focusEffectDisabled(!NSApplication.shared.isFullKeyboardAccessEnabled)
        .onHover(perform: pointer)
        .onDisappear { pointer(false) }
        .animation(rowAnimation, value: distance)
        .animation(still ? Self.stillFade : FloeMotion.hover(hovering), value: hovering)
        .help("Seek to this line")
    }

    /// Lines passing under a resting pointer while scrolling or gliding stay
    /// dim, and lines only crossed by a moving pointer skip hover work until it
    /// rests for `ListMotion.dwell`. Leaving is never delayed.
    private func pointer(_ inside: Bool) {
        if inside, let motion {
            if motion.isMoving {
                motion.hold(line.id) { hovering = true }
            } else if !hovering {
                motion.enter(line.id) { hovering = true }
            }
            return
        }
        motion?.release(line.id)
        if hovering != inside { hovering = inside }
    }

    /// Where a click lands, so the row reads as a way to seek.
    private var seekTime: some View {
        let seconds = Int(line.time)
        return Label(String(format: "%d:%02d", seconds / 60, seconds % 60), systemImage: "play.fill")
            .labelStyle(SeekTimeLabelStyle())
            .font(scale.font(size: 11, weight: .semibold).monospacedDigit())
            .foregroundStyle(.white.opacity(0.75))
            .padding(.horizontal, scale(8))
            .frame(height: scale(22))
            .background(.black.opacity(0.28), in: Capsule())
            .overlay(Capsule().strokeBorder(.white.opacity(0.08)))
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }

    @ViewBuilder private var label: some View {
        if line.text.isEmpty {
            // AppKit runs the breathing, so a gap doesn't re-lay out the window every
            // frame. The still SwiftUI symbol only sizes the row, exactly as before;
            // the row's dimming reaches AppKit through `opacity`, not the foreground style.
            Image(systemName: "ellipsis").hidden().overlay {
                LoopingSymbol.instrumental(pointSize: fontSize, running: distance == 0 && playing && !still)
            }
        } else {
            Text(line.text)
        }
    }

    private var opacity: Double {
        switch distance {
        case 0: 1
        case _ where hovering: 0.78
        case ..<0: 0.3
        default: max(0.32, 0.58 - Double(distance - 1) * 0.06)
        }
    }

    private var blur: CGFloat {
        guard softened, distance != 0, !hovering else { return 0 }
        return CGFloat(min(abs(distance), 4)) * 0.6
    }

    /// The list's own curve, with no cascade: while following, a row on a
    /// different curve or delay drifted off the gliding list and caught up
    /// late, which read as lag.
    private var rowAnimation: Animation? {
        still ? nil : SyncedLyricsView.glide
    }
}

/// The frosted pill behind the current line. The list draws it at the bounds
/// the current row reports, and moves it on the same transaction as the line.
private struct LyricPill: View {
    @Environment(\.interfaceScale) private var scale

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: scale(18), style: .continuous)
        shape.fill(.white.opacity(0.1)).overlay(shape.strokeBorder(.white.opacity(0.1)))
    }
}

/// The current row's bounds; other rows report none.
private struct PillBounds: PreferenceKey {
    static var defaultValue: Anchor<CGRect>? { nil }
    static func reduce(value: inout Anchor<CGRect>?, nextValue: () -> Anchor<CGRect>?) {
        value = value ?? nextValue()
    }
}

/// A slight press toward the leading edge, released on a short spring.
private struct LyricPressStyle: ButtonStyle {
    let still: Bool

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .scaleEffect(configuration.isPressed && !still ? 0.98 : 1, anchor: .leading)
            .opacity(configuration.isPressed ? 0.85 : 1)
            .animation(still ? LyricRow.stillFade
                       : .spring(duration: configuration.isPressed ? 0.14 : 0.3, bounce: configuration.isPressed ? 0 : 0.15),
                       value: configuration.isPressed)
    }
}

private struct SeekTimeLabelStyle: LabelStyle {
    func makeBody(configuration: Configuration) -> some View {
        HStack(spacing: 4) {
            configuration.icon.floeFont(size: 7, weight: .bold)
            configuration.title
        }
    }
}
