import SwiftUI

struct SidebarView: View {
    @Environment(Navigator.self) private var navigator
    @Environment(LibraryModel.self) private var library
    @Environment(PlayerModel.self) private var player
    @Environment(\.interfaceScale) private var scale
    /// Optional: the offscreen harnesses draw the sidebar without one.
    @Environment(UpdateModel.self) private var updates: UpdateModel?
    /// Optional for the same reason; without it the one account has no switcher.
    @Environment(MusicAccounts.self) private var accounts: MusicAccounts?
    /// One selection indicator, shared by every row, so it glides between them.
    @Namespace private var selection

    var body: some View {
        let metrics = SidebarMetrics(scale)
        let pinned = library.pinnedPlaylists
        VStack(alignment: .leading, spacing: 0) {
            ScrollView {
                // Lazy, so only rows on screen exist: with hundreds of playlists every
                // row's buttons were AppKit views that each mouse move and window
                // update walked, slowing scrolling everywhere in the window.
                LazyVStack(alignment: .leading, spacing: scale(2)) {
                    NavRow(title: "Home", systemImage: "house.fill", route: .home, selection: selection)
                    NavRow(title: "Songs", systemImage: "star.fill", route: .songs, selection: selection)
                    NavRow(title: "Albums", systemImage: "square.stack.fill", route: .albums, selection: selection)
                    // Built on Spotify's catalogue and rankings (`MusicService`).
                    if library.service.hasMix {
                        NavRow(title: "Mix", systemImage: "sparkles", route: .mix, selection: selection)
                    }
                    if library.service.hasRankings {
                        NavRow(title: "Stats", systemImage: "chart.bar.fill", route: .stats, selection: selection)
                    }

                    if !pinned.isEmpty {
                        GroupTitle(title: "Pinned Playlists", systemImage: "pin.fill")
                        ForEach(pinned) {
                            PlaylistRow(playlist: $0, selection: selection, showsSelection: true)
                        }
                    }
                    GroupTitle(title: "All Playlists", systemImage: "music.note.list")
                    ForEach(library.playlists) { playlist in
                        // A pinned playlist is listed twice; only its pinned row carries the indicator.
                        PlaylistRow(playlist: playlist, selection: selection,
                                    showsSelection: !library.isPinned(playlist.id))
                    }
                }
                // The first plate nests in the panel's corner: the same inset on top as at the sides.
                .padding([.horizontal, .bottom], metrics.inset)
                .padding(.top, metrics.inset - 1)
            }
            // Clear of the toolbar's edge, as the page's scroll view is (see MainView).
            .padding(.top, 1)
            .floeGlide(value: navigator.section)
            // A pin makes room for its row instead of the list jumping.
            .floeGlide(value: library.pinnedIDs)
            // A playlist played or added to rises to the top the same way.
            .floeGlide(value: library.playlists.map(\.id))
            .overlay(alignment: .bottom) {
                if let notice = library.notice {
                    NoticeLabel(notice: notice)
                        .padding(.horizontal, metrics.inset)
                        .padding(.bottom, metrics.inset)
                }
            }
            if let updates, updates.isEnabled, let release = updates.release {
                UpdateRow(version: release.version)
                    .padding(.horizontal, metrics.inset)
                    .padding(.bottom, metrics.inset)
            }
            Rectangle().fill(Theme.panelStroke).frame(height: 1)
            if let accounts {
                // One plate per account, in the order of their shortcuts (⌘1, ⌘2).
                VStack(spacing: scale(2)) {
                    ForEach(Array(MusicService.allCases.enumerated()), id: \.element) { index, service in
                        AccountPlate(service: service, library: accounts.library(service), number: index + 1)
                    }
                }
                .padding(metrics.inset)
            } else {
                AccountRow()
                    .padding(.horizontal, metrics.inset + metrics.padding)
                    .padding(.vertical, scale(12))
            }
        }
        // Playback starting from a playlist counts as using it, for the order
        // above. The sidebar is always mounted, under Now Playing too.
        .onChange(of: player.contextURI) { _, uri in library.notePlayed(contextURI: uri) }
    }
}

/// "Added to …" after a drop, or an edit's error, for a few seconds.
private struct NoticeLabel: View {
    let notice: LibraryNotice
    @Environment(LibraryModel.self) private var library
    @Environment(\.coverPalette) private var palette
    @Environment(\.interfaceScale) private var scale
    @ReducedMotion private var still

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: scale(6)) {
            Image(systemName: notice.isError ? "exclamationmark.triangle.fill" : "checkmark.circle.fill")
                .foregroundStyle(notice.isError ? Color.orange : palette.highlight)
            Text(notice.text)
                .foregroundStyle(.white)
                .lineLimit(4)
                .fixedSize(horizontal: false, vertical: true)
        }
        .floeFont(size: 12, weight: .medium)
        .padding(.horizontal, scale(10))
        .padding(.vertical, scale(7))
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color(white: 0.16), in: RoundedRectangle(cornerRadius: SidebarMetrics(scale).radius, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: SidebarMetrics(scale).radius, style: .continuous).strokeBorder(.white.opacity(0.08)))
        .shadow(color: .black.opacity(0.3), radius: 8, y: 3)
        .onTapGesture { library.dismissNotice() }
        .id(notice.id)
        .transition(still ? .opacity : .opacity.combined(with: .offset(y: scale(8))).combined(with: .scale(scale: 0.97)))
        .animation(still ? FloeMotion.fade : FloeMotion.enter, value: notice.id)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.updatesFrequently)
    }
}

/// The sidebar's guides. Plates sit a plate's inset (8 pt in Compact) in from
/// the panel's edges and round to the panel's radius less that, so their
/// corners nest in the panel's. Inside, every icon, cover and avatar shares one
/// column (28 pt in Compact) and every title starts on the same line after it.
private struct SidebarMetrics {
    let inset: CGFloat
    let padding: CGFloat
    let column: CGFloat
    let spacing: CGFloat
    let radius: CGFloat
    /// Covers nest inside a row's plate.
    let coverRadius: CGFloat

    init(_ scale: InterfaceScale) {
        inset = scale.plate
        padding = scale(4)
        column = scale(28)
        spacing = scale(8)
        radius = scale.corner - inset
        coverRadius = radius - padding
    }
}

private struct GroupTitle: View {
    let title: LocalizedStringKey
    let systemImage: String
    @Environment(\.interfaceScale) private var scale

    var body: some View {
        let metrics = SidebarMetrics(scale)
        HStack(spacing: metrics.spacing) {
            Image(systemName: systemImage).frame(width: metrics.column)
            Text(title).tracking(0.5).textCase(.uppercase)
        }
        .floeFont(size: 10.5, weight: .semibold)
        .foregroundStyle(Theme.tertiary)
        .padding(.horizontal, metrics.padding)
        .padding(.top, scale(20))
        .padding(.bottom, scale(4))
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
    }
}

/// The selected row's backdrop: a soft accent wash with a hairline edge. Rows
/// share one through `matchedGeometryEffect`, so selection glides.
private struct SelectionIndicator: View {
    @Environment(\.coverPalette) private var palette
    @Environment(\.interfaceScale) private var scale
    let namespace: Namespace.ID

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: SidebarMetrics(scale).radius, style: .continuous)
        shape
            .fill(Theme.selection)
            .overlay {
                LinearGradient(colors: [palette.accent.opacity(0.2), palette.accent.opacity(0.03)],
                               startPoint: .leading, endPoint: .trailing)
                    .clipShape(shape)
            }
            .overlay(shape.strokeBorder(.white.opacity(0.06)))
            .floeMatched("selection", in: namespace)
    }
}

/// Hover highlight, or the shared selection indicator when selected; an
/// accent ring while a dragged song is over the row.
private struct RowBackground: View {
    let selected: Bool
    let hovering: Bool
    let namespace: Namespace.ID
    var dropTarget = false
    @Environment(\.coverPalette) private var palette
    @Environment(\.interfaceScale) private var scale

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: SidebarMetrics(scale).radius, style: .continuous)
        ZStack {
            shape
                .fill(Theme.hover)
                .opacity((hovering || dropTarget) && !selected ? 1 : 0)
            if selected { SelectionIndicator(namespace: namespace) }
            shape.strokeBorder(palette.highlight, lineWidth: 1.5)
                .opacity(dropTarget ? 1 : 0)
        }
    }
}

private struct NavRow: View {
    @Environment(\.coverPalette) private var palette
    let title: LocalizedStringKey
    let systemImage: String
    let route: Route
    let selection: Namespace.ID
    @Environment(Navigator.self) private var navigator
    @Environment(\.interfaceScale) private var scale
    @ViewState private var hovering = false

    var body: some View {
        let selected = navigator.section == route
        let metrics = SidebarMetrics(scale)
        Button { navigator.select(route) } label: {
            HStack(spacing: metrics.spacing) {
                // Dimmed by opacity, not by colour: a colour animating under the
                // pointer draws the text again on every frame, an opacity fades its layer.
                Image(systemName: systemImage)
                    .floeFont(size: 13, weight: .medium)
                    .foregroundStyle(selected ? palette.highlight : .white)
                    .opacity(selected || hovering ? 1 : 0.62)
                    .frame(width: metrics.column)
                Text(title)
                    .floeFont(size: 13, weight: selected ? .semibold : .medium)
                    .foregroundStyle(.white)
                    .opacity(selected || hovering ? 1 : 0.62)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, metrics.padding)
            .frame(height: scale(32))
            .background(RowBackground(selected: selected, hovering: hovering, namespace: selection))
            .contentShape(Rectangle())
        }
        .buttonStyle(.floeRow)
        .onHover { hovering = $0 }
        .floeHover(hovering)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

/// Shown above the account while a newer Tint is out; opens Settings where it's installed.
private struct UpdateRow: View {
    let version: AppVersion
    @Environment(\.coverPalette) private var palette
    @Environment(\.interfaceScale) private var scale
    @Environment(\.openSettings) private var openSettings
    @ViewState private var hovering = false

    var body: some View {
        let metrics = SidebarMetrics(scale)
        Button { UpdateSection.show(openSettings) } label: {
            HStack(spacing: metrics.spacing) {
                Image(systemName: "arrow.down.circle.fill")
                    .floeFont(size: 13, weight: .medium)
                    .foregroundStyle(palette.highlight)
                    .frame(width: metrics.column)
                Text("Update to \(version.description)")
                    .floeFont(size: 12.5, weight: .medium)
                    .foregroundStyle(.white)
                    .opacity(hovering ? 1 : 0.8)
                    .lineLimit(1)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, metrics.padding)
            .frame(height: scale(32))
            .background {
                RoundedRectangle(cornerRadius: metrics.radius, style: .continuous)
                    .fill(Theme.hover)
                    .opacity(hovering ? 1 : 0.6)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.floeRow)
        .onHover { hovering = $0 }
        .floeHover(hovering)
    }
}

private struct PlaylistRow: View {
    @Environment(\.coverPalette) private var palette
    @ReducedMotion private var reduceMotion
    let playlist: PlaylistRef
    let selection: Namespace.ID
    let showsSelection: Bool
    @Environment(PlayerModel.self) private var player
    @Environment(LibraryModel.self) private var library
    @Environment(Navigator.self) private var navigator
    @Environment(\.interfaceScale) private var scale
    @ViewState private var hovering = false
    /// A song is being dragged over this row.
    @ViewState private var dropTarget = false

    var body: some View {
        let selected = navigator.section == .playlist(playlist.id)
        let playing = player.contextURI == playlist.uri && player.isPlaying
        let metrics = SidebarMetrics(scale)
        Button { navigator.select(.playlist(playlist.id)) } label: {
            HStack(spacing: metrics.spacing) {
                // The shadow sits behind the cover, only while it shows: rows at
                // rest carry no shadow layer.
                ArtworkView(images: playlist.images, size: metrics.column, cornerRadius: metrics.coverRadius)
                    .background {
                        if hovering || selected {
                            RoundedRectangle(cornerRadius: metrics.coverRadius).fill(Color(white: 0.11))
                                .shadow(color: .black.opacity(0.35), radius: 4, y: 2)
                                .transition(.opacity)
                        }
                    }
                Text(playlist.name)
                    .floeFont(size: 12.5, weight: selected ? .semibold : .regular)
                    .foregroundStyle(playing ? palette.highlight : .white)
                    .opacity(playing || selected || hovering ? 1 : 0.62)
                    .lineLimit(1)
                Spacer(minLength: 0)
                if playing {
                    LoopingSymbol.playing(pointSize: scale.text(10), color: palette.highlight, running: !reduceMotion)
                        .padding(.trailing, metrics.padding)
                        .transition(reduceMotion ? .opacity : .scale(scale: 0.6).combined(with: .opacity))
                }
            }
            .padding(metrics.padding)
            .background(RowBackground(selected: selected && showsSelection, hovering: hovering, namespace: selection,
                                      dropTarget: dropTarget))
            .contentShape(Rectangle())
        }
        .buttonStyle(.floeRow)
        .onHover { hovering = $0 }
        .floeHover(hovering)
        .floeHover(dropTarget)
        .floeState(value: playing, duration: 0.3)
        // Songs dragged from any list (or Spotify links from a browser) go into
        // playlists the user may edit; other rows don't light up and refuse them.
        .dropDestination(for: String.self) { texts, _ in
            let uris = TrackDrag.uris(in: texts)
            guard !uris.isEmpty, library.canEdit(playlist) else { return false }
            TrackDrag.current = nil
            Task { await library.add(uris, to: playlist.id) }
            return true
        } isTargeted: { over in
            dropTarget = over && library.canEdit(playlist)
        }
        .accessibilityAddTraits(selected ? .isSelected : [])
        .contextMenu {
            Button("Play") { player.play(PlayRequest(contextURI: playlist.uri)) }
            Button(library.isPinned(playlist.id) ? "Unpin" : "Pin to Sidebar") {
                library.togglePin(playlist.id)
            }
        }
    }
}

/// One account in the switcher at the foot of the sidebar: its service, who is
/// signed in, whether its music is the one playing. A click (or ⌘ and its
/// number) shows its library; the music keeps playing.
private struct AccountPlate: View {
    let service: MusicService
    let library: LibraryModel
    let number: Int
    @Environment(\.coverPalette) private var palette
    @Environment(PlayerModel.self) private var player
    @Environment(Navigator.self) private var navigator
    @Environment(\.interfaceScale) private var scale
    @ReducedMotion private var reduceMotion
    @ViewState private var hovering = false

    var body: some View {
        let metrics = SidebarMetrics(scale)
        let showing = navigator.service == service
        let playing = player.isPlaying && player.displayTrack.map { MusicService(uri: $0.uri) == service } == true
        let shape = RoundedRectangle(cornerRadius: metrics.radius, style: .continuous)
        HStack(spacing: metrics.spacing) {
            Button { navigator.show(service) } label: {
                HStack(spacing: metrics.spacing) {
                    ArtworkView(images: library.profile?.images, size: metrics.column, circle: true)
                        .overlay {
                            // No picture until signed in: the service's mark stands in.
                            if library.profile?.images?.isEmpty != false {
                                Image(systemName: service == .spotify ? "music.note" : "play.fill")
                                    .floeFont(size: 11, weight: .semibold)
                                    .foregroundStyle(Theme.secondary)
                            }
                        }
                        .overlay(alignment: .bottomTrailing) {
                            Circle().fill(statusColor)
                                .frame(width: scale(9), height: scale(9))
                                .overlay(Circle().strokeBorder(Color(white: 0.12), lineWidth: 2))
                                .offset(x: 2, y: 2)
                        }
                    VStack(alignment: .leading, spacing: scale(1)) {
                        Text(verbatim: service.name)
                            .floeFont(size: 12.5, weight: .semibold)
                            .lineLimit(1)
                        Text(status).floeFont(size: 11).foregroundStyle(Theme.secondary)
                            .lineLimit(1)
                    }
                    .foregroundStyle(.white)
                    .opacity(showing || hovering ? 1 : 0.62)
                    Spacer(minLength: 0)
                    if playing {
                        LoopingSymbol.playing(pointSize: scale.text(10), color: palette.highlight, running: !reduceMotion)
                    }
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.floeRow)
            .help("Show the \(service.name) library (⌘\(number))")
            if showing {
                menu
            } else {
                Text(verbatim: "⌘\(number)").floeFont(size: 11).foregroundStyle(Theme.tertiary)
                    .padding(.trailing, metrics.padding)
            }
        }
        .padding(metrics.padding)
        .background {
            ZStack {
                shape.fill(Theme.hover).opacity(hovering && !showing ? 1 : 0)
                shape.fill(Theme.selection).opacity(showing ? 1 : 0)
            }
        }
        .onHover { hovering = $0 }
        .floeHover(hovering)
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(showing ? .isSelected : [])
    }

    private var menu: some View {
        Menu {
            Button("Reload Library") { Task { await library.refresh() } }
            Divider()
            switch service {
            case .spotify:
                Button("Disconnect Library") { Task { await library.disconnect() } }
                Button("Log Out of Spotify") {
                    player.logOut()
                    Task { await library.disconnect() }
                }
            case .youtubeMusic:
                Button("Sign Out of YouTube Music") { Task { await library.disconnect() } }
            }
        } label: {
            Image(systemName: "ellipsis.circle")
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .fixedSize()
        .help("Account")
        .accessibilityLabel("Account")
    }

    /// Spotify's dot follows its playback session, as it always has; YouTube
    /// Music has no session to lose, only a sign-in.
    private var statusColor: Color {
        switch service {
        case .spotify: player.isConnected ? palette.accent : .orange
        case .youtubeMusic: library.connection == .connected ? palette.accent : Color(white: 0.45)
        }
    }

    private var status: String {
        switch service {
        case .spotify:
            if !player.isConnected { return L10n.string("Reconnecting…") }
            return library.profile?.displayName ?? player.username ?? L10n.string("Connected")
        case .youtubeMusic:
            switch library.connection {
            case .connected: return library.profile?.displayName ?? L10n.string("Connected")
            case .connecting: return L10n.string("Signing in…")
            case .checking, .disconnected: return L10n.string("Not signed in")
            case .failed: return L10n.string("Sign in again")
            }
        }
    }
}

private struct AccountRow: View {
    @Environment(\.coverPalette) private var palette
    @Environment(PlayerModel.self) private var player
    @Environment(LibraryModel.self) private var library
    @Environment(\.interfaceScale) private var scale

    var body: some View {
        let metrics = SidebarMetrics(scale)
        HStack(spacing: metrics.spacing) {
            ArtworkView(images: library.profile?.images, size: metrics.column, circle: true)
                .overlay(alignment: .bottomTrailing) {
                    // Connection status sits on the avatar, like a presence dot.
                    Circle().fill(statusColor)
                        .frame(width: scale(9), height: scale(9))
                        .overlay(Circle().strokeBorder(Color(white: 0.12), lineWidth: 2))
                        .offset(x: 2, y: 2)
                }
            VStack(alignment: .leading, spacing: scale(1)) {
                Text(library.profile?.displayName ?? player.username ?? "")
                    .floeFont(size: 12.5, weight: .semibold)
                    .lineLimit(1)
                Text(statusText).floeFont(size: 11).foregroundStyle(Theme.secondary)
                    .contentTransition(.opacity)
            }
            Spacer(minLength: 0)
            Menu {
                Button("Reload Library") { Task { await library.refresh() } }
                Divider()
                Button("Disconnect Library") { Task { await library.disconnect() } }
                Button("Log Out of Spotify") {
                    player.logOut()
                    Task { await library.disconnect() }
                }
            } label: {
                Image(systemName: "ellipsis.circle")
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
            .help("Account")
            .accessibilityLabel("Account")
        }
        .floeState(value: player.isConnected, duration: 0.3)
        .accessibilityElement(children: .contain)
    }

    private var statusColor: Color {
        player.isConnected ? palette.accent : .orange
    }

    private var statusText: LocalizedStringKey {
        player.isConnected ? "Connected" : "Reconnecting…"
    }
}
