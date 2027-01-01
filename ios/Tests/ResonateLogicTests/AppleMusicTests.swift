import Foundation
import ResonateNative
import Testing

@testable import ResonateLogic

private func refused(_ refusal: AppleMusicRefusal, _ sentence: String, codeStands: Bool) -> AppleMusicSignIn {
    .refused(refusal: refusal, sentence: sentence, codeStands: codeStands)
}

private func asked(_ wait: AppleMusicWait, of signing: inout AppleMusicSigning) throws -> Int {
    let request = signing.ask(wait)
    return try #require(request)
}

@Suite struct AppleMusicSigningTests {
    private func awaitingACode() throws -> AppleMusicSigning {
        var signing = AppleMusicSigning()
        let begun = try asked(.signingIn, of: &signing)
        signing.take(.codeOnYourDevices, to: begun)
        return signing
    }

    @Test func aPasswordIsAnsweredWithACodeStepThatSaysHowItWasSent() throws {
        var signing = AppleMusicSigning()

        let begun = try asked(.signingIn, of: &signing)
        #expect(signing.waiting == .signingIn)
        #expect(signing.underway)

        let signedIn = signing.take(.codeOnYourDevices, to: begun)

        #expect(!signedIn)
        #expect(signing.step == .code(.toDevices))
        #expect(signing.waiting == nil)
        #expect(AppleMusicCodeSent.toDevices.sentence.hasPrefix("Apple sent a code to the devices"))
        #expect(AppleMusicCodeSent.texted("•••• 42").sentence.hasPrefix("Apple texted a code to •••• 42."))
        #expect(AppleMusicCodeSent.texted(nil).sentence.contains("phone number"))
    }

    @Test func aRightCodeSignsInAndLeavesNothingOfTheAttempt() throws {
        var signing = try awaitingACode()

        let verify = try asked(.checkingTheCode, of: &signing)
        let signedIn = signing.take(.signedIn, to: verify)

        #expect(signedIn)
        #expect(signing.step == .credentials)
        #expect(!signing.underway)
        #expect(signing.refusal == nil)
    }

    @Test func aWrongCodeLeavesTheStepStandingWithItsSentence() throws {
        var signing = try awaitingACode()

        let verify = try asked(.checkingTheCode, of: &signing)
        signing.take(refused(.wrongCode, "That code is wrong", codeStands: true), to: verify)

        #expect(signing.step == .code(.toDevices))
        #expect(signing.refusal == "That code is wrong")

        let again = signing.ask(.checkingTheCode)

        #expect(again != nil)
        #expect(signing.refusal == nil)
    }

    @Test func aRefusalThatEndsTheAttemptGoesBackToThePassword() throws {
        var signing = try awaitingACode()

        let verify = try asked(.checkingTheCode, of: &signing)
        signing.take(refused(.locked, "Locked", codeStands: false), to: verify)

        #expect(signing.step == .credentials)
        #expect(signing.refusal == "Locked")
        #expect(!signing.underway)
    }

    @Test func aTextAskedForChangesHowTheCodeWasSent() throws {
        var signing = try awaitingACode()

        let text = try asked(.askingForAText, of: &signing)
        signing.take(.codeTexted(number: "•••• 42"), to: text)

        #expect(signing.step == .code(.texted("•••• 42")))
    }

    @Test func aCancelledAttemptsAnswerIsDropped() throws {
        var signing = try awaitingACode()

        let verify = try asked(.checkingTheCode, of: &signing)
        signing.cancel()
        let signedIn = signing.take(.signedIn, to: verify)

        #expect(!signedIn)
        #expect(signing.step == .credentials)
        #expect(!signing.underway)
    }

    @Test func aSupersededAttemptsAnswerLeavesTheNewOneWaiting() throws {
        var signing = AppleMusicSigning()

        let first = try asked(.signingIn, of: &signing)
        signing.cancel()
        let second = try asked(.signingIn, of: &signing)
        signing.take(.codeOnYourDevices, to: first)
        signing.fail("Late", to: first)

        #expect(signing.waiting == .signingIn)
        #expect(signing.step == .credentials)
        #expect(signing.refusal == nil)

        signing.take(.codeTexted(number: nil), to: second)

        #expect(signing.step == .code(.texted(nil)))
    }

    @Test func anAbandonedAnswerSaysNothing() throws {
        var signing = try awaitingACode()

        let verify = try asked(.checkingTheCode, of: &signing)
        signing.take(.abandoned, to: verify)

        #expect(signing.step == .credentials)
        #expect(signing.refusal == nil)
        #expect(!signing.underway)
    }

    @Test func oneThingIsAskedAtATimeAndOnlyWhatTheStepOffers() throws {
        var signing = AppleMusicSigning()
        var coded = try awaitingACode()

        let codeWithoutAStep = signing.ask(.checkingTheCode)
        let textWithoutAStep = signing.ask(.askingForAText)
        let first = signing.ask(.signingIn)
        let twice = signing.ask(.signingIn)
        let passwordOnTheCodeStep = coded.ask(.signingIn)

        #expect(codeWithoutAStep == nil)
        #expect(textWithoutAStep == nil)
        #expect(first != nil)
        #expect(twice == nil)
        #expect(passwordOnTheCodeStep == nil)
    }

    @Test func aFailureKeepsTheStepAndSaysItsSentence() throws {
        var signing = try awaitingACode()

        let verify = try asked(.checkingTheCode, of: &signing)
        signing.fail("Online features are off", to: verify)

        #expect(signing.step == .code(.toDevices))
        #expect(signing.refusal == "Online features are off")
    }

    @Test func aCodeIsSixDigitsHoweverItWasTypedOrPasted() {
        #expect(AppleMusicCode.typed("123 456") == "123456")
        #expect(AppleMusicCode.typed("12-34-56-78") == "123456")
        #expect(AppleMusicCode.typed("١٢٣٤٥٦") == "123456")
        #expect(AppleMusicCode.typed("code") == "")
        #expect(AppleMusicCode.isWhole("123456"))
        #expect(!AppleMusicCode.isWhole("12345"))
    }
}

@Suite struct AppleMusicAccountTests {
    private let items = FakeItems()
    private let defaults = Defaults(2)

    private var store: AccountStore {
        AccountStore(secrets: Keychain(items: items), plainSuite: defaults.names[0], choicesSuite: defaults.names[1])
    }

    @Test func accountsStoredBeforeAppleMusicKeepLoadingAndReadAsSignedOut() throws {
        items.hold(
            "download-accounts",
            """
            [{"provider":"tidal","server":"","user":"","password":"","clientId":"client","clientSecret":"","refreshToken":"token"},
            {"provider":"subsonic","server":"https://music.example","user":"ann","password":"pw","clientId":"","clientSecret":"","refreshToken":""}]
            """
        )

        let providers = try store.readProviders()

        #expect(providers.account(.tidal).refreshToken == "token")
        #expect(providers.account(.subsonic).user == "ann")
        #expect(providers.readiness(of: .appleMusic) == .needsSignIn)
        #expect(!providers.asked.contains { $0.provider == .appleMusic })
    }

    @Test func aKeptAccountWithNoSessionIsSignedOutAndOneWithASessionIsAsked() throws {
        try store.writeProviderAccounts([DownloadAccount.empty(for: .appleMusic)])

        var providers = try store.readProviders()
        #expect(providers.readiness(of: .appleMusic) == .needsSignIn)
        #expect(providers.linked.isEmpty)

        providers.appleMusicSignedIn = true

        #expect(providers.readiness(of: .appleMusic) == .ready)
        #expect(providers.served(online: true, hosted: false) == [DownloadAccount.empty(for: .appleMusic)])
        #expect(providers.served(online: false, hosted: true).isEmpty)
        #expect(providers.linked == [.appleMusic])
    }

    @Test func onlyASignedInAccountIsKeptAndNothingOfTheAppleIDGoesWithIt() throws {
        var providers = ProviderAccounts(appleMusicSignedIn: true)
        try store.writeProviderAccounts(providers.toKeep)
        let kept = try #require(try store.readProviders().accounts.first { $0.provider == .appleMusic })

        #expect(kept == DownloadAccount.empty(for: .appleMusic))

        providers.appleMusicSignedIn = false

        #expect(!providers.toKeep.contains { $0.provider == .appleMusic })
        #expect(providers.toKeep.count == MusicProvider.every.count - 1)
    }

    @Test func switchedOffItIsNotAskedThoughItIsSignedIn() {
        var providers = ProviderAccounts(appleMusicSignedIn: true)

        providers.turn(.appleMusic, on: false)

        #expect(!providers.asked.contains { $0.provider == .appleMusic })
    }

    @Test func everyProviderIsNamedByTheSchemeItsSongsCarry() {
        for provider in MusicProvider.every {
            #expect(MusicProvider.served(by: provider.scheme) == provider)
            #expect(PlayedInPlace.schemes.contains(provider.scheme))
        }
        #expect(MusicProvider.served(by: "resonate") == nil)
        #expect(MusicProvider.appleMusic.scheme == "apple-music")
    }
}
