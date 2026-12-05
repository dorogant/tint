import SwiftUI

/// Spotify's "Add to playlist" sheet, opened from a song's save button once the
/// song is saved somewhere. Ticks only stage changes; Done sends them, Cancel,
/// Escape or a click outside drops them.
struct AddToPlaylistSheet: View {
    let uri: String
    /// The song's title, for naming a new playlist; looked up when not given.
    var songTitle: String?
    let dismiss: () -> Void

    @Environment(LibraryModel.self) private var library
    @Environment(\.coverPalette) private var palette
    @Environment(\.interfaceScale) private var scale
    @ViewState private var staging: PlaylistStaging?
    @ViewState private var query = ""
    @ViewState private var creating = false
    @ViewState private var applying = false
    @ViewState private var error: String?

    var body: some View {
        let staging = staging ?? PlaylistStaging(saved: [])
        let editable = library.editablePlaylists.filter(matches)
        let savedIn = editable.filter { staging.isSavedIn($0.id) }
        let others = editable.filter { !staging.isSavedIn($0.id) }
        VStack(alignment: .leading, spacing: 0) {
            Text("Add to playlist")
                .floeFont(size: 16, weight: .bold)
                .accessibilityAddTraits(.isHeader)
                .padding(.bottom, scale(12))
            SheetSearchField(text: $query)
                .padding(.bottom, scale(8))
            NewPlaylistRow(creating: creating) { createPlaylist() }
                .disabled(creating || applying)
            Divider().padding(.vertical, scale(8))
            ScrollView {
                LazyVStack(alignment: .leading, spacing: scale(2)) {
                    SheetSectionTitle(title: "Saved in")
                    if matches(name: L10n.string("Liked Songs")) {
                        PlaylistChoiceRow(name: L10n.string("Liked Songs"), count: library.likedCount,
                                          ticked: staging.isTicked(PlaylistStaging.liked), loading: false) {
                            LikedCover(size: scale(36), cornerRadius: scale(5), symbol: "heart.fill")
                        } toggle: { toggle(PlaylistStaging.liked) }
                    }
                    ForEach(savedIn) { row($0, staging) }
                    if !others.isEmpty {
                        SheetSectionTitle(title: "Recently updated").padding(.top, scale(8))
                        ForEach(others) { row($0, staging) }
                    }
                }
                .padding(.trailing, scale(4))
            }
            .frame(height: scale(300))
            Divider().padding(.vertical, scale(8))
            footer(staging)
        }
        .padding(scale(16))
        .frame(width: scale(320))
        .disabled(applying)
        .task {
            if self.staging == nil { self.staging = PlaylistStaging(saved: initiallySaved()) }
            library.requestLikedState(uri)
            await library.loadContents()
        }
        // Contents and liked state that arrive after opening tick their rows.
        .onChange(of: library.contentsRevision) { learn() }
        .onChange(of: library.isLiked(uri)) { _, liked in
            if liked == true { self.staging?.learned(PlaylistStaging.liked, contains: true) }
        }
    }

    private func row(_ playlist: PlaylistRef, _ staging: PlaylistStaging) -> some View {
        PlaylistChoiceRow(name: playlist.name, count: playlist.itemCount, ticked: staging.isTicked(playlist.id),
                          loading: library.loadingContents.contains(playlist.id)) {
            ArtworkView(images: playlist.images, size: scale(36), cornerRadius: scale(5))
        } toggle: { toggle(playlist.id) }
    }

    @ViewBuilder
    private func footer(_ staging: PlaylistStaging) -> some View {
        HStack(spacing: scale(8)) {
            if let error {
                Image(systemName: "exclamationmark.triangle").foregroundStyle(.orange)
                Text(error).floeFont(size: 11).foregroundStyle(.orange).lineLimit(3)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 0)
            if applying { ProgressView().controlSize(.small) }
            Button("Cancel", action: dismiss)
                .keyboardShortcut(.cancelAction)
            // Done appears once something changed; until then Cancel is all there is.
            if staging.hasChanges {
                Button("Done") { apply(staging) }
                    .buttonStyle(.borderedProminent)
                    .tint(palette.accent)
                    .keyboardShortcut(.defaultAction)
                    .transition(.opacity)
            }
        }
        .floeState(value: staging.hasChanges)
    }

    private func matches(_ playlist: PlaylistRef) -> Bool { matches(name: playlist.name) }

    private func matches(name: String) -> Bool {
        let text = query.trimmingCharacters(in: .whitespaces)
        return text.isEmpty || name.localizedCaseInsensitiveContains(text)
    }

    private func initiallySaved() -> Set<String> {
        var saved = library.contents.playlists(containing: uri).filter { id in
            library.playlist(id).map { library.contents.fresh(id, snapshot: $0.snapshotID) != nil } ?? false
        }
        if library.isLiked(uri) == true { saved.insert(PlaylistStaging.liked) }
        return saved
    }

    private func learn() {
        for playlist in library.editablePlaylists where library.contents.fresh(playlist.id, snapshot: playlist.snapshotID) != nil {
            staging?.learned(playlist.id, contains: library.contents.contains(uri, in: playlist.id))
        }
    }

    private func toggle(_ id: String) {
        error = nil
        staging?.toggle(id)
    }

    private func createPlaylist() {
        creating = true
        error = nil
        Task {
            if let created = await library.createPlaylist(with: uri, songTitle: songTitle) {
                staging?.settled(created.id, contains: true)
            } else {
                error = library.notice?.text
            }
            creating = false
        }
    }

    private func apply(_ staging: PlaylistStaging) {
        applying = true
        error = nil
        Task {
            let failure = await library.apply(staging, for: uri)
            applying = false
            if let failure { error = failure } else { dismiss() }
        }
    }
}

private struct SheetSearchField: View {
    @Binding var text: String
    @Environment(\.coverPalette) private var palette
    @Environment(\.interfaceScale) private var scale
    @FocusState private var focused: Bool

    var body: some View {
        HStack(spacing: scale(6)) {
            Image(systemName: "magnifyingglass").foregroundStyle(focused ? Theme.secondary : Theme.tertiary)
            TextField("Find a playlist", text: $text).textFieldStyle(.plain).focused($focused)
            if !text.isEmpty {
                Button { text = "" } label: { Image(systemName: "xmark.circle.fill") }
                    .buttonStyle(.plain).foregroundStyle(Theme.tertiary)
                    .help("Clear")
            }
        }
        .floeFont(size: 12)
        .padding(.horizontal, scale(10))
        .frame(height: scale(28))
        .background(.white.opacity(focused ? 0.1 : 0.07), in: Capsule())
        .overlay(Capsule().strokeBorder(focused ? palette.accent.opacity(0.5) : .clear))
        .floeState(value: focused)
    }
}

private struct SheetSectionTitle: View {
    let title: LocalizedStringKey
    @Environment(\.interfaceScale) private var scale

    var body: some View {
        Text(title)
            .floeFont(size: 11, weight: .semibold)
            .foregroundStyle(Theme.tertiary)
            .padding(.horizontal, scale(8))
            .padding(.vertical, scale(4))
            .accessibilityAddTraits(.isHeader)
    }
}

private struct NewPlaylistRow: View {
    let creating: Bool
    let action: () -> Void
    @Environment(\.interfaceScale) private var scale
    @ViewState private var hovering = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: scale(10)) {
                RoundedRectangle(cornerRadius: scale(5), style: .continuous)
                    .fill(.white.opacity(0.1))
                    .frame(width: scale(36), height: scale(36))
                    .overlay {
                        if creating {
                            ProgressView().controlSize(.small)
                        } else {
                            Image(systemName: "plus").floeFont(size: 15, weight: .semibold)
                        }
                    }
                Text("New playlist").floeFont(size: 13, weight: .medium)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, scale(8))
            .frame(height: scale(48))
            .background(SheetRowPlate(hovering: hovering))
            .contentShape(Rectangle())
        }
        .buttonStyle(.floeRow)
        .onHover { hovering = $0 }
        .floeHover(hovering)
    }
}

private struct PlaylistChoiceRow<Cover: View>: View {
    let name: String
    let count: Int?
    let ticked: Bool
    /// The playlist's songs are still being read: a quiet spinner stands in for the tick.
    let loading: Bool
    @ViewBuilder let cover: () -> Cover
    let toggle: () -> Void
    @Environment(\.coverPalette) private var palette
    @Environment(\.interfaceScale) private var scale
    @ReducedMotion private var still
    @ViewState private var hovering = false

    var body: some View {
        Button(action: toggle) {
            HStack(spacing: scale(10)) {
                cover()
                VStack(alignment: .leading, spacing: scale(2)) {
                    Text(name).floeFont(size: 13, weight: .medium).lineLimit(1)
                    if let count {
                        Text(L10n.string("\(count) songs")).floeFont(size: 11).secondaryText()
                    }
                }
                Spacer(minLength: 0)
                ZStack {
                    if loading {
                        ProgressView().controlSize(.small).opacity(0.6)
                    } else {
                        Image(systemName: ticked ? "checkmark.circle.fill" : "circle")
                            .floeFont(size: 18)
                            .foregroundStyle(ticked ? palette.highlight : Theme.tertiary)
                            .contentTransition(still ? .opacity : .symbolEffect(.replace))
                    }
                }
                .frame(width: scale(24))
            }
            .padding(.horizontal, scale(8))
            .frame(height: scale(48))
            .background(SheetRowPlate(hovering: hovering))
            .contentShape(Rectangle())
        }
        .buttonStyle(.floeRow)
        .disabled(loading)
        .onHover { hovering = $0 }
        .floeHover(hovering)
        .accessibilityAddTraits(ticked ? .isSelected : [])
    }
}

private struct SheetRowPlate: View {
    let hovering: Bool
    @Environment(\.interfaceScale) private var scale

    var body: some View {
        RoundedRectangle(cornerRadius: scale(8), style: .continuous)
            .fill(Theme.hover)
            .opacity(hovering ? 1 : 0)
    }
}
