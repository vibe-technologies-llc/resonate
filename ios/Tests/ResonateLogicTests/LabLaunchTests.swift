import Foundation
import ResonateNative
import Testing

@testable import ResonateLogic

@Suite struct LabLaunchTests {
    let hebrew = LabScene(name: "hebrew-rtl", language: "he", online: true)
    let offline = LabScene(name: "offline", language: "en", online: false)
    let executable = "/private/var/containers/Bundle/Application/Resonate.app/Resonate"

    var built: [LabScene] { [hebrew, offline] }

    @Test func aLaunchWithoutTheArgumentOpensTheLibraryAndNeverListsTheScenes() {
        var listed = false

        let launch = LabLaunch(arguments: [executable, "-NSDoubleLocalizedStrings", "YES"]) {
            listed = true
            return built
        }

        #expect(launch == .ordinary)
        #expect(launch.scene == nil)
        #expect(!listed)
    }

    @Test func theSceneNamedAfterTheArgumentIsStaged() {
        let launch = LabLaunch(arguments: [executable, "-lab", "offline"]) { built }

        #expect(launch == .staged(offline))
        #expect(launch.scene == offline)
    }

    @Test func theFirstSceneAskedIsTheOneStaged() {
        let launch = LabLaunch(arguments: [executable, "-lab", "hebrew-rtl", "-lab", "offline"]) { built }

        #expect(launch.scene == hebrew)
    }

    @Test func theExecutableItselfIsNeverReadAsTheArgument() {
        let launch = LabLaunch(arguments: ["-lab", "offline"]) { built }

        #expect(launch == .ordinary)
    }

    @Test func theArgumentWithNoSceneAfterItStagesNothing() {
        let launch = LabLaunch(arguments: [executable, "-lab"]) { built }

        #expect(launch == .unnamed)
        #expect(launch.scene == nil)
    }

    @Test func anUnknownSceneStagesNothingAndNamesTheScenesThereAre() {
        let launch = LabLaunch(arguments: [executable, "-lab", "hebrew"]) { built }

        #expect(launch == .unknown(asked: "hebrew", offered: ["hebrew-rtl", "offline"]))
        #expect(launch.scene == nil)
    }

    @Test func aLibraryBuiltWithoutTheScenesStagesNothing() {
        let launch = LabLaunch(arguments: [executable, "-lab", "offline"], scenes: labScenes)

        #expect(launch == .noScenesBuilt(asked: "offline"))
        #expect(launch.scene == nil)
    }

    @Test func aFreshFolderLeavesNothingAnEarlierSceneWrote() throws {
        let temporary = FileManager.default.temporaryDirectory.appendingPathComponent("resonate-lab-\(UUID().uuidString)")
        let earlier = temporary.appendingPathComponent("lab/offline", isDirectory: true)
        try FileManager.default.createDirectory(at: earlier, withIntermediateDirectories: true)
        try Data("kept".utf8).write(to: earlier.appendingPathComponent("queue.json"))
        defer { try? FileManager.default.removeItem(at: temporary) }

        let fresh = try LabLaunch.freshFolder(for: hebrew, under: temporary)

        #expect(fresh == temporary.appendingPathComponent("lab/hebrew-rtl", isDirectory: true))
        #expect(!FileManager.default.fileExists(atPath: earlier.path))
        #expect(!FileManager.default.fileExists(atPath: fresh.path))
    }
}
