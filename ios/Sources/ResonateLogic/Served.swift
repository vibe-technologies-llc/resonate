import Foundation
import ResonateNative

public enum PlayedInPlace {
    public static let streamedPrefix = "party:"
    public static let streamedLyricsKey: UInt64 = 1 << 63

    public static func streamedRow(of uri: String) -> UInt64? {
        guard uri.hasPrefix(streamedPrefix) else { return nil }
        let named = uri.dropFirst(streamedPrefix.count)
        return UInt64(named.prefix { $0 != "." })
    }

    public static let schemes = ["subsonic", "jellyfin", "tidal", "apple-music", "resonate", "hifi-api", "monochrome"]

    public static func scheme(of uri: String) -> String? {
        guard let colon = uri.firstIndex(of: ":") else { return nil }
        let scheme = String(uri[..<colon])
        return schemes.contains(scheme) ? scheme : nil
    }

    static func sameService(_ one: String, _ other: String) -> Bool {
        scheme(of: one) == scheme(of: other)
    }
}

extension Track {
    public var isServed: Bool { id == 0 && PlayedInPlace.scheme(of: uri) != nil }

    public var isStreamed: Bool { id == 0 && PlayedInPlace.streamedRow(of: uri) != nil }

    public var isUncatalogued: Bool { isServed || isStreamed }

    public var pictureKey: String { isUncatalogued ? uri : String(id) }

    public var lyricsKey: UInt64 {
        isStreamed ? PlayedInPlace.streamedLyricsKey | artRevision : id
    }
}

extension DownloadAccount {
    public var isHosted: Bool {
        (provider == .monochrome || provider == .hifiApi) && !usesItsOwnServer
    }
}

extension ProviderAccounts {
    public func served(online: Bool, hosted: Bool) -> [DownloadAccount] {
        guard online else { return [] }
        return asked.filter { hosted || !$0.isHosted }
    }

    public var linked: [MusicProvider] {
        asked.filter { !$0.isHosted }.map(\.provider)
    }
}

public struct ServedChoice: Equatable, Sendable {
    public private(set) var services: [ServedService] = []
    public private(set) var chosen: String?

    public init(services: [ServedService] = []) {
        offer(services)
    }

    public var choosing: Bool { services.count > 1 }

    public func keepsFavourites(of track: Track) -> Bool {
        services.contains { $0.scheme == PlayedInPlace.scheme(of: track.uri) && $0.favourites }
    }

    public var service: ServedService? { services.first { $0.scheme == chosen } }

    public var radios: [ServedService] { services.filter(\.radio) }

    public var anyPlays: Bool { services.contains(where: \.plays) }

    public func plays(_ uri: String) -> Bool {
        services.isEmpty || services.contains { $0.scheme == PlayedInPlace.scheme(of: uri) && $0.plays }
    }

    public func mayQueue(_ track: Track) -> Bool {
        !track.isServed || plays(track.uri)
    }

    public mutating func offer(_ offered: [ServedService]) {
        services = offered
        if !offered.contains(where: { $0.scheme == chosen }) {
            chosen = offered.first?.scheme
        }
    }

    public mutating func choose(_ scheme: String) {
        guard services.contains(where: { $0.scheme == scheme }) else { return }
        chosen = scheme
    }
}

public struct ServedPlace: Hashable, Codable, Sendable {
    public enum Kind: String, Codable, Sendable {
        case artist, album, station
    }

    public let kind: Kind
    public let uri: String
    public let name: String
    public let artist: String
    public let cover: String?

    public init(kind: Kind, uri: String, name: String, artist: String = "", cover: String? = nil) {
        self.kind = kind
        self.uri = uri
        self.name = name
        self.artist = artist
        self.cover = cover
    }

    public init(_ artist: ServedArtist) {
        self.init(kind: .artist, uri: artist.uri, name: artist.shownName, cover: artist.cover)
    }

    public init(_ album: ServedAlbum) {
        self.init(
            kind: album.station ? .station : .album,
            uri: album.uri,
            name: album.shownName,
            artist: album.artist ?? "",
            cover: album.cover
        )
    }

    public init(_ station: Station) {
        self.init(kind: .station, uri: station.uri, name: station.name, artist: station.tagline ?? "")
    }
}

extension ServedArtist {
    public var shownName: String { name.isEmpty ? said("library.unknown.artist") : name }

    public var line: String? { albums.map { said("counted.albums", Int($0)) } }
}

extension ServedAlbum {
    public var shownName: String { name.isEmpty ? said("library.unknown.album") : name }

    public var line: String {
        [
            artist.flatMap { $0.trimmingCharacters(in: .whitespaces).isEmpty ? nil : $0 },
            year.map { String($0) },
            songs.map { said("counted.songs", Int($0)) },
        ]
        .compactMap { $0 }
        .joined(separator: " · ")
    }
}

extension ServedSong {
    public var shownTitle: String { title.isEmpty ? said("library.unknown.song") : title }

    public func line(withAlbum: Bool) -> String {
        [
            artist.flatMap { $0.trimmingCharacters(in: .whitespaces).isEmpty ? nil : $0 },
            album.flatMap { withAlbum && !$0.isEmpty ? $0 : nil },
            live ? said("radio.live") : durationMs.map { clock($0) },
        ]
        .compactMap { $0 }
        .joined(separator: " · ")
    }

    public func number(at index: Int) -> UInt32 { track ?? UInt32(index + 1) }
}

extension ServedFound {
    public var isEmpty: Bool { artists.isEmpty && albums.isEmpty && songs.isEmpty }

    public var summary: String {
        [
            artists.isEmpty ? nil : said("counted.artists", artists.count),
            albums.isEmpty ? nil : said("counted.albums", albums.count),
            songs.isEmpty ? nil : said("counted.songs", songs.count),
        ]
        .compactMap { $0 }
        .joined(separator: " · ")
    }
}

public func servedSummary(of songs: [ServedSong]) -> String {
    let lengths = songs.compactMap(\.durationMs)
    return servedSummary(songs: songs.count, lengthMs: lengths.isEmpty ? nil : lengths.reduce(0, +))
}

public func servedSummary(songs count: Int, lengthMs: UInt64?) -> String {
    guard let lengthMs else { return said("counted.songs", count) }
    let minutes = Int(lengthMs / 60_000)
    let length = minutes >= 60
        ? said("served.length.hours-minutes", minutes / 60, minutes % 60)
        : said("served.length.minutes", minutes)
    return "\(said("counted.songs", count)) · \(length)"
}
