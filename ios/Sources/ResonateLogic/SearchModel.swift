import Foundation
import Observation
import ResonateNative

@MainActor
@Observable
public final class SearchModel {
    public nonisolated static let settle: Duration = .milliseconds(150)
    public nonisolated static let mostSongs: UInt32 = 500
    private static let recentsKept = 10
    private static let recentsKey = "recent-searches"
    public static let historyKeptKey = "keep-search-history"
    public static let historySuite = "library-features"
    private static let nothing = LibrarySearch(
        tracks: [],
        trackCount: 0,
        albums: [],
        artists: [],
        reads: [],
        didYouMean: nil,
        completions: []
    )

    public var text = "" {
        didSet {
            let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
            guard trimmed != query else { return }
            query = trimmed
            ask()
        }
    }
    public private(set) var query = ""
    public private(set) var found = SearchModel.nothing
    public private(set) var answered = ""
    public private(set) var asking = false
    public private(set) var loadingMore = false
    public private(set) var recents: [String] = []

    @ObservationIgnored private let answering: @Sendable (String) async throws -> LibrarySearch
    @ObservationIgnored private let paging: @Sendable (String, UInt32, UInt32) async throws -> [Track]
    @ObservationIgnored private let reporting: @MainActor (any Swift.Error) -> Void
    @ObservationIgnored private let settle: Duration
    @ObservationIgnored private let ignoringLinks: Bool
    @ObservationIgnored private let remembered: UserDefaults?
    @ObservationIgnored private var pending: Task<Void, Never>?
    @ObservationIgnored private var running: Task<LibrarySearch, any Swift.Error>?
    @ObservationIgnored private var paged: Task<Void, Never>?
    @ObservationIgnored private var generation = 0

    public init(
        answering asking: @escaping @Sendable (String) async throws -> LibrarySearch,
        paging: @escaping @Sendable (String, UInt32, UInt32) async throws -> [Track],
        reporting: @escaping @MainActor (any Swift.Error) -> Void,
        remembering: Bool,
        ignoringLinks: Bool = false,
        historySuite: String = SearchModel.historySuite,
        settle: Duration = SearchModel.settle
    ) {
        self.answering = asking
        self.paging = paging
        self.reporting = reporting
        self.settle = settle
        self.ignoringLinks = ignoringLinks
        remembered = remembering ? UserDefaults(suiteName: historySuite) : nil
        recents = Self.kept(remembered) ? remembered?.stringArray(forKey: Self.recentsKey) ?? [] : []
    }

    private static func kept(_ remembered: UserDefaults?) -> Bool {
        remembered?.object(forKey: historyKeptKey) as? Bool ?? true
    }

    public var isAsked: Bool { !query.isEmpty }
    public var hasAnswer: Bool { !answered.isEmpty }
    public var matchedNothing: Bool { hasAnswer && found.trackCount == 0 }
    public var invitation: InvitationKind? { invitationKind(text: query) }
    public var hasMoreSongs: Bool { hasAnswer && found.tracks.count < Int(found.trackCount) }

    public func moreSongs() {
        guard hasMoreSongs, answered == query, !asking, !loadingMore else { return }
        loadingMore = true
        let asked = generation
        let query = query
        let from = found.tracks.count
        paged = Task { [weak self, paging] in
            do {
                let page = try await paging(query, UInt32(from), Self.mostSongs)
                guard let self, asked == generation else { return }
                append(page, after: from)
            } catch {
                guard let self, asked == generation else { return }
                reporting(error)
            }
            self?.loadingMore = false
        }
    }

    private func append(_ page: [Track], after from: Int) {
        guard found.tracks.count == from else { return }
        found.tracks = Self.joined(found.tracks, page)
    }

    private nonisolated static func joined(_ shown: [Track], _ page: [Track]) -> [Track] {
        var held = Set(shown.map(\.id))
        return shown + page.filter { held.insert($0.id).inserted }
    }

    private nonisolated static func extended(
        _ answer: LibrarySearch,
        to wanted: Int,
        of query: String,
        by paging: @Sendable (String, UInt32, UInt32) async throws -> [Track]
    ) async throws -> LibrarySearch {
        var extended = answer
        while extended.tracks.count < min(wanted, Int(extended.trackCount)) {
            try Task.checkCancellation()
            let limit = min(Int(mostSongs), wanted - extended.tracks.count)
            let page = try await paging(query, UInt32(extended.tracks.count), UInt32(limit))
            let grown = joined(extended.tracks, page)
            if grown.count == extended.tracks.count { break }
            extended.tracks = grown
        }
        return extended
    }

    @concurrent
    private static func changed(_ answer: LibrarySearch, from shown: LibrarySearch) async -> LibrarySearch? {
        let steadied = steadied(answer, as: shown)
        return steadied == shown ? nil : steadied
    }

    public nonisolated static func steadied(_ answer: LibrarySearch, as shown: LibrarySearch) -> LibrarySearch {
        guard answer.tracks.count == shown.tracks.count, answer.tracks.map(\.id) != shown.tracks.map(\.id) else { return answer }
        let read = Dictionary(answer.tracks.map { ($0.id, $0) }, uniquingKeysWith: { kept, _ in kept })
        let kept = shown.tracks.compactMap { read[$0.id] }
        guard kept.count == answer.tracks.count, Set(kept.map(\.id)).count == kept.count else { return answer }
        var steadied = answer
        steadied.tracks = kept
        return steadied
    }

    private func show(_ answer: LibrarySearch, answering query: String) {
        found = answer
        if answered != query { answered = query }
    }

    public func refresh() {
        if isAsked { ask(settling: false) }
    }

    public func remember() {
        guard let remembered, Self.kept(remembered) else { return }
        let kept = query
        guard !kept.isEmpty, invitation == nil else { return }

        let stored = remembered.stringArray(forKey: Self.recentsKey) ?? []
        recents = Array(([kept] + stored.filter { $0.caseInsensitiveCompare(kept) != .orderedSame }).prefix(Self.recentsKept))
        remembered.set(recents, forKey: Self.recentsKey)
    }

    public func recallRecents() {
        let stored = Self.kept(remembered) ? remembered?.stringArray(forKey: Self.recentsKey) ?? [] : []
        if stored != recents { recents = stored }
    }

    public func forgetRecents() {
        recents = []
        remembered?.removeObject(forKey: Self.recentsKey)
    }

    private func ask(settling: Bool = true) {
        generation += 1
        pending?.cancel()
        running?.cancel()
        paged?.cancel()
        loadingMore = false
        let asked = generation
        let query = query

        guard !query.isEmpty, invitation == nil, !ignoringLinks || !OnlineAsked.isLink(query) else {
            if hasAnswer {
                found = Self.nothing
                answered = ""
            }
            if asking { asking = false }
            pending = nil
            return
        }

        if !asking { asking = true }
        let settle = settle
        pending = Task { [weak self] in
            if settling {
                do { try await Task.sleep(for: settle) } catch { return }
            }
            guard let self else { return }
            if let running { _ = await running.result }
            if let paged { await paged.value }
            guard asked == generation else { return }

            let wanted = answered == query ? found.tracks.count : 0
            let lookup = Task { [weak self, answering, paging] in
                defer { self?.running = nil }
                return try await Self.extended(try await answering(query), to: wanted, of: query, by: paging)
            }
            running = lookup

            do {
                let answer = try await lookup.value
                guard asked == generation else { return }
                let shown = found
                let refreshed = answered == query
                let changed = refreshed ? await Self.changed(answer, from: shown) : answer
                guard asked == generation else { return }
                if let changed { show(changed, answering: query) }
            } catch {
                guard asked == generation else { return }
                reporting(error)
            }
            asking = false
        }
    }
}

extension String {
    public var searchFolded: String {
        if isEmpty { return "" }
        if utf8.allSatisfy({ $0 < 0x80 }) {
            var uppercase = false
            for byte in utf8 where byte >= 0x41 && byte <= 0x5A {
                uppercase = true
                break
            }
            if !uppercase { return self }
            return String(decoding: utf8.map { $0 >= 0x41 && $0 <= 0x5A ? $0 &+ 32 : $0 }, as: UTF8.self)
        }
        return foldedText(text: self)
    }
}

public func lightedRanges(in text: String, by query: String, in column: SearchColumn) -> [Range<String.Index>] {
    lightedRanges(in: text, ranges: query.isEmpty ? [] : highlights(query: query, text: text, column: column))
}

public func lightedRanges(in text: String, ranges: [TextRange]) -> [Range<String.Index>] {
    let units = text.utf16.count
    var marked: [Range<String.Index>] = []
    for range in ranges {
        let start = min(Int(range.start), units)
        let end = min(Int(range.end), units)
        guard start < end else { continue }

        var first: String.Index?
        var last: String.Index?
        var offset = 0
        var index = text.startIndex
        while index < text.endIndex, offset < end {
            let next = text.index(after: index)
            let width = text.utf16.distance(from: index, to: next)
            if offset + width > start {
                first = first ?? index
                last = next
            }
            offset += width
            index = next
        }
        if let first, let last { marked.append(first..<last) }
    }
    return marked
}

public struct LetterRun: Identifiable, Equatable, Sendable {
    public static let indexedFrom = 40

    public let id: String
    public let letter: String
    public let rows: Range<Int>
    public let indexed: Bool

    public static func runs<Row>(of rows: [Row], named name: (Row) -> String) -> [LetterRun] {
        guard rows.count >= indexedFrom else { return [] }

        var runs: [LetterRun] = []
        var seen: [String: Int] = [:]
        var start = 0
        var current = letter(of: name(rows[0]))
        for index in 1...rows.count {
            let next = index < rows.count ? letter(of: name(rows[index])) : nil
            guard next != current else { continue }

            let before = seen[current, default: 0]
            seen[current] = before + 1
            runs.append(LetterRun(id: "\(current) \(before)", letter: current, rows: start..<index, indexed: before == 0))
            start = index
            if let next { current = next }
        }
        return runs.count > 1 ? runs : []
    }

    public static func letter(of name: String) -> String {
        guard let first = name.first(where: { $0.isLetter || $0.isNumber }) else { return "#" }
        if first.isASCII, first.isLetter { return first.uppercased() }

        let folded = String(first).searchFolded.uppercased()
        guard let plain = folded.first, plain.isASCII, plain.isLetter else { return "#" }
        return String(plain)
    }
}

extension Collection where Index == Int {
    public func clamped(_ rows: Range<Int>) -> Range<Int> {
        rows.clamped(to: startIndex..<endIndex)
    }
}
