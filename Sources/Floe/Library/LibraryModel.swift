import Foundation
import Observation
import os

/// The user's library as the UI sees it: profile, playlists (with pins), Home
/// shelves and which tracks are liked. One per account: Spotify's is backed by
/// the Web API, YouTube Music's by Tint's helper, both as a `MusicCatalog`.
@MainActor
@Observable
final class LibraryModel {
    enum Connection: Equatable { case checking, disconnected, connecting, connected, failed(String) }

    private(set) var connection: Connection = .checking
    private(set) var profile: UserProfile?
    /// The user's playlists, most recent first (`PlaylistOrder.recent`).
    private(set) var playlists: [PlaylistRef] = []
    /// As the Web API listed them; `playlists` is this re-sorted.
    @ObservationIgnored private var listedPlaylists: [PlaylistRef] = []
    @ObservationIgnored private var recency: PlaylistRecency
    private(set) var pinnedIDs: [String]
    private(set) var recent: [PlayHistory] = []
    /// Top artists as Spotify ranks them, hidden ones included.
    private(set) var topArtists: [Artist] = []
    /// Artists the user hid from the Top Artists shelf. Spotify can't drop an
    /// artist from its ranking, so this only filters Tint's shelf.
    private(set) var hiddenArtists: [HiddenArtist]
    private(set) var savedAlbums: [AlbumRef] = []
    /// Whether the list above is the answer yet, so an empty one isn't taken for "none saved".
    enum SavedAlbumsState { case loading, loaded, failed }
    private(set) var savedAlbumsState = SavedAlbumsState.loading
    private(set) var loadError: String?
    /// Bumped when Liked Songs changes, so its page reloads.
    private(set) var likedRevision = 0
    /// Songs in Liked Songs, for the Add-to-playlist sheet; asked for when it first opens.
    private(set) var likedCount: Int?
    /// A short confirmation or error after an edit ("Added to …").
    private(set) var notice: LibraryNotice?
    @ObservationIgnored private var noticeTask: Task<Void, Never>?
    /// Bumped when the cached contents of a playlist change; only the sheet reads it.
    private(set) var contentsRevision = 0
    /// Playlists whose songs are being read for the sheet.
    private(set) var loadingContents: Set<String> = []
    /// Which songs each editable playlist holds, read when the sheet first
    /// opens and kept per `snapshot_id`, in memory only.
    @ObservationIgnored private(set) var contents = PlaylistContentsCache()
    /// Every song of every cached playlist, so a save button can show a song as saved.
    @ObservationIgnored private var memberURIs: Set<String> = []

    @ObservationIgnored let api: any MusicCatalog
    /// The service this library is an account of.
    @ObservationIgnored let service: MusicService
    @ObservationIgnored private var refreshID = 0
    @ObservationIgnored private var accountID = 0
    @ObservationIgnored private let onAccountReset: () -> Void
    @ObservationIgnored private var pendingWrites: [UUID: () -> Void] = [:]
    /// Liked state per track URI, each observed on its own: a batch of answers
    /// redraws only the rows whose star changed, not every visible row.
    /// Bounded so multi-day browsing sessions don't retain every track ever seen.
    @ObservationIgnored private var liked: [String: LikedState] = [:]
    @ObservationIgnored private var likedOrder: [String] = []
    private static let likedCapacity = 4000
    /// Waiting for the next batch, in the order rows appeared.
    @ObservationIgnored private var likedQueue: [String] = []
    /// Queued or being checked: a row that scrolls away and back meanwhile
    /// doesn't ask again.
    @ObservationIgnored private var likedAsked: Set<String> = []
    @ObservationIgnored private var likedFlush: Task<Void, Never>?
    @ObservationIgnored private let log = Logger(subsystem: "com.antonchurchyn.floe", category: "library")

    /// Keeps the playlists' order in the service's own file.
    convenience init(api: any MusicCatalog, onAccountReset: @escaping () -> Void = {}) {
        self.init(api: api, recencyFile: PlaylistRecency.defaultFile(for: api.service), onAccountReset: onAccountReset)
    }

    init(api: any MusicCatalog, recencyFile: URL?, onAccountReset: @escaping () -> Void = {}) {
        self.api = api
        service = api.service
        self.onAccountReset = onAccountReset
        recency = PlaylistRecency(file: recencyFile)
        pinnedIDs = UserDefaults.standard.stringArray(forKey: Self.key(Self.pinnedKey, api.service)) ?? []
        hiddenArtists = UserDefaults.standard.data(forKey: Self.key(Self.hiddenArtistsKey, api.service))
            .flatMap { try? JSONDecoder().decode([HiddenArtist].self, from: $0) } ?? []
    }

    /// Spotify's settings keep the names they had before there were two services.
    private static func key(_ name: String, _ service: MusicService) -> String {
        service == .spotify ? name : "\(name).\(service.scheme)"
    }

    var pinnedPlaylists: [PlaylistRef] {
        pinnedIDs.compactMap { id in playlists.first { $0.id == id } }
    }

    func start() async {
        guard connection == .checking else { return }
        await api.setAuthorizationExpiredHandler { [weak self] in
            guard let self else { return }
            self.connection = .failed(self.service == .spotify
                ? L10n.string("Spotify authorization expired. Reconnect your library.")
                : L10n.string("The YouTube Music sign-in expired. Sign in again."))
        }
        let authorized = await api.isAuthorized
        guard connection == .checking else { return }
        connection = authorized ? .connected : .disconnected
        if connection == .connected { await refresh() }
    }

    /// One-time browser consent for Tint's own developer app (the Web API
    /// client), or YouTube Music's sign-in window.
    func connect() async {
        resetAccount()
        let account = accountID
        connection = .connecting
        do {
            try await api.authorize()
            guard account == accountID else { return }
            connection = .connected
            await refresh()
        } catch is CancellationError {
            if account == accountID { connection = .disconnected }
        } catch {
            if account == accountID { connection = .failed(error.localizedDescription) }
        }
    }

    func disconnect() async {
        resetAccount()
        connection = .disconnected
        await api.signOut()
    }

    // Reconnecting after authorization expires can select another account
    // without an explicit disconnect. Invalidate both paths before suspending.
    private func resetAccount() {
        accountID += 1
        refreshID += 1
        for cancel in pendingWrites.values { cancel() }
        pendingWrites.removeAll()
        onAccountReset()
        loadError = nil
        dismissNotice()
        profile = nil
        playlists = []
        listedPlaylists = []
        contents.clear()
        memberURIs = []
        contentsRevision += 1
        loadingContents = []
        likedCount = nil
        recent = []
        topArtists = []
        savedAlbums = []
        savedAlbumsState = .loading
        likedFlush?.cancel()
        likedFlush = nil
        likedQueue = []
        likedAsked = []
        for state in liked.values {
            state.value = nil
            state.inPlaylist = false
        }
        liked = [:]
        likedOrder = []
    }

    // One edit can span several HTTP requests (100 songs per page, or a
    // rate-limit retry). Stop those too, not just the final UI update.
    private func write<T: Sendable>(_ operation: @escaping @Sendable (any MusicCatalog) async throws -> T) async throws -> T {
        let id = UUID()
        let task = Task { [api] in try await operation(api) }
        pendingWrites[id] = { task.cancel() }
        defer { pendingWrites[id] = nil }
        return try await withTaskCancellationHandler {
            try await task.value
        } onCancel: {
            task.cancel()
        }
    }

    /// Everything loads at once and shows as it arrives: Home's shelves don't
    /// wait for the last page of a long playlist list.
    func refresh() async {
        refreshID += 1
        let request = refreshID
        loadError = nil
        await withDiscardingTaskGroup { group in
            group.addTask { await self.loadAccount(request) }
            // Home shelves are optional: show what loads.
            group.addTask { await self.loadRecent(request) }
            group.addTask { await self.loadTopArtists(request) }
            group.addTask { await self.loadSavedAlbums(request) }
        }
    }

    private func loadRecent(_ request: Int) async {
        guard let plays = try? await api.recentlyPlayed(), current(request) else { return }
        recent = plays
        noteRecentContexts(plays)
    }
    /// A refresh may outlive a sign-out or be overtaken by a newer refresh.
    private func current(_ request: Int) -> Bool { request == refreshID && !Task.isCancelled }

    private func loadTopArtists(_ request: Int) async {
        guard let artists = try? await api.topArtists(), current(request) else { return }
        topArtists = artists
    }

    /// A refresh that fails keeps the albums already shown.
    private func loadSavedAlbums(_ request: Int) async {
        do {
            let albums = try await api.savedAlbums()
            guard current(request) else { return }
            savedAlbums = albums
            savedAlbumsState = .loaded
        } catch {
            guard current(request) else { return }
            log.error("Saved albums failed: \(error.localizedDescription, privacy: .public)")
            // With albums from an earlier load on screen there is nothing to report.
            if savedAlbums.isEmpty { savedAlbumsState = .failed }
        }
    }

    private func loadAccount(_ request: Int) async {
        async let me = api.me()
        async let lists = api.myPlaylists()
        do {
            let account = try await me
            guard current(request) else { return }
            profile = account
            let playlists = try await lists
            guard current(request) else { return }
            setListedPlaylists(playlists)
        } catch TokenError.notAuthorized {
            if current(request) { connection = .disconnected }
        } catch {
            // The sign-in may have been turned down on the way (YouTube Music says so per request).
            let authorized = await api.isAuthorized
            guard current(request) else { return }
            if authorized { loadError = error.localizedDescription } else if connection == .connected { connection = .disconnected }
        }
    }

    /// Development Mode lists tracks only for playlists the user owns or
    /// collaborates on. YouTube Music lists any.
    func canListItems(of playlist: PlaylistRef) -> Bool {
        service != .spotify || playlist.owner.id == profile?.id || playlist.collaborative == true
    }

    /// The same playlists are the ones the user may change, where Tint can change playlists at all.
    func canEdit(_ playlist: PlaylistRef) -> Bool {
        service.editsPlaylists && (playlist.owner.id == profile?.id || playlist.collaborative == true)
    }

    /// The playlists the user may add songs to, most recent first.
    var editablePlaylists: [PlaylistRef] { playlists.filter(canEdit) }

    func playlist(_ id: String) -> PlaylistRef? { listedPlaylists.first { $0.id == id } }

    // MARK: - Recency

    private func setListedPlaylists(_ list: [PlaylistRef]) {
        listedPlaylists = list
        resort()
    }

    /// Writes `playlists` only when the order or a playlist changed.
    private func resort() {
        let ordered = PlaylistOrder.recent(listedPlaylists, dates: recency.dates)
        if ordered != playlists { playlists = ordered }
    }

    private func noteRecency(_ id: String, at date: Date = Date()) {
        guard recency.note(id, at: date) else { return }
        recency.save()
        resort()
    }

    /// Playback started with a context; a playlist of the user's moves to the top.
    func notePlayed(contextURI: String?) {
        guard let id = PlaylistOrder.playlistID(of: contextURI), playlist(id) != nil else { return }
        noteRecency(id)
    }

    /// `me/player/recently-played` names the playlists songs were played from, with when.
    private func noteRecentContexts(_ plays: [PlayHistory]) {
        var changed = false
        for play in plays {
            guard let context = play.context, context.type == "playlist", let date = play.playedAt,
                  let id = PlaylistOrder.playlistID(of: context.uri) else { continue }
            changed = recency.note(id, at: date) || changed
        }
        guard changed else { return }
        recency.save()
        resort()
    }

    // MARK: - Pins

    private static let pinnedKey = "pinnedPlaylists"

    func isPinned(_ id: String) -> Bool { pinnedIDs.contains(id) }

    func togglePin(_ id: String) {
        if let index = pinnedIDs.firstIndex(of: id) {
            pinnedIDs.remove(at: index)
        } else {
            pinnedIDs.append(id)
        }
        UserDefaults.standard.set(pinnedIDs, forKey: Self.key(Self.pinnedKey, service))
    }

    // MARK: - Hidden top artists

    private static let hiddenArtistsKey = "hiddenTopArtists"
    /// The shelf shows this many; more are fetched so hiding one leaves it full.
    static let topArtistsShown = 12

    /// The Top Artists shelf: Spotify's ranking without the hidden artists.
    var shownTopArtists: [Artist] {
        let hidden = Set(hiddenArtists.map(\.uri))
        return Array(topArtists.filter { !hidden.contains($0.uri) }.prefix(Self.topArtistsShown))
    }

    func hide(_ artist: Artist) {
        guard !hiddenArtists.contains(where: { $0.uri == artist.uri }) else { return }
        hiddenArtists.append(HiddenArtist(uri: artist.uri, name: artist.name))
        saveHiddenArtists()
    }

    func unhide(_ artist: HiddenArtist) {
        hiddenArtists.removeAll { $0.uri == artist.uri }
        saveHiddenArtists()
    }

    private func saveHiddenArtists() {
        UserDefaults.standard.set(try? JSONEncoder().encode(hiddenArtists), forKey: Self.key(Self.hiddenArtistsKey, service))
    }

    // MARK: - Liked songs

    /// nil until checked; rows call `requestLikedState` when they appear.
    /// Reading it observes this track's state only.
    func isLiked(_ uri: String) -> Bool? { likedState(uri).value }

    func markLiked(_ uris: [String]) {
        for uri in uris { setLiked(uri, true) }
    }

    /// Rows still waiting for an answer beyond this many were flung past long
    /// ago; they ask again if they come back.
    private static let likedBacklog = 120

    /// Batches visible rows into `contains` calls (≤40 URIs each).
    func requestLikedState(_ uri: String) {
        guard service.id(in: uri, "track") != nil, liked[uri]?.value == nil, connection == .connected,
              likedAsked.insert(uri).inserted else { return }
        likedQueue.append(uri)
        guard likedFlush == nil else { return }
        // One call at a time until the queue is empty, the rows that appeared
        // last first: those are the ones on screen. The task stays the only one
        // while it runs, so a long scroll can't start a new batch every 250 ms
        // beside it and run into Spotify's rate limit.
        likedFlush = Task {
            try? await Task.sleep(for: .milliseconds(250))
            while !Task.isCancelled, !likedQueue.isEmpty {
                if likedQueue.count > Self.likedBacklog {
                    let stale = likedQueue.prefix(likedQueue.count - Self.likedBacklog)
                    likedAsked.subtract(stale)
                    likedQueue.removeFirst(stale.count)
                }
                let chunk = Array(likedQueue.suffix(40))
                likedQueue.removeLast(chunk.count)
                await checkLiked(chunk)
            }
            if !Task.isCancelled { likedFlush = nil }
        }
    }

    private func checkLiked(_ uris: [String]) async {
        let account = accountID
        defer { if account == accountID { likedAsked.subtract(uris) } }
        do {
            let answer = try await api.libraryContains(uris)
            guard account == accountID, !Task.isCancelled else { return }
            // A tap on the heart while this batch was in flight is newer.
            for (uri, flag) in answer where liked[uri]?.value == nil { setLiked(uri, flag) }
        } catch {
            log.error("Liked check failed: \(error.localizedDescription, privacy: .public)")
        }
    }

    /// Optimistic toggle; reverts if Spotify refuses.
    func toggleLike(_ uri: String) async {
        let account = accountID
        do {
            try await setLike(uri, !(isLiked(uri) ?? false))
        } catch {
            guard account == accountID else { return }
            showNotice(error.localizedDescription, isError: true)
        }
    }

    /// Saves or unsaves a song, showing the change at once and taking it back
    /// if Spotify refuses.
    private func setLike(_ uri: String, _ value: Bool) async throws {
        let account = accountID
        setLiked(uri, value)
        likedCount = likedCount.map { max(0, $0 + (value ? 1 : -1)) }
        do {
            if value {
                try await write { try await $0.saveToLibrary([uri]) }
            } else {
                try await write { try await $0.removeFromLibrary([uri]) }
            }
            guard account == accountID else { return }
            likedRevision += 1
        } catch {
            guard account == accountID else { return }
            setLiked(uri, !value)
            likedCount = likedCount.map { max(0, $0 + (value ? -1 : 1)) }
            throw error
        }
    }

    /// Whether the song is saved anywhere Tint knows of: Liked Songs, or a
    /// playlist whose songs are already cached. nil until its liked state is
    /// known and no cached playlist holds it. Reading it observes this track only.
    func isSaved(_ uri: String) -> Bool? {
        let state = likedState(uri)
        return state.inPlaylist ? true : state.value
    }

    private func likedState(_ uri: String) -> LikedState {
        if let state = liked[uri] { return state }
        let state = LikedState()
        state.inPlaylist = memberURIs.contains(uri)
        liked[uri] = state
        likedOrder.append(uri)
        if liked.count > Self.likedCapacity {
            let drop = Self.likedCapacity / 10
            let evicted = likedOrder.prefix(drop)
            for key in evicted { liked[key] = nil }
            likedOrder.removeFirst(evicted.count)
        }
        return state
    }

    /// Writes only a change, so an answer that confirms what's shown redraws nothing.
    private func setLiked(_ uri: String, _ value: Bool) {
        let state = likedState(uri)
        if state.value != value { state.value = value }
    }

    // MARK: - Notices

    func showNotice(_ text: String, isError: Bool = false) {
        notice = LibraryNotice(text: text, isError: isError)
        noticeTask?.cancel()
        // One sleeping task per notice, not a clock: it ends when the notice goes.
        noticeTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(isError ? 6 : Self.noticeSeconds))
            guard !Task.isCancelled else { return }
            self?.notice = nil
        }
    }

    /// How long a confirmation stays; the layout harness lengthens it to capture one.
    static var noticeSeconds: Double = 2.5

    func dismissNotice() {
        noticeTask?.cancel()
        notice = nil
    }

    // MARK: - Playlist contents (for the Add-to-playlist sheet)

    /// Reads the songs of every editable playlist not cached at its current
    /// snapshot, four at a time, and the size of Liked Songs. The sheet calls
    /// it when it opens; rows never do, so drawing a list asks for nothing.
    func loadContents() async {
        let account = accountID
        if likedCount == nil {
            let count = try? await api.savedTrackCount()
            guard account == accountID, !Task.isCancelled else { return }
            if likedCount == nil { likedCount = count }
        }
        let targets = editablePlaylists.filter {
            contents.fresh($0.id, snapshot: $0.snapshotID) == nil && !loadingContents.contains($0.id)
        }
        guard !targets.isEmpty else { return }
        loadingContents.formUnion(targets.map(\.id))
        var pending = targets.makeIterator()
        await withTaskGroup(of: (PlaylistRef, [String]?).self) { group in
            func ask(_ playlist: PlaylistRef) {
                let api = self.api
                group.addTask { (playlist, try? await api.playlistURIs(playlist.id)) }
            }
            for _ in 0..<Self.contentReadsAtOnce { if let next = pending.next() { ask(next) } }
            while let (playlist, uris) = await group.next() {
                guard account == accountID else { group.cancelAll(); return }
                loadingContents.remove(playlist.id)
                if Task.isCancelled {
                    while let next = pending.next() { loadingContents.remove(next.id) }
                    continue
                }
                // A playlist that changed while it was read is read again next time.
                if let uris, let current = self.playlist(playlist.id), current.snapshotID == playlist.snapshotID {
                    contents.store(playlist.id, PlaylistContents(snapshotID: playlist.snapshotID ?? "", uris: uris))
                    contentsChanged()
                }
                if let next = pending.next() { ask(next) }
            }
        }
    }

    /// Spotify rate-limits bursts; a library of thirty playlists still reads in a few seconds.
    private static let contentReadsAtOnce = 4

    /// What the sheet opens with ticked: Liked Songs if the song is liked, and
    /// every playlist whose songs, cached at its current snapshot, include it.
    func savedTargets(for uri: String) -> Set<String> {
        var saved = contents.playlists(containing: uri).filter { id in
            playlist(id).map { contents.fresh(id, snapshot: $0.snapshotID) != nil } ?? false
        }
        if isLiked(uri) == true { saved.insert(PlaylistStaging.liked) }
        return saved
    }

    /// Brings every on-screen save button in line with the cache.
    private func contentsChanged() {
        memberURIs = contents.allURIs
        contentsRevision += 1
        for (uri, state) in liked {
            let member = memberURIs.contains(uri)
            if state.inPlaylist != member { state.inPlaylist = member }
        }
    }

    /// The playlist page read the playlist itself: its snapshot is the newest known.
    func noteListed(_ playlist: PlaylistRef) {
        guard let index = listedPlaylists.firstIndex(where: { $0.id == playlist.id }) else { return }
        var listed = listedPlaylists[index]
        guard listed.snapshotID != playlist.snapshotID || listed.itemCount != playlist.itemCount else { return }
        listed.snapshotID = playlist.snapshotID
        listed.itemCount = playlist.itemCount
        listedPlaylists[index] = listed
        resort()
    }

    private func updateListed(_ id: String, snapshot: String?, countChange: Int) {
        guard let index = listedPlaylists.firstIndex(where: { $0.id == id }) else { return }
        if let snapshot, !snapshot.isEmpty { listedPlaylists[index].snapshotID = snapshot }
        if countChange != 0 { listedPlaylists[index].itemCount = max(0, (listedPlaylists[index].itemCount ?? 0) + countChange) }
        resort()
    }

    func snapshot(of id: String) -> String? {
        playlist(id)?.snapshotID.flatMap { $0.isEmpty ? nil : $0 }
    }

    // MARK: - Editing playlists

    /// Editing needs two scopes the first login didn't ask for. Asked for on
    /// the first edit, never at launch; false (with a notice) if the user says no.
    private func ensureEditing(announce: Bool = true) async -> Bool {
        let account = accountID
        // Only Spotify's playlists are edited (`MusicService.editsPlaylists`).
        guard let api = api as? WebAPI else { return false }
        let granted = await api.user.hasPlaylistEditing
        guard account == accountID, !Task.isCancelled else { return false }
        if granted { return true }
        do {
            try await api.user.authorize(playlistEditing: true)
            return account == accountID && !Task.isCancelled
        } catch {
            if announce, account == accountID { showNotice(Self.permissionMessage, isError: true) }
            return false
        }
    }

    static var permissionMessage: String {
        L10n.string("Tint needs your permission to change playlists. Allow it in the browser, then try again.")
    }

    private func editFailed(_ error: Error) -> String {
        if let failure = error as? WebAPI.Failure, failure.status == 403 {
            return L10n.string("Spotify didn't allow this change to the playlist.")
        }
        return L10n.string("Couldn't change the playlist: \(error.localizedDescription)")
    }

    /// Appends songs to a playlist: the count moves at once, the cached songs
    /// and snapshot when Spotify answers, and the playlist rises to the top.
    @discardableResult
    func add(_ uris: [String], to id: String, announce: Bool = true) async -> Bool {
        let account = accountID
        guard !uris.isEmpty, let playlist = playlist(id), await ensureEditing(), account == accountID else { return false }
        let old = snapshot(of: id)
        updateListed(id, snapshot: nil, countChange: uris.count)
        do {
            let new = try await write { try await $0.addToPlaylist(id, uris: uris) }
            guard account == accountID else { return false }
            contents.added(uris, to: id, from: old, to: new)
            contentsChanged()
            updateListed(id, snapshot: new, countChange: 0)
            noteRecency(id)
            if announce { showNotice(L10n.string("Added to \(playlist.name)")) }
            return true
        } catch {
            guard account == accountID else { return false }
            updateListed(id, snapshot: nil, countChange: -uris.count)
            showNotice(editFailed(error), isError: true)
            return false
        }
    }

    /// Removes every occurrence of the songs. The page has already taken the
    /// rows away; false tells it to put them back.
    func remove(_ uris: [String], from id: String, removedCount: Int, showsError: Bool = true) async -> Bool {
        let account = accountID
        guard !uris.isEmpty, playlist(id) != nil, await ensureEditing(), account == accountID else { return false }
        let old = snapshot(of: id)
        updateListed(id, snapshot: nil, countChange: -removedCount)
        do {
            let new = try await write { try await $0.removeFromPlaylist(id, uris: uris, snapshot: old) }
            guard account == accountID else { return false }
            contents.removed(Set(uris), from: id, from: old, to: new)
            contentsChanged()
            updateListed(id, snapshot: new, countChange: 0)
            return true
        } catch {
            guard account == accountID else { return false }
            updateListed(id, snapshot: nil, countChange: removedCount)
            if showsError { showNotice(editFailed(error), isError: true) }
            return false
        }
    }

    /// One reorder request; the page has already moved the row.
    func move(_ move: PlaylistMove, in id: String) async -> Bool {
        let account = accountID
        guard playlist(id) != nil, await ensureEditing(), account == accountID else { return false }
        let old = snapshot(of: id)
        do {
            let new = try await write { try await $0.reorderPlaylist(id, move, snapshot: old) }
            guard account == accountID else { return false }
            contents.moved(move, in: id, from: old, to: new)
            contentsChanged()
            updateListed(id, snapshot: new, countChange: 0)
            return true
        } catch {
            guard account == accountID else { return false }
            showNotice(editFailed(error), isError: true)
            return false
        }
    }

    /// A new private playlist holding `uri`, named after the song. Nil (with a
    /// notice) if it couldn't be made.
    func createPlaylist(with uri: String, songTitle: String?) async -> PlaylistRef? {
        let account = accountID
        guard await ensureEditing(), account == accountID else { return nil }
        var title = songTitle
        if title == nil, let id = uri.split(separator: ":").last.map(String.init) {
            title = try? await api.track(id).name
            guard account == accountID, !Task.isCancelled else { return nil }
        }
        let mine = listedPlaylists.filter { $0.owner.id == profile?.id }.map(\.name)
        let name = NewPlaylistName.make(songTitle: title, existing: mine)
        do {
            let created = try await write { api in
                var playlist = try await api.createPlaylist(named: name)
                playlist.snapshotID = try await api.addToPlaylist(playlist.id, uris: [uri])
                playlist.itemCount = 1
                return playlist
            }
            guard account == accountID, let snapshot = created.snapshotID else { return nil }
            listedPlaylists.insert(created, at: 0)
            contents.store(created.id, PlaylistContents(snapshotID: snapshot, uris: [uri]))
            contentsChanged()
            noteRecency(created.id)
            resort()
            return created
        } catch {
            guard account == accountID else { return nil }
            showNotice(editFailed(error), isError: true)
            // A playlist made before the song failed to go in still shows after a reload.
            return nil
        }
    }

    /// Done in the Add-to-playlist sheet: every staged add and remove. Returns
    /// the first failure's message; the changes that went through stay.
    func apply(_ staging: PlaylistStaging, for uri: String) async -> String? {
        let account = accountID
        let liked = PlaylistStaging.liked
        let playlistChanges = staging.adds.union(staging.removes).subtracting([liked])
        if !playlistChanges.isEmpty {
            let allowed = await ensureEditing(announce: false)
            guard account == accountID else { return nil }
            guard allowed else { return Self.permissionMessage }
        }
        var failure: String?
        func fail(_ error: Error) { if failure == nil { failure = editFailed(error) } }
        if staging.adds.contains(liked) || staging.removes.contains(liked) {
            do { try await setLike(uri, staging.adds.contains(liked)) } catch { fail(error) }
            guard account == accountID else { return nil }
        }
        // In the order the sidebar lists them, so the same edits always go out alike.
        for playlist in playlists where playlistChanges.contains(playlist.id) {
            let id = playlist.id
            let old = snapshot(of: id)
            do {
                if staging.adds.contains(id) {
                    let new = try await write { try await $0.addToPlaylist(id, uris: [uri]) }
                    guard account == accountID else { return nil }
                    contents.added([uri], to: id, from: old, to: new)
                    updateListed(id, snapshot: new, countChange: 1)
                    noteRecency(id)
                } else {
                    let held = contents.entries[id]?.uris.filter { $0 == uri }.count ?? 1
                    let new = try await write { try await $0.removeFromPlaylist(id, uris: [uri], snapshot: old) }
                    guard account == accountID else { return nil }
                    contents.removed([uri], from: id, from: old, to: new)
                    updateListed(id, snapshot: new, countChange: -held)
                }
            } catch {
                guard account == accountID else { return nil }
                fail(error)
            }
        }
        if !playlistChanges.isEmpty { contentsChanged() }
        return failure
    }
}

/// One track's liked state; nil until checked. `inPlaylist` is set while a
/// cached playlist of the user's holds it.
@MainActor
@Observable
final class LikedState {
    var value: Bool?
    var inPlaylist = false
}

/// A line the window shows for a moment after an edit.
struct LibraryNotice: Equatable, Identifiable {
    let id = UUID()
    let text: String
    let isError: Bool
}

#if SCROLL_BENCHMARK
extension LibraryModel {
    /// The scroll benchmark checks liked state without a login.
    func benchmarkConnect() { connection = .connected }
}
#endif
