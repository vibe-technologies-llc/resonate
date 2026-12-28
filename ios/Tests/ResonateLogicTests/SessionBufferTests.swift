import Testing

@testable import ResonateLogic

@Suite struct SessionBufferTests {
    @Test func theBufferFillsAWholeSliceWhileTheAppIsAwayAndComesBackWithIt() {
        let buffer = SessionBuffer()

        #expect(buffer.duration(at: 48_000) == SessionBuffer.inSight)
        #expect(buffer.moves(away: true))
        #expect(buffer.duration(at: 48_000) == 4096.0 / 48_000)
        #expect(buffer.moves(away: false))
        #expect(buffer.duration(at: 48_000) == SessionBuffer.inSight)
    }

    @Test(arguments: [44_100.0, 48_000, 96_000, 192_000])
    func noRateIsAskedForMoreThanASliceHoldsSinceTheSessionIgnoresIt(rate: Double) {
        let buffer = SessionBuffer()

        #expect(buffer.duration(at: rate) * rate <= SessionBuffer.framesASliceHolds + 0.001)

        _ = buffer.moves(away: true)

        #expect(buffer.duration(at: rate) * rate <= SessionBuffer.framesASliceHolds + 0.001)
    }

    @Test func aSessionWithNoRateYetIsAskedForAWholeDuration() {
        #expect(SessionBuffer().duration(at: 0) == SessionBuffer.inSight)
    }

    @Test func aSightThatDidNotMoveAsksNothingOfTheSession() {
        let buffer = SessionBuffer()

        #expect(!buffer.moves(away: false))
        #expect(buffer.moves(away: true))
        #expect(!buffer.moves(away: true))
    }
}
