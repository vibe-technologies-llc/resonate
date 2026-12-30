import ResonateLogic
import ResonateNative
import SwiftUI

extension AlbumHit {
    var destination: Destination { .album(key) }
}

extension ArtistHit {
    var destination: Destination { .artist(name) }
}

struct SearchResults: View, Equatable {
    private static let topSongs = 5
    private static let topCollections = 6

    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    let search: SearchModel
    @Binding var scope: SearchScope
    let chosen: () -> Void
    private let searched: ObjectIdentifier
    private let scopeShown: SearchScope

    init(
        search: SearchModel,
        scope: Binding<SearchScope>,
        chosen: @escaping () -> Void = {}
    ) {
        self.search = search
        _scope = scope
        self.chosen = chosen
        searched = ObjectIdentifier(search)
        scopeShown = scope.wrappedValue
    }

    nonisolated static func == (shown: SearchResults, other: SearchResults) -> Bool {
        shown.searched == other.searched && shown.scopeShown == other.scopeShown
    }

    var body: some View {
        if let invitation = search.invitation {
            InvitationFound(search: search, kind: invitation)
        } else {
            answer
        }
    }

    @ViewBuilder
    private var answer: some View {
        let found = search.found
        let query = search.answered

        if !found.reads.isEmpty || found.sung != nil {
            SearchHints(reads: found.reads, sung: found.sung) { search.text = $0 }
        }
        if search.matchedNothing {
            NothingFound(search: search, kind: scope == .albums ? "albums" : scope == .artists ? "artists" : "songs")
        } else if search.hasAnswer {
            switch scope {
            case .top: top(found, query)
            case .songs: songs(found, query)
            case .albums: albums(found, query)
            case .artists: artists(found, query)
            }
        }
    }

    @ViewBuilder
    private func top(_ found: LibrarySearch, _ query: String) -> some View {
        let hasSongs = !found.tracks.isEmpty
        if hasSongs {
            SearchSubheader(title: SearchScope.songs.label, more: found.trackCount > Self.topSongs, first: true) {
                scope = .songs
            }
            ForEach(found.tracks.prefix(Self.topSongs), id: \.id) { track in
                songRow(track, among: found.tracks, query)
            }
        }
        if !found.albums.isEmpty {
            SearchSubheader(title: SearchScope.albums.label, more: found.albums.count > Self.topCollections, first: !hasSongs) {
                scope = .albums
            }
            AlbumShelf(albums: Array(found.albums.prefix(Self.topCollections)), query: query, picked: picked)
        }
        if !found.artists.isEmpty {
            SearchSubheader(
                title: SearchScope.artists.label,
                more: found.artists.count > Self.topCollections,
                first: !hasSongs && found.albums.isEmpty
            ) {
                scope = .artists
            }
            ArtistShelf(artists: Array(found.artists.prefix(Self.topCollections)), query: query, picked: picked)
        }
    }

    @ViewBuilder
    private func songs(_ found: LibrarySearch, _ query: String) -> some View {
        SectionTitle(title: said("counted.songs", Int(found.trackCount)))
            .accessibilityAddTraits(.isHeader)
            .sectionTitleRow(first: true)
        ForEach(found.tracks, id: \.id) { track in
            songRow(track, among: found.tracks, query)
        }
        if search.hasMoreSongs {
            MoreSongs(search: search)
        }
    }

    @ViewBuilder
    private func albums(_ found: LibrarySearch, _ query: String) -> some View {
        if found.albums.isEmpty {
            NoneMatch(kind: "albums", query: query, symbol: "square.stack")
        }
        ForEach(found.albums, id: \.key) { album in
            Button { open(album.destination) } label: {
                CollectionRow(
                    track: library.artworkTrack(album.artworkTrack),
                    title: lit(album.shownTitle, by: query, in: .album),
                    detail: album.detail,
                    disclosed: true
                )
            }
            .buttonStyle(.plain)
            .collectionActions(.album(album.key), artist: album.artist)
        }
    }

    @ViewBuilder
    private func artists(_ found: LibrarySearch, _ query: String) -> some View {
        if found.artists.isEmpty {
            NoneMatch(kind: "artists", query: query, symbol: "music.mic")
        }
        ForEach(found.artists, id: \.name) { artist in
            Button { open(artist.destination) } label: {
                CollectionRow(
                    track: library.artworkTrack(artist.artworkTrack),
                    title: lit(artist.shownName, by: query, in: .artist),
                    detail: artist.detail,
                    circle: true,
                    disclosed: true
                )
            }
            .buttonStyle(.plain)
            .collectionActions(.artist(artist.name))
        }
    }

    private func songRow(_ track: Track, among tracks: [Track], _ query: String) -> some View {
        TrackRow(track: track, query: query) {
            chosen()
            search.remember()
            if library.shuffled {
                let everything = library.allTracks
                if let place = everything.firstIndex(where: { $0.id == track.id }) {
                    library.play(everything, at: place, shuffle: true)
                } else {
                    library.play(tracks, at: tracks.firstIndex { $0.id == track.id } ?? 0, shuffle: true)
                }
            } else {
                library.play(tracks, selected: track)
            }
        }
    }

    private func open(_ destination: Destination) {
        picked()
        navigation.open(destination)
    }

    private func picked() {
        chosen()
        search.remember()
    }
}

private struct MoreSongs: View {
    let search: SearchModel

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(said("search.showing-songs", search.found.tracks.count, Int(search.found.trackCount)))
                .font(.footnote)
                .foregroundStyle(Color.quiet)
            if search.loadingMore {
                ProgressView()
                    .frame(minHeight: 44)
                    .accessibilityLabel("search.show-more.pending")
            } else {
                Button { search.moreSongs() } label: {
                    Text("search.show-more").touchTarget()
                }
                .buttonStyle(.borderless)
            }
        }
        .listRowSeparator(.hidden)
    }
}

struct InvitationFound: View {
    @Environment(Library.self) private var library
    let search: SearchModel
    let kind: InvitationKind

    var body: some View {
        ContentUnavailableView {
            Label(TogetherWords.foundInSearch(kind), systemImage: "person.2.badge.plus")
        } description: {
            Text(TogetherWords.foundInSearchSays)
        } actions: {
            Button("common.join") {
                Keyboard.stow()
                library.features.together.arrive(search.query)
            }
            .buttonStyle(.borderedProminent)
            .disabled(library.features.together.joining)
        }
        .listRowSeparator(.hidden)
    }
}

@MainActor
enum Keyboard {
    static func stow() {
        UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
    }
}

struct SearchSubheader: View {
    let title: String
    let more: Bool
    var first = false
    let seeAll: () -> Void

    var body: some View {
        SeeAllHeader(title: title, more: more, seeAll: seeAll)
            .listRowInsets(EdgeInsets(top: first ? 4 : 22, leading: 16, bottom: 6, trailing: 16))
            .listRowSeparator(.hidden)
            .environment(\.defaultMinListRowHeight, 1)
    }
}

struct SeeAllHeader: View {
    let title: String
    let more: Bool
    let seeAll: () -> Void

    var body: some View {
        if more {
            Button(action: seeAll) { SectionTitle(title: title, opens: true) }
                .buttonStyle(.plain)
                .accessibilityAddTraits(.isHeader)
                .accessibilityHint(said("search.see-all.spoken", title.lowercased()))
        } else {
            SectionTitle(title: title).accessibilityAddTraits(.isHeader)
        }
    }
}

struct NoneMatch: View {
    let kind: String
    let query: String
    let symbol: String

    var body: some View {
        ContentUnavailableView(
            titled(said("common.quoted", query)),
            systemImage: symbol,
            description: Text("search.none.hint")
        )
        .listRowSeparator(.hidden)
        .announced(titled(query))
    }

    private func titled(_ query: String) -> String {
        switch kind {
        case "albums": said("search.none.albums", query)
        case "artists": said("search.none.artists", query)
        case "favourites": said("search.none.favourites", query)
        default: said("search.none.songs", query)
        }
    }
}

struct NothingFound: View {
    let search: SearchModel
    var kind = "songs"

    var body: some View {
        NoneMatch(kind: kind, query: search.answered, symbol: "magnifyingglass")
    }
}

struct SearchHints: View {
    let reads: [String]
    let sung: SungOffer?
    let search: (String) -> Void

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                if let sung {
                    Button { search(sung.query) } label: {
                        ShelfChip(title: said("search.sung-in", Int(sung.songs)), symbol: "quote.bubble", lit: true)
                    }
                    .buttonStyle(.plain)
                }
                if !reads.isEmpty {
                    SearchReadings(reads: reads)
                }
            }
            .padding(.horizontal, 16)
        }
        .listRowInsets(EdgeInsets(top: 6, leading: 0, bottom: 6, trailing: 0))
        .listRowSeparator(.hidden)
    }
}

struct SearchReadings: View {
    let reads: [String]

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: "line.3.horizontal.decrease")
                .font(.footnote.weight(.semibold))
                .foregroundStyle(Color.quiet)
                .accessibilityHidden(true)
            ForEach(reads.indices, id: \.self) { index in
                Text(reads[index])
                    .font(.footnote.monospaced())
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
                    .background(.quaternary, in: .capsule)
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityLabel(said("search.reads.spoken", reads.joined(separator: ", ")))
    }
}

struct SearchCardCaption: View {
    let title: Text
    let detail: Text
    var centered = false

    var body: some View {
        VStack(alignment: centered ? .center : .leading, spacing: 2) {
            title
                .font(.subheadline.weight(.medium))
                .reservedLines(2)
            detail
                .font(.caption)
                .foregroundStyle(Color.quiet)
                .reservedLines(1)
        }
        .multilineTextAlignment(centered ? .center : .leading)
        .frame(maxWidth: .infinity, alignment: centered ? .center : .leading)
        .accessibilityElement(children: .combine)
    }
}

struct AlbumShelf: View {
    @Environment(Library.self) private var library
    @ScaledMetric(relativeTo: .subheadline) private var edge: CGFloat = 140
    let albums: [AlbumHit]
    let query: String
    var picked: () -> Void = {}

    var body: some View {
        Shelf(spacing: 14) {
            ForEach(albums, id: \.key) { album in
                NavigationLink(value: album.destination) {
                    VStack(alignment: .leading, spacing: 4) {
                        ArtworkView(track: library.artworkTrack(album.artworkTrack), corner: 10)
                            .frame(width: edge, height: edge)
                        SearchCardCaption(
                            title: Text(lit(album.shownTitle, by: query, in: .album)),
                            detail: Text(lit(album.shownArtist, by: query, in: .artist))
                        )
                    }
                    .frame(width: edge, alignment: .leading)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .simultaneousGesture(TapGesture().onEnded { picked() })
                .collectionActions(.album(album.key), artist: album.artist)
            }
        }
        .listRowInsets(EdgeInsets(top: 8, leading: 0, bottom: 8, trailing: 0))
        .listRowSeparator(.hidden)
    }
}

struct ArtistShelf: View {
    @Environment(Library.self) private var library
    @ScaledMetric(relativeTo: .subheadline) private var edge: CGFloat = 96
    let artists: [ArtistHit]
    let query: String
    var picked: () -> Void = {}

    var body: some View {
        Shelf(spacing: 16) {
            ForEach(artists, id: \.name) { artist in
                NavigationLink(value: artist.destination) {
                    VStack(spacing: 6) {
                        ArtworkView(track: library.artworkTrack(artist.artworkTrack), circle: true)
                            .frame(width: edge, height: edge)
                        SearchCardCaption(
                            title: Text(lit(artist.shownName, by: query, in: .artist)),
                            detail: Text(said("counted.songs", Int(artist.songs))),
                            centered: true
                        )
                    }
                    .frame(width: edge + 8)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .simultaneousGesture(TapGesture().onEnded { picked() })
                .collectionActions(.artist(artist.name))
            }
        }
        .listRowInsets(EdgeInsets(top: 8, leading: 0, bottom: 8, trailing: 0))
        .listRowSeparator(.hidden)
    }
}
