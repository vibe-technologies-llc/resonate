import Foundation
import ResonateNative

public enum WelcomeStanding: String, Sendable {
    case owed
    case seen
}

public enum InstallTrace: Equatable, Sendable {
    case absent
    case found
    case unreadable
}

public struct WelcomeStore: Sendable {
    public static let suite = "library-features"
    public static let key = "welcome"

    private let suiteName: String

    public init(suiteName: String = WelcomeStore.suite) {
        self.suiteName = suiteName
    }

    private var settings: UserDefaults { UserDefaults(suiteName: suiteName) ?? .standard }

    public var standing: WelcomeStanding? {
        guard settings.object(forKey: Self.key) != nil else { return nil }
        return settings.string(forKey: Self.key).flatMap(WelcomeStanding.init(rawValue:)) ?? .seen
    }

    public func keep(_ standing: WelcomeStanding) {
        settings.set(standing.rawValue, forKey: Self.key)
    }
}

public struct InstallTraces: Sendable {
    public static let keptByAnEarlierLaunch = ["documents.sqlite", "folders.plist", "forgotten-folders.plist"]

    private let suites: [String]
    private let support: URL
    private let accounts: @Sendable () throws -> Bool

    public init(suites: [String] = Erasure.suites, support: URL, accounts: @escaping @Sendable () throws -> Bool) {
        self.suites = suites
        self.support = support
        self.accounts = accounts
    }

    public func read() -> InstallTrace {
        if suites.contains(where: Self.holdsSettings) { return .found }
        if Self.keptByAnEarlierLaunch.contains(where: kept) { return .found }
        do {
            return try accounts() ? .found : .absent
        } catch {
            return .unreadable
        }
    }

    private static func holdsSettings(_ suite: String) -> Bool {
        UserDefaults(suiteName: suite)?.persistentDomain(forName: suite)?.isEmpty == false
    }

    private func kept(_ name: String) -> Bool {
        FileManager.default.fileExists(atPath: support.appendingPathComponent(name).path)
    }
}

public enum Welcome {
    public static func owed(_ store: WelcomeStore, traces: () -> InstallTrace) -> Bool {
        switch store.standing {
        case .seen: return false
        case .owed: return true
        case nil: break
        }
        switch traces() {
        case .found:
            store.keep(.seen)
            return false
        case .absent:
            store.keep(.owed)
            return true
        case .unreadable:
            return false
        }
    }
}

public enum WelcomeStep: Int, CaseIterable, Sendable {
    case welcome
    case look
    case library
    case accounts
    case mainService
    case guide
    case done

    public var following: WelcomeStep? { WelcomeStep(rawValue: rawValue + 1) }

    public var preceding: WelcomeStep? { WelcomeStep(rawValue: rawValue - 1) }

    public var title: String {
        switch self {
        case .welcome: said("welcome.step.welcome")
        case .look: said("welcome.step.look")
        case .library: said("welcome.step.library")
        case .accounts: said("welcome.step.accounts")
        case .mainService: said("welcome.step.main-service")
        case .guide: said("welcome.step.guide")
        case .done: said("welcome.step.done")
        }
    }
}

public enum GuideCard: Int, CaseIterable, Sendable {
    case library
    case playing
    case sound
    case lyrics
    case together

    public var following: GuideCard? { GuideCard(rawValue: rawValue + 1) }

    public var preceding: GuideCard? { GuideCard(rawValue: rawValue - 1) }

    public var heading: String {
        switch self {
        case .library: said("welcome.guide.library.title")
        case .playing: said("welcome.guide.playing.title")
        case .sound: said("welcome.guide.sound.title")
        case .lyrics: said("welcome.guide.lyrics.title")
        case .together: said("welcome.guide.together.title")
        }
    }

    public var lines: [String] {
        switch self {
        case .library: [said("welcome.guide.library.first"), said("welcome.guide.library.second")]
        case .playing: [said("welcome.guide.playing.first"), said("welcome.guide.playing.second")]
        case .sound: [said("welcome.guide.sound.first"), said("welcome.guide.sound.second")]
        case .lyrics: [said("welcome.guide.lyrics.first"), said("welcome.guide.lyrics.second")]
        case .together: [said("welcome.guide.together.first"), said("welcome.guide.together.second")]
        }
    }
}

public struct WelcomePlace: Equatable, Sendable {
    public private(set) var step: WelcomeStep
    public var card: GuideCard

    public init(step: WelcomeStep = .welcome, card: GuideCard = .library) {
        self.step = step
        self.card = card
    }

    public var canGoBack: Bool { step.preceding != nil }

    public var skippable: Bool { step != .done }

    public var position: Int { step.rawValue + 1 }

    public static var steps: Int { WelcomeStep.allCases.count }

    public var spokenPosition: String { said("welcome.progress", position, Self.steps, step.title) }

    public mutating func forward() {
        if step == .guide, let next = card.following {
            card = next
            return
        }
        guard let next = step.following else { return }
        step = next
        if next == .guide { card = .library }
    }

    public mutating func back() {
        if step == .guide, let previous = card.preceding {
            card = previous
            return
        }
        guard let previous = step.preceding else { return }
        step = previous
        if previous == .guide { card = .together }
    }
}

public enum WelcomeBackground: Equatable, Sendable, CaseIterable {
    case flowing
    case still
    case plain

    public init(themed: Bool, moving: Bool) {
        self = themed ? (moving ? .flowing : .still) : .plain
    }

    public var themed: Bool { self != .plain }

    public var moving: Bool { self == .flowing }

    public var title: String {
        switch self {
        case .flowing: said("welcome.look.background.flowing")
        case .still: said("welcome.look.background.still")
        case .plain: said("welcome.look.background.plain")
        }
    }
}

public struct WelcomeSummary: Equatable, Sendable {
    public let accent: String
    public let background: WelcomeBackground
    public let folders: Int
    public let songs: Int
    public let accounts: [String]

    public init(accent: String, background: WelcomeBackground, folders: Int, songs: Int, accounts: [String]) {
        self.accent = accent
        self.background = background
        self.folders = folders
        self.songs = songs
        self.accounts = accounts
    }

    public var look: String { said("welcome.done.look", accent, background.title) }

    public var library: String {
        switch (folders, songs) {
        case (0, 0): said("welcome.done.library.none")
        case (0, _): said("welcome.done.songs", songs)
        default: said("welcome.done.folders", folders, songs)
        }
    }

    public var signedIn: String {
        accounts.isEmpty ? said("welcome.done.accounts.none") : accounts.joined(separator: " · ")
    }
}

public enum MainServiceStanding: Equatable, Sendable {
    case musicbrainz
    case leads(MusicProvider)
    case waits(MusicProvider)

    public static func of(_ main: MusicProvider?, linked: [MusicProvider]) -> MainServiceStanding {
        guard let main else { return .musicbrainz }
        return linked.contains(main) ? .leads(main) : .waits(main)
    }

    public func line(naming title: (MusicProvider) -> String) -> String {
        switch self {
        case .musicbrainz: said("welcome.main-service.none.means")
        case .leads(let main): said("welcome.main-service.leads", title(main))
        case .waits(let main): said("welcome.main-service.waits", title(main))
        }
    }
}

public enum WelcomeAccount: String, CaseIterable, Identifiable, Sendable {
    case appleMusic
    case providers
    case scrobbling
    case spotify
    case sync

    public var id: String { rawValue }

    public var place: SettingsPlace {
        switch self {
        case .appleMusic: .appleMusic
        case .providers: .providers
        case .scrobbling: .scrobbling
        case .spotify: .spotify
        case .sync: .sync
        }
    }

    public var purpose: String {
        switch self {
        case .appleMusic: said("welcome.accounts.apple-music")
        case .providers: said("welcome.accounts.providers")
        case .scrobbling: said("welcome.accounts.scrobbling")
        case .spotify: said("welcome.accounts.spotify")
        case .sync: said("welcome.accounts.sync")
        }
    }

    public static func setUp(
        providers: [DownloadAccount],
        scrobbling: ScrobbleAccount?,
        spotifySignedIn: Bool,
        otherDevices: Int
    ) -> [WelcomeAccount] {
        allCases.filter { account in
            switch account {
            case .appleMusic: providers.contains { $0.provider == .appleMusic }
            case .providers: providers.contains { !$0.isHosted && $0.provider != .appleMusic }
            case .scrobbling: scrobbling.map { !$0.listenbrainzToken.isEmpty || !$0.lastfmSession.isEmpty } ?? false
            case .spotify: spotifySignedIn
            case .sync: otherDevices > 0
            }
        }
    }
}
