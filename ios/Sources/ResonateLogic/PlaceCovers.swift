import ResonateNative

public enum PlaceCovers {
    public static let songsRead: UInt32 = 24

    public struct Place: Sendable {
        public let id: String
        public let songs: [Track]

        public init(id: String, songs: [Track]) {
            self.id = id
            self.songs = songs
        }
    }

    public static func distinct(_ places: [Place]) -> [String: Track] {
        var shown = Set<String>()
        var covers: [String: Track] = [:]
        for place in places {
            let fresh = place.songs.first { !shown.contains(picture(of: $0)) }
            guard let cover = fresh ?? place.songs.first else { continue }
            shown.insert(picture(of: cover))
            covers[place.id] = cover
        }
        return covers
    }

    private static func picture(of song: Track) -> String {
        "\(song.album)\u{0}\(song.albumArtist.isEmpty ? song.artist : song.albumArtist)"
    }
}
