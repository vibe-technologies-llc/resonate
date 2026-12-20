import ResonateLogic
import ResonateNative
import SwiftUI

struct LibraryPlaylists: View {
    private static let narrowest: CGFloat = 150
    private static let between: CGFloat = 12

    @Environment(Library.self) private var library
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var naming = false
    @State private var importing = false
    @State private var unfollowing: String?

    var body: some View {
        @Bindable var library = library
        let features = library.features
        let asked = library.librarySearch.query
        let folded = asked.searchFolded
        let playlists = library.playlistOrder.sorted(features.playlists.filter { folded.isEmpty || features.foldedName(of: $0).contains(folded) })
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                ShelfHeader(title: said("library.playlists.yours")) {
                    if features.playlists.count > 1 { PlaylistOrderMenu(order: $library.playlistOrder) }
                }
                if folded.isEmpty || !playlists.isEmpty {
                    shelf(playlists, whole: folded.isEmpty)
                } else {
                    Text(said("library.playlists.none-matching", asked))
                        .foregroundStyle(.secondary)
                }
                if folded.isEmpty {
                    NavigationLink(value: Destination.party) { PartyRow() }
                        .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
        }
        .scrollDismissesKeyboard(.immediately)
        .revealsLibrarySearch()
        .toolbar {
            if !features.playlists.isEmpty {
                ToolbarItem(placement: .topBarLeading) {
                    Button("playlists.undo", systemImage: "arrow.uturn.backward") {
                        features.undoPlaylistEdit()
                    }
                }
            }
            ToolbarItem(placement: .topBarTrailing) {
                Menu("playlists.new", systemImage: "plus") {
                    Button("playlists.create", systemImage: "plus") { naming = true }
                    Button("playlists.import-file", systemImage: "square.and.arrow.down") { importing = true }
                    Button("playlists.paste-link", systemImage: "doc.on.clipboard") {
                        features.together.accept(UIPasteboard.general.string ?? "")
                    }
                }
            }
            if !features.followedProfiles.isEmpty {
                ToolbarItem(placement: .topBarTrailing) {
                    Menu("playlists.followed-profiles", systemImage: "person.2") {
                        Section(FollowedProfileWords.stopFollowingHeading) {
                            ForEach(features.followedProfiles, id: \.link) { profile in
                                Button(FollowedProfileWords.followed(profile)) { unfollowing = profile.link }
                            }
                        }
                    }
                }
            }
            ToolbarSpacer(.fixed, placement: .topBarTrailing)
            LibraryToolbar()
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: PlaylistFileTypes.offered) { result in
            switch result {
            case .success(let url): library.importPlaylistFile(url)
            case .failure(let failure): library.report(failure)
            }
        }
        .confirmationDialog(
            unfollowing.map { link in
                FollowedProfileWords.stopFollowing(features.followedProfiles.first { $0.link == link }?.name ?? link)
            } ?? "",
            isPresented: Binding(get: { unfollowing != nil }, set: { if !$0 { unfollowing = nil } }),
            titleVisibility: .visible,
            presenting: unfollowing
        ) { link in
            Button("playlists.stop-following", role: .destructive) { features.unfollowProfile(link) }
        } message: { _ in
            Text(FollowedProfileWords.stoppingExplained)
        }
        .alert("playlists.create", isPresented: $naming) {
            PlaylistNameField(confirm: said("common.create")) { features.createPlaylist($0) }
        }
    }

    @ViewBuilder
    private func shelf(_ playlists: [MusicPlaylist], whole: Bool) -> some View {
        if typeSize.isAccessibilitySize {
            LazyVStack(alignment: .leading, spacing: 16) {
                if whole { favourites }
                ForEach(playlists, id: \.id) { playlist in
                    NavigationLink(value: Destination.playlist(playlist.id)) {
                        PlaylistShelfRow(playlist: playlist)
                    }
                    .buttonStyle(.plain)
                    .collectionActions(.playlist(playlist.id))
                }
                if playlists.isEmpty { beginning }
            }
        } else {
            LazyVGrid(
                columns: [GridItem(.adaptive(minimum: Self.narrowest), spacing: Self.between, alignment: .top)],
                spacing: 16
            ) {
                if whole { favourites }
                ForEach(playlists, id: \.id) { PlaylistCard(playlist: $0) }
                if playlists.isEmpty { beginning }
            }
        }
    }

    private var favourites: some View {
        NavigationLink(value: Destination.favourites) { FavouritesEntry() }
            .buttonStyle(.plain)
    }

    private var beginning: some View {
        Button { naming = true } label: {
            PlaylistsEntry(title: said("playlists.new"), detail: said("library.playlists.invitation"), symbol: "plus")
        }
        .buttonStyle(.plain)
    }
}

private struct FavouritesEntry: View {
    @Environment(Library.self) private var library

    var body: some View {
        PlaylistsEntry(
            title: said("favourites.title"),
            detail: said("counted.songs", library.favouriteTracks.count),
            symbol: "heart.fill",
            lit: true
        )
    }
}

private struct PlaylistsEntry: View {
    private static let coverCorner: CGFloat = 12

    @Environment(\.dynamicTypeSize) private var typeSize
    @ScaledMetric(relativeTo: .body) private var rowEdge: CGFloat = 56
    let title: String
    let detail: String
    let symbol: String
    var lit = false

    var body: some View {
        Group {
            if typeSize.isAccessibilitySize {
                HStack(spacing: 14) {
                    ShelfTile(symbol: symbol, lit: lit).frame(width: rowEdge, height: rowEdge)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(title).font(.body.weight(.medium))
                        Text(detail).font(.subheadline).foregroundStyle(.secondary)
                    }
                }
            } else {
                VStack(alignment: .leading, spacing: 4) {
                    Color.clear
                        .aspectRatio(1, contentMode: .fit)
                        .overlay { ShelfTile(symbol: symbol, corner: Self.coverCorner, lit: lit) }
                    Text(title).font(.subheadline.weight(.medium)).titleLines()
                    Text(detail).font(.caption).foregroundStyle(.secondary).titleLines(2)
                }
            }
        }
        .multilineTextAlignment(.leading)
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }
}

private struct PartyRow: View {
    private static let corner: CGFloat = 16

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Self.corner, style: .continuous)
        HStack(spacing: 14) {
            Image(systemName: "person.2.wave.2")
                .font(.title3.weight(.medium))
                .foregroundStyle(.tint)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text("library.party").font(.body.weight(.medium))
                Text("library.party.detail").font(.subheadline).foregroundStyle(.secondary)
            }
            Spacer(minLength: 0)
            Image(systemName: "chevron.forward")
                .font(.footnote.weight(.semibold))
                .foregroundStyle(.tertiary)
                .accessibilityHidden(true)
        }
        .multilineTextAlignment(.leading)
        .padding(14)
        .background(Color.cardGroundOnAPlainPage, in: shape)
        .contentShape(shape)
        .accessibilityElement(children: .combine)
    }
}

struct PlaylistCard: View {
    @Environment(Library.self) private var library
    let playlist: MusicPlaylist

    var body: some View {
        NavigationLink(value: Destination.playlist(playlist.id)) {
            VStack(alignment: .leading, spacing: 4) {
                Color.clear
                    .aspectRatio(1, contentMode: .fit)
                    .overlay { PlaylistArtwork(playlist: playlist, corner: 12) }
                Text(playlist.name)
                    .font(.subheadline.weight(.medium))
                    .titleLines()
                Text(detail)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .titleLines()
            }
            .contentShape(.rect)
            .accessibilityElement(children: .combine)
        }
        .buttonStyle(.plain)
        .collectionActions(.playlist(playlist.id))
    }

    private var detail: String {
        let shared = SharedPlaylistWords.kind(shared: library.features.together.shared(playlist.id)?.mayEdit, followed: playlist.followed)
        let kind = shared ?? (playlist.search == nil ? nil : said("playlist.saved-search"))
        return [kind, said("counted.songs", Int(playlist.songs))].compactMap { $0 }.joined(separator: " · ")
    }
}
