import ResonateNative
import Testing

@testable import ResonateLogic

@Suite struct SignalWordsTests {
    private static let flac = SignalSource(codec: "FLAC", lossless: true, rate: 44_100, bits: 16, channels: 2)
    private static let compactDisc = SignalFormat(rate: 44_100, bits: 16, float: false, channels: 2)
    private static let everyStage: [SignalStage] = [
        .remix, .speed, .restoration, .singAlong, .resample, .roomCorrection, .crossfeed, .equaliser,
        .replayGain, .volume, .balance, .peakGuard, .dither, .rounding,
    ]

    private static func route(_ kind: RouteKind?, _ name: String?, _ format: SignalFormat = compactDisc) -> SignalRoute {
        SignalRoute(kind: kind, name: name, format: format, path: nil)
    }

    @Test func theCompactLineSaysTheSourceAndWhatReachesTheOutput() {
        let untouched = SignalPath(
            source: Self.flac, stages: [], foldedThrough: nil, balance: nil, mode: .bitPerfect, route: Self.route(.usb, "FiiO K5")
        )

        #expect(SignalWords.compact(untouched) == "FLAC · 44.1 kHz · 16-bit · Bit-perfect")
        #expect(SignalWords.described(untouched) == "Signal path: FLAC · 44.1 kHz · 16-bit · Bit-perfect · FiiO K5")
    }

    @Test func aStageThatChangesTheFormatSaysWhatItChangedFromAndTo() {
        let surround = SignalSource(codec: "FLAC", lossless: true, rate: 96_000, bits: 24, channels: 6)
        let resampled = SignalPath(
            source: surround,
            stages: [.remix, .resample, .equaliser, .dither],
            foldedThrough: nil,
            balance: nil,
            mode: .converted,
            route: Self.route(nil, nil, SignalFormat(rate: 48_000, bits: 16, float: false, channels: 2))
        )

        let details = resampled.stages.map { SignalWords.stageDetail($0, of: resampled) }

        #expect(details == ["6 channels to stereo", "96 kHz to 48 kHz", nil, "To 16-bit"])
    }

    @Test func aRemixThroughAFoldSaysTheLayoutItFoldedThroughBetweenTheTwo() {
        let throughMono = SignalPath(
            source: Self.flac, stages: [.remix], foldedThrough: 1, balance: nil, mode: .converted, route: Self.route(nil, nil)
        )
        let throughThePair = SignalPath(
            source: SignalSource(codec: "FLAC", lossless: true, rate: 48_000, bits: 24, channels: 6),
            stages: [.remix],
            foldedThrough: 2,
            balance: nil,
            mode: .converted,
            route: Self.route(nil, nil, SignalFormat(rate: 48_000, bits: 24, float: false, channels: 6))
        )

        #expect(SignalWords.stageDetail(.remix, of: throughMono) == "stereo to mono to stereo")
        #expect(SignalWords.stageDetail(.remix, of: throughThePair) == "6 channels to stereo to 6 channels")
    }

    @Test func aBalanceStageNamesEachActiveAdjustment() {
        let shifted = SignalPath(
            source: Self.flac,
            stages: [.balance],
            foldedThrough: nil,
            balance: SignalBalance(balance: -30, swapChannels: false, invertPolarity: .normal),
            mode: .converted,
            route: Self.route(nil, nil)
        )
        let combined = SignalPath(
            source: Self.flac,
            stages: [.balance],
            foldedThrough: nil,
            balance: SignalBalance(balance: 20, swapChannels: true, invertPolarity: .invertBoth),
            mode: .converted,
            route: Self.route(nil, nil)
        )

        #expect(SignalWords.stage(.balance) == "Balance")
        #expect(SignalWords.stageDetail(.balance, of: shifted) == "Balance 30% L")
        #expect(
            SignalWords.stageDetail(.balance, of: combined)
                == "Balance 20% R · Channels swapped · Both polarities inverted"
        )
    }

    @Test func everyStageAndModeIsSaidInWordsOfItsOwn() {
        let stages = Self.everyStage.map(SignalWords.stage)
        let modes = [SignalMode.bitPerfect, .repacked, .dithered, .converted, .mixed].map(SignalWords.mode)

        #expect(Set(stages).count == Self.everyStage.count)
        #expect(Set(modes).count == 5)
        #expect(!(stages + modes).contains { $0.hasPrefix("signal.") })
    }

    @Test func aRouteIsCalledByItsNameAndByItsKindWhereNoNameWasGiven() {
        #expect(SignalWords.route(Self.route(nil, nil)) == "This iPhone")
        #expect(SignalWords.route(Self.route(.renderer, "Living room")) == "Living room")
        #expect(SignalWords.route(Self.route(.bluetooth, "")) == "Bluetooth audio")
        #expect(SignalWords.symbol(Self.route(.airPlay, "Kitchen")) == "airplay.audio")
    }

    @Test func aFloatStreamIsSaidAsFloatAndALossySourceCarriesNoDepth() {
        let float = SignalFormat(rate: 48_000, bits: 24, float: true, channels: 2)
        let lossy = SignalSource(codec: "MP3", lossless: false, rate: 44_100, bits: nil, channels: 1)

        #expect(SignalWords.format(float) == "48 kHz · 32-bit float · stereo")
        #expect(SignalWords.source(lossy) == "44.1 kHz · mono")
    }
}
