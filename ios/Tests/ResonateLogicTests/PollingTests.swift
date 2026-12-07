import ResonateNative
import Testing

@testable import ResonateLogic

@Suite struct PollingTests {
    @Test func aQueueNeverReadIsDue() {
        #expect(QueueListed(snapshot()).isDue(after: nil, since: .now))
    }

    @Test func aMovedQueueRevisionIsDueAtOnce() {
        let read = QueueListed(snapshot(queueRevision: 1))
        let moved = QueueListed(snapshot(queueRevision: 2))

        #expect(moved.isDue(after: read, since: .now))
    }

    @Test func anotherZoneShownIsDueAtOnceThoughItsRevisionIsTheSame() {
        let read = QueueListed(snapshot(zone: 1))
        let other = QueueListed(snapshot(zone: 2))

        #expect(other.isDue(after: read, since: .now))
    }

    @Test func anUnmovedQueueIsNotDueHoweverLongAgoItWasRead() {
        let read = QueueListed(snapshot())

        #expect(!QueueListed(snapshot()).isDue(after: read, since: .now - .seconds(60)))
    }

    @Test func aMovedCatalogIsDueOnlyOnceTheLastReadIsOldEnough() {
        let read = QueueListed(snapshot(catalogRevision: 1))
        let moved = QueueListed(snapshot(catalogRevision: 2))

        #expect(!moved.isDue(after: read, since: .now - .seconds(1)))
        #expect(moved.isDue(after: read, since: .now - QueueListed.catalogRereadAfter - .milliseconds(1)))
    }

    @Test func aMovedCatalogWaitsUntilTheQueueIsDrawnAgainButAMovedQueueDoesNot() {
        let read = QueueListed(snapshot(queueRevision: 1, catalogRevision: 1))
        let long = ContinuousClock.now - .seconds(60)

        #expect(!QueueListed(snapshot(queueRevision: 1, catalogRevision: 2)).isDue(after: read, since: long, drawn: false))
        #expect(QueueListed(snapshot(queueRevision: 1, catalogRevision: 2)).isDue(after: read, since: long, drawn: true))
        #expect(QueueListed(snapshot(queueRevision: 2, catalogRevision: 1)).isDue(after: read, since: .now, drawn: false))
        #expect(QueueListed(snapshot(zone: 2)).isDue(after: read, since: .now, drawn: false))
    }

    @Test func aSettlingStandsSettledOnlyWhileEveryAskIsAnswered() {
        var settling = Settling()
        #expect(settling.settled)

        settling.ask()
        settling.ask()
        #expect(!settling.settled)

        settling.answer()
        #expect(!settling.settled)

        settling.answer()
        #expect(settling.settled)
        #expect(settling.asked == 2)
        #expect(settling.answered == 2)
    }

    @Test func nothingSteeredLeavesTheSnapshotAsItWas() {
        let state = snapshot(.playing, current: track(1), positionMs: 5_000, durationMs: 200_000)

        #expect(Steered().applied(to: state) == state)
    }

    @Test func aSteeredTransportShuffleAndRepeatReplaceTheSnapshotsAndNothingElse() {
        var steered = Steered()
        steered.transport = .paused
        steered.shuffle = true
        steered.repeatMode = 2
        let state = snapshot(.playing, current: track(1), positionMs: 5_000, durationMs: 200_000)

        let shown = steered.applied(to: state)

        #expect(shown.transport == .paused)
        #expect(shown.shuffle)
        #expect(shown.repeat == 2)
        #expect(shown.positionMs == 5_000)
        #expect(shown.current == state.current)
    }

    @Test func aSteeredSongIsShownFromItsStartWithItsOwnLength() {
        var steered = Steered()
        steered.song = SteeredSong(track: track(7, durationMs: 90_000), index: 4)
        let state = snapshot(.playing, current: track(1), queueIndex: 1, positionMs: 5_000, durationMs: 200_000)

        let shown = steered.applied(to: state)

        #expect(shown.current?.id == 7)
        #expect(shown.queueIndex == 4)
        #expect(shown.positionMs == 0)
        #expect(shown.durationMs == 90_000)
    }

    @Test func aRestartedSongReturnsToItsStartAndKeepsItsLength() {
        var steered = Steered()
        steered.restarted = true
        let state = snapshot(.playing, current: track(1), positionMs: 50_000, durationMs: 200_000)

        let shown = steered.applied(to: state)

        #expect(shown.positionMs == 0)
        #expect(shown.durationMs == 200_000)
        #expect(shown.current?.id == 1)
    }

    @Test func aSteeredSongOutranksARestart() {
        var steered = Steered()
        steered.restarted = true
        steered.song = SteeredSong(track: track(7), index: 2)

        #expect(steered.applied(to: snapshot(positionMs: 1_000)).current?.id == 7)
    }

    @Test(arguments: [
        (true, Transport.playing, 100_000, Polling.busy),
        (true, .loading, 100_000, Polling.busy),
        (true, .playing, 199_000, Polling.nearEnd),
        (true, .loading, 199_000, Polling.busy),
        (true, .paused, 0, Polling.idle),
        (true, .stopped, 0, Polling.idle),
        (false, .playing, 100_000, Polling.besideTheWatch),
        (false, .loading, 0, Polling.background),
    ])
    func theWaitBetweenPollsFollowsTheSceneAndWhatMoves(
        foreground: Bool,
        transport: Transport,
        positionMs: UInt64,
        wait: Duration
    ) {
        let state = snapshot(transport, positionMs: positionMs, durationMs: 200_000)

        #expect(Polling.interval(foreground: foreground, state: state, asked: false) == wait)
    }

    @Test func aCommandJustAskedKeepsTheBusyPaceWhateverElseSays() {
        let state = snapshot(.paused)

        #expect(Polling.interval(foreground: false, state: state, asked: true) == Polling.busy)
    }

    @Test(arguments: [Transport.paused, .stopped])
    func aBackgroundWithNothingMovingRestsUntilItIsWoken(transport: Transport) {
        let state = snapshot(transport, current: track(1), positionMs: 5_000, durationMs: 200_000)

        #expect(Polling.interval(foreground: false, state: state, asked: false) == nil)
        #expect(Polling.interval(foreground: false, state: state, asked: false, held: false) == nil)
    }

    @Test func aBackgroundHeldByATransferOrADrivenZoneKeepsItsPaceWhateverTheTransport() {
        let state = snapshot(.paused)

        #expect(Polling.interval(foreground: false, state: state, asked: false, held: true) == Polling.background)
    }

    @Test func aBackgroundWhereAnotherZonePlaysIsToldByTheWatchThoughTheShownOneIsStopped() {
        let state = snapshot(.stopped, heardElsewhere: soundingElsewhere())

        #expect(Polling.interval(foreground: false, state: state, asked: false) == Polling.besideTheWatch)
    }

    @Test func aBackgroundWhereAnotherZoneLoadsKeepsItsPace() {
        let state = snapshot(.stopped, heardElsewhere: soundingElsewhere(.loading))

        #expect(Polling.interval(foreground: false, state: state, asked: false) == Polling.background)
    }

    @Test func aBackgroundPlayingButHeldOrWaitingKeepsItsOwnPace() {
        var waiting = snapshot(.playing)
        waiting.waiting = "Waiting for a device"

        #expect(Polling.interval(foreground: false, state: snapshot(.playing), asked: false, held: true) == Polling.background)
        #expect(Polling.interval(foreground: false, state: waiting, asked: false) == Polling.background)
    }

    @Test func theWatchTellsMoreOftenThanThePollsOwnClockRunsBesideIt() {
        #expect(Polling.besideTheWatch > Polling.background)
        #expect(Polling.toldByTheWatch(snapshot(.playing), held: false))
        #expect(!Polling.toldByTheWatch(snapshot(.loading), held: false))
        #expect(!Polling.toldByTheWatch(snapshot(.paused), held: false))
    }

    @Test func aBackgroundWaitingForADeviceKeepsItsPace() {
        var state = snapshot(.paused)
        state.waiting = "Waiting for a device"

        #expect(Polling.interval(foreground: false, state: state, asked: false) == Polling.background)
    }

    @Test func theForegroundNeverRestsWhatEverHoldsIt() {
        let state = snapshot(.paused)

        #expect(Polling.interval(foreground: true, state: state, asked: false, held: false) == Polling.idle)
        #expect(Polling.interval(foreground: true, state: state, asked: false, held: true) == Polling.idle)
    }

    @Test func theRestIsLongerThanAnyRunOfTheApp() {
        #expect(Polling.untilWoken > .seconds(365 * 24 * 3600))
    }

    @Test func aSaveIsOwedOnceAStateChangedAndNotAgainWhileItStaysThere() {
        var unsaved = SaveOwed()

        #expect(!unsaved.owed)

        unsaved.read(snapshot(.playing, positionMs: 1_000))
        #expect(unsaved.owed)

        unsaved.saved()
        unsaved.read(snapshot(.playing, positionMs: 1_000))
        #expect(!unsaved.owed)

        unsaved.read(snapshot(.paused, positionMs: 1_000))
        #expect(unsaved.owed)

        unsaved.saved()
        unsaved.read(snapshot(.paused, positionMs: 1_000))
        #expect(!unsaved.owed)
    }

    @Test func aSleepCountdownShowsTheWholeSecondsLeftRoundedUp() {
        #expect(Polling.wholeSecondsLeft(nil) == nil)
        #expect(Polling.wholeSecondsLeft(0) == 0)
        #expect(Polling.wholeSecondsLeft(1) == 1)
        #expect(Polling.wholeSecondsLeft(1_000) == 1)
        #expect(Polling.wholeSecondsLeft(1_001) == 2)
        #expect(Polling.wholeSecondsLeft(59_750) == 60)
        #expect(Polling.wholeSecondsLeft(59_500) == Polling.wholeSecondsLeft(59_001))
    }

    @Test func aSleepCountdownInWholeSecondsReadsAsTheMillisecondsDid() {
        for remaining: UInt64 in [0, 1, 999, 1_000, 1_001, 59_999, 3_600_500] {
            let seconds = Polling.wholeSecondsLeft(remaining) ?? 0

            #expect(clock(seconds * 1000) == clock(remaining + 999))
        }
    }

    @Test func aSongIsEndingSoonOnlyInTheLastMomentsOfAKnownLength() {
        #expect(Polling.endingSoon(snapshot(.playing, positionMs: 198_500, durationMs: 200_000)))
        #expect(!Polling.endingSoon(snapshot(.playing, positionMs: 198_499, durationMs: 200_000)))
        #expect(!Polling.endingSoon(snapshot(.playing, positionMs: 5, durationMs: 0)))
        #expect(!Polling.endingSoon(snapshot(.paused, positionMs: 199_000, durationMs: 200_000)))
        #expect(!Polling.endingSoon(snapshot(.playing, positionMs: 200_000, durationMs: 200_000)))
    }

    @Test func twoSnapshotsDifferingOnlyInWhatMovesEveryTickAreSteadyAlike() {
        let one = snapshot(.playing, current: track(1), positionMs: 1_000, durationMs: 200_000, queueRevision: 3, catalogRevision: 4)
        var other = snapshot(.playing, current: track(1), positionMs: 9_000, durationMs: 200_000, queueRevision: 5, catalogRevision: 6)
        other.outputRate = 48_000
        other.underruns = 3
        other.overs = 41
        other.failure = "A failure"

        #expect(Polling.steady(one) == Polling.steady(other))
    }

    @Test func aSnapshotThatChangedTransportOrSongIsNotSteadyAlike() {
        let one = snapshot(.playing, current: track(1))

        #expect(Polling.steady(one) != Polling.steady(snapshot(.paused, current: track(1))))
        #expect(Polling.steady(one) != Polling.steady(snapshot(.playing, current: track(2))))
        #expect(Polling.steady(one) != Polling.steady(snapshot(.playing, current: track(1), shuffle: true)))
    }

    @Test func aZonePlayingUnseenIsSteadyAsItPlaysOnButNotWhenItBeginsOrStops() {
        let shownStopped = snapshot(.stopped, heardElsewhere: soundingElsewhere(positionMs: 1_000))
        let playedOn = snapshot(.stopped, heardElsewhere: soundingElsewhere(positionMs: 9_000))

        #expect(Polling.steady(shownStopped) == Polling.steady(playedOn))
        #expect(Polling.steady(shownStopped) != Polling.steady(snapshot(.stopped)))
        #expect(Polling.steady(shownStopped) != Polling.steady(snapshot(.stopped, heardElsewhere: soundingElsewhere(.loading))))
    }

    @Test func aSleepTimerCountingDownIsSteadyButOneThatIsSetOrClearedIsNot() {
        var running = snapshot(.playing)
        running.sleepRemainingMs = 50_000
        var later = running
        later.sleepRemainingMs = 40_000

        #expect(Polling.steady(running) == Polling.steady(later))
        #expect(Polling.steady(running) != Polling.steady(snapshot(.playing)))
    }

    @Test func previousRestartsTheSongOnlyPastItsOpeningOfALongEnoughSong() {
        #expect(Steering.previousRestarts(positionMs: 3_001, durationMs: 200_000))
        #expect(!Steering.previousRestarts(positionMs: 3_000, durationMs: 200_000))
        #expect(!Steering.previousRestarts(positionMs: 3_001, durationMs: 3_000))
        #expect(!Steering.previousRestarts(positionMs: 0, durationMs: 0))
    }

    @Test func aSkipLandsOnTheNeighbouringRowAndNamesItsPlace() {
        let queue = [track(1), track(2), track(3)]

        #expect(Steering.neighbour(of: 1, step: 1, in: queue, repeating: false) == SteeredSong(track: queue[2], index: 2))
        #expect(Steering.neighbour(of: 1, step: -1, in: queue, repeating: false) == SteeredSong(track: queue[0], index: 0))
    }

    @Test func nextPastTheEndWrapsToTheFirstRowOnlyUnderARepeat() {
        let queue = [track(1), track(2)]

        #expect(Steering.neighbour(of: 1, step: 1, in: queue, repeating: false) == nil)
        #expect(Steering.neighbour(of: 1, step: 1, in: queue, repeating: true) == SteeredSong(track: queue[0], index: 0))
    }

    @Test func previousBeforeTheStartNeverWraps() {
        let queue = [track(1), track(2)]

        #expect(Steering.neighbour(of: 0, step: -1, in: queue, repeating: true) == nil)
    }

    @Test func noPlayingRowOrNoQueueSteersNothing() {
        #expect(Steering.neighbour(of: nil, step: 1, in: [track(1)], repeating: true) == nil)
        #expect(Steering.neighbour(of: 0, step: 1, in: [], repeating: true) == nil)
    }
}
