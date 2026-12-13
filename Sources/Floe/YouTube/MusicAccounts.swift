import Observation

@MainActor
@Observable
final class MusicAccounts {
    let spotify: LibraryModel
    let search = SearchModel()
    let youtube = YouTubePlayback()

    init(spotify: LibraryModel) { self.spotify = spotify }
}
