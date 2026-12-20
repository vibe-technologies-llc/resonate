import Foundation

public func said(_ key: String, _ arguments: any CVarArg...) -> String {
    Wording.said(key, arguments)
}

#if canImport(Darwin)
import Synchronization

enum Wording {
    private static let looked = Mutex<[String: String]>([:])

    private static func format(_ key: String) -> String {
        if let known = looked.withLock({ $0[key] }) { return known }
        let found = Bundle.main.localizedString(forKey: key, value: nil, table: nil)
        looked.withLock { $0[key] = found }
        return found
    }

    static func said(_ key: String, _ arguments: [any CVarArg]) -> String {
        let format = format(key)
        return arguments.isEmpty ? format : String(format: format, locale: .current, arguments: arguments)
    }
}
#else
enum Wording {
    static let english = HostWording(
        folder: URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .appendingPathComponent("Resonate")
            .appendingPathComponent("en.lproj")
    )

    static func said(_ key: String, _ arguments: [any CVarArg]) -> String {
        english.said(key, arguments)
    }
}
#endif
