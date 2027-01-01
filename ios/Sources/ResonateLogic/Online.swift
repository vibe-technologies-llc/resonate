import Foundation
import ResonateNative

public enum OnlineAsked {
    public static let settle: Duration = .milliseconds(450)
    private static let linkPrefixes = ["http://", "https://", "spotify:"]

    public static func asks(_ text: String) -> Bool {
        !text.isEmpty && invitationKind(text: text) == nil
    }

    public static func isLink(_ text: String) -> Bool {
        let lowered = text.lowercased()
        return linkPrefixes.contains { lowered.hasPrefix($0) }
    }
}

public enum OnlineAnswer: Equatable, Sendable {
    case link(OnlineCollection)
    case beyond(SearchFound)
    case nobodyAsked
    case unanswered(String?)
}

public struct OnlineFound: Equatable, Sendable {
    public let text: String
    public let answer: OnlineAnswer?

    public init(text: String = "", answer: OnlineAnswer? = nil) {
        self.text = text
        self.answer = answer
    }

    public var link: OnlineCollection? {
        if case .link(let collection) = answer { collection } else { nil }
    }

    public var beyond: SearchFound? {
        if case .beyond(let found) = answer { found } else { nil }
    }

    public var isEmpty: Bool {
        switch answer {
        case .link(let link): link.songs.isEmpty && link.releases.isEmpty && link.artists.isEmpty
        case .beyond(let found): found.isEmpty
        case .nobodyAsked, .unanswered, nil: true
        }
    }

    public var isUnanswered: Bool {
        switch answer {
        case .nobodyAsked, .unanswered: true
        case .link, .beyond, nil: false
        }
    }

    public var mayBeKept: Bool {
        switch answer {
        case .link: true
        case .beyond(let found): found.standing == .whole && found.unreached.isEmpty
        case .nobodyAsked, .unanswered, nil: false
        }
    }
}

extension SearchFound {
    public var isEmpty: Bool {
        songs.isEmpty && albums.isEmpty && artists.isEmpty && offeredSongs.isEmpty && offeredAlbums.isEmpty
            && offeredArtists.isEmpty
    }

    public var offersAnything: Bool {
        !offeredSongs.isEmpty || !offeredAlbums.isEmpty || !offeredArtists.isEmpty
    }

    public func album(of song: ServedSong) -> ServedAlbum? {
        guard let name = song.album, !name.isEmpty else { return nil }
        let named = offeredAlbums.filter { Self.same($0.name, name) && PlayedInPlace.sameService($0.uri, song.uri) }
        return named.first { album in
            guard let artist = album.artist, let performer = song.artist else { return false }
            return Self.same(artist, performer)
        } ?? (named.count == 1 ? named.first : nil)
    }

    public func artist(of song: ServedSong) -> ServedArtist? {
        guard let name = song.artist, !name.isEmpty else { return nil }
        return offeredArtists.first { Self.same($0.name, name) && PlayedInPlace.sameService($0.uri, song.uri) }
    }

    private static func same(_ one: String, _ other: String) -> Bool {
        one.compare(other, options: [.caseInsensitive, .diacriticInsensitive, .widthInsensitive]) == .orderedSame
    }

    public var isSettled: Bool { asking == nil }

    public var unreachedLine: String? {
        unreached.isEmpty ? nil : said("beyond.unreached", unreached.map(\.title).joined(separator: ", "))
    }

    public var refusalShown: String? {
        standing == .refused ? refusal : nil
    }
}

public enum BeyondStep: Equatable, Sendable {
    case asking(SearchFrom)
    case landed(SearchFound)
    case nobodyAsked
    case ended
}

public struct BeyondWalk<Player: Sendable>: Sendable {
    public typealias Begin = @Sendable (Player, String) async throws -> SearchBegun?
    public typealias Step = @Sendable (Player, UInt64) async throws -> SearchFound?
    public typealias End = @Sendable (Player, UInt64) -> Void

    private let begin: Begin
    private let step: Step
    private let end: End

    public init(begin: @escaping Begin, step: @escaping Step, end: @escaping End) {
        self.begin = begin
        self.step = step
        self.end = end
    }

    @MainActor
    public func follow(
        _ text: String,
        on player: Player,
        wanted: () -> Bool,
        tell: (BeyondStep) -> Void
    ) async throws {
        guard let begun = try await begin(player, text) else {
            if wanted() { tell(.nobodyAsked) }
            return
        }
        guard wanted() else {
            end(player, begun.walk)
            return
        }
        tell(.asking(begun.asking))

        while true {
            let found = try await step(player, begun.walk)
            guard wanted() else {
                end(player, begun.walk)
                return
            }
            guard let found else {
                tell(.ended)
                return
            }
            tell(.landed(found))
            if found.isSettled { return }
        }
    }
}

public struct OnlineAnswers: Sendable {
    private static let keptAtMost = 64

    private var kept: [String: OnlineFound] = [:]
    private var spellings: [String] = []

    public init() {}

    public func answer(for text: String) -> OnlineFound? {
        kept[text]
    }

    public mutating func keep(_ found: OnlineFound) {
        guard found.mayBeKept else { return }
        spellings.removeAll { $0 == found.text }
        spellings.append(found.text)
        kept[found.text] = found
        while spellings.count > Self.keptAtMost {
            kept[spellings.removeFirst()] = nil
        }
    }

    public mutating func forget() {
        self = OnlineAnswers()
    }
}
