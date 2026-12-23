import Testing

@testable import ResonateLogic

struct PlaceCoversTests {
    @Test func noTwoPlacesShowOnePictureWhereAnotherIsHeld() {
        let shared = track(1, album: "One")
        let other = track(2, album: "Two")

        let covers = PlaceCovers.distinct([
            PlaceCovers.Place(id: "first", songs: [shared]),
            PlaceCovers.Place(id: "second", songs: [shared, other]),
        ])

        #expect(covers["first"]?.id == 1)
        #expect(covers["second"]?.id == 2)
    }

    @Test func aPlaceRepeatsAPictureRatherThanShowNoneAndAnEmptyOneShowsNone() {
        let covers = PlaceCovers.distinct([
            PlaceCovers.Place(id: "first", songs: [track(1)]),
            PlaceCovers.Place(id: "second", songs: [track(2)]),
            PlaceCovers.Place(id: "empty", songs: []),
        ])

        #expect(covers["second"]?.id == 2)
        #expect(covers["empty"] == nil)
    }
}
