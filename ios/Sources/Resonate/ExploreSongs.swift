import ResonateLogic
import ResonateNative
import SwiftUI

extension ExplorePlaylistKind {
    var symbol: String {
        switch self {
        case .discoverMix: "safari"
        case .beyondArtist: "music.mic"
        case .genreDiscovery: "guitars"
        case .favouritesExpansion: "heart.fill"
        case .rediscoverBeyond: "opticaldisc"
        }
    }
}

struct ExplorePlaylistsSection: View {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    let columns: [GridItem]
    @State private var loaded: Loaded?
    @State private var retry = 0
    @State private var retried = 0

    private struct Request: Equatable {
        let services: Int
        let suggestedBy: SuggestedBy
        let catalog: Int
        let day: Date
        let online: Bool
        let retry: Int
    }

    private struct Loaded {
        let request: Request
        let feed: ExplorePlaylistsFeed?
    }

    var body: some View {
        let now = Date()
        let request = Request(
            services: library.features.servedGeneration,
            suggestedBy: library.features.suggestedBy,
            catalog: library.catalogEpoch,
            day: Calendar.current.startOfDay(for: now),
            online: library.features.online,
            retry: retry
        )
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("explore.title")
                    .font(.title3.weight(.semibold))
                    .accessibilityAddTraits(.isHeader)
                Spacer(minLength: 0)
                if request.online {
                    Button("explore.refresh", systemImage: "arrow.clockwise") { retry += 1 }
                        .labelStyle(.iconOnly)
                        .buttonStyle(.borderless)
                }
            }
            if !request.online {
                Text("explore.offline").foregroundStyle(Color.quiet)
            } else if let loaded,
                      loaded.request.online == request.online,
                      loaded.request.services == request.services,
                      loaded.request.suggestedBy == request.suggestedBy,
                      loaded.request.retry == request.retry {
                if let feed = loaded.feed {
                    if feed.services == 0 {
                        Text("explore.services").foregroundStyle(Color.quiet)
                    } else {
                        if !feed.playlists.isEmpty {
                            LazyVGrid(columns: columns, spacing: 14) {
                                ForEach(feed.playlists, id: \.id) { playlist in
                                    ExplorePlaylistCard(playlist: playlist) {
                                        navigation.open(.explorePlaylist(playlist.id, playlist.name))
                                    }
                                }
                            }
                        }
                        if feed.failed > 0 {
                            failure
                        } else if feed.playlists.isEmpty {
                            Text("explore.empty").foregroundStyle(Color.quiet)
                        }
                    }
                } else {
                    failure
                }
            } else {
                ExploreLoading()
            }
        }
        .task(id: request) {
            guard request.online else { return }
            let refresh = request.retry != retried
            retried = request.retry
            let zone = TimeZone.current
            let identifier = zone.identifier
            let offset = Int32(zone.secondsFromGMT(for: now))
            let found = try? await library.features.serverAnswer {
                try $0.explorePlaylists(timeZone: identifier, utcOffsetSeconds: offset, refresh: refresh)
            }
            if !Task.isCancelled { loaded = Loaded(request: request, feed: found) }
        }
    }

    private var failure: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("explore.failed").foregroundStyle(Color.quiet)
            Button("explore.retry") { retry += 1 }
                .buttonStyle(.borderless)
        }
    }
}

struct ExploreLoading: View {
    var body: some View {
        HStack(spacing: 12) {
            ProgressView().accessibilityHidden(true)
            Text("explore.loading").foregroundStyle(Color.quiet)
        }
    }
}

struct ExploreArtwork: View {
    let playlist: ExplorePlaylist
    let corner: CGFloat

    var body: some View {
        let covers = playlist.covers
        MosaicArtwork(count: covers.count, mark: playlist.kind.symbol, name: playlist.name, corner: corner) { at, edge in
            ServedCoverView(uri: covers[at].uri, cover: covers[at].cover, edge: edge, corner: 0)
        }
    }
}

private struct ExplorePlaylistCard: View {
    private static let corner: CGFloat = 10

    let playlist: ExplorePlaylist
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            VStack(alignment: .leading, spacing: 8) {
                ExploreArtwork(playlist: playlist, corner: Self.corner)
                VStack(alignment: .leading, spacing: 2) {
                    Text(playlist.name).font(.subheadline.weight(.semibold)).titleLines()
                    Text(playlist.detail)
                        .font(.caption)
                        .foregroundStyle(Color.quiet)
                        .titleLines(2)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .combine)
        .accessibilityHint("mix.open.hint")
    }
}

struct ExplorePlaylistView: View {
    @Environment(Library.self) private var library
    let id: String
    let fallbackName: String
    @State private var playlist: ExplorePlaylist?
    @State private var loaded = false
    @State private var retry = 0
    @State private var retried = 0

    private struct Request: Equatable {
        let services: Int
        let suggestedBy: SuggestedBy
        let retry: Int
    }

    var body: some View {
        let request = Request(
            services: library.features.servedGeneration,
            suggestedBy: library.features.suggestedBy,
            retry: retry
        )
        Group {
            if let playlist {
                page(playlist)
            } else if loaded {
                ContentUnavailableView("explore.playlist-gone", systemImage: "square.stack")
            } else {
                ExploreLoading()
                    .navigationTitle(fallbackName)
            }
        }
        .task(id: request) {
            let now = Date()
            let zone = TimeZone.current
            let identifier = zone.identifier
            let offset = Int32(zone.secondsFromGMT(for: now))
            let refresh = request.retry != retried
            retried = request.retry
            let found = try? await library.features.serverAnswer {
                try $0.explorePlaylists(timeZone: identifier, utcOffsetSeconds: offset, refresh: refresh)
            }
            if !Task.isCancelled {
                playlist = found?.playlists.first { $0.id == id }
                loaded = true
            }
        }
    }

    private func page(_ playlist: ExplorePlaylist) -> some View {
        let uris = playlist.songs.map(\.song.uri)
        return List {
            ServedHeader(
                title: playlist.name,
                subtitle: playlist.detail,
                summary: playlist.summary,
                playable: !uris.isEmpty,
                play: { library.playServed(uris, at: 0) },
                shuffle: { library.shuffleServed(uris) }
            ) { _ in
                ExploreArtwork(playlist: playlist, corner: 0)
            }
            ForEach(Array(playlist.songs.enumerated()), id: \.element.song.uri) { index, offer in
                ExplorePlaylistRow(offer: offer, number: UInt32(index + 1)) {
                    library.playServed(uris, at: index, shuffle: library.shuffled)
                }
                .listRowBackground(Color.clear)
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .modifier(SleevePage(title: playlist.name))
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) { DownloadsButton() }
            ToolbarItem(placement: .topBarTrailing) {
                Menu("common.more", systemImage: "ellipsis") {
                    Section {
                        Button("served.play-next", systemImage: "text.line.first.and.arrowtriangle.forward") {
                            library.playServedNext(uris)
                        }
                        Button("served.add-to-queue", systemImage: "text.line.last.and.arrowtriangle.forward") {
                            library.addServedToQueue(uris)
                        }
                    }
                    Section {
                        let downloadable = playlist.songs.downloadable
                        if !downloadable.isEmpty { ExploreDownloadAllButton(songs: downloadable) }
                        Button("explore.refresh", systemImage: "arrow.clockwise") { retry += 1 }
                    }
                }
            }
        }
        .downloadDestinationPrompt()
    }
}

private struct ExplorePlaylistRow: View {
    @Environment(Library.self) private var library
    let offer: ExploreSong
    let number: UInt32
    let play: () -> Void

    var body: some View {
        let downloads = library.features.downloads
        ServedSongRow(song: offer.song, number: number, pictured: true, detail: offer.line, play: play) {
            if offer.downloads {
                ExploreDownloadAction(title: offer.song.shownTitle, held: downloads.holds(offer.download)) {
                    downloads.enqueue([offer.download])
                }
            }
        }
    }
}

private struct ExploreDownloadAllButton: View {
    @Environment(Library.self) private var library
    let songs: [SearchSong]

    var body: some View {
        let downloads = library.features.downloads
        let missing = songs.filter { !downloads.holds($0) }
        Button("explore.download-all", systemImage: "arrow.down.to.line") {
            downloads.enqueue(missing)
        }
        .disabled(missing.isEmpty)
    }
}

private struct ExploreDownloadAction: View {
    let title: String
    let held: Bool
    let action: () -> Void

    var body: some View {
        if held {
            Button(said("explore.downloaded", title), systemImage: "checkmark", action: action)
                .labelStyle(.iconOnly)
                .buttonStyle(.borderless)
                .disabled(true)
        } else {
            Button(said("explore.download", title), systemImage: "arrow.down.to.line", action: action)
                .labelStyle(.iconOnly)
                .buttonStyle(.borderless)
        }
    }
}

struct ExploreDownloadButton: View {
    @Environment(Library.self) private var library
    let uri: String
    @State private var offer: ExploreSong?

    private struct Request: Equatable {
        let uri: String
        let services: Int
    }

    var body: some View {
        Group {
            if let offer, offer.downloads {
                let downloads = library.features.downloads
                ExploreDownloadAction(title: offer.song.title, held: downloads.holds(offer.download)) {
                    downloads.enqueue([offer.download])
                }
            }
        }
        .task(id: Request(uri: uri, services: library.features.servedGeneration)) {
            offer = await library.exploreDownload(for: uri)
        }
    }
}
