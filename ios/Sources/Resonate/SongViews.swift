import ResonateLogic
import ResonateNative
import SwiftUI

extension Track {
    var albumPage: Destination? { isServed ? nil : albumKey(album: album, artist: artist, albumArtist: albumArtist).map(Destination.album) }
}

struct MoreRows: View {
    let widen: () -> Void

    var body: some View {
        ProgressView()
            .frame(maxWidth: .infinity)
            .accessibilityLabel("songs.more.reading")
            .listRowSeparator(.hidden)
            .onAppear(perform: widen)
    }
}

struct OrderOption<Order: Hashable>: View {
    @Binding var selection: Order
    let order: Order
    let title: String
    let symbol: String

    var body: some View {
        let chosen = selection == order
        Button {
            selection = order
        } label: {
            Label(title, systemImage: chosen ? "checkmark" : symbol)
        }
        .accessibilityAddTraits(chosen ? .isSelected : [])
    }
}

struct DescendingOption: View {
    @Binding var descending: Bool

    var body: some View {
        Section {
            Toggle("filter.descending", systemImage: "arrow.down", isOn: $descending)
        }
    }
}

extension CollectionOrder {
    var symbol: String {
        switch self {
        case .alphabetical: "textformat"
        case .artist: "music.mic"
        case .year: "calendar"
        case .added: "clock"
        case .plays: "chart.bar"
        }
    }

    var title: String {
        switch self {
        case .alphabetical: said("collections.order.name")
        case .artist: said("collections.order.artist")
        case .year: said("collections.order.year")
        case .added: said("collections.order.added")
        case .plays: said("collections.order.plays")
        }
    }
}

struct CollectionOrderMenu: View {
    @Environment(Library.self) private var library
    let shelf: LibraryShelf

    var body: some View {
        @Bindable var library = library
        let order = shelf == .albums ? $library.albumOrder : $library.artistOrder
        Menu {
            ForEach(shelf.orders, id: \.self) { offered in
                OrderOption(selection: order, order: offered, title: offered.title, symbol: offered.symbol)
            }
        } label: {
            BandGlyph(symbol: "arrow.up.arrow.down")
        }
        .accessibilityLabel("filter.sort-by")
        .accessibilityValue(order.wrappedValue.title)
    }
}

struct SongOrderMenu: View {
    @Binding var ordering: SongOrdering

    var body: some View {
        let title = ordering.order.title
        Menu {
            ForEach(FilterChip.orderNames, id: \.1) { order, title in
                OrderOption(selection: $ordering.order, order: order, title: title, symbol: order.symbol)
            }
            DescendingOption(descending: $ordering.descending)
        } label: {
            Label("filter.sort-by", systemImage: "arrow.up.arrow.down")
        }
        .accessibilityLabel("filter.sort-by")
        .accessibilityValue(ordering.descending ? said("order.descending", title) : said("order.ascending", title))
    }
}

struct PlaylistOrderMenu: View {
    @Binding var order: PlaylistOrder

    var body: some View {
        Menu {
            ForEach(PlaylistOrder.allCases, id: \.self) { option in
                OrderOption(selection: $order, order: option, title: option.title, symbol: option.symbol)
            }
        } label: {
            BandGlyph(symbol: "arrow.up.arrow.down")
        }
        .accessibilityLabel("filter.sort-by")
        .accessibilityValue(order.title)
    }
}

struct ShelfChip: View {
    @ScaledMetric(relativeTo: .subheadline) private var height: CGFloat = 34
    let title: String
    let symbol: String
    var opens = false
    var lit = false

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: symbol)
                .font(.footnote.weight(.semibold))
                .accessibilityHidden(true)
            Text(title)
                .multilineTextAlignment(.leading)
                .lineLimit(nil)
                .fixedSize(horizontal: false, vertical: true)
            if opens {
                Image(systemName: "chevron.down")
                    .font(.caption2.weight(.bold))
                    .foregroundStyle(Color.quiet)
                    .accessibilityHidden(true)
            }
        }
        .font(.subheadline.weight(.medium))
        .foregroundStyle(lit ? AnyShapeStyle(.tint) : AnyShapeStyle(.primary))
        .padding(.horizontal, 12)
        .frame(minHeight: height)
        .background(.quaternary, in: .capsule)
        .touchTarget()
    }
}

struct FilterChips: View {
    @Environment(Library.self) private var library

    var body: some View {
        let filter = library.filter
        let chips = FilterChip.parts(of: filter)
        if !chips.isEmpty {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(chips) { chip in
                        Button { library.setFilter(chip.cleared(from: filter)) } label: {
                            FilterToken(label: chip.label)
                        }
                        .buttonStyle(.borderless)
                        .touchTarget()
                        .accessibilityLabel(said("filter.chip.remove", chip.label))
                        .accessibilityInputLabels([chip.label, said("filter.chip.remove.spoken", chip.label)])
                    }
                    Button("library.filters.clear") { library.setFilter(chips.reduce(filter) { $1.cleared(from: $0) }) }
                        .font(.footnote.weight(.medium))
                        .buttonStyle(.borderless)
                        .touchTarget()
                }
                .padding(.horizontal, 16)
            }
            .scrollClipDisabled()
            .listRowInsets(EdgeInsets(top: 0, leading: 0, bottom: 6, trailing: 0))
        }
    }
}

struct FilterToken: View {
    let label: String

    var body: some View {
        HStack(spacing: 4) {
            Text(label).titleLines()
            Image(systemName: "xmark")
                .font(.caption2.weight(.bold))
                .foregroundStyle(Color.quiet)
                .accessibilityHidden(true)
        }
        .font(.footnote.weight(.medium))
        .foregroundStyle(.primary)
        .padding(.horizontal, 10)
        .padding(.vertical, 5)
        .background(.quaternary, in: .capsule)
        .contentShape(.capsule)
    }
}

struct FilterNames: Equatable, Sendable {
    var genres: [String] = []
    var artists: [String] = []
    var albums: [String] = []

    nonisolated static func distinct(_ names: [String]) -> [String] {
        var seen = Set<String>()
        var folded = Set<String>()
        return names
            .filter { !$0.isEmpty && seen.insert($0).inserted && folded.insert($0.searchFolded).inserted }
            .sorted { $0.localizedStandardCompare($1) == .orderedAscending }
    }
}

@MainActor
private enum FilterNamesMemory {
    private static var kept: (epoch: Int, names: FilterNames)?

    static func recalled(epoch: Int) -> FilterNames? {
        kept?.epoch == epoch ? kept?.names : nil
    }

    static func remember(_ names: FilterNames, epoch: Int) {
        kept = (epoch, names)
    }
}

private struct FilterNamesReader: View {
    private static let settle: Duration = .milliseconds(300)

    @Environment(Library.self) private var library
    @Binding var names: FilterNames

    var body: some View {
        Color.clear
            .task(id: library.catalogEpoch) {
                let epoch = library.catalogEpoch
                if let recalled = FilterNamesMemory.recalled(epoch: epoch) {
                    if recalled != names { names = recalled }
                    return
                }
                if names != FilterNames() {
                    try? await Task.sleep(for: Self.settle)
                    guard !Task.isCancelled else { return }
                }
                let tracks = library.allTracks
                let albums = library.albums
                let read = await Task.detached(priority: .utility) {
                    FilterNames(
                        genres: FilterNames.distinct(tracks.map(\.genre)),
                        artists: FilterNames.distinct(tracks.map(\.artist)),
                        albums: FilterNames.distinct(albums.map(\.title))
                    )
                }.value
                guard !Task.isCancelled else { return }
                FilterNamesMemory.remember(read, epoch: epoch)
                if read != names { names = read }
            }
    }
}

private struct FilterChoiceOption: View {
    @Binding var choice: String
    let value: String
    let title: String

    var body: some View {
        let chosen = choice == value
        Button {
            if choice != value { choice = value }
        } label: {
            if chosen {
                Label(title, systemImage: "checkmark")
            } else {
                Text(title)
            }
        }
        .accessibilityAddTraits(chosen ? .isSelected : [])
    }
}

private struct FilterChoiceMenu: View {
    let title: String
    let activeTitle: String
    let symbol: String
    @Binding var choice: String
    let names: [String]

    var body: some View {
        Menu {
            FilterChoiceOption(choice: $choice, value: "", title: said("filter.any"))
            if !choice.isEmpty, !names.contains(choice) {
                FilterChoiceOption(choice: $choice, value: choice, title: choice)
            }
            ForEach(names, id: \.self) { name in
                FilterChoiceOption(choice: $choice, value: name, title: name)
            }
        } label: {
            Label(choice.isEmpty ? title : activeTitle, systemImage: symbol)
        }
    }
}

struct FilterMenu<Trigger: View>: View {
    private static var bitDepths: [UInt32] { [0, 8, 16, 24, 32] }

    @Environment(Library.self) private var library
    @State private var names = FilterNames()
    let includingOrder: Bool
    private let trigger: (Int) -> Trigger

    init(includingOrder: Bool = false, @ViewBuilder trigger: @escaping (Int) -> Trigger) {
        self.includingOrder = includingOrder
        self.trigger = trigger
    }

    var body: some View {
        let filter = library.filter
        let parts = FilterChip.parts(of: filter)
        let canReset = includingOrder ? filter != SongBrowsing.defaultFilter : !parts.isEmpty
        Menu {
            Section {
                Toggle("filter.favourites-only", systemImage: "heart", isOn: binding(\.favourites))
                Toggle("filter.unplayed-only", systemImage: "play.slash", isOn: binding(\.unplayed))
                Toggle("filter.high-resolution-only", systemImage: "waveform", isOn: highResolution)
            }
            Section {
                if !names.genres.isEmpty || !filter.genre.isEmpty {
                    FilterChoiceMenu(
                        title: said("filter.genre"),
                        activeTitle: said("filter.chip.genre", filter.genre),
                        symbol: "guitars",
                        choice: binding(\.genre),
                        names: names.genres
                    )
                }
                if !names.artists.isEmpty || !filter.artist.isEmpty {
                    FilterChoiceMenu(
                        title: said("filter.artist"),
                        activeTitle: said("filter.chip.artist", filter.artist),
                        symbol: "music.mic",
                        choice: binding(\.artist),
                        names: names.artists
                    )
                }
                if !names.albums.isEmpty || !filter.album.isEmpty {
                    FilterChoiceMenu(
                        title: said("filter.album"),
                        activeTitle: said("filter.chip.album", filter.album),
                        symbol: "square.stack",
                        choice: binding(\.album),
                        names: names.albums
                    )
                }
                Menu {
                    ForEach(Self.bitDepths, id: \.self) { bits in
                        let chosen = filter.minimumBits == bits
                        Button {
                            var updated = library.filter
                            guard updated.minimumBits != bits else { return }
                            updated.minimumBits = bits
                            library.setFilter(updated)
                        } label: {
                            if chosen {
                                Label(Self.bitsTitle(bits), systemImage: "checkmark")
                            } else {
                                Text(Self.bitsTitle(bits))
                            }
                        }
                        .accessibilityAddTraits(chosen ? .isSelected : [])
                    }
                } label: {
                    Label(Self.bitsTitle(filter.minimumBits), systemImage: "slider.horizontal.3")
                }
            }
            if includingOrder {
                Section {
                    Menu {
                        ForEach(FilterChip.orderNames, id: \.1) { order, title in
                            OrderOption(selection: binding(\.order), order: order, title: title, symbol: order.symbol)
                        }
                        DescendingOption(descending: binding(\.descending))
                    } label: {
                        Label("filter.sort-by", systemImage: "arrow.up.arrow.down")
                    }
                }
            }
            if canReset {
                Section {
                    Button("filter.reset", systemImage: "arrow.counterclockwise", role: .destructive) {
                        if includingOrder {
                            library.setFilter(SongBrowsing.defaultFilter)
                        } else {
                            library.setFilter(parts.reduce(filter) { $1.cleared(from: $0) })
                        }
                    }
                }
            }
        } label: {
            trigger(parts.count)
        }
        .accessibilityHint("filter.title")
        .background { FilterNamesReader(names: $names) }
    }

    private func binding<Value: Equatable>(_ keyPath: WritableKeyPath<TrackFilter, Value>) -> Binding<Value> {
        Binding(
            get: { library.filter[keyPath: keyPath] },
            set: { value in
                var updated = library.filter
                guard updated[keyPath: keyPath] != value else { return }
                updated[keyPath: keyPath] = value
                library.setFilter(updated)
            }
        )
    }

    private var highResolution: Binding<Bool> {
        Binding(
            get: { library.filter.minimumRate >= highResolutionRate },
            set: { enabled in
                let rate: UInt32 = enabled ? highResolutionRate : 0
                var updated = library.filter
                guard updated.minimumRate != rate else { return }
                updated.minimumRate = rate
                library.setFilter(updated)
            }
        )
    }

    private static func bitsTitle(_ bits: UInt32) -> String {
        bits == 0 ? said("filter.bits.any") : said("filter.bits.at-least", Int(bits))
    }
}

struct EmptyLibrary: View {
    @ScaledMetric(relativeTo: .largeTitle) private var mark: CGFloat = 72
    @Environment(Navigation.self) private var navigation

    var body: some View {
        VStack(spacing: 12) {
            ResonateMark()
                .fill(.tint)
                .frame(width: mark, height: mark)
                .accessibilityHidden(true)
            Text("songs.empty.title").font(.title2.weight(.semibold))
            Text("songs.empty.detail")
                .multilineTextAlignment(.center)
                .foregroundStyle(Color.quiet)
            Button("songs.empty.choose-folder") { navigation.choosingFolder = true }
                .buttonStyle(.glassProminent)
                .padding(.top, 8)
        }
        .frame(maxWidth: .infinity)
        .padding(32)
        .listRowSeparator(.hidden)
    }
}

enum CollectionRowMeasure {
    case collection
    case song
}

struct CollectionRow: View {
    @ScaledMetric(relativeTo: .body) private var collectionEdge: CGFloat = 52
    @ScaledMetric(relativeTo: .body) private var songEdge: CGFloat = Measure.songCover
    let track: Track?
    let title: AttributedString
    let detail: String
    let circle: Bool
    let disclosed: Bool
    let measure: CollectionRowMeasure

    init(
        track: Track?,
        title: AttributedString,
        detail: String,
        circle: Bool = false,
        disclosed: Bool = false,
        measure: CollectionRowMeasure = .collection
    ) {
        self.track = track
        self.title = title
        self.detail = detail
        self.circle = circle
        self.disclosed = disclosed
        self.measure = measure
    }

    init(
        track: Track?,
        title: String,
        detail: String,
        circle: Bool = false,
        disclosed: Bool = false,
        measure: CollectionRowMeasure = .collection
    ) {
        self.init(track: track, title: AttributedString(title), detail: detail, circle: circle, disclosed: disclosed, measure: measure)
    }

    var body: some View {
        let asSong = measure == .song
        let artworkEdge = asSong ? songEdge : collectionEdge
        HStack(spacing: 12) {
            ArtworkView(track: track, corner: Measure.smallCorner, circle: circle)
                .frame(width: artworkEdge, height: artworkEdge)
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.body).titleLines()
                Text(detail).font(.subheadline).foregroundStyle(Color.quiet).titleLines()
            }
            Spacer(minLength: 0)
            if disclosed {
                Image(systemName: "chevron.forward")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(Color.quiet)
                    .accessibilityHidden(true)
            }
        }
        .contentShape(.rect)
        .songRowInsets()
        .accessibilityElement(children: .combine)
    }
}

struct TrackRow: View {
    @Environment(SelectedSongs.self) private var selected: SelectedSongs?
    let track: Track
    var current: Bool?
    var numbered: UInt32?
    var credited = true
    var showsAlbum = false
    var query: String?
    let play: () -> Void

    var body: some View {
        BareTrackRow(
            track: track,
            current: current,
            numbered: numbered,
            credited: credited,
            showsAlbum: showsAlbum,
            query: query,
            play: play
        )
        .modifier(StandardTrackMenus(track: track, selected: selected))
    }
}

struct BareTrackRow: View {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    @Environment(SelectedSongs.self) private var selected: SelectedSongs?
    let track: Track
    var current: Bool?
    var numbered: UInt32?
    var credited = true
    var showsAlbum = false
    var query: String?
    let play: () -> Void

    var body: some View {
        let selecting = selected?.selecting == true
        ZStack {
            if let selected, selecting {
                selectable(in: selected)
            } else {
                playable
            }
        }
        .swipeActions(edge: .leading, allowsFullSwipe: true) {
            if !selecting { queueing }
        }
        .songRowInsets()
    }

    private func selectable(in selected: SelectedSongs) -> some View {
        let chosen = selected.contains(track.id)
        return HStack(spacing: 12) {
            PlayableTrack(
                track: track,
                title: title,
                detail: detail,
                current: current,
                numbered: numbered,
                play: { selected.toggle(track.id) }
            )
            .accessibilityAddTraits(chosen ? .isSelected : [])
            Button {
                selected.toggle(track.id)
            } label: {
                Image(systemName: chosen ? "checkmark.circle.fill" : "circle")
                    .font(.title3)
                    .foregroundStyle(chosen ? AnyShapeStyle(.tint) : AnyShapeStyle(.tertiary))
                    .touchTarget()
            }
            .buttonStyle(.plain)
            .accessibilityHidden(true)
        }
    }

    private var playable: some View {
        HStack(spacing: 12) {
            PlayableTrack(
                track: track,
                title: title,
                detail: detail,
                current: current,
                numbered: numbered,
                play: play
            )
            if track.isServed { FavouriteButton(track: track) }
        }
        .accessibilityAction(named: "song.details") { navigation.open(.inspector(track)) }
        .modifier(SelectableByName(track: track, selected: selected))
    }

    @ViewBuilder
    private var queueing: some View {
        if library.features.served.mayQueue(track) {
            Button("song.play-next", systemImage: "text.line.first.and.arrowtriangle.forward") {
                navigation.feelQueued()
                library.playNext([track])
            }
            .tint(.indigo)
            Button("song.add-to-queue", systemImage: "text.line.last.and.arrowtriangle.forward") {
                navigation.feelQueued()
                library.addToQueue([track])
            }
            .tint(.orange)
        }
    }

    private var title: AttributedString {
        query.map { lit(track.shownTitle, by: $0, in: .title) } ?? AttributedString(track.shownTitle)
    }

    private var detail: AttributedString? {
        if let query {
            var shown = lit(track.shownArtist, by: query, in: .artist)
            if !track.album.isEmpty {
                shown.append(AttributedString(" · "))
                shown.append(lit(track.album, by: query, in: .album))
            }
            return shown
        }
        if showsAlbum {
            return track.album.isEmpty ? nil : AttributedString(track.album)
        }
        return credited ? AttributedString(track.shownArtist) : nil
    }
}

struct PlayableTrack: View {
    @Environment(Library.self) private var library
    @Environment(\.coverGround) private var coverGround
    @Environment(\.liftedField) private var lifted
    @ScaledMetric(relativeTo: .body) private var artworkEdge: CGFloat = Measure.songCover
    @ScaledMetric(relativeTo: .callout) private var numberWidth: CGFloat = 26
    let track: Track
    let title: AttributedString
    let detail: AttributedString?
    let current: Bool?
    let numbered: UInt32?
    let play: () -> Void

    var body: some View {
        let playingHere = current ?? library.isPlaying(track.id)
        let favourite = !track.isServed && library.isFavourite(track)
        Button(action: play) {
            HStack(spacing: 12) {
                leading(playingHere)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title)
                        .font(.body.weight(playingHere ? .bold : .regular))
                        .foregroundStyle(playingHere ? marked : Color.primary)
                        .titleLines()
                    if let detail {
                        Text(detail)
                            .font(.subheadline)
                            .secondaryInk()
                            .titleLines()
                    }
                }
                Spacer(minLength: 0)
                if favourite {
                    Image(systemName: "heart.fill")
                        .font(.caption2)
                        .foregroundStyle(marked)
                        .accessibilityLabel("favourite.input.favourite")
                }
                if track.live {
                    LiveMark()
                } else {
                    Text(clock(track.durationMs)).figure()
                }
            }
            .frame(minHeight: 44)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityValue(playingHere ? said("song.now-playing") : "")
    }

    private var marked: Color {
        coverGround || lifted ? Color.primary : Color.worn
    }

    @ViewBuilder
    private func leading(_ playingHere: Bool) -> some View {
        if let numbered {
            ZStack {
                if playingHere {
                    NowPlayingIndicator(ink: marked)
                } else {
                    Text("\(numbered)").font(.callout.monospacedDigit()).foregroundStyle(Color.quiet)
                }
            }
            .frame(width: numberWidth)
        } else {
            ArtworkView(track: track, corner: Measure.smallCorner)
                .frame(width: artworkEdge, height: artworkEdge)
                .overlay {
                    if playingHere {
                        NowPlayingIndicator(ink: .white)
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                            .background(.black.opacity(0.35), in: .rect(cornerRadius: Measure.smallCorner))
                    }
                }
        }
    }
}

struct StandardTrackMenus: ViewModifier {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    let track: Track
    let selected: SelectedSongs?

    func body(content: Content) -> some View {
        let offered = selected?.selecting != true
        content
            .swipeActions(edge: .trailing) {
                if offered {
                    let favourite = library.isFavourite(track)
                    Button(said(favourite ? "song.favourite.remove" : "song.favourite.add"), systemImage: favourite ? "heart.slash" : "heart") {
                        library.setFavourite(track, !favourite)
                    }
                    .tint(.pink)
                    Button("song.add-to-playlist", systemImage: "text.badge.plus") { navigation.addToPlaylist([track]) }
                        .tint(.blue)
                }
            }
            .contextMenu {
                if offered { TrackMenu(track: track, selected: selected) }
            }
    }
}

struct NowPlayingIndicator: View {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    @Environment(\.liftedField) private var liftedField
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.scenePhase) private var phase
    @ScaledMetric(relativeTo: .callout) private var height: CGFloat = 14
    let ink: Color

    var body: some View {
        PlayingBarsLayers(
            features: library.features,
            following: phase == .active && library.transport == .playing && !reduceMotion && (liftedField || !navigation.nowPlaying),
            calm: reduceMotion,
            ink: ink
        )
        .frame(width: PlayingBarsShape(height: height).width, height: height)
        .accessibilityHidden(true)
    }
}

struct TrackMenu: View {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    let track: Track
    var selected: SelectedSongs?

    var body: some View {
        Section {
            Button("song.play-next", systemImage: "text.line.first.and.arrowtriangle.forward") {
                navigation.feelQueued()
                library.playNext([track])
            }
            Button("song.add-to-queue", systemImage: "text.line.last.and.arrowtriangle.forward") {
                navigation.feelQueued()
                library.addToQueue([track])
            }
        }
        SongKeeping(track: track)
        SongPages(track: track)
        Section {
            if let selected {
                Button("common.select", systemImage: "checkmark.circle") {
                    navigation.feelSelected()
                    selected.begin(with: track.id)
                }
            }
            SongRemoval(track: track)
        }
    }
}

struct SongKeeping: View {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    let track: Track
    var insideAPlaylist = false

    var body: some View {
        let favourite = library.isFavourite(track)
        Section {
            Button(said(favourite ? "song.favourite.remove" : "song.favourite.add"), systemImage: favourite ? "heart.slash" : "heart") {
                library.setFavourite(track, !favourite)
            }
            Button(said(insideAPlaylist ? "playlist.add-to-another" : "song.add-to-playlist"), systemImage: "text.badge.plus") {
                navigation.addToPlaylist([track])
            }
            if !track.isServed { ShareSongButton(track: track) }
        }
    }
}

struct SongPages: View {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    let track: Track

    var body: some View {
        if !track.isServed {
            pages
        }
    }

    @ViewBuilder
    private var pages: some View {
        Section {
            if let albumPage = track.albumPage {
                Button("song.go-to-album", systemImage: "square.stack") { navigation.open(albumPage) }
            }
            if !track.artist.isEmpty {
                Button("song.go-to-artist", systemImage: "music.mic") { navigation.open(.artist(track.artist)) }
            }
        }
        Section {
            Menu("song.menu.about", systemImage: "info.circle") { about }
            if library.features.withVariants.contains(track.id) {
                Menu("song.menu.versions", systemImage: "square.stack.3d.up") {
                    Button("song.variants", systemImage: "square.stack.3d.up") { navigation.chooseVariant(track) }
                    findAnother
                }
            } else {
                findAnother
            }
        }
    }

    private var findAnother: some View {
        Button("song.find-another-version", systemImage: "arrow.left.arrow.right") {
            navigation.findVersions(track)
        }
    }

    @ViewBuilder
    private var about: some View {
        Section {
            Button("song.details", systemImage: "info.circle") { navigation.open(.inspector(track)) }
            Button("tools.lyrics", systemImage: "quote.bubble") { navigation.open(.lyrics(track)) }
            Button("song.analyse", systemImage: "waveform.path.ecg") { navigation.open(.analysis(track)) }
        }
        Section {
            if library.features.tagsWritable(track) {
                Button("song.edit-tags", systemImage: "pencil") { navigation.editTags([track]) }
            }
            if library.features.online {
                Button("song.refresh", systemImage: "arrow.clockwise") { library.features.refresh(track) }
                    .disabled(library.features.enriching)
            }
        }
    }
}

struct SongRemoval: View {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    let track: Track

    var body: some View {
        if !track.isServed, library.features.songDeletable(track) {
            if library.features.syncsWithOtherDevices {
                Menu("song.delete", systemImage: "trash") {
                    Button("song.delete-here", systemImage: "trash", role: .destructive, action: deleteHere)
                    Button("song.delete-everywhere", systemImage: "trash.slash", role: .destructive) {
                        navigation.deleting = SongsToDelete(tracks: [track], everywhere: true)
                    }
                }
            } else {
                Button("song.delete", systemImage: "trash", role: .destructive, action: deleteHere)
            }
        }
    }

    private func deleteHere() {
        navigation.deleting = SongsToDelete(tracks: [track])
    }
}

struct PlaylistPickerHost: ViewModifier {
    @Environment(Navigation.self) private var navigation
    let insidePlayer: Bool

    func body(content: Content) -> some View {
        content
            .sheet(item: Binding(
                get: { navigation.nowPlaying == insidePlayer ? navigation.addingToPlaylist : nil },
                set: { if $0 == nil { navigation.addingToPlaylist = nil } }
            )) { PlaylistPicker(tracks: $0.tracks).sheetSized() }
            .background { FeltFeedback() }
    }
}

private struct FeltFeedback: View {
    @Environment(Navigation.self) private var navigation

    var body: some View {
        Color.clear
            .sensoryFeedback(.success, trigger: navigation.queuedFelt)
            .sensoryFeedback(.selection, trigger: navigation.heartFelt)
            .sensoryFeedback(.success, trigger: navigation.landedFelt)
            .sensoryFeedback(.selection, trigger: navigation.selectedFelt)
            .accessibilityHidden(true)
    }
}
