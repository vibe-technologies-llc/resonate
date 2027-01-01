import Foundation
import ResonateNative

public enum ServiceRole: String, CaseIterable, Identifiable, Sendable {
    case stream
    case download

    public var id: String { rawValue }

    public func title(of service: String) -> String {
        switch self {
        case .stream: said("providers.roles.stream", service)
        case .download: said("providers.roles.download", service)
        }
    }

    public var explanation: String {
        switch self {
        case .stream: said("providers.roles.stream.detail")
        case .download: said("providers.roles.download.detail")
        }
    }
}

public struct ServiceRoleChoices: Equatable, Sendable {
    static let turnedOffKey = "service-roles-off"
    private static let separator: Character = ":"

    private var turnedOff: [String: Set<ServiceRole>] = [:]

    public init() {}

    public func isOn(_ role: ServiceRole, of scheme: String) -> Bool {
        turnedOff[scheme]?.contains(role) != true
    }

    public mutating func turn(_ role: ServiceRole, of scheme: String, on: Bool) {
        var off = turnedOff[scheme] ?? []
        if on {
            off.remove(role)
        } else {
            off.insert(role)
        }
        turnedOff[scheme] = off.isEmpty ? nil : off
    }

    public var chosen: [ServiceRoles] {
        turnedOff.keys.sorted().map { scheme in
            ServiceRoles(scheme: scheme, stream: isOn(.stream, of: scheme), download: isOn(.download, of: scheme))
        }
    }

    public static func kept(in settings: UserDefaults) -> ServiceRoleChoices {
        var choices = ServiceRoleChoices()
        for entry in settings.stringArray(forKey: turnedOffKey) ?? [] {
            guard let (scheme, role) = read(entry) else { continue }
            choices.turn(role, of: scheme, on: false)
        }
        return choices
    }

    public func keep(in settings: UserDefaults) {
        guard !turnedOff.isEmpty else {
            settings.removeObject(forKey: Self.turnedOffKey)
            return
        }
        let entries = turnedOff.keys.sorted().flatMap { scheme in
            ServiceRole.allCases.filter { !isOn($0, of: scheme) }.map { "\(scheme)\(Self.separator)\($0.rawValue)" }
        }
        settings.set(entries, forKey: Self.turnedOffKey)
    }

    private static func read(_ entry: String) -> (scheme: String, role: ServiceRole)? {
        let parts = entry.split(separator: separator, omittingEmptySubsequences: false)
        guard parts.count == 2, !parts[0].isEmpty, let role = ServiceRole(rawValue: String(parts[1])) else { return nil }
        return (String(parts[0]), role)
    }

    public func downloading(among backends: [ServiceBackend]) -> [ServiceBackend] {
        backends.filter { $0.setUp && $0.offersDownload && isOn(.download, of: $0.scheme) }
    }

    public func turnsEveryDownloadOff(among backends: [ServiceBackend]) -> Bool {
        backends.contains { $0.setUp && $0.offersDownload } && downloading(among: backends).isEmpty
    }
}

public enum ServiceUse: Equatable, Sendable {
    case streamAndDownload
    case stream
    case download
    case nothing
    case notSetUp

    public static func of(
        _ service: ServiceBackend,
        chosen: ServiceRoleChoices,
        providers: ProviderAccounts = ProviderAccounts()
    ) -> ServiceUse {
        if let provider = MusicProvider.settingUp(service.scheme), !providers.isOn(provider) { return .nothing }
        guard service.setUp else { return .notSetUp }
        let streams = service.offersStream && chosen.isOn(.stream, of: service.scheme)
        let downloads = service.offersDownload && chosen.isOn(.download, of: service.scheme)
        return switch (streams, downloads) {
        case (true, true): .streamAndDownload
        case (true, false): .stream
        case (false, true): .download
        case (false, false): .nothing
        }
    }

    public var title: String {
        switch self {
        case .streamAndDownload: said("ranking.use.both")
        case .stream: said("ranking.use.stream")
        case .download: said("ranking.use.download")
        case .nothing: said("ranking.use.nothing")
        case .notSetUp: said("ranking.not-set-up")
        }
    }
}

extension ServiceBackend {
    public var roles: [ServiceRole] {
        ServiceRole.allCases.filter { role in
            switch role {
            case .stream: offersStream
            case .download: offersDownload
            }
        }
    }
}

public protocol ServicesTold {
    func configureProviderOrder(order: [String])
    func serveFrom(accounts: [DownloadAccount])
}

extension MobilePlayer: ServicesTold {}

public struct ServedBinding: Equatable, Sendable {
    public let accounts: [DownloadAccount]
    public let roles: ServiceRoleChoices
    public let order: [String]
    public let setUp: [DownloadAccount]

    public init(
        accounts: [DownloadAccount],
        roles: ServiceRoleChoices,
        order: [String] = [],
        setUp: [DownloadAccount] = []
    ) {
        self.accounts = accounts
        self.setUp = setUp
        self.roles = roles
        self.order = order
    }

    public func bind(to player: some ServicesTold) {
        player.configureProviderOrder(order: order)
        player.serveFrom(accounts: accounts)
    }
}
