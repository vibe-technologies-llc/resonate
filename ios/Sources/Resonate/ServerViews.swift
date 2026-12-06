import ResonateLogic
import ResonateNative
import SwiftUI
import UIKit

extension Library {
    func playServed(expanding uri: String, shuffled: Bool) {
        asking(uri) { uris in
            if shuffled {
                self.shuffleServed(uris)
            } else {
                self.playServed(uris, at: 0)
            }
        }
    }

    func playServedNext(expanding uri: String) {
        asking(uri) { self.playServedNext($0) }
    }

    func addServedToQueue(expanding uri: String) {
        asking(uri) { self.addServedToQueue($0) }
    }

    private func asking(_ uri: String, then: @escaping @MainActor ([String]) -> Void) {
        Task {
            do {
                let uris = try await features.serverAnswer { try $0.servedSongUris(uri: uri) }
                then(uris)
            } catch {
                report(error)
            }
        }
    }
}

struct ServedActions: ViewModifier {
    @Environment(Library.self) private var library
    let uri: String

    func body(content: Content) -> some View {
        content
            .swipeActions(edge: .leading) {
                Button("served.play-next", systemImage: "text.line.first.and.arrowtriangle.forward") {
                    library.playServedNext(expanding: uri)
                }
                .tint(.indigo)
                Button("served.add-to-queue", systemImage: "text.line.last.and.arrowtriangle.forward") {
                    library.addServedToQueue(expanding: uri)
                }
                .tint(.orange)
            }
            .contextMenu {
                Button("common.play", systemImage: "play") { library.playServed(expanding: uri, shuffled: false) }
                Button("common.shuffle", systemImage: "shuffle") { library.playServed(expanding: uri, shuffled: true) }
                Button("served.play-next", systemImage: "text.line.first.and.arrowtriangle.forward") {
                    library.playServedNext(expanding: uri)
                }
                Button("served.add-to-queue", systemImage: "text.line.last.and.arrowtriangle.forward") {
                    library.addServedToQueue(expanding: uri)
                }
            }
    }
}

extension View {
    func servedActions(_ uri: String) -> some View {
        modifier(ServedActions(uri: uri))
    }
}

struct ServedCoverLoad: Equatable {
    let uri: String
    let bucket: ArtworkBucket
    let generation: Int
}

struct ServedCoverView: View {
    @Environment(Library.self) private var library
    @Environment(\.displayScale) private var displayScale
    let uri: String
    let cover: String?
    let edge: CGFloat
    var circle = false
    var corner: CGFloat = 8
    @State private var image: UIImage?

    var body: some View {
        let load = ServedCoverLoad(
            uri: uri,
            bucket: ArtworkBucket.fitting(points: edge, scale: displayScale),
            generation: library.features.servedGeneration
        )
        Rectangle()
            .fill(.quaternary)
            .overlay {
                Image(systemName: circle ? "person.fill" : "music.note")
                    .font(.title2)
                    .foregroundStyle(.secondary)
                    .accessibilityHidden(true)
            }
            .overlay {
                if let shown = image ?? library.features.cachedServedCover(load.uri, bucket: load.bucket) {
                    Image(uiImage: shown)
                        .resizable()
                        .scaledToFill()
                }
            }
            .frame(width: edge, height: edge)
            .modifier(ArtworkClip(circle: circle, corner: corner))
            .task(id: load) {
                let features = library.features
                if let held = features.cachedServedCover(load.uri, bucket: load.bucket) {
                    if image !== held { image = held }
                    return
                }
                let found = await features.servedCover(load.uri, known: cover, bucket: load.bucket)
                guard !Task.isCancelled else { return }
                if image !== found { image = found }
            }
            .accessibilityIgnoresInvertColors()
            .accessibilityHidden(true)
    }
}

struct ServedRow: View {
    @ScaledMetric(relativeTo: .body) private var edge: CGFloat = 56
    let uri: String
    let cover: String?
    let title: String
    let detail: String?
    var circle = false

    var body: some View {
        HStack(spacing: 12) {
            ServedCoverView(uri: uri, cover: cover, edge: edge, circle: circle)
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.body).titleLines()
                if let detail, !detail.isEmpty {
                    Text(detail).font(.subheadline).foregroundStyle(.secondary).titleLines()
                }
            }
            Spacer(minLength: 0)
        }
        .accessibilityElement(children: .combine)
    }
}

struct ServedSongRow<Trailing: View>: View {
    @Environment(Library.self) private var library
    @ScaledMetric(relativeTo: .callout) private var numberWidth: CGFloat = 28
    @ScaledMetric(relativeTo: .body) private var coverEdge: CGFloat = 48
    let song: ServedSong
    let number: UInt32?
    let pictured: Bool
    let timed: Bool
    let detail: String?
    let play: () -> Void
    let trailing: Trailing

    init(
        song: ServedSong,
        number: UInt32? = nil,
        pictured: Bool = false,
        timed: Bool = false,
        detail: String? = nil,
        play: @escaping () -> Void,
        @ViewBuilder trailing: () -> Trailing
    ) {
        self.song = song
        self.number = number
        self.pictured = pictured
        self.timed = timed
        self.detail = detail
        self.play = play
        self.trailing = trailing()
    }

    var body: some View {
        HStack(spacing: 8) {
            row
            if let favourite = song.favourite {
                ServedStar(uri: song.uri, title: song.shownTitle, favourite: favourite)
            }
            trailing
        }
        .servedActions(song.uri)
    }

    private var row: some View {
        Button(action: play) {
            if let number {
                HStack(spacing: 12) {
                    Text("\(number)")
                        .font(.callout.monospacedDigit())
                        .foregroundStyle(.secondary)
                        .frame(width: numberWidth)
                    if pictured {
                        ServedCoverView(uri: song.uri, cover: song.cover, edge: coverEdge)
                    }
                    VStack(alignment: .leading, spacing: 2) {
                        Text(song.shownTitle).font(.body).titleLines()
                        let line = detail ?? song.line(withAlbum: false)
                        if !line.isEmpty {
                            Text(line).font(.subheadline).foregroundStyle(.secondary).titleLines()
                        }
                    }
                    Spacer(minLength: 0)
                    if timed, let length = song.durationMs {
                        Text(clock(length))
                            .font(.subheadline.monospacedDigit())
                            .foregroundStyle(.secondary)
                    }
                }
                .contentShape(.rect)
            } else {
                ServedRow(uri: song.uri, cover: song.cover, title: song.shownTitle, detail: song.line(withAlbum: true))
                    .contentShape(.rect)
            }
        }
        .buttonStyle(.plain)
    }
}

extension ServedSongRow where Trailing == EmptyView {
    init(song: ServedSong, number: UInt32? = nil, play: @escaping () -> Void) {
        self.init(song: song, number: number, play: play) { EmptyView() }
    }
}

struct ServedStar: View {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let uri: String
    let title: String
    @State private var starred: Bool
    @State private var tapped = 0

    init(uri: String, title: String, favourite: Bool) {
        self.uri = uri
        self.title = title
        _starred = State(initialValue: favourite)
    }

    var body: some View {
        Button {
            tapped += 1
            navigation.feelHeart()
            let enabled = !starred
            starred = enabled
            Task {
                do {
                    try await library.features.favourServed(uri, enabled)
                } catch {
                    starred = !enabled
                    library.report(error)
                }
            }
        } label: {
            Image(systemName: starred ? "star.fill" : "star")
                .foregroundStyle(starred ? Color.worn : Color.secondary)
                .contentTransition(reduceMotion ? .identity : .symbolEffect(.replace))
                .symbolEffect(.bounce, value: reduceMotion ? 0 : tapped)
                .touchTarget()
                .buttonShape()
        }
        .buttonStyle(.plain)
        .accessibilityLabel(said(starred ? "served.star.remove" : "served.star.add", title))
        .accessibilityInputLabels([
            said("served.star.input.favourite"),
            said("served.star.input.star"),
            said("served.star.input.add"),
            said("served.star.input.remove"),
        ])
    }
}

struct ServedFoundRows: View {
    @Environment(Library.self) private var library
    let found: ServedFound

    var body: some View {
        Section {
            Text(found.summary).font(.footnote).foregroundStyle(.secondary)
        }
        if !found.artists.isEmpty {
            Section("served.found.artists") {
                ForEach(found.artists, id: \.uri) { artist in
                    NavigationLink(value: Destination.served(ServedPlace(artist))) {
                        ServedRow(uri: artist.uri, cover: artist.cover, title: artist.shownName, detail: artist.line, circle: true)
                    }
                    .servedActions(artist.uri)
                }
            }
        }
        if !found.albums.isEmpty {
            Section("served.found.albums") {
                ForEach(found.albums, id: \.uri) { album in
                    NavigationLink(value: Destination.served(ServedPlace(album))) {
                        ServedRow(uri: album.uri, cover: album.cover, title: album.shownName, detail: album.line)
                    }
                    .servedActions(album.uri)
                }
            }
        }
        if !found.songs.isEmpty {
            Section("served.found.songs") {
                let uris = found.songs.map(\.uri)
                ForEach(Array(found.songs.enumerated()), id: \.element.uri) { index, song in
                    ServedSongRow(song: song) { library.playServed(uris, at: index, shuffle: library.shuffled) }
                }
            }
        }
    }
}

struct ServedPageLoad: Equatable {
    let service: String
    let words: String
    let generation: Int
}

struct ServerView: View {
    @Environment(Library.self) private var library
    @State private var first: ServedFound?
    @State private var firstOf: String?
    @State private var found: ServedFound?
    @State private var typed = ""
    @State private var asked = ""
    @State private var failure: String?
    @State private var searchFailure: String?

    var body: some View {
        let features = library.features
        let generation = features.servedGeneration
        let choice = features.served
        let service = choice.service
        let scheme = service?.scheme ?? ""
        let title = service?.title ?? said("server.title")
        ThemedList {
            if choice.choosing {
                Section {
                    Picker("server.service", selection: Binding(get: { scheme }, set: { features.chooseServed($0) })) {
                        ForEach(choice.services, id: \.scheme) { offered in
                            Text(offered.title).tag(offered.scheme)
                        }
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                }
            }
            if asked.isEmpty {
                firstRows(scheme: scheme, title: title)
            } else {
                foundRows(scheme: scheme, title: title)
            }
        }
        .navigationTitle(choice.choosing ? said("server.title") : title)
        .searchable(text: $typed, prompt: said("server.search", title))
        .onSubmit(of: .search) { asked = typed.trimmingCharacters(in: .whitespacesAndNewlines) }
        .onChange(of: typed) { _, now in
            if now.isEmpty { asked = "" }
        }
        .task(id: ServedPageLoad(service: scheme, words: "", generation: generation)) { await loadFirst(scheme) }
        .task(id: ServedPageLoad(service: scheme, words: asked, generation: generation)) { await search(scheme) }
    }

    @ViewBuilder
    private func firstRows(scheme: String, title: String) -> some View {
        if let failure {
            ReadFailure(text: failure) { Task { await loadFirst(scheme) } }
        } else if let first, first.isEmpty {
            Text(said("server.search.empty", title)).foregroundStyle(.secondary)
        } else if let first {
            ServedFoundRows(found: first)
        } else {
            ProgressView().accessibilityLabel("common.loading").frame(maxWidth: .infinity)
        }
    }

    @ViewBuilder
    private func foundRows(scheme: String, title: String) -> some View {
        if let searchFailure {
            ReadFailure(text: searchFailure) { Task { await search(scheme) } }
        } else if let found, found.isEmpty {
            Text(said("server.search.none", title)).foregroundStyle(.secondary)
        } else if let found {
            ServedFoundRows(found: found)
        } else {
            ProgressView().accessibilityLabel("common.loading").frame(maxWidth: .infinity)
        }
    }

    private func loadFirst(_ service: String) async {
        failure = nil
        if firstOf != service {
            first = nil
            firstOf = service
        }
        guard !service.isEmpty else { return }
        do {
            let page = try await library.features.serverAnswer { try $0.servedFirstPage(service: service) }
            guard service == firstOf else { return }
            first = page
        } catch {
            if Task.isCancelled { return }
            failure = explained(error)
        }
    }

    private func search(_ service: String) async {
        let words = asked
        found = nil
        searchFailure = nil
        guard !words.isEmpty, !service.isEmpty else { return }
        do {
            let answer = try await library.features.serverAnswer { try $0.servedSearch(service: service, words: words) }
            guard words == asked else { return }
            found = answer
        } catch {
            if Task.isCancelled { return }
            searchFailure = explained(error)
        }
    }
}

struct ServedPlaceView: View {
    let place: ServedPlace

    var body: some View {
        switch place.kind {
        case .artist: ServedArtistPage(place: place)
        case .album: ServedAlbumPage(place: place)
        }
    }
}

struct ServedHeader<Artwork: View>: View {
    private static var largestArtwork: CGFloat { 300 }
    private static var widestActions: CGFloat { 440 }

    @ScaledMetric(relativeTo: .title2) private var artworkEdge: CGFloat = 220
    let title: String
    let subtitle: String
    let summary: String
    let outline: CoverOutline
    let playable: Bool
    let play: () -> Void
    let shuffle: () -> Void
    let artwork: (CGFloat) -> Artwork
    @State private var acted = 0

    init(
        title: String,
        subtitle: String,
        summary: String,
        outline: CoverOutline = .rounded(CollectionCover.corner),
        playable: Bool,
        play: @escaping () -> Void,
        shuffle: @escaping () -> Void,
        artwork: @escaping (CGFloat) -> Artwork
    ) {
        self.title = title
        self.subtitle = subtitle
        self.summary = summary
        self.outline = outline
        self.playable = playable
        self.play = play
        self.shuffle = shuffle
        self.artwork = artwork
    }

    var body: some View {
        let edge = min(artworkEdge, Self.largestArtwork)
        VStack(spacing: 16) {
            artwork(edge)
                .frame(width: edge, height: edge)
                .background { HeaderShadow(outline: outline) }
            VStack(spacing: 6) {
                Text(title)
                    .font(.title2.weight(.bold))
                    .multilineTextAlignment(.center)
                    .accessibilityAddTraits(.isHeader)
                if !subtitle.isEmpty {
                    Text(subtitle)
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                }
                Text(summary).font(.footnote).foregroundStyle(.secondary)
            }
            HStack(spacing: 12) {
                CollectionAction(title: said("common.play"), symbol: "play.fill", prominent: true) {
                    acted += 1
                    play()
                }
                CollectionAction(title: said("common.shuffle"), symbol: "shuffle", prominent: false) {
                    acted += 1
                    shuffle()
                }
            }
            .frame(maxWidth: Self.widestActions)
            .disabled(!playable)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 12)
        .sensoryFeedback(.success, trigger: acted)
        .listRowSeparator(.hidden)
        .listRowBackground(Color.clear)
    }
}

extension ServedHeader where Artwork == ServedCoverView {
    init(place: ServedPlace, summary: String, playable: Bool, play: @escaping () -> Void, shuffle: @escaping () -> Void) {
        let circle = place.kind == .artist
        self.init(
            title: place.name,
            subtitle: circle ? said("served.artist") : place.artist,
            summary: summary,
            outline: circle ? .circle : .rounded(CollectionCover.corner),
            playable: playable,
            play: play,
            shuffle: shuffle
        ) { edge in
            ServedCoverView(uri: place.uri, cover: place.cover, edge: edge, circle: circle, corner: CollectionCover.corner)
        }
    }
}

struct ServedArtistPage: View {
    @Environment(Library.self) private var library
    @ScaledMetric(relativeTo: .subheadline) private var albumEdge: CGFloat = 140
    let place: ServedPlace
    @State private var albums: [ServedAlbum] = []
    @State private var read = false
    @State private var failure: String?

    var body: some View {
        List {
            ServedHeader(
                place: place,
                summary: said("counted.albums", albums.count),
                playable: !albums.isEmpty,
                play: { library.playServed(expanding: place.uri, shuffled: false) },
                shuffle: { library.playServed(expanding: place.uri, shuffled: true) }
            )
            if let failure {
                ReadFailure(text: failure) { Task { await load() } }
            } else if read, albums.isEmpty {
                Text("served.artist.no-albums").foregroundStyle(.secondary)
            }
            if !albums.isEmpty {
                Section("served.artist.albums") {
                    ScrollView(.horizontal, showsIndicators: false) {
                        LazyHStack(spacing: 14) {
                            ForEach(albums, id: \.uri) { album in
                                NavigationLink(value: Destination.served(ServedPlace(album))) {
                                    VStack(alignment: .leading) {
                                        ServedCoverView(uri: album.uri, cover: album.cover, edge: albumEdge, corner: 10)
                                        Text(album.shownName)
                                            .font(.subheadline.weight(.medium))
                                            .titleLines()
                                        Text(album.year.map(String.init) ?? album.songs.map { said("counted.songs", Int($0)) } ?? "")
                                            .font(.caption)
                                            .foregroundStyle(.secondary)
                                    }
                                    .frame(width: albumEdge)
                                    .accessibilityElement(children: .combine)
                                }
                                .buttonStyle(.plain)
                                .servedActions(album.uri)
                            }
                        }
                        .scrollTargetLayout()
                    }
                    .scrollTargetBehavior(.viewAligned)
                    .listRowInsets(EdgeInsets(top: 8, leading: 16, bottom: 8, trailing: 16))
                }
                .listRowBackground(Color.clear)
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .navigationTitle(place.name)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar { ServedMenu(uri: place.uri) }
        .task(id: library.features.servedGeneration) { await load() }
    }

    private func load() async {
        let uri = place.uri
        failure = nil
        do {
            albums = try await library.features.serverAnswer { try $0.servedAlbums(artist: uri) }
            read = true
        } catch {
            if Task.isCancelled { return }
            failure = explained(error)
        }
    }
}

struct ServedAlbumPage: View {
    @Environment(Library.self) private var library
    let place: ServedPlace
    @State private var songs: [ServedSong] = []
    @State private var read = false
    @State private var failure: String?

    var body: some View {
        List {
            ServedHeader(
                place: place,
                summary: servedSummary(of: songs),
                playable: !songs.isEmpty,
                play: { library.playServed(songs.map(\.uri), at: 0) },
                shuffle: { library.shuffleServed(songs.map(\.uri)) }
            )
            if let failure {
                ReadFailure(text: failure) { Task { await load() } }
            } else if read, songs.isEmpty {
                Text("served.album.no-songs").foregroundStyle(.secondary)
            }
            let uris = songs.map(\.uri)
            ForEach(Array(songs.enumerated()), id: \.element.uri) { index, song in
                ServedSongRow(song: song, number: song.number(at: index)) {
                    library.playServed(uris, at: index, shuffle: library.shuffled)
                }
                .listRowBackground(Color.clear)
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .navigationTitle(place.name)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar { ServedMenu(uri: place.uri) }
        .task(id: library.features.servedGeneration) { await load() }
    }

    private func load() async {
        let uri = place.uri
        failure = nil
        do {
            songs = try await library.features.serverAnswer { try $0.servedSongs(album: uri) }
            read = true
        } catch {
            if Task.isCancelled { return }
            failure = explained(error)
        }
    }
}

struct ServedMenu: ToolbarContent {
    @Environment(Library.self) private var library
    let uri: String

    var body: some ToolbarContent {
        ToolbarItem(placement: .topBarTrailing) {
            Menu("common.more", systemImage: "ellipsis") {
                Button("served.play-next", systemImage: "text.line.first.and.arrowtriangle.forward") {
                    library.playServedNext(expanding: uri)
                }
                Button("served.add-to-queue", systemImage: "text.line.last.and.arrowtriangle.forward") {
                    library.addServedToQueue(expanding: uri)
                }
            }
        }
    }
}
