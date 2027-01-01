import Foundation
import ResonateNative
import Testing

@testable import ResonateLogic

private final class Told: ServicesTold {
    var calls: [String] = []

    func configureProviderOrder(order: [String]) {
        calls.append("order \(order.joined(separator: ","))")
    }

    func serveFrom(accounts: [DownloadAccount]) {
        calls.append("accounts \(accounts.map(\.provider.name).joined(separator: ","))")
    }
}

private func backend(_ scheme: String, setUp: Bool = true, offersDownload: Bool = true) -> ServiceBackend {
    ServiceBackend(
        scheme: scheme,
        title: scheme,
        offersStream: true,
        offersDownload: offersDownload,
        stream: true,
        download: true,
        setUp: setUp
    )
}

private func place(_ source: String, _ answers: SearchAnswers = .ready) -> SearchPlace {
    SearchPlace(source: source, title: source, rank: nil, answers: answers)
}

@Suite struct ServiceOrdersTests {
    private let defaults = Defaults()

    @Test func nothingKeptIsTheOrderAsBuilt() {
        let orders = ServiceOrders.kept(in: defaults.first)

        #expect(orders.providers.isEmpty)
        #expect(orders.providersAreAsBuilt)
        #expect(orders.search == ["musicbrainz"])
        #expect(orders.searchIsAsBuilt)
    }

    @Test func anOrderKeptIsReadBackWholeAndPutBackLeavesNothing() {
        var orders = ServiceOrders()

        orders.moveProvider("apple-music", onto: 0)
        orders.addSource("apple-music")
        orders.moveSource("apple-music", onto: 0)
        orders.keep(in: defaults.first)

        #expect(ServiceOrders.kept(in: defaults.first) == orders)
        #expect(orders.providers.first == "apple-music")
        #expect(orders.providers.count == 7)
        #expect(orders.search == ["apple-music", "musicbrainz"])

        orders.putProvidersBack()
        orders.putSearchBack()
        orders.keep(in: defaults.first)

        #expect(defaults.first.object(forKey: "provider-order") == nil)
        #expect(defaults.first.object(forKey: "search-order") == nil)
    }

    @Test func aSearchThatAsksNobodyStaysSoAndIsNotTheOrderAsBuilt() {
        var orders = ServiceOrders()

        orders.removeSource("musicbrainz")
        orders.keep(in: defaults.first)

        let kept = ServiceOrders.kept(in: defaults.first)
        #expect(kept.search.isEmpty)
        #expect(!kept.searchIsAsBuilt)
    }

    @Test func aRowMovesOneUpOrDownAndNeverPastTheEnds() {
        #expect(RankMove.up.landing(from: 2, among: 3) == 1)
        #expect(RankMove.down.landing(from: 0, among: 3) == 1)
        #expect(RankMove.up.landing(from: 0, among: 3) == nil)
        #expect(RankMove.down.landing(from: 2, among: 3) == nil)
    }

    @Test func aRowDraggedLandsWhereTheGapIsOnceItHasLeftItsPlace() {
        #expect(RankMove.landing(dragged: 0, before: 3, among: 3) == 2)
        #expect(RankMove.landing(dragged: 2, before: 0, among: 3) == 0)
        #expect(RankMove.landing(dragged: 1, before: 1, among: 3) == nil)
        #expect(RankMove.landing(dragged: 1, before: 2, among: 3) == nil)
    }

    @Test func aDragLandsTheProviderOnTheRowItWasDroppedOn() throws {
        var orders = ServiceOrders()

        let landing = try #require(RankMove.landing(dragged: 4, before: 1, among: 7))
        orders.moveProvider("apple-music", onto: landing)

        #expect(orders.providers == ["resonate", "apple-music", "subsonic", "jellyfin", "tidal", "hifi-api", "monochrome"])
    }

    @Test func theOrderIsGivenBeforeTheAccountsEachTimeTheyAreServed() {
        let told = Told()
        let binding = ServedBinding(
            accounts: [DownloadAccount.empty(for: .appleMusic)],
            roles: ServiceRoleChoices(),
            order: ["apple-music", "tidal"]
        )

        binding.bind(to: told)

        #expect(told.calls == ["order apple-music,tidal", "accounts appleMusic"])
    }

    @Test func aChangeOfOrderAloneIsAnotherBindingToServe() {
        let before = ServedBinding(accounts: [], roles: ServiceRoleChoices())

        #expect(before != ServedBinding(accounts: [], roles: ServiceRoleChoices(), order: ["tidal"]))
    }

    @Test func eachServiceSaysWhatItIsUsedFor() {
        var choices = ServiceRoleChoices()

        #expect(ServiceUse.of(backend("tidal"), chosen: choices).title == "Stream and download")
        #expect(ServiceUse.of(backend("tidal", offersDownload: false), chosen: choices) == .stream)
        #expect(ServiceUse.of(backend("tidal", setUp: false), chosen: choices).title == "Not set up")

        choices.turn(.stream, of: "tidal", on: false)
        #expect(ServiceUse.of(backend("tidal"), chosen: choices) == .download)

        choices.turn(.download, of: "tidal", on: false)
        #expect(ServiceUse.of(backend("tidal"), chosen: choices) == .nothing)
    }

    @Test func aServiceNotSetUpIsNoDownloadSource() {
        let services = [backend("tidal", setUp: false), backend("monochrome")]
        var choices = ServiceRoleChoices()

        #expect(choices.downloading(among: services).map(\.scheme) == ["monochrome"])

        choices.turn(.download, of: "monochrome", on: false)

        #expect(choices.turnsEveryDownloadOff(among: services))
        #expect(!choices.turnsEveryDownloadOff(among: [backend("tidal", setUp: false)]))
    }

    @Test func aSourceSaysWhereItStandsInASearch() {
        #expect(place("tidal").standing(at: 0) == "Primary")
        #expect(place("tidal").standing(at: 1) == "Fallback")
        #expect(place("tidal").standing(at: nil) == "Never asked when you search")
        #expect(place("tidal", .withoutAnAccount).standing(at: 0) == "Not set up")
        #expect(place("tidal", .turnedOff).standing(at: 2) == "Turned off under Download sources")
    }

    @Test func aMoveShowsAtOnceOverTheListsReadBeforeIt() {
        let services = ["resonate", "subsonic", "jellyfin", "tidal", "apple-music", "hifi-api", "monochrome"].map { backend($0) }
        let places = ["musicbrainz", "tidal", "apple-music"].map { place($0) }
        var orders = ServiceOrders()

        #expect(orders.ranked(services) == services)

        orders.moveProvider("monochrome", onto: 0)
        orders.addSource("apple-music")

        #expect(orders.ranked(services).map(\.scheme).first == "monochrome")
        #expect(orders.ranked(services).count == services.count)
        #expect(orders.asked(among: places).map(\.source) == ["musicbrainz", "apple-music"])
        #expect(orders.leftOut(among: places).map(\.source) == ["tidal"])
    }

    @Test func aProviderSwitchedOffIsOffThoughItsAccountStands() {
        var providers = ProviderAccounts()

        providers.turn(.hifiApi, on: false)

        #expect(ServiceUse.of(backend("resonate", setUp: false), chosen: ServiceRoleChoices(), providers: providers) == .nothing)
        #expect(MusicProvider.settingUp("resonate") == .hifiApi)
        #expect(MusicProvider.settingUp("apple-music") == .appleMusic)
    }
}

@Suite struct MainServiceTests {
    private let defaults = Defaults()

    @Test func theMainServiceLeadsTheOthersLinkedAndMusicBrainzEndsTheList() {
        var orders = ServiceOrders()

        orders.choose(.appleMusic, linked: [.tidal, .appleMusic])

        #expect(orders.search == ["apple-music", "tidal", "musicbrainz"])
        #expect(orders.main == .appleMusic)
        #expect(orders.awaited == nil)
    }

    @Test func aServiceNotSignedInToIsAwaitedAndLeadsOnceItIs() {
        var orders = ServiceOrders()

        orders.choose(.appleMusic, linked: [.tidal])
        orders.keep(in: defaults.first)

        #expect(orders.searchIsAsBuilt)
        #expect(orders.main == .appleMusic)
        #expect(MainServiceStanding.of(orders.main, linked: [.tidal]) == .waits(.appleMusic))

        var later = ServiceOrders.kept(in: defaults.first)
        later.lead(among: [.tidal])
        #expect(later.searchIsAsBuilt)

        later.lead(among: [.tidal, .appleMusic])
        later.keep(in: defaults.first)

        #expect(later.search == ["apple-music", "tidal", "musicbrainz"])
        #expect(ServiceOrders.kept(in: defaults.first).awaited == nil)
    }

    @Test func anOrderSetByHandForgetsTheServiceAwaited() {
        var orders = ServiceOrders(awaited: .appleMusic)

        orders.addSource("tidal")
        orders.lead(among: [.tidal, .appleMusic])

        #expect(orders.search == ["musicbrainz", "tidal"])
    }

    @Test func noneOfThemPutsTheSearchBackToMusicBrainz() {
        var orders = ServiceOrders(search: ["tidal", "musicbrainz"])

        orders.choose(nil, linked: [.tidal])

        #expect(orders.search == ["musicbrainz"])
        #expect(orders.main == nil)
        #expect(MainServiceStanding.of(nil, linked: []).line { $0.name }.hasPrefix("Searches go beyond your library"))
    }
}
