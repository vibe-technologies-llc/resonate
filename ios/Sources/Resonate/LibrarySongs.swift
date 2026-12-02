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
        .toolbar { SongsToolbar(searching: searching) }
    }
}

private struct SongsToolbar: ToolbarContent {
    @Environment(Library.self) private var library
    @Environment(SelectedSongs.self) private var selected
    let searching: Bool

    var body: some ToolbarContent {
        if selected.selecting {
            ToolbarItem(placement: .topBarLeading) {
                Button("selection.clear", systemImage: "xmark") { selected.clear() }
            }
            ToolbarItem(placement: .topBarTrailing) {
                Button("selection.all") { selected.selectAll(library.tracks) }
            }
        } else {
            if !library.tracks.isEmpty {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("common.select", systemImage: "checkmark.circle") { selected.begin() }
                        .disabled(searching)
                }
                ToolbarSpacer(.fixed, placement: .topBarTrailing)
            }
            LibraryToolbar()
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
            SongsLead(playable: !tracks.isEmpty)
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

struct SongsLead: View {
    @Environment(Library.self) private var library
    @Environment(SelectedSongs.self) private var selected
    let playable: Bool

    var body: some View {
        if playable, !selected.selecting {
            HStack(spacing: 12) {
                CollectionAction(title: said("common.play"), symbol: "play.fill", prominent: true) {
                    library.play(library.tracks, at: 0)
                }
                CollectionAction(title: said("common.shuffle"), symbol: "shuffle", prominent: false) {
                    library.shuffle(library.tracks)
                }
            }
            .listRowInsets(EdgeInsets(top: 12, leading: 16, bottom: 8, trailing: 16))
        }
        ShelfHeader(title: said("counted.songs", library.tracks.count), detail: length) {
            SongOrderButton(ordering: ordering, asChip: true)
            FilterButton()
        }
        .listRowInsets(EdgeInsets(top: 8, leading: 16, bottom: 8, trailing: 16))
        FilterChips()
    }

    private var length: String? {
        let minutes = library.tracksLengthMs / 60_000
        guard minutes > 0 else { return nil }
        return minutes >= 60 ? said("collection.length.hours", Int(minutes / 60), Int(minutes % 60)) : said("collection.length.minutes", Int(minutes))
    }

    private var ordering: Binding<SongOrdering> {
        Binding(
            get: { SongOrdering(order: library.filter.order, descending: library.filter.descending) },
            set: { chosen in
                var filter = library.filter
                filter.order = chosen.order
                filter.descending = chosen.descending
                library.setFilter(filter)
            }
        )
    }
}
