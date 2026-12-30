import Foundation
import ResonateNative
import Testing

@testable import ResonateLogic

func found(_ count: UInt32 = 1, completions: [String] = [], title: String = "Slow Water") -> LibrarySearch {
    LibrarySearch(
        tracks: (0..<count).map { track(UInt64($0) + 1, title: title) },
        trackCount: count,
        albums: [],
        artists: [],
        reads: [],
        didYouMean: nil,
        completions: completions
    )
}

actor Favoured {
    private(set) var on = false

    func turnOn() { on = true }
}

actor Asked {
    private(set) var texts: [String] = []

    func note(_ text: String) { texts.append(text) }
}

actor HeldSearch {
    private var waiting: CheckedContinuation<Void, Never>?
    var isWaiting: Bool { waiting != nil }

    func wait() async {
        await withCheckedContinuation { waiting = $0 }
    }

    func release() {
        waiting?.resume()
        waiting = nil
    }
}

final class Reported: @unchecked Sendable {
    private let lock = NSLock()
    private var all: [String] = []

    func note(_ failure: any Swift.Error) { lock.withLock { all.append("\(failure)") } }
    var count: Int { lock.withLock { all.count } }
}

struct Refusal: Swift.Error {}

@MainActor
func eventually(_ condition: @MainActor () async -> Bool) async {
    for _ in 0..<400 {
        if await condition() { return }
        try? await Task.sleep(for: .milliseconds(10))
    }
}

@MainActor @Suite struct SearchModelTests {
    let history = Defaults()
    let asked = Asked()
    let reported = Reported()

    func model(
        remembering: Bool = true,
        ignoringLinks: Bool = false,
        answering: (@Sendable (String) async throws -> LibrarySearch)? = nil,
        paging: (@Sendable (String, UInt32, UInt32) async throws -> [Track])? = nil
    ) -> SearchModel {
        let asked = asked
        return SearchModel(
            answering: answering ?? { query in
                await asked.note(query)
                return found(title: query)
            },
            paging: paging ?? { _, _, _ in [] },
            reporting: { [reported] failure in reported.note(failure) },
            remembering: remembering,
            ignoringLinks: ignoringLinks,
            historySuite: history.name,
            settle: .milliseconds(20)
        )
    }

    @Test func nothingTypedAsksNothingAndHasNoAnswer() {
        let search = model()

        #expect(!search.isAsked)
        #expect(!search.hasAnswer)
        #expect(!search.matchedNothing)
        #expect(search.found.trackCount == 0)
    }

    @Test func textTypedIsAskedOnceItHasSettledAndAnswered() async {
        let search = model()

        search.text = "  floyd  "
        #expect(search.asking)
        await eventually { search.hasAnswer }

        #expect(await asked.texts == ["floyd"])
        #expect(search.answered == "floyd")
        #expect(search.found.tracks.first?.title == "floyd")
        #expect(!search.asking)
    }

    @Test func keystrokesInsideTheSettleAskForTheLastTextOnly() async {
        let search = model()

        search.text = "f"
        search.text = "fl"
        search.text = "flo"
        await eventually { search.hasAnswer }

        #expect(await asked.texts == ["flo"])
    }

    @Test func onlyTheLatestQueryRunsAfterAnUncancellableLookup() async {
        let held = HeldSearch()
        let asked = asked
        let search = model { query in
            await asked.note(query)
            if query == "f" { await held.wait() }
            return found(title: query)
        }

        search.text = "f"
        await eventually { await held.isWaiting }
        search.text = "fl"
        search.refresh()
        await Task.yield()
        search.text = "flo"
        try? await Task.sleep(for: .milliseconds(80))
        #expect(await asked.texts == ["f"])

        await held.release()
        await eventually { search.answered == "flo" }

        #expect(await asked.texts == ["f", "flo"])
        #expect(search.found.tracks.first?.title == "flo")
    }

    @Test func linksAskNothing() async {
        let search = model(ignoringLinks: true)
        search.text = "https://example.test/album"
        #expect(!search.asking)
        #expect(await asked.texts.isEmpty)

        search.text = "floyd"
        await eventually { search.answered == "floyd" }
        search.text = "  floyd "
        #expect(!search.asking)
        #expect(await asked.texts == ["floyd"])
    }

    @Test func aRefreshThatOnlyReranksTheSameSongsKeepsTheOrderShown() async {
        let favoured = Favoured()
        let search = model { _ in
            let ranked = await favoured.on
                ? [track(2, title: "Two", favourite: true), track(1, title: "One"), track(3, title: "Three")]
                : [track(1, title: "One"), track(2, title: "Two"), track(3, title: "Three")]
            return LibrarySearch(tracks: ranked, trackCount: 3, albums: [], artists: [], reads: [], didYouMean: nil, completions: [])
        }

        search.text = "song"
        await eventually { search.hasAnswer }
        await favoured.turnOn()
        search.refresh()
        await eventually { search.found.tracks.contains { $0.favourite } }

        #expect(search.found.tracks.map(\.id) == [1, 2, 3])
        #expect(search.found.tracks[1].favourite)
    }

    @Test func aRefreshThatChangesWhichSongsMatchShowsTheNewOrder() {
        let shown = LibrarySearch(tracks: [track(1), track(2)], trackCount: 2, albums: [], artists: [], reads: [], didYouMean: nil, completions: [])
        let answer = LibrarySearch(tracks: [track(3), track(1)], trackCount: 2, albums: [], artists: [], reads: [], didYouMean: nil, completions: [])

        #expect(SearchModel.steadied(answer, as: shown).tracks.map(\.id) == [3, 1])
    }

    @Test func anAnswerToTextTypedPastIsRefusedWhateverOrderTheyLand() async {
        let slow = Asked()
        let search = model { query in
            await slow.note(query)
            if query == "slow" { try await Task.sleep(for: .milliseconds(150)) }
            return found(title: query)
        }

        search.text = "slow"
        await eventually { await slow.texts == ["slow"] }
        search.text = "quick"
        await eventually { search.answered == "quick" }
        try? await Task.sleep(for: .milliseconds(200))

        #expect(await slow.texts == ["slow", "quick"])
        #expect(search.answered == "quick")
        #expect(search.found.tracks.first?.title == "quick")
        #expect(!search.asking)
    }

    @Test func clearingTheTextDropsTheAnswerAndAnyLateOne() async {
        let search = model { query in
            try await Task.sleep(for: .milliseconds(100))
            return found(title: query)
        }
        search.text = "slow"
        try? await Task.sleep(for: .milliseconds(60))

        search.text = ""
        try? await Task.sleep(for: .milliseconds(200))

        #expect(!search.hasAnswer)
        #expect(search.found.trackCount == 0)
        #expect(!search.asking)
    }

    @Test func textOfOnlySpacesIsNotAsked() async {
        let search = model()

        search.text = "   "
        try? await Task.sleep(for: .milliseconds(80))

        #expect(!search.isAsked)
        #expect(await asked.texts.isEmpty)
    }

    @Test func aFailureForTheCurrentTextIsReportedAndKeepsTheLastAnswerOnScreen() async {
        let search = model { query in
            if query == "bad" { throw Refusal() }
            return found(title: query)
        }
        search.text = "good"
        await eventually { search.answered == "good" }

        search.text = "bad"
        await eventually { reported.count == 1 }

        #expect(reported.count == 1)
        #expect(search.answered == "good")
    }

    @Test func aFailureForTextTypedPastIsNotReported() async {
        let held = HeldSearch()
        let search = model { query in
            if query == "bad" {
                await held.wait()
                throw Refusal()
            }
            return found(title: query)
        }
        search.text = "bad"
        await eventually { await held.isWaiting }
        search.text = "good"
        await eventually { search.answered == "good" }
        await held.release()
        try? await Task.sleep(for: .milliseconds(200))

        #expect(reported.count == 0)
        #expect(search.answered == "good")
    }

    @Test func refreshAsksAgainAtOnceWithoutTheSettle() async {
        let search = model()
        search.text = "slow water"
        await eventually { search.hasAnswer }

        search.refresh()
        await eventually { await asked.texts.count == 2 }

        #expect(await asked.texts == ["slow water", "slow water"])
    }

    @Test func refreshWithNothingTypedAsksNothing() async {
        let search = model()

        search.refresh()
        try? await Task.sleep(for: .milliseconds(60))

        #expect(await asked.texts.isEmpty)
    }

    @Test func aSearchThatFoundNothingSaysSo() async {
        let search = model { _ in found(0) }

        search.text = "zzz"
        await eventually { search.hasAnswer }

        #expect(search.matchedNothing)
    }

    @Test func recentSearchesAreKeptNewestFirstWithoutRepeatsInAnyCaseAndTenAtMost() {
        let search = model()

        for word in ["a", "b", "c", "A", "d", "e", "f", "g", "h", "i", "j", "k"] {
            search.text = word
            search.remember()
        }

        #expect(search.recents == ["k", "j", "i", "h", "g", "f", "e", "d", "A", "c"])
    }

    @Test func aSearchTypedBlankIsNotRemembered() {
        let search = model()

        search.text = "   "
        search.remember()

        #expect(search.recents.isEmpty)
    }

    @Test func recentSearchesSurviveToAnotherModelOnTheSameDefaults() {
        let first = model()
        first.text = "slow water"
        first.remember()

        let second = model()

        #expect(second.recents == ["slow water"])
    }

    @Test func aModelNotRememberingKeepsNothingAndNothingIsReadBack() {
        let remembered = model()
        remembered.text = "slow water"
        remembered.remember()

        let forgetful = model(remembering: false)
        forgetful.text = "wavebreak"
        forgetful.remember()

        #expect(forgetful.recents.isEmpty)
        #expect(model().recents == ["slow water"])
    }

    @Test func switchingHistoryOffHidesAndStopsKeepingRecentSearches() {
        let search = model()
        search.text = "slow water"
        search.remember()
        history.first.set(false, forKey: SearchModel.historyKeptKey)

        search.text = "wavebreak"
        search.remember()
        search.recallRecents()

        #expect(search.recents.isEmpty)
        #expect(model().recents.isEmpty)
        history.first.set(true, forKey: SearchModel.historyKeptKey)
        #expect(model().recents == ["slow water"])
    }

    @Test func forgettingRecentsEmptiesThemInTheModelAndInStorage() {
        let search = model()
        search.text = "slow water"
        search.remember()

        search.forgetRecents()

        #expect(search.recents.isEmpty)
        #expect(model().recents.isEmpty)
    }

    @Test func recallingRecentsTakesWhatAnotherTabKept() {
        let one = model()
        let other = model()
        other.text = "wavebreak"
        other.remember()

        one.recallRecents()

        #expect(one.recents == ["wavebreak"])
    }
}

actor LongLibrary {
    private(set) var ids: [UInt64]
    private(set) var pages: [[UInt32]] = []

    init(_ count: UInt64) { ids = Array(1...count) }

    func first() -> LibrarySearch {
        LibrarySearch(
            tracks: ids.prefix(Int(SearchModel.mostSongs)).map { track($0) },
            trackCount: UInt32(ids.count),
            albums: [],
            artists: [],
            reads: [],
            didYouMean: nil,
            completions: []
        )
    }

    func page(_ offset: UInt32, _ limit: UInt32) -> [Track] {
        pages.append([offset, limit])
        return ids.dropFirst(Int(offset)).prefix(Int(limit)).map { track($0) }
    }

    func rerank() { ids.reverse() }
}

@MainActor @Suite struct LongSearchTests {
    let history = Defaults()
    let reported = Reported()

    func model(
        _ library: LongLibrary,
        paging: (@Sendable (String, UInt32, UInt32) async throws -> [Track])? = nil
    ) -> SearchModel {
        SearchModel(
            answering: { _ in await library.first() },
            paging: paging ?? { _, offset, limit in await library.page(offset, limit) },
            reporting: { [reported] failure in reported.note(failure) },
            remembering: false,
            historySuite: history.name,
            settle: .milliseconds(20)
        )
    }

    func searched(_ search: SearchModel) async {
        search.text = "song"
        await eventually { search.hasAnswer && !search.asking }
    }

    @Test func theRestOfALongSearchIsPagedInAfterWhatIsShownUntilEverySongIsThere() async {
        let library = LongLibrary(1_200)
        let search = model(library)
        await searched(search)
        #expect(search.found.tracks.count == 500)
        #expect(search.hasMoreSongs)

        search.moreSongs()
        #expect(search.loadingMore)
        await eventually { !search.loadingMore }
        search.moreSongs()
        await eventually { !search.loadingMore }

        #expect(search.found.tracks.map(\.id) == Array(1...1_200))
        #expect(search.found.trackCount == 1_200)
        #expect(!search.hasMoreSongs)
        #expect(await library.pages == [[500, 500], [1_000, 500]])
    }

    @Test func pressingAgainWhileAPageIsReadAsksForItOnce() async {
        let library = LongLibrary(1_200)
        let search = model(library)
        await searched(search)

        search.moreSongs()
        search.moreSongs()
        await eventually { !search.loadingMore }

        #expect(await library.pages == [[500, 500]])
    }

    @Test func aPageForWordsSinceChangedIsDropped() async {
        let library = LongLibrary(1_200)
        let held = HeldSearch()
        let search = model(library) { _, offset, limit in
            await held.wait()
            return await library.page(offset, limit)
        }
        await searched(search)
        search.moreSongs()
        await eventually { await held.isWaiting }

        search.text = "other"
        #expect(!search.loadingMore)
        await held.release()
        await eventually { search.answered == "other" }

        #expect(search.found.tracks.count == 500)
    }

    @Test func aRefreshAfterPagingKeepsAsManySongsShownInTheirOrder() async {
        let library = LongLibrary(900)
        let search = model(library)
        await searched(search)
        search.moreSongs()
        await eventually { !search.loadingMore }

        await library.rerank()
        search.refresh()
        await eventually { !search.asking }

        #expect(search.found.tracks.map(\.id) == Array(1...900))
        #expect(await library.pages.last == [500, 400])
    }

    @Test func aPageThatCannotBeReadIsReportedAndCanBeAskedForAgain() async {
        let library = LongLibrary(900)
        let search = model(library) { _, _, _ in throw Refusal() }
        await searched(search)

        search.moreSongs()
        await eventually { !search.loadingMore }

        #expect(reported.count == 1)
        #expect(search.found.tracks.count == 500)
        #expect(search.hasMoreSongs)
    }
}

@MainActor @Suite struct SearchedInvitationTests {
    nonisolated static let links = [
        "resonate://shared/E-ABCDE-12345",
        "resonate://party/E-ABCDE-12345",
        "  https://music.example/s/#E-ABCDE-12345 ",
        "https://music.example/p/#E-ABCDE-12345",
    ]

    @Test(arguments: links)
    func anInvitationTypedIsOfferedAndNeitherSearchedForNorAskedOnline(link: String) async {
        let history = Defaults()
        let asked = Asked()
        let search = SearchModel(
            answering: { query in
                await asked.note(query)
                return found()
            },
            paging: { _, _, _ in [] },
            reporting: { _ in },
            remembering: true,
            historySuite: history.name,
            settle: .milliseconds(5)
        )

        search.text = link
        search.remember()
        try? await Task.sleep(for: .milliseconds(60))

        #expect(search.invitation != nil)
        #expect(!search.asking)
        #expect(await asked.texts.isEmpty)
        #expect(search.recents.isEmpty)
        #expect(OnlineAsked.chain(search.query).isEmpty)
    }

    @Test func wordsAndOtherLinksAreNoInvitation() {
        let history = Defaults()
        let search = SearchModel(
            answering: { _ in found() },
            paging: { _, _, _ in [] },
            reporting: { _ in },
            remembering: false,
            historySuite: history.name
        )

        search.text = "resonate"
        #expect(search.invitation == nil)
        search.text = "https://open.spotify.com/track/abc"
        #expect(search.invitation == nil)
    }

    @Test func theOfferSaysWhatIsJoined() {
        #expect(TogetherWords.foundInSearch(.party) == "Join this listening party")
        #expect(TogetherWords.foundInSearch(.playlist) == "Join this shared playlist")
        #expect(TogetherWords.foundInSearchSays == "This is a Resonate invitation, not something to search for.")
    }

    @Test func theCountOfAPagedSearchIsSaidByItsTotal() {
        #expect(said("search.showing-songs", 500, 1_200).hasSuffix("songs."))
    }
}

@Suite struct LetterRunTests {
    func rows(_ names: [String]) -> [String] { names }

    @Test func aShortListHasNoRunsAndNoIndex() {
        let few = (0..<39).map { _ in "Abba" }

        #expect(LetterRun.runs(of: few, named: { $0 }).isEmpty)
    }

    @Test func aLongListOfOneLetterIsNotWorthAnIndex() {
        let one = (0..<60).map { _ in "Abba" }

        #expect(LetterRun.runs(of: one, named: { $0 }).isEmpty)
    }

    @Test func aLongListIsCutIntoRunsOfEachLetterInOrder() {
        let names = (0..<20).map { _ in "Abba" } + (0..<20).map { _ in "Beck" } + (0..<5).map { _ in "Cher" }

        let runs = LetterRun.runs(of: names, named: { $0 })

        #expect(runs.map(\.letter) == ["A", "B", "C"])
        #expect(runs.map(\.rows) == [0..<20, 20..<40, 40..<45])
        #expect(runs.allSatisfy { $0.indexed })
    }

    @Test func aLetterComingBackIsARunOfItsOwnAndOnlyTheFirstIsIndexed() {
        let names = (0..<20).map { _ in "Abba" } + (0..<20).map { _ in "Beck" } + (0..<5).map { _ in "Abel" }

        let runs = LetterRun.runs(of: names, named: { $0 })

        #expect(runs.map(\.letter) == ["A", "B", "A"])
        #expect(runs.map(\.indexed) == [true, true, false])
        #expect(Set(runs.map(\.id)).count == 3)
    }

    @Test func aNameIsFiledUnderItsFirstLetterOrNumberFoldedOfAccents() {
        #expect(LetterRun.letter(of: "Sölvi") == "S")
        #expect(LetterRun.letter(of: "Édith Moreau") == "E")
        #expect(LetterRun.letter(of: "élan") == "E")
        #expect(LetterRun.letter(of: "The Pier") == "T")
    }

    @Test func aNameLeadingWithPunctuationIsFiledUnderTheFirstLetterAfterIt() {
        #expect(LetterRun.letter(of: "¡Viva!") == "V")
        #expect(LetterRun.letter(of: "(What's the Story)") == "W")
    }

    @Test func aNumberDigitsAndNamesWithNoLetterFromTheLatinAlphabetFallUnderHash() {
        #expect(LetterRun.letter(of: "") == "#")
        #expect(LetterRun.letter(of: "!!!") == "#")
        #expect(LetterRun.letter(of: "99 Lanterns") == "#")
        #expect(LetterRun.letter(of: "Ελλάδα") == "#")
        #expect(LetterRun.letter(of: "日本") == "#")
    }

    @Test func clampingRowsKeepsThemInsideTheCollection() {
        let rows = [1, 2, 3, 4, 5]

        #expect(rows.clamped(2..<9) == 2..<5)
        #expect(rows.clamped(0..<3) == 0..<3)
        #expect(rows.clamped(7..<9) == 5..<5)
    }
}

@Suite struct LightedRangesTests {
    @Test func aRangeInUtf16UnitsMarksTheSameCharactersInTheString() {
        let text = "Example Band"

        let marked = lightedRanges(in: text, ranges: [TextRange(start: 8, end: 12)])

        #expect(marked.map { String(text[$0]) } == ["Band"])
    }

    @Test func aRangeCountsBothHalvesOfASurrogatePairAsTwoUnits() {
        let text = "a😀b"

        let marked = lightedRanges(in: text, ranges: [TextRange(start: 1, end: 3)])

        #expect(marked.map { String(text[$0]) } == ["😀"])
    }

    @Test func aRangeCuttingACharacterInHalfIsWidenedToTheWholeCharacter() {
        let text = "a😀b"

        let marked = lightedRanges(in: text, ranges: [TextRange(start: 1, end: 2)])

        #expect(marked.map { String(text[$0]) } == ["😀"])
    }

    @Test func aRangeInsideAnAccentedLetterMarksTheWholeLetterWithItsAccent() {
        let text = "So\u{0308}lvi"

        let marked = lightedRanges(in: text, ranges: [TextRange(start: 1, end: 2)])

        #expect(marked.map { String(text[$0]) } == ["o\u{0308}"])
    }

    @Test func aRangePastTheEndIsHeldToTheStringAndAnEmptyOrBackwardsOneIsDropped() {
        let text = "abc"

        let marked = lightedRanges(
            in: text,
            ranges: [TextRange(start: 1, end: 99), TextRange(start: 2, end: 2), TextRange(start: 9, end: 20), TextRange(start: 3, end: 1)]
        )

        #expect(marked.map { String(text[$0]) } == ["bc"])
    }

    @Test func noRangesMarkNothing() {
        #expect(lightedRanges(in: "abc", ranges: []).isEmpty)
        #expect(lightedRanges(in: "abc", by: "", in: .title).isEmpty)
    }

    @Test func aQueryThatMatchesTheTitleMarksWhereTheEngineSaysItDoes() {
        let marked = lightedRanges(in: "Example Band", by: "example", in: .artist)

        #expect(marked.map { String("Example Band"[$0]) } == ["Example"])
    }
}

@Suite struct SearchFoldedTests {
    @Test func searchFoldedMatchesRustAcrossAsciiAndUnicode() {
        let samples = [
            "",
            "slow water",
            "Slow Water 1998 — (Remastered)!",
            "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789",
            "Sölvi",
            "Édith Moreau",
            "Straße · Æon · Łódź · Øresund",
            "Ελλάδα",
            "Йога",
            "ガラス",
        ]
        for sample in samples {
            #expect(sample.searchFolded == foldedText(text: sample), "\(sample)")
        }
    }
}
