import Accessibility
import Foundation
import Observation
import ResonateLogic
import ResonateNative
import UIKit

typealias NativeAction = @Sendable (MobilePlayer?) async -> Void

private struct QueuedAction: Sendable {
    let wakes: Bool
    let run: NativeAction
}

struct StatusMessage: Equatable {
    enum Kind {
        case notice
        case failure
    }

    enum Offer: Equatable {
        case openCatalog
        case restoreQueueRow
        case restoreEqualiser
        case openWrapped(Int64)
    }

    let text: String
    let kind: Kind
    let serial: Int
    var offer: Offer?
}

struct ForgottenEqualiser {
    let route: OutputRoute
    let curve: EqualiserCurve
}

struct RemovedQueueRow {
    let trackId: UInt64
    let at: UInt32
}

struct ClockReading {
    var positionMs: UInt64 = 0
    var durationMs: UInt64 = 0
    var sleepRemainingMs: UInt64?
    var outputRate: UInt32 = 0
    var underruns: UInt64 = 0
    var overs: UInt64 = 0

    init() {}

    init(_ state: Snapshot) {
        positionMs = state.positionMs
        durationMs = state.durationMs
        sleepRemainingMs = state.sleepRemainingMs
        outputRate = state.outputRate
        underruns = state.underruns
        overs = state.overs
    }
}

@MainActor
@Observable
final class PlayClock {
    private(set) var positionMs: UInt64 = 0
    private(set) var durationMs: UInt64 = 0
    private(set) var elapsedSeconds: UInt64 = 0
    private(set) var remainingSeconds: UInt64 = 0
    private(set) var sleepSecondsLeft: UInt64?
    private(set) var outputRate: UInt32 = 0
    private(set) var underruns: UInt64 = 0
    private(set) var overs: UInt64 = 0
    @ObservationIgnored private(set) var live = ClockReading()

    func follow(_ state: Snapshot, drawn: Bool) {
        live = ClockReading(state)
        if drawn { draw() }
    }

    func draw() {
        if positionMs != live.positionMs { positionMs = live.positionMs }
        if durationMs != live.durationMs { durationMs = live.durationMs }
        let shownMs = min(live.positionMs, live.durationMs)
        let elapsed = shownMs / 1000
        let remaining = (live.durationMs - shownMs) / 1000
        if elapsedSeconds != elapsed { elapsedSeconds = elapsed }
        if remainingSeconds != remaining { remainingSeconds = remaining }
        let secondsLeft = Polling.wholeSecondsLeft(live.sleepRemainingMs)
        if sleepSecondsLeft != secondsLeft { sleepSecondsLeft = secondsLeft }
        if outputRate != live.outputRate { outputRate = live.outputRate }
        if underruns != live.underruns { underruns = live.underruns }
        if overs != live.overs { overs = live.overs }
    }
}

@MainActor
@Observable
final class FavouriteFlag {
    var on: Bool

    init(_ on: Bool) {
        self.on = on
    }
}

@MainActor
@Observable
final class PlayingFlag {
    var on: Bool

    init(_ on: Bool) {
        self.on = on
    }
}

struct FavouriteWrite: Equatable {
    let value: Bool
    let serial: Int
    var answeredAfter: Int?
}

struct CatalogBefore: Sendable {
    let rows: [Track]
    let index: [UInt64: Int]
    let favourites: [Track]
    let favouriteIds: Set<UInt64>
}

struct CatalogShown: Sendable {
    let rows: [Track]
    let index: [UInt64: Int]
    let favourites: [Track]?
    let favouriteIds: Set<UInt64>
    let flagsMoved: Set<UInt64>

    init(_ rows: [Track], before: CatalogBefore) {
        let favourites = rows.filter(\.favourite)
        let favouriteIds = Set(favourites.map(\.id))
        let index = Dictionary(rows.enumerated().map { ($1.id, $0) }, uniquingKeysWith: { kept, _ in kept })
        let entered = index.keys.filter { before.index[$0] == nil }

        self.rows = rows
        self.index = index
        self.favourites = favourites == before.favourites ? nil : favourites
        self.favouriteIds = favouriteIds
        flagsMoved = favouriteIds.symmetricDifference(before.favouriteIds).union(entered)
    }
}

struct CatalogChanges: Sendable {
    let catalog: CatalogShown?
    let listed: [Track]?
    let listedLengthMs: UInt64

    init(_ read: [Track], writes: [UInt64: Bool], before: CatalogBefore, listed: [Track]?) {
        let rows = writes.isEmpty ? read : read.map { row in
            guard let value = writes[row.id], value != row.favourite else { return row }
            var row = row
            row.favourite = value
            return row
        }
        catalog = rows == before.rows ? nil : CatalogShown(rows, before: before)
        self.listed = listed.flatMap { $0 != rows ? rows : nil }
        listedLengthMs = self.listed.map { Library.length(of: $0) } ?? 0
    }
}

enum PollPart: Hashable {
    case snapshot
    case queue
    case save
}

struct SongsListed: Sendable {
    let rows: [Track]
    let lengthMs: UInt64

    init?(_ rows: [Track], shown: [Track]) {
        guard rows != shown else { return nil }
        self.rows = rows
        lengthMs = Library.length(of: rows)
    }
}

struct CollectionsListed: Equatable, Sendable {
    let albums: [AlbumHit]
    let artists: [ArtistHit]
    let albumRuns: [LetterRun]
    let artistRuns: [LetterRun]
}

final class PlayerWake: PlayerWatch, @unchecked Sendable {
    private weak var library: Library?

    init(_ library: Library) {
        self.library = library
    }

    func moved() {
        let library = library
        Task { @MainActor in library?.wakePoll() }
    }
}

@MainActor
@Observable
final class Library {
    nonisolated static let page: UInt32 = 500
    nonisolated private static let playlistFileBytesAtMost = 8 * 1024 * 1024
    private static let savedEvery: Duration = .seconds(5)
    private static let savedBackgroundEvery: Duration = .seconds(30)
    private static let busyAfterAsking: Duration = .seconds(2)
    private static let noticeLasts: Duration = .seconds(6)
    private static let documentsSettleFor: Duration = .seconds(2)

    nonisolated static var supportFolder: URL {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("Resonate", isDirectory: true)
    }

    let folders: Folders
    let clock = PlayClock()
    let recompressing = Recompressing()
    @ObservationIgnored private var keptAllTracks: [Track] = []
    @ObservationIgnored private var keptTracks: [Track] = []
    private(set) var tracksRead = false
    private(set) var catalogRead = false
    private(set) var catalogEpoch = 0
    private(set) var catalogCount = 0

    private(set) var allTracks: [Track] {
        get {
            access(keyPath: \.allTracks)
            return keptAllTracks
        }
        set {
            withMutation(keyPath: \.allTracks) { keptAllTracks = newValue }
        }
    }

    var tracks: [Track] {
        get {
            access(keyPath: \.tracks)
            return keptTracks
        }
        set {
            withMutation(keyPath: \.tracks) { keptTracks = newValue }
            syncHasTracks()
        }
    }

    private(set) var hasTracks = false

    private func syncHasTracks() {
        let any = !keptTracks.isEmpty
        if hasTracks != any { hasTracks = any }
    }

    private(set) var albums: [AlbumHit] = []
    private(set) var albumRuns: [LetterRun] = []
    private(set) var artists: [ArtistHit] = []
    private(set) var artistRuns: [LetterRun] = []
    private(set) var collectionGeneration = 0
    var favouritesOrder = SongOrdering.newestFirst
    var playlistOrder = PlaylistOrder.name
    var albumOrder = CollectionOrder.alphabetical {
        didSet { if albumOrder != oldValue { reloadCollections() } }
    }
    var artistOrder = CollectionOrder.alphabetical {
        didSet { if artistOrder != oldValue { reloadCollections() } }
    }
    private(set) var collectionsRead = false
    private(set) var collectionsUnread: String?
    private(set) var tracksLengthMs: UInt64 = 0
    @ObservationIgnored private var keptQueue: [Track] = []

    var queue: [Track] {
        get {
            access(keyPath: \.queue)
            return keptQueue
        }
        set {
            let before = keptQueue.count
            withMutation(keyPath: \.queue) { keptQueue = newValue }
            queueMoved(from: before)
        }
    }

    private(set) var queueShape = QueueShape.empty
    private(set) var playingQueueRow: Int?
    private(set) var snapshot: Snapshot? {
        didSet { derive(from: snapshot) }
    }
    private(set) var transport = Transport.stopped
    private(set) var shuffled = false
    private(set) var repeatMode = RepeatMode.off
    private(set) var pace = Pace.normal
    private(set) var looped: LoopedPassage?
    private(set) var signalPath: SignalPath?
    private(set) var sleepTimer: SleepTimer?
    private(set) var playingTrack: Track?
    private(set) var mayBeSought = true
    private(set) var loaded = false
    private(set) var playingNext: Range<Int>?
    private(set) var waitingForADevice: String?
    var status: StatusMessage?
    var scanning = false {
        didSet { showScan() }
    }
    private(set) var scanTold = false {
        didSet { showScan() }
    }
    private(set) var erasing = false
    private(set) var erasedLeaving: ErasureLeftovers?
    var scanned = 0 {
        didSet { if !scanShown { showScan() } }
    }
    private(set) var scanShown = false
    var preferences: PlaybackPreferences?
    private(set) var volume: Float = 1
    var route: OutputRoute?
    var routeReading = RouteReading.unread
    var boundRoutes: [OutputRoute] = []
    var outputSetups = OutputSetupsHeld(names: [], chosen: nil)
    var roomWorn: Bool?
    nonisolated static let everything = SongBrowsing.defaultFilter
    nonisolated private static let favouritesSentTogether = 50
    var filter: TrackFilter = Library.everything
    var folderList: [MusicFolder] = [] {
        didSet {
            guard folderList != oldValue else { return }
            features.downloads.wantsChanged()
        }
    }
    @ObservationIgnored private var keptCurrentId: UInt64?
    @ObservationIgnored private var playingFlags: [UInt64: PlayingFlag] = [:]

    private(set) var currentId: UInt64? {
        get {
            access(keyPath: \.currentId)
            return keptCurrentId
        }
        set {
            let previous = keptCurrentId
            withMutation(keyPath: \.currentId) { keptCurrentId = newValue }
            if let previous, previous != newValue { playingFlags[previous]?.on = false }
            if let newValue, newValue != previous { playingFlags[newValue]?.on = true }
        }
    }

    private(set) var currentQueueId: UInt64? {
        didSet { findPlayingRow() }
    }
    @ObservationIgnored private var favouriteIds: Set<UInt64> = []
    @ObservationIgnored private var favouriteFlags: [UInt64: FavouriteFlag] = [:]
    private(set) var hasFavourites = false
    private(set) var favouriteTracks: [Track] = [] {
        didSet {
            favouriteEpoch &+= 1
            let any = !favouriteTracks.isEmpty
            if hasFavourites != any { hasFavourites = any }
        }
    }
    private(set) var favouriteEpoch = 0
    @ObservationIgnored private var favouriteWrites: [UInt64: FavouriteWrite] = [:]
    @ObservationIgnored private var favouriteSerial = 0

    @ObservationIgnored private(set) var native: MobilePlayer?
    @ObservationIgnored private var waiting: [CheckedContinuation<MobilePlayer, Swift.Error>] = []
    @ObservationIgnored private var openingFailure: (any Swift.Error)?
    @ObservationIgnored private var opening: [URL] = []
    @ObservationIgnored private var openSettle: Task<Void, Never>?
    @ObservationIgnored private let actions: AsyncStream<QueuedAction>
    @ObservationIgnored private let enqueue: AsyncStream<QueuedAction>.Continuation
    @ObservationIgnored private var polling: Task<Void, Never>?
    @ObservationIgnored private var queueReading: Task<Void, Never>?
    @ObservationIgnored private var queueListed: QueueListed?
    @ObservationIgnored private var queueUnreadable: QueueListed?
    @ObservationIgnored private var queueReadAt = ContinuousClock.now
    private(set) var zones: [PlayerZone] = []
    private(set) var renderers: [NetworkRenderer] = []
    private(set) var lookingForRenderers = false
    private(set) var catalogShared = false
    private(set) var catalogName = ""
    private(set) var rendererAddresses: [String] = []
    private(set) var receiverAddresses: [String] = []
    private(set) var renderersLearnt: [RendererLearnt] = []
    private(set) var tryingRenderer: String?
    private(set) var rendererHeard: RendererHeard?
    @ObservationIgnored private var zonesListed: ZonesListed?
    @ObservationIgnored private var zoneTicks = 0
    @ObservationIgnored private var volumeSending = false
    @ObservationIgnored private var volumeOwed: Float?
    @ObservationIgnored private var refreshing: Task<Void, Never>?
    @ObservationIgnored private var refreshOwed = false
    @ObservationIgnored private var scanTask: Task<Void, Never>?
    @ObservationIgnored private var catalogWhole = false
    @ObservationIgnored private var catalogWaiting: [CheckedContinuation<Void, Never>] = []
    @ObservationIgnored private var queuedScans: [QueuedScan] = []
    @ObservationIgnored private var unaskedRescan: Task<Void, Never>?
    @ObservationIgnored private var owedRescan: RescanScope?
    @ObservationIgnored private var unaskedScanFailure: String?
    @ObservationIgnored private var documentsWatch: DocumentsWatch?
    @ObservationIgnored private var documentsSettle: Task<Void, Never>?
    @ObservationIgnored private var scanningFolder: String?
    @ObservationIgnored private var scanStopped = false
    @ObservationIgnored private var queryRequest = 0
    @ObservationIgnored private var catalogRequest = 0
    @ObservationIgnored private var collectionRequest = 0
    @ObservationIgnored private let preferencesStore = PlaybackPreferencesStore()
    @ObservationIgnored private var catalogIndex: [UInt64: Int] = [:]
    @ObservationIgnored private var shownFailure: String?
    @ObservationIgnored private(set) var songChangeSeen = true
    @ObservationIgnored private var hidingFailure: String?
    @ObservationIgnored private var pollFailures: [PollPart: String] = [:]
    @ObservationIgnored private var statusSerial = 0
    @ObservationIgnored private var fading: Task<Void, Never>?
    @ObservationIgnored private var steering = Settling()
    @ObservationIgnored private var steered = Steered()
    @ObservationIgnored private var queueSettling = Settling()
    @ObservationIgnored private var removedFromQueue: RemovedQueueRow?
    @ObservationIgnored private var forgottenEqualiser: ForgottenEqualiser?
    @ObservationIgnored let support: URL
    @ObservationIgnored let lab: LabLaunch
    private(set) var staged: LabScene?
    @ObservationIgnored private var pollSleep: Task<Void, Never>?
    @ObservationIgnored private var wakeOwed = false
    @ObservationIgnored private var busyUntil = ContinuousClock.now
    @ObservationIgnored lazy var features = Features(library: self)
    @ObservationIgnored lazy var nowPlaying = NowPlaying(library: self)
    @ObservationIgnored lazy var librarySearch = SearchModel(library: self, remembering: true)
    @ObservationIgnored lazy var tabSearch = SearchModel(library: self, remembering: true, ignoringLinks: true)

    init(lab: LabLaunch) {
        support = Self.supportFolder
        self.lab = lab
        folders = Folders(support: support)
        (actions, enqueue) = AsyncStream.makeStream(of: QueuedAction.self)
        Task { [weak self] in await self?.serveActions() }
    }

    func start() {
        guard polling == nil else { return }
        let documents = folders
        let support = support
        Task.detached(priority: .utility) { Backup.leaveOutDerived(in: support) }
        Task { [weak self] in
            let measured = await documents.refreshed()
            self?.folderList = measured
        }
        open()
    }

    func openAgain() {
        guard native == nil, openingFailure != nil, !erasing else { return }
        if status?.offer == .openCatalog { dismissStatus() }
        open()
    }

    private func open() {
        let folder = support.path
        let documents = folders
        let support = support
        let lab = lab
        openingFailure = nil
        volumeSending = false
        volumeOwed = nil
        polling = Task { [weak self] in
            do {
                async let opening = Work.inOrder {
                    documents.prepare()
                    _ = speakLanguages(tags: Locale.preferredLanguages)
                    return try LabStage.opened(lab, folder: folder, documents: documents)
                }
                async let routed = Work.inSession { OutputRoute.current }
                let stage = try await opening
                let opened = stage.player
                let scene = stage.scene
                let current = await routed
                guard let self else { return }
                staged = scene
                route = current
                let store = preferencesStore
                let (routes, worn, setups, shownVolume) = try await Work.inOrder {
                    let routes = store.boundRoutes()
                    let worn = try opened.wornOutputSetup(route: current?.id, standard: store.read(for: current))
                    try opened.configurePlayback(preferences: worn.preferences)
                    let setups = try Self.setups(of: current, in: opened)
                    let shownVolume = opened.zones().first { $0.shown }?.volume ?? 1
                    return (routes, worn, setups, shownVolume)
                }
                boundRoutes = routes
                preferences = worn.preferences
                outputSetups = setups
                roomWorn = worn.roomCorrection
                volume = shownVolume
                native = opened
                if scene == nil {
                    restoreRenderers()
                    restoreCatalogShared()
                }
                opened.watchPlayer(watch: PlayerWake(self))
                Task.detached(priority: .utility) { [support] in Backup.leaveOutDerived(in: support) }
                waiting.forEach { $0.resume(returning: opened) }
                waiting.removeAll()
                nowPlaying.start(opened)
                features.initialize(opened)
                if scene == nil { watchDocuments() }
                Task {
                    await refresh()
                    if UIApplication.shared.applicationState != .background { rescanUnasked(.everything) }
                }
                await poll(opened)
            } catch {
                guard let self else { return }
                openingFailure = error
                waiting.forEach { $0.resume(throwing: error) }
                waiting.removeAll()
                show(explained(error), as: .failure, offering: .openCatalog)
            }
        }
    }

    func player() async throws -> MobilePlayer {
        if let native { return native }
        if let openingFailure { throw openingFailure }
        return try await withCheckedThrowingContinuation { waiting.append($0) }
    }

    private func serveActions() async {
        for await action in actions {
            await action.run(try? await player())
            if action.wakes, !features.foreground { wakePoll() }
        }
    }

    private func poll(_ native: MobilePlayer) async {
        var lastSaved = ContinuousClock.now
        var unsaved = SaveOwed()
        queueListed = nil
        queueUnreadable = nil
        while !Task.isCancelled {
            var wait: Duration? = Polling.busy
            let steeringAsked = steering.asked
            let steeringSettled = steering.settled
            let saveCadence = features.foreground ? Self.savedEvery : Self.savedBackgroundEvery
            if unsaved.owed, lastSaved.duration(to: .now) >= saveCadence {
                lastSaved = .now
                unsaved.saved()
                save(native)
            }
            wakeOwed = false
            do {
                let state = try await Work.inOrder { try native.snapshot().asDrawn }
                wait = Polling.interval(
                    foreground: features.foreground,
                    state: state,
                    asked: ContinuousClock.now < busyUntil,
                    held: features.pollHeld
                )
                unsaved.read(state)
                if wait == nil, unsaved.owed {
                    lastSaved = .now
                    unsaved.saved()
                    save(native)
                }
                let steeringFresh = steeringSettled && steering.asked == steeringAsked
                let drawn = features.foreground

                pollFailures[.snapshot] = nil
                if steeringFresh { steered = Steered() }
                let shown = steeringFresh ? state : steered.applied(to: state)
                publish(shown, drawn: drawn)
                listQueue(of: native, as: state, drawn: drawn)
                if drawn { listZones(as: state) }
                nowPlaying.update(shown, answered: state)
                features.tick(state)
            } catch {
                reportPolling(.snapshot, error)
            }
            await sleepBetweenPolls(wait)
        }
    }

    private func save(_ native: MobilePlayer) {
        Task {
            do {
                try await Work.inSaving { try native.save() }
                pollFailures[.save] = nil
            } catch {
                reportPolling(.save, error)
            }
        }
    }

    private func listQueue(of native: MobilePlayer, as state: Snapshot, drawn: Bool) {
        let wanted = QueueListed(state)
        guard queueReading == nil, wanted.isDue(after: queueUnreadable ?? queueListed, since: queueReadAt, drawn: drawn) else {
            return
        }
        let asked = queueSettling.asked
        let settled = queueSettling.settled
        let shown = queue

        queueReading = Task {
            let rows = await Self.read(queueOf: native, shown: shown)
            queueReading = nil
            switch rows {
            case .success(let read):
                pollFailures[.queue] = nil
                queueUnreadable = nil
                guard settled, queueSettling.asked == asked else {
                    nudgePoll()
                    return
                }
                if let read { queue = read }
                queueListed = wanted
                queueReadAt = .now
            case .failure(let error):
                reportPolling(.queue, error)
                queueUnreadable = wanted
                queueReadAt = .now
            }
        }
    }

    private func listZones(as state: Snapshot) {
        zoneTicks += 1
        let wanted = ZonesListed(state)
        guard wanted.isDue(after: zonesListed, zones: zones.count, ticks: zoneTicks) else { return }
        zoneTicks = 0
        zonesListed = wanted
        request({ $0.zones() }) { [self] read in
            if read != zones { take(zones: read) }
        }
    }

    func showZone(_ zone: PlayerZone) {
        changeZones { try $0.showZone(zone: zone.id) }
    }

    func addZone() {
        changeZones { _ = try $0.addZone(name: "", device: 0, route: "") }
    }

    func renameZone(_ zone: PlayerZone, to name: String) {
        changeZones { try $0.renameZone(zone: zone.id, name: name) }
    }

    func removeZone(_ zone: PlayerZone) {
        changeZones { try $0.removeZone(zone: zone.id) }
    }

    func handOver(to zone: PlayerZone) {
        changeZones { try $0.handOverTo(zone: zone.id) }
    }

    private func restoreRenderers() {
        let looks = Self.rendererSettings.bool(forKey: Self.looksForRenderersKey)
        let saved = Self.savedRendererAddresses()
        let savedReceivers = Self.savedReceiverAddresses()
        lookingForRenderers = looks
        rendererAddresses = saved
        receiverAddresses = savedReceivers

        reachRenderers({ native in
            for address in saved { try? native.addRendererAddress(address: address) }
            for address in savedReceivers { try? native.addReceiverAddress(address: address) }
            if looks { try? native.lookForRenderers(on: true) }
            return RenderersRestored(
                looking: native.lookingForRenderers(),
                addresses: native.rendererAddresses(),
                receivers: native.receiverAddresses()
            )
        }) { [self] restored in
            lookingForRenderers = restored.looking
            rendererAddresses = restored.addresses
            receiverAddresses = restored.receivers
        }
    }

    private func reachRenderers<Value: Sendable>(
        _ action: @escaping @Sendable (MobilePlayer) throws -> Value,
        then: @escaping @MainActor @Sendable (Value) -> Void
    ) {
        guard let native else { return }
        Work.enqueueInRendering {
            let answer = Result { try action(native) }
            Task { @MainActor in
                switch answer {
                case .success(let value): then(value)
                case .failure(let error): self.report(error)
                }
            }
        }
    }

    private func restoreCatalogShared() {
        let shares = Self.rendererSettings.bool(forKey: Self.sharesCatalogKey)
        let named = Self.rendererSettings.string(forKey: Self.catalogNameKey) ?? ""
        catalogShared = shares
        catalogName = named

        reachRenderers({ native in
            if !named.isEmpty { _ = try? native.nameCatalogOnNetwork(name: named) }
            if shares { try? native.shareCatalogOnNetwork(on: true) }
            return native.catalogSharedOnNetwork()
        }) { [self] shared in
            catalogShared = shared
        }
    }

    func shareCatalog(_ on: Bool) {
        reachRenderers({ native in
            try native.shareCatalogOnNetwork(on: on)
            return native.catalogSharedOnNetwork()
        }) { [self] shared in
            Self.rendererSettings.set(on, forKey: Self.sharesCatalogKey)
            catalogShared = shared
        }
    }

    func nameCatalog(_ typed: String) {
        reachRenderers({ native in
            (try native.nameCatalogOnNetwork(name: typed), native.catalogSharedOnNetwork())
        }) { [self] read in
            Self.rendererSettings.set(read.0, forKey: Self.catalogNameKey)
            catalogName = read.0
            catalogShared = read.1
        }
    }

    func lookForRenderers(_ on: Bool) {
        reachRenderers({ native in
            try native.lookForRenderers(on: on)
            return (native.lookingForRenderers(), native.renderers())
        }) { [self] read in
            Self.rendererSettings.set(on, forKey: Self.looksForRenderersKey)
            lookingForRenderers = read.0
            renderers = read.1
        }
    }

    func addRendererAddress(_ address: String) {
        let typed = address.trimmingCharacters(in: .whitespacesAndNewlines)
        reachRenderers({ native in
            let failure: (any Swift.Error)? = {
                do {
                    try native.addRendererAddress(address: typed)
                    return nil
                } catch {
                    return error
                }
            }()
            return RendererAddressesRead(addresses: native.rendererAddresses(), renderers: native.renderers(), failure: failure)
        }) { [self] read in
            keepRendererAddresses(read)
            if let failure = read.failure { report(failure) }
        }
    }

    func forgetRendererAddress(_ address: String) {
        reachRenderers({ native in
            try native.removeRendererAddress(address: address)
            return RendererAddressesRead(addresses: native.rendererAddresses(), renderers: native.renderers(), failure: nil)
        }) { [self] read in
            keepRendererAddresses(read)
        }
    }

    func addReceiverAddress(_ address: String) {
        let typed = address.trimmingCharacters(in: .whitespacesAndNewlines)
        reachRenderers({ native in
            let failure: (any Swift.Error)? = {
                do {
                    try native.addReceiverAddress(address: typed)
                    return nil
                } catch {
                    return error
                }
            }()
            return RendererAddressesRead(addresses: native.receiverAddresses(), renderers: native.renderers(), failure: failure)
        }) { [self] read in
            keepReceiverAddresses(read)
            if let failure = read.failure { report(failure) }
        }
    }

    func forgetReceiverAddress(_ address: String) {
        reachRenderers({ native in
            try native.removeReceiverAddress(address: address)
            return RendererAddressesRead(addresses: native.receiverAddresses(), renderers: native.renderers(), failure: nil)
        }) { [self] read in
            keepReceiverAddresses(read)
        }
    }

    private func keepReceiverAddresses(_ read: RendererAddressesRead) {
        Self.rendererSettings.set(read.addresses, forKey: Self.receiverAddressesKey)
        receiverAddresses = read.addresses
        renderers = read.renderers
    }

    private func keepRendererAddresses(_ read: RendererAddressesRead) {
        Self.rendererSettings.set(read.addresses, forKey: Self.rendererAddressesKey)
        rendererAddresses = read.addresses
        renderers = read.renderers
    }

    static func savedRendererAddresses() -> [String] {
        rendererSettings.stringArray(forKey: rendererAddressesKey) ?? []
    }

    static func savedReceiverAddresses() -> [String] {
        rendererSettings.stringArray(forKey: receiverAddressesKey) ?? []
    }

    func readRenderersLearnt() {
        reachRenderers({ try $0.renderersLearnt() }) { [self] learnt in
            if learnt != renderersLearnt { renderersLearnt = learnt }
        }
    }

    func learnWhatRendererPlays(_ node: String) {
        guard tryingRenderer == nil, let native else { return }
        tryingRenderer = node
        rendererHeard = nil
        Task { [self] in
            defer { tryingRenderer = nil }
            do {
                let read = try await Work.aside {
                    RendererLearning(
                        trials: try native.learnWhatRendererPlays(node: node),
                        learnt: try native.renderersLearnt()
                    )
                }
                rendererHeard = RendererHeard(node: node, trials: read.trials)
                renderersLearnt = read.learnt
            } catch {
                report(error)
            }
        }
    }

    func forgetWhatRendererPlays(_ node: String) {
        reachRenderers({ native in
            try native.forgetWhatRendererPlays(node: node)
            return try native.renderersLearnt()
        }) { [self] learnt in
            if rendererHeard?.node == node { rendererHeard = nil }
            renderersLearnt = learnt
        }
    }

    func readRenderers() {
        request({ $0.renderers() }) { [self] found in
            if found != renderers { renderers = found }
        }
    }

    func playZone(_ zone: PlayerZone, on renderer: NetworkRenderer?) {
        changeZones { try $0.selectZoneRenderer(zone: zone.id, renderer: renderer?.node) }
    }

    static let looksForRenderersKey = "renderers"
    static let sharesCatalogKey = "share-catalog-on-network"
    static let catalogNameKey = "offer-name"
    static let rendererAddressesKey = "renderer-addresses"
    static let receiverAddressesKey = "receiver-addresses"
    static let rendererSettings = UserDefaults(suiteName: "library-features") ?? .standard

    private func changeZones(_ change: @escaping @Sendable (MobilePlayer) throws -> Void) {
        nudgePoll()
        request({ native in
            try change(native)
            return native.zones()
        }) { [self] read in
            take(zones: read)
            zonesListed = nil
            nudgePoll()
        }
    }

    private func take(zones read: [PlayerZone]) {
        if let shownVolume = ZoneVolume.afterShowing(read, over: zones) {
            volumeOwed = nil
            volume = shownVolume
        }
        zones = read
    }

    func nudgePoll() {
        busyUntil = ContinuousClock.now + Self.busyAfterAsking
        pollSleep?.cancel()
    }

    func drawnAgain() {
        clock.draw()
        zonesListed = nil
    }

    func wakePoll() {
        wakeOwed = true
        pollSleep?.cancel()
    }

    private func sleepBetweenPolls(_ wait: Duration?) async {
        if wakeOwed { return }
        let sleeper = Task<Void, Never> { try? await Task.sleep(for: wait ?? Polling.untilWoken) }
        pollSleep = sleeper
        await withTaskCancellationHandler {
            await sleeper.value
        } onCancel: {
            sleeper.cancel()
        }
    }

    private static func read(queueOf native: MobilePlayer, shown: [Track]) async -> Result<[Track]?, any Swift.Error> {
        do {
            return .success(try await Work.onScreen {
                let read = try native.queue()
                return Library.sameRows(read, shown) ? nil : read
            })
        } catch {
            return .failure(error)
        }
    }

    nonisolated static func sameRows(_ read: [Track], _ shown: [Track]) -> Bool {
        read.count == shown.count && zip(read, shown).allSatisfy { read, shown in
            guard read.favourite != shown.favourite else { return read == shown }
            var read = read
            read.favourite = shown.favourite
            return read == shown
        }
    }

    private func publish(_ state: Snapshot, drawn: Bool) {
        clock.follow(state, drawn: drawn)
        if snapshot.map(Polling.steady) != Polling.steady(state) { snapshot = state }
        if currentId != state.current?.id {
            currentId = state.current?.id
            shownFailure = nil
        }
        if currentQueueId != state.current?.queueId { currentQueueId = state.current?.queueId }
        if let failure = state.failure, failure != shownFailure {
            shownFailure = failure
            show(failure, as: .failure)
        }
        if waitingForADevice != state.waiting {
            if let ended = waitingForADevice, status?.text == ended { dismissStatus() }
            waitingForADevice = state.waiting
            if let begun = state.waiting { show(begun, as: .failure) }
        }
    }

    private func reportPolling(_ part: PollPart, _ failure: any Swift.Error) {
        let text = explained(failure)
        guard text != pollFailures[part] else { return }
        pollFailures[part] = text
        show(text, as: .failure)
    }

    func request(_ action: @escaping @Sendable (MobilePlayer) throws -> Void) {
        nudgePoll()
        enqueue.yield(QueuedAction(wakes: true) { native in
            guard let native else { return }
            do {
                try await Work.inOrder { try action(native) }
            } catch {
                await MainActor.run { self.report(error) }
            }
        })
    }

    func request<Value: Sendable>(
        _ action: @escaping @Sendable (MobilePlayer) throws -> Value,
        then: @escaping @MainActor @Sendable (Value) -> Void
    ) {
        enqueue.yield(QueuedAction(wakes: true) { native in
            guard let native else { return }
            do {
                let value = try await Work.inOrder { try action(native) }
                await MainActor.run { then(value) }
            } catch {
                await MainActor.run { self.report(error) }
            }
        })
    }

    private func attempt(
        _ action: @escaping @Sendable (MobilePlayer) throws -> Void,
        answered: @escaping @MainActor @Sendable ((any Swift.Error)?) -> Void
    ) {
        enqueue.yield(QueuedAction(wakes: true) { native in
            guard let native else {
                await MainActor.run { answered(self.openingFailure ?? CancellationError()) }
                return
            }
            do {
                try await Work.inOrder { try action(native) }
                await MainActor.run { answered(nil) }
            } catch {
                await MainActor.run { answered(error) }
            }
        })
    }


    private func derive(from state: Snapshot?) {
        let shownTransport = state?.transport ?? .stopped
        let next = state.flatMap(Self.askedNext(in:))

        if transport != shownTransport {
            transport = shownTransport
            features.tapHoldersChanged()
            if shownTransport == .playing { features.wakeScrobbling() }
        }
        let shownShuffle = state?.shuffle ?? false
        let shownRepeat = RepeatMode(engineValue: state?.repeat ?? 0)
        if shuffled != shownShuffle { shuffled = shownShuffle }
        if repeatMode != shownRepeat { repeatMode = shownRepeat }
        let shownPace = state.map(Pace.init) ?? .normal
        if pace != shownPace { pace = shownPace }
        if looped != state?.looped { looped = state?.looped }
        if signalPath != state?.signalPath { signalPath = state?.signalPath }
        if sleepTimer != state?.sleep { sleepTimer = state?.sleep }
        let shownMayBeSought = state?.mayBeSought ?? true
        if mayBeSought != shownMayBeSought { mayBeSought = shownMayBeSought }
        if playingTrack != state?.current {
            let anotherSong = playingTrack?.pictureKey != state?.current?.pictureKey
            let anotherPicture = anotherSong || playingTrack?.artRevision != state?.current?.artRevision
            if anotherSong { songChangeSeen = UIApplication.shared.applicationState == .active }
            playingTrack = state?.current
            if anotherPicture, let track = playingTrack { Task { await NowPlayingOpening.prepare(track, features: features) } }
        }
        if loaded != (playingTrack != nil) { loaded = playingTrack != nil }
        if playingNext != next { playingNext = next }
    }

    func prepareNowPlaying() {
        guard let track = playingTrack else { return }
        Task { await NowPlayingOpening.prepare(track, features: features) }
    }

    private static func askedNext(in state: Snapshot) -> Range<Int>? {
        guard let first = state.nextFirst, state.nextCount > 0 else { return nil }
        return Int(first)..<Int(first) + Int(state.nextCount)
    }

    private func findPlayingRow() {
        let found = currentQueueId.flatMap { current in queue.firstIndex { $0.queueId == current } }
        if found != playingQueueRow { playingQueueRow = found }
    }

    func isPlaying(_ id: UInt64) -> Bool {
        if let kept = playingFlags[id] { return kept.on }
        let made = PlayingFlag(keptCurrentId == id)
        playingFlags[id] = made
        return made.on
    }

    func isFavourite(_ track: Track) -> Bool {
        favouriteFlag(of: track).on
    }

    private func favouriteFlag(of track: Track) -> FavouriteFlag {
        if let kept = favouriteFlags[track.id] { return kept }
        let made = FavouriteFlag(catalogIndex[track.id] != nil ? favouriteIds.contains(track.id) : track.favourite)
        favouriteFlags[track.id] = made
        return made
    }

    private func flagFavourites(_ moved: Set<UInt64>) {
        for id in moved {
            guard let flag = favouriteFlags[id], catalogIndex[id] != nil else { continue }
            let on = favouriteIds.contains(id)
            if flag.on != on { flag.on = on }
        }
    }

    func track(_ id: UInt64) -> Track? {
        if let at = catalogIndex[id] { return allTracks[at] }
        if let playingTrack, playingTrack.id == id { return playingTrack }
        return queue.first { $0.id == id }
            ?? features.playlistRows.first { $0.id == id }
            ?? features.statistics?.topTracks.first { $0.id == id }
    }

    private func adopt(_ catalog: CatalogShown) {
        catalogEpoch += 1
        catalogIndex = catalog.index
        allTracks = catalog.rows
        if catalogCount != catalog.rows.count { catalogCount = catalog.rows.count }
        favouriteIds = catalog.favouriteIds
        if favouriteFlags.count > catalog.index.count {
            favouriteFlags = favouriteFlags.filter { catalog.index[$0.key] != nil }
        }
        if playingFlags.count > catalog.index.count {
            playingFlags = playingFlags.filter { catalog.index[$0.key] != nil || $0.key == keptCurrentId }
        }
        flagFavourites(catalog.flagsMoved)
        if let favourites = catalog.favourites { favouriteTracks = favourites }
        features.rereadVariants()
    }

    private func keepFavourite(_ track: Track, at place: Int) {
        favouriteFlags[track.id]?.on = track.favourite
        guard track.favourite else {
            favouriteIds.remove(track.id)
            if let at = favouriteTracks.firstIndex(where: { $0.id == track.id }) { favouriteTracks.remove(at: at) }
            return
        }
        favouriteIds.insert(track.id)
        var low = 0
        var high = favouriteTracks.count
        while low < high {
            let middle = (low + high) / 2
            if (catalogIndex[favouriteTracks[middle].id] ?? 0) < place { low = middle + 1 } else { high = middle }
        }
        favouriteTracks.insert(track, at: low)
    }

    func play(_ rows: [Track], at index: Int, shuffle: Bool = false) {
        guard !rows.isEmpty else { return }
        let ids = rows.map(\.id)
        let start = UInt32(min(max(index, 0), rows.count - 1))

        let session = nowPlaying.activation(loading: rows[Int(start)])
        steer(.loading) { native in
            try native.load(ids: ids, startAt: start, autoplay: false)
            try native.setShuffle(shuffled: shuffle)
            try session.held(for: native)
            try native.play()
        }
    }

    func play(_ rows: [Track], selected: Track) {
        play(rows, at: rows.firstIndex { $0.id == selected.id } ?? 0, shuffle: shuffled)
    }

    func shuffle(_ rows: [Track]) {
        play(rows, at: Int.random(in: 0..<max(rows.count, 1)), shuffle: true)
    }

    func shuffleEntireLibrary(from native: MobilePlayer) async throws -> Bool {
        let everything = defaultTrackFilter()
        let tracks = try await Work.aside {
            try Self.everyPage { try native.filteredTracks(filter: everything, offset: $0, limit: Self.page) }
        }
        guard !tracks.isEmpty, !erasing else { return false }
        shuffle(tracks)
        return true
    }

    func playServed(_ uris: [String], at index: Int, shuffle: Bool = false) {
        guard !uris.isEmpty else { return }
        let start = UInt32(min(max(index, 0), uris.count - 1))

        let session = nowPlaying.activation()
        steer(.loading) { native in
            try native.loadServed(uris: uris, startAt: start, autoplay: false)
            try native.setShuffle(shuffled: shuffle)
            try session.held(for: native)
            try native.play()
        }
    }

    func playStation(_ station: String, songs: [String], at index: Int = 0) {
        guard !songs.isEmpty else { return }
        let start = UInt32(min(max(index, 0), songs.count - 1))

        let session = nowPlaying.activation()
        steer(.loading) { native in
            try session.held(for: native)
            try native.playStation(station: station, songs: songs, startAt: start)
        }
    }

    func startStation(from uri: String) {
        let session = nowPlaying.activation()
        Task {
            do {
                let station = try await features.serverAnswer { native in
                    try session.held(for: native)
                    return try native.startStationFrom(uri: uri)
                }
                nudgePoll()
                notice(said("radio.started", station.name))
            } catch {
                report(error)
            }
        }
    }

    func exploreDownload(for uri: String) async -> ExploreSong? {
        (try? await features.serverAnswer { $0.exploreDownloadFor(uri: uri) }) ?? nil
    }

    func mixSuggestionsIntoQueue() async {
        let zone = TimeZone.current
        let identifier = zone.identifier
        let offset = Int32(zone.secondsFromGMT())
        _ = try? await features.serverAnswer {
            try $0.mixSuggestionsIntoQueue(timeZone: identifier, utcOffsetSeconds: offset)
        }
    }

    func shuffleServed(_ uris: [String]) {
        playServed(uris, at: Int.random(in: 0..<max(uris.count, 1)), shuffle: true)
    }

    func playServedNext(_ uris: [String]) {
        guard !uris.isEmpty else { return }
        editQueue(said("queue.playing-next", uris.count)) {
            try $0.playServedNext(uris: uris)
        }
    }

    func addServedToQueue(_ uris: [String]) {
        guard !uris.isEmpty else { return }
        editQueue(said("queue.added", uris.count)) {
            try $0.addServedToQueue(uris: uris)
        }
    }

    func jump(to row: Track) {
        guard let index = queue.firstIndex(where: { $0.queueId == row.queueId }) else { return }
        let session = nowPlaying.activation(loading: row)
        steer(.loading) { native in
            try native.jumpTo(index: UInt32(index))
            try session.held(for: native)
            try native.play()
        }
    }

    func toggle() {
        switch transport {
        case .playing, .loading:
            pause()
        case .paused, .stopped:
            playShown()
        }
    }

    func resume() {
        guard transport != .playing, transport != .loading else { return }
        playShown()
    }

    private func playShown() {
        let session = nowPlaying.activation()
        steer(.playing) { native in
            try session.held(for: native)
            try native.play()
        }
    }

    func pause() {
        guard transport == .playing || transport == .loading else { return }
        nowPlaying.listenerPaused()
        steer(.paused) { try $0.pause() }
    }

    func stop() {
        nowPlaying.listenerPaused()
        steer(.stopped) { try $0.stop() }
    }

    func pauseSoundingZones(then paused: @escaping @MainActor @Sendable ([UInt32]) -> Void = { _ in }) {
        nudgePoll()
        request({ try $0.pauseSoundingZones() }, then: paused)
    }

    func playZones(_ zones: [UInt32]) {
        guard !zones.isEmpty else { return }
        request { try $0.playZones(zones: zones) }
    }

    func next() {
        steerSong(by: 1) { try $0.next() }
    }

    func previous() {
        guard
            !Steering.previousRestarts(
                positionMs: clock.live.positionMs,
                durationMs: clock.live.durationMs,
                restarting: preferences?.previousRestarts ?? true
            )
        else {
            steer({ $0.song = nil; $0.restarted = true }) { try $0.previous() }
            return
        }
        steerSong(by: -1) { try $0.previous() }
    }

    private func steerSong(by step: Int, _ action: @escaping @Sendable (MobilePlayer) throws -> Void) {
        guard let song = neighbour(step) else {
            request(action)
            return
        }
        steer({ $0.song = song; $0.restarted = false }, action)
    }

    private func neighbour(_ step: Int) -> SteeredSong? {
        Steering.neighbour(of: playingQueueRow, step: step, in: queue, repeating: repeatMode != .off)
    }

    func seek(to position: UInt64) {
        guard snapshot?.mayBeSought != false else { return }
        request { try $0.seek(positionMs: position) }
    }

    func setShuffle(_ shuffled: Bool) {
        steer({ $0.shuffle = shuffled }) { try $0.setShuffle(shuffled: shuffled) }
    }

    func setRepeat(_ mode: RepeatMode) {
        let value = mode.engineValue
        steer({ $0.repeatMode = value }) { try $0.setRepeat(repeat: value) }
    }

    private func steer(_ expected: Transport, _ action: @escaping @Sendable (MobilePlayer) throws -> Void) {
        steer({ $0.transport = expected }, action)
    }

    private func steer(_ change: (inout Steered) -> Void, _ action: @escaping @Sendable (MobilePlayer) throws -> Void) {
        steering.ask()
        nudgePoll()
        change(&steered)
        if let shown = snapshot.map(withLiveClock) {
            let expected = steered.applied(to: shown)
            if expected != shown { showSteered(expected) }
        }
        attempt(action) { [self] failure in
            steering.answer()
            if let failure { report(failure) }
        }
    }

    private func withLiveClock(_ state: Snapshot) -> Snapshot {
        var live = state
        live.positionMs = clock.live.positionMs
        live.durationMs = clock.live.durationMs
        live.sleepRemainingMs = clock.live.sleepRemainingMs
        live.outputRate = clock.live.outputRate
        live.underruns = clock.live.underruns
        live.overs = clock.live.overs
        return live
    }

    private func showSteered(_ expected: Snapshot) {
        snapshot = expected
        clock.follow(expected, drawn: features.foreground)
        if currentId != expected.current?.id {
            currentId = expected.current?.id
            shownFailure = nil
        }
        if currentQueueId != expected.current?.queueId { currentQueueId = expected.current?.queueId }
        nowPlaying.update(expected)
    }

    func playNext(_ rows: [Track]) {
        if rows.allSatisfy(\.isServed) { return playServedNext(rows.map(\.uri)) }
        let ids = rows.map(\.id)
        guard !ids.isEmpty else { return }
        editQueue(said("queue.playing-next", rows.count)) {
            try $0.playNext(ids: ids)
        }
    }

    func addToQueue(_ rows: [Track]) {
        if rows.allSatisfy(\.isServed) { return addServedToQueue(rows.map(\.uri)) }
        let ids = rows.map(\.id)
        guard !ids.isEmpty else { return }
        editQueue(said("queue.added", rows.count)) {
            try $0.addToQueue(ids: ids)
        }
    }

    func removeFromQueue(_ row: Track) {
        guard let queueId = row.queueId else { return }
        if !row.isServed, let at = queue.firstIndex(where: { $0.queueId == queueId }) {
            removedFromQueue = RemovedQueueRow(trackId: row.id, at: UInt32(at))
        }
        editShownQueue { $0.removeAll { $0.queueId == queueId } }
        if row.isServed {
            editQueue(said("queue.removed")) { try $0.removeFromQueue(queueId: queueId) }
            return
        }
        editQueue { try $0.removeFromQueue(queueId: queueId) } offering: {
            self.show(said("queue.removed"), as: .notice, offering: .restoreQueueRow)
        }
    }

    private func restoreQueueRow() {
        guard let removed = removedFromQueue else { return }
        removedFromQueue = nil
        dismissStatus()
        editQueue(said("queue.restored")) { try $0.insertInQueue(ids: [removed.trackId], at: removed.at) }
    }

    func moveInQueue(from: Int, to: Int) {
        guard queue.indices.contains(from), (0...queue.count).contains(to), to != from, to != from + 1 else { return }
        editShownQueue { $0.move(fromOffsets: IndexSet(integer: from), toOffset: to) }
        editQueue { try $0.moveInQueue(from: UInt32(from), to: UInt32(to)) }
    }

    func clearQueue() {
        let playing = currentQueueId
        queue = queue.filter { playing != nil && $0.queueId == playing }
        editQueue { try $0.clearQueue() }
    }

    func rereadQueue() async {
        guard let native = try? await player() else { return }
        let shown = queue
        do {
            let rows = try await Work.onScreen {
                let read = try native.queue()
                return Library.sameRows(read, shown) ? nil : read
            }
            if queueSettling.settled, let rows { queue = rows }
        } catch {
            report(error)
        }
    }

    private func editQueue(
        _ done: String? = nil,
        _ action: @escaping @Sendable (MobilePlayer) throws -> Void,
        offering: (@MainActor () -> Void)? = nil
    ) {
        queueSettling.ask()
        attempt(action) { [self] failure in
            queueSettling.answer()
            if let failure {
                report(failure)
                Task { await rereadQueue() }
            } else if let done {
                notice(done)
            } else {
                offering?()
            }
            nudgePoll()
        }
    }

    func setFavourite(_ track: Track, _ favourite: Bool) {
        let id = track.id
        favouriteSerial += 1
        let serial = favouriteSerial

        markFavourite(id, favourite)
        favouriteWrites[id] = FavouriteWrite(value: favourite, serial: serial, answeredAfter: nil)
        attempt({ native in try native.favourite(id: id, favourite: favourite) }) { [self] failure in
            guard favouriteWrites[id]?.serial == serial else { return }
            guard let failure else {
                favouriteWrites[id]?.answeredAfter = catalogRequest
                features.wakeScrobbling()
                return
            }
            favouriteWrites[id] = nil
            markFavourite(id, !favourite)
            show(
                favourite ? said("favourites.add.failed", explained(failure)) : said("favourites.remove.failed", explained(failure)),
                as: .failure
            )
        }
    }

    func areFavourites(_ ids: Set<UInt64>) -> Bool {
        !ids.isEmpty && ids.isSubset(of: favouriteIds)
    }

    func setFavourites(_ rows: [Track], _ favourite: Bool) {
        let moving = rows.filter { catalogIndex[$0.id] != nil && favouriteIds.contains($0.id) != favourite }
        guard !moving.isEmpty else { return }

        let ids = moving.map(\.id)
        favouriteSerial += 1
        let serial = favouriteSerial

        markFavourites(Set(ids), favourite)
        for id in ids {
            favouriteWrites[id] = FavouriteWrite(value: favourite, serial: serial, answeredAfter: nil)
        }
        sendFavourites(ids[...], favourite, serial: serial)
    }

    private func sendFavourites(_ ids: ArraySlice<UInt64>, _ favourite: Bool, serial: Int) {
        var rest = ids
        var chunk: [UInt64] = []
        while chunk.isEmpty, !rest.isEmpty {
            chunk = rest.prefix(Self.favouritesSentTogether).filter { favouriteWrites[$0]?.serial == serial }
            rest = rest.dropFirst(Self.favouritesSentTogether)
        }
        guard !chunk.isEmpty else { return }

        let sent = chunk
        let unsent = rest
        attempt({ native in
            for id in sent { try native.favourite(id: id, favourite: favourite) }
        }) { [self] failure in
            let answered = sent.filter { favouriteWrites[$0]?.serial == serial }
            guard let failure else {
                for id in answered { favouriteWrites[id]?.answeredAfter = catalogRequest }
                sendFavourites(unsent, favourite, serial: serial)
                return
            }
            let refused = Set(answered).union(unsent.filter { favouriteWrites[$0]?.serial == serial })
            for id in refused { favouriteWrites[id] = nil }
            markFavourites(refused, !favourite)
            show(
                favourite ? said("favourites.add.failed", explained(failure)) : said("favourites.remove.failed", explained(failure)),
                as: .failure
            )
            Task { await refresh() }
        }
    }

    private func markFavourites(_ ids: Set<UInt64>, _ favourite: Bool) {
        if favourite { favouriteIds.formUnion(ids) } else { favouriteIds.subtract(ids) }
        for id in ids {
            if let flag = favouriteFlags[id], flag.on != favourite { flag.on = favourite }
        }
        if favourite {
            let held = favouriteTracks.compactMap { catalogIndex[$0.id] }
            let places = Set(held).union(ids.compactMap { catalogIndex[$0] }).sorted()
            favouriteTracks = places.map { place in
                var row = allTracks[place]
                row.favourite = true
                return row
            }
        } else {
            favouriteTracks.removeAll { ids.contains($0.id) }
        }
        if filter.favourites, !favourite {
            let gone = keptTracks.lazy.filter { ids.contains($0.id) }.reduce(UInt64(0)) { $0 + $1.durationMs }
            withMutation(keyPath: \.tracks) { keptTracks.removeAll { ids.contains($0.id) } }
            syncHasTracks()
            tracksLengthMs -= min(gone, tracksLengthMs)
        }
        if let inspected = features.inspector?.track.id, ids.contains(inspected) { features.inspector?.track.favourite = favourite }
        guard let playing = snapshot?.current?.id, ids.contains(playing) else { return }
        snapshot?.current?.favourite = favourite
        nowPlaying.favouriteChanged()
    }

    private func markFavourite(_ id: UInt64, _ favourite: Bool) {
        func marked(_ rows: [Track]) -> [Track]? {
            guard rows.contains(where: { $0.id == id && $0.favourite != favourite }) else { return nil }
            return rows.map { row in
                var row = row
                if row.id == id { row.favourite = favourite }
                return row
            }
        }

        if let at = catalogIndex[id], favouriteIds.contains(id) != favourite {
            var marked = allTracks[at]
            marked.favourite = favourite
            keepFavourite(marked, at: at)
        }
        if let flag = favouriteFlags[id], flag.on != favourite { flag.on = favourite }
        if filter.favourites, !favourite, let at = keptTracks.firstIndex(where: { $0.id == id }) {
            let lengthMs = keptTracks[at].durationMs
            withMutation(keyPath: \.tracks) { _ = keptTracks.remove(at: at) }
            syncHasTracks()
            tracksLengthMs -= min(lengthMs, tracksLengthMs)
        }
        let outsideTheCatalog = catalogIndex[id] == nil
        if outsideTheCatalog, let rows = marked(queue) { queue = rows }
        if outsideTheCatalog, let rows = marked(features.playlistRows) { features.playlistRows = rows }
        if outsideTheCatalog, let top = features.statistics?.topTracks, let rows = marked(top) { features.statistics?.topTracks = rows }
        if features.inspector?.track.id == id { features.inspector?.track.favourite = favourite }
        guard snapshot?.current?.id == id else { return }
        snapshot?.current?.favourite = favourite
        nowPlaying.favouriteChanged()
    }

    func setSpeed(_ rate: Double) {
        request { try $0.setSpeed(rate: rate) }
    }

    func setPitchFollowsSpeed(_ follows: Bool) {
        request { try $0.setPitchFollowsSpeed(follows: follows) }
    }

    func loopFromHere() {
        request { try $0.setLoopStart(atMs: nil) }
    }

    func loopToHere() {
        request { try $0.setLoopEnd(atMs: nil) }
    }

    func nudgeLoop(_ side: LoopSide, _ nudge: LoopNudge) {
        request { try $0.nudgeLoop(side: side, nudge: nudge) }
    }

    func clearLoop() {
        request { try $0.clearLoop() }
    }

    func bookmarks(of track: UInt64, then: @escaping @MainActor @Sendable ([Bookmark]) -> Void) {
        request({ try $0.bookmarksOf(track: track) }, then: then)
    }

    func bookmarkHere(then: @escaping @MainActor @Sendable () -> Void) {
        request({ try $0.bookmarkHere() }, then: { _ in then() })
    }

    func renameBookmark(_ id: UInt64, to name: String?, then: @escaping @MainActor @Sendable () -> Void) {
        request({ try $0.renameBookmark(id: id, name: name) }, then: { _ in then() })
    }

    func forgetBookmark(_ id: UInt64, then: @escaping @MainActor @Sendable () -> Void) {
        request({ try $0.forgetBookmark(id: id) }, then: { _ in then() })
    }

    func jumpTo(_ bookmark: Bookmark) {
        let id = bookmark.id
        request { _ = try $0.jumpToBookmark(id: id) }
    }

    func setVolume(_ level: Float) {
        volume = level
        guard !volumeSending else {
            volumeOwed = level
            return
        }
        send(volume: level)
    }

    private func send(volume level: Float) {
        volumeSending = true
        attempt({ try $0.setVolume(volume: level) }) { [self] failure in
            volumeSending = false
            if let failure { report(failure) }
            if let owed = volumeOwed {
                volumeOwed = nil
                send(volume: owed)
            }
        }
    }

    private var balanceHold = BalanceHold()

    func updatePreferences(_ change: @escaping @Sendable (PlaybackPreferences) -> PlaybackPreferences) {
        balanceHold.clear()
        let store = preferencesStore
        let route = route
        request({ native in
            let next = change(native.playbackPreferences())
            try native.configurePlayback(preferences: next)
            if try native.keepInOutputSetup(route: route?.id, preferences: next, roomCorrection: nil) {
                store.write(standardBesideASetup(changed: next, standard: store.read(for: route)), for: route)
            } else {
                store.write(next, for: route)
            }
            return next
        }) { [self] next in preferences = next }
    }

    func previewBalance(_ balance: Int8) {
        balanceHold.preview(balance)
        request({ native in
            var next = native.playbackPreferences()
            guard next.balance != balance else { return nil as PlaybackPreferences? }
            next.balance = balance
            try native.configurePlayback(preferences: next)
            return next
        }) { [self] next in
            if let next { preferences = next }
        }
    }

    func commitBalance(_ balance: Int8) {
        updatePreferences {
            var next = $0
            next.balance = balance
            return next
        }
    }

    private func keepHeldBalance() {
        guard let held = balanceHold.take() else { return }
        let store = preferencesStore
        let previousRoute = route
        request({ native in
            var next = native.playbackPreferences()
            next.balance = held
            try native.configurePlayback(preferences: next)
            if try native.keepInOutputSetup(route: previousRoute?.id, preferences: next, roomCorrection: nil) {
                store.write(standardBesideASetup(changed: next, standard: store.read(for: previousRoute)), for: previousRoute)
            } else {
                store.write(next, for: previousRoute)
            }
        }) { _ in }
    }

    nonisolated static func setups(of route: OutputRoute?, in native: MobilePlayer) throws -> OutputSetupsHeld {
        guard let route else { return OutputSetupsHeld(names: [], chosen: nil) }
        return try native.outputSetups(route: route.id)
    }

    nonisolated static func roomKeptInSetup(_ on: Bool, by native: MobilePlayer, on route: OutputRoute?) throws -> Bool {
        try native.keepInOutputSetup(route: route?.id, preferences: native.playbackPreferences(), roomCorrection: on)
    }

    func saveOutputSetup(_ name: String, roomCorrection: Bool) {
        changeSetups { native, route in
            try native.saveOutputSetup(route: route.id, name: name, roomCorrection: roomCorrection)
        }
    }

    func renameOutputSetup(_ from: String, to: String) {
        changeSetups { native, route in try native.renameOutputSetup(route: route.id, from: from, to: to) }
    }

    func forgetOutputSetup(_ name: String) {
        changeSetups { native, route in try native.forgetOutputSetup(route: route.id, name: name) }
    }

    func chooseOutputSetup(_ name: String?) {
        changeSetups { native, route in try native.chooseOutputSetup(route: route.id, name: name) }
    }

    private func changeSetups(_ change: @escaping @Sendable (MobilePlayer, OutputRoute) throws -> OutputSetupsHeld) {
        guard let route else { return }
        keepHeldBalance()
        request({ native in try change(native, route) }) { [self] setups in
            outputSetups = setups
            followRoute()
        }
    }

    var equaliserBound: Bool {
        guard let route else { return false }
        return boundRoutes.contains { $0.id == route.id }
    }

    func outputRouteChanged(_ now: OutputRoute?) {
        guard now != route else { return }
        keepHeldBalance()
        route = now
        followRoute()
    }

    func bindEqualiser(_ bound: Bool) {
        guard let route else { return }
        if !bound { keepHeldBalance() }
        let store = preferencesStore
        let curve = preferences?.equaliser ?? .flat
        request({ _ in
            if bound {
                store.bind(route, to: curve)
            } else {
                store.unbind(route)
            }
            return store.boundRoutes()
        }) { [self] routes in
            boundRoutes = routes
            if !bound { followRoute() }
        }
    }

    func forgetEqualiser(for forgotten: OutputRoute) {
        if forgotten.id == route?.id { keepHeldBalance() }
        let store = preferencesStore
        request({ _ -> (EqualiserCurve?, [OutputRoute]) in
            let kept = store.isBound(forgotten) ? store.read(for: forgotten).equaliser : nil
            store.unbind(forgotten)
            return (kept, store.boundRoutes())
        }) { [self] read in
            let (kept, routes) = read
            boundRoutes = routes
            if forgotten.id == route?.id { followRoute() }
            guard let kept else { return }
            forgottenEqualiser = ForgottenEqualiser(route: forgotten, curve: kept)
            show(said("equaliser.route.forgotten", forgotten.name), as: .notice, offering: .restoreEqualiser)
        }
    }

    private func restoreEqualiser() {
        guard let forgotten = forgottenEqualiser else { return }
        forgottenEqualiser = nil
        dismissStatus()
        let store = preferencesStore
        Task { [weak self] in
            let routes = try? await Work.inOrder { () -> [OutputRoute] in
                store.bind(forgotten.route, to: forgotten.curve)
                return store.boundRoutes()
            }
            guard let self, let routes else { return }
            boundRoutes = routes
            if forgotten.route.id == route?.id { followRoute() }
            notice(said("equaliser.route.restored", forgotten.route.name))
        }
    }

    private func followRoute() {
        guard native != nil else { return }
        let store = preferencesStore
        let chosen = route
        request({ native in
            let worn = try native.wornOutputSetup(route: chosen?.id, standard: store.read(for: chosen))
            let setups = try Self.setups(of: chosen, in: native)
            guard worn.preferences != native.playbackPreferences() else { return (nil as PlaybackPreferences?, worn, setups) }
            try native.configurePlayback(preferences: worn.preferences)
            return (worn.preferences, worn, setups)
        }) { [self] read in
            let (next, worn, setups) = read
            if let next { preferences = next }
            outputSetups = setups
            if roomWorn != worn.roomCorrection {
                roomWorn = worn.roomCorrection
                features.room.wear(worn.roomCorrection)
            }
        }
    }

    private func showScan() {
        let shown = scanning && (scanTold || scanned > 0)
        if scanShown != shown { scanShown = shown }
    }

    var catalogEmpty: Bool { catalogRead && catalogCount == 0 && !scanning }
    var filtering: Bool { filter != Self.everything }

    func artworkTrack(_ id: UInt64) -> Track? {
        _ = catalogEpoch
        guard let at = catalogIndex[id] else { return nil }
        return keptAllTracks[at]
    }

    func setFilter(_ value: TrackFilter) {
        filter = value
        librarySearch.text = ""
        reload(fresh: true)
    }

    func refresh() async {
        if let refreshing {
            refreshOwed = true
            await refreshing.value
            return
        }
        let reading = Task {
            repeat {
                refreshOwed = false
                await readCatalog()
            } while refreshOwed
            refreshing = nil
        }
        refreshing = reading
        await reading.value
    }

    private func readCatalog() async {
        guard let native = try? await player() else { return }
        catalogRequest += 1
        let request = catalogRequest
        let everything = Self.everything

        reloadCollections()
        if filtering { reload(searching: false) }

        do {
            let first = try await Work.onScreen { try native.filteredTracks(filter: everything, offset: 0, limit: Library.page) }
            guard request == catalogRequest else { return }
            if !catalogRead || first.count < Library.page {
                await publishCatalog(first, request: request)
            }
            guard first.count == Library.page else {
                caughtUpWithCatalog()
                return
            }

            let whole = try await Work.onScreen { try Library.steadily(native, everything) }
            guard request == catalogRequest else { return }
            await publishCatalog(whole, request: request)
            caughtUpWithCatalog()
        } catch {
            report(error)
            resumeCatalogWaiters()
        }
    }

    private func caughtUpWithCatalog() {
        catalogWhole = true
        resumeCatalogWaiters()
    }

    private func resumeCatalogWaiters() {
        let waiting = catalogWaiting
        catalogWaiting.removeAll()
        waiting.forEach { $0.resume() }
    }

    @discardableResult
    func wholeCatalog() async -> Bool {
        guard !catalogWhole else { return true }
        await withCheckedContinuation { catalogWaiting.append($0) }
        return catalogWhole
    }

    func gone(among destinations: [Destination]) async -> Set<Destination> {
        guard let native = try? await player(), await wholeCatalog() else { return [] }
        var gone: Set<Destination> = []
        var asked: [Destination] = []
        for destination in destinations {
            switch destination {
            case .songLyrics(let id?), .songAnalysis(let id?), .songDetails(let id):
                if track(id) == nil { gone.insert(destination) }
            case .album, .artist, .playlist:
                asked.append(destination)
            default:
                break
            }
        }
        let looked = asked
        let missing = (try? await Work.aside { try looked.filter { try !Library.resolves($0, in: native) } }) ?? []
        return gone.union(missing)
    }

    nonisolated private static func resolves(_ destination: Destination, in native: MobilePlayer) throws -> Bool {
        switch destination {
        case .album(let key): try native.album(key: key) != nil
        case .artist(let name): try !native.artistTracks(name: name).isEmpty
        case .playlist(let id): try native.playlists().contains { $0.id == id }
        default: true
        }
    }

    private func publishCatalog(_ read: [Track], request: Int) async {
        let asked = catalogChanges(read, request: request)
        let writes = favouriteWrites

        guard var changes = try? await Work.onScreen(asked), request == catalogRequest else { return }
        if favouriteWrites != writes {
            guard let again = try? await Work.onScreen(catalogChanges(read, request: request)), request == catalogRequest else { return }
            changes = again
        }
        if let catalog = changes.catalog {
            adopt(catalog)
            refreshSearches()
        }
        catalogRead = true
        guard !filtering else { return }

        queryRequest += 1
        if let listed = changes.listed {
            tracks = listed
            tracksLengthMs = changes.listedLengthMs
        }
        tracksRead = true
    }

    private func catalogChanges(_ read: [Track], request: Int) -> @Sendable () -> CatalogChanges {
        favouriteWrites = favouriteWrites.filter { ($0.value.answeredAfter ?? .max) >= request }
        let writes = favouriteWrites.mapValues(\.value)
        let before = CatalogBefore(rows: allTracks, index: catalogIndex, favourites: favouriteTracks, favouriteIds: favouriteIds)
        let listed = filtering ? nil : tracks
        return { CatalogChanges(read, writes: writes, before: before, listed: listed) }
    }

    private func refreshSearches() {
        librarySearch.refresh()
        tabSearch.refresh()
    }

    func reload(fresh: Bool = false, searching: Bool = true) {
        if searching { refreshSearches() }
        guard fresh || filtering else { return }

        queryRequest += 1
        let request = queryRequest
        let query = filter
        Task {
            guard let native = try? await player() else { return }
            do {
                let shown = tracks
                let (first, firstListed) = try await Work.onScreen {
                    let first = try native.filteredTracks(filter: query, offset: 0, limit: Library.page)
                    return (first, SongsListed(first, shown: shown))
                }
                guard request == queryRequest else { return }
                if fresh || !tracksRead || first.count < Library.page {
                    if let firstListed { list(firstListed) }
                    tracksRead = true
                }
                guard first.count == Library.page else { return }

                let listedBefore = tracks
                let whole = try await Work.onScreen {
                    SongsListed(try Library.steadily(native, query), shown: listedBefore)
                }
                guard request == queryRequest else { return }
                if let whole { list(whole) }
            } catch {
                report(error)
            }
        }
    }

    private func list(_ listed: SongsListed) {
        tracks = listed.rows
        tracksLengthMs = listed.lengthMs
    }

    nonisolated static func length(of rows: [Track]) -> UInt64 {
        rows.reduce(UInt64(0)) { $0 + $1.durationMs }
    }

    func reloadCollections() {
        collectionRequest += 1
        let request = collectionRequest
        let albumOrder = albumOrder
        let artistOrder = artistOrder

        let shown = CollectionsListed(albums: albums, artists: artists, albumRuns: albumRuns, artistRuns: artistRuns)

        Task {
            guard let native = try? await player() else { return }
            do {
                let changed = try await Work.onScreen { () -> CollectionsListed? in
                    let albums = try native.albums(order: albumOrder)
                    let artists = try native.artists(order: artistOrder)
                    let listed = CollectionsListed(
                        albums: albums,
                        artists: artists,
                        albumRuns: Library.runs(of: albums, in: albumOrder),
                        artistRuns: Library.runs(of: artists, in: artistOrder)
                    )
                    return listed == shown ? nil : listed
                }
                guard request == collectionRequest else { return }
                if !collectionsRead { collectionsRead = true }
                if collectionsUnread != nil { collectionsUnread = nil }
                if let listed = changed { showCollections(listed) }
            } catch {
                guard request == collectionRequest else { return }
                let told = explained(error)
                if collectionsUnread != told { collectionsUnread = told }
                report(error)
            }
        }
    }

    private func editShownQueue(_ edit: (inout [Track]) -> Void) {
        let before = keptQueue.count
        withMutation(keyPath: \.queue) { edit(&keptQueue) }
        queueMoved(from: before)
    }

    private func queueMoved(from rowsBefore: Int) {
        findPlayingRow()
        if keptQueue.count != rowsBefore { nowPlaying.queueChanged() }
        let shape = QueueShape(count: keptQueue.count)
        if queueShape != shape { queueShape = shape }
    }

    private func showCollections(_ listed: CollectionsListed) {
        albums = listed.albums
        artists = listed.artists
        albumRuns = listed.albumRuns
        artistRuns = listed.artistRuns
        collectionGeneration += 1
    }

    nonisolated private static func steadily(_ native: MobilePlayer, _ filter: TrackFilter) throws -> [Track] {
        try Paging.pinned(pageRows: Int(Library.page), key: \.id) { offset, pinned in
            let read = try native.filteredPage(filter: filter, offset: offset, limit: Library.page, pinned: pinned)
            return (read.tracks, read.revision)
        }
    }

    nonisolated static func everyPage(_ page: (UInt32) throws -> [Track]) rethrows -> [Track] {
        var found: [Track] = []
        while true {
            let read = try page(UInt32(found.count))
            found += read
            if read.count < Library.page { return found }
        }
    }

    nonisolated private static func runs(of albums: [AlbumHit], in order: CollectionOrder) -> [LetterRun] {
        switch order {
        case .alphabetical: LetterRun.runs(of: albums, named: \.title)
        case .artist: LetterRun.runs(of: albums, named: \.artist)
        case .year, .added, .plays: []
        }
    }

    nonisolated private static func runs(of artists: [ArtistHit], in order: CollectionOrder) -> [LetterRun] {
        switch order {
        case .alphabetical, .artist: LetterRun.runs(of: artists, named: \.name)
        case .year, .added, .plays: []
        }
    }

    func chose(_ folder: Result<URL, any Swift.Error>) {
        switch folder {
        case .success(let url): addFolder(url)
        case .failure(let failure): report(failure)
        }
    }

    func addFolder(_ url: URL) {
        let folders = folders
        Task { [weak self] in
            do {
                let id = try await Work.aside { try folders.add(url) }
                await self?.remeasureFolders()
                self?.scan(id)
            } catch {
                self?.report(error)
            }
        }
    }

    func removeFolder(_ folder: MusicFolder) {
        queuedScans.removeAll { $0.folder == folder.id }
        if scanningFolder == folder.id { scanStopped = true }
        let folders = folders
        Task { [weak self] in
            do {
                try await Work.aside { try folders.remove(folder.id) }
                await self?.remeasureFolders()
                await self?.hideSongs(under: folder.id)
            } catch {
                self?.report(error)
            }
        }
    }

    func remeasureFolders() async {
        let folders = folders
        if let measured = try? await Work.aside({ folders.folders() }) { folderList = measured }
    }

    private func hideSongs(under folder: String) async {
        guard let native = try? await player() else { return }
        let prefix = "\(Folders.scheme)://\(folder)/"
        let changed: MissingSongs
        do {
            changed = try await Work.aside { try native.hideSongsUnder(prefix: prefix) }
        } catch {
            report(error)
            return
        }
        if changed.leftTheQueue > 0 { await rereadQueue() }
        if changed.hidden > 0 {
            await refresh()
            await features.reloadOpenPlaylist()
        }
    }

    func rescan() {
        Task { [weak self] in
            await self?.remeasureFolders()
            guard let self else { return }
            for folder in folderList where folder.readable {
                scan(folder.id)
            }
        }
    }

    func stopScanning() {
        queuedScans.removeAll()
        owedRescan = nil
        guard let scanningFolder else { return }
        scanStopped = true
        folders.stopScanning(scanningFolder)
    }

    func scan(_ id: String) {
        guard staged == nil else { return }
        guard !queuedScans.contains(QueuedScan(folder: id, asked: true)), scanningFolder != id || !scanTold else { return }
        if let unasked = queuedScans.firstIndex(of: QueuedScan(folder: id, asked: false)) {
            queuedScans[unasked] = QueuedScan(folder: id, asked: true)
            return
        }
        chainScan(QueuedScan(folder: id, asked: true))
    }

    func rescanUnasked(_ scope: RescanScope) {
        guard !erasing, catalogRead, staged == nil else { return }
        guard unaskedRescan == nil else {
            owedRescan = owedRescan.map { $0.joined(with: scope) } ?? scope
            return
        }
        unaskedRescan = Task { [weak self] in
            var next: RescanScope? = scope
            while let scope = next, !Task.isCancelled {
                guard let self else { return }
                await rescanFolders(scope)
                next = owedRescan
                owedRescan = nil
            }
            self?.unaskedRescan = nil
        }
    }

    private func rescanFolders(_ scope: RescanScope) async {
        let roots: [String]
        switch scope {
        case .everything:
            await remeasureFolders()
            roots = folderList.filter(\.readable).map(\.id)
        case .documents:
            roots = [Folders.local]
        }
        for root in roots where !queuedScans.contains(where: { $0.folder == root }) {
            chainScan(QueuedScan(folder: root, asked: false))
        }
        await scanTask?.value
    }

    private func chainScan(_ queued: QueuedScan) {
        queuedScans.append(queued)
        let previous = scanTask
        scanTask = Task { [weak self] in
            await previous?.value
            await self?.walk(queued.folder)
        }
    }

    private func watchDocuments() {
        documentsWatch = DocumentsWatch { [weak self] in
            Task { @MainActor in self?.documentsChanged() }
        }
    }

    private func documentsChanged() {
        guard features.foreground, !erasing else { return }
        documentsSettle?.cancel()
        documentsSettle = Task { [weak self] in
            try? await Task.sleep(for: Self.documentsSettleFor)
            guard !Task.isCancelled else { return }
            self?.rescanUnasked(.documents)
        }
    }

    func afterScans(_ job: @escaping @MainActor () async -> Void) {
        let previous = scanTask
        scanTask = Task {
            await previous?.value
            guard !Task.isCancelled else { return }
            await job()
        }
    }

    func betweenScans<Value: Sendable>(_ job: @escaping @MainActor () async -> Value) async -> Value? {
        await withCheckedContinuation { continuation in
            let previous = scanTask
            scanTask = Task {
                await previous?.value
                guard !Task.isCancelled else {
                    continuation.resume(returning: nil)
                    return
                }
                continuation.resume(returning: await job())
            }
        }
    }

    private func walk(_ id: String) async {
        guard let queued = queuedScans.firstIndex(where: { $0.folder == id }) else { return }
        let asked = queuedScans.remove(at: queued).asked
        guard let native = try? await player() else { return }
        let folders = folders
        let tally = Tally()
        let shown = asked ? nil : allTracks
        let began = Int64(Date().timeIntervalSince1970)

        scanning = true
        scanTold = asked
        scanned = 0
        scanStopped = false
        scanningFolder = id
        defer {
            scanningFolder = nil
            scanning = false
            scanTold = false
        }
        var failure: (any Swift.Error)?
        do {
            try await Work.aside { [weak self] in
                let known = shown.map(KnownDocuments.init)
                let covers = FolderCovers(folders: folders, native: native, tally: tally)
                defer { covers.flush() }
                try folders.scan(id, skipped: { path, reason in tally.skipped(path, reason) }) { document in
                    do {
                        let track = try native.scanDocument(
                            uri: document.uri,
                            name: document.name,
                            size: document.size,
                            modifiedMs: document.modifiedMs
                        )
                        if let known, known.holds(track) { return }
                        if let read = tally.indexed() { Task { @MainActor in self?.reached(read) } }
                        covers.add(track.id, cover: document.cover, named: document.name)
                        if let lyrics = document.lyrics, let bytes = folders.companion(lyrics, sidecar: true) {
                            do {
                                try native.keepSidecarLyrics(id: track.id, bytes: bytes)
                            } catch {
                                tally.lost(.lyrics, document.name, error)
                            }
                        }
                    } catch {
                        tally.failed(document.name, error)
                    }
                }
            }
        } catch {
            failure = error
        }
        if failure == nil, !scanStopped {
            let prefix = folders.prefix(of: id)
            features.fileWhatArrived(in: id) { try $0.songsArrivedUnder(folder: prefix, sinceSeconds: began) }
        }
        guard asked else {
            await settleUnasked(tally, failure: failure)
            return
        }
        await refresh()
        await features.reloadOpenPlaylist()
        if !scanStopped, failure == nil, tally.complete { await forgetMissing() }
        features.scanned()
        await remeasureFolders()
        if let failure {
            report(failure)
        } else {
            notice(scanStopped ? tally.stoppedSummary : tally.summary)
        }
    }

    private func settleUnasked(_ tally: Tally, failure: (any Swift.Error)?) async {
        if tally.count > 0 {
            await refresh()
            await features.reloadOpenPlaylist()
            features.scanned()
        }
        await remeasureFolders()
        if let failure {
            let text = explained(failure)
            if text != unaskedScanFailure { report(failure) }
            unaskedScanFailure = text
            return
        }
        unaskedScanFailure = nil
        if scanStopped {
            notice(tally.stoppedSummary)
        } else if tally.count > 0 {
            noticeUnasked(tally.foundSummary)
        }
    }

    private func reached(_ read: Int) {
        if scanning, read > scanned { scanned = read }
    }

    private static let openedTogether = Duration.milliseconds(250)

    func open(_ url: URL) {
        switch OpenedLink.of(url) {
        case .invitation:
            features.together.arrive(url.absoluteString)
            return
        case .unreadableInvitation:
            notice(TogetherWords.unreadableLink)
            return
        case .pairing:
            features.offerPairing(url.absoluteString)
            return
        case .elsewhere:
            break
        }
        if playlistFileExtensions().contains(url.pathExtension.lowercased()) {
            importPlaylistFile(url)
            return
        }
        opening.append(url)
        openSettle?.cancel()
        openSettle = Task { [weak self] in
            try? await Task.sleep(for: Self.openedTogether)
            guard !Task.isCancelled, let self else { return }
            let batch = opening
            opening = []
            await playOpened(batch)
        }
    }

    private func playOpened(_ urls: [URL]) async {
        let folders = folders
        var playing = false
        var failure: (any Swift.Error)?
        do {
            let native = try await player()
            for url in urls {
                do {
                    let kept = try await Work.aside { try Library.kept(url, in: folders) }
                    let indexed = try await Work.aside { try native.indexDocument(uri: kept.uri, name: kept.name) }
                    if playing {
                        let id = indexed.id
                        editQueue { try $0.addToQueue(ids: [id]) }
                    } else {
                        playing = true
                        play([indexed], at: 0)
                    }
                } catch {
                    failure = error
                }
            }
        } catch {
            failure = error
        }
        if let failure { report(failure) }
        await refresh()
    }

    func importPlaylistFile(_ url: URL) {
        Task {
            do {
                let native = try await player()
                let name = url.lastPathComponent
                let imported = try await Work.aside {
                    let scoped = url.startAccessingSecurityScopedResource()
                    defer { if scoped { url.stopAccessingSecurityScopedResource() } }
                    let file = try FileHandle(forReadingFrom: url)
                    defer { try? file.close() }
                    let bytes = try file.read(upToCount: Library.playlistFileBytesAtMost + 1) ?? Data()
                    return try native.importPlaylistFile(bytes: bytes, fileName: name)
                }
                features.loadPlaylists()
                features.playlistToShow = imported.id
                notice(imported.missing == 0
                    ? said("playlists.imported.all", imported.name, Int(imported.matched))
                    : said("playlists.imported.some", imported.name, Int(imported.matched), Int(imported.matched + imported.missing)))
            } catch {
                report(error)
            }
        }
    }

    nonisolated private static func kept(_ url: URL, in folders: Folders) throws -> (uri: String, name: String) {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        if let uri = folders.granted(url) {
            return (uri, url.lastPathComponent)
        }
        if let copy = folders.localCopy(identicalTo: url) {
            return copy
        }
        let (uri, descriptor) = try folders.fresh(in: Folders.local, named: url.lastPathComponent)
        do {
            let destination = FileHandle(fileDescriptor: descriptor, closeOnDealloc: true)
            let source = try FileHandle(forReadingFrom: url)
            while let chunk = try source.read(upToCount: 1 << 20), !chunk.isEmpty {
                try destination.write(contentsOf: chunk)
            }
        } catch {
            folders.delete(uri)
            throw error
        }
        folders.written(uri)
        let name = (uri as NSString).lastPathComponent.removingPercentEncoding ?? url.lastPathComponent
        return (uri, name)
    }

    @discardableResult
    func forgetMissing() async -> MissingSongs? {
        guard let native = try? await player(), staged == nil else { return nil }
        let prefixes = await folders.refreshed()
            .filter(\.readable)
            .map { "\(Folders.scheme)://\($0.id)/" }
        let changed: MissingSongs
        do {
            changed = try await Work.aside { try native.hideMissingSongs(prefixes: prefixes) }
            hidingFailure = nil
        } catch {
            let text = explained(error)
            if text != hidingFailure { report(error) }
            hidingFailure = text
            return nil
        }
        if changed.leftTheQueue > 0 { await rereadQueue() }
        guard changed.hidden > 0 || changed.restored > 0 || changed.folded > 0 else { return changed }
        await refresh()
        await features.reloadOpenPlaylist()
        if changed.hidden > 0 {
            let fetching = features.syncConfig.map { $0.enabled && ($0.everything || $0.favourites || $0.playlists) } ?? false
            noticeUnasked(fetching ? said("library.hidden-gone.fetching", Int(changed.hidden)) : said("library.hidden-gone", Int(changed.hidden)))
        }
        return changed
    }

    static let unaskedNoticesKey = "unasked-notices"
    static let unaskedNoticeSettings = UserDefaults(suiteName: "library-features") ?? .standard

    func notice(_ message: String) {
        show(message, as: .notice)
    }

    func offer(_ message: String, _ offer: StatusMessage.Offer) {
        show(message, as: .notice, offering: offer)
    }

    func noticeUnasked(_ message: String) {
        guard Self.unaskedNoticeSettings.bool(forKey: Self.unaskedNoticesKey) else { return }
        notice(message)
    }

    func fail(_ explanation: String) {
        show(explanation, as: .failure)
    }

    func report(_ failure: any Swift.Error) {
        guard let refused = failure as? SessionRefused else {
            show(explained(failure), as: .failure)
            return
        }
        nowPlaying.refusedToSound(refused.zone)
        notice(said("playback.session-held"))
    }

    func report(_ failure: any Swift.Error, after done: String) {
        show("\(done); \(explained(failure))", as: .failure)
    }

    func dismissStatus() {
        fading?.cancel()
        status = nil
    }

    func perform(_ offer: StatusMessage.Offer) {
        switch offer {
        case .openCatalog: openAgain()
        case .restoreQueueRow: restoreQueueRow()
        case .restoreEqualiser: restoreEqualiser()
        case .openWrapped(let year):
            dismissStatus()
            features.wrappedReminding.open(year)
        }
    }

    private func show(_ text: String, as kind: StatusMessage.Kind, offering offer: StatusMessage.Offer? = nil) {
        if kind == .notice, status?.kind == .failure { return }
        if kind == .failure, status?.kind == .failure, status?.text == text { return }
        statusSerial += 1
        let shown = StatusMessage(text: text, kind: kind, serial: statusSerial, offer: offer)

        status = shown
        AccessibilityNotification.Announcement(text).post()
        fading?.cancel()
        guard kind == .notice else { return }
        fading = Task { [weak self] in
            try? await Task.sleep(for: Self.noticeLasts)
            guard !Task.isCancelled, let self, status?.serial == shown.serial else { return }
            status = nil
        }
    }

    func save() {
        enqueue.yield(QueuedAction(wakes: false) { native in
            guard let native else { return }
            do {
                try await Work.inOrder { try native.save() }
            } catch {
                await MainActor.run { self.report(error) }
            }
        })
    }

    func eraseEverything() {
        guard !erasing else { return }
        erasing = true
        favouriteFlags.removeAll()
        let documents = folders
        let holding = UIApplication.shared.beginBackgroundTask(withName: said("erasing.background"))
        Task {
            let opened: MobilePlayer
            var songs: [String]
            do {
                opened = try await player()
                songs = try await Work.inOrder { try opened.songUris() }
            } catch {
                erasing = false
                UIApplication.shared.endBackgroundTask(holding)
                report(error)
                return
            }
            polling?.cancel()
            queuedScans.removeAll()
            owedRescan = nil
            unaskedRescan?.cancel()
            documentsSettle?.cancel()
            documentsWatch = nil
            scanTask?.cancel()
            if let scanningFolder {
                scanStopped = true
                documents.stopScanning(scanningFolder)
            }
            _ = try? await Work.aside { opened.partyLeave() }
            await features.stopForErasing()
            let latest = try? await Work.inOrder { try opened.songUris() }
            songs = latest ?? songs
            _ = try? await Work.inOrder { try opened.shutdown() }
            await AppearanceState.shared.resetIcon()
            let erased = songs
            let leftovers = (try? await Work.aside {
                let stuck = erased.filter { !documents.delete($0) }
                var leftovers = Erasure.everything(keeping: stuck.isEmpty ? [] : Folders.kept)
                leftovers.songs = stuck.count
                return leftovers
            }) ?? ErasureLeftovers(files: 1)
            guard !leftovers.isNone else { exit(0) }
            erasedLeaving = leftovers
            UIApplication.shared.endBackgroundTask(holding)
        }
    }
}

enum RepeatMode: CaseIterable {
    case off
    case all
    case one

    init(engineValue: UInt32) {
        switch engineValue {
        case 1: self = .one
        case 2: self = .all
        default: self = .off
        }
    }

    var engineValue: UInt32 {
        switch self {
        case .off: 0
        case .one: 1
        case .all: 2
        }
    }

    var following: RepeatMode {
        switch self {
        case .off: .all
        case .all: .one
        case .one: .off
        }
    }

    var symbol: String {
        self == .one ? "repeat.1" : "repeat"
    }

    var spoken: String {
        switch self {
        case .off: said("player.repeat.off")
        case .all: said("player.repeat.all")
        case .one: said("player.repeat.one")
        }
    }
}

struct QueuedScan: Equatable {
    let folder: String
    let asked: Bool
}

enum RescanScope {
    case everything
    case documents

    func joined(with other: RescanScope) -> RescanScope {
        self == .documents && other == .documents ? .documents : .everything
    }
}

struct KnownDocuments {
    private let byUri: [String: Track]

    init(_ rows: [Track]) {
        byUri = Dictionary(rows.map { ($0.uri, $0) }, uniquingKeysWith: { kept, _ in kept })
    }

    func holds(_ track: Track) -> Bool {
        guard var known = byUri[track.uri] else { return false }
        known.favourite = track.favourite
        known.queueId = track.queueId
        return known == track
    }
}

final class FolderCovers {
    private let folders: Folders
    private let native: MobilePlayer
    private let tally: Tally
    private var cover: String?
    private var firstSong = ""
    private var songs: [UInt64] = []

    init(folders: Folders, native: MobilePlayer, tally: Tally) {
        self.folders = folders
        self.native = native
        self.tally = tally
    }

    func add(_ song: UInt64, cover next: String?, named name: String) {
        if next != cover {
            flush()
            cover = next
            firstSong = name
        }
        if next != nil { songs.append(song) }
    }

    func flush() {
        defer { songs = [] }
        guard let cover, !songs.isEmpty, let bytes = folders.companion(cover, sidecar: false) else { return }
        do {
            try native.keepFolderCover(ids: songs, bytes: bytes)
        } catch {
            tally.lost(.cover, firstSong, error)
        }
    }
}

struct RenderersRestored: Sendable {
    let looking: Bool
    let addresses: [String]
    let receivers: [String]
}

struct RendererHeard: Equatable, Sendable {
    let node: String
    let trials: [TrialHeard]
}

struct RendererLearning: Sendable {
    let trials: [TrialHeard]
    let learnt: [RendererLearnt]
}

struct RendererAddressesRead: Sendable {
    let addresses: [String]
    let renderers: [NetworkRenderer]
    let failure: (any Swift.Error)?
}
