import AppIntents
import ResonateLogic
import ResonateNative
import ResonateWidgetLinks
import SwiftUI
import UniformTypeIdentifiers

@main
struct ResonateApp: App {
    @State private var library: Library
    @State private var welcoming: Welcoming
    @Environment(\.scenePhase) private var phase

    init() {
        let lab = LabStage.launched
        _welcoming = State(initialValue: Welcoming(staging: lab.scene != nil))
        BackdropPipeline.prepare()
        BackgroundHold.register()
        let library = Library(lab: lab)
        _library = State(initialValue: library)
        AppDependencyManager.shared.add(dependency: library)
    }

    var body: some Scene {
        WindowGroup {
            RootView()
                .monospacedDigit()
                .environment(library)
                .environment(welcoming)
                .onAppear { library.start() }
        }
        .onChange(of: phase) { _, now in
            switch now {
            case .active:
                library.features.foreground = true
                library.features.cameForward()
                library.prepareNowPlaying()
                library.nowPlaying.cameForward()
            case .background:
                library.features.foreground = false
                library.features.wentToBackground()
                library.save()
            default: break
            }
        }
    }
}

enum PlayerTransition {
    static let source = "player"
}

@MainActor
@Observable
final class Navigation {
    var tab: Root = .home
    var paths: [Root: [Destination]] = [:]
    var nowPlaying = false {
        didSet {
            if nowPlaying, !oldValue { FrameRateBoost.shared.boost(for: NowPlayingView.openedWithin) }
        }
    }
    var choosingFolder = false
    var sleepTimer = false
    var zones = false
    var marks = false
    var listening = false
    var tagging: TagEditing?
    var versioning: VersionsOf?
    var choosingVariant: VersionsOf?
    var deleting: SongsToDelete?
    var addingToPlaylist: PickedTracks?
    private(set) var queuedFelt = 0
    private(set) var heartFelt = 0
    private(set) var landedFelt = 0
    private(set) var selectedFelt = 0
    @ObservationIgnored private var taggingAfterPlayer: TagEditing?
    @ObservationIgnored private var versioningAfterPlayer: VersionsOf?
    @ObservationIgnored private var variantsAfterPlayer: VersionsOf?
    var libraryShelf = LibraryShelf.songs

    func addToPlaylist(_ tracks: [Track]) {
        addingToPlaylist = PickedTracks(tracks: tracks)
    }

    func feelQueued() {
        queuedFelt += 1
    }

    func feelHeart() {
        heartFelt += 1
    }

    func feelLanded() {
        landedFelt += 1
    }

    func feelSelected() {
        selectedFelt += 1
    }

    func path(_ root: Root) -> Binding<[Destination]> {
        Binding(get: { self.paths[root] ?? [] }, set: { self.paths[root] = $0 })
    }

    func choose(_ shelf: LibraryShelf) {
        guard libraryShelf != shelf else { return }
        libraryShelf = shelf
        if paths[.library]?.isEmpty == false { paths[.library] = [] }
    }

    func editTags(_ tracks: [Track]) {
        let editing = TagEditing(tracks: tracks)
        guard nowPlaying else {
            tagging = editing
            return
        }
        taggingAfterPlayer = editing
        nowPlaying = false
    }

    func findVersions(_ track: Track) {
        let looking = VersionsOf(track: track)
        guard nowPlaying else {
            versioning = looking
            return
        }
        versioningAfterPlayer = looking
        nowPlaying = false
    }

    func chooseVariant(_ track: Track) {
        let choosing = VersionsOf(track: track)
        guard nowPlaying else {
            choosingVariant = choosing
            return
        }
        variantsAfterPlayer = choosing
        nowPlaying = false
    }

    func playerClosed() {
        if let waiting = versioningAfterPlayer {
            versioningAfterPlayer = nil
            versioning = waiting
        }
        if let waiting = variantsAfterPlayer {
            variantsAfterPlayer = nil
            choosingVariant = waiting
        }
        guard let waiting = taggingAfterPlayer else { return }
        taggingAfterPlayer = nil
        tagging = waiting
    }

    func openSearch() {
        nowPlaying = false
        tab = .search
    }

    func open(_ destination: Destination) {
        nowPlaying = false
        let root = tab == .settings && !destination.belongsToSettings ? Root.library : tab
        tab = root
        guard paths[root]?.last != destination else { return }
        paths[root, default: []].append(destination)
    }

    var coversAmbient: Bool {
        nowPlaying || tab == .search || (paths[tab]?.last?.drawsItsOwnBackdrop ?? false)
    }

    func showLibrary(_ opening: LibraryOpening, in library: Library) {
        if opening.clearsFilters, library.filtering { library.setFilter(Library.everything) }
        if let order = opening.albumOrder { library.albumOrder = order }
        if let order = opening.artistOrder { library.artistOrder = order }

        nowPlaying = false
        tab = .library
        libraryShelf = opening.shelf
        paths[.library] = []
    }

    func leave(_ destination: Destination) {
        for (root, path) in paths where path.last == destination {
            paths[root]?.removeLast()
        }
    }

    var presenting: Bool {
        nowPlaying || choosingFolder || sleepTimer || zones || marks || listening || tagging != nil
            || versioning != nil || choosingVariant != nil || deleting != nil || addingToPlaylist != nil
    }

    var kept: KeptNavigation {
        KeptNavigation(tab: tab, paths: paths.filter { !$0.value.isEmpty }, shelf: libraryShelf)
    }

    func restore(_ kept: KeptNavigation) {
        tab = kept.tab
        paths = kept.paths
        if let shelf = kept.shelf { libraryShelf = shelf }
    }

    func leaveServer() {
        paths[.settings]?.removeAll { $0 == .server }
    }

    func leaveRadio() {
        paths[.settings]?.removeAll { $0 == .radio }
    }

    func drop(_ gone: Set<Destination>) {
        guard !gone.isEmpty else { return }
        for (root, path) in paths where path.contains(where: gone.contains) {
            paths[root] = Array(path.prefix { !gone.contains($0) })
        }
    }
}

struct NavigationKeeper: View {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    @SceneStorage("navigation") private var stored: Data?
    @State private var restored = false

    var body: some View {
        Color.clear
            .accessibilityHidden(true)
            .onAppear(perform: restore)
            .onChange(of: navigation.kept) { _, now in
                guard restored else { return }
                stored = now.encoded
            }
    }

    private func restore() {
        guard !restored else { return }
        restored = true
        guard let stored, let kept = KeptNavigation.decoded(stored) else { return }
        navigation.restore(kept)
        let destinations = kept.destinations
        guard !destinations.isEmpty else { return }
        Task {
            let gone = await library.gone(among: destinations)
            navigation.drop(gone)
        }
    }
}

struct ErasingOverlay: View {
    @Environment(Library.self) private var library

    var body: some View {
        if library.erasing {
            ZStack {
                Rectangle()
                    .fill(.black.opacity(0.4))
                    .ignoresSafeArea()
                    .contentShape(Rectangle())
                    .onTapGesture {}
                Group {
                    if let left = library.erasedLeaving {
                        Text(([said("erasing.unfinished")] + left.sentences + [said("erasing.again")]).joined(separator: " "))
                    } else {
                        ProgressView("erasing.progress")
                    }
                }
                .multilineTextAlignment(.center)
                .padding(24)
                .glassEffect(.regular, in: .rect(cornerRadius: 20))
                .padding(.horizontal, 24)
            }
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.isModal)
        }
    }
}

struct RootView: View {
    @Environment(Library.self) private var library
    @Environment(Welcoming.self) private var welcoming
    @State private var navigation = Navigation()
    @Namespace private var player

    var body: some View {
        @Bindable var navigation = navigation
        @Bindable var welcoming = welcoming
        TabView(selection: $navigation.tab) {
            Tab("tabs.home", systemImage: "house", value: Root.home) {
                stack(.home) { HomeView() }
            }
            Tab("tabs.library", systemImage: "square.stack", value: Root.library) {
                LibraryTab()
            }
            Tab("tabs.settings", systemImage: "gearshape", value: Root.settings) {
                stack(.settings) { SettingsView() }
            }
            Tab(value: Root.search, role: .search) {
                stack(.search) { SearchTab() }
            }
        }
        .tabBarMinimizeBehavior(.onScrollDown)
        .onChange(of: library.features.serving) { _, serving in
            if !serving { navigation.leaveServer() }
        }
        .onChange(of: library.features.served.radios.isEmpty) { _, silent in
            if silent { navigation.leaveRadio() }
        }
        .background { if !LabStage.staging { NavigationKeeper() } }
        .background { LabOpener() }
        .task { await PlayerWarmup.warm() }
        .onAppear { welcoming.arrive() }
        .task { await library.features.wrappedReminding.remind { navigation.presenting || welcoming.shown } }
        .tint(AppearanceState.shared.tint)
        .modifier(PlayerAccessory(loaded: library.loaded, zoom: player))
        .overlay(alignment: .top) { StatusBanner().padding(.top, StatusBanner.clearOfTheBar) }
        .fullScreenCover(isPresented: $navigation.nowPlaying, onDismiss: navigation.playerClosed) {
            NowPlayingView()
                .tint(AppearanceState.shared.tint)
                .navigationTransition(.zoom(sourceID: PlayerTransition.source, in: player))
                .environment(navigation)
        }
        .fullScreenCover(isPresented: $welcoming.shown) {
            WelcomeTour()
                .tint(AppearanceState.shared.tint)
                .environment(library)
                .environment(navigation)
                .environment(welcoming)
        }
        .fullScreenCover(isPresented: wrappedOffered) {
            if let year = library.features.wrappedReminding.offered {
                WrappedDeck(year: year)
            }
        }
        .modifier(DeleteSongsConfirmation(insidePlayer: false))
        .modifier(PlaylistPickerHost(insidePlayer: false))
        .modifier(SleepTimerPresentation(insidePlayer: false))
        .modifier(ZonesPresentation(insidePlayer: false))
        .sheet(item: $navigation.tagging) { editing in
            TagEditorSheet(tracks: editing.tracks).sheetSized(.long)
        }
        .sheet(item: $navigation.versioning) { looking in
            VersionsSheet(track: looking.track)
                .sheetSized()
                .presentationDetents([.medium, .large])
        }
        .sheet(item: $navigation.choosingVariant) { choosing in
            VariantsSheet(track: choosing.track)
                .sheetSized()
                .presentationDetents([.medium, .large])
        }
        .modifier(SharingSheet(insidePlayer: false))
        .modifier(PairingOffer(insidePlayer: false))
        .modifier(PartyOffer(insidePlayer: false))
        .modifier(ListOfferAlert(insidePlayer: false))
        .onChange(of: library.features.playlistToShow) { _, shown in
            guard let shown else { return }
            library.features.playlistToShow = nil
            navigation.open(.playlist(shown))
        }
        .onChange(of: library.features.together.toShow) { _, shown in
            guard let shown else { return }
            library.features.together.toShow = nil
            if shown == .party { navigation.open(.party) } else { navigation.showLibrary(.playlists, in: library) }
        }
        .sheet(isPresented: $navigation.listening) {
            ListenSheet()
                .sheetSized()
                .presentationDetents([.medium, .large])
                .environment(navigation)
        }
        .fileImporter(isPresented: $navigation.choosingFolder, allowedContentTypes: [.folder]) { library.chose($0) }
        .disabled(library.erasing)
        .onOpenURL(perform: open)
        .overlay { ErasingOverlay() }
        .onChange(of: library.erasing) { _, erasing in
            guard erasing else { return }
            navigation.nowPlaying = false
            navigation.sleepTimer = false
            navigation.zones = false
            navigation.marks = false
            navigation.listening = false
            navigation.choosingFolder = false
            navigation.tagging = nil
            navigation.versioning = nil
            navigation.choosingVariant = nil
            library.features.sharing = nil
        }
        .environment(navigation)
    }

    private var wrappedOffered: Binding<Bool> {
        let reminding = library.features.wrappedReminding
        return Binding(
            get: { reminding.offered != nil },
            set: { if !$0 { reminding.offered = nil } }
        )
    }

    private func open(_ url: URL) {
        welcoming.leave()
        guard WidgetLink.recognizes(url) else {
            library.open(url)
            return
        }
        guard !library.erasing, let link = WidgetLink(url: url) else { return }
        switch link {
        case .nowPlaying:
            navigation.nowPlaying = true
        case .search:
            navigation.openSearch()
        case .shuffle:
            Task {
                do {
                    library.start()
                    library.openAgain()
                    let native = try await library.player()
                    if try await library.shuffleEntireLibrary(from: native) {
                        navigation.nowPlaying = true
                    } else {
                        library.notice(said("siri.shuffle.empty"))
                    }
                } catch {
                    library.report(error)
                }
            }
        }
    }

    private func stack<Content: View>(_ root: Root, @ViewBuilder content: () -> Content) -> some View {
        RootStack(root: root, content: content)
    }
}

struct RootStack<Content: View>: View {
    @Environment(Navigation.self) private var navigation
    let root: Root
    @ViewBuilder let content: Content

    var body: some View {
        NavigationStack(path: navigation.path(root)) {
            content
                .modifier(ThemedPage())
                .navigationDestination(for: Destination.self) { destination in
                    DestinationView(destination: destination)
                        .modifier(ThemedPage())
                        .navigationBarTitleDisplayMode(root == .library ? .inline : .automatic)
                }
        }
    }
}

struct LibraryTab: View {
    @Environment(\.horizontalSizeClass) private var horizontal
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        switch LibraryArrangement.of(horizontal: SizeClass(horizontal), accessibilityText: typeSize.isAccessibilitySize) {
        case .stack:
            RootStack(root: .library) { LibraryView(arrangement: .stack) }
        case .split:
            LibrarySplit { shelf in
                RootStack(root: .library) { LibraryView(arrangement: .split) }
                    .id(shelf)
            }
        }
    }
}

struct PairingOffer: ViewModifier {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    let insidePlayer: Bool

    func body(content: Content) -> some View {
        content
            .alert(
                "sync.pairing-offer.title",
                isPresented: Binding(
                    get: { navigation.nowPlaying == insidePlayer && library.features.pairingOffered != nil },
                    set: { shown in if !shown { library.features.pairingOffered = nil } }
                ),
                presenting: library.features.pairingOffered
            ) { code in
                Button("common.join") {
                    library.features.joinSync(code)
                    library.features.pairingOffered = nil
                    navigation.nowPlaying = false
                    navigation.tab = .settings
                    navigation.paths[.settings] = [.sync]
                }
                Button("common.cancel", role: .cancel) {}
            } message: { code in
                Text(library.features.syncConfig?.key.isEmpty == false
                    ? said("sync.pairing-offer.switch", code)
                    : said("sync.pairing-offer.join", code))
            }
    }
}

struct PartyOffer: ViewModifier {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    let insidePlayer: Bool

    func body(content: Content) -> some View {
        content.alert(
            TogetherWords.joinThisPartyAsks,
            isPresented: Binding(
                get: { navigation.nowPlaying == insidePlayer && library.features.together.partyOffered != nil },
                set: { shown in if !shown { library.features.together.partyOffered = nil } }
            ),
            presenting: library.features.together.partyOffered
        ) { link in
            Button("common.join") {
                library.features.together.partyOffered = nil
                library.features.together.accept(link)
            }
            Button("common.cancel", role: .cancel) {}
        } message: { _ in
            Text(TogetherWords.joinThisPartySays)
        }
    }
}

struct ListOfferAlert: ViewModifier {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    let insidePlayer: Bool

    func body(content: Content) -> some View {
        content.alert(
            TogetherWords.joinAListOnAnotherServerAsks,
            isPresented: Binding(
                get: { navigation.nowPlaying == insidePlayer && library.features.together.listOffered != nil },
                set: { shown in if !shown { library.features.together.listOffered = nil } }
            ),
            presenting: library.features.together.listOffered
        ) { offered in
            Button("common.join") {
                library.features.together.listOffered = nil
                library.features.together.accept(offered.link)
            }
            Button("common.cancel", role: .cancel) {}
        } message: { offered in
            Text(TogetherWords.joinAListOnAnotherServerSays(offered.server))
        }
    }
}

extension View {
    @MainActor
    func themedRows() -> some View {
        listRowBackground(AppearanceState.shared.themedBackground ? Color.clear : nil)
    }
}

struct ThemedList<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        List { content.unboxedRows() }.modifier(UnboxedPage())
    }
}

struct ThemedForm<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        List { content.unboxedRows() }.modifier(UnboxedPage())
    }
}

extension View {
    func unboxedRows() -> some View {
        listRowBackground(Color.clear)
            .listRowSeparator(.hidden)
            .listRowInsets(.vertical, Measure.settingRow)
            .headerProminence(.increased)
    }
}

struct UnboxedPage: ViewModifier {
    var grounded = true

    func body(content: Content) -> some View {
        content
            .listStyle(.grouped)
            .listSectionSpacing(Measure.sectionGap)
            .environment(\.defaultMinListRowHeight, Measure.touch)
            .listItemTint(.primary)
            .textFieldStyle(WrittenField())
            .scrollContentBackground(.hidden)
            .modifier(PlainGround(shown: grounded))
    }
}

struct WrittenField: TextFieldStyle {
    func _body(configuration: TextField<Self._Label>) -> some View {
        configuration
            .textFieldStyle(.plain)
            .padding(.horizontal, 14)
            .frame(minHeight: Measure.touch)
            .background(.primary.opacity(0.08), in: .rect(cornerRadius: Measure.fieldCorner, style: .continuous))
    }
}

private struct PlainGround: ViewModifier {
    let shown: Bool

    func body(content: Content) -> some View {
        if !shown || AppearanceState.shared.themedBackground {
            content
        } else {
            content.background(Color(.systemBackground), ignoresSafeAreaEdges: .all)
        }
    }
}

struct ThemedPage: ViewModifier {
    func body(content: Content) -> some View {
        if AppearanceState.shared.themedBackground {
            content
                .scrollContentBackground(.hidden)
                .containerBackground(for: .navigation) {
                    AppBackdrop()
                }
        } else {
            content
        }
    }
}

struct PlayerAccessory: ViewModifier {
    let loaded: Bool
    let zoom: Namespace.ID

    func body(content: Content) -> some View {
        if #available(iOS 26.1, *) {
            content.tabViewBottomAccessory(isEnabled: loaded) {
                MiniPlayer(zoom: zoom)
            }
        } else {
            content.tabViewBottomAccessory {
                if loaded { MiniPlayer(zoom: zoom) }
            }
        }
    }
}

struct DestinationView: View {
    let destination: Destination

    var body: some View {
        switch destination {
        case .album(let key): AlbumView(key: key)
        case .artist(let name): ArtistView(name: name)
        case .playlist(let id): PlaylistView(id: id)
        case .favourites: FavouritesView()
        case .tools: LibraryToolsView()
        case .folders: FoldersView()
        case .suggestions: SuggestionsView()
        case .explorePlaylist(let id, let name): ExplorePlaylistView(id: id, fallbackName: name)
        case .mix(let id): MixView(id: id)
        case .statistics: StatisticsView()
        case .wanted: WantedView()
        case .providers: ProviderView()
        case .suggestionAlgorithm: SuggestionAlgorithmView()
        case .scrobbling: ScrobblingView()
        case .spotify: SpotifyView()
        case .sync: SyncView()
        case .server: ServerView()
        case .providerOrder: ProviderOrderView()
        case .appleMusic: AppleMusicView()
        case .searchOrder: SearchOrderView()
        case .radio: RadioView()
        case .output: OutputView()
        case .sound: EqualiserView()
        case .headphoneCorrection: HeadphoneCorrectionView()
        case .microphoneMeasurement: MicrophoneMeasurementView()
        case .roomCorrection: RoomCorrectionView()
        case .listeningTest: ListeningTestView()
        case .otherOutputs: OtherOutputsView()
        case .enrichment: EnrichmentView()
        case .musicbrainzCopy: MusicbrainzCopyView()
        case .searchHistory: SearchHistoryView()
        case .notices: NoticesView()
        case .syncSongs: SyncSongsPage()
        case .syncConnection: SyncConnectionPage()
        case .syncControl: SyncControlPage()
        case .syncDevice(let id): DrivenDevicePage(id: id)
        case .processing: ProcessingView()
        case .playback: PlaybackView()
        case .appearance: AppearanceView()
        case .background: BackgroundView()
        case .identicalSongs: IdenticalSongsView()
        case .storage: StorageView()
        case .served(let place): ServedPlaceView(place: place)
        case .party: PartyView()
        case .songLyrics(let id): LiveSong(id: id) { LyricsView(chosen: $0) }
        case .visualizer: VisualizerView()
        case .songAnalysis(let id): LiveSong(id: id) { AnalysisView(chosen: $0) }
        case .songDetails(let id): LiveSong(id: id) { track in track.map { InspectorView(track: $0) } }
        }
    }
}

struct LiveSong<Content: View>: View {
    @Environment(Library.self) private var library
    let id: UInt64?
    @ViewBuilder let content: (Track?) -> Content

    var body: some View {
        if let id {
            if let track = library.track(id) {
                content(track)
            } else {
                ContentUnavailableView(
                    "song.gone.title",
                    systemImage: "music.note",
                    description: Text("song.gone.detail")
                )
            }
        } else {
            content(nil)
        }
    }
}

struct StatusBanner: View {
    static let clearOfTheBar: CGFloat = 52
    private static let fade: Animation = .linear(duration: 0.12)

    @Environment(Library.self) private var library
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        let arrival: AnyTransition = reduceMotion ? .opacity : .move(edge: .top).combined(with: .opacity)
        VStack(spacing: 8) {
            if library.scanShown {
                ScanProgress()
                    .transition(arrival)
            }
            if library.features.syncActive {
                SyncProgressCard()
                    .transition(arrival)
            }
            if let message = library.status {
                StatusCard(message: message)
                    .id(message.serial)
                    .transition(arrival)
            }
        }
        .frame(maxWidth: .infinity)
        .motion(.smooth, calm: Self.fade, value: library.status)
        .motion(.smooth, calm: Self.fade, value: library.scanShown)
        .motion(.smooth, calm: Self.fade, value: library.features.syncActive)
    }
}

struct SyncProgressCard: View {
    @Environment(Library.self) private var library

    var body: some View {
        if let activity = library.features.syncActivity {
            SyncProgress(activity: activity)
        }
    }
}

struct SyncProgress: View {
    @Environment(Navigation.self) private var navigation
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let activity: SyncActivity

    var body: some View {
        Button {
            navigation.tab = .settings
            if navigation.paths[.settings]?.last != .sync {
                navigation.paths[.settings, default: []].append(.sync)
            }
        } label: {
            HStack(spacing: 10) {
                Group {
                    switch activity {
                    case .fetching(_, let fraction?):
                        ProgressView(value: fraction)
                            .progressViewStyle(.circular)
                            .accessibilityHidden(true)
                    case .fetching, .syncing:
                        ProgressView().accessibilityHidden(true)
                    }
                }
                .frame(width: BannerGlyph.edge, height: BannerGlyph.edge)
                .accessibilityHidden(true)
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Text(title)
                        .font(.subheadline.weight(.medium))
                    if let detail {
                        Text(detail)
                            .font(.subheadline)
                            .foregroundStyle(Color.quiet)
                            .monospacedDigit()
                            .contentTransition(reduceMotion ? .identity : .numericText())
                    }
                }
                Image(systemName: "chevron.forward")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(Color.quiet)
                    .accessibilityHidden(true)
            }
            .frame(minHeight: BannerGlyph.row)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .bannerGlass()
        .accessibilityElement(children: .combine)
        .accessibilityHint("sync.progress.hint")
        .onAppear { AccessibilityNotification.Announcement(title).post() }
    }

    private var title: String {
        switch activity {
        case .syncing: said("sync.progress.syncing")
        case .fetching(let songs, _): said("sync.progress.fetching", songs)
        }
    }

    private var detail: String? {
        guard case .fetching(_, let fraction?) = activity else { return nil }
        return "\(Int((fraction * 100).rounded()))%"
    }
}

struct ScanProgress: View {
    @Environment(Library.self) private var library
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        HStack(spacing: 10) {
            ProgressView()
                .frame(width: BannerGlyph.edge, height: BannerGlyph.edge)
                .accessibilityHidden(true)
            Text(said("scan.reading.counted", library.scanned))
                .font(.subheadline.weight(.medium))
                .monospacedDigit()
                .contentTransition(reduceMotion ? .identity : .numericText())
            BannerAction(title: said("common.stop")) { library.stopScanning() }
        }
        .frame(minHeight: BannerGlyph.row)
        .bannerGlass()
        .accessibilityElement(children: .combine)
        .onAppear { AccessibilityNotification.Announcement(said("scan.reading")).post() }
    }
}

extension StatusMessage.Offer {
    var title: String {
        switch self {
        case .openCatalog: said("common.try-again")
        case .restoreQueueRow, .restoreEqualiser: said("common.undo")
        case .openWrapped: said("wrapped.reminder.open")
        }
    }
}

struct BannerGlyph: View {
    static let edge: CGFloat = 22
    static let row: CGFloat = 24
    static let ground = Color(uiColor: .secondarySystemBackground).opacity(0.88)

    let symbol: String
    let colour: Color

    var body: some View {
        Image(systemName: symbol)
            .font(.body.weight(.semibold))
            .foregroundStyle(colour)
            .frame(width: Self.edge, height: Self.edge)
            .accessibilityHidden(true)
    }
}

extension View {
    func bannerGlass() -> some View {
        padding(.horizontal, 16)
            .padding(.vertical, 11)
            .glassEffect(.regular.tint(BannerGlyph.ground), in: .rect(cornerRadius: 23, style: .continuous))
            .padding(.horizontal, Measure.gutter)
            .frame(maxWidth: 520)
    }
}

private struct BannerAction: View {
    let title: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Text(title)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(.tint)
                .touchTarget()
                .padding(.vertical, -10)
        }
        .buttonStyle(.pressed)
    }
}

struct StatusCard: View {
    private static let flungPast: CGFloat = -16
    private static let pullsDownBy: CGFloat = 0.15

    @Environment(Library.self) private var library
    @Environment(\.dynamicTypeSize) private var textSize
    @GestureState private var pulled: CGFloat = 0
    let message: StatusMessage
    @State private var expanded = false

    var body: some View {
        let failed = message.kind == .failure

        HStack(spacing: 10) {
            BannerGlyph(
                symbol: failed ? "exclamationmark.triangle.fill" : "info.circle.fill",
                colour: failed ? Color.warning : Color.worn
            )
            Text(message.text)
                .font(.subheadline.weight(.medium))
                .lineLimit(expanded || textSize.isAccessibilitySize ? nil : 3)
                .fixedSize(horizontal: false, vertical: true)
                .contentShape(.rect)
                .onTapGesture { expanded.toggle() }
                .accessibilityAddTraits(.isButton)
                .accessibilityHint(said(expanded ? "status.less.hint" : "status.whole.hint"))
            if let offer = message.offer {
                BannerAction(title: offer.title) { library.perform(offer) }
            }
            if failed {
                Button {
                    library.dismissStatus()
                } label: {
                    Image(systemName: "xmark")
                        .font(.footnote.weight(.bold))
                        .foregroundStyle(Color.quiet)
                        .touchTarget()
                        .padding(.vertical, -10)
                        .padding(.horizontal, -12)
                }
                .buttonStyle(.pressed)
                .accessibilityLabel("common.dismiss")
            }
        }
        .bannerGlass()
        .offset(y: pulled < 0 ? pulled : pulled * Self.pullsDownBy)
        .gesture(
            DragGesture(minimumDistance: 6)
                .updating($pulled) { drag, pulled, _ in pulled = drag.translation.height }
                .onEnded { if $0.predictedEndTranslation.height < Self.flungPast { library.dismissStatus() } }
        )
        .accessibilityElement(children: .contain)
        .accessibilityAction(named: Text("common.dismiss")) { library.dismissStatus() }
        .motion(.smooth, value: pulled == 0)
    }
}

struct LibraryMenuItems: View {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation

    var body: some View {
        Section {
            Button("library.toolbar.add-folder", systemImage: "folder.badge.plus") {
                navigation.choosingFolder = true
            }
            .disabled(library.scanning)
            if library.scanning {
                Button("library.toolbar.stop-reading", systemImage: "stop.circle") { library.stopScanning() }
            } else {
                Button("library.toolbar.rescan", systemImage: "arrow.clockwise") { library.rescan() }
            }
        }
        Section {
            Button("tools.party", systemImage: "person.2.wave.2") {
                navigation.open(.party)
            }
            Button("library.toolbar.tools", systemImage: "wrench.and.screwdriver") {
                navigation.open(.tools)
            }
        }
    }
}

struct LibraryToolbar: ToolbarContent {
    var body: some ToolbarContent {
        ToolbarItem(placement: .topBarTrailing) {
            Menu("common.more", systemImage: "ellipsis") { LibraryMenuItems() }.tint(.primary)
        }
    }
}

struct CatalogMoment: Equatable {
    let subject: String
    let collections: Int
    let catalog: Int
}

struct CatalogReading: View {
    @Environment(Library.self) private var library
    var subject = ""
    let read: () async -> Void

    var body: some View {
        Color.clear
            .accessibilityHidden(true)
            .task(id: CatalogMoment(subject: subject, collections: library.collectionGeneration, catalog: library.catalogEpoch)) { await read() }
    }
}
