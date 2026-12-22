import ResonateLogic
import ResonateNative
import SwiftUI

struct HomeView: View {
    @Environment(Library.self) private var library
    @Environment(\.scenePhase) private var phase
    @State private var hour = Calendar.current.component(.hour, from: .now)

    var body: some View {
        let features = library.features
        let feed = features.home
        let empty = library.catalogEmpty
        let led = !empty && (library.loaded || !feed.played.isEmpty)
        List {
            Group {
                if led { HomeLead(last: feed.played.first) }
                if empty {
                    EmptyLibrary()
                } else {
                    HomeCatalogSections(feed: feed)
                }
                HomePlaylists(hiddenWithNone: empty)
                if !empty {
                    HomeListeningGlance(feed: feed)
                    Section {
                        LibraryPlaces()
                    } header: {
                        SectionTitle(title: said("search.browse")).accessibilityAddTraits(.isHeader)
                    }
                }
                HomeDevices()
            }
            .unboxedRows()
        }
        .modifier(UnboxedPage(grounded: !led))
        .modifier(HomeGround(led: led, last: feed.played.first, title: HomeGreeting.of(hour: hour)))
        .refreshable {
            library.rescan()
            features.loadPlaylists()
            await feed.read(afresh: true)
        }
        .toolbar { LibraryToolbar() }
        .onAppear {
            hour = Calendar.current.component(.hour, from: .now)
            features.loadPlaylists()
        }
        .onChange(of: phase) { _, now in
            if now == .active { hour = Calendar.current.component(.hour, from: .now) }
        }
        .background { HomeFeedReading(feed: feed) }
    }
}

private struct HomeGround: ViewModifier {
    let led: Bool
    let last: JumpBackTile?
    let title: String

    func body(content: Content) -> some View {
        if led {
            content
                .contentMargins(.top, 0, for: .scrollContent)
                .background { HomeBackdrop(last: last) }
                .modifier(SleevePage(title: title))
        } else {
            content.navigationTitle(title)
        }
    }
}

private struct HomeBackdrop: View {
    @Environment(Library.self) private var library
    let last: JumpBackTile?

    var body: some View {
        BackdropView(track: library.playingTrack ?? last?.cover, moving: false)
    }
}

private struct HomeLead: View {
    @Environment(Library.self) private var library
    let last: JumpBackTile?

    var body: some View {
        if let track = library.playingTrack {
            HomeSleeve(track: track, eyebrow: eyebrow) { QueueLeadButtons() } open: {
                QueueLeadTitle(title: track.shownTitle, detail: track.shownArtist)
            }
        } else if let last {
            HomeSleeve(track: last.cover, eyebrow: said("home.lead.last")) {
                AlbumLeadButtons(album: last)
            } open: {
                NavigationLink(value: last.destination) { LeadWords(title: last.title, detail: last.artist) }
                    .navigationLinkIndicatorVisibility(.hidden)
                    .buttonStyle(.pressed)
            }
        }
    }

    private var eyebrow: String {
        said(library.transport == .playing || library.transport == .loading ? "home.lead.playing" : "home.lead.waiting")
    }
}

private struct HomeSleeve<Actions: View, Opening: View>: View {
    @Environment(\.horizontalSizeClass) private var horizontal
    @Environment(\.verticalSizeClass) private var vertical
    @Environment(\.dynamicTypeSize) private var typeSize
    let track: Track
    let eyebrow: String
    @ViewBuilder let actions: () -> Actions
    @ViewBuilder let open: () -> Opening

    var body: some View {
        let shape = SleeveShape.of(
            horizontal: SizeClass(horizontal),
            vertical: SizeClass(vertical),
            accessibilityText: typeSize.isAccessibilitySize
        )
        SleeveArrangement(shape: shape) {
            SleeveCover(beside: shape.beside) { ArtworkView(track: track, corner: 0) }
            VStack(alignment: .leading, spacing: 4) {
                Text(eyebrow).font(.subheadline.weight(.medium)).secondaryInk()
                open()
                actions().padding(.top, 10)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, Measure.gutter)
            .padding(.bottom, 10)
        }
        .listRowInsets(EdgeInsets())
        .bareRow()
    }
}

private struct LeadWords: View {
    let title: String
    let detail: String

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title).headline(for: title).lineLimit(3)
            Text(detail).font(.title3.weight(.semibold)).secondaryInk().lineLimit(2)
        }
        .multilineTextAlignment(.leading)
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }
}

private struct QueueLeadTitle: View {
    @Environment(Navigation.self) private var navigation
    let title: String
    let detail: String

    var body: some View {
        Button { navigation.nowPlaying = true } label: { LeadWords(title: title, detail: detail) }
            .buttonStyle(.pressed)
            .accessibilityHint("home.lead.open")
    }
}

private struct QueueLeadButtons: View {
    @Environment(Library.self) private var library

    var body: some View {
        let sounding = library.transport == .playing || library.transport == .loading
        PrimaryAction(
            title: said(sounding ? "player.pause" : "home.lead.resume"),
            symbol: sounding ? "pause.fill" : "play.fill"
        ) {
            library.toggle()
        }
    }
}

private struct AlbumLeadButtons: View {
    @Environment(Library.self) private var library
    let album: JumpBackTile

    var body: some View {
        PlaybackButtons(play: { play(shuffled: false) }, shuffle: { play(shuffled: true) })
    }

    private func play(shuffled: Bool) {
        let source = CollectionSource.album(album.key)
        Task {
            do {
                let native = try await library.player()
                let tracks = try await Work.onScreen { try source.tracks(native) }
                guard !tracks.isEmpty else { return }
                if shuffled { library.shuffle(tracks) } else { library.play(tracks, at: 0) }
            } catch {
                library.report(error)
            }
        }
    }
}

private struct HomeFeedReading: View {
    @Environment(Navigation.self) private var navigation
    @Environment(\.scenePhase) private var phase
    let feed: HomeFeed
    @State private var wentToBackground = false

    var body: some View {
        CatalogReading { await feed.read() }
            .onChange(of: phase) { _, now in
                if now == .background { wentToBackground = true }
                guard now == .active, wentToBackground else { return }

                wentToBackground = false
                readWhereShown()
            }
            .onChange(of: navigation.nowPlaying) { _, open in
                if !open { readWhereShown() }
            }
    }

    private func readWhereShown() {
        guard navigation.tab == .home, navigation.paths[.home]?.isEmpty ?? true else { return }
        Task { await feed.read() }
    }
}

private struct HomeCatalogSections: View {
    let feed: HomeFeed

    var body: some View {
        HomeJumpBackIn(albums: feed.played)
        HomeRecentlyAdded(albums: feed.recent)
        HomeMixes(offered: feed.mixes)
        HomePlayedArtists(artists: feed.artists)
        HomeNewReleases()
    }
}

private struct HomePlaylists: View {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    let hiddenWithNone: Bool
    @State private var naming = false

    var body: some View {
        let features = library.features
        let playlists = features.playlists
        if !playlists.isEmpty || !hiddenWithNone {
            Section {
                if playlists.isEmpty {
                    Button {
                        naming = true
                    } label: {
                        ToolRow(title: said("playlists.new"), detail: said("library.playlists.invitation"), symbol: "plus")
                    }
                    .alert("playlists.create", isPresented: $naming) {
                        PlaylistNameField(confirm: said("common.create")) { features.createPlaylist($0) }
                    }
                } else {
                    PlaylistShelf(playlists: Array(library.playlistOrder.sorted(playlists).prefix(HomeFeed.shelved)))
                }
            } header: {
                SeeAllHeader(title: said("home.playlists"), more: !playlists.isEmpty) {
                    navigation.showLibrary(.playlists, in: library)
                }
            }
        }
    }
}

private struct HomeDevices: View {
    @Environment(Library.self) private var library

    var body: some View {
        let features = library.features
        let devices = features.syncSummary?.devices.filter { !$0.thisDevice && ($0.online || $0.nearby) } ?? []
        Section {
            NavigationLink(value: Destination.party) {
                ToolRow(title: said("tools.party"), detail: said("home.party.detail"), symbol: "person.2.wave.2")
            }
            ForEach(devices, id: \.id) { device in
                KnownDeviceEntry(known: device)
            }
            NavigationLink(value: Destination.sync) {
                ToolRow(title: said("home.remote"), detail: said("home.remote.detail"), symbol: "appletvremote.gen4")
            }
            if !features.syncHandoffs.isEmpty {
                HandoffRows()
            }
        } header: {
            SectionTitle(title: said("home.together")).accessibilityAddTraits(.isHeader)
        }
    }
}

struct LibraryPlaces: View {
    @Environment(\.dynamicTypeSize) private var typeSize
    @ScaledMetric(relativeTo: .body) private var narrowest: CGFloat = 150
    @ScaledMetric(relativeTo: .body) private var symbolColumn: CGFloat = 24

    var body: some View {
        let column = typeSize.isAccessibilitySize ? GridItem(.flexible()) : GridItem(.adaptive(minimum: narrowest), spacing: 12)
        LazyVGrid(columns: [column], alignment: .leading, spacing: 0) {
            place(said("favourites.title"), symbol: "heart", destination: .favourites)
            ForEach(SuggestedMix.searchBrowse) { mix in
                place(mix.title, symbol: mix.mark, destination: .mix(mix.id))
            }
            place(said("wanted.title"), symbol: "bookmark", destination: .wanted)
        }
        .frame(maxWidth: 560)
        .frame(maxWidth: .infinity, alignment: .leading)
        .listRowSeparator(.hidden)
    }

    private func place(_ title: String, symbol: String, destination: Destination) -> some View {
        NavigationLink(value: destination) {
            HStack(spacing: 10) {
                Image(systemName: symbol)
                    .frame(width: symbolColumn)
                    .accessibilityHidden(true)
                Text(title).titleLines(2).multilineTextAlignment(.leading)
            }
            .foregroundStyle(.primary)
            .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
            .contentShape(.rect)
        }
        .buttonStyle(.pressed)
        .navigationLinkIndicatorVisibility(.hidden)
        .simultaneousGesture(TapGesture().onEnded { Keyboard.stow() })
    }
}
