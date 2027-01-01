import Foundation
import ResonateNative

public enum DownloadState: Equatable {
    case waiting
    case finding
    case downloading
    case validating
    case done(Track)
    case failed(String)
    case cancelled

    public var inFlight: Bool {
        switch self {
        case .finding, .downloading, .validating: true
        default: false
        }
    }

    public var settled: Bool {
        switch self {
        case .done, .failed, .cancelled: true
        default: false
        }
    }
}

public struct DownloadJob: Identifiable, Equatable {
    public let id: UInt64
    public let song: SearchSong
    public let folder: MusicFolder
    public var state = DownloadState.waiting
    public var received: UInt64 = 0
    public var total: UInt64?
    public var provider: MusicProvider?

    public init(id: UInt64, song: SearchSong, folder: MusicFolder) {
        self.id = id
        self.song = song
        self.folder = folder
    }

    public var fraction: Double? {
        guard let total, total > 0 else { return nil }
        return min(Double(received) / Double(total), 1)
    }

    public mutating func follow(_ progress: ResonateNative.DownloadProgress) {
        received = progress.received
        total = progress.total ?? total
        provider = progress.provider ?? provider
        guard state.inFlight else { return }
        switch progress.phase {
        case .finding: state = .finding
        case .downloading: state = .downloading
        case .validating: state = .validating
        case .done, .failed, .cancelled: return
        }
    }
}

extension SearchSong: Identifiable {
    public var id: String { recording.isEmpty ? "\(title)\u{1F}\(artist)\u{1F}\(album)" : recording }
}

public enum DownloadStanding: Equatable {
    case available
    case waiting
    case running(Double?)
    case held
    case failed(String)
    case cancelled

    public static func of(_ song: SearchSong, in jobs: [DownloadJob], starting: Bool) -> DownloadStanding {
        of(song, latest: jobs.last { $0.song.id == song.id }, starting: starting)
    }

    public static func of(_ song: SearchSong, latest: DownloadJob?, starting: Bool) -> DownloadStanding {
        switch latest?.state {
        case .waiting: return .waiting
        case .finding, .validating: return .running(nil)
        case .downloading: return .running(latest?.fraction)
        case .done: return .held
        case .failed(let reason) where !song.held: return .failed(reason)
        case .cancelled where !song.held: return .cancelled
        default: break
        }
        if song.held { return .held }
        return starting ? .waiting : .available
    }

    public var startsOnTap: Bool {
        switch self {
        case .available, .failed, .cancelled: true
        case .waiting, .running, .held: false
        }
    }

    public var cancellable: Bool {
        switch self {
        case .waiting, .running: true
        case .available, .held, .failed, .cancelled: false
        }
    }
}

public struct DownloadStandingRead: Equatable {
    public let standing: DownloadStanding
    public let finished: Track?

    public static func of(_ song: SearchSong, latest: DownloadJob?, starting: Bool) -> DownloadStandingRead {
        let finished: Track? = if case .done(let track) = latest?.state { track } else { nil }
        return DownloadStandingRead(standing: .of(song, latest: latest, starting: starting), finished: finished)
    }

    public static func songsMoved(from before: [DownloadJob], to after: [DownloadJob]) -> Set<String> {
        let was = Dictionary(before.map { ($0.id, $0) }, uniquingKeysWith: { _, later in later })
        let now = Dictionary(after.map { ($0.id, $0) }, uniquingKeysWith: { _, later in later })
        let changed = after.filter { was[$0.id] != $0 }.map(\.song.id)
        let gone = before.filter { now[$0.id] == nil }.map(\.song.id)
        return Set(changed).union(gone)
    }

    public static func latest(in jobs: [DownloadJob]) -> [String: Int] {
        var latest: [String: Int] = [:]
        for (place, job) in jobs.enumerated() {
            latest[job.song.id] = place
        }
        return latest
    }
}

public enum ProviderReadiness: Equatable {
    case ready
    case missingServer
    case missingLogin
    case missingClient
    case needsSignIn
}

extension DownloadAccount {
    public var readiness: ProviderReadiness {
        switch provider {
        case .monochrome, .hifiApi: .ready
        case .subsonic:
            if Self.isBlank(server) {
                .missingServer
            } else if Self.isBlank(user) || password.isEmpty {
                .missingLogin
            } else {
                .ready
            }
        case .jellyfin:
            if Self.isBlank(server) {
                .missingServer
            } else if holdsAQuickConnectSession {
                .ready
            } else if Self.isBlank(user) || password.isEmpty {
                .missingLogin
            } else {
                .ready
            }
        case .tidal where Self.isBlank(clientId): .missingClient
        case .tidal where Self.isBlank(refreshToken): .needsSignIn
        case .tidal: .ready
        case .appleMusic: .needsSignIn
        }
    }

    public var holdsAQuickConnectSession: Bool {
        !Self.isBlank(token) && !Self.isBlank(userId) && !Self.isBlank(device)
    }

    public var offersQuickConnect: Bool {
        provider == .jellyfin && !Self.isBlank(server)
            && !server.trimmingCharacters(in: .whitespaces).lowercased()
                .trimmingCharacters(in: CharacterSet(charactersIn: "/")).hasSuffix("/emby")
    }

    public mutating func letGoOfTheQuickConnectSession() {
        let installed = holdsAnInstallDevice
        token = ""
        userId = ""
        if !installed { device = "" }
    }

    public var usesItsOwnServer: Bool {
        !Self.isBlank(server) || (provider == .hifiApi && !Self.isBlank(password))
    }

    private static func isBlank(_ value: String) -> Bool {
        value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }
}

public struct DownloadJournal: Sendable {
    public static let key = "unfinished-download"
    public static let suite = "library-features"

    private let suiteName: String

    public init(suite: String = DownloadJournal.suite) {
        suiteName = suite
    }

    private var settings: UserDefaults { UserDefaults(suiteName: suiteName) ?? .standard }

    public var uris: [String] {
        settings.stringArray(forKey: Self.key) ?? settings.string(forKey: Self.key).map { [$0] } ?? []
    }

    public func change(_ change: (inout [String]) -> Void) {
        var uris = settings.stringArray(forKey: Self.key) ?? []
        change(&uris)
        keep(uris)
    }

    public func settleRecovery(left: [String], kept: [String]) {
        keep(uris.filter { !left.contains($0) || kept.contains($0) })
    }

    private func keep(_ uris: [String]) {
        if uris.isEmpty {
            settings.removeObject(forKey: Self.key)
        } else {
            settings.set(uris, forKey: Self.key)
        }
    }
}
