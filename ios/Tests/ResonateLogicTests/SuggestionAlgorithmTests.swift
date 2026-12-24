import Foundation
import ResonateNative
import Testing

@testable import ResonateLogic

@Suite struct SuggestionAlgorithmTests {
    @Test func resonatePicksUntilAnotherIsChosenAndForANameNotKnown() {
        let settings = Defaults().first

        let unsaid = SuggestedBy.kept(in: settings)
        settings.set("spotify", forKey: "suggestion-algorithm")
        let unknown = SuggestedBy.kept(in: settings)
        settings.set(7, forKey: "suggestion-algorithm")
        let malformed = SuggestedBy.kept(in: settings)

        #expect(unsaid == .resonate)
        #expect(unknown == .resonate)
        #expect(malformed == .resonate)
    }

    @Test(arguments: [
        (SuggestedBy.resonate, "resonate"),
        (.tidal, "tidal"),
        (.youtubeMusic, "youtube-music"),
    ])
    func eachAlgorithmIsKeptUnderItsNameAndReadBack(algorithm: SuggestedBy, spelt: String) {
        let settings = Defaults().first

        algorithm.keep(in: settings)

        #expect(settings.string(forKey: "suggestion-algorithm") == spelt)
        #expect(SuggestedBy.kept(in: settings) == algorithm)
    }

    @Test func eachAlgorithmIsNamedAndExplained() {
        #expect(SuggestedBy.every.map(\.title) == ["Resonate", "TIDAL", "YouTube Music"])
        #expect(Set(SuggestedBy.every.map(\.explanation)).count == 3)
        #expect(SuggestedBy.tidal.explanation.hasPrefix("TIDAL’s artist radios"))
    }
}
