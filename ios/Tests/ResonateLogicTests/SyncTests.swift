import Foundation
import ResonateNative
import Testing

@testable import ResonateLogic

func device(
    _ name: String,
    online: Bool = false,
    nearby: Bool = false,
    thisDevice: Bool = false
) -> SyncedDevice {
    SyncedDevice(
        id: name.lowercased(),
        name: name,
        platform: .linux,
        online: online,
        nearby: nearby,
        thisDevice: thisDevice
    )
}

func transfer(
    _ title: String,
    from: String = "Desktop",
    artist: String = "Example Band",
    received: UInt64 = 0,
    size: UInt64 = 0,
    _ state: SyncTransferState = .waiting
) -> SyncTransfer {
    SyncTransfer(title: title, artist: artist, from: from, received: received, size: size, state: state)
}

func status(
    _ standing: SyncStanding = .connected,
    devices: [SyncedDevice] = [],
    transfers: [SyncTransfer] = [],
    moving: UInt32 = 0,
    settled: Bool = true
) -> SyncStatus {
    SyncStatus(
        standing: standing,
        code: "",
        devices: devices,
        moving: moving,
        downloading: 0,
        waiting: 0,
        owed: 0,
        arrivals: 0,
        settled: settled,
        transfers: transfers
    )
}

func config(enabled: Bool = true, nearbyOnly: Bool = false, server: String = "") -> SyncConfig {
    SyncConfig(
        enabled: enabled,
        nearbyOnly: nearbyOnly,
        server: server,
        key: "k",
        device: "",
        favourites: false,
        playlists: false,
        everything: false,
        meteredAllowed: false,
        control: .everything,
        stun: "",
        certificate: ""
    )
}

@Suite struct MusicbrainzCopyReadingTests {
    let english = Locale(identifier: "en_US")
    let threeHoursAgo = UInt64(Date().timeIntervalSince1970) - 3 * 3600 - 60

    func copy(
        _ standing: MusicbrainzCopyStanding,
        dump: String? = nil,
        amendedTo: UInt64? = nil,
        amendedAt: UInt64? = nil,
        received: UInt64 = 0,
        of: UInt64 = 0
    ) -> MusicbrainzCopy {
        MusicbrainzCopy(
            standing: standing,
            dump: dump,
            bytes: 10_300_000_000,
            amendedTo: amendedTo,
            amendedAt: amendedAt,
            received: received,
            of: of
        )
    }

    func reading(_ copy: MusicbrainzCopy?, keeping: Bool = true) -> MusicbrainzCopyReading {
        MusicbrainzCopyReading(copy, keeping: keeping, locale: english)
    }

    @Test func theCopySaysWhyNoneIsHeld() {
        #expect(reading(copy(.off), keeping: false).headline == "Not fetching a copy: lookups ask a device that holds one")
        #expect(reading(nil).headline == "Looking for a device that holds one")
        #expect(reading(copy(.looking)).headline == "Looking for a device that holds one")
        #expect(reading(copy(.noDeviceHoldsOne)).headline == "None of your devices online holds a copy")
        #expect(reading(copy(.noRoom)).headline == "Not enough room here: a copy takes about 12 GB")
        #expect(reading(copy(.waitingForTransfers)).headline == "Waiting for Wi-Fi, or for mobile data to be allowed")
        #expect(reading(copy(.noDeviceHoldsOne)).details.isEmpty)
        #expect(!reading(copy(.noDeviceHoldsOne)).removable)
    }

    @Test func aCopyHeldSaysWhichExportItIsHowBigAndWhereItsChangesReach() {
        let held = reading(copy(.held, dump: "20261111-002335", amendedTo: 196_412, amendedAt: threeHoursAgo))

        #expect(held.headline == "A copy is held")
        #expect(
            held.details == [
                "Export of November 11, 2026",
                "10.3 GB on this iPhone",
                "Changes applied up to packet 196412, 3 hours ago",
            ]
        )
        #expect(held.removable)
        #expect(held.progress == nil)
    }

    @Test func aCopyHeldStaysHeldWhateverElseItIsDoing() {
        #expect(reading(copy(.held, dump: "20261111-002335"), keeping: false).headline == "A copy is held")
        #expect(reading(copy(.waitingForTransfers, dump: "20261111-002335")).headline == "A copy is held")
        #expect(reading(copy(.noDeviceHoldsOne, dump: "20261111-002335")).headline == "A copy is held")
        #expect(reading(copy(.noRoom, dump: "20261111-002335")).headline == "Not enough room here: a copy takes about 12 GB")
        #expect(reading(copy(.noRoom, dump: "20261111-002335")).details.count == 3)
    }

    @Test func changesNotYetArrivedOrUndatedAreToldAsThat() {
        #expect(reading(copy(.held, dump: "20261111-002335")).details.last == "No changes applied since the export yet")
        #expect(
            reading(copy(.held, dump: "20261111-002335", amendedTo: 7, amendedAt: 0)).details.last
                == "Changes applied up to packet 7"
        )
    }

    @Test func aDumpNameThatReadsAsNoDateIsShownAsItIs() {
        #expect(reading(copy(.held, dump: "latest")).details.first == "Export of latest")
        #expect(reading(copy(.held, dump: "20261311-002335")).details.first == "Export of 20261311-002335")
    }

    @Test func theDateOfADumpIsReadFromItsNameInUniversalTime() {
        let date = musicbrainzDumpDate("20261111-002335")

        #expect(date == Date(timeIntervalSince1970: 1_794_356_615))
        #expect(musicbrainzDumpDate("20261111") == nil)
        #expect(musicbrainzDumpDate("20260230-000000") == nil)
        #expect(musicbrainzDumpDate("2026111a-002335") == nil)
        #expect(musicbrainzDumpDate("20261111-246000") == nil)
    }

    @Test func aCopyBeingReceivedSaysHowFarItIsAndCanBeRemoved() {
        let receiving = reading(copy(.receiving, received: 2_575_000_000, of: 10_300_000_000))

        #expect(receiving.headline == "Receiving a copy")
        #expect(receiving.removable)
        #expect(receiving.progress?.sizes == "2.6 of 10.3 GB")
        #expect(receiving.progress?.percent == "25%")
        #expect(receiving.progress?.spoken == "25%, 2.6 of 10.3 GB")
        #expect(receiving.progress?.received == 2_575_000_000)
        #expect(receiving.progress?.total == 10_300_000_000)
        #expect(receiving.line == "Receiving a copy · 25%")
    }

    @Test func aReceiveOfNoKnownSizeShowsNoBarAndOneReadAheadOfItsSizeIsHeldAtTheEnd() {
        #expect(reading(copy(.receiving)).progress == nil)
        #expect(reading(copy(.receiving)).removable)
        #expect(reading(copy(.receiving, received: 12_000_000_000, of: 10_300_000_000)).progress?.percent == "100%")
        #expect(reading(copy(.receiving, received: 12_000_000_000, of: 10_300_000_000)).progress?.received == 10_300_000_000)
    }

    @Test func aReadingOutsideAReceiveCarriesNoBarEvenWhereBytesRemain() {
        #expect(reading(copy(.held, dump: "20261111-002335", received: 5, of: 10)).progress == nil)
        #expect(reading(copy(.held, dump: "20261111-002335")).line == "A copy is held")
    }

    @Test func theCopyIsAPageOfTheLibraryGroupFoundByItsWords() {
        let place = SettingsPlace.musicbrainzCopy

        #expect(place.group == .library)
        #expect(place.opening == .page(.musicbrainzCopy))
        #expect(place.title == "MusicBrainz copy")
        #expect(Destination.musicbrainzCopy.belongsToSettings)
        #expect(SettingsSearch.matching("musicbrainz").first?.place == place)
        #expect(SettingsSearch.matching("copy").map(\.place).contains(place))
        #expect(SettingsSearch.matching("offline lookups").first?.place == place)
        #expect(SettingsSearch.matching("remove the copy").first?.place == place)
        #expect(SettingsSearch.matching("").map(\.place).contains(place))
    }
}

@Suite struct MusicbrainzCopyRemovalTests {
    @Test func aRemovedCopyTurnsItsSwitchOffAndTouchesNothingElse() {
        var keeping = config(server: "https://own.example")
        keeping.musicbrainzCopy = true
        keeping.favourites = true

        let after = keeping.afterMusicbrainzCopyRemoved()

        var expected = keeping
        expected.musicbrainzCopy = false
        #expect(!after.musicbrainzCopy)
        #expect(after == expected)
        #expect(after.afterMusicbrainzCopyRemoved() == after)
    }

    @Test func aRemovalIsForgottenWhileTheSwitchIsOffWhateverSyncIsDoing() {
        var off = config(enabled: false)
        off.musicbrainzCopy = false
        var offWhileSyncing = config(enabled: true)
        offWhileSyncing.musicbrainzCopy = false
        var on = config(enabled: false)
        on.musicbrainzCopy = true

        #expect(off.forgetsMusicbrainzRemoval)
        #expect(offWhileSyncing.forgetsMusicbrainzRemoval)
        #expect(!on.forgetsMusicbrainzRemoval)
    }
}

@Suite struct FetchingHeadingTests {
    @Test func theHeadingSaysHowManyAreDownloadingAndHowManyWait() {
        #expect(fetchingHeading(downloading: 0, waiting: 0) == "Fetching")
        #expect(fetchingHeading(downloading: 2, waiting: 340) == "Fetching · 2 downloading · 340 waiting")
        #expect(fetchingHeading(downloading: 0, waiting: 3) == "Fetching · 3 waiting")
        #expect(fetchingHeading(downloading: 1, waiting: 0) == "Fetching · 1 downloading")
    }
}

@Suite struct SyncStandingTests {
    let others = [device("This phone", online: true, thisDevice: true), device("Desktop", online: true), device("Tablet", nearby: true)]

    @Test func syncSwitchedOffOrNotConfiguredReadsOff() {
        #expect(syncStanding(status(), config: nil, online: true) == "Off")
        #expect(syncStanding(status(), config: config(enabled: false), online: true) == "Off")
    }

    @Test func withOnlineFeaturesOffItWaitsUnlessKeptToTheNetwork() {
        #expect(syncStanding(status(), config: config(), online: false) == "Waiting for online features")
        #expect(syncStanding(status(.nearby), config: config(nearbyOnly: true), online: false) == "Looking on this network")
    }

    @Test func connectedCountsOtherDevicesOnlineAndNeverThisOne() {
        #expect(syncStanding(status(.connected, devices: others), config: config(), online: true) == "1 device online")
        #expect(syncStanding(status(.connected, devices: [others[0]]), config: config(), online: true) == "No other device online")
        #expect(syncStanding(status(.connected), config: config(), online: true) == "No other device online")
    }

    @Test func nearbyCountsDevicesOnThisNetwork() {
        let two = [device("A", nearby: true), device("B", nearby: true)]

        #expect(syncStanding(status(.nearby, devices: two), config: config(), online: true) == "2 devices on this network")
        #expect(syncStanding(status(.nearby), config: config(), online: true) == "Looking on this network")
    }

    @Test func anUnreachableServerSaysSoWithOrWithoutDevicesNearby() {
        #expect(syncStanding(status(.unreachable), config: config(), online: true) == "Can't reach the server")
        #expect(
            syncStanding(status(.unreachable, devices: [device("A", nearby: true)]), config: config(), online: true)
                == "Server unreachable · 1 device on this network"
        )
    }

    @Test func aRefusalConnectingAndStartingEachHaveTheirWords() {
        #expect(syncStanding(status(.refused), config: config(), online: true) == "The server refused this iPhone")
        #expect(syncStanding(status(.connecting), config: config(), online: true) == "Connecting…")
        #expect(
            syncStanding(status(.connecting, devices: [device("A", nearby: true)]), config: config(), online: true)
                == "Connecting · 1 device on this network"
        )
        #expect(syncStanding(status(.off), config: config(), online: true) == "Starting…")
        #expect(syncStanding(SyncSummary?.none, config: config(), online: true) == "Starting…")
    }

    @Test func aStartThatFailedIsToldApartFromOneStarting() {
        #expect(syncStanding(status(.failed), config: config(), online: true) == "Sync could not start on this iPhone")
        #expect(syncStanding(status(.off), config: config(), online: true) != syncStanding(status(.failed), config: config(), online: true))
    }

    @Test func onlyAStartedSyncRuns() {
        #expect(!SyncStanding.off.runs)
        #expect(!SyncStanding.failed.runs)
        #expect(SyncStanding.connecting.runs)
        #expect(SyncStanding.nearby.runs)
    }
}

@Suite struct PairingCodeTests {
    @Test func theRunningCodeIsShownElseTheOneKept() {
        #expect(PairingCode.shown(running: "RUNNING", kept: "KEPT", starting: nil) == "RUNNING")
        #expect(PairingCode.shown(running: "", kept: "KEPT", starting: nil) == "KEPT")
        #expect(PairingCode.shown(running: nil, kept: "", starting: nil) == nil)
    }

    @Test func theOldCodeIsWithheldWhileANewGroupStartsAndTheNewOneShownOnceItIsReady() {
        #expect(PairingCode.shown(running: "OLD", kept: "NEW", starting: "NEW") == nil)
        #expect(PairingCode.shown(running: "NEW", kept: "NEW", starting: nil) == "NEW")
    }
}

@Suite struct SyncRouteTests {
    @Test func nearbyOnlyWinsWhateverTheServerSays() {
        #expect(SyncRoute(config(nearbyOnly: true, server: "https://own.example")) == .nearby)
    }

    @Test func aBlankOrSpacedServerIsTheHostedOne() {
        #expect(SyncRoute(config()) == .hosted)
        #expect(SyncRoute(config(server: "   ")) == .hosted)
    }

    @Test func anAddressTypedIsYourOwnServer() {
        #expect(SyncRoute(config(server: "https://own.example")) == .own)
    }

    @Test func theRouteShownFollowsTheSavedConfigurationNotTheLastTap() {
        #expect(SyncRoute.shown(composingAddress: false, config: config()) == .hosted)
        #expect(SyncRoute.shown(composingAddress: false, config: config(nearbyOnly: true)) == .nearby)
        #expect(SyncRoute.shown(composingAddress: true, config: config(server: "https://own.example")) == .own)
        #expect(SyncRoute.shown(composingAddress: true, config: config(nearbyOnly: true, server: "https://own.example")) == .nearby)
    }

    @Test func anOwnServerWithNoAddressYetIsShownWhileItsAddressIsTyped() {
        #expect(SyncRoute.shown(composingAddress: true, config: config()) == .own)
        #expect(SyncRoute.shown(composingAddress: true, config: config(nearbyOnly: true)) == .own)
    }

    @Test func aRouteChangeIsSavedAsTheConfigurationItMakes() {
        let own = config(server: "https://own.example")

        #expect(SyncRoute.change(to: .nearby, from: own) == .save(config(nearbyOnly: true, server: "https://own.example")))
        #expect(SyncRoute.change(to: .hosted, from: own) == .save(config()))
        #expect(SyncRoute.change(to: .own, from: config(nearbyOnly: true, server: "https://own.example")) == .save(own))
    }

    @Test func aRouteAlreadyInForceIsKeptAndAnOwnServerWithNoAddressAsksForOne() {
        #expect(SyncRoute.change(to: .hosted, from: config()) == .keep)
        #expect(SyncRoute.change(to: .own, from: config()) == .askForAddress)
        #expect(SyncRoute.change(to: .own, from: config(server: "   ")) == .askForAddress)
    }

    @Test func aFailedWriteLeavesTheSavedRouteShownWhateverWasTapped() {
        let saved = config(server: "https://own.example")

        guard case .save(let attempted) = SyncRoute.change(to: .hosted, from: saved) else {
            Issue.record("a change of route was not saved")
            return
        }

        #expect(SyncRoute(attempted) == .hosted)
        #expect(SyncRoute.shown(composingAddress: false, config: saved) == .own)
    }
}

@Suite struct SyncTransferKeysTests {
    @Test func aRepeatOfTheSameSongFromTheSameDeviceIsNumberedSoNoTwoRowsShareAKey() {
        let rows = SyncTransferKeys.keyed([transfer("Slow Water"), transfer("Slow Water"), transfer("Small Mercies")], as: "active")

        #expect(Set(rows.map(\.key)).count == 3)
        #expect(rows[0].key.hasSuffix("0"))
        #expect(rows[1].key.hasSuffix("1"))
    }

    @Test func aKeyDoesNotChangeWhenAnotherRowArrivesAfterIt() {
        let before = SyncTransferKeys.keyed([transfer("A"), transfer("B")], as: "active").map(\.key)
        let after = SyncTransferKeys.keyed([transfer("A"), transfer("B"), transfer("C")], as: "active").map(\.key)

        #expect(Array(after.prefix(2)) == before)
    }

    @Test func theSameSongInDifferentGroupsOrFromDifferentDevicesKeysApart() {
        let active = SyncTransferKeys.keyed([transfer("Slow Water")], as: "active")[0].key
        let finished = SyncTransferKeys.keyed([transfer("Slow Water")], as: "finished")[0].key
        let elsewhere = SyncTransferKeys.keyed([transfer("Slow Water", from: "Tablet")], as: "active")[0].key

        #expect(active != finished)
        #expect(active != elsewhere)
    }

    @Test func aKeyKeepsItsRowWhateverTheProgress() {
        let early = SyncTransferKeys.keyed([transfer("Slow Water", received: 1, size: 10, .moving)], as: "active")[0]
        let later = SyncTransferKeys.keyed([transfer("Slow Water", received: 9, size: 10, .moving)], as: "active")[0]

        #expect(early.key == later.key)
    }
}

@Suite struct SyncActivityTests {
    @Test func nothingIsHappeningWhenSyncIsOffOrUnknownOrNothingWasAsked() {
        #expect(SyncActivity.of(nil, landing: 0, asked: true) == nil)
        #expect(SyncActivity.of(status(.off), landing: 3, asked: true) == nil)
        #expect(SyncActivity.of(status(.failed), landing: 3, asked: true) == nil)
        #expect(SyncActivity.of(status(), landing: 0, asked: false) == nil)
    }

    @Test func anAskedSyncWithNoTransfersIsSyncing() {
        #expect(SyncActivity.of(status(), landing: 0, asked: true) == .syncing)
    }

    @Test func fetchingCountsSongsWaitingOrMovingAndThoseBeingWrittenIntoTheFolder() {
        let transfers = [
            transfer("A", received: 50, size: 100, .moving),
            transfer("B", .waiting),
            transfer("C", received: 100, size: 100, .landed),
        ]

        let activity = SyncActivity.of(status(transfers: transfers), landing: 2, asked: false)

        #expect(activity == .fetching(songs: 4, fraction: nil))
    }

    @Test func theFractionIsWhatHasArrivedOfWhatIsKnownOnlyWhereEverySizeIsKnown() {
        let sized = [transfer("A", received: 50, size: 100, .moving), transfer("B", received: 30, size: 100, .moving)]

        #expect(SyncActivity.of(status(transfers: sized), landing: 0, asked: false) == .fetching(songs: 2, fraction: 0.4))
        #expect(
            SyncActivity.of(status(transfers: sized + [transfer("C", .waiting)]), landing: 0, asked: false)
                == .fetching(songs: 3, fraction: nil)
        )
    }

    @Test func aTransferNeverCountsMoreThanItsSizeAndLandingAloneShowsNoFraction() {
        let over = [transfer("A", received: 500, size: 100, .moving)]

        #expect(SyncActivity.of(status(transfers: over), landing: 0, asked: false) == .fetching(songs: 1, fraction: 1))
        #expect(SyncActivity.of(status(), landing: 2, asked: false) == .fetching(songs: 2, fraction: nil))
    }

    @Test func anActivityCountedKeepsItsSongsAndDropsItsFraction() {
        #expect(SyncActivity.fetching(songs: 3, fraction: 0.4).counted == .fetching(songs: 3, fraction: nil))
        #expect(SyncActivity.syncing.counted == .syncing)
    }

    @Test func aSummaryLeavesTheTransfersOut() {
        let moving = status(.connected, transfers: [transfer("A", .moving)])

        #expect(SyncSummary(moving) == SyncSummary(status(.connected)))
        #expect(SyncTransfersShown(moving) != SyncTransfersShown(status(.connected)))
    }

    @Test func theContinuedProgressSumsWhatIsLeftToFetchAndNamesTheSongsLeft() {
        let progress = ContinuedProgress.fetched(
            status(transfers: [
                transfer("A", received: 40, size: 100, .moving),
                transfer("B", .waiting),
                transfer("C", received: 100, size: 100, .landed),
            ])
        )

        #expect(progress == ContinuedProgress(done: 40, total: 100, subtitle: "2 songs left"))
    }
}

@Suite struct SyncAnswerTests {
    func answer(
        _ status: SyncStatus,
        activity: SyncActivity? = nil,
        waited: TimeInterval = 5,
        online: Bool = true
    ) -> SyncAnswer {
        SyncAnswer.after(status, activity: activity, config: config(), online: online, waited: waited)
    }

    @Test func nothingIsSaidBeforeTheServiceHadAMomentToAnswer() {
        #expect(answer(status(.refused), waited: 1) == .waiting)
        #expect(answer(status(.off), waited: 0) == .waiting)
    }

    @Test func syncTurnedOffEndsTheAskWithoutAWord() {
        #expect(answer(status(.off)) == .forget)
        #expect(answer(status(.failed)) == .forget)
    }

    @Test func aSettledSyncIsToldWithTheDevicesItReached() {
        let withOthers = status(devices: [device("Desktop", online: true), device("Phone", thisDevice: true)])

        #expect(answer(withOthers, activity: .syncing) == .tell("Synced with 1 device"))
        #expect(answer(status(), activity: .syncing) == .tell("Synced · no other device is online"))
    }

    @Test func aSyncNotYetSettledKeepsWaiting() {
        #expect(answer(status(settled: false), activity: .syncing) == .waiting)
    }

    @Test func aRefusalOrAnUnreachableServerWithNobodyNearbyIsToldAtOnce() {
        #expect(answer(status(.refused)) == .tell("The server refused this iPhone"))
        #expect(answer(status(.unreachable)) == .tell("Can't reach the server"))
    }

    @Test func anUnreachableServerWithADeviceNearbyKeepsAskingTillItGivesUp() {
        let nearby = status(.unreachable, devices: [device("Tablet", nearby: true)])

        #expect(answer(nearby, waited: 10) == .waiting)
        #expect(answer(nearby, waited: SyncAnswer.givesUpAfter) == .forget)
    }

    @Test func anAskStillUnansweredGivesUpAfterTheLimit() {
        #expect(answer(status(.connecting), waited: SyncAnswer.givesUpAfter - 1) == .waiting)
        #expect(answer(status(.connecting), waited: SyncAnswer.givesUpAfter) == .forget)
    }
}

@Suite struct LandingDestinationTests {
    let music = MusicFolder(id: "music", name: "Music", path: "/music", readable: true, writable: true)
    let drive = MusicFolder(id: "drive", name: "Drive", path: "/drive", readable: false, writable: true)
    let shared = MusicFolder(id: "shared", name: "Shared", path: "/shared", readable: true, writable: false)

    @Test func aFolderOutOfReachHoldsTheSongsBackRatherThanSendingThemElsewhere() {
        #expect(LandingDestination.of([drive, music], chosen: "drive") == .away)
        #expect(LandingDestination.of([drive, music], chosen: nil) == .away)
    }

    @Test func theChosenFolderIsTakenElseTheFirstWritableOne() {
        #expect(LandingDestination.of([music, drive], chosen: nil) == .into(music))
        #expect(LandingDestination.of([shared, music], chosen: "shared") == .into(music))
        #expect(LandingDestination.of([music, drive], chosen: "gone") == .into(music))
    }

    @Test func noWritableFolderLeavesNowhereToLand() {
        #expect(LandingDestination.of([shared], chosen: nil) == .nowhere)
        #expect(LandingDestination.of([], chosen: "music") == .nowhere)
    }
}

@Suite struct LandingFoldersTests {
    let music = MusicFolder(id: "music", name: "Music", path: "/music", readable: true, writable: true)
    let drive = MusicFolder(id: "drive", name: "Drive", path: "/drive", readable: false, writable: true)
    let shared = MusicFolder(id: "shared", name: "Shared", path: "/shared", readable: true, writable: false)

    @Test func anUnavailableChosenFolderIsStillTheOneShownSelectedAndMarkedUnavailable() {
        let folders = LandingFolders([music, drive], chosen: "drive")

        #expect(folders.selected == "drive")
        #expect(folders.options.map(\.label) == ["Music", "Drive (unavailable)"])
        #expect(folders.options.map(\.available) == [true, false])
        #expect(LandingDestination.of([music, drive], chosen: "drive") == .away)
    }

    @Test func thePickerNamesTheFolderTheLandingWouldUse() {
        for chosen in [nil, "music", "drive", "shared", "gone"] {
            let folders = LandingFolders([shared, drive, music], chosen: chosen)
            let target = LandingDestination.target([shared, drive, music], chosen: chosen)

            #expect(folders.selected == target?.id)
        }
    }

    @Test func aReachableFolderIsOfferedAsAReplacementAndAnUnreachableOneIsNot() {
        let folders = LandingFolders([music, drive, shared], chosen: "drive")

        #expect(folders.replacement("music") == music)
        #expect(folders.replacement("drive") == nil)
        #expect(folders.replacement("shared") == nil)
        #expect(folders.replacement("gone") == nil)
    }

    @Test func foldersWithoutWriteAccessAreNotOffered() {
        #expect(LandingFolders([shared, music], chosen: nil).options.map(\.id) == ["music"])
        #expect(LandingFolders([shared], chosen: nil).selected == nil)
        #expect(LandingFolders([], chosen: "music").selected == nil)
    }
}

@Suite struct LandingBackoffTests {
    func received(_ id: UInt64) -> ReceivedSong {
        ReceivedSong(id: id, name: "\(id).flac", extension: "flac", song: searchSong("\(id)"))
    }

    let now = Date(timeIntervalSince1970: 1_000_000)

    @Test func everySongWaitingIsLandableUntilOneIsRefused() {
        var backoff = LandingBackoff()
        let waiting = [received(1), received(2)]

        #expect(backoff.landable(waiting, now: now).map(\.id) == [1, 2])

        let dropped1 = backoff.refuse(1, now: now)

        #expect(!dropped1)
        #expect(backoff.landable(waiting, now: now).map(\.id) == [2])
    }

    @Test func aRefusedSongWaitsAMinuteAndThenIsTriedAgain() {
        var backoff = LandingBackoff()
        _ = backoff.refuse(1, now: now)

        #expect(backoff.landable([received(1)], now: now.addingTimeInterval(LandingBackoff.pause - 1)).isEmpty)
        #expect(backoff.landable([received(1)], now: now.addingTimeInterval(LandingBackoff.pause)).count == 1)
    }

    @Test func aSongRefusedThreeTimesInARowIsDroppedAtTheThirdAndForgotten() {
        var backoff = LandingBackoff()

        let dropped2 = backoff.refuse(1, now: now)

        #expect(!dropped2)
        let dropped3 = backoff.refuse(1, now: now)
        #expect(!dropped3)
        let dropped4 = backoff.refuse(1, now: now)
        #expect(dropped4)
        #expect(backoff.landable([received(1)], now: now).count == 1)
        let dropped5 = backoff.refuse(1, now: now)
        #expect(!dropped5)
    }

    @Test func aLandingForgetsItsRefusalsSoTheNextCountStartsAgain() {
        var backoff = LandingBackoff()
        _ = backoff.refuse(1, now: now)
        _ = backoff.refuse(1, now: now)

        backoff.landed(1)

        let dropped6 = backoff.refuse(1, now: now)

        #expect(!dropped6)
        let dropped7 = backoff.refuse(1, now: now)
        #expect(!dropped7)
    }

    @Test func songsNoLongerWaitingAreForgotten() {
        var backoff = LandingBackoff()
        _ = backoff.refuse(1, now: now)
        _ = backoff.refuse(2, now: now)

        backoff.keeping(only: [2])

        #expect(backoff.landable([received(1), received(2)], now: now).map(\.id) == [1])
    }

    @Test func oneSongsRefusalsDoNotPauseTheRest() {
        var backoff = LandingBackoff()
        _ = backoff.refuse(1, now: now)

        #expect(backoff.landable([received(1), received(2), received(3)], now: now).map(\.id) == [2, 3])
    }
}
