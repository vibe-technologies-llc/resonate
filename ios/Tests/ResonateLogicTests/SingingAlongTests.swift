import ResonateNative
import Testing

@testable import ResonateLogic

@Suite struct SingingAlongTests {
    private static let everyReason: [SingAlongRefusal] = [
        .monoSource, .surroundSource, .outputNotStereo, .reachesTheDeviceUntouched,
    ]

    @Test func everyReasonTheEngineGivesIsSaidInItsOwnSentence() {
        let sentences = Self.everyReason.map(\.words)

        #expect(Set(sentences).count == Self.everyReason.count)
        #expect(!sentences.contains { $0.isEmpty })
        #expect(sentences.allSatisfy { !$0.hasPrefix("lyrics.") })
    }

    @Test func theSnapshotOfTheZoneShownNamesWhatWasChosenAndWhyItIsNotHeard() {
        var shown = snapshot(.playing)

        shown.singAlong = true
        shown.singAlongRefused = .monoSource

        let singing = shown.singingAlong

        #expect(singing.chosen)
        #expect(singing.refused == .monoSource)
        #expect(singing.reason == SingAlongRefusal.monoSource.words)
    }

    @Test func aZoneThatWasNotAskedToSingAlongSaysNoReason() {
        let singing = snapshot(.playing).singingAlong

        #expect(!singing.chosen)
        #expect(singing.reason == nil)
    }
}
