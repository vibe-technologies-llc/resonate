import Foundation
import OSLog
import ResonateLogic
import ResonateNative

struct OpenedPlayer: Sendable {
    let player: MobilePlayer
    let scene: LabScene?
}

enum LabStage {
    private static let log = Logger(subsystem: "org.resonate.ios", category: "lab")

    static var launched: LabLaunch {
        #if DEBUG
            return LabLaunch(arguments: ProcessInfo.processInfo.arguments, scenes: labScenes)
        #else
            return .ordinary
        #endif
    }

    static func opened(_ launch: LabLaunch, folder: String, documents: Folders) throws -> OpenedPlayer {
        if let staged = staged(launch) { return staged }
        return OpenedPlayer(player: try MobilePlayer(folder: folder, documents: documents), scene: nil)
    }

    private static func staged(_ launch: LabLaunch) -> OpenedPlayer? {
        switch launch {
        case .ordinary:
            return nil
        case .unnamed:
            log.error("-lab names no scene, so the library opens as it is")
            return nil
        case .noScenesBuilt(let asked):
            log.error("-lab \(asked, privacy: .public) asks for a scene, but the native library was built without the lab's; build it with build-native.py --lab")
            return nil
        case .unknown(let asked, let offered):
            log.error("-lab \(asked, privacy: .public) names no scene; the scenes are \(offered.joined(separator: ", "), privacy: .public)")
            return nil
        case .staged(let scene):
            do {
                let folder = try LabLaunch.freshFolder(for: scene, under: FileManager.default.temporaryDirectory)
                let player = try MobilePlayer.staged(scene: scene.name, folder: folder.path)
                log.notice("staged the lab scene \(scene.name, privacy: .public) in \(folder.path, privacy: .public)")
                return OpenedPlayer(player: player, scene: scene)
            } catch {
                log.error("the lab scene \(scene.name, privacy: .public) could not be staged, so the library opens as it is: \(String(describing: error), privacy: .public)")
                return nil
            }
        }
    }
}
