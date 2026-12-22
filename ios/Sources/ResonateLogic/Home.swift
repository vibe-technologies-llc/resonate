import Foundation
import ResonateNative

public enum HomeGreeting {
    public static func of(hour: Int) -> String {
        switch hour {
        case 5..<12: said("home.greeting.morning")
        case 12..<18: said("home.greeting.afternoon")
        default: said("home.greeting.evening")
        }
    }
}

public struct JumpBackTile: Identifiable, Hashable, Sendable {
    public let key: String
    public let title: String
    public let artist: String
    public let cover: Track

    public var id: String { key }

    public var destination: Destination { .album(key) }
}

public enum JumpBackIn {
    public static let songsRead: UInt32 = 100
    public static let albumsKept = 8

    public static var heardLately: TrackFilter {
        var filter = defaultTrackFilter()
        filter.played = true
        filter.order = .played
        filter.descending = true
        return filter
    }

    public static func albums(heard songs: [Track], keeping: Int = albumsKept) -> [JumpBackTile] {
        var seen = Set<String>()
        var tiles: [JumpBackTile] = []
        for song in songs where tiles.count < keeping {
            guard !song.album.isEmpty,
                let key = albumKey(album: song.album, artist: song.artist, albumArtist: song.albumArtist),
                seen.insert(key).inserted
            else { continue }
            tiles.append(
                JumpBackTile(key: key, title: song.album, artist: song.groupingArtist, cover: song)
            )
        }
        return tiles
    }
}

public struct HomeMoment: Equatable, Sendable {
    public let catalogRevision: UInt64
    public let day: Date

    public static func of(catalogRevision: UInt64, now: Date = .now, calendar: Calendar = .current) -> HomeMoment {
        HomeMoment(catalogRevision: catalogRevision, day: calendar.startOfDay(for: now))
    }
}
