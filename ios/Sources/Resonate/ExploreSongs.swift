import ResonateLogic
import ResonateNative
import SwiftUI

enum MixListEntry: Identifiable {
    case local(Track, Int)
    case suggested(ExploreSong, Int)

    var id: String {
        switch self {
        case .local(let track, let index): "local:\(index):\(track.id)"
        case .suggested(let offer, let index): "suggested:\(index):\(offer.song.uri)"
        }
    }
}

func weaveSwiftMix(tracks: [Track], suggestions: [ExploreSong]) -> [MixListEntry] {
    if suggestions.isEmpty {
        return tracks.enumerated().map { .local($0.element, $0.offset) }
    }
    if tracks.isEmpty {
        return suggestions.enumerated().map { .suggested($0.element, $0.offset) }
    }
    let cadence = tracks.count >= 7 ? 3 : (tracks.count >= 4 ? 2 : 1)
    var remaining = suggestions
    var woven: [MixListEntry] = []
    woven.reserveCapacity(tracks.count + suggestions.count)
    for (index, track) in tracks.enumerated() {
        woven.append(.local(track, index))
        if (index + 1) % cadence == 0, !remaining.isEmpty {
            let prevArtist = track.artist.trimmingCharacters(in: .whitespaces).lowercased()
            let nextArtist = tracks.indices.contains(index + 1)
                ? tracks[index + 1].artist.trimmingCharacters(in: .whitespaces).lowercased()
                : nil
            let ideal = remaining.firstIndex { offer in
                let artist = (offer.song.artist ?? "").trimmingCharacters(in: .whitespaces).lowercased()
                return artist != prevArtist && artist != nextArtist
            }
            let chosen = remaining.remove(at: ideal ?? 0)
            woven.append(.suggested(chosen, woven.count))
        }
    }
    return woven
}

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
                Text("explore.offline").foregroundStyle(.secondary)
            } else if let loaded,
                      loaded.request.online == request.online,
                      loaded.request.services == request.services,
                      loaded.request.retry == request.retry {
                if let feed = loaded.feed {
                    if feed.services == 0 {
                        Text("explore.services").foregroundStyle(.secondary)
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
                            Text("explore.empty").foregroundStyle(.secondary)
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
            Text("explore.failed").foregroundStyle(.secondary)
            Button("explore.retry") { retry += 1 }
                .buttonStyle(.borderless)
        }
    }
}

struct ExploreLoading: View {
    var body: some View {
        HStack(spacing: 12) {
            ProgressView().accessibilityHidden(true)
            Text("explore.loading").foregroundStyle(.secondary)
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
                        .foregroundStyle(.secondary)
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

    var body: some View {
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
        .task(id: retry) {
            let now = Date()
            let zone = TimeZone.current
            let identifier = zone.identifier
            let offset = Int32(zone.secondsFromGMT(for: now))
            let refresh = retry > 0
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
                ExploreArtwork(playlist: playlist, corner: CollectionCover.corner)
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
        .navigationTitle(playlist.name)
        .navigationBarTitleDisplayMode(.inline)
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
                        ExploreDownloadAllButton(songs: playlist.songs)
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
        ServedSongRow(song: offer.song, number: number, pictured: true, timed: true, detail: offer.line, play: play) {
            ExploreDownloadAction(title: offer.song.shownTitle, held: downloads.holds(offer.download)) {
                downloads.enqueue([offer.download])
            }
        }
    }
}

private struct ExploreDownloadAllButton: View {
    @Environment(Library.self) private var library
    let songs: [ExploreSong]

    var body: some View {
        let downloads = library.features.downloads
        let missing = songs.map(\.download).filter { !downloads.holds($0) }
        Button("explore.download-all", systemImage: "arrow.down.to.line") {
            downloads.enqueue(missing)
        }
        .disabled(missing.isEmpty)
    }
}

struct ExploreWovenRow: View {
    @Environment(Library.self) private var library
    let offer: ExploreSong
    let onPlay: () -> Void
    let onDismiss: () -> Void

    var body: some View {
        let song = offer.song
        let downloads = library.features.downloads
        let held = downloads.holds(offer.download)
        HStack(spacing: 12) {
            Button(action: onPlay) {
                HStack(spacing: 12) {
                    Image(systemName: "sparkles")
                        .foregroundStyle(.tint)
                        .frame(width: 44, height: 44)
                        .background(Color.cardGround, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                        .accessibilityHidden(true)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(song.title).titleLines()
                        if let artist = song.artist {
                            Text(artist).font(.subheadline).foregroundStyle(.secondary)
                        }
                        Text(said("explore.suggested", offer.service))
                            .font(.caption)
                            .foregroundStyle(.tint)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
            .buttonStyle(.plain)
            ExploreDownloadAction(title: song.title, held: held) {
                downloads.enqueue([offer.download])
            }
            Button(said("explore.dismiss", song.title), systemImage: "xmark") {
                onDismiss()
            }
            .labelStyle(.iconOnly)
            .buttonStyle(.borderless)
        }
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

    var body: some View {
        Group {
            if let offer {
                let downloads = library.features.downloads
                ExploreDownloadAction(title: offer.song.title, held: downloads.holds(offer.download)) {
                    downloads.enqueue([offer.download])
                }
            }
        }
        .task(id: uri) {
            offer = await library.exploreDownload(for: uri)
        }
    }
}
