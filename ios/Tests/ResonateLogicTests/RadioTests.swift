import Foundation
import ResonateNative
import Testing

@testable import ResonateLogic

private func station(_ name: String) -> Station {
    Station(uri: "apple-music:album/\(name)", name: name, tagline: nil)
}

@Suite struct RadioTests {
    @Test func onlyAShelfThatHoldsSomethingIsDrawnInItsOrder() {
        let radio = RadioShelves(live: [station("One")], stations: [], shows: [station("Late")])

        #expect(radio.filled == [.live, .shows])
        #expect(!radio.isEmpty)
        #expect(RadioShelves(live: [], stations: [], shows: []).isEmpty)
        #expect(RadioShelf.allCases.map(\.title) == ["Live", "Stations", "Shows"])
    }

    @Test func aRadioIsReadThenHeldAndANewAskOfTheSameServiceKeepsItShown() {
        var reading = ReadFrom<Int>()
        #expect(reading.standing == .reading)

        let first = reading.ask("apple-music")
        reading.land(1, to: first)
        #expect(reading.value == 1)

        let again = reading.ask("apple-music")
        #expect(reading.value == 1)

        reading.fail("Away", to: again)
        #expect(reading.value == 1)
    }

    @Test func nobodyAnsweringSaysSoAndAskingAgainReadsAgain() {
        var reading = ReadFrom<Int>()

        let first = reading.ask("apple-music")
        reading.fail("Apple Music could not be reached", to: first)
        #expect(reading.standing == .unreached("Apple Music could not be reached"))

        let second = reading.ask("apple-music")
        #expect(reading.standing == .reading)

        reading.land(3, to: second)
        #expect(reading.standing == .read(3))
    }

    @Test func aLateAnswerOfTheServiceLeftIsDropped() {
        var reading = ReadFrom<Int>()

        let left = reading.ask("apple-music")
        let chosen = reading.ask("tidal")
        reading.land(1, to: left)
        #expect(reading.standing == .reading)

        reading.land(2, to: chosen)
        #expect(reading.value == 2)
        #expect(reading.of == "tidal")
    }

    @Test func aStationOfSongsIsNotOnTheAirAndAChannelOrAShowIs() {
        func page(_ kind: StationKind) -> StationPage { StationPage(station: station("One"), kind: kind, songs: []) }

        #expect(!page(.ofSongs).onAir)
        #expect(page(.live).onAir)
        #expect(page(.show).onAir)
        #expect(page(.live).summary == "Live")
        #expect(!page(.ofSongs).playable)
    }

    @Test func aStationOpensItsOwnPageWhereverItIsFound() throws {
        let mix = ServedAlbum(uri: "apple-music:album/mix", name: "Your mix", artist: nil, year: nil, songs: nil, cover: nil, station: true)
        let album = ServedAlbum(uri: "apple-music:album/1", name: "Low Tide", artist: "Example Band", year: nil, songs: nil, cover: nil)

        #expect(ServedPlace(mix).kind == .station)
        #expect(ServedPlace(album).kind == .album)
        #expect(ServedPlace(station("One")).kind == .station)

        let kept = KeptNavigation(tab: .settings, paths: [.settings: [.radio, .served(ServedPlace(mix))]])
        #expect(KeptNavigation.decoded(try #require(kept.encoded)) == kept)
    }

    @Test func aRadioIsOfferedOnlyByTheServicesThatHaveOne() {
        let services = [
            ServedService(scheme: "tidal", title: "TIDAL", favourites: true, plays: true, downloads: true),
            ServedService(scheme: "apple-music", title: "Apple Music", favourites: true, plays: true, downloads: true, radio: true),
        ]

        #expect(ServedChoice(services: services).radios.map(\.scheme) == ["apple-music"])
        #expect(ServedChoice(services: [services[0]]).radios.isEmpty)
    }
}

@Suite struct OnAirTests {
    private func live(_ id: UInt64 = 0) -> Track {
        var made = track(id, durationMs: 0)
        made.uri = "apple-music:track/one"
        made.live = true
        return made
    }

    private func shown(_ track: Track, _ transport: Transport = .playing, zone: UInt32? = nil) -> NowPlayingShown {
        NowPlayingShown(
            track: track,
            transport: transport,
            durationMs: track.durationMs,
            queueIndex: 0,
            queueCount: 3,
            shuffle: false,
            repeatMode: 0,
            artRevision: 0,
            artworkReady: true,
            zoneHeard: zone
        )
    }

    @Test func aLiveSongOffersNoSeekAndKeepsTheOtherCommands() {
        let onAir = CommandAvailability(shown(live()))

        #expect(onAir.loaded && onAir.steers && onAir.next)
        #expect(!onAir.seeks)
        #expect(CommandAvailability(shown(track(1))).seeks)
        #expect(!CommandAvailability(shown(track(1), zone: 2)).seeks)
        #expect(!CommandAvailability(nil).seeks)
    }

    @Test func goingOnTheAirChangesTheCommandsThoughTheQueueStandsStill() {
        #expect(shown(live()).commandsChanged(from: shown(track(1))))
        #expect(!shown(live()).commandsChanged(from: shown(live())))
    }

    @Test func aPausedChannelIsDrawnPausedAndAnEmptyPlayerStaysEmpty() {
        var left = snapshot(.stopped, current: live())
        left.live = true

        #expect(left.asDrawn.transport == .paused)
        #expect(snapshot(.stopped, current: track(1)).asDrawn.transport == .stopped)
        #expect(snapshot(.stopped).asDrawn.transport == .stopped)
        #expect(snapshot(.playing, current: live()).asDrawn.transport == .playing)
    }

    @Test func nothingLiveOrUnseekableMayBeSought() {
        var unseekable = snapshot(.playing, current: track(1))
        unseekable.seekable = false

        #expect(snapshot(.playing, current: track(1)).mayBeSought)
        #expect(!unseekable.mayBeSought)
        #expect(!snapshot(.playing, current: live()).mayBeSought)
    }

    @Test func skippingOffTheAirShowsTheNextSongsLengthAtOnce() {
        var playing = snapshot(.playing, current: live())
        playing.live = true
        playing.seekable = false
        var steered = Steered()

        steered.song = SteeredSong(track: track(2), index: 1)
        let after = steered.applied(to: playing)

        #expect(after.mayBeSought)
        #expect(after.durationMs == 200_000)

        steered.song = SteeredSong(track: live(), index: 2)
        #expect(!steered.applied(to: after).mayBeSought)
    }

    @Test func aLiveRowSaysItIsLiveInPlaceOfItsLength() {
        let song = ServedSong(
            uri: "apple-music:track/one", title: "One", artist: nil, album: nil, track: nil, durationMs: nil, format: nil,
            cover: nil, favourite: nil, live: true
        )

        #expect(song.line(withAlbum: true) == "Live")
    }
}
