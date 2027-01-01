import Foundation
import ResonateNative

public enum RankMove: Equatable, Sendable {
    case up
    case down

    public func landing(from rank: Int, among count: Int) -> Int? {
        let landing = self == .up ? rank - 1 : rank + 1
        return (0..<count).contains(rank) && (0..<count).contains(landing) ? landing : nil
    }

    public static func landing(dragged from: Int, before gap: Int, among count: Int) -> Int? {
        let landing = gap > from ? gap - 1 : gap
        return (0..<count).contains(from) && (0..<count).contains(landing) && landing != from ? landing : nil
    }
}

public struct ServiceOrders: Equatable, Sendable {
    public static let providersKey = "provider-order"
    public static let searchKey = "search-order"
    public static let awaitedKey = "main-service-awaited"

    public private(set) var providers: [String]
    public private(set) var awaited: MusicProvider?
    private var chosenSearch: [String]?

    public init(providers: [String] = [], search: [String]? = nil, awaited: MusicProvider? = nil) {
        self.providers = providers
        self.awaited = awaited
        chosenSearch = search
    }

    public static func kept(in settings: UserDefaults) -> ServiceOrders {
        ServiceOrders(
            providers: settings.stringArray(forKey: providersKey) ?? [],
            search: settings.stringArray(forKey: searchKey),
            awaited: settings.string(forKey: awaitedKey).flatMap(MusicProvider.served(by:))
        )
    }

    public func keep(in settings: UserDefaults) {
        if providers.isEmpty {
            settings.removeObject(forKey: Self.providersKey)
        } else {
            settings.set(providers, forKey: Self.providersKey)
        }
        if let chosenSearch {
            settings.set(chosenSearch, forKey: Self.searchKey)
        } else {
            settings.removeObject(forKey: Self.searchKey)
        }
        if let awaited {
            settings.set(awaited.scheme, forKey: Self.awaitedKey)
        } else {
            settings.removeObject(forKey: Self.awaitedKey)
        }
    }

    public var search: [String] { chosenSearch ?? defaultSearchOrder() }

    public var searchIsAsBuilt: Bool { search == defaultSearchOrder() }

    public var providersAreAsBuilt: Bool { providers.isEmpty }

    public func ranked(_ services: [ServiceBackend]) -> [ServiceBackend] {
        let listed = providers.compactMap { scheme in services.first { $0.scheme == scheme } }
        return listed.count == services.count ? listed : services
    }

    public func asked(among places: [SearchPlace]) -> [SearchPlace] {
        search.compactMap { source in places.first { $0.source == source } }
    }

    public func leftOut(among places: [SearchPlace]) -> [SearchPlace] {
        places.filter { !search.contains($0.source) }
    }

    public mutating func moveProvider(_ scheme: String, onto rank: Int) {
        providers = providerOrderMoved(order: providers, scheme: scheme, onto: UInt32(max(rank, 0)))
    }

    public mutating func putProvidersBack() {
        providers = []
    }

    public mutating func moveSource(_ source: String, onto rank: Int) {
        setSearch(searchOrderMoved(order: search, source: source, onto: UInt32(max(rank, 0))))
    }

    public mutating func addSource(_ source: String) {
        setSearch(searchOrderWith(order: search, source: source))
    }

    public mutating func removeSource(_ source: String) {
        setSearch(searchOrderWithout(order: search, source: source))
    }

    public mutating func putSearchBack() {
        setSearch(nil)
    }

    public var main: MusicProvider? { awaited ?? MainService.leading(search) }

    public mutating func choose(_ main: MusicProvider?, linked: [MusicProvider]) {
        guard let main else {
            putSearchBack()
            return
        }
        awaited = main
        lead(among: linked)
    }

    public mutating func lead(among linked: [MusicProvider]) {
        guard let main = awaited, linked.contains(main) else { return }
        setSearch(searchOrderLedBy(main: main.scheme, linked: linked.map(\.scheme)))
    }

    private mutating func setSearch(_ search: [String]?) {
        chosenSearch = search
        awaited = nil
    }
}

public enum MainService {
    public static let offered: [MusicProvider] = [.appleMusic, .tidal, .jellyfin, .subsonic]

    public static func leading(_ order: [String]) -> MusicProvider? {
        order.first.flatMap(MusicProvider.served(by:)).flatMap { offered.contains($0) ? $0 : nil }
    }
}

extension SearchPlace {
    public var isMusicBrainz: Bool { source == "musicbrainz" }

    public func standing(at rank: Int?) -> String {
        switch answers {
        case .ready:
            switch rank {
            case nil: said("search-order.not-asked")
            case 0: said("search-order.first")
            default: said("search-order.fallback")
            }
        case .withoutAnAccount: said("ranking.not-set-up")
        case .turnedOff: said("search-order.turned-off")
        }
    }
}
