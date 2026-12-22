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
            Group {
                if artists.isEmpty {
                    ShelfStanding(none: said("library.artists.none"), detail: said("library.artists.none.detail"), symbol: "music.mic")
                } else if runs.isEmpty {
                    ForEach(artists, id: \.name) { ArtistRow(artist: $0) }
                } else {
                    ForEach(runs) { run in
                        Section {
                            ShelfLetter(letter: run.letter)
                            ForEach(artists[artists.clamped(run.rows)], id: \.name) { ArtistRow(artist: $0) }
                        }
                        .sectionIndexLabel(run.indexed ? run.letter : nil)
                    }
                }
            }
            .listRowSeparator(.hidden)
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
        .songRowInsets()
        .collectionActions(.artist(artist.name))
    }
}
