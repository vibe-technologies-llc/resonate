import ResonateNative
import Testing

@testable import ResonateLogic

@Suite struct FeelTests {
    let felt = SongFeel(
        beatsAMinute: 126,
        key: HeardKey(name: "A minor", camelot: "8A", surePercent: 70),
        energyOutOfTen: 6
    )
    let unfelt = SongFeel(beatsAMinute: nil, key: nil, energyOutOfTen: nil)

    @Test func aSongsFeelIsSaidAsItsTempoKeyAndEnergy() {
        #expect(
            FeelWords.rows(felt) == [
                FeelRow(label: "Tempo", value: "126 BPM"),
                FeelRow(label: "Key", value: "A minor · 8A, 70% sure"),
                FeelRow(label: "Energy", value: "6 out of 10"),
            ]
        )
    }

    @Test func aFeelNeverMeasuredOrNeverHeardSaysNothing() {
        let energyAlone = SongFeel(beatsAMinute: nil, key: nil, energyOutOfTen: 1)

        #expect(FeelWords.rows(nil).isEmpty)
        #expect(FeelWords.rows(unfelt).isEmpty)
        #expect(FeelWords.rows(energyAlone) == [FeelRow(label: "Energy", value: "1 out of 10")])
    }
}
