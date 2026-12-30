import ResonateNative
import Testing

@testable import ResonateLogic

@Suite struct BalanceTests {
    @Test func balanceSnapsNearCentreAndClampsAtBothEnds() {
        #expect(BalanceControls.snapped(0) == 0)
        #expect(BalanceControls.snapped(Double(BalanceControls.centreDetent)) == 0)
        #expect(BalanceControls.snapped(Double(-BalanceControls.centreDetent)) == 0)
        #expect(BalanceControls.snapped(Double(BalanceControls.centreDetent + 1)) == Int8(BalanceControls.centreDetent + 1))
        #expect(BalanceControls.snapped(Double(-BalanceControls.centreDetent - 1)) == Int8(-BalanceControls.centreDetent - 1))
        #expect(BalanceControls.snapped(-150) == -100)
        #expect(BalanceControls.snapped(150) == 100)
    }

    @Test func balanceWordsSayCentreOrTheSideAndPercent() {
        #expect(BalanceControls.words(0) == "Centre")
        #expect(BalanceControls.words(-30) == "30% left")
        #expect(BalanceControls.words(45) == "45% right")
    }

    @Test func aBalanceStillHeldAsTheOutputOrSetupChangesIsKeptUnderThePreviousOne() {
        var hold = BalanceHold()
        var keptBySetup: [String: Int8] = ["standard": 0, "headphones": 15]
        var active = "standard"

        hold.preview(-40)

        if let flushed = hold.take() {
            keptBySetup[active] = flushed
        }
        active = "headphones"

        #expect(keptBySetup["standard"] == -40)
        #expect(keptBySetup["headphones"] == 15)
        #expect(hold.take() == nil)

        hold.preview(25)
        hold.clear()
        #expect(hold.take() == nil)
    }
}
