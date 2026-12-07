import Foundation

#if canImport(CoreGraphics)
import CoreGraphics
#endif

public struct HeardBands: Equatable, Sendable {
    public static let count = 4
    public static let silentDecibels: Float = -120
    public static let silence = HeardBands(decibels: Array(repeating: silentDecibels, count: count))

    private static let windowEdgesWereSetFor = 256
    private static let binEdges = [1, 3, 7, 21, 91]
    private static let bitReversed256: [Int] = (0..<windowEdgesWereSetFor).map { bitReverse($0, bits: 8) }
    private static let hannBitReversed256: [Float] = {
        let span = Float(windowEdgesWereSetFor - 1)
        return bitReversed256.map { index in
            0.5 - 0.5 * cos(2 * .pi * Float(index) / span)
        }
    }()
    private static let twiddles256: (real: [Float], imag: [Float]) = {
        var real = [Float](repeating: 0, count: windowEdgesWereSetFor)
        var imag = [Float](repeating: 0, count: windowEdgesWereSetFor)
        var half = 1
        while half < windowEdgesWereSetFor {
            let step = -2 * Float.pi / Float(half << 1)
            for offset in 0..<half {
                let angle = step * Float(offset)
                real[half + offset] = cos(angle)
                imag[half + offset] = sin(angle)
            }
            half <<= 1
        }
        return (real, imag)
    }()

    public let decibels: [Float]

    init(decibels: [Float]) {
        self.decibels = decibels
    }

    public init(heard samples: [Float]) {
        let length = samples.count
        guard length >= Self.windowEdgesWereSetFor / 8 else {
            self = .silence
            return
        }

        let fullScale = Self.fullScaleMagnitude(of: length)
        let invFullScaleSquared = 1 / (fullScale * fullScale)
        let edges = length == Self.windowEdgesWereSetFor ? Self.binEdges : Self.edges(for: length)

        if length & (length - 1) == 0 {
            let (real, imag) = Self.fft(samples)
            var levels: [Float] = []
            levels.reserveCapacity(Self.count)
            for band in 0..<Self.count {
                let low = edges[band]
                let high = edges[band + 1]
                var total: Float = 0
                for bin in low..<high {
                    total += real[bin] * real[bin] + imag[bin] * imag[bin]
                }
                let power = total / Float(high - low)
                levels.append(Self.decibels(power * invFullScaleSquared))
            }
            decibels = levels
            return
        }

        let windowed = Self.hann(samples)
        decibels = zip(edges, edges.dropFirst()).map { low, high in
            let bins = low..<high
            let power = bins.reduce(Float(0)) { $0 + Self.power(of: windowed, at: $1) } / Float(bins.count)
            return Self.decibels(power * invFullScaleSquared)
        }
    }

    private static func bitReverse(_ value: Int, bits: Int) -> Int {
        var input = value
        var reversed = 0
        for _ in 0..<bits {
            reversed = (reversed << 1) | (input & 1)
            input >>= 1
        }
        return reversed
    }

    private static func fft(_ samples: [Float]) -> (real: [Float], imag: [Float]) {
        let length = samples.count
        var real = [Float](repeating: 0, count: length)
        var imag = [Float](repeating: 0, count: length)

        if length == windowEdgesWereSetFor {
            for index in 0..<length {
                real[index] = samples[bitReversed256[index]] * hannBitReversed256[index]
            }
            let twiddlesReal = twiddles256.real
            let twiddlesImag = twiddles256.imag
            var half = 1
            while half < length {
                let span = half << 1
                for offset in 0..<half {
                    let wr = twiddlesReal[half + offset]
                    let wi = twiddlesImag[half + offset]
                    var base = offset
                    while base < length {
                        let odd = base + half
                        let tr = wr * real[odd] - wi * imag[odd]
                        let ti = wr * imag[odd] + wi * real[odd]
                        real[odd] = real[base] - tr
                        imag[odd] = imag[base] - ti
                        real[base] += tr
                        imag[base] += ti
                        base += span
                    }
                }
                half = span
            }
            return (real, imag)
        }

        let bits = length.trailingZeroBitCount
        let spanFloat = Float(length - 1)
        for index in 0..<length {
            let reversed = bitReverse(index, bits: bits)
            let weight = 0.5 - 0.5 * cos(2 * .pi * Float(reversed) / spanFloat)
            real[index] = samples[reversed] * weight
        }
        var half = 1
        while half < length {
            let span = half << 1
            let step = -2 * Float.pi / Float(span)
            for offset in 0..<half {
                let angle = step * Float(offset)
                let wr = cos(angle)
                let wi = sin(angle)
                var base = offset
                while base < length {
                    let odd = base + half
                    let tr = wr * real[odd] - wi * imag[odd]
                    let ti = wr * imag[odd] + wi * real[odd]
                    real[odd] = real[base] - tr
                    imag[odd] = imag[base] - ti
                    real[base] += tr
                    imag[base] += ti
                    base += span
                }
            }
            half = span
        }
        return (real, imag)
    }

    private static func edges(for length: Int) -> [Int] {
        let highest = length / 2
        let scale = Float(length) / Float(windowEdgesWereSetFor)
        var edges: [Int] = []
        for edge in binEdges {
            let scaled = min(max(Int((Float(edge) * scale).rounded()), 1), highest)
            edges.append(max(scaled, (edges.last ?? 0) + 1))
        }
        return edges
    }

    private static func hann(_ samples: [Float]) -> [Float] {
        let span = Float(samples.count - 1)
        return samples.enumerated().map { index, sample in
            sample * (0.5 - 0.5 * cos(2 * .pi * Float(index) / span))
        }
    }

    private static func fullScaleMagnitude(of length: Int) -> Float {
        Float(length - 1) / 4
    }

    private static func power(of samples: [Float], at bin: Int) -> Float {
        let coefficient = 2 * cos(2 * .pi * Float(bin) / Float(samples.count))
        var previous: Float = 0
        var earlier: Float = 0
        for sample in samples {
            let current = sample + coefficient * previous - earlier
            earlier = previous
            previous = current
        }
        return max(previous * previous + earlier * earlier - coefficient * previous * earlier, 0)
    }

    private static func decibels(_ power: Float) -> Float {
        guard power > 0 else { return silentDecibels }
        return max(10 * log10(power), silentDecibels)
    }
}

public struct PlayingBars: Equatable, Sendable {
    public static let resting: Float = 0.14
    public static let still: [Float] = [0.5, 0.85, 0.35, 0.65]

    static let spannedDecibels: Float = 24
    static let referenceFallsEachHearing: Float = 0.15
    static let quietestReference: Float = -60
    static let risingShare: Float = 0.7
    static let fallingShare: Float = 0.35

    public private(set) var heights: [Float] = still
    private var references = Array(repeating: quietestReference, count: HeardBands.count)

    public init() {}

    public mutating func hear(_ bands: HeardBands) {
        let count = min(bands.decibels.count, references.count, heights.count)
        for index in 0..<count {
            let heard = bands.decibels[index]
            let reference = max(heard, references[index] - Self.referenceFallsEachHearing, Self.quietestReference)
            references[index] = reference
            let reached = (heard - reference + Self.spannedDecibels) / Self.spannedDecibels
            let target = Self.resting + (1 - Self.resting) * min(max(reached, 0), 1)
            let shown = heights[index]
            heights[index] = shown + (target - shown) * (target > shown ? Self.risingShare : Self.fallingShare)
        }
    }

    public mutating func rest() {
        heights = Self.still
    }
}

public struct PlayingBarsShape: Equatable, Sendable {
    public static let barWidthShare: CGFloat = 0.2
    public static let gapShare: CGFloat = 0.14

    public let height: CGFloat

    public init(height: CGFloat) {
        self.height = height
    }

    public var barWidth: CGFloat {
        height * Self.barWidthShare
    }

    public var gap: CGFloat {
        height * Self.gapShare
    }

    public var width: CGFloat {
        CGFloat(HeardBands.count) * barWidth + CGFloat(HeardBands.count - 1) * gap
    }

    public func middle(of bar: Int) -> CGFloat {
        CGFloat(bar) * (barWidth + gap) + barWidth / 2
    }

    public func barHeight(_ share: Float) -> CGFloat {
        max(height * CGFloat(share), barWidth)
    }
}
