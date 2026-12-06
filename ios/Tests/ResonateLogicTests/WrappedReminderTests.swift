import Foundation
import Testing

@testable import ResonateLogic

@Suite struct WrappedReminderTests {
    @Test func theYearIsToldOnlyAtAQuietMomentWithNoDeckInFront() {
        #expect(WrappedReminder.step(year: 2026, deckShowing: nil, quiet: true) == .tell)
        #expect(WrappedReminder.step(year: 2026, deckShowing: nil, quiet: false) == .wait)
        #expect(WrappedReminder.step(year: 2026, deckShowing: 2025, quiet: true) == .wait)
    }

    @Test func aDeckAlreadyOpenOnTheYearKeepsItRemindedAndTellsNothing() {
        #expect(WrappedReminder.step(year: 2026, deckShowing: 2026, quiet: true) == .keepUntold)
        #expect(WrappedReminder.step(year: 2026, deckShowing: 2026, quiet: false) == .keepUntold)
    }

    @Test func aMomentIsQuietOnlyInFrontWithNoNoticeStandingAndNothingPresented() {
        #expect(WrappedReminder.quiet(foreground: true, noticeStanding: false, somethingInFront: false))
        #expect(!WrappedReminder.quiet(foreground: false, noticeStanding: false, somethingInFront: false))
        #expect(!WrappedReminder.quiet(foreground: true, noticeStanding: true, somethingInFront: false))
        #expect(!WrappedReminder.quiet(foreground: true, noticeStanding: false, somethingInFront: true))
    }

    @Test func theYearRemindedIsKeptUnderItsOwnKeyAndNoneKeptIsNone() {
        let settings = Defaults().first

        let unkept = WrappedReminder.reminded(in: settings)
        WrappedReminder.keep(2026, in: settings)

        #expect(unkept == nil)
        #expect(WrappedReminder.reminded(in: settings) == 2026)
        #expect(settings.object(forKey: "wrapped-reminded") as? Int == 2026)
    }

    @Test func theNoticeNamesTheYearUngrouped() {
        #expect(WrappedReminder.ready(2026) == "Your 2026 in Resonate Wrapped is ready")
    }
}
