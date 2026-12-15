import Foundation
import ResonateNative
import Testing

@testable import ResonateLogic

@Suite struct SiriAnswersTests {
    func searched(tracks: [Track] = [], albums: [AlbumHit] = [], artists: [ArtistHit] = []) -> LibrarySearch {
        LibrarySearch(tracks: tracks, trackCount: UInt32(tracks.count), albums: albums, artists: artists, reads: [], didYouMean: nil, completions: [])
    }

    func album(_ title: String, by artist: String) -> AlbumHit {
        AlbumHit(key: title, title: title, artist: artist, year: nil, songs: 1, durationMs: 0, artworkTrack: 0)
    }

    func artist(_ name: String) -> ArtistHit {
        ArtistHit(name: name, songs: 1, albums: 1, artworkTrack: 0)
    }

    @Test func whatIsPlayingNamesTheSongItsArtistAndItsAlbum() {
        let song = track(1, title: "Slow Water", artist: "Sölvi", album: "Low Tide")

        #expect(SiriAnswer.nowPlaying(song, transport: .playing) == "Playing “Slow Water” by Sölvi, from Low Tide.")
        #expect(SiriAnswer.nowPlaying(song, transport: .loading) == "Playing “Slow Water” by Sölvi, from Low Tide.")
        #expect(SiriAnswer.nowPlaying(song, transport: .paused) == "Paused on “Slow Water” by Sölvi, from Low Tide.")
        #expect(SiriAnswer.nowPlaying(song, transport: .stopped) == "Paused on “Slow Water” by Sölvi, from Low Tide.")
    }

    @Test func aSongWithNoAlbumIsNamedWithoutOneAndAnUntitledOneByItsFile() {
        let loose = track(1, title: "", artist: "", album: "", name: "take 3.flac")

        #expect(SiriAnswer.nowPlaying(loose, transport: .playing) == "Playing “take 3.flac” by Unknown artist.")
        #expect(SiriAnswer.nowPlaying(loose, transport: .paused) == "Paused on “take 3.flac” by Unknown artist.")
    }

    @Test func nothingLoadedIsSaidPlainly() {
        #expect(SiriAnswer.nowPlaying(nil, transport: .stopped) == "Nothing is playing.")
        #expect(SiriAnswer.nowPlaying(nil, transport: .playing) == "Nothing is playing.")
    }

    @Test func aSearchNamesEachKindFoundInTurnAndLeavesOutAKindWithNone() {
        let found = searched(
            tracks: [track(1, title: "Slow Water", artist: "Sölvi")],
            albums: [album("Low Tide", by: "Sölvi")],
            artists: [artist("Sölvi")]
        )

        #expect(
            SiriAnswer.found("solvi", playlists: ["Sölvi on repeat"], in: found)
                == "Playlists: Sölvi on repeat. Artists: Sölvi. Albums: Low Tide by Sölvi. Songs: Slow Water by Sölvi."
        )
        #expect(SiriAnswer.found("slow", playlists: [], in: searched(tracks: found.tracks)) == "Songs: Slow Water by Sölvi.")
    }

    @Test func aSearchNamesAFewOfEachKindAndAFewMoreSongs() {
        let names = (1...6).map { "Artist \($0)" }
        let songs = (1...8).map { track(UInt64($0), title: "Song \($0)", artist: "Band") }

        let answer = SiriAnswer.found("a", playlists: [], in: searched(tracks: songs, artists: names.map(artist)))

        #expect(answer.hasPrefix("Artists: Artist 1; Artist 2; Artist 3. Songs: Song 1 by Band; "))
        #expect(answer.hasSuffix("Song 5 by Band."))
        #expect(!answer.contains("Artist 4"))
        #expect(!answer.contains("Song 6"))
    }

    @Test func aSearchThatFindsNothingSaysWhatWasAskedFor() {
        #expect(SiriAnswer.found("nowhere", playlists: [], in: searched()) == "Nothing in your library matches “nowhere”.")
    }

    @Test func playlistsNamedLikeTheAskingComeFirstThenThoseThatHoldIt() {
        let names = ["Running", "Morning run", "Run", "Evening"]

        #expect(SiriAnswer.playlistsNaming("RUN", among: names) == ["Run", "Running", "Morning run"])
        #expect(SiriAnswer.playlistsNaming("   ", among: names).isEmpty)
    }

    @Test func whatWasFoundIsSaidAsPlayingQueuedOrNext() {
        let album = SiriFound.album(title: "Low Tide", artist: "Sölvi")

        #expect(album.playing == "Playing Low Tide by Sölvi.")
        #expect(album.queued == "Added Low Tide by Sölvi to the queue.")
        #expect(album.playingNext == "Low Tide by Sölvi plays next.")
        #expect(SiriFound.playlist("Run").queued == "Added your playlist Run to the queue.")
        #expect(SiriFound.artist("Sölvi").playingNext == "Songs by Sölvi play next.")
        #expect(SiriFound.song("Slow Water").queued == "Added Slow Water to the queue.")
        #expect(SiriFound.song("Slow Water").playing == "Playing Slow Water.")
    }
}
