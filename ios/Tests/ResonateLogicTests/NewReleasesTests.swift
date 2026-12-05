import ResonateLogic
import ResonateNative
import Testing

struct NewReleasesTests {
    private let tidal = NewReleaseFound(
        group: "55555555-5555-4555-8555-555555555555",
        artist: "The band",
        title: "Tidal",
        kind: "Album",
        released: "Nov 20, 2026",
        covered: false
    )

    @Test func theLookRunsOnlyWhileChosenOnlineAndInFront() {
        #expect(NewReleasesPace.mayLook(chosen: true, online: true, foreground: true))
        #expect(!NewReleasesPace.mayLook(chosen: false, online: true, foreground: true))
        #expect(!NewReleasesPace.mayLook(chosen: true, online: false, foreground: true))
        #expect(!NewReleasesPace.mayLook(chosen: true, online: true, foreground: false))
    }

    @Test func aLookGoesOnUntilTheBoundarySaysWhyItStopped() {
        #expect(NewReleasesPace.goesOn(NewReleasesLooked(asked: 8, found: 1, stopped: nil)))
        #expect(!NewReleasesPace.goesOn(NewReleasesLooked(asked: 3, found: 0, stopped: .finished)))
        #expect(!NewReleasesPace.goesOn(NewReleasesLooked(asked: 0, found: 0, stopped: .metered)))
    }

    @Test func aReleaseIsShownByItsArtistItsKindAndItsDay() {
        #expect(NewReleasesWords.line(tidal) == "The band · Album · Nov 20, 2026")

        var undated = tidal
        undated.kind = ""
        undated.released = ""

        #expect(NewReleasesWords.line(undated) == "The band")
    }

    @Test func oneReleaseIsToldByNameAndSeveralByTheirCount() {
        #expect(NewReleasesWords.told([]) == nil)
        #expect(NewReleasesWords.told([tidal]) == "New from The band: Tidal")
        #expect(NewReleasesWords.told([tidal, tidal]) == "2 new releases from the artists you hold")
        #expect(NewReleasesWords.want(tidal) == "Save Tidal for later")
        #expect(NewReleasesWords.dismiss(tidal) == "Dismiss Tidal")
    }
}
