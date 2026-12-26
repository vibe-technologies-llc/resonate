import ResonateLogic
import ResonateNative
import SwiftUI

@MainActor
@Observable
final class LibraryAsks {
    var searching = false
    var namingPlaylist = false
    var importingPlaylist = false
    var unfollowing: String?
}

struct LibraryMasthead: View {
    @Environment(SelectedSongs.self) private var selected

    var body: some View {
        Group {
            if selected.selecting {
                SelectionMasthead()
            } else {
                ShelfWords()
            }
        }
        .frame(minHeight: 44)
        .padding(.top, 4)
        .background { MastheadGround() }
    }
}

private struct MastheadGround: View {
    var body: some View {
        if !AppearanceState.shared.themedBackground {
            Color(.systemBackground)
                .ignoresSafeArea(edges: .top)
                .accessibilityHidden(true)
        }
    }
}

struct RowsFadeBelowMasthead: ViewModifier {
    private static let fade: CGFloat = 12

    let mastheadShown: Bool

    func body(content: Content) -> some View {
        if AppearanceState.shared.themedBackground {
            content.mask {
                VStack(spacing: 0) {
                    LinearGradient(colors: [mastheadShown ? .clear : .black, .black], startPoint: .top, endPoint: .bottom)
                        .frame(height: Self.fade)
                    Color.black
                }
                .ignoresSafeArea(edges: mastheadShown ? [.horizontal, .bottom] : .all)
            }
        } else {
            content
        }
    }
}

struct OpenBelowMasthead: Shape {
    private static let beyondAnyScreen: CGFloat = 4096

    let mastheadShown: Bool

    nonisolated func path(in rect: CGRect) -> Path {
        let top = mastheadShown ? rect.minY : rect.minY - Self.beyondAnyScreen
        return Path(CGRect(
            x: rect.minX - Self.beyondAnyScreen,
            y: top,
            width: rect.width + 2 * Self.beyondAnyScreen,
            height: rect.maxY + Self.beyondAnyScreen - top
        ))
    }
}

private struct SelectionMasthead: View {
    @Environment(SelectedSongs.self) private var selected

    var body: some View {
        HStack(spacing: 12) {
            Text(said("selection.count", selected.count))
                .font(.title2.weight(.heavy).monospacedDigit())
                .tracking(-0.5)
                .accessibilityAddTraits(.isHeader)
            Spacer(minLength: 0)
            Button("common.done") { selected.clear() }
                .font(.headline)
                .buttonStyle(.plain)
                .foregroundStyle(Color.worn)
                .touchTarget()
        }
        .padding(.horizontal, Measure.gutter)
    }
}

private struct ShelfWords: View {
    @Environment(Navigation.self) private var navigation
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        Group {
            if typeSize.isAccessibilitySize {
                scrolling(.title2)
            } else {
                ViewThatFits(in: .horizontal) {
                    words(.title2, spread: true).padding(.horizontal, Measure.gutter)
                    words(.title3, spread: true).padding(.horizontal, Measure.gutter)
                    scrolling(.title3)
                }
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("library.shelves.spoken")
        .accessibilityAddTraits(.isTabBar)
    }

    private func scrolling(_ style: Font.TextStyle) -> some View {
        ScrollViewReader { reader in
            ScrollView(.horizontal, showsIndicators: false) {
                words(style, spread: false).padding(.horizontal, Measure.gutter)
            }
            .onAppear { reader.scrollTo(navigation.libraryShelf, anchor: .center) }
            .onChange(of: navigation.libraryShelf) { _, now in reader.scrollTo(now, anchor: .center) }
        }
    }

    private func words(_ style: Font.TextStyle, spread: Bool) -> some View {
        HStack(spacing: 0) {
            ForEach(LibraryShelf.allCases) { shelf in
                let chosen = shelf == navigation.libraryShelf
                Button { navigation.choose(shelf) } label: {
                    Text(shelf.title)
                        .font(.system(style).weight(.heavy))
                        .tracking(-0.5)
                        .foregroundStyle(chosen ? Color.primary : Color.quiet)
                        .fixedSize()
                        .frame(minHeight: 44)
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(chosen ? .isSelected : [])
                .id(shelf)
                if spread, shelf != LibraryShelf.allCases.last {
                    Spacer(minLength: 10)
                } else if !spread {
                    Color.clear.frame(width: 16, height: 1)
                }
            }
        }
    }
}

struct LibraryBand: View {
    @Environment(Library.self) private var library
    @Environment(LibraryAsks.self) private var asks
    @Environment(LibrarySearchReveal.self) private var reveal
    @Environment(SelectedSongs.self) private var selected
    @Environment(\.accessibilityVoiceOverEnabled) private var voiceOver
    @Environment(\.dynamicTypeSize) private var typeSize
    let shelf: LibraryShelf

    var body: some View {
        let searching = asks.searching || !library.librarySearch.text.isEmpty
        VStack(spacing: 0) {
            Group {
                if searching {
                    LibrarySearchField(shelf: shelf)
                } else {
                    controls
                }
            }
            .frame(minHeight: 48)
            .padding(.horizontal, Measure.gutter)
            .padding(.top, 4)
            .padding(.bottom, 8)
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { reveal.measured(band: $0) }
            if searching { LibraryRecents(shelf: shelf).padding(.horizontal, Measure.gutter) }
        }
        .modifier(RaisedWithTheScroll(held: searching || voiceOver))
        .motion(Arrival.animation, value: searching)
    }

    @ViewBuilder
    private var controls: some View {
        if typeSize.isAccessibilitySize {
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 10) {
                    if !selected.selecting { LibraryLead(shelf: shelf) }
                    trailing
                }
                facts
            }
        } else {
            HStack(spacing: 10) {
                if !selected.selecting { LibraryLead(shelf: shelf) }
                facts
                trailing
            }
        }
    }

    @ViewBuilder
    private var facts: some View {
        if shelf == .playlists || !library.catalogEmpty {
            LibraryFacts(shelf: shelf).opacity(reveal.floating && !selected.selecting ? 0 : 1)
        }
    }

    @ViewBuilder
    private var trailing: some View {
        Spacer(minLength: 0)
        if selected.selecting {
            Button("selection.all") { selected.selectAll(library.tracks) }
                .font(.subheadline.weight(.semibold))
                .buttonStyle(.plain)
                .foregroundStyle(Color.worn)
                .touchTarget()
        } else {
            LibraryTools(shelf: shelf)
        }
    }
}

struct LibraryLead: View {
    @Environment(Library.self) private var library
    @Environment(LibraryAsks.self) private var asks
    let shelf: LibraryShelf

    var body: some View {
        switch shelf {
        case .songs where library.hasTracks:
            HStack(spacing: 8) {
                BandButton(title: said("common.play"), symbol: "play.fill", prominent: true) { library.play(library.tracks, at: 0) }
                BandButton(title: said("common.shuffle"), symbol: "shuffle") { library.shuffle(library.tracks) }
            }
        case .playlists:
            NewPlaylistMenu()
        case .songs, .albums, .artists:
            EmptyView()
        }
    }
}

private struct BandButton: View {
    static let edge: CGFloat = 44

    let title: String
    let symbol: String
    var prominent = false
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            BandGlyph(symbol: symbol).foregroundStyle(prominent ? Color.wornInk : Color.primary)
        }
        .buttonStyle(.plain)
        .glassEffect(prominent ? .regular.tint(Color.worn).interactive() : .regular.interactive(), in: .circle)
        .accessibilityLabel(title)
        .accessibilityShowsLargeContentViewer { Label(title, systemImage: symbol) }
    }
}

struct BandGlyph: View {
    let symbol: String
    var lit = false

    var body: some View {
        Image(systemName: symbol)
            .font(.system(.body).weight(.semibold))
            .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
            .foregroundStyle(lit ? AnyShapeStyle(Color.worn) : AnyShapeStyle(.foreground))
            .frame(width: 44, height: 44)
            .contentShape(.circle)
            .accessibilityHidden(true)
    }
}

private struct NewPlaylistMenu: View {
    @Environment(Library.self) private var library
    @Environment(LibraryAsks.self) private var asks

    var body: some View {
        Menu {
            Button("playlists.create", systemImage: "plus") { asks.namingPlaylist = true }
            Button("playlists.import-file", systemImage: "square.and.arrow.down") { asks.importingPlaylist = true }
            Button("playlists.paste-link", systemImage: "doc.on.clipboard") {
                library.features.together.accept(UIPasteboard.general.string ?? "")
            }
        } label: {
            BandGlyph(symbol: "plus").foregroundStyle(Color.primary)
        }
        .buttonStyle(.plain)
        .glassEffect(.regular.interactive(), in: .circle)
        .accessibilityLabel("playlists.new")
    }
}

struct LibraryFacts: View {
    @Environment(Library.self) private var library
    let shelf: LibraryShelf

    var body: some View {
        VStack(alignment: .leading, spacing: 1) {
            Text(count)
                .font(.subheadline.weight(.semibold))
                .monospacedDigit()
                .accessibilityAddTraits(.isHeader)
            if let detail { Text(detail).font(.caption).monospacedDigit().secondaryInk() }
        }
        .titleLines()
        .minimumScaleFactor(0.8)
        .accessibilityElement(children: .combine)
    }

    private var count: String {
        switch shelf {
        case .songs: said("counted.songs", library.tracks.count)
        case .albums: said("counted.albums", library.albums.count)
        case .artists: said("counted.artists", library.artists.count)
        case .playlists: said("counted.playlists", library.features.playlists.count)
        }
    }

    private var detail: String? {
        guard shelf == .songs else { return nil }
        let minutes = library.tracksLengthMs / 60_000
        guard minutes > 0 else { return nil }
        return minutes >= 60 ? said("collection.length.hours", Int(minutes / 60), Int(minutes % 60)) : said("collection.length.minutes", Int(minutes))
    }
}

struct LibraryTools: View {
    @Environment(Library.self) private var library
    @Environment(LibraryAsks.self) private var asks
    let shelf: LibraryShelf

    var body: some View {
        HStack(spacing: 0) {
            if !library.catalogEmpty || shelf == .playlists {
                Button {
                    asks.searching = true
                } label: {
                    BandGlyph(symbol: "magnifyingglass")
                }
                .accessibilityLabel("search.title")
                arranging
            }
            LibraryMoreMenu(shelf: shelf)
        }
        .buttonStyle(.plain)
        .foregroundStyle(Color.primary)
        .glassEffect(.regular.interactive(), in: .capsule)
    }

    @ViewBuilder
    private var arranging: some View {
        @Bindable var library = library
        switch shelf {
        case .songs:
            FilterMenu(includingOrder: true) { parts in
                BandGlyph(symbol: "line.3.horizontal.decrease", lit: parts > 0)
            }
            .accessibilityLabel("filter.title")
            .accessibilityValue(library.filter.order.title)
        case .albums, .artists:
            CollectionOrderMenu(shelf: shelf)
        case .playlists:
            if library.features.playlists.count > 1 { PlaylistOrderMenu(order: $library.playlistOrder) }
        }
    }
}

struct LibraryMoreMenu: View {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    @Environment(SelectedSongs.self) private var selected
    @Environment(LibraryAsks.self) private var asks
    @Environment(\.dynamicTypeSize) private var typeSize
    let shelf: LibraryShelf

    var body: some View {
        Menu {
            switch shelf {
            case .songs:
                if library.hasTracks {
                    Section { Button("library.select-songs", systemImage: "checkmark.circle") { selected.begin() } }
                }
            case .albums:
                if !typeSize.isAccessibilitySize { Section { albumsLayout } }
            case .artists:
                EmptyView()
            case .playlists:
                playlistsSection
            }
            LibraryMenuItems()
        } label: {
            BandGlyph(symbol: "ellipsis")
        }
        .accessibilityLabel("common.more")
    }

    private var albumsLayout: some View {
        let asRows = library.features.albumsAsRows
        return Button(said(asRows ? "library.albums.as-grid" : "library.albums.as-rows"), systemImage: asRows ? "square.grid.2x2" : "list.bullet") {
            library.features.showAlbums(asRows: !asRows)
        }
    }

    @ViewBuilder
    private var playlistsSection: some View {
        let features = library.features
        Section {
            if !features.playlists.isEmpty {
                Button("playlists.undo", systemImage: "arrow.uturn.backward") { features.undoPlaylistEdit() }
            }
            if !features.followedProfiles.isEmpty {
                Menu("playlists.followed-profiles", systemImage: "person.2") {
                    Section(FollowedProfileWords.stopFollowingHeading) {
                        ForEach(features.followedProfiles, id: \.link) { profile in
                            Button(FollowedProfileWords.followed(profile)) { asks.unfollowing = profile.link }
                        }
                    }
                }
            }
        }
    }
}
