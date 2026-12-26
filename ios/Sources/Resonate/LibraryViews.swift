import ResonateLogic
import ResonateNative
import SwiftUI

struct LibraryView: View {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    let arrangement: LibraryArrangement
    @State private var selected = SelectedSongs()
    @State private var asks = LibraryAsks()
    @State private var reveal = LibrarySearchReveal()

    var body: some View {
        let search = library.librarySearch
        let shelf = navigation.libraryShelf
        let mastheadShown = arrangement == .stack || selected.selecting
        ZStack(alignment: .top) {
            LibraryShelfContent(shelf: shelf)
                .modifier(RowsFadeBelowMasthead(mastheadShown: mastheadShown))
            LibraryBand(shelf: shelf)
                .clipShape(OpenBelowMasthead(mastheadShown: mastheadShown))
        }
        .safeAreaBar(edge: .top, spacing: 0) {
            if mastheadShown { LibraryMasthead() }
        }
        .scrollEdgeEffectHidden(true, for: .top)
        .environment(reveal)
        .environment(asks)
        .toolbarVisibility(arrangement == .stack ? .hidden : .automatic, for: .navigationBar)
        .refreshable {
            library.rescan()
            library.features.loadPlaylists()
        }
        .modifier(LibraryTitled(arrangement: arrangement, shelf: shelf))
        .environment(selected)
        .onAppear {
            search.recallRecents()
            library.features.loadPlaylists()
        }
        .onChange(of: shelf) {
            selected.clear()
            reveal.startOver()
        }
        .task { await LabStage.show(in: library, asks: asks, selected: selected) }
        .onChange(of: library.filter) { selected.clear() }
        .onChange(of: search.isAsked) { selected.clear() }
        .onChange(of: library.catalogEmpty) { selected.clear() }
    }
}

struct ScrollPlace: Equatable {
    let offset: Double
    let range: Double
}

@MainActor
@Observable
final class LibrarySearchReveal {
    private(set) var shown = false
    private(set) var band: CGFloat = 0
    private(set) var raised: CGFloat = 0
    private(set) var floating = false
    private static let floatsPast = 12.0

    @ObservationIgnored private var reveal = SearchReveal()

    func scrolled(_ place: ScrollPlace) {
        reveal.scrolled(to: place.offset, within: place.range)
        let over = place.offset > Self.floatsPast
        if floating != over { floating = over }
        if shown != reveal.shown { shown = reveal.shown }
        raise()
    }

    func startOver() {
        reveal.startOver()
        if shown { shown = false }
        raise()
    }

    func measured(band height: CGFloat) {
        if band != height { band = height }
        raise()
    }

    private func raise() {
        let now = CGFloat(reveal.raised(within: Double(band)))
        if raised != now { raised = now }
    }
}

private struct RevealsLibrarySearch: ViewModifier {
    private static let bandCeiling = 120.0
    private static let deepStep = 8.0

    @Environment(LibrarySearchReveal.self) private var reveal: LibrarySearchReveal?

    func body(content: Content) -> some View {
        content
            .contentMargins(.top, reveal?.band ?? 0, for: .scrollContent)
            .onScrollGeometryChange(for: ScrollPlace.self) { geometry in
                let insets = geometry.contentInsets
                let raw = Double(geometry.contentOffset.y + insets.top)
                let offset = raw > Self.bandCeiling ? (raw / Self.deepStep).rounded() * Self.deepStep : raw.rounded()
                let range = Double(geometry.contentSize.height + insets.top + insets.bottom - geometry.containerSize.height).rounded()
                return ScrollPlace(offset: offset, range: range)
            } action: { _, place in
                reveal?.scrolled(place)
            }
    }
}

extension View {
    func revealsLibrarySearch() -> some View {
        modifier(RevealsLibrarySearch())
    }
}

struct RaisedWithTheScroll: ViewModifier {
    private static let slides: Animation = .spring(duration: 0.32, bounce: 0)

    @Environment(LibrarySearchReveal.self) private var reveal
    let held: Bool

    func body(content: Content) -> some View {
        let raised = held ? 0 : reveal.raised
        let shown = held || reveal.shown || raised < reveal.band
        let showing = reveal.band > 0 ? 1 - raised / reveal.band : (shown ? 1 : 0)
        content
            .offset(y: -raised)
            .opacity(showing)
            .allowsHitTesting(raised < reveal.band / 2)
            .accessibilityHidden(!shown)
            .motion(Self.slides, calm: Arrival.animation, value: held || reveal.shown)
    }
}

struct LibrarySearchField: View {
    @Environment(Library.self) private var library
    @Environment(LibraryAsks.self) private var asks
    @FocusState private var focused: Bool
    let shelf: LibraryShelf

    var body: some View {
        @Bindable var search = library.librarySearch
        HStack(spacing: 10) {
            HStack(spacing: 8) {
                Image(systemName: "magnifyingglass")
                    .font(.body.weight(.semibold))
                    .foregroundStyle(Color.quiet)
                    .accessibilityHidden(true)
                TextField(prompt, text: $search.text)
                    .focused($focused)
                    .submitLabel(.search)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .onSubmit { if shelf != .playlists { search.remember() } }
                if !search.text.isEmpty {
                    Button {
                        search.text = ""
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                            .foregroundStyle(Color.quiet)
                            .touchTarget()
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("library.search.clear")
                }
            }
            .padding(.leading, 14)
            .padding(.trailing, search.text.isEmpty ? 14 : 0)
            .frame(minHeight: 44)
            .background {
                Button { focused = true } label: {
                    Color.clear.contentShape(.capsule)
                }
                .buttonStyle(.plain)
                .accessibilityHidden(true)
            }
            .glassEffect(.regular.interactive(), in: .capsule)
            if asks.searching || !search.text.isEmpty {
                Button("common.cancel") {
                    search.text = ""
                    focused = false
                    asks.searching = false
                }
                .buttonStyle(.plain)
                .font(.body.weight(.medium))
                .foregroundStyle(Color.worn)
                .touchTarget()
            }
        }
        .onAppear { if asks.searching { focused = true } }
        .onChange(of: focused) { _, now in if now { asks.searching = true } }
        .onChange(of: search.text.isEmpty) { _, empty in if !empty { asks.searching = true } }
    }

    private var prompt: String {
        switch shelf {
        case .songs: said("library.search.songs")
        case .albums: said("library.search.albums")
        case .artists: said("library.search.artists")
        case .playlists: said("library.search.playlists")
        }
    }
}

struct LibraryRecents: View {
    private static let shown = 6

    @Environment(Library.self) private var library
    let shelf: LibraryShelf

    var body: some View {
        let search = library.librarySearch
        if search.text.isEmpty, !search.recents.isEmpty { recents(search) }
    }

    private func recents(_ search: SearchModel) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text("search.recents")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(Color.quiet)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Button { search.forgetRecents() } label: {
                    Text("search.recents.clear-short").touchTarget()
                }
                .buttonStyle(.plain)
                .font(.subheadline)
                .foregroundStyle(Color.worn)
            }
            .padding(.leading, 16)
            .padding(.trailing, 8)
            ForEach(search.recents.prefix(Self.shown), id: \.self) { recent in
                Button {
                    search.text = recent
                    if shelf != .playlists { search.remember() }
                } label: {
                    Label {
                        Text(recent).foregroundStyle(.primary).lineLimit(1)
                    } icon: {
                        Image(systemName: "clock.arrow.circlepath").foregroundStyle(Color.quiet).accessibilityHidden(true)
                    }
                    .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                    .padding(.horizontal, 16)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
            }
        }
        .padding(.vertical, 6)
        .glassEffect(.regular, in: .rect(cornerRadius: 22, style: .continuous))
    }
}

private struct LibraryTitled: ViewModifier {
    let arrangement: LibraryArrangement
    let shelf: LibraryShelf

    func body(content: Content) -> some View {
        content
            .navigationTitle(arrangement == .split ? shelf.title : said("library.title"))
            .navigationBarTitleDisplayMode(.inline)
    }
}

struct LibraryShelfContent: View {
    @Environment(Library.self) private var library
    let shelf: LibraryShelf

    var body: some View {
        Group {
            switch shelf {
            case .playlists:
                LibraryPlaylists()
            case _ where library.catalogEmpty:
                List { EmptyLibrary().themedRows() }
                    .listStyle(.plain)
                    .revealsLibrarySearch()
            case .songs:
                LibrarySongs()
            case .albums:
                LibraryAlbums()
            case .artists:
                LibraryArtists()
            }
        }
        .transaction(value: shelf) { $0.animation = nil }
    }
}

struct LibraryFound: View {
    @Environment(Library.self) private var library
    let scope: SearchScope

    var body: some View {
        let search = library.librarySearch
        List {
            SearchResults(search: search, scope: .constant(scope)) { Keyboard.stow() }.themedRows()
        }
        .listStyle(.plain)
        .scrollDismissesKeyboard(.immediately)
        .revealsLibrarySearch()
        .environment(SelectedSongs?.none)
    }
}

struct ShelfLetter: View {
    let letter: String

    var body: some View {
        Text(letter)
            .font(.title3.weight(.heavy))
            .foregroundStyle(Color.primary)
            .accessibilityAddTraits(.isHeader)
            .songRowInsets()
    }
}

struct ShelfStanding: View {
    @Environment(Library.self) private var library
    let none: String
    let detail: String
    let symbol: String

    var body: some View {
        if let unread = library.collectionsUnread {
            ReadFailure(text: unread) { library.reloadCollections() }
        } else if !library.collectionsRead {
            ProgressView()
                .frame(maxWidth: .infinity)
                .accessibilityLabel("library.reading")
        } else {
            ContentUnavailableView(none, systemImage: symbol, description: Text(detail))
        }
    }
}
