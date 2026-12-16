import AppIntents
import ResonateLogic
import ResonateNative

struct ResumePlaybackIntent: AudioPlaybackIntent {
    static let title: LocalizedStringResource = "Play"
    static let description = IntentDescription("Starts music playing in Resonate: carries on with the song that was playing, or shuffles every song in the person's library when nothing was.")

    @Dependency private var library: Library

    init() {}

    @MainActor
    func perform() async throws -> some IntentResult & ProvidesDialog {
        let native = try await Spoken.player(of: library)
        let current = try await Work.inOrder { try native.snapshot().current }

        guard let current else {
            return .result(dialog: try await Spoken.shuffleEverything(in: library, from: native))
        }
        library.resume()
        return .result(dialog: "\(said("siri.resuming", current.title))")
    }
}

struct PlayFromLibraryIntent: AudioPlaybackIntent {
    static let title: LocalizedStringResource = "Play from Your Library"
    static let description = IntentDescription("Plays music from the person's own library in Resonate, replacing what is queued: a playlist, an artist, an album or songs that match what they asked for.")

    @Parameter(title: "Music", description: "What to play, in the person's words: the name of a playlist, an artist, an album or a song in their own library. A playlist of exactly that name is chosen first, then an artist, then an album, then the songs that match best.", requestValueDialog: "What would you like to play?")
    var music: String

    @Dependency private var library: Library

    init() {}

    @MainActor
    func perform() async throws -> some IntentResult & ProvidesDialog {
        let native = try await Spoken.player(of: library)
        let asked = music.trimmingCharacters(in: .whitespacesAndNewlines)
        let wanted = try await Work.aside { try Wanted.matching(asked, from: native) }

        guard let found = wanted.found else {
            return .result(dialog: "\(said("siri.nothing-matches", asked))")
        }
        library.play(wanted.tracks, at: 0)
        return .result(dialog: "\(found.playing)")
    }
}

struct AddToQueueIntent: AudioPlaybackIntent {
    static let title: LocalizedStringResource = "Add to Queue"
    static let description = IntentDescription("Adds music from the person's own library to the end of Resonate's queue, keeping what plays now; when nothing is queued it starts playing instead.")

    @Parameter(title: "Music", description: "What to play, in the person's words: the name of a playlist, an artist, an album or a song in their own library. A playlist of exactly that name is chosen first, then an artist, then an album, then the songs that match best.", requestValueDialog: "What would you like to add to the queue?")
    var music: String

    @Dependency private var library: Library

    init() {}

    @MainActor
    func perform() async throws -> some IntentResult & ProvidesDialog {
        .result(dialog: try await MusicAsked.queue(music, in: library, placed: .last))
    }
}

struct PlayNextIntent: AudioPlaybackIntent {
    static let title: LocalizedStringResource = "Play Next"
    static let description = IntentDescription("Puts music from the person's own library right after the song playing now in Resonate, keeping the rest of the queue; when nothing is queued it starts playing instead.")

    @Parameter(title: "Music", description: "What to play, in the person's words: the name of a playlist, an artist, an album or a song in their own library. A playlist of exactly that name is chosen first, then an artist, then an album, then the songs that match best.", requestValueDialog: "What would you like to hear next?")
    var music: String

    @Dependency private var library: Library

    init() {}

    @MainActor
    func perform() async throws -> some IntentResult & ProvidesDialog {
        .result(dialog: try await MusicAsked.queue(music, in: library, placed: .next))
    }
}

struct NowPlayingIntent: AppIntent {
    static let title: LocalizedStringResource = "What's Playing"
    static let description = IntentDescription("Tells which song Resonate is playing or paused on, with its artist and album, or that nothing is playing.")

    @Dependency private var library: Library

    init() {}

    @MainActor
    func perform() async throws -> some IntentResult & ProvidesDialog {
        let native = try await Spoken.player(of: library)
        let snapshot = try await Work.inOrder { try native.snapshot() }
        return .result(dialog: "\(SiriAnswer.nowPlaying(snapshot.current, transport: snapshot.transport))")
    }
}

struct SearchLibraryIntent: AppIntent {
    static let title: LocalizedStringResource = "Search Your Library"
    static let description = IntentDescription("Looks through the person's own music library in Resonate without playing anything, and names the playlists, artists, albums and songs that match.")

    @Parameter(title: "Search", description: "Words to look for in the person's library: part of a song title, an artist's name, an album title or a playlist name.", requestValueDialog: "What would you like to find?")
    var query: String

    @Dependency private var library: Library

    init() {}

    @MainActor
    func perform() async throws -> some IntentResult & ProvidesDialog {
        let native = try await Spoken.player(of: library)
        let asked = query.trimmingCharacters(in: .whitespacesAndNewlines)
        let answer = try await Work.aside {
            let playlists = SiriAnswer.playlistsNaming(asked, among: try native.playlists().map(\.name))
            let found = try native.searchLibrary(text: asked, limit: UInt32(SiriAnswer.mostSongsNamed))
            return SiriAnswer.found(asked, playlists: playlists, in: found)
        }
        return .result(dialog: "\(answer)")
    }
}

@available(iOS 27.3, *)
extension ResumePlaybackIntent: ToolIntent {}

@available(iOS 27.3, *)
extension PlayFromLibraryIntent: ToolIntent {}

@available(iOS 27.3, *)
extension AddToQueueIntent: ToolIntent {}

@available(iOS 27.3, *)
extension PlayNextIntent: ToolIntent {}

@available(iOS 27.3, *)
extension ShuffleLibraryIntent: ToolIntent {}

@available(iOS 27.3, *)
extension PlayFavouritesIntent: ToolIntent {}

@available(iOS 27.3, *)
extension NowPlayingIntent: ToolIntent {}

@available(iOS 27.3, *)
extension SearchLibraryIntent: ToolIntent {}

struct ShuffleLibraryIntent: AudioPlaybackIntent {
    static let title: LocalizedStringResource = "Shuffle Your Library"
    static let description = IntentDescription("Shuffles every song in the person's library in Resonate, replacing what is queued.")

    @Dependency private var library: Library

    init() {}

    @MainActor
    func perform() async throws -> some IntentResult & ProvidesDialog {
        let native = try await Spoken.player(of: library)
        return .result(dialog: try await Spoken.shuffleEverything(in: library, from: native))
    }
}

struct PlayFavouritesIntent: AudioPlaybackIntent {
    static let title: LocalizedStringResource = "Play Favourites"
    static let description = IntentDescription("Plays the songs the person marked as favourites in Resonate, replacing what is queued.")

    @Dependency private var library: Library

    init() {}

    @MainActor
    func perform() async throws -> some IntentResult & ProvidesDialog {
        let native = try await Spoken.player(of: library)
        var favourites = defaultTrackFilter()
        favourites.favourites = true
        let chosen = favourites
        let tracks = try await Work.aside { try Library.everyPage { try native.filteredTracks(filter: chosen, offset: $0, limit: Library.page) } }

        guard !tracks.isEmpty else {
            return .result(dialog: "\(said("siri.favourites.none"))")
        }
        library.play(tracks, at: 0)
        return .result(dialog: "\(said("siri.favourites.playing"))")
    }
}

struct ResonateShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: ResumePlaybackIntent(),
            phrases: [
                "Play \(.applicationName)",
                "Resume \(.applicationName)",
                "Play music in \(.applicationName)",
                "Play music with \(.applicationName)",
            ],
            shortTitle: "Play",
            systemImageName: "play.fill"
        )
        AppShortcut(
            intent: PlayFromLibraryIntent(),
            phrases: [
                "Play something in \(.applicationName)",
                "Play a song in \(.applicationName)",
                "Play an album in \(.applicationName)",
                "Play an artist in \(.applicationName)",
                "Play a playlist in \(.applicationName)",
                "Find music in \(.applicationName)",
            ],
            shortTitle: "Play from Library",
            systemImageName: "magnifyingglass"
        )
        AppShortcut(
            intent: ShuffleLibraryIntent(),
            phrases: [
                "Shuffle \(.applicationName)",
                "Shuffle my music in \(.applicationName)",
                "Shuffle my library in \(.applicationName)",
            ],
            shortTitle: "Shuffle All",
            systemImageName: "shuffle"
        )
        AppShortcut(
            intent: PlayFavouritesIntent(),
            phrases: [
                "Play my favourites in \(.applicationName)",
                "Play my favorites in \(.applicationName)",
                "Play favourites in \(.applicationName)",
            ],
            shortTitle: "Favourites",
            systemImageName: "heart.fill"
        )
        AppShortcut(
            intent: AddToQueueIntent(),
            phrases: [
                "Add to the queue in \(.applicationName)",
                "Queue a song in \(.applicationName)",
                "Queue an album in \(.applicationName)",
            ],
            shortTitle: "Add to Queue",
            systemImageName: "text.append"
        )
        AppShortcut(
            intent: PlayNextIntent(),
            phrases: [
                "Play next in \(.applicationName)",
                "Play a song next in \(.applicationName)",
            ],
            shortTitle: "Play Next",
            systemImageName: "text.insert"
        )
        AppShortcut(
            intent: NowPlayingIntent(),
            phrases: [
                "What's playing in \(.applicationName)",
                "What song is playing in \(.applicationName)",
                "What am I listening to in \(.applicationName)",
            ],
            shortTitle: "What's Playing",
            systemImageName: "music.note"
        )
        AppShortcut(
            intent: SearchLibraryIntent(),
            phrases: [
                "Search \(.applicationName)",
                "Search my library in \(.applicationName)",
            ],
            shortTitle: "Search Library",
            systemImageName: "magnifyingglass"
        )
    }
}

@MainActor
enum Spoken {
    static func player(of library: Library) async throws -> MobilePlayer {
        library.start()
        library.openAgain()
        return try await library.player()
    }

    static func shuffleEverything(in library: Library, from native: MobilePlayer) async throws -> IntentDialog {
        let shuffled = try await library.shuffleEntireLibrary(from: native)
        return "\(shuffled ? said("siri.shuffle.shuffling") : said("siri.shuffle.empty"))"
    }
}

enum Placed {
    case next
    case last
}

@MainActor
enum MusicAsked {
    static func queue(_ music: String, in library: Library, placed: Placed) async throws -> IntentDialog {
        let native = try await Spoken.player(of: library)
        let asked = music.trimmingCharacters(in: .whitespacesAndNewlines)
        let wanted = try await Work.aside { try Wanted.matching(asked, from: native) }
        let current = try await Work.inOrder { try native.snapshot().current }

        guard let found = wanted.found else { return "\(said("siri.nothing-matches", asked))" }
        guard current != nil else {
            library.play(wanted.tracks, at: 0)
            return "\(found.playing)"
        }
        switch placed {
        case .next:
            library.playNext(wanted.tracks)
            return "\(found.playingNext)"
        case .last:
            library.addToQueue(wanted.tracks)
            return "\(found.queued)"
        }
    }
}

struct Wanted: Sendable {
    let tracks: [Track]
    let found: SiriFound?

    static let nothing = Wanted(tracks: [], found: nil)

    nonisolated static func matching(_ asked: String, from native: MobilePlayer) throws -> Wanted {
        let folded = asked.searchFolded
        guard !folded.isEmpty else { return nothing }

        if let playlist = try native.playlists().first(where: { $0.name.searchFolded == folded }) {
            let tracks = try Library.everyPage { try native.playlistTracks(id: playlist.id, offset: $0, limit: Library.page) }
            return Wanted(tracks: tracks, found: tracks.isEmpty ? nil : .playlist(playlist.name))
        }

        let found = try native.searchLibrary(text: asked, limit: SearchModel.mostSongs)
        if let artist = found.artists.first(where: { $0.name.searchFolded == folded }) {
            let tracks = try native.artistTracks(name: artist.name)
            return Wanted(tracks: tracks, found: tracks.isEmpty ? nil : .artist(artist.shownName))
        }
        if let album = found.albums.first(where: { $0.title.searchFolded == folded }) {
            let tracks = try native.albumTracks(key: album.key)
            return Wanted(tracks: tracks, found: tracks.isEmpty ? nil : .album(title: album.shownTitle, artist: album.shownArtist))
        }
        guard let first = found.tracks.first else { return nothing }
        return Wanted(tracks: found.tracks, found: .song(first.shownTitle))
    }
}
