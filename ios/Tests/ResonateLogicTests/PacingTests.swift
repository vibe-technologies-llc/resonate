import Foundation
import ResonateNative
import Testing

@testable import ResonateLogic

@Suite struct PacingTests {
    static let steps = [0.5, 0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0]

    @Test func aSpeedReadsWithTheDecimalMarkOfTheListenersLocaleAndNoTrailingZeros() {
        let english = Pacing.figure(1.5, locale: Locale(identifier: "en_GB"))
        let french = Pacing.figure(0.75, locale: Locale(identifier: "fr_FR"))
        let whole = Pacing.figure(2, locale: Locale(identifier: "en_GB"))
        let reading = Pacing.reading(1.25, locale: Locale(identifier: "en_GB"))

        #expect(english == "1.5")
        #expect(french == "0,75")
        #expect(whole == "2")
        #expect(reading == "1.25×")
    }

    @Test func aRemoteRateIsHeldBetweenTheSlowestAndFastestStepsAndNonsenseIsRefused() {
        let within = Pacing.asked(1.25, steps: Self.steps)
        let tooFast = Pacing.asked(3, steps: Self.steps)
        let tooSlow = Pacing.asked(0.25, steps: Self.steps)
        let stopped = Pacing.asked(0, steps: Self.steps)
        let unknown = Pacing.asked(.nan, steps: Self.steps)
        let noSteps = Pacing.asked(1, steps: [])

        #expect(within == 1.25)
        #expect(tooFast == 2)
        #expect(tooSlow == 0.5)
        #expect(stopped == nil)
        #expect(unknown == nil)
        #expect(noSteps == nil)
    }

    @Test func thePaceIsReadFromTheSnapshotAndOnlyAChosenSpeedCountsAsMoved() {
        let held = Pace(snapshot(speed: 1.5, pitchFollowsSpeed: true, speedHeard: 1, speedHeld: .party))
        let untouched = Pace(snapshot())

        #expect(held == Pace(chosen: 1.5, pitchFollows: true, heard: 1, held: .party))
        #expect(held.moved)
        #expect(held.heldBecause == said("player.speed.held.party"))
        #expect(untouched == .normal)
        #expect(!untouched.moved)
        #expect(untouched.heldBecause == nil)
    }

    @Test func eachHoldIsToldByASentenceOfItsOwn() {
        let sentences = [SpeedHold.party, .listeningTest, .stream].map(Pacing.heldBecause)

        #expect(Set(sentences).count == sentences.count)
        #expect(sentences.allSatisfy { !$0.hasPrefix("player.") })
    }

    @Test func nowPlayingRunsAtTheSpeedHeardWhilePlayingAndStandsStillOtherwise() {
        let playing = NowPlayingSpoken(snapshot(.playing, current: track(1), speed: 2, speedHeard: 2))
        let elsewhere = NowPlayingSpoken(
            snapshot(.stopped, heardElsewhere: soundingElsewhere(speedHeard: 0.75), speedHeard: 2)
        )

        #expect(playing?.speedHeard == 2)
        #expect(elsewhere?.speedHeard == 0.75)
        #expect(Pacing.nowPlayingRate(.playing, heard: 1.5) == 1.5)
        #expect(Pacing.nowPlayingRate(.paused, heard: 1.5) == 0)
        #expect(Pacing.nowPlayingRate(.loading, heard: 1.5) == 0)
    }

    @Test func aSpeedHeardAnewRewritesNowPlaying() {
        func shown(_ speedHeard: Double) -> NowPlayingShown {
            NowPlayingShown(
                track: track(1),
                transport: .playing,
                durationMs: 1_000,
                queueIndex: 0,
                queueCount: 1,
                shuffle: false,
                repeatMode: 0,
                artRevision: 0,
                artworkReady: true,
                speedHeard: speedHeard
            )
        }

        #expect(shown(1.5).rewrites(over: shown(1), forced: false, drift: 0))
        #expect(!shown(1.5).rewrites(over: shown(1.5), forced: false, drift: 0))
        #expect(shown(1.5).playbackRate == 1.5)
    }
}
