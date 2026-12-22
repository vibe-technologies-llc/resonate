import ResonateLogic
import ResonateNative
import SwiftUI

enum SongsList {
    case searched
    case browsed
}

struct LibrarySongs: View {
    @Environment(Library.self) private var library

    var body: some View {
        let searching = library.librarySearch.isAsked
        Group {
            if searching {
                LibraryFound(scope: .songs)
                    .id(SongsList.searched)
            } else {
                SongsBrowsed()
                    .id(SongsList.browsed)
            }
        }
    }
}

struct SongsBrowsed: View {
    @Environment(Library.self) private var library
    @Environment(SelectedSongs.self) private var selected
    @State private var window = RowWindow()

    var body: some View {
        let tracks = library.tracks
        let selecting = selected.selecting
        List {
            FilterChips()
                .listRowSeparator(.hidden)
                .themedRows()
            listed(tracks)
                .themedRows()
        }
        .listStyle(.plain)
        .revealsLibrarySearch()
        .safeAreaBar(edge: .bottom, spacing: 0) {
            if selecting { SongSelectionBar() }
        }
        .onChange(of: library.filter) { window = RowWindow() }
        .onChange(of: tracks.count) {
            if selected.selecting { selected.retain(library.tracks) }
        }
    }

    @ViewBuilder
    private func listed(_ tracks: [Track]) -> some View {
        if tracks.isEmpty, !library.tracksRead {
            ProgressView()
                .frame(maxWidth: .infinity)
                .accessibilityLabel("library.reading")
                .listRowSeparator(.hidden)
        } else if tracks.isEmpty, library.filtering {
            ContentUnavailableView {
                Label("songs.filtered.none", systemImage: "line.3.horizontal.decrease.circle")
            } description: {
                Text("songs.filtered.none.detail")
            } actions: {
                Button("songs.filtered.reset") { library.setFilter(Library.everything) }
                    .buttonStyle(.glass)
            }
            .listRowSeparator(.hidden)
        } else {
            ForEach(tracks.prefix(window.shown(of: tracks.count)), id: \.id) { track in
                TrackRow(track: track) { library.play(tracks, selected: track) }
            }
            if window.holdsMore(than: tracks.count) {
                MoreRows { window.widen() }
            }
        }
    }
}
