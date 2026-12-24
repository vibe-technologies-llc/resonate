import ResonateNative

extension ExplorePlaylist {
    public static let coversAtMost = 4

    public var summary: String {
        servedSummary(songs: songs.count, lengthMs: durationMs > 0 ? durationMs : nil)
    }

    public var covers: [ServedSong] {
        var sleeves = Set<String>()
        var covers: [ServedSong] = []
        for offer in songs where covers.count < Self.coversAtMost && sleeves.insert(offer.song.sleeve).inserted {
            covers.append(offer.song)
        }
        return covers
    }
}

extension Sequence<ExploreSong> {
    public var downloadable: [SearchSong] {
        filter(\.downloads).map(\.download)
    }
}

extension ExploreSong {
    public var line: String {
        [song.artist, service]
            .compactMap { $0?.trimmingCharacters(in: .whitespaces) }
            .filter { !$0.isEmpty }
            .joined(separator: " · ")
    }
}

extension ServedSong {
    var sleeve: String {
        if let cover, !cover.isEmpty { return "cover:\(cover)" }
        if let album, !album.isEmpty { return "album:\((artist ?? "").lowercased())\u{1F}\(album.lowercased())" }
        return "song:\(uri)"
    }
}
