import ResonateLogic
import ResonateNative
import SwiftUI

struct BeyondContent: View {
    @Environment(Library.self) private var library
    let text: String
    @Binding var seeAll: OnlineSeeAll?

    var body: some View {
        let features = library.features
        let found = features.onlineFound
        let current = found.text == text

        if features.searching, !current {
            OnlinePending(line: asking)
        }
        switch found.answer {
        case .beyond(let beyond):
            answer(beyond, current: current)
        case .nobodyAsked where current:
            NobodyAsked()
        case .unanswered(let sentence) where current:
            ReadFailure(text: sentence ?? said("beyond.unanswered"), retry: features.askOnline).listRowSeparator(.hidden)
        default:
            EmptyView()
        }
        if features.searching, current {
            OnlinePending(line: asking)
        }
    }

    private var asking: String {
        library.features.onlineAsking.map { said("beyond.asking", $0.title) } ?? said("online.pending")
    }

    @ViewBuilder
    private func answer(_ found: SearchFound, current: Bool) -> some View {
        let features = library.features
        let settled = current && !features.searching
        if current, let unreached = found.unreachedLine {
            BeyondUnreached(line: unreached, retry: settled ? { features.askOnline() } : nil)
        }
        if found.isEmpty {
            if settled, found.standing != .refused { OnlineNothingFound(text: text) }
        } else {
            BeyondFrom(from: found.answeredBy)
            OfferedTopSections(found: found, seeAll: $seeAll)
            OnlineTopSections(found: found, leading: !found.offersAnything, seeAll: $seeAll)
        }
        if settled, let refusal = found.refusalShown {
            ReadFailure(text: refusal, retry: features.askOnline).listRowSeparator(.hidden)
        }
    }
}

private struct BeyondFrom: View {
    let from: SearchFrom

    var body: some View {
        Text(said("beyond.from", from.title))
            .font(.footnote)
            .foregroundStyle(Color.quiet)
            .listRowInsets(EdgeInsets(top: 2, leading: 16, bottom: 2, trailing: 16))
            .listRowSeparator(.hidden)
            .environment(\.defaultMinListRowHeight, 1)
    }
}

private struct BeyondUnreached: View {
    let line: String
    let retry: (() -> Void)?

    var body: some View {
        Group {
            if let retry {
                ReadFailure(text: line, retry: retry)
            } else {
                Label(line, systemImage: "exclamationmark.triangle").foregroundStyle(Color.quiet)
            }
        }
        .font(.subheadline)
        .listRowSeparator(.hidden)
    }
}

private struct NobodyAsked: View {
    var body: some View {
        NavigationLink(value: Destination.searchOrder) {
            Label("beyond.nobody", systemImage: SettingsPlace.searchOrder.symbol).foregroundStyle(Color.quiet)
        }
        .simultaneousGesture(TapGesture().onEnded { Keyboard.stow() })
        .listRowSeparator(.hidden)
        .accessibilityHint("beyond.nobody.hint")
    }
}

private struct OfferedTopSections: View {
    private static let topSongs = 5
    private static let topCollections = 6

    let found: SearchFound
    @Binding var seeAll: OnlineSeeAll?

    var body: some View {
        let songs = found.offeredSongs
        let albums = found.offeredAlbums
        let artists = found.offeredArtists
        if !songs.isEmpty {
            SearchSubheader(title: said("online.songs"), more: songs.count > Self.topSongs, first: true) {
                seeAll = .offeredSongs(found)
            }
            OfferedSongRows(found: found, shown: Self.topSongs)
        }
        if !albums.isEmpty {
            SearchSubheader(title: said("online.albums"), more: albums.count > Self.topCollections, first: songs.isEmpty) {
                seeAll = .offeredAlbums(albums)
            }
            OfferedAlbumShelf(albums: Array(albums.prefix(Self.topCollections)))
        }
        if !artists.isEmpty {
            SearchSubheader(
                title: said("online.artists"),
                more: artists.count > Self.topCollections,
                first: songs.isEmpty && albums.isEmpty
            ) {
                seeAll = .offeredArtists(artists)
            }
            OfferedArtistShelf(artists: Array(artists.prefix(Self.topCollections)))
        }
    }
}

private struct OfferedSongRows: View {
    @Environment(Library.self) private var library
    let found: SearchFound
    var shown = Int.max

    var body: some View {
        let songs = found.offeredSongs
        let uris = songs.map(\.song.uri)
        ForEach(songs.indices.prefix(shown), id: \.self) { index in
            OfferedSongRow(offer: songs[index], links: links(of: songs[index])) {
                Keyboard.stow()
                library.playServed(uris, at: index, shuffle: library.shuffled)
            }
            .listRowSeparator(.hidden)
        }
    }

    private func links(of offer: ExploreSong) -> ServedLinks {
        ServedLinks(
            album: found.album(of: offer.song).map(ServedPlace.init),
            artist: found.artist(of: offer.song).map(ServedPlace.init),
            download: offer.downloads ? offer.download : nil
        )
    }
}

private struct OfferedSongRow: View {
    @Environment(Library.self) private var library
    let offer: ExploreSong
    let links: ServedLinks
    let play: () -> Void

    var body: some View {
        let downloads = library.features.downloads
        ServedSongRow(song: offer.song, links: links, play: play) {
            if offer.downloads {
                ExploreDownloadAction(title: offer.song.shownTitle, held: downloads.holds(offer.download)) {
                    downloads.enqueue([offer.download])
                }
            }
        }
    }
}

private struct OfferedAlbumShelf: View {
    @ScaledMetric(relativeTo: .subheadline) private var edge: CGFloat = 140
    let albums: [ServedAlbum]

    var body: some View {
        Shelf(spacing: 14) {
            ForEach(albums, id: \.uri) { album in
                NavigationLink(value: Destination.served(ServedPlace(album))) {
                    VStack(alignment: .leading, spacing: 4) {
                        ServedCoverView(uri: album.uri, cover: album.cover, edge: edge, corner: 10)
                        SearchCardCaption(title: Text(album.shownName), detail: Text(album.line))
                    }
                    .frame(width: edge, alignment: .leading)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .simultaneousGesture(TapGesture().onEnded { Keyboard.stow() })
                .servedActions(album.uri, station: album.station)
            }
        }
        .listRowInsets(EdgeInsets(top: 8, leading: 0, bottom: 8, trailing: 0))
        .listRowSeparator(.hidden)
    }
}

private struct OfferedArtistShelf: View {
    @ScaledMetric(relativeTo: .subheadline) private var edge: CGFloat = 96
    let artists: [ServedArtist]

    var body: some View {
        Shelf(spacing: 16) {
            ForEach(artists, id: \.uri) { artist in
                NavigationLink(value: Destination.served(ServedPlace(artist))) {
                    VStack(spacing: 6) {
                        ServedCoverView(uri: artist.uri, cover: artist.cover, edge: edge, circle: true)
                        SearchCardCaption(title: Text(artist.shownName), detail: Text(artist.line ?? ""), centered: true)
                    }
                    .frame(width: edge + 8)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .simultaneousGesture(TapGesture().onEnded { Keyboard.stow() })
                .servedActions(artist.uri)
            }
        }
        .listRowInsets(EdgeInsets(top: 8, leading: 0, bottom: 8, trailing: 0))
        .listRowSeparator(.hidden)
    }
}

struct OfferedSongsPage: View {
    let found: SearchFound

    var body: some View {
        List {
            OfferedSongRows(found: found).themedRows()
        }
        .listStyle(.plain)
        .navigationTitle("online.songs")
        .toolbar { ToolbarItem(placement: .topBarTrailing) { DownloadsButton() } }
        .downloadDestinationPrompt()
    }
}

struct OfferedAlbumsPage: View {
    let albums: [ServedAlbum]

    var body: some View {
        List(albums, id: \.uri) { album in
            NavigationLink(value: Destination.served(ServedPlace(album))) {
                ServedRow(uri: album.uri, cover: album.cover, title: album.shownName, detail: album.line)
            }
            .servedActions(album.uri, station: album.station)
            .themedRows()
        }
        .listStyle(.plain)
        .navigationTitle("online.albums")
    }
}

struct OfferedArtistsPage: View {
    let artists: [ServedArtist]

    var body: some View {
        List(artists, id: \.uri) { artist in
            NavigationLink(value: Destination.served(ServedPlace(artist))) {
                ServedRow(uri: artist.uri, cover: artist.cover, title: artist.shownName, detail: artist.line, circle: true)
            }
            .servedActions(artist.uri)
            .themedRows()
        }
        .listStyle(.plain)
        .navigationTitle("online.artists")
    }
}
