import Foundation
import Network
import Observation
import ResonateLogic
import ResonateNative
import Synchronization
import UIKit

struct PlaylistSync: Equatable {
    let playlist: UInt64
    let missing: UInt32
    let kept: Bool
}

enum ArtistLookup {
    case idle
    case looking
    case found(ArtistInformation)
    case missing
}

typealias PlaylistEdited = @MainActor (String?) -> Void

struct WantedSaving: Sendable {
    let saved: UInt64
    let failure: (any Swift.Error)?
}

private let certificateBytesAtMost = 1_048_576

@MainActor
@Observable
final class Features {
    private static let scrobbleEvery: Duration = .seconds(30)
    private static let syncForeground: Duration = .seconds(2)
    private static let syncBackground: Duration = .seconds(30)
    private static let syncAsked: Duration = .seconds(1)
    private static let musicbrainzCopyFollowed: Duration = .seconds(1)
    private static let visualizerFrame: Duration = .milliseconds(33)
    private static let loudnessFrame: Duration = .milliseconds(50)
    private static let visualizerRetry: Duration = .seconds(2)
    private static let artGenerationsAtMost = 4096
    private static let artStampsAtMost = 20_000
    nonisolated private static let wantedChunk = 500

    @ObservationIgnored private unowned let library: Library
    @ObservationIgnored private let accounts = AccountStore(secrets: Keychain())
    @ObservationIgnored private let settings = UserDefaults(suiteName: "library-features") ?? .standard
    @ObservationIgnored private let artworks = ArtworkCache()
    @ObservationIgnored lazy var enrichment = Enrichment(library: library)
    @ObservationIgnored lazy var home = HomeFeed(library: library)
    @ObservationIgnored lazy var downloads = DownloadQueue(library: library)
    @ObservationIgnored lazy var listening = Listening(library: library)
    @ObservationIgnored lazy var room = RoomCorrectionState(library: library)
    @ObservationIgnored lazy var measured = MeasuredCorrectionState(library: library) { [unowned self] in adopt($0) }
    @ObservationIgnored lazy var listeningTest = ListeningTestState(library: library)
    @ObservationIgnored lazy var together = TogetherState(library: library)
    @ObservationIgnored lazy var newReleases = NewReleasesState(library: library)
    @ObservationIgnored lazy var wrappedReminding = WrappedReminding(library: library)
    @ObservationIgnored private lazy var transfers = BackgroundHold(
        name: said("sync.background.fetching"),
        continued: BackgroundHold.transfers,
        expired: { [unowned self] in transferHoldLapsed = true }
    )
    @ObservationIgnored private var transferHoldLapsed = false

    var tidalAuthorization: TidalAuthorization?
    var tidalBusy = false
    var jellyfinCode: String?
    var jellyfinBusy = false
    var lastfmAddress: String?
    var lastfmBusy = false
    var corrections: [AutoEqDevice] = []
    var correctionsFor: String?
    var searchingCorrections = false
    var applyingCorrection = false
    var scrobbleAccount: ScrobbleAccount?
    var scrobbleStatus: String?
    private(set) var historyKept: KeptHistory
    private(set) var historyBusy = false
    var historyStatus: String?
    var providers = ProviderAccounts() {
        didSet {
            servedChanged()
            rankSearch { $0.lead(among: providers.linked) }
        }
    }
    var online: Bool {
        didSet {
            servedChanged()
            together.networkRulesChanged()
        }
    }
    var explore: Bool {
        didSet { settings.set(explore, forKey: "explore") }
    }
    private(set) var suggestedBy: SuggestedBy
    private(set) var serviceRoles: ServiceRoleChoices {
        didSet { servedChanged() }
    }
    private(set) var serviceBackends: [ServiceBackend] = []
    private(set) var servedGeneration = 0
    @ObservationIgnored private var servedGiven: ServedBinding?
    private(set) var served = ServedChoice()
    private(set) var orders: ServiceOrders {
        didSet { servedChanged() }
    }
    private(set) var searchPlaces: [SearchPlace] = []
    private(set) var appleMusic = AppleMusicSigning()
    @ObservationIgnored private var appleMusicSettled = 0
    @ObservationIgnored private var appleMusicCancelling: Task<Void, Never>?
    var hostedServices: Bool {
        didSet { servedChanged() }
    }
    private(set) var enrichOnMetered: Bool
    private(set) var albumsAsRows: Bool
    private(set) var downloadOnMetered: Bool
    var statistics: LibraryStatistics?
    var listeningDetail: ListeningDetail?
    private(set) var listeningBars: [ListeningBar] = []
    private(set) var listeningBarsSpan: UInt32 = 0
    private(set) var listenedCovers = ListenedCovers()
    var libraryBreakdown: LibraryBreakdown?
    var statisticsLoading = false
    private(set) var statisticsDays: UInt32?
    private(set) var wrappedYear: WrappedYear?
    var lyrics: LyricSheet?
    var lyricsLoading = false
    var lyricsUnread: UInt64?
    var recognitionKey = ""
    var recognition: [RecognitionCandidate] = []
    var recognitionBusy = false
    var analysis: AnalysisReport?
    var analysisBusy = false
    var analysisProgress: Float?
    var inspector: Inspector?
    var sharing: SharedLink?
    @ObservationIgnored private var shareRequest = 0
    var inspectorTrack: UInt64?
    var inspectorArtist: ArtistLookup = .idle
    var playlists: [MusicPlaylist] = [] {
        didSet { foldNames() }
    }
    @ObservationIgnored private var foldedNames: [String: String] = [:]
    @ObservationIgnored private var writableKinds: [String: Bool] = [:]
    @ObservationIgnored private var keptPlaylistRows: [Track] = []
    @ObservationIgnored private var playlistRowsWritten = 0

    var playlistRows: [Track] {
        get {
            access(keyPath: \.playlistRows)
            return keptPlaylistRows
        }
        set {
            playlistRowsWritten += 1
            withMutation(keyPath: \.playlistRows) { keptPlaylistRows = newValue }
        }
    }
    var openPlaylist: UInt64?
    var playlistToShow: UInt64?
    var followedProfiles: [ProfileFollowed] = []
    var spotifyAccount = SpotifyAccount()
    var spotifyAddress: String?
    var spotifySigningIn = false
    private var spotifyRequest = 0
    var followingProfile = false
    var onlineQuery = "" {
        didSet { if onlineQuery != oldValue { askOnline() } }
    }
    private(set) var onlineFound = OnlineFound()
    private(set) var onlineAsking: SearchFrom?
    var wanted: [WantedSong] = []
    var searching = false
    var enriching = false
    var samples: [Float] = []
    @ObservationIgnored private var artStamps: [UInt64: ArtStamp] = [:]
    @ObservationIgnored private var artStamped = 0
    private(set) var artEpoch = 0
    @ObservationIgnored private var portraitStamps: [String: ArtStamp] = [:]
    @ObservationIgnored private var portraitsLacking: Set<String> = []
    private(set) var portraitEpoch = 0
    var syncConfig: SyncConfig? {
        didSet { library.wakePoll() }
    }
    private(set) var syncCodeUnkept = false
    private(set) var syncCodeStarting: String?
    @ObservationIgnored private var secretsUnread = false
    @ObservationIgnored private var unreadReported = false
    var syncStatus: SyncStatus? {
        didSet { syncStatusMoved() }
    }
    var musicbrainzCopy: MusicbrainzCopy?
    private(set) var syncSummary: SyncSummary?
    private(set) var syncTransfers: SyncTransfersShown?
    private(set) var syncActivity: SyncActivity?
    private(set) var syncActive = false
    private(set) var syncActivityCounted: SyncActivity?
    var syncHandoffs: [HandedOff] = []
    var syncFolder: String?
    var syncNotice: String?
    var playlistSync: PlaylistSync?
    var transferring = false {
        didSet {
            if transferring != oldValue { library.wakePoll() }
        }
    }
    var syncAskedAt: Date? {
        didSet { syncActivityMoved() }
    }
    var syncLanding = 0 {
        didSet { syncActivityMoved() }
    }
    var pairingOffered: String?
    var localNetworkRefused = false
    @ObservationIgnored private var joinWaiting: String?
    var tagsUndoable = false
    var organising = false
    var organiseUndo: (folder: String, back: [FiledSong])?

    @ObservationIgnored private var inspectorRequest = 0
    @ObservationIgnored private var inspectorArtistRequest = 0
    @ObservationIgnored private var statisticsRequest = 0
    @ObservationIgnored private var correctionRequest = 0
    @ObservationIgnored private var analysisRequest = 0
    @ObservationIgnored private var recognitionRequest = 0
    @ObservationIgnored private var analysisFollowing: Task<Void, Never>?
    @ObservationIgnored private var lyricRequest = 0
    @ObservationIgnored private var lyricNudging: Task<Void, Never>?
    @ObservationIgnored private var playlistRequest = 0
    @ObservationIgnored private var searchRequest = 0
    @ObservationIgnored private var tidalRequest = 0
    @ObservationIgnored private var jellyfinRequest = 0
    @ObservationIgnored private var lastfmRequest = 0
    @ObservationIgnored private var onlinePending: Task<Void, Never>?
    @ObservationIgnored private var onlineAnswers = OnlineAnswers()
    @ObservationIgnored private var submitting: Task<Void, Never>?
    @ObservationIgnored private var scrobbleNap: Task<Void, Never>?
    @ObservationIgnored private var visualization: Task<Void, Never>?
    @ObservationIgnored private var syncPolling: Task<Void, Never>?
    @ObservationIgnored private var syncNap: Task<Void, Never>?
    @ObservationIgnored private var nearby: NearbyDevices?
    @ObservationIgnored private var network: NWPathMonitor?
    @ObservationIgnored private var power: (any NSObjectProtocol)?
    @ObservationIgnored private var arriving: Task<Void, Never>?
    @ObservationIgnored private var landing: Task<Void, Never>?
    @ObservationIgnored private var linkedFollowing: Task<Void, Never>?
    @ObservationIgnored private var linkedGeneration = 0
    @ObservationIgnored private var landedSongs = 0
    @ObservationIgnored private(set) var unmetered = false
    @ObservationIgnored private var connection = ConnectionMeter.unknown
    @ObservationIgnored private var artRevision: UInt64?
    var withVariants: Set<UInt64> = []
    @ObservationIgnored var foreground = UIApplication.shared.applicationState != .background {
        didSet {
            guard foreground != oldValue else { return }
            tellWhilePlaying(told: !foreground)
            library.nowPlaying.sightMoved(away: !foreground)
            if foreground {
                library.drawnAgain()
                library.nudgePoll()
            } else {
                library.wakePoll()
            }
            wakeSyncPoll()
            wakeScrobbling()
            enrichment.foregroundChanged(foreground)
            downloads.foregroundChanged(foreground)
            followLinkedPlaylists()
            newReleases.follow()
            tapHoldersChanged()
        }
    }
    @ObservationIgnored private var landingBackoff = LandingBackoff()
    @ObservationIgnored private let landingJournal = LandingJournal()
    @ObservationIgnored private var leftAt: Date?

    init(library: Library) {
        self.library = library
        explore = settings.object(forKey: "explore") == nil || settings.bool(forKey: "explore")
        suggestedBy = SuggestedBy.kept(in: settings)
        serviceRoles = ServiceRoleChoices.kept(in: settings)
        orders = ServiceOrders.kept(in: settings)
        online = settings.object(forKey: "online") == nil ? true : settings.bool(forKey: "online")
        hostedServices = settings.object(forKey: "hosted-services") == nil ? true : settings.bool(forKey: "hosted-services")
        enrichOnMetered = settings.bool(forKey: "enrich-on-metered")
        albumsAsRows = settings.bool(forKey: "albums-as-rows")
        downloadOnMetered = MeteredDownloads.allowed(in: settings)
        historyKept = ListeningHistory.kept(in: settings)
        syncFolder = settings.string(forKey: "sync-folder")
        watchClosely(closely: false)
        tellWhilePlaying(told: !foreground)
    }

    var correctionBusy: Bool { searchingCorrections || applyingCorrection }

    var servedAccounts: [DownloadAccount] { providers.served(online: online, hosted: hostedServices) }

    var serving: Bool { !served.services.isEmpty }

    func chooseServed(_ scheme: String) {
        served.choose(scheme)
    }

    private var servedBinding: ServedBinding {
        ServedBinding(
            accounts: servedAccounts,
            roles: serviceRoles,
            order: orders.providers,
            setUp: providers.served(online: true, hosted: hostedServices)
        )
    }

    private func servedChanged() {
        let binding = servedBinding
        guard binding != servedGiven else { return }
        servedGiven = binding
        servedGeneration += 1
        let generation = servedGeneration
        Task { [weak self] in
            guard let native = try? await self?.library.player() else { return }
            guard let given = try? await Work.aside({ ServicesGiven(binding, by: native) }) else { return }
            guard let self else { return }
            keepMintedJellyfinDevices(given.minted)
            guard generation == servedGeneration else { return }
            served.offer(given.services)
            serviceBackends = given.backends
            searchPlaces = given.places
            onlineAnswers.forget()
            downloads.wantsChanged()
            if onlineFound.isUnanswered { askOnline() }
        }
    }

    func serverAnswer<Value: Sendable>(_ ask: @escaping @Sendable (MobilePlayer) throws -> Value) async throws -> Value {
        let native = try await library.player()
        let binding = servedBinding
        return try await Work.aside {
            binding.bind(to: native)
            return try ask(native)
        }
    }

    func versionSearches(_ track: Track) async throws -> VersionsOffered {
        let native = try await library.player()
        let id = track.id
        return try await Work.aside {
            VersionsOffered(
                searches: try native.versionSearches(id: id),
                chosen: try native.versionChosen(id: id) != nil
            )
        }
    }

    func findVersions(_ track: Track, _ search: VersionSearch) async throws -> FoundVersions {
        let id = track.id
        return try await serverAnswer { try $0.findVersions(id: id, search: search) }
    }

    func chooseVersion(_ track: Track, _ version: SongVersion) {
        let id = track.id
        work { [weak self] _ in
            guard let self else { return }
            let chosen = try await self.serverAnswer { try $0.chooseVersion(id: id, version: version) }
            if let download = chosen.download {
                await self.downloadVersions([download])
            } else {
                self.library.play([track], at: 0)
            }
            self.rereadVariants()
            self.library.notice(chosen.said)
        }
    }

    func downloadVersions(_ songs: [SearchSong]) async {
        await rereadWanted()
        downloads.wantsChanged()
        downloads.enqueue(songs)
    }

    func keepHigherVersions(_ picked: [HigherVersionPicked]) async {
        do {
            let kept = try await serverAnswer { try $0.keepHigherVersions(picked: picked) }
            if !kept.downloading.isEmpty { await downloadVersions(kept.downloading) }
            rereadVariants()
            library.notice(
                HigherVersionRows.told(
                    HigherKept(
                        chosen: Int(kept.chosen),
                        downloading: kept.downloading.count,
                        passedOver: Int(kept.passedOver)
                    )
                )
            )
        } catch {
            library.report(error)
        }
    }

    func higherVersionsOf(_ playlist: UInt64) async throws -> HigherVersions {
        try await serverAnswer { try $0.higherVersionsOf(playlist: playlist) }
    }

    func rereadVariants() {
        Task { [weak self] in
            guard let self, let native = try? await self.library.player() else { return }
            guard let held = try? await Work.onScreen({ Set(try native.songsWithVariants()) }) else { return }
            if held != self.withVariants { self.withVariants = held }
        }
    }

    func variantsOf(_ track: Track) async throws -> [SongVariant] {
        let native = try await library.player()
        let id = track.id
        return try await Work.aside { try native.variantsOf(id: id) }
    }

    func chooseVariant(_ track: Track, _ variant: SongVariant) {
        let id = track.id
        let chosen = variant.id
        work { [weak self] native in
            let told = try await Work.aside { try native.chooseVariant(song: id, variant: chosen) }
            self?.rereadVariants()
            self?.library.notice(told)
        }
    }

    func forgetVersionChosen(_ track: Track) {
        let id = track.id
        work { [weak self] native in
            let told = try await Work.aside { try native.forgetVersionChosen(id: id) }
            self?.library.play([track], at: 0)
            self?.library.notice(told)
        }
    }

    func favourServed(_ uri: String, _ favourite: Bool) async throws {
        try await serverAnswer { try $0.favourServedSong(uri: uri, favoured: favourite) }
    }

    private func work(
        _ action: @escaping @MainActor (MobilePlayer) async throws -> Void,
        finally: @escaping @MainActor () -> Void = {}
    ) {
        Task {
            defer { finally() }
            do {
                let native = try await library.player()
                try await action(native)
            } catch is CancellationError {
            } catch {
                library.report(error)
            }
        }
    }

    private func aside<Value: Sendable>(
        _ native: MobilePlayer,
        _ body: @escaping @Sendable (MobilePlayer) throws -> Value
    ) async throws -> Value {
        try await Work.aside { try body(native) }
    }

    func initialize(_ native: MobilePlayer) {
        if let scene = library.staged {
            online = scene.online
            return
        }
        room.restore(native)
        native.configureOnline(enabled: online)
        native.configureHostedServices(enabled: hostedServices)
        native.configureServiceRoles(chosen: serviceRoles.chosen)
        native.configureProviderOrder(order: orders.providers)
        native.configureSearchOrder(order: orders.search)
        native.configureSuggestionAlgorithm(algorithm: suggestedBy)
        native.configureEnrichOnMetered(allowed: enrichOnMetered)
        native.configureDownloadOnMetered(allowed: downloadOnMetered)
        let kept = historyKept
        work { [weak self] native in
            let forgotten = try await Work.aside { try Features.aged(native, kept) }
            self?.historyForgotten(forgotten)
        }
        together.tellName(to: native)
        Task { [weak self] in
            await self?.readSecrets()
            self?.begin(native)
        }
    }

    private func begin(_ native: MobilePlayer) {
        downloads.recover(native)
        downloads.wantsChanged()
        if let left = landingJournal.left {
            let folders = library.folders
            Task { [weak self] in
                guard let indexed = try? await Work.aside({ Set(try native.songUris()) }) else { return }
                if !indexed.contains(left) {
                    _ = try? await Work.aside { folders.delete(left) }
                }
                self?.landingJournal.finish(ifStill: left)
            }
        }
        submitting?.cancel()
        submitting = Task { [weak self] in await self?.submitScrobbles(native) }
        watchNetwork()
        syncPolling?.cancel()
        syncPolling = Task { [weak self] in await self?.pollSync(native) }
        work({ [weak self] native in try await self?.applySync(native) }, finally: { [weak self] in self?.together.syncSettled() })
        followLinkedPlaylists()
        newReleases.begin()
        Task { [weak self] in
            await self?.library.forgetMissing()
            await self?.refreshChangedArt(native)
            self?.enrichment.begin()
        }
    }

    private func readSecrets() async {
        let store = accounts
        let settled = appleMusicSettled
        let native = try? await library.player()
        guard let read = try? await Work.aside({
            SecretsRead(
                providers: Result { try store.readProviders() },
                appleMusicSignedIn: native?.appleMusicSignedIn() ?? false,
                scrobbling: Result { try store.readScrobbling() },
                spotify: Result { try store.readSpotify() },
                recognition: Result { try store.readRecognitionKey() },
                sync: Result { try store.readSync(minting: { try syncNewCode() }) }
            )
        }) else { return }
        var failure: (any Swift.Error)?
        switch read.providers {
        case .success(var value):
            value.appleMusicSignedIn = settled == appleMusicSettled ? read.appleMusicSignedIn : providers.appleMusicSignedIn
            providers = value
        case .failure(let error): failure = error
        }
        switch read.scrobbling {
        case .success(let value):
            scrobbleAccount = value
            wakeScrobbling()
        case .failure(let error): failure = error
        }
        switch read.spotify {
        case .success(let value):
            spotifyAccount = value
            work { native in native.configureSpotify(clientId: value.clientId, refreshToken: value.refreshToken) }
        case .failure(let error): failure = error
        }
        switch read.recognition {
        case .success(let value): recognitionKey = value
        case .failure(let error): failure = error
        }
        switch read.sync {
        case .success(let value):
            syncConfig = value
            syncCodeUnkept = false
        case .failure(let error):
            failure = error
            syncCodeUnkept = error is SyncCodeUnkept
        }
        secretsUnread = failure != nil
        if let failure, !unreadReported {
            unreadReported = true
            library.report(failure)
        }
        if let code = joinWaiting, syncConfig != nil { joinSync(code) }
    }

    func wakeScrobbling() {
        scrobbleNap?.cancel()
    }

    private func submitScrobbles(_ native: MobilePlayer) async {
        var lastPlaying: UInt64?
        var settled = false
        while !Task.isCancelled {
            let activeAccount = scrobbleAccount.flatMap { account in
                online && (!account.listenbrainzToken.isEmpty || !account.lastfmSession.isEmpty) ? account : nil
            }
            let playingNow = library.snapshot?.transport == .playing
            let idleInBackground = !foreground && !playingNow && lastPlaying == nil && settled
            let pause = (activeAccount == nil || idleInBackground) ? Polling.untilWoken : Self.scrobbleEvery
            let nap = Task { _ = try? await Task.sleep(for: pause) }
            scrobbleNap = nap
            await withTaskCancellationHandler { await nap.value } onCancel: { nap.cancel() }
            guard !Task.isCancelled else { return }
            guard let account = scrobbleAccount, online,
                !account.listenbrainzToken.isEmpty || !account.lastfmSession.isEmpty
            else { continue }
            let state = library.snapshot
            let playing = state?.transport == .playing ? state?.current?.id : nil
            let fresh = playing != lastPlaying ? playing : nil
            var moved = false
            do {
                let count = try await aside(native) { try $0.submitScrobbles(account: account, playing: fresh) }
                lastPlaying = playing
                if count > 0 {
                    moved = true
                    scrobbleStatus = said("scrobbling.submitted", Int(count))
                }
            } catch {
                scrobbleStatus = explained(error)
            }
            do {
                let told = try await aside(native) { try $0.tellLoves(account: account) }
                if let sentence = Self.sentence(told) {
                    moved = true
                    scrobbleStatus = sentence
                }
            } catch {
                scrobbleStatus = explained(error)
            }
            settled = !moved && playing == nil
        }
    }

    private static func sentence(_ told: FavouritesTold) -> String? {
        let parts = [
            told.loved > 0 ? said("scrobbling.told.loved", Int(told.loved)) : nil,
            told.takenBack > 0 ? said("scrobbling.told.taken-back", Int(told.takenBack)) : nil,
            told.refused > 0 ? said("scrobbling.told.refused", Int(told.refused)) : nil,
        ].compactMap { $0 }
        guard let first = parts.first else { return nil }
        let sentence = parts.joined(separator: ", ")
        return first.prefix(1).uppercased() + sentence.dropFirst()
    }

    func tick(_ snapshot: Snapshot) {
        enrichment.playing(snapshot.current?.id)
    }

    func setOnline(_ enabled: Bool) {
        work { [weak self] native in
            native.configureOnline(enabled: enabled)
            await MainActor.run {
                self?.online = enabled
                self?.settings.set(enabled, forKey: "online")
                self?.wakeScrobbling()
                self?.downloads.wantsChanged()
                self?.followLinkedPlaylists()
                self?.newReleases.follow()
                if enabled {
                    self?.enrichment.begin()
                    self?.askOnline()
                } else {
                    self?.enrichment.read()
                }
            }
            try await self?.applySync(native)
        }
    }

    func setHostedServices(_ enabled: Bool) {
        work { [weak self] native in
            native.configureHostedServices(enabled: enabled)
            await MainActor.run {
                self?.hostedServices = enabled
                self?.settings.set(enabled, forKey: "hosted-services")
            }
        }
    }

    func suggest(by algorithm: SuggestedBy) {
        guard algorithm != suggestedBy else { return }
        algorithm.keep(in: settings)
        library.native?.configureSuggestionAlgorithm(algorithm: algorithm)
        suggestedBy = algorithm
    }

    func turn(_ role: ServiceRole, of scheme: String, on: Bool) {
        var choices = serviceRoles
        choices.turn(role, of: scheme, on: on)
        guard choices != serviceRoles else { return }
        choices.keep(in: settings)
        library.native?.configureServiceRoles(chosen: choices.chosen)
        serviceRoles = choices
    }

    var everyDownloadTurnedOff: Bool {
        serviceRoles.turnsEveryDownloadOff(among: serviceBackends)
    }

    func rankProviders(_ change: (inout ServiceOrders) -> Void) {
        var changed = orders
        change(&changed)
        guard changed.providers != orders.providers else { return }
        changed.keep(in: settings)
        orders = changed
    }

    func rankSearch(_ change: (inout ServiceOrders) -> Void) {
        var changed = orders
        change(&changed)
        guard changed != orders else { return }
        changed.keep(in: settings)
        let asksOthers = changed.search != orders.search
        orders = changed
        guard asksOthers else { return }
        library.native?.configureSearchOrder(order: changed.search)
        searchOrderChanged()
    }

    private func searchOrderChanged() {
        let binding = servedBinding
        let order = orders.search
        onlineAnswers.forget()
        Task {
            guard let native = try? await library.player(),
                let places = try? await Work.aside({ native.searchPlaces(accounts: binding.setUp) }),
                order == orders.search
            else { return }
            searchPlaces = places
            askOnline()
        }
    }

    func setEnrichOnMetered(_ enabled: Bool) {
        work { [weak self] native in
            native.configureEnrichOnMetered(allowed: enabled)
            await MainActor.run {
                self?.enrichOnMetered = enabled
                self?.settings.set(enabled, forKey: "enrich-on-metered")
            }
        }
    }

    func setDownloadOnMetered(_ enabled: Bool) {
        work { [weak self] native in
            native.configureDownloadOnMetered(allowed: enabled)
            await MainActor.run {
                guard let self else { return }
                self.downloadOnMetered = enabled
                MeteredDownloads.keep(enabled, in: self.settings)
            }
        }
    }

    var pollHeld: Bool {
        transferring
    }

    var syncRuns: Bool {
        guard let config = syncConfig, config.enabled else { return false }
        return online || config.nearbyOnly
    }

    func saveSync(_ config: SyncConfig) {
        let previous = syncConfig
        let store = accounts
        syncConfig = config
        together.networkRulesChanged()
        work { [weak self] native in
            do {
                try await Work.inSecrets { try store.writeSync(config) }
            } catch {
                if self?.syncConfig == config { self?.syncConfig = previous }
                if self?.syncCodeStarting == config.key { self?.syncCodeStarting = nil }
                throw error
            }
            try await self?.applySync(native)
        }
    }

    func keepSyncCertificate(_ url: URL) {
        let name = url.lastPathComponent
        work { [weak self] native in
            let pem = try await Work.aside { try Self.certificate(at: url) }
            try await Work.inSync { try native.syncKeepCertificate(pem: pem) }
            guard var config = self?.syncConfig else { return }
            config.certificate = name
            self?.saveSync(config)
        }
    }

    func followMusicbrainzCopy() async {
        while !Task.isCancelled {
            guard let native = try? await library.player() else { return }
            guard let copy = try? await Work.aside({ native.musicbrainzCopy() }) else { return }
            if musicbrainzCopy != copy { musicbrainzCopy = copy }
            guard copy.standing == .receiving else { return }
            try? await Task.sleep(for: Self.musicbrainzCopyFollowed)
        }
    }

    func removeMusicbrainzCopy() {
        work { [weak self] native in
            let copy = try await Work.aside {
                try native.removeMusicbrainzCopy()
                return native.musicbrainzCopy()
            }
            self?.musicbrainzCopy = copy
            if let config = self?.syncConfig { self?.saveSync(config.afterMusicbrainzCopyRemoved()) }
            self?.library.notice(said("musicbrainz.copy.removed"))
        }
    }

    func forgetSyncCertificate() {
        work { [weak self] native in
            try await Work.inSync { try native.syncForgetCertificate() }
            guard var config = self?.syncConfig else { return }
            config.certificate = ""
            self?.saveSync(config)
        }
    }

    nonisolated private static func certificate(at url: URL) throws -> Data {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        let handle = try FileHandle(forReadingFrom: url)
        defer { try? handle.close() }
        return try handle.read(upToCount: certificateBytesAtMost + 1) ?? Data()
    }

    func joinSync(_ code: String) {
        guard let spelled = syncCodeSpelled(code: code) else {
            library.notice(said("sync.pairing.not-a-code"))
            return
        }
        guard var config = syncConfig else {
            joinWaiting = spelled
            library.notice(said("sync.join.waiting"))
            return
        }
        joinWaiting = nil
        config.key = spelled
        config.enabled = true
        startGroup(config)
    }

    func offerPairing(_ link: String) {
        guard let code = syncCodeInLink(link: link) else {
            library.notice(said("sync.join.no-code"))
            return
        }
        guard code != syncStatus?.code, code != syncConfig?.key else {
            library.notice(said("sync.join.already"))
            return
        }
        pairingOffered = code
    }

    func newSyncGroup() {
        guard var config = syncConfig else { return }
        do {
            config.key = try syncNewCode()
            startGroup(config)
        } catch {
            library.report(error)
        }
    }

    private func startGroup(_ config: SyncConfig) {
        if config.key != syncConfig?.key { syncCodeStarting = config.key }
        saveSync(config)
    }

    func retrySync() {
        work { [weak self] native in
            try await self?.syncedBy(native) { try native.syncRetry() }
        }
    }

    func forgetSyncDevices(_ devices: [SyncedDevice]) {
        let ids = devices.map(\.id)
        let names = devices.map(\.name)
        guard !ids.isEmpty else { return }
        work { [weak self] native in
            let status = try await Work.aside {
                for id in ids { _ = try native.syncForgetDevice(id: id) }
                return native.syncStatus()
            }
            guard let self else { return }
            if syncStatus != status { syncStatus = status }
            library.notice(names.count == 1 ? said("sync.devices.removed.one", names[0]) : said("sync.devices.removed", names.count))
        }
    }

    func chooseSyncFolder(_ folder: MusicFolder) {
        syncFolder = folder.id
        settings.set(folder.id, forKey: "sync-folder")
    }

    func loadPlaylistSync(_ id: UInt64) {
        work { [weak self] native in
            let found = try await Work.aside {
                PlaylistSync(playlist: id, missing: try native.syncMissingFrom(playlist: id), kept: try native.syncKeepsSongs(playlist: id))
            }
            await MainActor.run { self?.playlistSync = found }
        }
    }

    func fetchMissing(_ id: UInt64, from device: SyncedDevice) {
        let known = device.id
        let name = device.name
        work { [weak self] native in
            let asked = try await Work.aside { try native.syncFetchMissing(playlist: id, device: known) }
            self?.library.notice(
                asked > 0 ? said("sync.playlist.asking", name, Int(asked)) : said("sync.playlist.nothing-lacking", name)
            )
        }
    }

    func keepSongs(_ id: UInt64, _ keep: Bool) {
        work { [weak self] native in
            let found = try await Work.aside {
                try native.syncKeepSongs(playlist: id, keep: keep)
                return PlaylistSync(playlist: id, missing: try native.syncMissingFrom(playlist: id), kept: try native.syncKeepsSongs(playlist: id))
            }
            await MainActor.run { self?.playlistSync = found }
        }
    }

    func continueFrom(_ handoff: HandedOff) {
        let known = handoff.id
        let device = handoff.device
        work { [weak self] native in
            let loaded = try await Work.inSync { try native.syncContinueFrom(device: known) }
            await MainActor.run { [weak self] in
                guard let self else { return }
                library.notice(said("sync.handoff.continuing", Int(loaded), device))
                if handoff.playing {
                    let session = library.nowPlaying.activation()
                    library.request { native in
                        try session.held(for: native)
                        try native.play()
                    }
                }
            }
        }
    }

    private func syncStatusMoved() {
        let summary = syncStatus.map(SyncSummary.init)
        if syncSummary != summary { syncSummary = summary }
        let transfers = syncStatus.flatMap { $0.transfers.isEmpty ? nil : SyncTransfersShown($0) }
        if syncTransfers != transfers { syncTransfers = transfers }
        syncActivityMoved()
    }

    private func syncActivityMoved() {
        let activity = SyncActivity.of(syncStatus, landing: syncLanding, asked: syncAskedAt != nil)
        if syncActivity != activity { syncActivity = activity }
        if syncActive != (activity != nil) { syncActive = activity != nil }
        let counted = activity?.counted
        if syncActivityCounted != counted { syncActivityCounted = counted }
    }

    var syncUpToDate: Bool {
        guard let summary = syncSummary, summary.standing.runs else { return false }
        return !syncActive && summary.settled
    }

    func forceSync() {
        nearby?.refresh()
        syncAskedAt = Date()
        wakeSyncPoll()
        work { [weak self] native in
            await self?.library.forgetMissing()
            try await Work.aside { native.syncForce() }
        }
    }

    func stopForErasing() async {
        let polling = syncPolling
        let arrivals = arriving
        let landed = landing
        let following = linkedFollowing
        syncPolling = nil
        arriving = nil
        landing = nil
        linkedFollowing = nil
        linkedGeneration += 1
        following?.cancel()
        polling?.cancel()
        arrivals?.cancel()
        landed?.cancel()
        submitting?.cancel()
        visualization?.cancel()
        onlinePending?.cancel()
        await polling?.value
        await arrivals?.value
        await landed?.value
        await following?.value
        nearby?.follow(record: nil)
        syncAskedAt = nil
        listening.stop()
        await enrichment.stopForErasing()
        await downloads.stopForErasing()
    }

    func readSecretsAgain() {
        Task { [weak self] in
            guard let self else { return }
            await readSecrets()
            if syncConfig != nil { work { [weak self] native in try await self?.applySync(native) } }
        }
    }

    func wentToBackground() {
        leftAt = Date()
        enrichment.wentToBackground()
        if !transferring { nearby?.stop() }
    }

    func cameForward() {
        let wasAway = leftAt != nil
        leftAt = nil
        enrichment.cameForward()
        if secretsUnread { readSecretsAgain() }
        guard wasAway else { return }
        library.openAgain()
        library.rescanUnasked(.everything)
        guard syncRuns else {
            Task { [weak self] in await self?.library.forgetMissing() }
            return
        }
        if !transferring || transferHoldLapsed {
            transferHoldLapsed = false
            nearby?.restart()
            work { [weak self] native in
                var failure: (any Swift.Error)?
                do {
                    try await self?.applySync(native)
                } catch {
                    failure = error
                }
                if let changed = await self?.library.forgetMissing(), changed.hidden > 0, failure == nil {
                    try await Work.aside { native.syncForce() }
                }
                if let failure { throw failure }
            }
            return
        }
        work { [weak self] native in
            guard let changed = await self?.library.forgetMissing(), changed.hidden > 0 else { return }
            try await Work.aside { native.syncForce() }
        }
    }

    private func answerSyncAsked(_ status: SyncStatus) {
        guard let asked = syncAskedAt else { return }
        let answer = SyncAnswer.after(
            status,
            activity: syncActivity,
            config: syncConfig,
            online: online,
            waited: Date().timeIntervalSince(asked)
        )
        switch answer {
        case .waiting: return
        case .forget: syncAskedAt = nil
        case .tell(let notice):
            syncAskedAt = nil
            library.notice(notice)
        }
    }

    private func applySync(_ native: MobilePlayer) async throws {
        guard let config = syncConfig else { return }
        let enabled = syncRuns
        let server = config.server
        _ = try? await Work.aside { native.togetherServer(server: server) }
        let forgets = config.forgetsMusicbrainzRemoval
        defer { if syncCodeStarting == config.key { syncCodeStarting = nil } }
        try await syncedBy(native) {
            if forgets { native.syncForgetMusicbrainzRemoval() }
            guard enabled else {
                native.syncStop()
                return native.syncStatus()
            }
            return try native.syncStart(config: config)
        }
    }

    private func syncedBy(_ native: MobilePlayer, _ started: @escaping @Sendable () throws -> SyncStatus) async throws {
        do {
            let status = try await Work.inSync(started)
            let free = unmetered
            try await Work.inSync { native.syncNetwork(unmetered: free) }
            syncStatus = status
            wakeSyncPoll()
            await announceNearby(native)
        } catch {
            syncStatus = try? await Work.aside { native.syncStatus() }
            throw error
        }
    }

    private func announceNearby(_ native: MobilePlayer) async {
        guard foreground || transferring else {
            nearby?.stop()
            return
        }
        guard let record = try? await Work.aside({ native.syncNearbyRecord() }) else {
            nearby?.follow(record: nil)
            return
        }
        nearbyDevices(native).follow(record: record)
    }

    private func nearbyDevices(_ native: MobilePlayer) -> NearbyDevices {
        if let nearby { return nearby }
        let made = NearbyDevices(native: native) { @Sendable [weak self] refused in
            Task { @MainActor in
                guard let self, self.localNetworkRefused != refused else { return }
                self.localNetworkRefused = refused
            }
        }
        nearby = made
        return made
    }

    private func watchNetwork() {
        guard network == nil else { return }
        let monitor = NWPathMonitor()
        monitor.pathUpdateHandler = { @Sendable [weak self] path in
            let meter = ConnectionMeters.of(
                satisfied: path.status == .satisfied,
                expensive: path.isExpensive,
                constrained: path.isConstrained
            )
            Task { @MainActor in self?.networkChanged(meter) }
        }
        monitor.start(queue: DispatchQueue(label: "org.resonate.network"))
        network = monitor
        power = NotificationCenter.default.addObserver(
            forName: .NSProcessInfoPowerStateDidChange,
            object: nil,
            queue: .main
        ) { @Sendable [weak self] _ in
            Task { @MainActor in self?.downloads.wantsChanged() }
        }
    }

    private func networkChanged(_ meter: ConnectionMeter) {
        connection = meter
        let free = meter == .unmetered
        let changed = free != unmetered
        unmetered = free
        work { [weak self] native in
            let latest = self?.connection ?? meter
            try await Work.inSync { native.reportConnection(meter: latest) }
            guard changed else { return }
            try await Work.inSync { native.syncNetwork(unmetered: free) }
            await self?.announceNearby(native)
        }
        guard changed else { return }
        enrichment.networkChanged(free: free)
        if free { downloads.wantsChanged() }
    }

    private func pollSync(_ native: MobilePlayer) async {
        var arrivals: UInt64 = 0
        var failing = false
        var seeded = false
        while !Task.isCancelled {
            let active = syncRuns || transferring || syncAskedAt != nil || syncLanding > 0 || musicbrainzCopy?.standing == .receiving
            let pause: Duration
            if seeded && !active && !failing {
                pause = Polling.untilWoken
            } else if syncAskedAt != nil {
                pause = Self.syncAsked
            } else if foreground || transferring {
                pause = Self.syncForeground
            } else {
                pause = Self.syncBackground
            }
            let nap = Task { _ = try? await Task.sleep(for: pause) }
            syncNap = nap
            await withTaskCancellationHandler { await nap.value } onCancel: { nap.cancel() }
            guard !Task.isCancelled else { return }
            seeded = true
            let readUi = foreground || transferring
            do {
                let told = try await Work.aside { try native.takeDeletionsFromOtherDevices() }
                await library.takeDeletionsFromOtherDevices(told)
                let (status, waiting, handoffs, record, shared, copy) = try await Work.aside {
                    let status = native.syncStatus()
                    let waiting = try native.syncReceived()
                    let handoffs = readUi && status.standing.runs ? try native.syncHandoffs() : nil
                    let record = readUi ? native.syncNearbyRecord() : nil
                    let shared = readUi ? native.sharedPlaylists() : nil
                    let copy = readUi ? native.musicbrainzCopy() : nil
                    return (status, waiting, handoffs, record, shared, copy)
                }
                if let copy, musicbrainzCopy != copy { musicbrainzCopy = copy }
                if let shared { together.adopt(shared) }
                if readUi {
                    nearbyDevices(native).follow(record: record)
                } else {
                    nearby?.stop()
                }
                if syncStatus != status { syncStatus = status }
                let moving = status.moving > 0 || !landable(waiting).isEmpty
                if transferring != moving { transferring = moving }
                transfers.hold(transferring)
                if transferring { transfers.progress(ContinuedProgress.fetched(status)) }
                answerSyncAsked(status)
                if !waiting.isEmpty, landing == nil {
                    landing = Task { [weak self] in
                        guard let self else { return }
                        landedSongs += await landReceived(native, waiting)
                        landing = nil
                    }
                }
                if landedSongs > 0, !transferring, landing == nil {
                    library.noticeUnasked(said("sync.landed", landedSongs))
                    landedSongs = 0
                }
                if let handoffs, syncHandoffs != handoffs { syncHandoffs = handoffs }
                if arrivals != status.arrivals {
                    arrivals = status.arrivals
                    arriving?.cancel()
                    arriving = Task { [weak self] in await self?.adoptArrivals(native) }
                }
                failing = false
            } catch {
                if !failing { library.report(error) }
                failing = true
            }
        }
    }

    private func wakeSyncPoll() {
        syncNap?.cancel()
    }

    private func adoptArrivals(_ native: MobilePlayer) async {
        await library.refresh()
        guard !Task.isCancelled else { return }
        do {
            let found = try await Work.aside { try native.playlists() }
            if playlists != found { playlists = found }
            if let open = openPlaylist, playlists.contains(where: { $0.id == open }) {
                await reloadPlaylist(native, open)
            }
        } catch {
            library.report(error)
        }
    }

    private func landable(_ waiting: [ReceivedSong]) -> [ReceivedSong] {
        guard landingDestination.folder != nil else { return [] }
        return landingBackoff.landable(waiting, now: Date())
    }

    private var landingDestination: LandingDestination {
        LandingDestination.of(library.folderList, chosen: syncFolder)
    }

    private func landReceived(_ native: MobilePlayer, _ waiting: [ReceivedSong]) async -> Int {
        let folder: MusicFolder
        switch landingDestination {
        case .into(let chosen):
            folder = chosen
        case .away:
            syncNotice = LandingDestination.awayText
            return 0
        case .nowhere:
            syncNotice = LandingDestination.nowhereText
            return 0
        }
        let folders = library.folders
        let still = Set(waiting.map(\.id))
        landingBackoff.keeping(only: still)
        let due = landable(waiting)
        var landed = 0
        var arrived: [String] = []
        syncLanding = due.count
        defer { syncLanding = 0 }
        for received in due {
            guard !Task.isCancelled else { return landed }
            let name = received.name
            var created: String?
            do {
                let layout = OrganiseLayout.kept
                let standing = try await Work.aside {
                    let filed = try native.syncStandingFolders(id: received.id, layout: layout)
                    return folders.standing(in: folder.id, named: name, filed: filed)
                }
                if !standing.isEmpty,
                    try await Work.aside({
                        try native.syncReceiveStanding(id: received.id, layout: layout, standing: standing)
                    }) != nil
                {
                    landed += 1
                    landingBackoff.landed(received.id)
                    syncLanding = max(syncLanding - 1, 0)
                    continue
                }
                let (uri, descriptor) = try await Work.aside {
                    let made = try folders.fresh(in: folder.id, named: name)
                    Backup.leaveOutLanded(made.uri, from: folders)
                    return made
                }
                created = uri
                landingJournal.begin(uri)
                _ = try await Work.aside { try native.syncReceive(id: received.id, descriptor: descriptor, uri: uri) }
                created = nil
                folders.written(uri)
                landingJournal.finish()
                landed += 1
                landingBackoff.landed(received.id)
                arrived.append(uri)
            } catch {
                if let created {
                    _ = try? await Work.aside { folders.delete(created) }
                    landingJournal.finish()
                }
                await refuseLanding(native, received.id)
                let explanation = explained(error)
                if explanation != syncNotice { library.report(error) }
                syncNotice = explanation
            }
            syncLanding = max(syncLanding - 1, 0)
        }
        if landed > 0 {
            syncNotice = nil
            await library.refresh()
            await refreshWanted(native)
            await refreshChangedArt(native)
            enrichment.begin()
        }
        if !arrived.isEmpty {
            let landedHere = arrived
            fileWhatArrived(in: folder.id) { _ in landedHere }
        }
        return landed
    }

    private func refuseLanding(_ native: MobilePlayer, _ id: UInt64) async {
        guard landingBackoff.refuse(id, now: Date()) else { return }
        _ = try? await Work.aside { try native.syncRefuseReceived(id: id) }
    }

    func foldedName(of playlist: MusicPlaylist) -> String {
        foldedNames[playlist.name] ?? playlist.name.searchFolded
    }

    private func foldNames() {
        let names = Set(playlists.map(\.name))
        foldedNames = foldedNames.filter { names.contains($0.key) }
        for name in names where foldedNames[name] == nil {
            foldedNames[name] = name.searchFolded
        }
    }

    func artGeneration(of id: UInt64) -> Int {
        artEpoch * Self.artGenerationsAtMost + stamp(of: id).value
    }

    private func stamp(of id: UInt64) -> ArtStamp {
        if let kept = artStamps[id] { return kept }
        let made = ArtStamp()
        artStamps[id] = made
        return made
    }

    func cachedArtwork(_ track: Track, bucket: ArtworkBucket) -> UIImage? {
        if track.isUncatalogued { return cachedServedCover(track.uri, revision: track.artRevision, bucket: bucket) }
        return artworks.cached(artworkRequest(track, bucket: bucket))
    }

    func cachedPortrait(_ mbid: String, bucket: ArtworkBucket) -> UIImage? {
        artworks.cached(portraitRequest(mbid, bucket: bucket))
    }

    private func artworkRequest(_ track: Track, bucket: ArtworkBucket) -> ArtworkRequest {
        ArtworkRequest(subject: .track(track.id), revision: track.artRevision, generation: artGeneration(of: track.id), bucket: bucket)
    }

    private func portraitRequest(_ mbid: String, bucket: ArtworkBucket) -> ArtworkRequest {
        ArtworkRequest(subject: .portrait(mbid), revision: 0, generation: portraitGeneration(of: mbid), bucket: bucket)
    }

    func portraitGeneration(of mbid: String) -> Int {
        portraitEpoch * Self.artGenerationsAtMost + portraitStamp(of: mbid).value
    }

    private func portraitStamp(of mbid: String) -> ArtStamp {
        if let kept = portraitStamps[mbid] { return kept }
        let made = ArtStamp()
        portraitStamps[mbid] = made
        return made
    }

    func artwork(_ track: Track, bucket: ArtworkBucket) async -> UIImage? {
        if track.isUncatalogued { return await servedCover(track.uri, known: nil, revision: track.artRevision, bucket: bucket) }
        let id = track.id
        let request = artworkRequest(track, bucket: bucket)
        guard let native = try? await library.player() else { return nil }
        return await artworks.image(request, identifying: { try native.artworkPicture(id: id) }, reading: { try native.picture(picture: $0) })
    }

    func unkeptArtwork(_ track: Track, bucket: ArtworkBucket) async -> UIImage? {
        if track.isUncatalogued { return await servedCover(track.uri, known: nil, revision: track.artRevision, bucket: bucket) }
        let id = track.id
        let request = artworkRequest(track, bucket: bucket)
        guard let native = try? await library.player() else { return nil }
        return await artworks.unkept(request, identifying: { try native.artworkPicture(id: id) }, reading: { try native.picture(picture: $0) })
    }

    private func servedRequest(_ uri: String, revision: UInt64, bucket: ArtworkBucket) -> ArtworkRequest {
        ArtworkRequest(subject: .served(uri), revision: revision, generation: servedGeneration, bucket: bucket)
    }

    func cachedServedCover(_ uri: String, revision: UInt64 = 0, bucket: ArtworkBucket) -> UIImage? {
        artworks.cached(servedRequest(uri, revision: revision, bucket: bucket))
    }

    func servedCover(_ uri: String, known: String?, revision: UInt64 = 0, bucket: ArtworkBucket) async -> UIImage? {
        let request = servedRequest(uri, revision: revision, bucket: bucket)
        let side = UInt32(bucket.rawValue)
        guard let native = try? await library.player() else { return nil }
        let binding = servedBinding
        let streamed = PlayedInPlace.streamedRow(of: uri) != nil
        return await artworks.fetched(request, fetching: {
            if streamed { return try native.streamedCover(uri: uri) }
            binding.bind(to: native)
            return try native.servedCover(uri: uri, known: known, side: side)
        })
    }

    func portrait(_ mbid: String, bucket: ArtworkBucket) async -> UIImage? {
        let request = portraitRequest(mbid, bucket: bucket)
        guard let native = try? await library.player() else { return nil }
        let found = await artworks.image(request) { try native.artistPortrait(mbid: mbid) }
        if found == nil, !Task.isCancelled { portraitsLacking.insert(mbid) }
        return found
    }

    func lacksPortrait(_ mbid: String) -> Bool {
        portraitsLacking.contains(mbid)
    }

    func portraitsChanged() {
        let lacking = portraitsLacking
        portraitsLacking = []
        guard portraitStamps.count + lacking.count <= Self.artStampsAtMost else {
            portraitStamps = [:]
            portraitEpoch += 1
            return
        }
        for mbid in lacking { portraitStamp(of: mbid).value += 1 }
    }

    func scanned() {
        Task { await refreshChangedArt() }
        enrichment.begin()
    }

    func refreshChangedArt() async {
        guard let native = try? await library.player() else { return }
        await refreshChangedArt(native)
    }

    func refreshChangedArt(_ native: MobilePlayer) async {
        let asked = artRevision
        let since = asked ?? 0
        guard let changed = try? await Work.aside({ try native.artChangedSince(revision: since) }) else { return }
        let known = asked != nil
        artRevision = max(artRevision ?? 0, changed.revision)
        guard known, !changed.tracks.isEmpty else { return }

        artStamped += changed.tracks.count
        guard artStamped <= Self.artGenerationsAtMost, artStamps.count <= Self.artStampsAtMost else {
            artStamped = 0
            artStamps = [:]
            artEpoch += 1
            return
        }
        for id in changed.tracks { stamp(of: id).value += 1 }
    }

    func loadPlaylists() {
        work { [weak self] native in
            let found = try await Work.onScreen { try native.playlists() }
            await MainActor.run {
                if self?.playlists != found { self?.playlists = found }
            }
            let (profiles, shared) = try await Work.onScreen { (try native.profilesFollowed(), native.sharedPlaylists()) }
            if self?.followedProfiles != profiles { self?.followedProfiles = profiles }
            self?.together.adopt(shared)
        }
    }

    func followProfile(_ link: String, keptInStep: Bool) {
        guard !followingProfile else { return }
        followingProfile = true
        work({ [weak self] native in
            let read = try await Work.aside {
                let followed = Result { try native.followProfile(link: link, keptInStep: keptInStep) }
                return (followed, native.refreshedSpotifyToken())
            }
            if let renewed = read.1 { self?.keepRenewedSpotifyToken(renewed) }
            let followed = try read.0.get()
            let (found, profiles) = try await Work.aside { (try native.playlists(), try native.profilesFollowed()) }
            guard let self else { return }
            adoptPlaylists(found, native)
            if followedProfiles != profiles { followedProfiles = profiles }
            library.notice(FollowedProfileWords.followed(followed, keptInStep: keptInStep))
            if keptInStep { await refreshWanted(native) }
        }, finally: { [weak self] in self?.followingProfile = false })
    }

    func keepRenewedSpotifyToken(_ token: String) {
        var renewed = spotifyAccount
        guard renewed.refreshToken != token else { return }
        renewed.refreshToken = token
        keepSpotifyAccount(renewed)
    }

    private func keepSpotifyAccount(_ account: SpotifyAccount) {
        spotifyAccount = account
        let store = accounts
        Task {
            do {
                try await Work.inSecrets { try store.writeSpotify(account) }
            } catch {
                library.report(error)
            }
        }
    }

    func keepSpotifyClient(_ clientId: String) {
        var kept = spotifyAccount
        kept.clientId = clientId.trimmingCharacters(in: .whitespaces)
        keepSpotifyAccount(kept)
        work { native in native.configureSpotify(clientId: kept.clientId, refreshToken: kept.refreshToken) }
    }

    func signInToSpotify(_ clientId: String) {
        guard !spotifySigningIn else { return }
        spotifySigningIn = true
        spotifyRequest += 1
        let request = spotifyRequest
        let given = clientId.trimmingCharacters(in: .whitespaces)
        work({ [weak self] native in
            let address = try await Work.aside { try native.authorizeSpotify(clientId: given) }
            guard let self, spotifyRequest == request else { return }
            spotifyAddress = address
            let answer = try await Work.aside { try native.finishSpotifyAuthorization() }
            guard let token = answer, spotifyRequest == request else { return }
            let kept = SpotifyAccount(clientId: given, refreshToken: token)
            keepSpotifyAccount(kept)
            native.configureSpotify(clientId: kept.clientId, refreshToken: kept.refreshToken)
            library.notice(SpotifyWords.signedIn)
        }, finally: { [weak self] in
            guard let self, spotifyRequest == request else { return }
            spotifySigningIn = false
            spotifyAddress = nil
        })
    }

    func cancelSpotifySignIn() {
        guard spotifySigningIn else { return }
        spotifyRequest += 1
        spotifySigningIn = false
        spotifyAddress = nil
        work { native in try await Work.aside { native.cancelSpotifyAuthorization() } }
    }

    func signOutOfSpotify() {
        var kept = spotifyAccount
        kept.refreshToken = ""
        keepSpotifyAccount(kept)
        work { [weak self] native in
            let (found, profiles) = try await Work.aside {
                _ = try native.signOutOfSpotify()
                return (try native.playlists(), try native.profilesFollowed())
            }
            guard let self else { return }
            adoptPlaylists(found, native)
            followedProfiles = profiles
            library.notice(SpotifyWords.signedOut)
        }
    }

    func unfollowProfile(_ link: String) {
        work { [weak self] native in
            let profiles = try await Work.aside {
                try native.unfollowProfile(link: link)
                return try native.profilesFollowed()
            }
            self?.followedProfiles = profiles
        }
    }

    func selectPlaylist(_ id: UInt64?) {
        if openPlaylist != id, !keptPlaylistRows.isEmpty { playlistRows = [] }
        openPlaylist = id
        if let id { work { [weak self] native in await self?.reloadPlaylist(native, id) } }
    }

    func leavePlaylist(_ id: UInt64) {
        guard openPlaylist == id else { return }
        openPlaylist = nil
        if !keptPlaylistRows.isEmpty { playlistRows = [] }
    }

    func createPlaylist(_ name: String, with tracks: [Track] = [], then: PlaylistEdited? = nil) {
        let ids = tracks.map(\.id)
        editPlaylist({ native in
            let id = try native.createPlaylist(name: name)
            if !ids.isEmpty { try native.addToPlaylist(id: id, tracks: ids) }
        }, then: then)
    }

    func saveSearch(_ name: String, search: SavedSearch, then: PlaylistEdited? = nil) {
        editPlaylist({ native in _ = try native.saveSearch(name: name, search: search) }, then: then)
    }

    func keepSearchAsPlaylist(_ name: String, search: SavedSearch, then: PlaylistEdited? = nil) {
        editPlaylist({ native in _ = try native.keepSearchAsPlaylist(name: name, search: search) }, then: then)
    }

    func reviseSearch(_ id: UInt64, name: String, search: SavedSearch, then: PlaylistEdited? = nil) {
        editPlaylist({ native in
            guard let revision = try native.playlists().first(where: { $0.id == id })?.revision else { return }
            try native.reviseSearch(id: id, revision: revision, name: name, search: search)
        }, then: then)
    }

    func addToPlaylist(_ id: UInt64, _ tracks: [Track], then: PlaylistEdited? = nil) {
        let ids = tracks.map(\.id)
        editPlaylist({ native in try native.addToPlaylist(id: id, tracks: ids) }, then: then)
    }

    func editPlaylist(_ action: @escaping @Sendable (MobilePlayer) throws -> Void, then: PlaylistEdited? = nil) {
        Task { [weak self] in
            guard let self else { return }
            do {
                let native = try await library.player()
                do {
                    let found = try await Work.inLibrary {
                        try action(native)
                        return try native.playlists()
                    }
                    adoptPlaylists(found, native)
                    then?(nil)
                } catch {
                    await reloadOpenPlaylist()
                    throw error
                }
            } catch is CancellationError {
            } catch {
                guard let then else { return library.report(error) }
                then(explained(error))
            }
        }
    }

    func reloadOpenPlaylist() async {
        guard let open = openPlaylist, let native = try? await library.player() else { return }
        await reloadPlaylist(native, open)
    }

    func undoPlaylistEdit() {
        work { [weak self] native in
            let (undone, found) = try await Work.inLibrary { (try native.undoPlaylist(), try native.playlists()) }
            guard let self else { return }
            adoptPlaylists(found, native)
            library.notice(said(undone ? "playlists.undo.done" : "playlists.undo.nothing"))
        }
    }

    private func adoptPlaylists(_ found: [MusicPlaylist], _ native: MobilePlayer) {
        if playlists != found { playlists = found }
        guard let open = openPlaylist else { return }
        if found.contains(where: { $0.id == open }) {
            Task { await reloadPlaylist(native, open) }
        } else {
            selectPlaylist(nil)
        }
    }

    private func reloadPlaylist(_ native: MobilePlayer, _ id: UInt64) async {
        playlistRequest += 1
        let request = playlistRequest
        let shown = keptPlaylistRows
        let written = playlistRowsWritten
        let shownPlaylists = playlists
        do {
            let (rows, unchanged, found) = try await Work.onScreen {
                let rows = try Library.everyPage { try native.playlistTracks(id: id, offset: $0, limit: Library.page) }
                let found = try native.playlists()
                return (rows, rows == shown, found == shownPlaylists ? nil : found)
            }
            guard request == playlistRequest else { return }
            if openPlaylist == id, !unchanged || playlistRowsWritten != written { playlistRows = rows }
            if let found { playlists = found }
        } catch {
            library.report(error)
        }
    }

    static let rankedShown: UInt32 = 25

    func loadStatistics(days: UInt32 = 0) {
        statisticsRequest += 1
        let request = statisticsRequest
        statisticsLoading = true
        work({ [weak self] native in
            let zone = TimeZone.current
            let identifier = zone.identifier
            let offset = Int32(zone.secondsFromGMT())
            let shown = Features.rankedShown
            let found = try await Work.onScreen { try native.statistics(days: days) }
            let detail = try await Work.onScreen {
                try native.listeningDetail(
                    days: days, limit: shown, timeZone: identifier, utcOffsetSeconds: offset)
            }
            let span = ListeningBar.span(asked: days, over: detail.days)
            let covers = try await Work.onScreen { ListenedCovers.of(detail, from: native) }
            let bars = try await Work.onScreen { ListeningBar.grouped(detail.days, span: span) }
            let breakdown = try await Work.onScreen { try native.libraryBreakdown() }
            guard let self, request == statisticsRequest else { return }
            if statistics != found { statistics = found }
            if listeningDetail != detail { listeningDetail = detail }
            if listeningBars != bars { listeningBars = bars }
            if listeningBarsSpan != span { listeningBarsSpan = span }
            if listenedCovers != covers { listenedCovers = covers }
            if libraryBreakdown != breakdown { libraryBreakdown = breakdown }
            if statisticsDays != days { statisticsDays = days }
        }, finally: { [weak self] in
            if request == self?.statisticsRequest { self?.statisticsLoading = false }
        })
    }

    func loadWrapped() {
        work { [weak self] _ in
            guard let self else { return }
            let found = try await wrapped(of: nil)
            if wrappedYear != found { wrappedYear = found }
        }
    }

    func wrapped(of year: Int64?) async throws -> WrappedYear? {
        let native = try await library.player()
        let zone = TimeZone.current
        let identifier = zone.identifier
        let offset = Int32(zone.secondsFromGMT())
        return try await Work.aside {
            try native.wrapped(year: year, timeZone: identifier, utcOffsetSeconds: offset)
        }
    }

    func loadInspector(_ id: UInt64) {
        inspectorRequest += 1
        let request = inspectorRequest
        if inspectorTrack != id {
            inspectorTrack = id
            inspector = nil
            inspectorArtistRequest += 1
            inspectorArtist = .idle
        }
        work { [weak self] native in
            let found = try await Work.onScreen { try native.inspector(id: id) }
            if request == self?.inspectorRequest { self?.inspector = found }
        }
    }

    func loadArtist(_ id: UInt64) {
        inspectorArtistRequest += 1
        let request = inspectorArtistRequest
        inspectorArtist = .looking
        work({ [weak self] native in
            let found = try await Work.aside { try native.artistInformation(id: id) }
            guard let self, request == inspectorArtistRequest else { return }
            inspectorArtist = found.map(ArtistLookup.found) ?? .missing
        }, finally: { [weak self] in
            guard let self, request == inspectorArtistRequest, case .looking = inspectorArtist else { return }
            inspectorArtist = .idle
        })
    }

    func loadLyrics(_ id: UInt64, refresh: Bool = false) {
        lyricRequest += 1
        let request = lyricRequest
        if lyrics?.trackId != id { lyrics = nil }
        lyricsLoading = true
        lyricsUnread = nil
        work({ [weak self] native in
            let sheet = try await Work.onScreen { try native.lyrics(id: id, refresh: refresh) }
            guard let self, request == lyricRequest else { return }
            lyrics = sheet
        }, finally: { [weak self] in
            guard let self, request == lyricRequest else { return }
            lyricsLoading = false
            if lyrics?.trackId != id { lyricsUnread = id }
        })
    }

    func nudgeLyrics(_ id: UInt64, _ nudge: LyricNudge) {
        let before = lyricNudging
        lyricNudging = Task { [weak self] in
            await before?.value
            guard let self else { return }
            do {
                let native = try await library.player()
                let sheet = try await Work.inOrder { try native.nudgeLyrics(id: id, nudge: nudge) }
                if lyrics?.trackId == id { lyrics = sheet }
            } catch is CancellationError {
            } catch {
                library.report(error)
            }
        }
    }

    func keepLyricText(_ id: UInt64, _ text: String) {
        lyricRequest += 1
        let request = lyricRequest
        let before = lyrics?.trackId == id ? lyrics : nil
        lyricsLoading = true
        work({ [weak self] native in
            let sheet = try await Work.aside {
                try native.keepLyricText(id: id, text: text)
                return try native.lyrics(id: id, refresh: false)
            }
            guard let self else { return }
            if request == lyricRequest {
                lyrics = sheet
                lyricsUnread = nil
            }
            library.notice(Self.told(kept: sheet, over: before))
        }, finally: { [weak self] in
            guard let self, request == lyricRequest else { return }
            lyricsLoading = false
        })
    }

    private static func told(kept sheet: LyricSheet?, over before: LyricSheet?) -> String {
        guard let sheet, !sheet.lines.isEmpty else { return said("lyrics.kept.unreadable") }
        if let before, !before.lines.isEmpty, sheet == before {
            return said("lyrics.kept.as-detailed")
        }
        return said("lyrics.kept")
    }

    func songTags(_ ids: [UInt64]) async throws -> [SongTags] {
        let native = try await library.player()
        return try await Work.onScreen { try ids.map { try native.songTags(id: $0) } }
    }

    private func writableKind(of name: String) -> Bool {
        let kind = (name as NSString).pathExtension.lowercased()
        if let known = writableKinds[kind] { return known }
        guard let native = library.native else { return false }
        let writable = native.tagsWritable(name: name)
        writableKinds[kind] = writable
        return writable
    }

    func tagsWritable(_ track: Track) -> Bool {
        writableKind(of: track.name) && songDeletable(track)
    }

    var syncsWithOtherDevices: Bool {
        syncConfig?.enabled ?? false
    }

    func songDeletable(_ track: Track) -> Bool {
        guard let root = Folders.root(of: track.uri) else { return false }
        return library.folderList.first { $0.id == root }?.writable ?? false
    }

    var holdsAWritableFolder: Bool {
        library.folderList.contains(where: \.writable)
    }

    func showAlbums(asRows: Bool) {
        guard albumsAsRows != asRows else { return }
        albumsAsRows = asRows
        settings.set(asRows, forKey: "albums-as-rows")
    }

    func editTags(_ tracks: [Track], _ change: SongTags) {
        let uris = tracks.map(\.uri)
        let folders = library.folders
        work { [weak self] native in
            let told = try await Work.aside {
                try folders.withPaths(uris) { try native.editTags(songs: $0, change: change) }
            }
            await self?.tagged(native, told, undoing: false)
        }
    }

    func share(_ track: Track) {
        shareRequest += 1
        let request = shareRequest
        let id = track.id
        let title = track.shownTitle
        work { [weak self] native in
            let found = try await Work.aside { try native.shareLink(id: id) }
            guard request == self?.shareRequest else { return }
            guard let link = found.flatMap({ URL(string: $0) }) else {
                self?.library.notice(said("share.no-link", title))
                return
            }
            self?.sharing = SharedLink(title: title, url: link)
        }
    }

    func saveLyricsBeside(_ track: Track, replacing: Bool) {
        let uri = track.uri
        let folders = library.folders
        let standing: LyricsStanding = replacing ? .replaced : .leftAlone
        work { [weak self] native in
            let saved = try await Work.aside {
                try folders.withPaths([uri]) { songs in
                    try native.saveLyricsBeside(song: songs[0], standing: standing)
                }
            }
            self?.library.notice(Self.told(beside: saved))
        }
    }

    func saveLyricsIntoTags(_ track: Track) {
        let uri = track.uri
        let folders = library.folders
        work { [weak self] native in
            let saved = try await Work.aside {
                try folders.withPaths([uri]) { songs in try native.saveLyricsIntoTags(song: songs[0]) }
            }
            guard let self else { return }
            tagsUndoable = !native.tagsToUndo().isEmpty
            if saved == .written { await library.refresh() }
            library.notice(said(saved == .written ? "lyrics.saved.into-tags" : "lyrics.saved.already-in-tags"))
        }
    }

    private static func told(beside saved: LyricsSaved) -> String {
        switch saved {
        case .written: said("lyrics.saved.beside")
        case .alreadySaid: said("lyrics.saved.already-beside")
        case .sheetStands: said("lyrics.saved.stands")
        case .sheetOutranked: said("lyrics.saved.outranked")
        }
    }

    func undoTags() {
        let folders = library.folders
        work { [weak self] native in
            let told = try await Work.aside {
                try folders.withPaths(native.tagsToUndo()) { try native.undoTags(songs: $0) }
            }
            await self?.tagged(native, told, undoing: true)
        }
    }

    private func tagged(_ native: MobilePlayer, _ told: TagsWritten, undoing: Bool) async {
        tagsUndoable = !native.tagsToUndo().isEmpty
        if told.written > 0 { await library.refresh() }
        if let failure = told.failure {
            library.report(TagFailure(text: told.written > 0 ? said("tags.failed.some", failure, Int(told.failed)) : failure))
        } else if told.written > 0 {
            library.notice(undoing ? said("tags.undone", Int(told.written)) : said("tags.saved", Int(told.written)))
        } else {
            library.notice(said("tags.nothing"))
        }
    }

    func organisePlan(_ folder: MusicFolder, layout: String) async throws -> OrganisePlan {
        let native = try await library.player()
        let prefix = library.folders.prefix(of: folder.id)
        return try await Work.aside { try native.planOrganise(folder: prefix, layout: layout, only: []) }
    }

    func fileWhatArrived(in folder: String, _ arrived: @escaping @Sendable (MobilePlayer) throws -> [String]) {
        guard OrganiseLayout.newSongs, library.folderList.contains(where: { $0.id == folder && $0.writable }) else { return }
        let folders = library.folders
        library.afterScans { [weak self] in
            guard let self else { return }
            do {
                let native = try await library.player()
                let prefix = folders.prefix(of: folder)
                let layout = OrganiseLayout.kept
                let plan = try await Work.aside { () -> OrganisePlan? in
                    let only = try arrived(native)
                    return only.isEmpty ? nil : try native.planOrganise(folder: prefix, layout: layout, only: only)
                }
                guard let plan, !plan.moves.isEmpty else { return }
                let filed = try await Work.aside { try folders.file(folder, plan.moves) }
                try await Work.inLibrary { try native.documentsMoved(moved: filed.moved) }
                await library.refresh()
                let moved = said("organise.filed", filed.moved.count)
                if filed.failed > 0 {
                    library.notice(said("organise.unmoved", moved, filed.failed))
                } else {
                    library.noticeUnasked(moved)
                }
            } catch is CancellationError {
            } catch {
                library.report(error)
            }
        }
    }

    func organise(_ folder: MusicFolder, _ moves: [FiledSong]) {
        file(folder.id, moves, undoing: false)
    }

    func putFilesBack() {
        guard let (folder, back) = organiseUndo else { return }
        file(folder, back, undoing: true)
    }

    private func file(_ folder: String, _ moves: [FiledSong], undoing: Bool) {
        let folders = library.folders
        organising = true
        if library.scanning { library.notice(said("organise.waiting")) }
        library.afterScans { [weak self] in
            guard let self else { return }
            defer { organising = false }
            do {
                let native = try await library.player()
                let filed = try await Work.aside { try folders.file(folder, moves) }
                try await Work.inLibrary { try native.documentsMoved(moved: filed.moved) }
                organiseUndo = undoing || filed.back.isEmpty ? nil : (folder, filed.back)
                await library.refresh()
                let moved = undoing ? said("organise.put-back", filed.moved.count) : said("organise.filed", filed.moved.count)
                library.notice(filed.failed > 0 ? said("organise.unmoved", moved, filed.failed) : moved)
            } catch is CancellationError {
            } catch {
                library.report(error)
            }
        }
    }

    func saveRecognitionKey(_ value: String) {
        let store = accounts
        Task {
            do {
                try await Work.inSecrets { try store.writeRecognitionKey(value) }
                recognitionKey = value
                enrichment.begin()
            } catch {
                library.report(error)
            }
        }
    }

    func recognise(_ id: UInt64) {
        recognitionRequest += 1
        let request = recognitionRequest
        recognition = []
        recognitionBusy = true
        let key = recognitionKey
        work({ [weak self] native in
            let found = try await Work.aside { try native.recogniseTrack(id: id, acoustidKey: key) }
            guard let self, request == recognitionRequest else { return }
            recognition = found
            if found.isEmpty { library.notice(said("analysis.recognition.none")) }
        }, finally: { [weak self] in
            if request == self?.recognitionRequest { self?.recognitionBusy = false }
        })
    }

    func analyse(_ id: UInt64) {
        recognitionRequest += 1
        recognition = []
        recognitionBusy = false
        analysisRequest += 1
        let request = analysisRequest
        analysis = nil
        analysisProgress = nil
        analysisBusy = true
        work({ [weak self] native in
            self?.followAnalysis(native, request)
            do {
                let report = try await Work.aside { try native.analyseTrack(id: id) }
                if request == self?.analysisRequest { self?.analysis = report }
            } catch {
                if request == self?.analysisRequest { throw error }
            }
        }, finally: { [weak self] in
            guard let self, request == analysisRequest else { return }
            analysisBusy = false
            stopFollowingAnalysis()
        })
    }

    private func followAnalysis(_ native: MobilePlayer, _ request: Int) {
        analysisFollowing?.cancel()
        analysisFollowing = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: Polling.analysisFollowedEvery)
                guard self?.analysingStill(request) == true else { return }
                let progress = (try? await Work.aside { native.analysisProgress() }) ?? nil
                guard let self, analysingStill(request), analysisProgress != progress else { continue }
                analysisProgress = progress
            }
        }
    }

    private func analysingStill(_ request: Int) -> Bool {
        !Task.isCancelled && analysisBusy && request == analysisRequest
    }

    private func stopFollowingAnalysis() {
        analysisFollowing?.cancel()
        analysisFollowing = nil
    }

    func cancelAnalysis() {
        guard analysisBusy else { return }
        analysisRequest += 1
        let request = analysisRequest
        analysisBusy = false
        analysisProgress = nil
        stopFollowingAnalysis()
        work { [weak self] native in
            if request == self?.analysisRequest { native.cancelAnalysis() }
        }
    }

    func enrich(_ track: Track) {
        guard !enriching else { return }
        enriching = true
        let id = track.id
        work({ [weak self] native in
            _ = try await Work.aside { try native.enrichTrack(id: id) }
            await self?.library.refresh()
            await self?.refreshChangedArt(native)
        }, finally: { [weak self] in
            self?.enriching = false
        })
    }

    func refresh(_ track: Track) {
        guard !enriching else { return }
        enriching = true
        let id = track.id
        work({ [weak self] native in
            _ = try await Work.aside { try native.refreshTrack(id: id) }
            await self?.library.refresh()
            await self?.refreshChangedArt(native)
        }, finally: { [weak self] in
            self?.enriching = false
        })
    }

    func searchCorrections(_ text: String) {
        correctionRequest += 1
        let request = correctionRequest
        searchingCorrections = true
        work({ [weak self] native in
            let found = try await Work.aside { try native.searchAutoEq(text: text) }
            guard let self, request == correctionRequest else { return }
            corrections = found
            correctionsFor = text
        }, finally: { [weak self] in
            if request == self?.correctionRequest { self?.searchingCorrections = false }
        })
    }

    func clearCorrections() {
        correctionRequest += 1
        corrections = []
        correctionsFor = nil
        searchingCorrections = false
    }

    func applyCorrection(_ device: AutoEqDevice) {
        guard !applyingCorrection else { return }
        applyingCorrection = true
        let id = device.id
        work({ [weak self] native in
            let found = try await Work.aside { try native.autoEqProfile(id: id) }
            guard let self else { return }
            guard let found else {
                library.notice(said("equaliser.autoeq.unread", device.name))
                return
            }
            load(found)
        }, finally: { [weak self] in
            self?.applyingCorrection = false
        })
    }

    func applyProfile(name: String, bytes: Data) {
        guard !applyingCorrection else { return }
        applyingCorrection = true
        work({ [weak self] _ in
            let found = try await Work.aside { try parseEqProfile(bytes: bytes, name: name) }
            self?.load(found)
        }, finally: { [weak self] in
            self?.applyingCorrection = false
        })
    }

    private func load(_ found: EqualiserImport) {
        adopt(found)
        library.notice(Self.loaded(found))
    }

    func adopt(_ found: EqualiserImport) {
        let curve = found.curve
        library.updatePreferences { current in
            var next = current
            next.equaliserEnabled = true
            next.equaliser = curve
            return next
        }
    }

    private static func loaded(_ found: EqualiserImport) -> String {
        let name = found.curve.name.isEmpty ? said("equaliser.loaded.unnamed") : found.curve.name
        var parts = [said("equaliser.loaded", name, found.curve.bands.count)]
        if found.converted { parts.append(said("equaliser.loaded.converted")) }
        if found.passedOver > 0 { parts.append(said("equaliser.loaded.passed-over", Int(found.passedOver))) }
        if found.approximated > 0 { parts.append(said("equaliser.loaded.approximated", Int(found.approximated))) }
        if found.clamped > 0 { parts.append(said("equaliser.loaded.clamped", Int(found.clamped))) }
        return parts.joined(separator: " · ")
    }

    func saveScrobbling(_ account: ScrobbleAccount, includeHistory: Bool) {
        let previous = scrobbleAccount
        let store = accounts
        Task {
            do {
                try await Work.inSecrets { try store.writeScrobbling(account) }
            } catch {
                library.report(error)
                return
            }
            scrobblingSaved(account, replacing: previous, includeHistory: includeHistory)
        }
    }

    private func scrobblingSaved(_ account: ScrobbleAccount, replacing previous: ScrobbleAccount?, includeHistory: Bool) {
        scrobbleAccount = account
        scrobbleStatus = said("scrobbling.saved")
        wakeScrobbling()

        let listenbrainzStarts = !account.listenbrainzToken.isEmpty
            && (previous?.listenbrainzToken != account.listenbrainzToken || includeHistory)
        let lastfmStarts = !account.lastfmSession.isEmpty
            && (previous?.lastfmSession != account.lastfmSession || includeHistory)
        guard listenbrainzStarts || lastfmStarts else { return }

        work { [weak self] native in
            do {
                try await Work.aside {
                    if listenbrainzStarts { try native.startScrobbling(service: .listenBrainz, includeHistory: includeHistory) }
                    if lastfmStarts { try native.startScrobbling(service: .lastFm, includeHistory: includeHistory) }
                }
            } catch {
                self?.scrobbleStatus = said("scrobbling.saved.not-started", explained(error))
                throw error
            }
        }
    }

    func keepHistory(_ kept: KeptHistory) {
        work { [weak self] native in
            let forgotten = try await Work.aside { try Features.aged(native, kept) }
            guard let self else { return }
            ListeningHistory.keep(kept, in: settings)
            historyKept = kept
            historyForgotten(forgotten)
        }
    }

    nonisolated private static func aged(_ native: MobilePlayer, _ kept: KeptHistory) throws -> UInt64 {
        let zone = TimeZone.current
        return try native.ageHistory(
            kept: kept, timeZone: zone.identifier, utcOffsetSeconds: Int32(zone.secondsFromGMT())
        ).listens
    }

    private func historyForgotten(_ listens: UInt64) {
        guard listens > 0 else { return }
        historyStatus = said("scrobbling.history.forgotten", Int(listens))
    }

    func exportHistory() async -> URL? {
        guard !historyBusy else { return nil }
        historyBusy = true
        historyStatus = nil
        defer { historyBusy = false }
        do {
            let native = try await library.player()
            let file = FileManager.default.temporaryDirectory.appendingPathComponent(ListeningHistory.fileName)
            let count = try await Work.aside {
                let descriptor = Darwin.open(file.path, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0o600)
                return try native.exportHistory(descriptor: descriptor)
            }
            historyStatus = said("scrobbling.history.exported", Int(count))
            return file
        } catch {
            library.report(error)
            return nil
        }
    }

    func importHistoryFile(_ url: URL) {
        historyWork { native in
            try await Work.aside {
                let scoped = url.startAccessingSecurityScopedResource()
                defer { if scoped { url.stopAccessingSecurityScopedResource() } }
                return try native.importHistoryFile(descriptor: Darwin.open(url.path, O_RDONLY | O_CLOEXEC))
            }
        }
    }

    func importHistory(_ service: ScrobbleService) {
        guard let account = scrobbleAccount else { return }
        historyWork { native in
            try await Work.aside { try native.importHistory(service: service, user: "", account: account) }
        }
    }

    private func historyWork(_ bringing: @escaping @MainActor (MobilePlayer) async throws -> HistoryBroughtIn) {
        guard !historyBusy else { return }
        historyBusy = true
        historyStatus = nil
        work({ [weak self] native in
            let brought = try await bringing(native)
            self?.historyStatus = ListeningHistory.broughtIn(brought)
            await self?.library.refresh()
        }, finally: { [weak self] in
            self?.historyBusy = false
        })
    }

    func validateScrobbling(_ account: ScrobbleAccount) {
        work { [weak self] native in
            let found = try await Work.aside { try native.validateScrobbling(account: account) }
            await MainActor.run { self?.scrobbleStatus = found.joined(separator: " · ") }
        }
    }

    func signInLastFm(_ account: ScrobbleAccount) {
        guard !lastfmBusy else { return }
        lastfmBusy = true
        lastfmRequest += 1
        let request = lastfmRequest
        work({ [weak self] native in
            let address = try await Work.aside {
                try native.authorizeLastfm(key: account.lastfmKey, secret: account.lastfmSecret)
            }
            guard let self, lastfmRequest == request else { return }
            lastfmAddress = address
            let answer = try await Work.aside { try native.finishLastfmAuthorization() }
            guard lastfmRequest == request else { return }
            guard let signed = answer else {
                scrobbleStatus = said("scrobbling.lastfm.ended")
                return
            }
            var signedIn = account
            signedIn.lastfmSession = signed.session
            let store = accounts
            let kept = signedIn
            try await Work.inSecrets { try store.writeScrobbling(kept) }
            scrobbleAccount = signedIn
            scrobbleStatus = said("scrobbling.lastfm.signed-in")
            wakeScrobbling()
            try await Work.aside { try native.startScrobbling(service: .lastFm, includeHistory: false) }
        }, finally: { [weak self] in
            guard let self, lastfmRequest == request else { return }
            lastfmBusy = false
            lastfmAddress = nil
        })
    }

    func cancelLastFmSignIn() {
        guard lastfmBusy else { return }
        lastfmRequest += 1
        lastfmBusy = false
        lastfmAddress = nil
        work { native in try await Work.aside { native.cancelLastfmAuthorization() } }
    }

    func authorizeTidal(_ account: DownloadAccount) {
        guard !tidalBusy else { return }
        tidalBusy = true
        tidalRequest += 1
        let request = tidalRequest
        work({ [weak self] native in
            let authorization = try await Work.aside {
                try native.authorizeTidal(clientId: account.clientId, secret: account.clientSecret)
            }
            guard let self, tidalRequest == request else { return }
            tidalAuthorization = authorization
            let answer = try await Work.aside { try native.finishTidalAuthorization() }
            guard let token = answer, tidalRequest == request else { return }

            var updated = account
            updated.refreshToken = token

            try await keepProviderAccount(updated)
            library.notice(said("providers.tidal.signed-in"))
        }, finally: { [weak self] in
            guard let self, tidalRequest == request else { return }
            tidalBusy = false
            tidalAuthorization = nil
        })
    }

    func quickConnectJellyfin(_ account: DownloadAccount) {
        guard !jellyfinBusy else { return }
        jellyfinBusy = true
        jellyfinRequest += 1
        let request = jellyfinRequest
        work({ [weak self] native in
            let begun = try await Work.aside {
                try native.beginJellyfinQuickConnect(server: account.server)
            }
            guard let self, jellyfinRequest == request else { return }
            jellyfinCode = begun.code
            let answer = try await Work.aside { try native.finishJellyfinQuickConnect() }
            guard let session = answer, jellyfinRequest == request else { return }

            var updated = account
            if !session.name.isEmpty { updated.user = session.name }
            updated.password = ""
            updated.token = session.token
            updated.userId = session.userId
            updated.device = session.device

            try await keepProviderAccount(updated)
            library.notice(said("providers.jellyfin.signed-in", session.name))
        }, finally: { [weak self] in
            guard let self, jellyfinRequest == request else { return }
            jellyfinBusy = false
            jellyfinCode = nil
        })
    }

    func cancelJellyfinQuickConnect() {
        guard jellyfinBusy else { return }
        jellyfinRequest += 1
        jellyfinBusy = false
        jellyfinCode = nil
        work { native in try await Work.aside { native.cancelJellyfinQuickConnect() } }
    }

    func cancelTidalAuthorization() {
        guard tidalBusy else { return }
        tidalRequest += 1
        tidalBusy = false
        tidalAuthorization = nil
        work { native in try await Work.aside { native.cancelTidalAuthorization() } }
    }

    func signInToAppleMusic(appleId: String, password: String) {
        askAppleMusic(.signingIn) { try $0.beginAppleMusicSignIn(appleId: appleId, password: password) }
    }

    func checkAppleMusicCode(_ code: String) {
        askAppleMusic(.checkingTheCode) { try $0.verifyAppleMusicCode(code: code) }
    }

    func textAppleMusicCode() {
        askAppleMusic(.askingForAText) { try $0.textAppleMusicCode() }
    }

    func cancelAppleMusicSignIn() {
        guard appleMusic.underway else { return }
        appleMusic.cancel()
        dropTheAppleMusicAttempt()
    }

    func signOutOfAppleMusic() {
        work { [weak self] native in
            var refusal: (any Swift.Error)?
            do {
                try await Work.aside { try native.signOutOfAppleMusic() }
            } catch {
                refusal = error
            }
            guard let self else { return }
            try await settleAppleMusic(native)
            if let refusal { throw refusal }
            library.notice(said("apple-music.signed-out"))
        }
    }

    private func askAppleMusic(
        _ wait: AppleMusicWait,
        _ ask: @escaping @Sendable (MobilePlayer) throws -> AppleMusicSignIn
    ) {
        guard let request = appleMusic.ask(wait) else { return }
        let cancelling = appleMusicCancelling
        Task {
            await cancelling?.value
            let native: MobilePlayer
            let answer: AppleMusicSignIn
            do {
                native = try await library.player()
                answer = try await Work.aside { try ask(native) }
            } catch {
                appleMusic.fail(explained(error), to: request)
                return
            }
            guard appleMusic.awaits(request) else {
                if !appleMusic.underway { dropTheAppleMusicAttempt() }
                return
            }
            guard appleMusic.take(answer, to: request) else { return }
            do {
                try await settleAppleMusic(native)
                library.notice(said("apple-music.signed-in"))
            } catch {
                library.report(error)
            }
        }
    }

    private func dropTheAppleMusicAttempt() {
        appleMusicCancelling = Task {
            guard let native = try? await library.player() else { return }
            _ = try? await Work.aside { native.cancelAppleMusicSignIn() }
            try? await settleAppleMusic(native)
        }
    }

    private func settleAppleMusic(_ native: MobilePlayer) async throws {
        let signedIn = try await Work.aside { native.appleMusicSignedIn() }
        appleMusicSettled += 1
        guard providers.appleMusicSignedIn != signedIn else { return }
        providers.appleMusicSignedIn = signedIn
        try await keepProviderAccount(DownloadAccount.empty(for: .appleMusic))
    }

    func saveProviderAccount(_ account: DownloadAccount) {
        Task {
            do {
                try await keepProviderAccount(account)
                library.notice(said("providers.saved", account.provider.title))
            } catch {
                library.report(error)
            }
        }
    }

    func turnProvider(_ provider: MusicProvider, on: Bool) {
        providers.turn(provider, on: on)
        accounts.writeSwitchedOff(providers.switchedOff)
        downloads.wantsChanged()
    }

    var downloadAccounts: [DownloadAccount] { providers.asked }

    func keepRenewedTidalToken(_ token: String) {
        var renewed = providers.account(.tidal)
        guard renewed.refreshToken != token else { return }
        renewed.refreshToken = token
        Task {
            do {
                try await keepProviderAccount(renewed)
            } catch {
                library.report(error)
            }
        }
    }

    func keepMintedJellyfinDevices(_ minted: [MintedJellyfinDevice]) {
        var kept = providers
        guard kept.keep(minted: minted) else { return }
        let account = kept.account(.jellyfin)
        Task {
            do {
                try await keepProviderAccount(account)
            } catch {
                library.report(error)
            }
        }
    }

    private func keepProviderAccount(_ account: DownloadAccount) async throws {
        let before = providers
        providers.keep(account)
        let accounts = providers.toKeep
        let store = self.accounts
        downloads.wantsChanged()
        do {
            try await Work.inSecrets { try store.writeProviderAccounts(accounts) }
        } catch {
            if providers.account(account.provider) == account {
                providers.keep(before.account(account.provider))
                downloads.wantsChanged()
            }
            throw error
        }
    }

    func saveWanted(_ songs: [SearchSong]) {
        work { [weak self] native in
            let outcome = try await Work.aside { () -> WantedSaving in
                var saved: UInt64 = 0
                for start in stride(from: 0, to: songs.count, by: Features.wantedChunk) {
                    do {
                        saved += try native.saveWanted(songs: Array(songs[start..<min(start + Features.wantedChunk, songs.count)]))
                    } catch {
                        return WantedSaving(saved: saved, failure: error)
                    }
                }
                return WantedSaving(saved: saved, failure: nil)
            }
            let (count, failure) = (outcome.saved, outcome.failure)
            await self?.refreshWanted(native)
            if let failure {
                self?.library.report(failure, after: said("wanted.saved.some", Int(count), songs.count))
            } else {
                self?.library.notice(said("wanted.saved", Int(count)))
            }
        }
    }

    func loadWanted() {
        work { [weak self] native in await self?.refreshWanted(native) }
    }

    func rereadWanted() async {
        guard let native = try? await library.player() else { return }
        await refreshWanted(native)
    }

    func removeWanted(_ id: UInt64) {
        work { [weak self] native in
            try await Work.aside { try native.removeWanted(id: id) }
            await self?.refreshWanted(native)
        }
    }

    private func refreshWanted(_ native: MobilePlayer) async {
        let shown = wanted
        do {
            let read = try await Work.aside { () -> [WantedSong]? in
                var rows: [WantedSong] = []
                while true {
                    let page = try native.wantedSongs(offset: UInt32(rows.count), limit: Library.page)
                    rows += page
                    if page.count < Library.page { return rows == shown ? nil : rows }
                }
            }
            guard let read else { return }
            wanted = read
            downloads.wantsChanged()
        } catch {
            library.report(error)
        }
    }

    func importPlaylist(_ name: String, _ songs: [SearchSong]) {
        work { [weak self] native in
            let (imported, found) = try await Work.inLibrary {
                (try native.importMatchedPlaylist(name: name, songs: songs), try native.playlists())
            }
            await MainActor.run {
                self?.playlists = found
                self?.library.notice(said("online.imported", Int(imported.matched), Int(imported.missing)))
            }
        }
    }

    func importLinkedPlaylist(link: String, name: String, songs: [SearchSong], keptInStep: Bool) {
        work { [weak self] native in
            let (imported, found) = try await Work.inLibrary {
                (
                    try native.importLinkedPlaylist(link: link, name: name, songs: songs, keptInStep: keptInStep),
                    try native.playlists()
                )
            }
            guard let self else { return }
            if playlists != found { playlists = found }
            let playlist = found.first { $0.id == imported.id }
            library.notice(
                LinkedPlaylistWords.imported(
                    name: playlist?.name ?? name,
                    service: playlist?.link?.service ?? playlistLinkService(text: link) ?? "",
                    keptInStep: keptInStep,
                    matched: imported.matched,
                    missing: imported.missing
                ))
            if keptInStep, imported.missing > 0 { await refreshWanted(native) }
        }
    }

    func refreshLinkedPlaylist(_ id: UInt64) {
        work { [weak self] native in
            let refreshed = try await Work.aside { try native.refreshLinkedPlaylist(id: id) }
            await self?.adoptRefresh(refreshed, asked: true, native)
        }
    }

    func keepPlaylistInStep(_ id: UInt64, _ kept: Bool) {
        work { [weak self] native in
            let found = try await Work.inLibrary {
                try native.keepPlaylistInStep(id: id, keptInStep: kept)
                return try native.playlists()
            }
            guard let self else { return }
            if playlists != found { playlists = found }
            guard let playlist = found.first(where: { $0.id == id }), let link = playlist.link else { return }
            library.notice(LinkedPlaylistWords.keptInStep(name: playlist.name, service: link.service, kept))
            if kept, online { refreshLinkedPlaylist(id) }
        }
    }

    func forgetPlaylistLink(_ id: UInt64) {
        let before = playlists.first { $0.id == id }
        work { [weak self] native in
            let found = try await Work.inLibrary {
                try native.forgetPlaylistLink(id: id)
                return try native.playlists()
            }
            guard let self else { return }
            if playlists != found { playlists = found }
            if let before, let link = before.link {
                library.notice(LinkedPlaylistWords.forgotten(name: before.name, service: link.service))
            }
        }
    }

    private func adoptRefresh(_ refreshed: RefreshedPlaylist, asked: Bool, _ native: MobilePlayer) async {
        if LinkedPlaylistWords.moved(refreshed),
            let found = try? await Work.aside({ try native.playlists() })
        {
            adoptPlaylists(found, native)
        }
        if refreshed.wanted > 0 { await refreshWanted(native) }
        guard let playlist = playlists.first(where: { $0.id == refreshed.id }),
            let words = LinkedPlaylistWords.refreshed(
                name: playlist.name,
                service: playlist.link?.service ?? "",
                refreshed,
                asked: asked
            )
        else { return }
        if asked {
            library.notice(words)
        } else {
            library.noticeUnasked(words)
        }
    }

    private func followLinkedPlaylists() {
        guard LinkedPlaylistPace.follows(online: online, foreground: foreground) else {
            linkedFollowing?.cancel()
            linkedFollowing = nil
            linkedGeneration += 1
            return
        }
        guard linkedFollowing == nil, library.native != nil else { return }
        linkedGeneration += 1
        let generation = linkedGeneration
        linkedFollowing = Task { [weak self] in await self?.keepLinkedPlaylistsInStep(generation) }
    }

    private func refreshDueProfiles(_ native: MobilePlayer, _ generation: Int) async {
        let due = (try? await Work.aside { try native.profilesDueARefresh() }) ?? []
        for link in due {
            guard !Task.isCancelled, linkedGeneration == generation, online else { return }
            let before = playlists
            let read = try? await Work.aside {
                let followed = Result { try native.followProfile(link: link, keptInStep: true) }
                return (followed, native.refreshedSpotifyToken())
            }
            if let renewed = read?.1 { keepRenewedSpotifyToken(renewed) }
            guard let followed = try? read?.0.get(),
                let found = try? await Work.aside({ try native.playlists() })
            else { continue }
            let added = followed.playlists.filter { imported in !before.contains { $0.id == imported.id } }.count
            let changed = found != before
            if changed {
                adoptPlaylists(found, native)
                await refreshWanted(native)
            }
            if let words = FollowedProfileWords.refreshed(
                name: followed.name, service: followed.service, added: added, changed: changed, gone: followed.gone)
            {
                library.noticeUnasked(words)
            }
        }
    }

    private func keepLinkedPlaylistsInStep(_ generation: Int) async {
        defer {
            if linkedGeneration == generation { linkedFollowing = nil }
        }
        var wait = LinkedPlaylistPace.firstLook
        while !Task.isCancelled {
            do { try await Task.sleep(for: wait) } catch { return }
            wait = LinkedPlaylistPace.lookEvery
            guard LinkedPlaylistPace.follows(online: online, foreground: foreground),
                let native = try? await library.player()
            else { return }
            await refreshDueProfiles(native, generation)
            let due = (try? await Work.aside { try native.playlistsDueARefresh() }) ?? []
            for id in due {
                guard !Task.isCancelled, linkedGeneration == generation, online else { return }
                guard let refreshed = try? await Work.aside({ try native.refreshLinkedPlaylist(id: id) }) else { continue }
                await adoptRefresh(refreshed, asked: false, native)
            }
        }
    }

    func onlineAnswer<Value: Sendable>(_ ask: @escaping @Sendable (MobilePlayer) throws -> Value) async -> Value? {
        do {
            let native = try await library.player()
            return try await Work.aside { try ask(native) }
        } catch {
            library.report(error)
            return nil
        }
    }

    func askOnline() {
        searchRequest += 1
        onlinePending?.cancel()
        onlineAsking = nil
        let request = searchRequest
        let text = onlineQuery.trimmingCharacters(in: .whitespacesAndNewlines)

        guard online, profileLinkService(text: text) == nil, OnlineAsked.asks(text) else {
            searching = false
            return
        }
        if let kept = onlineAnswers.answer(for: text) {
            onlineFound = kept
            searching = false
            return
        }

        searching = true
        onlinePending = Task { [weak self] in
            do { try await Task.sleep(for: OnlineAsked.settle) } catch { return }
            guard let self, request == searchRequest else { return }
            if OnlineAsked.isLink(text) {
                await openLink(text, request)
            } else {
                await searchBeyond(text, request)
            }
            guard request == searchRequest else { return }
            onlineAnswers.keep(onlineFound)
            onlineAsking = nil
            searching = false
        }
    }

    private func openLink(_ text: String, _ request: Int) async {
        do {
            let native = try await library.player()
            let link = try await Work.aside { try native.openOnlineLink(text: text) }
            guard request == searchRequest else { return }
            onlineFound = OnlineFound(text: text, answer: .link(link))
        } catch {
            guard request == searchRequest else { return }
            onlineFound = OnlineFound(text: text)
            library.report(error)
        }
    }

    private func searchBeyond(_ text: String, _ request: Int) async {
        let binding = servedBinding
        let walk = BeyondWalk<MobilePlayer>(
            begin: { native, text in
                try await Work.aside {
                    binding.bind(to: native)
                    return try native.beginSearchBeyond(text: text)
                }
            },
            step: { native, walk in try await Work.aside { try native.stepSearchBeyond(walk: walk) } },
            end: { native, walk in native.endSearchBeyond(walk: walk) }
        )
        do {
            let native = try await library.player()
            try await walk.follow(text, on: native, wanted: { request == searchRequest }) { take($0, for: text) }
        } catch {
            guard request == searchRequest else { return }
            leaveUnanswered(text, because: error)
        }
    }

    private func take(_ step: BeyondStep, for text: String) {
        switch step {
        case .asking(let from): onlineAsking = from
        case .landed(let found):
            onlineFound = OnlineFound(text: text, answer: .beyond(found))
            onlineAsking = found.asking
        case .nobodyAsked: onlineFound = OnlineFound(text: text, answer: .nobodyAsked)
        case .ended: leaveUnanswered(text, because: nil)
        }
    }

    private func leaveUnanswered(_ text: String, because failure: (any Swift.Error)?) {
        guard onlineFound.text == text, onlineFound.beyond?.isEmpty == false else {
            onlineFound = OnlineFound(text: text, answer: .unanswered(failure.map(explained)))
            return
        }
        if let failure { library.report(failure) }
    }

    @ObservationIgnored private var visualizers = 0
    @ObservationIgnored private var loudnessListeners = 0
    @ObservationIgnored private var bandListeners = 0
    @ObservationIgnored let heardLevel = HeardLevel()
    @ObservationIgnored private let tapWatch = TapWatch()

    func visualize(_ enabled: Bool) {
        visualizers = max(visualizers + (enabled ? 1 : -1), 0)
        tapHoldersChanged()
    }

    func hearLoudness(_ enabled: Bool) {
        loudnessListeners = max(loudnessListeners + (enabled ? 1 : -1), 0)
        tapHoldersChanged()
    }

    func hearBands(_ enabled: Bool) {
        bandListeners = max(bandListeners + (enabled ? 1 : -1), 0)
        tapHoldersChanged()
    }

    private var visualizersWatching: Bool {
        visualizers > 0 && foreground && library.transport == .playing
    }

    private var bandsWatching: Bool {
        bandListeners > 0 && foreground && library.transport == .playing
    }

    private var loudnessWatching: Bool {
        (loudnessListeners > 0 || bandListeners > 0) && foreground && library.transport == .playing
    }

    func tapHoldersChanged() {
        let watching = visualizersWatching || loudnessWatching
        watchClosely(closely: watching)
        tapWatch.watch(visualizing: visualizersWatching, bands: bandsWatching)
        if !visualizersWatching, !samples.isEmpty { samples = [] }
        if !bandsWatching { heardLevel.clearBands() }
        guard watching else {
            visualization?.cancel()
            visualization = nil
            heardLevel.hear(0, bands: .silence)
            return
        }
        guard visualization == nil else { return }
        let paces = TapPaces(visualizing: Self.visualizerFrame, hearing: Self.loudnessFrame, retrying: Self.visualizerRetry)
        let level = heardLevel
        let watch = tapWatch
        visualization = Task.detached(priority: .utility) { [weak self] in
            guard let native = try? await self?.library.player() else { return }
            await Features.tap(native, paces: paces, level: level, watch: watch) { [weak self] samples in
                await self?.show(samples)
            }
        }
    }

    nonisolated private static func tap(
        _ native: MobilePlayer,
        paces: TapPaces,
        level: HeardLevel,
        watch: TapWatch,
        showing: @Sendable ([Float]) async -> Void
    ) async {
        while !Task.isCancelled {
            let visualizing = watch.visualizing
            let needBands = watch.bands
            var wait = visualizing ? paces.visualizing : paces.hearing
            do {
                let heard = try await Work.aside { HeardSignal(try native.visualizer(enabled: true), bands: needBands) }
                level.hear(heard.rms, bands: heard.bands)
                if visualizing { await showing(heard.samples) }
            } catch {
                wait = paces.retrying
            }
            try? await Task.sleep(for: wait)
        }
        _ = try? await Work.aside { try native.visualizer(enabled: false) }
    }

    private func show(_ heard: [Float]) {
        if visualizersWatching { samples = heard }
    }
}

struct TapPaces: Sendable {
    let visualizing: Duration
    let hearing: Duration
    let retrying: Duration
}

final class TapWatch: Sendable {
    private let visualizes = Atomic<Bool>(false)
    private let hearsBands = Atomic<Bool>(false)

    var visualizing: Bool {
        visualizes.load(ordering: .relaxed)
    }

    var bands: Bool {
        hearsBands.load(ordering: .relaxed)
    }

    func watch(visualizing: Bool, bands: Bool) {
        visualizes.store(visualizing, ordering: .relaxed)
        hearsBands.store(bands, ordering: .relaxed)
    }
}

struct HeardSignal: Sendable {
    let samples: [Float]
    let rms: Float
    let bands: HeardBands?

    init(_ samples: [Float], bands wantBands: Bool) {
        self.samples = samples
        let power = samples.isEmpty ? 0 : samples.reduce(0) { $0 + $1 * $1 } / Float(samples.count)
        rms = power.squareRoot()
        bands = wantBands ? HeardBands(heard: samples) : nil
    }
}

private struct ServicesGiven: Sendable {
    let services: [ServedService]
    let backends: [ServiceBackend]
    let places: [SearchPlace]
    let minted: [MintedJellyfinDevice]

    init(_ binding: ServedBinding, by native: MobilePlayer) {
        binding.bind(to: native)
        services = native.servedServices()
        backends = native.serviceBackends(accounts: binding.setUp)
        places = native.searchPlaces(accounts: binding.setUp)
        minted = native.mintedJellyfinDevices()
    }
}

private struct SecretsRead: Sendable {
    let providers: Result<ProviderAccounts, any Swift.Error>
    let appleMusicSignedIn: Bool
    let scrobbling: Result<ScrobbleAccount, any Swift.Error>
    let spotify: Result<SpotifyAccount, any Swift.Error>
    let recognition: Result<String, any Swift.Error>
    let sync: Result<SyncConfig, any Swift.Error>
}

@MainActor
@Observable
final class ArtStamp {
    var value = 0
}
