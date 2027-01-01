import Foundation
import ResonateNative
import Testing

@testable import ResonateLogic

private let tidal = SearchFrom(source: "tidal", title: "TIDAL")
private let appleMusic = SearchFrom(source: "apple-music", title: "Apple Music")

private func searchFound(
    by from: SearchFrom = tidal,
    _ standing: SearchStanding = .whole,
    songs: [SearchSong] = [],
    unreached: [SearchFrom] = [],
    refusal: String? = nil,
    asking: SearchFrom? = nil
) -> SearchFound {
    SearchFound(
        answeredBy: from,
        standing: standing,
        songs: songs,
        albums: [],
        artists: [],
        offeredSongs: [],
        offeredAlbums: [],
        offeredArtists: [],
        unreached: unreached,
        refusal: refusal,
        asking: asking
    )
}

@Suite struct OnlineAskedTests {
    @Test func nothingIsAskedForNoTextAndTwoLettersAreEnough() {
        #expect(!OnlineAsked.asks(""))
        #expect(OnlineAsked.asks("U2"))
        #expect(OnlineAsked.asks("日本"))
    }

    @Test(arguments: ["http://x", "HTTPS://x", "Spotify:album:1"])
    func aLinkIsKnownByItsSchemeInAnyCase(text: String) {
        #expect(OnlineAsked.isLink(text))
    }

    @Test(arguments: ["ftp://x", "spotify", "httpx://", "a http://x", ""])
    func aTextThatOnlyLooksLikeOneIsNot(text: String) {
        #expect(!OnlineAsked.isLink(text))
    }
}

@Suite struct OnlineFoundTests {
    @Test func aLinkIsEmptyOnlyWithNothingInIt() {
        let full = OnlineCollection(name: "Playlist", songs: [searchSong()], releases: [], artists: [])
        let bare = OnlineCollection(name: "", songs: [], releases: [], artists: [])

        #expect(!OnlineFound(text: "https://x", answer: .link(full)).isEmpty)
        #expect(OnlineFound(text: "https://x", answer: .link(bare)).isEmpty)
    }

    @Test func onlyAWholeAnswerThatReachedEverybodyIsKept() {
        func found(_ answer: OnlineAnswer?) -> OnlineFound { OnlineFound(text: "echo", answer: answer) }

        #expect(found(.beyond(searchFound())).mayBeKept)
        #expect(!found(.beyond(searchFound(.inPart, asking: tidal))).mayBeKept)
        #expect(!found(.beyond(searchFound(.refused))).mayBeKept)
        #expect(!found(.beyond(searchFound(unreached: [tidal]))).mayBeKept)
        #expect(!found(.nobodyAsked).mayBeKept)
        #expect(!found(.unanswered(nil)).mayBeKept)
        #expect(!found(nil).mayBeKept)
    }

    @Test func aRefusedAnswerKeepsItsRowsAndNamesWhoWasAway() {
        let refused = searchFound(.refused, songs: [searchSong()], unreached: [tidal, appleMusic], refusal: "TIDAL refused")

        #expect(!refused.isEmpty)
        #expect(refused.unreachedLine == "TIDAL, Apple Music can’t be reached")
        #expect(refused.refusalShown == "TIDAL refused")
        #expect(searchFound().unreachedLine == nil)
        #expect(searchFound(refusal: "passing").refusalShown == nil)
    }
}

@Suite struct OfferedLinksTests {
    private func song(_ title: String, by artist: String?, on album: String?) -> ServedSong {
        ServedSong(
            uri: "tidal:track/\(title)", title: title, artist: artist, album: album, track: nil, durationMs: nil, format: nil,
            cover: nil, favourite: nil
        )
    }

    private func album(_ id: String, _ name: String, by artist: String?) -> ServedAlbum {
        ServedAlbum(uri: id, name: name, artist: artist, year: nil, songs: nil, cover: nil)
    }

    private var found: SearchFound {
        var found = searchFound()
        found.offeredAlbums = [
            album("tidal:album/1", "Echo", by: "Another Band"),
            album("tidal:album/2", "Écho", by: "Example Band"),
            album("tidal:album/3", "Low Tide", by: nil),
        ]
        found.offeredArtists = [ServedArtist(uri: "tidal:artist/1", name: "Example Band", albums: nil, cover: nil)]
        return found
    }

    @Test func aSongOpensTheAlbumAndArtistTheSameAnswerHolds() {
        let echo = song("One", by: "example band", on: "echo")

        #expect(found.album(of: echo)?.uri == "tidal:album/2")
        #expect(found.artist(of: echo)?.uri == "tidal:artist/1")
    }

    @Test func anAlbumNamedOnceIsTheOneAndAnAmbiguousOrAbsentOneIsNot() {
        #expect(found.album(of: song("One", by: "Example Band", on: "Low Tide"))?.uri == "tidal:album/3")
        #expect(found.album(of: song("One", by: "Someone", on: "Echo")) == nil)
        #expect(found.album(of: song("One", by: "Example Band", on: "High Tide")) == nil)
        #expect(found.album(of: song("One", by: "Example Band", on: nil)) == nil)
        #expect(found.artist(of: song("One", by: nil, on: nil)) == nil)
    }
}

@MainActor
private final class Walked {
    var told: [BeyondStep] = []
    var wanted = true
}

private final class SteppedPlayer: @unchecked Sendable {
    private let lock = NSLock()
    private var steps: [SearchFound?]
    private var endings: [UInt64] = []

    init(_ steps: [SearchFound?]) {
        self.steps = steps
    }

    var ended: [UInt64] { lock.withLock { endings } }

    func next() -> SearchFound? { lock.withLock { steps.removeFirst() } }

    func end(_ walk: UInt64) { lock.withLock { endings.append(walk) } }

    static func walk(_ begun: SearchBegun?) -> BeyondWalk<SteppedPlayer> {
        BeyondWalk(
            begin: { _, _ in begun },
            step: { asked, _ in asked.next() },
            end: { asked, walk in asked.end(walk) }
        )
    }
}

@MainActor
@Suite struct BeyondWalkTests {
    private let begun = SearchBegun(walk: 7, asking: tidal)

    @Test func theNextSourceIsAskedUntilNobodyIsLeftAndEachAnswerStandsWhole() async throws {
        let first = searchFound(.inPart, asking: appleMusic)
        let last = searchFound(by: appleMusic, songs: [searchSong()])
        let asked = SteppedPlayer([first, last])
        let walked = Walked()

        try await SteppedPlayer.walk(begun).follow("echo", on: asked, wanted: { true }) { walked.told.append($0) }

        #expect(walked.told == [.asking(tidal), .landed(first), .landed(last)])
        #expect(asked.ended.isEmpty)
    }

    @Test func nobodyToAskIsSaidOnce() async throws {
        let walked = Walked()

        try await SteppedPlayer.walk(nil).follow("echo", on: SteppedPlayer([]), wanted: { true }) { walked.told.append($0) }

        #expect(walked.told == [.nobodyAsked])
    }

    @Test func newTextEndsTheWalkAndItsLateAnswerIsDropped() async throws {
        let asked = SteppedPlayer([searchFound(.inPart, asking: appleMusic), searchFound(songs: [searchSong()])])
        let walked = Walked()

        try await SteppedPlayer.walk(begun).follow("echo", on: asked, wanted: { walked.wanted }) { step in
            walked.told.append(step)
            if case .landed = step { walked.wanted = false }
        }

        #expect(walked.told.count == 2)
        #expect(asked.ended == [7])
    }

    @Test func aWalkTheBoundaryDroppedEndsWithWhatItHad() async throws {
        let walked = Walked()

        try await SteppedPlayer.walk(begun).follow("echo", on: SteppedPlayer([nil]), wanted: { true }) { walked.told.append($0) }

        #expect(walked.told == [.asking(tidal), .ended])
    }
}

@Suite struct OnlineAnswersTests {
    private func whole(_ text: String) -> OnlineFound {
        OnlineFound(text: text, answer: .beyond(searchFound()))
    }

    @Test func anAnswerKeptIsFoundAgainBySpellingUntilForgotten() {
        var answers = OnlineAnswers()

        answers.keep(whole("slow water"))
        answers.keep(OnlineFound(text: "echo", answer: .beyond(searchFound(.refused))))

        #expect(answers.answer(for: "slow water") == whole("slow water"))
        #expect(answers.answer(for: "echo") == nil)

        answers.forget()

        #expect(answers.answer(for: "slow water") == nil)
    }

    @Test func theSixtyFifthSpellingForgetsTheOldest() {
        var answers = OnlineAnswers()
        for number in 0..<64 { answers.keep(whole("spelling \(number)")) }

        answers.keep(whole("spelling 0"))
        answers.keep(whole("spelling 64"))

        #expect(answers.answer(for: "spelling 0") != nil)
        #expect(answers.answer(for: "spelling 1") == nil)
        #expect(answers.answer(for: "spelling 64") != nil)
    }
}

@Suite struct ListeningBarTests {
    var calendar: Calendar {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(secondsFromGMT: 0)!
        calendar.firstWeekday = 2
        return calendar
    }

    func day(_ iso: String, plays: UInt64 = 1, listened: UInt64 = 60_000) -> ListenedOnDay {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withFullDate]
        formatter.timeZone = TimeZone(secondsFromGMT: 0)
        return ListenedOnDay(starts: UInt64(formatter.date(from: iso)!.timeIntervalSince1970), plays: plays, listenedMs: listened)
    }

    @Test func aWeekOrAMonthIsOneBarADay() {
        let bars = ListeningBar.grouped([day("2026-03-02"), day("2026-03-03", plays: 2, listened: 5_000)], span: 7, calendar: calendar)

        #expect(bars.count == 2)
        #expect(bars.map(\.plays) == [1, 2])
        #expect(bars.map(\.listenedMs) == [60_000, 5_000])
    }

    @Test func aYearIsOneBarAWeekSummingItsDays() {
        let days = [day("2026-03-02", plays: 1, listened: 10), day("2026-03-04", plays: 2, listened: 20), day("2026-03-09", plays: 4, listened: 40)]

        let bars = ListeningBar.grouped(days, span: 365, calendar: calendar)

        #expect(bars.count == 2)
        #expect(bars.map(\.plays) == [3, 4])
        #expect(bars.map(\.listenedMs) == [30, 40])
    }

    @Test func allTimeIsOneBarAMonthSummingItsDays() {
        let days = [day("2026-01-31", plays: 1, listened: 10), day("2026-02-01", plays: 2, listened: 20), day("2026-02-28", plays: 4, listened: 40)]

        let bars = ListeningBar.grouped(days, span: 0, calendar: calendar)

        #expect(bars.map(\.plays) == [1, 6])
        #expect(bars.map(\.listenedMs) == [10, 60])
    }

    @Test func aShortHistoryOfAllTimeIsDrawnByTheDayAndALongerOneByTheWeek() {
        #expect(ListeningBar.span(asked: 0, over: [day("2026-03-01"), day("2026-03-20")]) == 30)
        #expect(ListeningBar.span(asked: 0, over: [day("2026-03-01"), day("2026-06-20")]) == 365)
        #expect(ListeningBar.span(asked: 0, over: [day("2025-03-01"), day("2026-06-20")]) == 0)
        #expect(ListeningBar.span(asked: 7, over: [day("2026-03-01")]) == 7)
        #expect(ListeningBar.span(asked: 0, over: []) == 0)
    }

    @Test func barsComeOldestFirstWhateverOrderTheDaysCameIn() {
        let bars = ListeningBar.grouped([day("2026-03-05"), day("2026-03-01"), day("2026-03-03")], span: 30, calendar: calendar)

        #expect(bars.map(\.starts) == bars.map(\.starts).sorted())
        #expect(bars.count == 3)
    }

    @Test func nothingHeardMakesNoBars() {
        #expect(ListeningBar.grouped([], span: 7, calendar: calendar).isEmpty)
    }

    @Test func aBarIsKeyedByWhenItStarts() {
        let bar = ListeningBar.grouped([day("2026-03-02")], span: 7, calendar: calendar)[0]

        #expect(bar.id == bar.starts)
    }

    @Test func theUnitFollowsTheSpan() {
        #expect(ListeningBar.unit(for: 0) == .month)
        #expect(ListeningBar.unit(for: 365) == .weekOfYear)
        #expect(ListeningBar.unit(for: 7) == .day)
        #expect(ListeningBar.unit(for: 30) == .day)
    }
}
