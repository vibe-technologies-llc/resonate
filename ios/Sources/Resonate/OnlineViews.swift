import ResonateLogic
import ResonateNative
import SwiftUI

enum OnlineSeeAll: Hashable {
    case songs([SearchSong])
    case albums([SearchAlbum])
    case artists([SearchArtist])
}

struct OnlineSearchContent: View {
    @Environment(Library.self) private var library
    @Binding var actions: OnlineSongActions
    @Binding var seeAll: OnlineSeeAll?

    var body: some View {
        let features = library.features
        let text = features.onlineQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        let found = features.onlineFound
        let current = found.text == text
        let link = OnlineAsked.isLink(text)

        if text.isEmpty {
            ContentUnavailableView(
                "online.start.title",
                systemImage: "globe",
                description: Text("online.start.detail")
            )
            .listRowSeparator(.hidden)
        } else if let service = profileLinkService(text: text) {
            OnlineProfileSection(link: text, service: service)
        } else if current, found.isWhole, found.isEmpty, !features.searching {
            OnlineNothingFound(text: text)
        } else {
            if features.searching, !current {
                OnlinePending(text: text, awaited: nil)
            }
            if link {
                if let collection = found.link {
                    OnlineLinkSections(collection: collection, link: found.text, actions: $actions)
                }
            } else {
                OnlineTopSections(
                    found: found,
                    leading: !(features.searching && !current),
                    seeAll: $seeAll
                )
            }
            if features.searching, current {
                OnlinePending(text: text, awaited: found.awaited(for: text))
            }
        }
    }
}

struct OnlineProfileSection: View {
    @Environment(Library.self) private var library
    let link: String
    let service: String

    var body: some View {
        let features = library.features
        Section {
            Button(FollowedProfileWords.follow(service), systemImage: "person.crop.circle.badge.checkmark") {
                Keyboard.stow()
                features.followProfile(link, keptInStep: true)
            }
            Button(FollowedProfileWords.moveOnce, systemImage: "square.and.arrow.down") {
                Keyboard.stow()
                features.followProfile(link, keptInStep: false)
            }
            if features.followingProfile {
                HStack(spacing: 10) {
                    ProgressView().accessibilityHidden(true)
                    Text(FollowedProfileWords.reading).foregroundStyle(.secondary)
                }
                .font(.subheadline)
                .accessibilityElement(children: .combine)
            }
        } header: {
            Text(FollowedProfileWords.heading(service))
        } footer: {
            Text(FollowedProfileWords.explained(service))
        }
        .disabled(features.followingProfile)
    }
}

struct OnlineNothingFound: View {
    let text: String

    var body: some View {
        let link = OnlineAsked.isLink(text)
        ContentUnavailableView(
            link ? said("online.none.link") : said("online.none.results", said("common.quoted", text)),
            systemImage: link ? "link" : "magnifyingglass",
            description: Text(said(link ? "online.none.link.hint" : "search.none.hint"))
        )
        .listRowSeparator(.hidden)
        .announced(link ? said("online.none.link") : said("online.none.results", text))
    }
}

struct OnlinePending: View {
    let text: String
    let awaited: OnlineMode?

    var body: some View {
        HStack(spacing: 10) {
            ProgressView().accessibilityHidden(true)
            Text(label).foregroundStyle(.secondary)
        }
        .font(.subheadline)
        .listRowInsets(EdgeInsets(top: 12, leading: 16, bottom: 12, trailing: 16))
        .listRowSeparator(.hidden)
        .accessibilityElement(children: .combine)
    }

    private var label: String {
        if OnlineAsked.isLink(text) { return said("online.pending.link") }
        guard let awaited else { return said("online.pending") }
        return switch awaited {
        case .songs: said("online.pending.songs")
        case .albums: said("online.pending.albums")
        case .artists: said("online.pending.artists")
        }
    }
}

struct OnlineTopSections: View {
    private static let topSongs = 5
    private static let topCollections = 6

    let found: OnlineFound
    let leading: Bool
    @Binding var seeAll: OnlineSeeAll?

    var body: some View {
        let hasSongs = !(found.songs ?? []).isEmpty
        let hasAlbums = !(found.albums ?? []).isEmpty
        if let songs = found.songs, !songs.isEmpty {
            let shown = Array(songs.prefix(Self.topSongs))
            SearchSubheader(title: said("online.songs"), more: songs.count > Self.topSongs, first: leading) {
                seeAll = .songs(songs)
            }
            ForEach(shown.indices, id: \.self) { index in
                OnlineSongRow(song: shown[index])
            }
        }
        if let albums = found.albums, !albums.isEmpty {
            SearchSubheader(title: said("online.albums"), more: albums.count > Self.topCollections, first: leading && !hasSongs) {
                seeAll = .albums(albums)
            }
            OnlineAlbumShelf(albums: Array(albums.prefix(Self.topCollections)))
        }
        if let artists = found.artists, !artists.isEmpty {
            SearchSubheader(title: said("online.artists"), more: artists.count > Self.topCollections, first: leading && !hasSongs && !hasAlbums) {
                seeAll = .artists(artists)
            }
            OnlineArtistShelf(artists: Array(artists.prefix(Self.topCollections)))
        }
    }
}

struct OnlineSongsPage: View {
    @State private var actions = OnlineSongActions()
    let songs: [SearchSong]

    var body: some View {
        List {
            OnlineSongsSection(songs: songs, actions: $actions).themedRows()
        }
        .listStyle(.plain)
        .navigationTitle("online.songs")
        .toolbar { ToolbarItem(placement: .topBarTrailing) { DownloadsButton() } }
        .onlineSongActions($actions)
    }
}

struct OnlineAlbumsPage: View {
    let albums: [SearchAlbum]

    var body: some View {
        List(albums, id: \.id) { album in
            NavigationLink { OnlineAlbumPage(album: album) } label: { OnlineAlbumRow(album: album) }
                .themedRows()
        }
        .listStyle(.plain)
        .navigationTitle("online.albums")
    }
}

struct OnlineArtistsPage: View {
    let artists: [SearchArtist]

    var body: some View {
        List(artists, id: \.id) { artist in
            NavigationLink { OnlineArtistPage(artist: artist) } label: { OnlineArtistRow(artist: artist) }
                .themedRows()
        }
        .listStyle(.plain)
        .navigationTitle("online.artists")
    }
}

struct OnlineLinkSections: View {
    let collection: OnlineCollection
    let link: String
    @Binding var actions: OnlineSongActions

    var body: some View {
        let heading = collection.name.isEmpty ? said("online.shared-music") : collection.name
        if !collection.artists.isEmpty {
            Section(heading) {
                ForEach(collection.artists, id: \.id) { artist in
                    NavigationLink { OnlineArtistPage(artist: artist) } label: { OnlineArtistRow(artist: artist) }
                    .themedRows()
                }
            }
        }
        if !collection.releases.isEmpty {
            Section(heading) {
                ForEach(collection.releases, id: \.id) { release in
                    NavigationLink { OnlineReleasePage(release: release) } label: { OnlineReleaseRow(release: release) }
                }
            }
        }
        if !collection.songs.isEmpty {
            OnlineSongsSection(songs: collection.songs, heading: heading, collected: true, link: link, actions: $actions)
        }
    }
}

struct OnlineSongActions {
    var importing = false
    var importName = ""
    var importedSongs: [SearchSong] = []
    var importedLink: ImportedLink?
}

struct ImportedLink {
    let link: String
    let service: String
    let keptInStep: Bool
}

extension View {
    func onlineSongActions(_ actions: Binding<OnlineSongActions>) -> some View {
        modifier(OnlineSongPresentations(actions: actions))
    }
}

struct OnlineSongPresentations: ViewModifier {
    @Environment(Library.self) private var library
    @Binding var actions: OnlineSongActions

    func body(content: Content) -> some View {
        content
            .downloadDestinationPrompt()
            .alert(title, isPresented: $actions.importing) {
                TextField("online.import.name", text: $actions.importName)
                Button("common.cancel", role: .cancel) {}
                Button("online.import.go") {
                    let typed = actions.importName.trimmingCharacters(in: .whitespacesAndNewlines)
                    let name = typed.isEmpty ? said("online.shared-music") : typed
                    if let linked = actions.importedLink {
                        library.features.importLinkedPlaylist(
                            link: linked.link, name: name, songs: actions.importedSongs, keptInStep: linked.keptInStep)
                    } else {
                        library.features.importPlaylist(name, actions.importedSongs)
                    }
                }
            } message: {
                Text(message)
            }
    }

    private var title: String {
        guard let linked = actions.importedLink, linked.keptInStep else { return said("online.import.title") }
        return LinkedPlaylistWords.keepInStep(linked.service)
    }

    private var message: String {
        guard let linked = actions.importedLink, linked.keptInStep else {
            return said("online.import.message")
        }
        return LinkedPlaylistWords.keepingExplained(linked.service)
    }
}

struct OnlineSongsSection: View {
    @Environment(Library.self) private var library
    let songs: [SearchSong]
    var heading = ""
    var collected = false
    var link: String?
    @Binding var actions: OnlineSongActions

    var body: some View {
        let features = library.features
        Section {
            if collected, !songs.isEmpty {
                Button("online.save-all", systemImage: "bookmark") { features.saveWanted(songs) }
                if let link, let service = playlistLinkService(text: link) {
                    Menu {
                        Button("online.import.once", systemImage: "square.and.arrow.down") {
                            importing(ImportedLink(link: link, service: service, keptInStep: false))
                        }
                        Button(LinkedPlaylistWords.keepInStep(service), systemImage: "arrow.triangle.2.circlepath") {
                            importing(ImportedLink(link: link, service: service, keptInStep: true))
                        }
                    } label: {
                        Label("online.import.as-playlist", systemImage: "text.badge.plus")
                    }
                } else {
                    Button("online.import.local-matches", systemImage: "text.badge.plus") { importing(nil) }
                }
            }
            ForEach(songs.indices, id: \.self) { index in
                OnlineSongRow(song: songs[index])
            }
        } header: {
            if !heading.isEmpty { Text(heading) }
        }
    }

    private func importing(_ linked: ImportedLink?) {
        actions.importName = heading
        actions.importedSongs = songs
        actions.importedLink = linked
        actions.importing = true
    }
}

struct OnlinePlaceholder: View {
    @ScaledMetric(relativeTo: .body) private var edge: CGFloat = 44
    let symbol: String
    var circle = false

    var body: some View {
        ZStack {
            Rectangle().fill(.quaternary)
            Image(systemName: symbol).foregroundStyle(.secondary)
        }
        .frame(width: edge, height: edge)
        .modifier(ArtworkClip(circle: circle, corner: 8))
        .accessibilityHidden(true)
    }
}

struct OnlineSongRow: View {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    @ScaledMetric(relativeTo: .body) private var artworkEdge: CGFloat = 48
    let song: SearchSong
    @State private var heldTrack: Track?
    @State private var heldSong: String?

    var body: some View {
        let features = library.features
        let downloads = features.downloads
        let track = (heldSong == song.id ? heldTrack : nil) ?? downloads.finishedTrack(for: song)
        let standing: DownloadStanding = track == nil ? downloads.standing(of: song) : .held
        Button {
            Keyboard.stow()
            if let track {
                library.play([track], at: 0)
            } else if standing.startsOnTap {
                downloads.enqueue([song])
            }
        } label: {
            HStack(spacing: 12) {
                if let track {
                    ArtworkView(track: track, corner: 8).frame(width: artworkEdge, height: artworkEdge)
                } else {
                    OnlineCover(release: song.release, group: song.releaseGroup, edge: artworkEdge)
                }
                VStack(alignment: .leading, spacing: 2) {
                    Text(song.title).font(.body).titleLines()
                    Text([song.artist, song.album].filter { !$0.isEmpty }.joined(separator: " · "))
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .titleLines()
                    OnlineSongCaption(standing: standing)
                }
                .fixedSize(horizontal: false, vertical: true)
                Spacer(minLength: 8)
                if let duration = song.durationMs {
                    Text(clock(duration))
                        .font(.subheadline.monospacedDigit())
                        .foregroundStyle(.secondary)
                }
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityHint(track != nil ? said("online.song.plays.hint") : standing.startsOnTap ? said("online.song.downloads.hint") : "")
        .task(id: "\(song.id):\(library.catalogCount)") {
            guard let native = try? await library.player() else { return }
            let matched = (try? await Work.onScreen { try native.matchLocalSong(song: song) }) ?? nil
            guard !Task.isCancelled else { return }
            if heldTrack != matched { heldTrack = matched }
            if heldSong != song.id { heldSong = song.id }
        }
        .swipeActions(edge: .trailing) {
            Button("online.save", systemImage: "bookmark") { features.saveWanted([song]) }
                .tint(.indigo)
        }
        .contextMenu {
            Button("wanted.download", systemImage: "arrow.down.circle") { downloads.enqueue([song]) }
                .disabled(!standing.startsOnTap)
            if standing.cancellable {
                Button("online.cancel-download", systemImage: "xmark.circle") { downloads.cancel(song) }
            }
            Button("online.save", systemImage: "bookmark") { features.saveWanted([song]) }
        }
        .accessibilityActions {
            if standing.cancellable {
                Button("online.cancel-download") { downloads.cancel(song) }
            }
        }
        .onChange(of: standing == .held) { _, held in
            if held { navigation.feelLanded() }
        }
    }
}

struct OnlineSongCaption: View {
    let standing: DownloadStanding

    var body: some View {
        switch standing {
        case .available:
            EmptyView()
        case .waiting:
            Text("downloads.job.waiting").font(.caption).foregroundStyle(.secondary)
        case .running(let fraction):
            if let fraction {
                Text(fraction.formatted(.percent.precision(.fractionLength(0))))
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(.secondary)
            } else {
                Text("downloads.job.finding").font(.caption).foregroundStyle(.secondary)
            }
        case .held:
            Label("wanted.held", systemImage: "checkmark.circle.fill")
                .font(.caption)
                .foregroundStyle(.tint)
        case .failed(let reason):
            Text(reason).font(.caption).foregroundStyle(Color.failure).titleLines()
        case .cancelled:
            Text("downloads.job.cancelled").font(.caption).foregroundStyle(.secondary)
        }
    }
}

struct DownloadBadge: View {
    let standing: DownloadStanding
    let stop: () -> Void

    var body: some View {
        switch standing {
        case .available:
            glyph("arrow.down.circle").foregroundStyle(.tint)
        case .waiting:
            Button(action: stop) {
                ProgressView().accessibilityHidden(true).touchTarget().buttonShape()
            }
            .buttonStyle(.plain)
            .accessibilityLabel("online.cancel-download")
        case .running(let fraction):
            Button(action: stop) {
                Group {
                    if let fraction {
                        Circle()
                            .stroke(.secondary.opacity(0.2), lineWidth: 2)
                            .overlay {
                                Circle()
                                    .trim(from: 0, to: fraction)
                                    .stroke(.tint, style: StrokeStyle(lineWidth: 2, lineCap: .round))
                                    .rotationEffect(.degrees(-90))
                            }
                    } else {
                        ProgressView().accessibilityHidden(true)
                    }
                }
                .frame(width: 24, height: 24)
                .touchTarget()
                .buttonShape()
            }
            .buttonStyle(.plain)
            .accessibilityLabel("online.cancel-download")
        case .held:
            glyph("checkmark.circle.fill").foregroundStyle(.tint)
        case .failed, .cancelled:
            glyph("arrow.clockwise.circle").foregroundStyle(Color.failure)
        }
    }

    private func glyph(_ name: String) -> some View {
        Image(systemName: name).font(.title2).touchTarget().accessibilityHidden(true)
    }
}

struct OnlineAlbumRow: View {
    @ScaledMetric(relativeTo: .body) private var edge: CGFloat = 56
    let album: SearchAlbum

    var body: some View {
        HStack(spacing: 14) {
            OnlineCover(release: "", group: album.id, edge: edge, corner: 10)
            VStack(alignment: .leading, spacing: 2) {
                Text(album.title).font(.body.weight(.medium)).titleLines()
                Text(album.byline)
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .titleLines()
            }
        }
    }
}

struct OnlineArtistRow: View {
    @ScaledMetric(relativeTo: .body) private var edge: CGFloat = 56
    let artist: SearchArtist

    var body: some View {
        HStack(spacing: 14) {
            ArtistMonogram(name: artist.name, edge: edge)
            VStack(alignment: .leading, spacing: 2) {
                Text(artist.name).font(.body.weight(.medium)).titleLines()
                if !artist.kind.isEmpty {
                    Text(artist.kind).font(.subheadline).foregroundStyle(.secondary)
                }
            }
        }
    }
}

struct OnlineReleaseRow: View {
    @ScaledMetric(relativeTo: .body) private var edge: CGFloat = 56
    let release: SearchRelease

    var body: some View {
        HStack(spacing: 14) {
            OnlineCover(release: release.id, group: "", edge: edge, corner: 10)
            VStack(alignment: .leading, spacing: 2) {
                Text(release.title).font(.body.weight(.medium)).titleLines()
                Text([release.date, release.country, release.songs > 0 ? said("counted.songs", Int(release.songs)) : said("online.release.track-list")]
                    .filter { !$0.isEmpty }
                    .joined(separator: " · "))
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .titleLines()
            }
        }
    }
}

struct OnlineAlbumShelf: View {
    @ScaledMetric(relativeTo: .subheadline) private var edge: CGFloat = 140
    let albums: [SearchAlbum]

    var body: some View {
        Shelf(spacing: 14) {
            ForEach(albums, id: \.id) { album in
                NavigationLink { OnlineAlbumPage(album: album) } label: {
                    VStack(alignment: .leading, spacing: 4) {
                        OnlineCover(release: "", group: album.id, edge: edge, corner: 10)
                        Text(album.title)
                            .font(.subheadline.weight(.medium))
                            .titleLines()
                        Text(album.byline)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .titleLines()
                    }
                    .frame(width: edge, alignment: .leading)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .simultaneousGesture(TapGesture().onEnded { Keyboard.stow() })
            }
        }
        .listRowInsets(EdgeInsets(top: 8, leading: 0, bottom: 8, trailing: 0))
        .listRowSeparator(.hidden)
    }
}

struct OnlineArtistShelf: View {
    @ScaledMetric(relativeTo: .subheadline) private var edge: CGFloat = 96
    let artists: [SearchArtist]

    var body: some View {
        Shelf(spacing: 16) {
            ForEach(artists, id: \.id) { artist in
                NavigationLink { OnlineArtistPage(artist: artist) } label: {
                    VStack(spacing: 6) {
                        ArtistMonogram(name: artist.name, edge: edge)
                        Text(artist.name)
                            .font(.subheadline.weight(.medium))
                            .titleLines()
                        if !artist.kind.isEmpty {
                            Text(artist.kind)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .titleLines()
                        }
                    }
                    .frame(width: edge + 8)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .simultaneousGesture(TapGesture().onEnded { Keyboard.stow() })
            }
        }
        .listRowInsets(EdgeInsets(top: 8, leading: 0, bottom: 8, trailing: 0))
        .listRowSeparator(.hidden)
    }
}

extension SearchAlbum {
    var byline: String {
        [artist, String(date.prefix(4))].filter { !$0.isEmpty }.joined(separator: " · ")
    }
}

struct OnlineArtistPage: View {
    @Environment(Library.self) private var library
    let artist: SearchArtist
    @State private var details: ArtistInformation?
    @State private var albums: [SearchAlbum] = []
    @State private var next: UInt32?
    @State private var read = false
    @State private var failed = false
    @State private var readingMore = false

    var body: some View {
        ThemedList {
            if let details { ArtistInformationSection(artist: details) }
            Section("online.albums") {
                ForEach(albums, id: \.id) { album in
                    NavigationLink { OnlineAlbumPage(album: album) } label: { OnlineAlbumRow(album: album) }
                    .themedRows()
                }
                if let next {
                    Button(said(readingMore ? "online.artist.reading-more" : "online.artist.more")) {
                        Task { await readMore(from: next) }
                    }
                    .disabled(readingMore)
                }
                if failed {
                    ReadFailure(text: said("online.artist.unread")) { Task { await readArtist() } }
                } else if read, albums.isEmpty {
                    Text("online.artist.none").foregroundStyle(.secondary)
                }
            }
        }
        .overlay { if !read, !failed { ProgressView().accessibilityLabel("online.loading") } }
        .navigationTitle(artist.name)
        .navigationBarTitleDisplayMode(.inline)
        .task { await readArtist() }
    }

    private func readArtist() async {
        guard !read else { return }
        failed = false
        let id = artist.id
        let features = library.features

        async let discography = features.onlineAnswer { try $0.artistAlbums(id: id, from: 0) }
        async let information = features.onlineAnswer { try $0.onlineArtist(id: id) }
        let page = await discography
        details = await information ?? nil
        guard let page else {
            failed = true
            return
        }
        failed = false
        albums = page.albums
        next = page.next
        read = true
    }

    private func readMore(from offset: UInt32) async {
        let id = artist.id
        readingMore = true
        defer { readingMore = false }

        guard let page = await library.features.onlineAnswer({ try $0.artistAlbums(id: id, from: offset) }) else { return }
        var seen = Set(albums.map(\.id))
        albums += page.albums.filter { seen.insert($0.id).inserted }
        next = page.next
    }
}

struct OnlineAlbumPage: View {
    @Environment(Library.self) private var library
    @ScaledMetric(relativeTo: .title2) private var coverEdge: CGFloat = 96
    let album: SearchAlbum
    @State private var releases: [SearchRelease] = []
    @State private var read = false
    @State private var failed = false

    var body: some View {
        ThemedList {
            Section {
                HStack(spacing: 16) {
                    OnlineCover(release: "", group: album.id, edge: coverEdge, corner: 12)
                    VStack(alignment: .leading, spacing: 4) {
                        Text(album.title).font(.title2.weight(.bold))
                        Text([album.artist, album.date].filter { !$0.isEmpty }.joined(separator: " · "))
                            .foregroundStyle(.secondary)
                    }
                }
            }
            Section("online.album.releases") {
                ForEach(releases, id: \.id) { release in
                    NavigationLink { OnlineReleasePage(release: release) } label: { OnlineReleaseRow(release: release) }
                }
                if failed {
                    ReadFailure(text: said("online.album.unread")) { Task { await readReleases() } }
                } else if read, releases.isEmpty {
                    Text("online.album.none").foregroundStyle(.secondary)
                }
            }
        }
        .overlay { if !read, !failed { ProgressView().accessibilityLabel("online.loading") } }
        .navigationTitle("online.album.title")
        .navigationBarTitleDisplayMode(.inline)
        .task { await readReleases() }
    }

    private func readReleases() async {
        guard !read else { return }
        let group = album.id
        failed = false
        guard let found = await library.features.onlineAnswer({ try $0.onlineReleases(group: group) }) else {
            failed = true
            return
        }
        releases = found
        read = true
    }
}

struct OnlineReleasePage: View {
    @Environment(Library.self) private var library
    let release: SearchRelease
    @State private var songs: [SearchSong] = []
    @State private var read = false
    @State private var failed = false
    @State private var actions = OnlineSongActions()

    var body: some View {
        ThemedList {
            OnlineSongsSection(songs: songs, heading: release.title, collected: true, actions: $actions)
            if failed {
                ReadFailure(text: said("online.release.unread")) { Task { await readSongs() } }
            } else if read, songs.isEmpty {
                Text("online.release.none").foregroundStyle(.secondary)
            }
        }
        .overlay { if !read, !failed { ProgressView().accessibilityLabel("online.loading") } }
        .navigationTitle(release.title)
        .toolbar { ToolbarItem(placement: .topBarTrailing) { DownloadsButton() } }
        .navigationBarTitleDisplayMode(.inline)
        .onlineSongActions($actions)
        .task { await readSongs() }
    }

    private func readSongs() async {
        guard !read else { return }
        let id = release.id
        failed = false
        guard let found = await library.features.onlineAnswer({ try $0.releaseSongs(id: id) }) else {
            failed = true
            return
        }
        songs = found
        read = true
    }
}
