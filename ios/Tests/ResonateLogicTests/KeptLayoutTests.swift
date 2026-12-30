import Foundation
import Testing

@testable import ResonateLogic

@Suite struct KeptLayoutTests {
    let defaults = Defaults()

    @Test func aLayoutKeptBeforeOptionalPartsIsUpgradedOnceAndThenKeptUnderTheNewKey() {
        let settings = defaults.first
        settings.set("{album} [live]", forKey: KeptLayout.bracketsAsLettersKey)

        let read = KeptLayout.read(settings) { $0 + " upgraded" }

        #expect(read == "{album} [live] upgraded")

        KeptLayout.keep("{album}[ ({label})]", in: settings)

        #expect(KeptLayout.read(settings) { $0 + " upgraded" } == "{album}[ ({label})]")
        #expect(settings.string(forKey: KeptLayout.bracketsAsLettersKey) == nil)
    }

    @Test func nothingKeptReadsAsNothing() {
        #expect(KeptLayout.read(defaults.first) { $0 } == nil)
    }
}
