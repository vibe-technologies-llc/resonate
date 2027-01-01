import Foundation
import ResonateNative
import Testing

@testable import ResonateLogic

final class SupportFolder: @unchecked Sendable {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("resonate-welcome-\(UUID().uuidString)")

    init() {
        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    }

    func hold(_ name: String) {
        FileManager.default.createFile(atPath: url.appendingPathComponent(name).path, contents: Data("kept".utf8))
    }

    deinit {
        try? FileManager.default.removeItem(at: url)
    }
}

struct UnreadableSecrets: Secrets {
    func read(_ name: String) throws -> String { throw KeychainFailure.unread(interactionNotAllowed) }

    func write(_ name: String, _ value: String) throws {}
}

@Suite struct WelcomeTests {
    let defaults = Defaults(3)
    let support = SupportFolder()
    let items = FakeItems()

    var store: WelcomeStore { WelcomeStore(suiteName: defaults.names[0]) }

    func traces(secrets: (any Secrets)? = nil) -> InstallTraces {
        let accounts = AccountStore(secrets: secrets ?? Keychain(items: items), plainSuite: defaults.names[1], choicesSuite: defaults.names[2])
        return InstallTraces(suites: defaults.names, support: support.url) { try accounts.holdsAnAccount() }
    }

    func owed(secrets: (any Secrets)? = nil) -> Bool {
        let traces = traces(secrets: secrets)
        return Welcome.owed(store) { traces.read() }
    }

    @Test func aFreshInstallIsOwedTheTourAndKeepsItOwed() {
        #expect(owed())
        #expect(store.standing == .owed)
    }

    @Test func leavingMidwayShowsTheTourAgainThoughSettingsWereChosenSince() {
        #expect(owed())

        defaults.first.set("violet", forKey: "accent")
        support.hold("documents.sqlite")
        items.hold("listenbrainz", "token")

        #expect(owed())
    }

    @Test func finishingOrSkippingRecordsTheTourAsSeen() {
        #expect(owed())

        store.keep(.seen)

        #expect(!owed())
        #expect(store.standing == .seen)
    }

    @Test func anInstallFromBeforeTheMarkerWithStoredSettingsCountsAsWelcomed() {
        let kept = UserDefaults(suiteName: defaults.names[2])!

        kept.set(false, forKey: "online")
        kept.synchronize()

        #expect(!owed())
        #expect(store.standing == .seen)
    }

    @Test(arguments: InstallTraces.keptByAnEarlierLaunch)
    func anInstallFromBeforeTheMarkerWithAFileOfItsOwnCountsAsWelcomed(name: String) {
        support.hold(name)

        #expect(!owed())
        #expect(store.standing == .seen)
    }

    @Test(arguments: ["download-accounts", "listenbrainz", "lastfm-session", "spotify-refresh-token", "acoustid-key"])
    func anInstallFromBeforeTheMarkerWithAnAccountInTheKeychainCountsAsWelcomed(secret: String) {
        items.hold(secret, "kept")

        #expect(!owed())
        #expect(store.standing == .seen)
    }

    @Test func theSyncCodeMintedOnEveryLaunchIsNoAccount() {
        items.hold("sync-key", "code")

        #expect(owed())
    }

    @Test func aKeychainThatCannotBeReadDecidesNothingThisLaunch() {
        #expect(!owed(secrets: UnreadableSecrets()))
        #expect(store.standing == nil)

        #expect(owed())
    }

    @Test func aMarkerANewerBuildWroteReadsAsSeen() {
        defaults.first.set("revisited", forKey: WelcomeStore.key)

        #expect(store.standing == .seen)
        #expect(!owed())
    }

    @Test func theStepsRunInOrderThroughEveryGuideCard() {
        var place = WelcomePlace()
        var visited: [String] = []

        while place.step != .done {
            visited.append(place.step == .guide ? "guide.\(place.card)" : "\(place.step)")
            place.forward()
        }
        place.forward()

        #expect(visited == ["welcome", "look", "library", "accounts", "mainService", "guide.library", "guide.playing", "guide.sound", "guide.lyrics", "guide.together"])
        #expect(place.step == .done)
        #expect(!place.skippable)
    }

    @Test func goingBackFromTheEndLandsOnTheLastGuideCardAndStopsAtTheWelcome() {
        var place = WelcomePlace(step: .done)

        place.back()
        #expect(place.step == .guide)
        #expect(place.card == .together)

        for _ in 0..<20 { place.back() }
        #expect(place.step == .welcome)
        #expect(!place.canGoBack)
    }

    @Test func theGuideStartsAtItsFirstCardWhenReachedAgain() {
        var place = WelcomePlace(step: .mainService, card: .lyrics)

        place.forward()

        #expect(place.step == .guide)
        #expect(place.card == .library)
    }

    @Test func theProgressSaysTheStepAndItsName() {
        #expect(WelcomePlace(step: .library).spokenPosition == "Step 3 of 7, Bring your music")
    }

    @Test func aHostedServiceIsNoAccountButAServerSignedIntoIs() {
        let hosted = DownloadAccount.empty(for: .monochrome)
        var subsonic = DownloadAccount.empty(for: .subsonic)
        subsonic.server = "https://music.example"

        #expect(WelcomeAccount.setUp(providers: [hosted], scrobbling: nil, spotifySignedIn: false, otherDevices: 0).isEmpty)
        #expect(WelcomeAccount.setUp(providers: [hosted, subsonic], scrobbling: nil, spotifySignedIn: false, otherDevices: 0) == [.providers])
    }

    @Test func eachServiceCountsOnceItIsSignedInto() {
        let listening = ScrobbleAccount(listenbrainzToken: "", lastfmKey: "key", lastfmSecret: "secret", lastfmSession: "")
        let signed = ScrobbleAccount(listenbrainzToken: "", lastfmKey: "key", lastfmSecret: "secret", lastfmSession: "session")

        #expect(WelcomeAccount.setUp(providers: [], scrobbling: listening, spotifySignedIn: false, otherDevices: 0).isEmpty)
        #expect(
            WelcomeAccount.setUp(providers: [], scrobbling: signed, spotifySignedIn: true, otherDevices: 2) == [.scrobbling, .spotify, .sync]
        )
    }

    @Test func appleMusicIsACardOfItsOwnBesideTheOtherProviders() {
        let appleMusic = DownloadAccount.empty(for: .appleMusic)

        #expect(
            WelcomeAccount.setUp(providers: [appleMusic], scrobbling: nil, spotifySignedIn: false, otherDevices: 0) == [.appleMusic]
        )
        #expect(WelcomeAccount.allCases.first == .appleMusic)
        #expect(WelcomeAccount.appleMusic.place.opening == .page(.appleMusic))
    }

    @Test func theSummarySaysWhatWasSetUp() {
        let bare = WelcomeSummary(accent: "Resonate", background: .flowing, folders: 0, songs: 0, accounts: [])
        let full = WelcomeSummary(accent: "Violet", background: .plain, folders: 1, songs: 1204, accounts: ["Spotify", "Device sync"])
        let local = WelcomeSummary(accent: "Violet", background: .still, folders: 0, songs: 1, accounts: [])

        #expect(bare.look == "Resonate accent · Flowing background")
        #expect(bare.library == "No folder yet")
        #expect(bare.signedIn == "No services yet")
        #expect(full.look == "Violet accent · Plain background")
        #expect(full.library == "1 folder · 1204 songs")
        #expect(full.signedIn == "Spotify · Device sync")
        #expect(local.library == "1 song")
    }

    @Test func theBackgroundChoiceFollowsTheTwoStoredSwitches() {
        #expect(WelcomeBackground(themed: true, moving: true) == .flowing)
        #expect(WelcomeBackground(themed: true, moving: false) == .still)
        #expect(WelcomeBackground(themed: false, moving: true) == .plain)
        #expect(WelcomeBackground.plain.themed == false)
        #expect(WelcomeBackground.still.moving == false)
    }

    @Test func theTourIsFoundInSettingsAndOpenedFromTheAppGroup() {
        #expect(SettingsSearch.matching("tour").first?.place == .welcome)
        #expect(SettingsSearch.matching("onboarding").first?.place == .welcome)
        #expect(SettingsPlace.welcome.group == .app)
        #expect(SettingsPlace.welcome.opening == .welcome)
    }
}
