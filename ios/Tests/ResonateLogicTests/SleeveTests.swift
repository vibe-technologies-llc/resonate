import Testing

@testable import ResonateLogic

struct SleeveTests {
    @Test func aCoverIsWholeThenDissolvesWithoutTurningBack() {
        let strengths = SleeveFade.stops.map(\.strength)

        #expect(strengths.first == 1)
        #expect(strengths.last == 0)
        #expect(zip(strengths, strengths.dropFirst()).allSatisfy { $0 >= $1 })
        #expect(SleeveFade.strength(at: 0) == 1)
        #expect(SleeveFade.strength(at: 1) == 0)
    }

    @Test func wordsStandOnlyWhereNothingOfTheCoverIsLeftBehindThem() {
        for large in [false, true] {
            let shape = SleeveShape.of(horizontal: .compact, vertical: .regular, accessibilityText: large)
            let height = shape.cover(within: 402).height
            let wordsStart = (height - shape.wordsRise(over: height)) / height

            #expect(SleeveFade.strength(at: wordsStart) < 0.001)
        }
    }

    @Test func aPhoneHeldUprightTakesTheWholeWidthAndLargeTextAShorterCover() {
        let upright = SleeveShape.of(horizontal: .compact, vertical: .regular, accessibilityText: false)
        let large = SleeveShape.of(horizontal: .compact, vertical: .regular, accessibilityText: true)

        #expect(!upright.beside)
        #expect(upright.cover(within: 402) == (402, 402))
        #expect(large.cover(within: 402).height < 402)
        #expect(large.cover(within: 402).width == 402)
    }

    @Test func aWideOrShortScreenStandsTheWordsBesideTheCover() {
        let tablet = SleeveShape.of(horizontal: .regular, vertical: .regular, accessibilityText: false)
        let onItsSide = SleeveShape.of(horizontal: .compact, vertical: .compact, accessibilityText: false)

        #expect(tablet.beside)
        #expect(onItsSide.beside)
        #expect(tablet.cover(within: 1194).width == SleeveShape.besideWidest)
        #expect(onItsSide.cover(within: 750).width == 315)
    }

    @Test func theBarIsDrawnAsATitleReachesItAndNamesThePageOnceTheTitleHasGoneUnder() {
        let upright = SleeveShape.of(horizontal: .compact, vertical: .regular, accessibilityText: false)
        let reaches = 402 * SleeveFade.goneAt - 106

        #expect(upright.titlePlace(scrolled: 0, within: 402, under: 106) == .below)
        #expect(upright.titlePlace(scrolled: reaches - 1, within: 402, under: 106) == .below)
        #expect(upright.titlePlace(scrolled: reaches + 1, within: 402, under: 106) == .passing)
        #expect(upright.titlePlace(scrolled: 402, within: 402, under: 106) == .passed)
    }

    @Test func aSpecLineOfMixedDirectionsKeepsEachFactWhole() {
        #expect(SpecLine.inOrder("FLAC · 44.1 kHz") == "FLAC · 44.1 kHz")
        #expect(SpecLine.inOrder("PCM · 16 סיביות") == "\u{2068}PCM\u{2069} · \u{2068}16 סיביות\u{2069}")
    }

    @Test func thePlayersCoverReachesTheEdgesOnlyWhereTheControlsKeepTheirRoom() {
        #expect(PlayerCover.bleeds(width: 402, height: 724, under: 116))
        #expect(PlayerCover.bleeds(width: 440, height: 806, under: 116))
        #expect(!PlayerCover.bleeds(width: 375, height: 593, under: 74))
        #expect(!PlayerCover.bleeds(width: 874, height: 300, under: 60))
        #expect(!PlayerCover.bleeds(width: 0, height: 0, under: 0))
    }

    @Test func aLongTitleIsSetSmaller() {
        #expect(HeadlineScale.of("Restless Garden") == .grand)
        #expect(HeadlineScale.of("Songs for the Hours Between Midnight and Four") == .broad)
        #expect(HeadlineScale.of(String(repeating: "long ", count: 20)) == .plain)
    }
}
