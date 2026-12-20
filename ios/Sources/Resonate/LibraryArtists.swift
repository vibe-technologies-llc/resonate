import ResonateLogic
import ResonateNative
import SwiftUI

struct LibraryArtists: View {
    @Environment(Library.self) private var library

    var body: some View {
        if library.librarySearch.isAsked {
            LibraryFound(scope: .artists)
        } else {
            ArtistRows()
        }
    }
}

struct ArtistRows: View {
    @Environment(Library.self) private var library

    var body: some View {
        let artists = library.artists
        let runs = library.artistRuns
        List {
            ShelfHeader(title: said("counted.artists", artists.count)) {
                CollectionOrderMenu(shelf: .artists)
            }
            .listRowSeparator(.hidden)
            .themedRows()
            Group {
                if artists.isEmpty {
                    ShelfStanding(none: said("library.artists.none"), detail: said("library.artists.none.detail"), symbol: "music.mic")
                        .listRowSeparator(.hidden)
                } else if runs.isEmpty {
                    ForEach(artists, id: \.name) { ArtistRow(artist: $0) }
                } else {
                    ForEach(runs) { run in
                        Section {
                            ForEach(artists[artists.clamped(run.rows)], id: \.name) { ArtistRow(artist: $0) }
                        } header: {
                            Text(run.letter)
                        }
                        .sectionIndexLabel(run.indexed ? run.letter : nil)
                    }
                }
            }
            .themedRows()
        }
        .listStyle(.plain)
        .listSectionSpacing(0)
        .navigationLinkIndicatorVisibility(runs.isEmpty ? .automatic : .hidden)
        .revealsLibrarySearch()
        .listSectionIndexVisibility(.visible)
    }
}

private struct ArtistRow: View {
    @Environment(Library.self) private var library
    let artist: ArtistHit

    var body: some View {
        NavigationLink(value: artist.destination) {
            CollectionRow(track: library.artworkTrack(artist.artworkTrack), title: artist.shownName, detail: artist.detail, circle: true)
        }
        .collectionActions(.artist(artist.name))
    }
}
