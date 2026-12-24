import ResonateNative
import Testing

@testable import ResonateLogic

private func offer(
    _ uri: String,
    artist: String? = "Kestrel",
    album: String? = "Salt Meadow",
    cover: String? = nil,
    service: String = "TIDAL",
    downloads: Bool = true
) -> ExploreSong {
    ExploreSong(
        song: ServedSong(uri: uri, title: "Sing", artist: artist, album: album, track: nil, durationMs: 215_000, format: nil, cover: cover, favourite: nil),
        service: service,
        downloads: downloads,
        download: SearchSong(recording: "", title: "Sing", artist: artist ?? "", album: album ?? "", durationMs: 215_000, isrcs: [], served: uri)
    )
}

private func playlist(_ songs: [ExploreSong], durationMs: UInt64) -> ExplorePlaylist {
    ExplorePlaylist(
        id: "discover",
        kind: .discoverMix,
        name: "Discover",
        detail: "Artists new to you",
        accents: MixAccents(from: .mauve, to: .blue),
        songs: songs,
        durationMs: durationMs
    )
}

@Suite struct ExploreTests {
    @Test func onlySongsOfServicesThatMayDownloadAreOfferedForDownload() {
        let songs = [offer("tidal:track/1"), offer("subsonic:track/2", downloads: false), offer("tidal:track/3")]

        #expect(songs.downloadable.map(\.served) == ["tidal:track/1", "tidal:track/3"])
        #expect([offer("subsonic:track/2", downloads: false)].downloadable.isEmpty)
    }

    @Test func aPlaylistIsSummedUpByItsSongsAndTheLengthItCarries() {
        let songs = [offer("tidal:track/1"), offer("tidal:track/2")]

        #expect(playlist(songs, durationMs: 3_900_000).summary == "2 songs · 1 hr 5 min")
        #expect(playlist(songs, durationMs: 1_500_000).summary == "2 songs · 25 min")
        #expect(playlist(songs, durationMs: 0).summary == "2 songs")
    }

    @Test func theCoversArePicturedOnceAnAlbumAndFourAtMost() {
        let songs = [
            offer("tidal:track/1", cover: "a"),
            offer("tidal:track/2", cover: "a"),
            offer("tidal:track/3", album: "Low Tide"),
            offer("tidal:track/4", album: "low tide"),
            offer("tidal:track/5", album: nil),
            offer("tidal:track/6", album: nil),
            offer("tidal:track/7", cover: "b"),
            offer("tidal:track/8", cover: "c"),
        ]

        #expect(playlist(songs, durationMs: 0).covers.map(\.uri) == ["tidal:track/1", "tidal:track/3", "tidal:track/5", "tidal:track/6"])
        #expect(playlist(Array(songs.prefix(2)), durationMs: 0).covers.map(\.uri) == ["tidal:track/1"])
        #expect(playlist([], durationMs: 0).covers.isEmpty)
    }

    @Test func aSongNamesItsArtistAndTheServiceItCameFrom() {
        #expect(offer("tidal:track/1").line == "Kestrel · TIDAL")
        #expect(offer("tidal:track/1", artist: " ").line == "TIDAL")
        #expect(offer("tidal:track/1", artist: nil, service: "").line == "")
    }
}
