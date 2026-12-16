import Foundation
import Testing

@testable import ResonateLogic

@Suite struct PlayingBarsTests {
    private static let window = 256

    private static func tone(atBin bin: Double, amplitude: Float = 1, length: Int = window) -> [Float] {
        (0..<length).map { index in
            amplitude * Float(sin(2 * .pi * bin * Double(index) / Double(length)))
        }
    }

    private static func loudest(_ bands: HeardBands) -> Int? {
        bands.decibels.indices.max { bands.decibels[$0] < bands.decibels[$1] }
    }

    @Test func aToneIsHeardInTheBandHoldingItsFrequency() {
        #expect(Self.loudest(HeardBands(heard: Self.tone(atBin: 2))) == 0)
        #expect(Self.loudest(HeardBands(heard: Self.tone(atBin: 5))) == 1)
        #expect(Self.loudest(HeardBands(heard: Self.tone(atBin: 12))) == 2)
        #expect(Self.loudest(HeardBands(heard: Self.tone(atBin: 60))) == 3)
    }

    @Test func aFullScaleToneReadsNearZeroDecibelsInItsOwnBin() {
        let bands = HeardBands(heard: Self.tone(atBin: 50))
        #expect(bands.decibels[3] < 0)
        #expect(bands.decibels[3] > -25)
    }

    @Test func silenceAndTooFewSamplesAreSilence() {
        #expect(HeardBands(heard: Array(repeating: 0, count: Self.window)) == .silence)
        #expect(HeardBands(heard: []) == .silence)
        #expect(HeardBands(heard: [0.5, -0.5]) == .silence)
    }

    @Test func anotherWindowLengthStillSplitsIntoFourBands() {
        #expect(HeardBands(heard: Self.tone(atBin: 4, length: 512)).decibels.count == HeardBands.count)
        #expect(Self.loudest(HeardBands(heard: Self.tone(atBin: 4, length: 512))) == 0)
        #expect(HeardBands(heard: Self.tone(atBin: 2, length: 32)).decibels.count == HeardBands.count)
        #expect(HeardBands(heard: Self.tone(atBin: 3, length: 300)).decibels.count == HeardBands.count)
    }

    @Test func fftPowerMatchesDirectDftForMixedSignals() {
        let samples: [Float] = (0..<Self.window).map { index in
            let phase = 2 * Double.pi * Double(index) / Double(Self.window)
            return Float(0.5 * sin(2 * phase) + 0.3 * cos(5.5 * phase) + 0.2 * sin(14 * phase) + 0.1 * sin(60 * phase))
        }
        let bands = HeardBands(heard: samples)
        let edges = [1, 3, 7, 21, 91]
        let span = Float(samples.count - 1)
        let windowed = samples.enumerated().map { index, sample in
            sample * (0.5 - 0.5 * cos(2 * .pi * Float(index) / span))
        }
        let fullScale = Float(samples.count - 1) / 4

        for band in 0..<HeardBands.count {
            let bins = edges[band]..<edges[band + 1]
            var total: Float = 0
            for bin in bins {
                var re: Double = 0
                var im: Double = 0
                for (index, sample) in windowed.enumerated() {
                    let angle = -2 * Double.pi * Double(bin * index) / Double(samples.count)
                    re += Double(sample) * cos(angle)
                    im += Double(sample) * sin(angle)
                }
                total += Float(re * re + im * im)
            }
            let power = total / Float(bins.count)
            let expected = max(10 * log10(power / (fullScale * fullScale)), HeardBands.silentDecibels)
            #expect(abs(bands.decibels[band] - expected) < 0.01)
        }
    }

    @Test func aBandHeldLoudRisesToTheTopAndSilenceLetsItFallToRest() {
        var bars = PlayingBars()
        let loud = HeardBands(heard: Self.tone(atBin: 2))

        for _ in 0..<20 { bars.hear(loud) }
        #expect(bars.heights[0] > 0.95)

        for _ in 0..<20 { bars.hear(.silence) }
        #expect(bars.heights.allSatisfy { abs($0 - PlayingBars.resting) < 0.01 })
    }

    @Test func theBarsFollowTheMusicWhateverTheVolume() {
        var loud = PlayingBars()
        var quiet = PlayingBars()
        let tones = [2.0, 5, 12, 60]

        for round in 0..<200 {
            let bin = tones[round % tones.count]
            loud.hear(HeardBands(heard: Self.tone(atBin: bin)))
            quiet.hear(HeardBands(heard: Self.tone(atBin: bin, amplitude: 0.05)))
        }

        for (heard, quietly) in zip(loud.heights, quiet.heights) {
            #expect(abs(heard - quietly) < 0.05)
        }
    }

    @Test func aRiseIsQuickerThanAFall() {
        var rising = PlayingBars()
        var falling = PlayingBars()
        let loud = HeardBands(heard: Self.tone(atBin: 2))
        for _ in 0..<20 { falling.hear(loud) }
        for _ in 0..<20 { rising.hear(.silence) }

        let lowBefore = rising.heights[0]
        let highBefore = falling.heights[0]
        rising.hear(loud)
        falling.hear(.silence)

        #expect(rising.heights[0] - lowBefore > highBefore - falling.heights[0])
    }

    @Test func everyHeightStaysBetweenRestAndTheTop() {
        var bars = PlayingBars()
        for round in 0..<100 {
            bars.hear(HeardBands(heard: Self.tone(atBin: Double(round % 90 + 1), amplitude: Float(round % 7) / 6)))
            #expect(bars.heights.allSatisfy { $0 >= PlayingBars.resting - 1e-4 && $0 <= 1 + 1e-4 })
        }
    }

    @Test func restingShowsTheStillBars() {
        var bars = PlayingBars()
        bars.hear(HeardBands(heard: Self.tone(atBin: 2)))
        bars.rest()
        #expect(bars.heights == PlayingBars.still)
    }

    @Test func theBarsStandFourAcrossTheirWidthWithAGapBetween() {
        let shape = PlayingBarsShape(height: 14)
        let lastRightEdge = shape.middle(of: HeardBands.count - 1) + shape.barWidth / 2

        #expect(abs(shape.barWidth - 2.8) < 1e-9)
        #expect(abs(shape.gap - 1.96) < 1e-9)
        #expect(abs(shape.middle(of: 0) - shape.barWidth / 2) < 1e-9)
        #expect(abs(shape.middle(of: 1) - shape.middle(of: 0) - shape.barWidth - shape.gap) < 1e-9)
        #expect(abs(lastRightEdge - shape.width) < 1e-9)
    }

    @Test func aBarIsNeverShorterThanItsWidthNorTallerThanItsRow() {
        let shape = PlayingBarsShape(height: 14)

        #expect(shape.barHeight(0) == shape.barWidth)
        #expect(shape.barHeight(PlayingBars.resting) == shape.barWidth)
        #expect(abs(shape.barHeight(0.5) - 7) < 1e-9)
        #expect(shape.barHeight(1) == shape.height)
    }
}
