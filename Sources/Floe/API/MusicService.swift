import Foundation

/// The music services Tint can show a library from and play.
enum MusicService: String, CaseIterable, Identifiable, Sendable, Codable {
    case spotify, youtubeMusic

    var id: Self { self }

    /// How the service's addresses start: `spotify:track:…`, `ytmusic:track:…`.
    var scheme: String {
        switch self {
        case .spotify: "spotify"
        case .youtubeMusic: "ytmusic"
        }
    }

    /// A brand name, the same in every language.
    var name: String {
        switch self {
        case .spotify: "Spotify"
        case .youtubeMusic: "YouTube Music"
        }
    }

    /// The service an address belongs to. Anything that isn't YouTube Music's is
    /// Spotify's, as every address was before there were two.
    init(uri: String) {
        self = uri.hasPrefix("ytmusic:") ? .youtubeMusic : .spotify
    }

    func uri(_ kind: String, _ id: String) -> String { "\(scheme):\(kind):\(id)" }

    /// The id in `uri` if it is this service's address of that kind.
    func id(in uri: String, _ kind: String) -> String? {
        let prefix = "\(scheme):\(kind):"
        return uri.hasPrefix(prefix) ? String(uri.dropFirst(prefix.count)) : nil
    }

    /// The address that plays the signed-in user's liked songs.
    func likedSongsURI(userID: String) -> String {
        switch self {
        case .spotify: "spotify:user:\(userID):collection"
        case .youtubeMusic: "ytmusic:playlist:LM"
        }
    }

    /// What only Spotify offers in Tint: rankings from listening over months, the
    /// mix built on ReccoBeats' catalogue of Spotify songs, other devices, and
    /// editing playlists (not built for YouTube Music yet).
    var hasRankings: Bool { self == .spotify }
    var hasMix: Bool { self == .spotify }
    var hasDevices: Bool { self == .spotify }
    var editsPlaylists: Bool { self == .spotify }
}
