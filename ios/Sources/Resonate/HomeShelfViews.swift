import ResonateLogic
import ResonateNative
import SwiftUI

struct HomeJumpBackIn: View {
    @ScaledMetric(relativeTo: .subheadline) private var edge: CGFloat = 124
    let albums: [JumpBackTile]

    var body: some View {
        if !albums.isEmpty {
            Section {
                Shelf(spacing: 14) {
                    ForEach(albums) { JumpBackCover(album: $0, edge: edge) }
                }
                .modifier(ShelfRow())
            } header: {
                SectionTitle(title: said("home.jump-back-in")).accessibilityAddTraits(.isHeader)
            }
        }
    }
}

private struct JumpBackCover: View {
    @Environment(Library.self) private var library
    let album: JumpBackTile
    let edge: CGFloat

    var body: some View {
        NavigationLink(value: album.destination) {
            VStack(alignment: .leading, spacing: 5) {
                ArtworkView(track: library.artworkTrack(album.cover.id) ?? album.cover, corner: Measure.coverCorner)
                    .frame(width: edge, height: edge)
                CoverWords(title: album.title, detail: album.artist)
            }
            .frame(width: edge, alignment: .leading)
            .contentShape(.rect)
            .accessibilityElement(children: .combine)
        }
        .buttonStyle(.plain)
        .collectionActions(.album(album.key), artist: album.artist)
    }
}

struct CoverWords: View {
    let title: String
    let detail: String

    var body: some View {
        VStack(alignment: .leading, spacing: 1) {
            Text(title).font(.subheadline.weight(.semibold)).titleLines()
            Text(detail).font(.caption).foregroundStyle(Color.quiet).titleLines()
        }
    }
}

struct ShelfRow: ViewModifier {
    func body(content: Content) -> some View {
        content.listRowInsets(EdgeInsets(top: 4, leading: 0, bottom: 4, trailing: 0))
    }
}

struct HomeMixes: View {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    @ScaledMetric(relativeTo: .subheadline) private var cardWidth: CGFloat = 160
    let offered: OfferedMixes

    var body: some View {
        let mixes = offered.home
        if !mixes.isEmpty {
            Section {
                Shelf(spacing: 14) {
                    ForEach(mixes) { mix in
                        SuggestedMixCard(
                            mix: mix,
                            covers: (offered.covers[mix.id] ?? []).compactMap { library.artworkTrack($0) },
                            shelved: true,
                            open: { navigation.open(.mix(mix.id)) }
                        )
                        .frame(width: cardWidth)
                    }
                }
                .listRowInsets(EdgeInsets(top: 8, leading: 0, bottom: 8, trailing: 0))
                .listRowSeparator(.hidden)
            } header: {
                SeeAllPageHeader(title: said("home.made-for-you"), more: true, page: .suggestions)
            }
        }
    }
}

struct HomeRecentlyAdded: View {
    private static let widest: CGFloat = 260

    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    @ScaledMetric(relativeTo: .title3) private var edge: CGFloat = 200
    let albums: [AlbumHit]

    var body: some View {
        if !albums.isEmpty {
            Section {
                HomeCarousel {
                    ForEach(albums, id: \.key) { album in
                        RecentAlbumCard(album: album, edge: min(edge, Self.widest))
                    }
                }
            } header: {
                SeeAllHeader(title: said("home.recently-added"), more: true) {
                    navigation.showLibrary(.albums(by: .added), in: library)
                }
            }
        }
    }
}

private struct HomeCarousel<Cards: View>: View {
    @Environment(\.dynamicTypeSize) private var typeSize
    @ViewBuilder let cards: Cards

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            if typeSize.isAccessibilitySize {
                HStack(alignment: .top, spacing: 14) { cards }
                    .scrollTargetLayout()
            } else {
                LazyHStack(alignment: .top, spacing: 14) { cards }
                    .scrollTargetLayout()
            }
        }
        .scrollTargetBehavior(.viewAligned)
        .contentMargins(.horizontal, 16, for: .scrollContent)
        .listRowInsets(EdgeInsets(top: 8, leading: 0, bottom: 8, trailing: 0))
        .listRowSeparator(.hidden)
    }
}

struct RecentAlbumCard: View {
    @Environment(Library.self) private var library
    let album: AlbumHit
    let edge: CGFloat

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            ZStack(alignment: .bottomTrailing) {
                NavigationLink(value: album.destination) {
                    ArtworkView(track: library.artworkTrack(album.artworkTrack), corner: Measure.coverCorner)
                        .frame(width: edge, height: edge)
                }
                .buttonStyle(.plain)
                .accessibilityHidden(true)
                PlayCollectionButton(named: album.shownTitle, source: .album(album.key))
                    .padding(10)
            }
            NavigationLink(value: album.destination) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(album.shownTitle)
                        .font(.subheadline.weight(.semibold))
                        .titleLines()
                    Text(album.byline)
                        .font(.caption)
                        .foregroundStyle(Color.quiet)
                        .titleLines()
                }
                .frame(width: edge, alignment: .leading)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
        }
        .collectionActions(.album(album.key), artist: album.variousArtists ? nil : album.artist)
    }
}

struct CardPlayButton: View {
    let named: String
    let play: () -> Void

    var body: some View {
        Button(action: play) {
            Label(said("mix.play.named", named), systemImage: "play.fill")
                .labelStyle(.iconOnly)
                .font(.headline)
                .foregroundStyle(.primary)
                .frame(minWidth: 44, minHeight: 44)
                .contentShape(.circle)
        }
        .buttonStyle(.plain)
        .glassEffect(.regular.interactive(), in: .circle)
    }
}

struct PlayCollectionButton: View {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    let named: String
    let source: CollectionSource

    var body: some View {
        CardPlayButton(named: named, play: play)
    }

    private func play() {
        let source = source
        Task {
            do {
                let native = try await library.player()
                let tracks = try await Work.onScreen { try source.tracks(native) }
                guard !tracks.isEmpty else { return }
                navigation.feelQueued()
                library.play(tracks, at: 0)
            } catch {
                library.report(error)
            }
        }
    }
}

struct HomePlayedArtists: View {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    @ScaledMetric(relativeTo: .subheadline) private var edge: CGFloat = 96
    let artists: [PlayedArtist]

    var body: some View {
        if !artists.isEmpty {
            Section {
                Shelf(spacing: 16) {
                    ForEach(artists) { artist in
                        NavigationLink(value: Destination.artist(artist.name)) {
                            VStack(spacing: 6) {
                                ArtworkView(track: artist.cover.map { library.artworkTrack($0.id) ?? $0 }, circle: true)
                                    .frame(width: edge, height: edge)
                                Text(artist.name.isEmpty ? said("library.unknown.artist") : artist.name)
                                    .font(.subheadline.weight(.medium))
                                    .titleLines()
                                Text(said("counted.plays", Int(artist.plays)))
                                    .font(.caption)
                                    .foregroundStyle(Color.quiet)
                            }
                            .frame(width: edge + 8)
                            .contentShape(.rect)
                        }
                        .buttonStyle(.plain)
                        .collectionActions(.artist(artist.name))
                    }
                }
                .listRowInsets(EdgeInsets(top: 8, leading: 0, bottom: 8, trailing: 0))
                .listRowSeparator(.hidden)
            } header: {
                SeeAllHeader(title: said("home.artists"), more: true) {
                    navigation.showLibrary(.artists(by: .plays), in: library)
                }
            }
        }
    }
}
