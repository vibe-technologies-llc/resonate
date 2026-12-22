import ResonateLogic
import ResonateNative
import SwiftUI

struct SeeAllPageHeader: View {
    let title: String
    let more: Bool
    let page: Destination

    var body: some View {
        if more {
            NavigationLink(value: page) { SectionTitle(title: title, opens: true) }
                .buttonStyle(.plain)
                .navigationLinkIndicatorVisibility(.hidden)
                .accessibilityAddTraits(.isHeader)
                .accessibilityHint(said("search.see-all.spoken", title.lowercased()))
        } else {
            SectionTitle(title: title).accessibilityAddTraits(.isHeader)
        }
    }
}

struct FavouritesArtwork: View {
    var corner = ShelfTile.rowCorner

    var body: some View {
        ShelfTile(symbol: "heart.fill", corner: corner, lit: true)
    }
}

struct ShelfTile: View {
    static let rowCorner: CGFloat = 10
    private static let markShare: CGFloat = 0.34

    let symbol: String
    var corner = ShelfTile.rowCorner
    var lit = false

    var body: some View {
        Rectangle()
            .fill(lit ? AnyShapeStyle(Color.worn) : AnyShapeStyle(.quaternary))
            .overlay {
                GeometryReader { proxy in
                    let side = min(proxy.size.width, proxy.size.height) * Self.markShare
                    Image(systemName: symbol)
                        .resizable()
                        .scaledToFit()
                        .foregroundStyle(lit ? AnyShapeStyle(Color.wornInk) : AnyShapeStyle(.tint))
                        .frame(width: side, height: side)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            }
            .clipShape(.rect(cornerRadius: corner, style: .continuous))
            .accessibilityHidden(true)
            .allowsHitTesting(false)
    }
}

struct PlaylistShelfRow: View {
    @Environment(Library.self) private var library
    @ScaledMetric(relativeTo: .body) private var artworkEdge: CGFloat = 56
    let playlist: MusicPlaylist

    var body: some View {
        let kind = SharedPlaylistWords.kind(shared: library.features.together.shared(playlist.id)?.mayEdit, followed: playlist.followed) ?? said("playlist.kind")
        HStack(spacing: 14) {
            PlaylistArtwork(playlist: playlist).frame(width: artworkEdge, height: artworkEdge)
            VStack(alignment: .leading, spacing: 2) {
                Text(playlist.name).font(.body.weight(.medium)).titleLines()
                Text("\(kind) · \(said("counted.songs", Int(playlist.songs)))").font(.subheadline).foregroundStyle(Color.quiet)
            }
        }
        .accessibilityElement(children: .combine)
    }
}

struct PlaylistShelf: View {
    @ScaledMetric(relativeTo: .subheadline) private var edge: CGFloat = 140
    let playlists: [MusicPlaylist]

    var body: some View {
        Shelf(spacing: 14) {
            ForEach(playlists, id: \.id) { playlist in
                NavigationLink(value: Destination.playlist(playlist.id)) {
                    VStack(alignment: .leading, spacing: 4) {
                        PlaylistArtwork(playlist: playlist)
                            .frame(width: edge, height: edge)
                        Text(playlist.name)
                            .font(.subheadline.weight(.medium))
                            .titleLines()
                        Text(said("counted.songs", Int(playlist.songs)))
                            .font(.caption)
                            .foregroundStyle(Color.quiet)
                            .titleLines()
                    }
                    .frame(width: edge, alignment: .leading)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .collectionActions(.playlist(playlist.id))
            }
        }
        .listRowInsets(EdgeInsets(top: 8, leading: 0, bottom: 8, trailing: 0))
        .listRowSeparator(.hidden)
    }
}

struct PlaylistNameField: View {
    var initial = ""
    var confirm = said("common.save")
    let save: (String) -> Void
    @State private var name = ""

    var body: some View {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        TextField("playlists.name", text: $name)
            .onAppear { name = initial }
        Button("common.cancel", role: .cancel) {}
        Button(confirm) { save(trimmed) }
            .disabled(trimmed.isEmpty)
    }
}

struct PlaylistArtwork: View {
    private static let rowsSampled: UInt32 = 32
    private static let coversShown = 4

    @Environment(Library.self) private var library
    let playlist: MusicPlaylist?
    var corner: CGFloat = 10
    @State private var covers: [Track]?

    var body: some View {
        let name = playlist?.name ?? ""
        let held = playlist.flatMap { PlaylistCovers.held(for: $0) }
        MosaicArtwork(covers: covers ?? held ?? [], mark: "music.note.list", name: name, corner: corner)
            .task(id: "\(playlist?.id ?? 0):\(playlist?.revision ?? 0)") {
                guard let playlist else { return }
                if let held = PlaylistCovers.held(for: playlist) {
                    covers = held
                    return
                }
                guard let native = try? await library.player() else { return }
                let id = playlist.id
                let sampled = Self.rowsSampled
                let shown = Self.coversShown
                let found = try? await Work.onScreen { distinctSleeves(of: try native.playlistTracks(id: id, offset: 0, limit: sampled), keeping: shown) }
                guard !Task.isCancelled else { return }

                if let found { PlaylistCovers.keep(found, for: playlist) }
                covers = found ?? []
            }
    }

}

@MainActor
enum PlaylistCovers {
    private struct Held {
        let revision: UInt64
        let covers: [Track]
    }

    private static var kept: [UInt64: Held] = [:]

    static func held(for playlist: MusicPlaylist) -> [Track]? {
        guard let held = kept[playlist.id], held.revision == playlist.revision else { return nil }
        return held.covers
    }

    static func keep(_ covers: [Track], for playlist: MusicPlaylist) {
        kept[playlist.id] = Held(revision: playlist.revision, covers: covers)
    }
}

func distinctSleeves(of tracks: [Track], among sampled: Int = 32, keeping count: Int = 4) -> [Track] {
    var seen = Set<String>()
    let sleeves = tracks.prefix(sampled).filter { seen.insert(albumKey(album: $0.album, artist: $0.artist, albumArtist: $0.albumArtist) ?? "").inserted }
    return Array(sleeves.prefix(count))
}

func collectionSummary(_ tracks: [Track]) -> String {
    let minutes = tracks.reduce(UInt64(0)) { $0 + $1.durationMs } / 60_000
    let length = minutes >= 60 ? said("collection.length.hours", Int(minutes / 60), Int(minutes % 60)) : said("collection.length.minutes", Int(minutes))
    return "\(said("counted.songs", tracks.count)) · \(length)"
}

struct CollectionHeader<Artwork: View>: View {
    @Environment(Library.self) private var library
    let title: String
    let subtitle: String
    let tracks: [Track]
    var summary: String?
    var spec: String?
    var openSubtitle: (() -> Void)?
    @ViewBuilder let artwork: () -> Artwork

    var body: some View {
        SleeveHeader(
            title: title,
            subtitle: subtitle,
            summary: summary ?? collectionSummary(tracks),
            spec: spec ?? sharedQuality(tracks),
            openSubtitle: openSubtitle,
            playable: !tracks.isEmpty,
            play: { library.play(tracks, at: 0) },
            shuffle: { library.shuffle(tracks) },
            artwork: artwork
        )
    }
}

struct CollectionMenu: View {
    @Environment(Navigation.self) private var navigation
    @Environment(Library.self) private var library
    let tracks: [Track]
    var artist: String?
    var editsTags = false
    var keeping: SavedSearch?
    var keepingAs = ""
    @State private var choosingPlaylist = false
    @State private var queued = 0

    var body: some View {
        Menu("common.more", systemImage: "ellipsis") {
            CollectionQueueActions(tracks: tracks, choosingPlaylist: $choosingPlaylist, queued: $queued)
            if let artist, !artist.isEmpty {
                Section {
                    Button("song.go-to-artist", systemImage: "music.mic") { navigation.open(.artist(artist)) }
                }
            }
            if editsTags {
                Section {
                    Button("album.edit-tags", systemImage: "pencil") { navigation.editTags(tracks) }
                }
            }
            if let keeping {
                Section {
                    if library.features.playlists.contains(where: { $0.search == keeping }) {
                        Button("mix.kept-as-playlist", systemImage: "checkmark") {}.disabled(true)
                    } else {
                        Button("mix.keep-as-playlist", systemImage: "bookmark") { keep(keeping) }
                    }
                }
            }
        }
        .disabled(tracks.isEmpty)
        .sensoryFeedback(.success, trigger: queued)
        .sheet(isPresented: $choosingPlaylist) { PlaylistPicker(tracks: tracks).sheetSized() }
    }
}

extension CollectionMenu {
    private func keep(_ search: SavedSearch) {
        let name = keepingAs
        library.features.keepSearchAsPlaylist(name, search: search) { problem in
            if let problem {
                library.fail(problem)
            } else {
                library.notice(said("mix.kept", name))
            }
        }
    }
}

struct CollectionQueueActions: View {
    @Environment(Library.self) private var library
    let tracks: [Track]
    @Binding var choosingPlaylist: Bool
    @Binding var queued: Int

    var body: some View {
        Section {
            Button("song.play-next", systemImage: "text.line.first.and.arrowtriangle.forward") {
                queued += 1
                library.playNext(tracks)
            }
            Button("song.add-to-queue", systemImage: "text.line.last.and.arrowtriangle.forward") {
                queued += 1
                library.addToQueue(tracks)
            }
        }
        Section {
            Button("song.add-to-playlist", systemImage: "text.badge.plus") { choosingPlaylist = true }
        }
    }
}

struct ReadFailure: View {
    let text: String
    let retry: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Label(text, systemImage: "exclamationmark.triangle")
                .foregroundStyle(Color.quiet)
            Button("common.try-again", action: retry)
        }
    }
}

struct AlbumView: View {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    @Environment(\.dismiss) private var dismiss
    @State private var key: String
    @State private var album: AlbumHit?
    @State private var tracks: [Track] = []
    @State private var notHeld: [SearchSong] = []
    @State private var read = false
    @State private var failure: String?

    init(key: String) {
        _key = State(initialValue: key)
    }

    var body: some View {
        let shownTitle = album?.shownTitle ?? ""
        let artist = album?.artist ?? ""
        let discs = AlbumDisc.of(tracks, notHeld: notHeld)
        List {
            CollectionHeader(
                title: shownTitle,
                subtitle: album?.shownArtist ?? "",
                tracks: tracks,
                summary: ([album?.year.map(String.init)].compactMap { $0 } + [collectionSummary(tracks)]).joined(separator: " · "),
                openSubtitle: artist.isEmpty || album?.variousArtists == true ? nil : { navigation.open(.artist(artist)) }
            ) {
                ArtworkView(track: tracks.first, corner: 0, lettered: shownTitle)
            }
            if let failure {
                ReadFailure(text: failure) { Task { await load() } }
            } else if read, tracks.isEmpty {
                Text("album.empty").foregroundStyle(Color.quiet)
            }
            ForEach(discs) { disc in
                if discs.count > 1 {
                    SectionTitle(title: said("album.disc", Int(disc.number)))
                        .accessibilityAddTraits(.isHeader)
                        .sectionTitleRow(first: disc.id == discs.first?.id)
                }
                ForEach(disc.rows) { row in
                    switch row {
                    case .held(let track):
                        TrackRow(track: track, numbered: track.trackNumber, credited: track.artist != artist) {
                            library.play(tracks, selected: track)
                        }
                        .listRowBackground(Color.clear)
                    case .notHeld(let song):
                        NotHeldSongRow(song: song, credited: song.artist != artist)
                            .listRowBackground(Color.clear)
                    }
                }
            }
        }
        .listStyle(.plain)
        .background(BackdropView(track: tracks.first, moving: false))
        .scrollContentBackground(.hidden)
        .modifier(SleevePage(title: shownTitle))
        .toolbar { CollectionMenu(tracks: tracks, artist: album?.variousArtists == true ? nil : artist, editsTags: true) }
        .background { CatalogReading(subject: key) { await load() } }
        .task(id: key) { await learnTheRelease() }
    }

    private func learnTheRelease() async {
        guard let native = try? await library.player() else { return }
        let key = key
        guard (try? await Work.aside { try native.learnAlbumSongs(key: key) }) == true else { return }
        guard !Task.isCancelled, self.key == key else { return }
        await load()
    }

    private func load() async {
        guard let native = try? await library.player() else { return }
        let key = key
        let found: AlbumHit?
        let rows: [Track]
        let lacking: [SearchSong]
        do {
            (found, rows, lacking) = try await Work.onScreen {
                (try native.album(key: key), try native.albumTracks(key: key), try native.albumSongsNotHeld(key: key))
            }
        } catch {
            failure = explained(error)
            return
        }
        guard !Task.isCancelled, self.key == key else { return }
        failure = nil
        if rows.isEmpty, let shown = tracks.compactMap({ library.artworkTrack($0.id) }).first {
            let moved = albumKey(album: shown.album, artist: shown.artist, albumArtist: shown.albumArtist)
            guard let moved else { return dismiss() }
            guard moved == key else {
                self.key = moved
                return
            }
        }
        if album != found { album = found }
        if tracks != rows { tracks = rows }
        if notHeld != lacking { notHeld = lacking }
        if !read { read = true }
    }
}

struct NotHeldSongRow: View {
    @Environment(Library.self) private var library
    @ScaledMetric(relativeTo: .callout) private var numberWidth: CGFloat = 28
    let song: SearchSong
    var numbered = true
    var credited = true
    var showsAlbum = false

    var body: some View {
        let features = library.features
        let downloads = features.downloads
        let standing = downloads.standing(of: song)
        Button {
            guard standing.startsOnTap else { return }
            downloads.enqueue([song])
        } label: {
            HStack(spacing: 12) {
                if numbered {
                    Text(song.position.map(String.init) ?? "")
                        .font(.callout.monospacedDigit())
                        .foregroundStyle(Color.quiet)
                        .frame(width: numberWidth)
                }
                VStack(alignment: .leading, spacing: 2) {
                    Text(song.title)
                        .font(.body)
                        .foregroundStyle(Color.quiet)
                        .titleLines()
                    if credited, !song.artist.isEmpty {
                        Text(song.artist)
                            .font(.subheadline)
                            .foregroundStyle(Color.quiet)
                            .titleLines()
                    }
                    if showsAlbum, !song.album.isEmpty {
                        Text(song.album)
                            .font(.caption)
                            .foregroundStyle(Color.quiet)
                            .titleLines()
                    }
                    if standing != .available {
                        OnlineSongCaption(standing: standing)
                    }
                }
                Spacer(minLength: 0)
                if standing == .available, let duration = song.durationMs {
                    Text(clock(duration)).figure()
                }
                DownloadBadge(standing: standing) { downloads.cancel(song) }
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .swipeActions(edge: .trailing) {
            Button("song.save-for-later", systemImage: "bookmark") { features.saveWanted([song]) }
                .tint(.indigo)
        }
        .contextMenu {
            Button("song.download", systemImage: "arrow.down.circle") { downloads.enqueue([song]) }
                .disabled(!standing.startsOnTap)
            Button("song.save-for-later", systemImage: "bookmark") { features.saveWanted([song]) }
        }
        .songRowInsets()
        .accessibilityElement(children: .combine)
        .accessibilityValue("song.not-in-library")
        .accessibilityHint(standing.startsOnTap ? said("song.download.hint") : "")
        .accessibilityActions {
            if standing.cancellable {
                Button("song.download.cancel") { downloads.cancel(song) }
            }
        }
    }
}

struct ArtistView: View {
    private static let topSongs: UInt32 = 5
    private static let gutter: CGFloat = 16

    @Environment(Library.self) private var library
    @Environment(\.scenePhase) private var phase
    @ScaledMetric(relativeTo: .subheadline) private var albumEdge: CGFloat = 140
    @State private var name: String
    @State private var albums: [AlbumHit] = []
    @State private var tracks: [Track] = []
    @State private var top: [Track] = []
    @State private var releasesLacked: [ReleaseNotHeld] = []
    @State private var songsLacked: [SearchSong] = []
    @State private var openRelease: ReleaseNotHeld?
    @State private var seeingAll = false
    @State private var seeingAllLacked = false
    @State private var read = false
    @State private var failure: String?

    init(name: String) {
        _name = State(initialValue: name)
    }

    var body: some View {
        let shownName = name.isEmpty ? said("artist.unknown") : name
        List {
            CollectionHeader(
                title: shownName,
                subtitle: "",
                tracks: tracks,
                summary: "\(said("counted.albums", albums.count)) · \(said("counted.songs", tracks.count))"
            ) {
                ArtworkView(track: tracks.first, corner: 0, portrait: true, lettered: shownName)
            }
            if let failure {
                ReadFailure(text: failure) { Task { await load() } }
            } else if read, tracks.isEmpty {
                Text("artist.empty").foregroundStyle(Color.quiet)
            }
            if !albums.isEmpty {
                Group {
                    SectionTitle(title: said("library.albums"))
                        .accessibilityAddTraits(.isHeader)
                        .sectionTitleRow()
                    ScrollView(.horizontal, showsIndicators: false) {
                        LazyHStack(alignment: .top, spacing: 14) {
                            ForEach(albums, id: \.key) { album in
                                NavigationLink(value: album.destination) {
                                    VStack(alignment: .leading, spacing: 4) {
                                        ArtworkView(track: library.artworkTrack(album.artworkTrack), corner: Measure.coverCorner)
                                            .frame(width: albumEdge, height: albumEdge)
                                        Text(album.shownTitle)
                                            .font(.subheadline.weight(.medium))
                                            .titleLines()
                                        Text(album.year.map(String.init) ?? said("counted.songs", Int(album.songs)))
                                            .font(.caption)
                                            .foregroundStyle(Color.quiet)
                                    }
                                    .frame(width: albumEdge)
                                    .accessibilityElement(children: .combine)
                                }
                                .buttonStyle(.plain)
                                .collectionActions(.album(album.key), artist: album.variousArtists ? nil : album.artist)
                            }
                        }
                        .scrollTargetLayout()
                    }
                    .scrollTargetBehavior(.viewAligned)
                    .contentMargins(.horizontal, Self.gutter, for: .scrollContent)
                    .listRowInsets(EdgeInsets(top: 0, leading: 0, bottom: 0, trailing: 0))
                }
                .bareRow()
            }
            if !releasesLacked.isEmpty {
                Group {
                    SectionTitle(title: NotInYourLibrary.heading(releasesLacked.count, .release))
                        .accessibilityAddTraits(.isHeader)
                        .sectionTitleRow()
                    ScrollView(.horizontal, showsIndicators: false) {
                        LazyHStack(alignment: .top, spacing: 14) {
                            ForEach(releasesLacked, id: \.group) { release in
                                Button {
                                    openRelease = release
                                } label: {
                                    VStack(alignment: .leading, spacing: 4) {
                                        UnheldSleeve(group: release.group, covered: release.covered, edge: albumEdge)
                                        Text(release.title)
                                            .font(.subheadline.weight(.medium))
                                            .foregroundStyle(Color.quiet)
                                            .titleLines()
                                        Text(NotInYourLibrary.line(release))
                                            .font(.caption)
                                            .foregroundStyle(Color.quiet)
                                    }
                                    .frame(width: albumEdge)
                                    .accessibilityElement(children: .combine)
                                    .accessibilityValue("song.not-in-library")
                                    .accessibilityHint("artist.lacked.release.hint")
                                }
                                .buttonStyle(.plain)
                            }
                        }
                    }
                    .contentMargins(.horizontal, Self.gutter, for: .scrollContent)
                    .listRowInsets(EdgeInsets(top: 0, leading: 0, bottom: 0, trailing: 0))
                }
                .bareRow()
            }
            if !tracks.isEmpty {
                let shown = seeingAll || top.isEmpty ? tracks : top
                SeeAllHeader(title: seeingAll ? said("artist.songs") : said("artist.top-songs"), more: !seeingAll && tracks.count > top.count) {
                    seeingAll = true
                }
                .sectionTitleRow()
                ForEach(shown, id: \.id) { track in
                    TrackRow(track: track, showsAlbum: true) {
                        library.play(shown, selected: track)
                    }
                }
                .listRowBackground(Color.clear)
            }
            if !songsLacked.isEmpty {
                let lacked = NotInYourLibrary.shown(songsLacked, all: seeingAllLacked)
                SectionTitle(title: NotInYourLibrary.heading(songsLacked.count, .song))
                    .accessibilityAddTraits(.isHeader)
                    .sectionTitleRow()
                ForEach(lacked, id: \.id) { song in
                    NotHeldSongRow(song: song, numbered: false, showsAlbum: true)
                        .listRowBackground(Color.clear)
                }
                if lacked.count < songsLacked.count {
                    Button(said("artist.lacked.show-all", songsLacked.count)) { seeingAllLacked = true }
                        .bareRow()
                }
            }
        }
        .listStyle(.plain)
        .listSectionSpacing(0)
        .background(BackdropView(track: tracks.first, moving: false))
        .scrollContentBackground(.hidden)
        .modifier(SleevePage(title: shownName))
        .toolbar { CollectionMenu(tracks: tracks) }
        .sheet(item: $openRelease) { release in
            UnheldReleaseSheet(artist: name, release: release)
        }
        .background { CatalogReading(subject: name) { await load() } }
        .task(id: "\(name):\(phase == .background)") { await learnTheDiscography() }
    }

    private func learnTheDiscography() async {
        guard phase != .background, let native = try? await library.player() else { return }
        let name = name
        if (try? await Work.aside { try native.learnArtistDiscography(name: name) }) == true {
            await readWhatIsLacked(native)
        }
        while !Task.isCancelled {
            let read = (try? await Work.aside { try native.learnArtistSongs(name: name) }) ?? 0
            guard read > 0 else { break }
            await readWhatIsLacked(native)
        }
        while !Task.isCancelled {
            let covered = (try? await Work.aside { try native.learnArtistCovers(name: name) }) ?? 0
            guard covered > 0 else { break }
            await readReleasesLacked(native)
        }
    }

    private func readReleasesLacked(_ native: MobilePlayer) async {
        let name = name
        guard let releases = try? await Work.onScreen({ try native.artistReleasesNotHeld(name: name) }) else { return }
        if releasesLacked != releases { releasesLacked = releases }
    }

    private func readWhatIsLacked(_ native: MobilePlayer) async {
        let name = name
        guard let (releases, songs) = try? await Work.onScreen({
            (try native.artistReleasesNotHeld(name: name), try native.artistSongsNotHeld(name: name))
        }) else { return }
        if releasesLacked != releases { releasesLacked = releases }
        if songsLacked != songs { songsLacked = songs }
    }

    private func load() async {
        guard let native = try? await library.player() else { return }
        let name = name
        let most = Self.topSongs
        let found: [AlbumHit]
        let rows: [Track]
        let played: [Track]
        let releases: [ReleaseNotHeld]
        let songs: [SearchSong]
        do {
            (found, rows, played, releases, songs) = try await Work.onScreen {
                (
                    try native.albumsBy(name: name),
                    try native.artistTracks(name: name),
                    try native.mostPlayedBy(name: name, limit: most),
                    try native.artistReleasesNotHeld(name: name),
                    try native.artistSongsNotHeld(name: name)
                )
            }
        } catch {
            failure = explained(error)
            return
        }
        failure = nil
        if rows.isEmpty, let shown = tracks.compactMap({ library.artworkTrack($0.id) }).first {
            let followed = await Self.artist(holding: shown, native)
            if let followed, followed != name {
                self.name = followed
                return
            }
        }
        if albums != found { albums = found }
        if tracks != rows { tracks = rows }
        if top != played { top = played }
        if releasesLacked != releases { releasesLacked = releases }
        if songsLacked != songs { songsLacked = songs }
        if !read { read = true }
    }
}

extension ReleaseNotHeld: Identifiable {
    public var id: String { group }
}

final class UnheldSleeves: @unchecked Sendable {
    static let shared = UnheldSleeves()

    private static let costLimit = 16 * 1024 * 1024

    private let cache: NSCache<NSString, UIImage> = {
        let cache = NSCache<NSString, UIImage>()
        cache.totalCostLimit = costLimit
        return cache
    }()

    static func name(of group: String, edge: Int) -> String {
        "\(group)@\(edge)"
    }

    func picture(named name: String) -> UIImage? {
        cache.object(forKey: name as NSString)
    }

    func keep(_ picture: UIImage, named name: String) {
        cache.setObject(picture, forKey: name as NSString, cost: ArtworkDecoder.cost(of: picture))
    }
}

struct UnheldSleeve: View {
    @Environment(Library.self) private var library
    @Environment(\.displayScale) private var displayScale
    let group: String
    let covered: Bool
    let edge: CGFloat
    @State private var picture: UIImage?

    var body: some View {
        Group {
            if let picture {
                Image(uiImage: picture)
                    .resizable()
                    .scaledToFill()
                    .frame(width: edge, height: edge)
                    .clipped()
                    .modifier(ArtworkClip(circle: false, corner: 8))
                    .opacity(0.5)
                    .accessibilityHidden(true)
            } else {
                OnlinePlaceholder(symbol: "opticaldisc")
                    .frame(width: edge, height: edge)
            }
        }
        .task(id: "\(group):\(covered)") {
            guard covered, let native = try? await library.player() else {
                picture = nil
                return
            }
            let group = self.group
            let pixels = Int((edge * displayScale).rounded(.up))
            let name = UnheldSleeves.name(of: group, edge: pixels)
            if let kept = UnheldSleeves.shared.picture(named: name) {
                picture = kept
                return
            }
            let decoded = try? await Work.aside { () -> UIImage? in
                guard let bytes = try native.unheldReleaseCover(group: group), let image = ArtworkDecoder.thumbnail(bytes, edge: pixels) else {
                    return nil
                }
                UnheldSleeves.shared.keep(image, named: name)
                return image
            }
            guard !Task.isCancelled else { return }
            picture = decoded
        }
    }
}

struct UnheldReleaseSheet: View {
    @Environment(Library.self) private var library
    @Environment(\.dismiss) private var dismiss
    let artist: String
    let release: ReleaseNotHeld
    @State private var songs: [SearchSong] = []
    @State private var read = false
    @State private var failed = false

    var body: some View {
        NavigationStack {
            List {
                DownloadProgress()
                if !songs.isEmpty {
                    Section {
                        Button(said("release.download-all", songs.count), systemImage: "arrow.down.circle") {
                            library.features.downloads.enqueue(songs)
                        }
                    }
                    Section(NotInYourLibrary.line(release)) {
                        ForEach(songs, id: \.id) { song in
                            NotHeldSongRow(song: song)
                        }
                    }
                }
                if failed {
                    ReadFailure(text: said("release.unread")) { Task { await readSongs() } }
                } else if read, songs.isEmpty {
                    Text("release.nothing-missing").foregroundStyle(Color.quiet)
                }
            }
            .overlay { if !read, !failed { ProgressView().accessibilityLabel("common.loading") } }
            .navigationTitle(release.title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("common.done") { dismiss() } } }
            .task { await readSongs() }
        }
    }

    private func readSongs() async {
        guard let native = try? await library.player() else { return }
        let artist = artist
        let group = release.group
        failed = false
        do {
            if !release.songsRead {
                _ = try await Work.aside { try native.learnReleaseSongs(group: group) }
            }
            songs = try await Work.onScreen { try native.releaseSongsNotHeld(artist: artist, group: group) }
            read = true
        } catch {
            failed = true
        }
    }
}

extension ArtistView {
    fileprivate static func artist(holding shown: Track, _ native: MobilePlayer) async -> String? {
        for candidate in [shown.artist, shown.albumArtist] {
            let holding = try? await Work.aside { try native.artistTracks(name: candidate) }
            if holding?.contains(where: { $0.id == shown.id }) == true { return candidate }
        }
        return nil
    }
}

struct PageSearchField: View {
    @FocusState private var focused: Bool
    let prompt: String
    @Binding var text: String

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass")
                .foregroundStyle(Color.quiet)
                .accessibilityHidden(true)
            TextField(prompt, text: $text, prompt: Text(prompt).foregroundStyle(Color.quiet))
                .textFieldStyle(.plain)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .submitLabel(.search)
                .focused($focused)
            if !text.isEmpty {
                Button { text = "" } label: {
                    Image(systemName: "xmark.circle.fill")
                        .foregroundStyle(Color.quiet)
                        .frame(width: Measure.touch, height: Measure.touch)
                        .contentShape(.rect)
                        .accessibilityLabel("library.search.clear")
                }
                .buttonStyle(.plain)
            }
        }
        .padding(.leading, 14)
        .frame(minHeight: Measure.touch)
        .background(Color.primary.opacity(0.08), in: .capsule)
        .contentShape(.capsule)
        .onTapGesture { focused = true }
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isSearchField)
        .listRowInsets(EdgeInsets(top: 4, leading: Measure.gutter, bottom: 8, trailing: Measure.gutter))
        .bareRow()
    }
}

struct FavouritesView: View {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    @State private var search = ""
    @State private var keyed = SongKeys.empty
    @State private var keyedAt: Listed?
    @State private var found: [Track] = []
    @State private var foundFor = ""
    @State private var ordered: OrderedFavourites?
    @State private var window = RowWindow()

    private struct Asked: Equatable {
        let listed: Listed
        let folded: String
    }

    private struct Listed: Equatable {
        let epoch: Int
        let ordering: SongOrdering
    }

    private struct OrderedFavourites {
        let listed: Listed
        let tracks: [Track]
    }

    var body: some View {
        @Bindable var library = library
        let folded = search.trimmingCharacters(in: .whitespacesAndNewlines).searchFolded
        let favourites = library.favouriteTracks
        let listing = Listed(epoch: library.favouriteEpoch, ordering: library.favouritesOrder)
        let listed = listing.ordering == .newestFirst ? favourites : ordered?.tracks ?? favourites
        let shown = folded.isEmpty ? listed : found
        List {
            CollectionHeader(title: said("favourites.title"), subtitle: "", tracks: favourites) {
                MosaicArtwork(covers: distinctSleeves(of: favourites), mark: "heart.fill", name: "", corner: 0)
            }
            if !favourites.isEmpty {
                PageSearchField(prompt: said("favourites.search.prompt"), text: $search)
            }
            if favourites.isEmpty {
                VStack(spacing: 12) {
                    Text("favourites.empty")
                        .multilineTextAlignment(.center)
                        .foregroundStyle(Color.quiet)
                    Button("favourites.browse-songs") { navigation.showLibrary(.songs, in: library) }.buttonStyle(.glass)
                }
                .frame(maxWidth: .infinity)
                .listRowSeparator(.hidden)
            } else if shown.isEmpty, folded.isEmpty || foundFor == folded {
                NoneMatch(kind: "favourites", query: search, symbol: "magnifyingglass")
            }
            ForEach(shown.prefix(window.shown(of: shown.count)), id: \.id) { track in
                TrackRow(track: track) {
                    library.play(shown, selected: track)
                }
            }
            .bareRow()
            if window.holdsMore(than: shown.count) {
                MoreRows { window.widen() }
                    .bareRow()
            }
        }
        .listStyle(.plain)
        .scrollDismissesKeyboard(.immediately)
        .onChange(of: library.favouritesOrder) { window = RowWindow() }
        .onChange(of: folded) { window = RowWindow() }
        .task(id: listing) { await order(listing) }
        .task(id: Asked(listed: listing, folded: folded)) {
            guard !folded.isEmpty else { return }
            try? await Task.sleep(for: .milliseconds(150))
            guard !Task.isCancelled else { return }
            if keyedAt != listing {
                let tracks = listed
                keyed = (try? await Work.onScreen { SongKeys.of(tracks) }) ?? keyed
                guard !Task.isCancelled else { return }
                keyedAt = listing
            }
            let keys = keyed
            let matching = (try? await Work.onScreen { keys.matching(folded) }) ?? []
            guard !Task.isCancelled else { return }
            found = matching
            foundFor = folded
        }
        .background(BackdropView(track: favourites.first, moving: false))
        .scrollContentBackground(.hidden)
        .modifier(SleevePage(title: said("favourites.title")))
        .toolbar {
            if !favourites.isEmpty {
                ToolbarItem(placement: .topBarTrailing) { SongOrderMenu(ordering: $library.favouritesOrder) }
                ToolbarSpacer(.fixed, placement: .topBarTrailing)
            }
            ToolbarItem(placement: .topBarTrailing) { CollectionMenu(tracks: favourites) }
        }
    }

    private func order(_ listing: Listed) async {
        guard listing.ordering != .newestFirst else {
            ordered = nil
            return
        }
        guard ordered?.listed != listing else { return }
        let filter = listing.ordering.favourites()
        let favourites = library.favouriteTracks
        do {
            let native = try await library.player()
            let read = try await Work.onScreen {
                let held = Set(favourites.map(\.id))
                return try Library.everyPage { try native.filteredTracks(filter: filter, offset: $0, limit: Library.page) }
                    .filter { held.contains($0.id) }
            }
            guard !Task.isCancelled else { return }
            ordered = OrderedFavourites(listed: listing, tracks: read)
        } catch {
            guard !Task.isCancelled else { return }
            library.report(error)
        }
    }
}

enum CollectionSource: Sendable {
    case album(String)
    case artist(String)
    case playlist(UInt64)

    nonisolated func tracks(_ native: MobilePlayer) throws -> [Track] {
        switch self {
        case .album(let key): try native.albumTracks(key: key)
        case .artist(let name): try native.artistTracks(name: name)
        case .playlist(let id): try Library.everyPage { try native.playlistTracks(id: id, offset: $0, limit: Library.page) }
        }
    }
}

struct PickedTracks: Identifiable {
    let id = UUID()
    let tracks: [Track]
}

struct CollectionActions: ViewModifier {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    let source: CollectionSource
    var artist: String?

    func body(content: Content) -> some View {
        content
            .contextMenu {
                Section {
                    Button("common.play", systemImage: "play.fill") { act { library.play($0, at: 0) } }
                    Button("common.shuffle", systemImage: "shuffle") { act { library.shuffle($0) } }
                }
                Section {
                    Button("song.play-next", systemImage: "text.line.first.and.arrowtriangle.forward") { act { library.playNext($0) } }
                    Button("song.add-to-queue", systemImage: "text.line.last.and.arrowtriangle.forward") { act { library.addToQueue($0) } }
                }
                Section {
                    Button("song.add-to-playlist", systemImage: "text.badge.plus") { act { navigation.addToPlaylist($0) } }
                    if let artist, !artist.isEmpty {
                        Button("song.go-to-artist", systemImage: "music.mic") { navigation.open(.artist(artist)) }
                    }
                }
            }
            .swipeActions(edge: .leading, allowsFullSwipe: true) {
                Button("song.play-next", systemImage: "text.line.first.and.arrowtriangle.forward") { act { library.playNext($0) } }
                    .tint(.indigo)
                Button("song.add-to-queue", systemImage: "text.line.last.and.arrowtriangle.forward") { act { library.addToQueue($0) } }
                    .tint(.orange)
            }
    }

    private func act(_ action: @escaping @MainActor ([Track]) -> Void) {
        let source = source
        Task {
            do {
                let native = try await library.player()
                let tracks = try await Work.onScreen { try source.tracks(native) }
                guard !tracks.isEmpty else { return }
                navigation.feelQueued()
                action(tracks)
            } catch {
                library.report(error)
            }
        }
    }
}

extension View {
    func collectionActions(_ source: CollectionSource, artist: String? = nil) -> some View {
        modifier(CollectionActions(source: source, artist: artist))
    }
}
