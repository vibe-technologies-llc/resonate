import Foundation
import ResonateNative
import Testing

@testable import ResonateLogic

private func backend(_ scheme: String, offersDownload: Bool = true) -> ServiceBackend {
    ServiceBackend(
        scheme: scheme,
        title: scheme.capitalized,
        offersStream: true,
        offersDownload: offersDownload,
        stream: true,
        download: offersDownload
    )
}

@Suite struct ServiceRolesTests {
    @Test func everythingIsOnUntilTurnedOffAndOnlyWhatIsOffIsKept() {
        let settings = Defaults().first
        var choices = ServiceRoleChoices.kept(in: settings)

        #expect(choices.isOn(.stream, of: "tidal"))
        #expect(choices.chosen.isEmpty)

        choices.turn(.stream, of: "tidal", on: false)
        choices.turn(.download, of: "hifi-api", on: false)
        choices.keep(in: settings)

        #expect(settings.stringArray(forKey: "service-roles-off") == ["hifi-api:download", "tidal:stream"])
        #expect(ServiceRoleChoices.kept(in: settings) == choices)
        #expect(
            choices.chosen == [
                ServiceRoles(scheme: "hifi-api", stream: true, download: false),
                ServiceRoles(scheme: "tidal", stream: false, download: true),
            ]
        )
    }

    @Test func aRoleTurnedOnAgainLeavesNothingKept() {
        let settings = Defaults().first
        var choices = ServiceRoleChoices()

        choices.turn(.stream, of: "tidal", on: false)
        choices.turn(.download, of: "tidal", on: false)
        choices.keep(in: settings)

        #expect(choices.chosen == [ServiceRoles(scheme: "tidal", stream: false, download: false)])

        choices.turn(.stream, of: "tidal", on: true)
        choices.turn(.download, of: "tidal", on: true)
        choices.keep(in: settings)

        #expect(choices == ServiceRoleChoices())
        #expect(settings.object(forKey: "service-roles-off") == nil)
    }

    @Test func aMalformedValueReadsAsEverythingOn() {
        let settings = Defaults().first

        for malformed: Any in ["tidal:stream", 7, ["tidal"], ["tidal:"], [":stream"], ["tidal:fly"], ["tidal:stream:x"], [3]] {
            settings.set(malformed, forKey: "service-roles-off")

            let kept = ServiceRoleChoices.kept(in: settings)

            #expect(kept == ServiceRoleChoices(), "\(malformed)")
        }
    }

    @Test func anEntryThatCannotBeReadLeavesTheOthersKept() {
        let settings = Defaults().first

        settings.set(["tidal:fly", "subsonic:download"], forKey: "service-roles-off")

        #expect(
            ServiceRoleChoices.kept(in: settings).chosen
                == [ServiceRoles(scheme: "subsonic", stream: true, download: false)]
        )
    }

    @Test func aServiceShowsASwitchForEachRoleItOffers() {
        #expect(backend("tidal").roles == [.stream, .download])
        #expect(backend("jellyfin", offersDownload: false).roles == [.stream])
    }

    @Test func theSwitchesNameTheirService() {
        #expect(ServiceRole.stream.title(of: "TIDAL") == "Stream from TIDAL")
        #expect(ServiceRole.download.title(of: "TIDAL") == "Download from TIDAL")
        #expect(ServiceRole.stream.explanation == "Play its songs here without keeping them")
        #expect(ServiceRole.download.explanation == "Use it for downloads into your library")
    }

    @Test func downloadsAreOffOnlyOnceEveryServiceOfferingThemIsTurnedOff() {
        let services = [backend("tidal"), backend("subsonic"), backend("jellyfin", offersDownload: false)]
        var choices = ServiceRoleChoices()

        #expect(choices.downloading(among: services).map(\.scheme) == ["tidal", "subsonic"])

        choices.turn(.download, of: "tidal", on: false)

        #expect(choices.downloading(among: services).map(\.scheme) == ["subsonic"])
        #expect(!choices.turnsEveryDownloadOff(among: services))

        choices.turn(.download, of: "subsonic", on: false)

        #expect(choices.turnsEveryDownloadOff(among: services))
        #expect(!choices.turnsEveryDownloadOff(among: []))
        #expect(!choices.turnsEveryDownloadOff(among: [backend("jellyfin", offersDownload: false)]))
    }

    @Test func aChangeOfRolesAloneIsAnotherBindingToServe() {
        var choices = ServiceRoleChoices()
        let before = ServedBinding(accounts: [], roles: choices)

        choices.turn(.stream, of: "tidal", on: false)

        #expect(before != ServedBinding(accounts: [], roles: choices))
        #expect(before == ServedBinding(accounts: [], roles: ServiceRoleChoices()))
    }
}
