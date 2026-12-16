import Foundation
import ResonateNative
import Testing

@testable import ResonateLogic

@Suite struct LoopingTests {
    @Test func aLoopIsDrawnAsSharesOfTheSongAndAnOpenOneByItsStartAlone() {
        let closed = Looping.band(LoopedPassage(startMs: 30_000, endMs: 90_000), durationMs: 120_000)
        let open = Looping.band(LoopedPassage(startMs: 60_000, endMs: nil), durationMs: 120_000)
        let beyond = Looping.band(LoopedPassage(startMs: 60_000, endMs: 200_000), durationMs: 120_000)
        let noLength = Looping.band(LoopedPassage(startMs: 1_000, endMs: 2_000), durationMs: 0)
        let none = Looping.band(nil, durationMs: 120_000)

        #expect(closed == LoopBand(from: 0.25, to: 0.75))
        #expect(open == LoopBand(from: 0.5, to: nil))
        #expect(beyond == LoopBand(from: 0.5, to: 1))
        #expect(noLength == nil)
        #expect(none == nil)
    }

    @Test func aLoopReadsByItsEndsAndOneWithNoEndSaysSo() {
        let closed = LoopedPassage(startMs: 12_000, endMs: 30_500)
        let open = LoopedPassage(startMs: 72_000, endMs: nil)

        #expect(Looping.reading(closed) == "Looping from 0:12 to 0:30")
        #expect(Looping.reading(open) == "Looping from 1:12, its end not set")
        #expect(Looping.span(closed) == "0:12–0:30")
        #expect(Looping.span(open) == "1:12–")
    }

    @Test func aBookmarkIsNamedByItsTimeAndTheNameGivenItAndABlankNameClearsIt() {
        let plain = Bookmark(id: 1, track: 7, atMs: 83_000, name: nil)
        let chorus = Bookmark(id: 2, track: 7, atMs: 3_723_000, name: "Chorus")

        #expect(Looping.named(plain) == "1:23")
        #expect(Looping.named(chorus) == "1:02:03 · Chorus")
        #expect(Looping.nameKept("  Bridge ") == "Bridge")
        #expect(Looping.nameKept("   ") == nil)
    }

    @Test func theSnapshotCarriesTheLoopHeldAndNoneByDefault() {
        let held = snapshot(durationMs: 120_000, looped: LoopedPassage(startMs: 6_000, endMs: nil))

        #expect(held.looped == LoopedPassage(startMs: 6_000, endMs: nil))
        #expect(snapshot().looped == nil)
    }
}
