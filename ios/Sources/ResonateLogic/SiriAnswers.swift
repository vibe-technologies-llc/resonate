import Foundation
import ResonateNative

public enum SiriFound: Sendable, Equatable {
    case playlist(String)
    case artist(String)
    case album(title: String, artist: String)
    case song(String)

    public var playing: String {
        switch self {
        case .playlist(let name): said("siri.playing.playlist", name)
        case .artist(let name): said("siri.playing.artist", name)
        case .album(let title, let artist): said("siri.playing.album", title, artist)
        case .song(let title): said("siri.playing.song", title)
        }
    }

    public var queued: String {
        switch self {
        case .playlist(let name): said("siri.queued.playlist", name)
        case .artist(let name): said("siri.queued.artist", name)
        case .album(let title, let artist): said("siri.queued.album", title, artist)
        case .song(let title): said("siri.queued.song", title)
        }
    }

    public var playingNext: String {
        switch self {
        case .playlist(let name): said("siri.next.playlist", name)
        case .artist(let name): said("siri.next.artist", name)
        case .album(let title, let artist): said("siri.next.album", title, artist)
        case .song(let title): said("siri.next.song", title)
        }
    }
}

public enum SiriAnswer {
    public static let mostNamed = 3
    public static let mostSongsNamed = 5

    public static func nowPlaying(_ current: Track?, transport: Transport) -> String {
        guard let current else { return said("siri.now-playing.nothing") }

        let title = current.shownTitle
        let artist = current.shownArtist
        let album = current.album
        let sounding = transport == .playing || transport == .loading

        switch (sounding, album.isEmpty) {
        case (true, false): return said("siri.now-playing.playing", title, artist, album)
        case (true, true): return said("siri.now-playing.playing.without-album", title, artist)
        case (false, false): return said("siri.now-playing.paused", title, artist, album)
        case (false, true): return said("siri.now-playing.paused.without-album", title, artist)
        }
    }

    public static func found(_ asked: String, playlists: [String], in search: LibrarySearch) -> String {
        let separator = said("siri.found.separator")
        let named = { (names: [String]) in names.prefix(mostNamed).joined(separator: separator) }
        let songs = search.tracks.prefix(mostSongsNamed).map { said("siri.found.by", $0.shownTitle, $0.shownArtist) }

        let sentences = [
            playlists.isEmpty ? nil : said("siri.found.playlists", named(playlists)),
            search.artists.isEmpty ? nil : said("siri.found.artists", named(search.artists.map(\.shownName))),
            search.albums.isEmpty ? nil : said("siri.found.albums", named(search.albums.map { said("siri.found.by", $0.shownTitle, $0.shownArtist) })),
            songs.isEmpty ? nil : said("siri.found.songs", songs.joined(separator: separator)),
        ].compactMap { $0 }

        return sentences.isEmpty ? said("siri.nothing-matches", asked) : sentences.joined(separator: " ")
    }

    public static func playlistsNaming(_ asked: String, among names: [String]) -> [String] {
        let folded = asked.searchFolded
        guard !folded.isEmpty else { return [] }
        let matching = names.filter { $0.searchFolded.contains(folded) }
        return matching.filter { $0.searchFolded == folded } + matching.filter { $0.searchFolded != folded }
    }
}
