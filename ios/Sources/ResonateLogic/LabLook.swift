import Foundation

public enum LabPage: Equatable, Sendable {
    case tab(Root)
    case shelf(LibraryShelf)
    case page(Destination)
    case playingAlbum
    case playingArtist
    case firstPlaylist
    case firstMix
    case playingDetails
    case player(LabPlayerPane)
    case welcome

    static let named: [(name: String, page: LabPage)] = [
        ("home", .tab(.home)),
        ("search", .tab(.search)),
        ("settings", .tab(.settings)),
        ("songs", .shelf(.songs)),
        ("albums", .shelf(.albums)),
        ("artists", .shelf(.artists)),
        ("playlists", .shelf(.playlists)),
        ("album", .playingAlbum),
        ("artist", .playingArtist),
        ("playlist", .firstPlaylist),
        ("mix", .firstMix),
        ("song-details", .playingDetails),
        ("player", .player(.cover)),
        ("lyrics", .player(.lyrics)),
        ("queue", .player(.queue)),
        ("welcome", .welcome),
        ("favourites", .page(.favourites)),
        ("most-played", .page(.mix("browse-most-played"))),
        ("never-heard", .page(.mix("browse-never-heard"))),
        ("suggestions", .page(.suggestions)),
        ("saved-for-later", .page(.wanted)),
        ("tools", .page(.tools)),
        ("statistics", .page(.statistics)),
        ("party", .page(.party)),
        ("equaliser", .page(.sound)),
        ("processing", .page(.processing)),
        ("playback", .page(.playback)),
        ("output", .page(.output)),
        ("folders", .page(.folders)),
        ("storage", .page(.storage)),
        ("identical-songs", .page(.identicalSongs)),
        ("enrichment", .page(.enrichment)),
        ("providers", .page(.providers)),
        ("provider-order", .page(.providerOrder)),
        ("apple-music", .page(.appleMusic)),
        ("search-order", .page(.searchOrder)),
        ("radio", .page(.radio)),
        ("scrobbling", .page(.scrobbling)),
        ("spotify", .page(.spotify)),
        ("sync", .page(.sync)),
        ("accent", .page(.appearance)),
        ("background", .page(.background)),
        ("analysis", .page(.songAnalysis(nil))),
        ("song-lyrics", .page(.songLyrics(nil))),
        ("visualizer", .page(.visualizer)),
        ("room-correction", .page(.roomCorrection)),
        ("headphone-correction", .page(.headphoneCorrection)),
        ("listening-test", .page(.listeningTest)),
        ("notices", .page(.notices)),
        ("search-history", .page(.searchHistory)),
        ("musicbrainz-copy", .page(.musicbrainzCopy)),
    ]

    public static var names: [String] { named.map(\.name) }

    public init?(named name: String) {
        guard let found = Self.named.first(where: { $0.name == name }) else { return nil }
        self = found.page
    }
}

public enum LabPlayerPane: Sendable {
    case cover
    case lyrics
    case queue
}

public enum LabScheme: String, Sendable {
    case light
    case dark
}

public struct LabLook: Equatable, Sendable {
    public static let plain = LabLook(arguments: [])

    public let page: LabPage?
    public let scheme: LabScheme?
    public let accent: String?
    public let textSize: String?
    public let searched: String?
    public let searching: Bool
    public let selecting: Bool
    public let filtered: Bool
    public let hearted: Bool
    public let scrolled: Double

    public init(arguments: [String]) {
        let passed = Array(arguments.dropFirst())
        let value = { (flag: String) -> String? in
            guard let at = passed.firstIndex(of: flag), at + 1 < passed.count else { return nil }
            return passed[at + 1]
        }

        page = value("-page").flatMap(LabPage.init(named:))
        scheme = value("-scheme").flatMap(LabScheme.init(rawValue:))
        accent = value("-accent")
        textSize = value("-text")
        searched = value("-search")
        searching = passed.contains("-searching")
        selecting = passed.contains("-selecting")
        filtered = passed.contains("-filtered")
        hearted = passed.contains("-hearted")
        scrolled = value("-scroll").flatMap(Double.init) ?? 0
    }
}
