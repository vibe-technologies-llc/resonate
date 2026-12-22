import Testing

@testable import ResonateLogic

struct LabLookTests {
    @Test func everyArgumentIsReadBesideTheScene() {
        let look = LabLook(arguments: [
            "Resonate", "-lab", "huge-library", "-page", "album", "-scheme", "dark", "-accent", "teal", "-text", "ax3", "-search", "river",
            "-scroll", "420", "-searching", "-filtered", "-hearted", "-selecting",
        ])

        #expect(look.page == .playingAlbum)
        #expect(look.scheme == .dark)
        #expect(look.accent == "teal")
        #expect(look.textSize == "ax3")
        #expect(look.searched == "river")
        #expect(look.scrolled == 420)
        #expect(look.searching && look.filtered && look.hearted && look.selecting)
    }

    @Test func aLaunchNamingNothingOrSomethingUnknownIsPlain() {
        #expect(LabLook(arguments: ["Resonate", "-lab", "empty"]) == .plain)
        #expect(LabLook(arguments: ["Resonate", "-page", "nowhere", "-scheme", "sepia", "-scroll"]) == .plain)
    }

    @Test func everyPageIsNamedOnce() {
        #expect(Set(LabPage.names).count == LabPage.names.count)
        #expect(LabPage.names.allSatisfy { LabPage(named: $0) != nil })
        #expect(LabPage(named: "queue") == .player(.queue))
    }
}
