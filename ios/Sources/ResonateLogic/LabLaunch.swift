import Foundation
import ResonateNative

public enum LabLaunch: Equatable, Sendable {
    case ordinary
    case staged(LabScene)
    case unnamed
    case noScenesBuilt(asked: String)
    case unknown(asked: String, offered: [String])

    public static let argument = "-lab"
    public static let folderName = "lab"

    public init(arguments: [String], scenes: () -> [LabScene]) {
        let passed = arguments.dropFirst()
        guard let flag = passed.firstIndex(of: Self.argument) else {
            self = .ordinary
            return
        }
        let named = passed.index(after: flag)
        guard named < passed.endIndex else {
            self = .unnamed
            return
        }
        let asked = passed[named]
        let built = scenes()
        if built.isEmpty {
            self = .noScenesBuilt(asked: asked)
        } else if let scene = built.first(where: { $0.name == asked }) {
            self = .staged(scene)
        } else {
            self = .unknown(asked: asked, offered: built.map(\.name))
        }
    }

    public var scene: LabScene? {
        guard case .staged(let scene) = self else { return nil }
        return scene
    }

    public static func freshFolder(for scene: LabScene, under temporary: URL) throws -> URL {
        let lab = temporary.appendingPathComponent(folderName, isDirectory: true)
        if FileManager.default.fileExists(atPath: lab.path) {
            try FileManager.default.removeItem(at: lab)
        }
        return lab.appendingPathComponent(scene.name, isDirectory: true)
    }
}
