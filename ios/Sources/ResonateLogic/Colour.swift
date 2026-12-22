import Foundation

public enum Oklab {
    public static func lab(fromLinear rgb: SIMD3<Float>) -> SIMD3<Float> {
        let lms = SIMD3<Float>(
            0.4122214708 * rgb.x + 0.5363325363 * rgb.y + 0.0514459929 * rgb.z,
            0.2119034982 * rgb.x + 0.6806995451 * rgb.y + 0.1073969566 * rgb.z,
            0.0883024619 * rgb.x + 0.2817188376 * rgb.y + 0.6299787005 * rgb.z
        )
        let root = SIMD3<Float>(cubeRoot(lms.x), cubeRoot(lms.y), cubeRoot(lms.z))
        return SIMD3(
            0.2104542553 * root.x + 0.7936177850 * root.y - 0.0040720468 * root.z,
            1.9779984951 * root.x - 2.4285922050 * root.y + 0.4505937099 * root.z,
            0.0259040371 * root.x + 0.7827717662 * root.y - 0.8086757660 * root.z
        )
    }

    public static func linear(fromLab lab: SIMD3<Float>) -> SIMD3<Float> {
        let root = SIMD3<Float>(
            lab.x + 0.3963377774 * lab.y + 0.2158037573 * lab.z,
            lab.x - 0.1055613458 * lab.y - 0.0638541728 * lab.z,
            lab.x - 0.0894841775 * lab.y - 1.2914855480 * lab.z
        )
        let lms = root * root * root
        return SIMD3(
            4.0767416621 * lms.x - 3.3077115913 * lms.y + 0.2309699292 * lms.z,
            -1.2684380046 * lms.x + 2.6097574011 * lms.y - 0.3413193965 * lms.z,
            -0.0041960863 * lms.x - 0.7034186147 * lms.y + 1.7076147010 * lms.z
        )
    }

    public static func polar(lightness: Float, chroma: Float, hue: Float) -> SIMD3<Float> {
        SIMD3(lightness, chroma * Float(cos(Double(hue))), chroma * Float(sin(Double(hue))))
    }

    public static func chroma(of lab: SIMD3<Float>) -> Float {
        (lab.y * lab.y + lab.z * lab.z).squareRoot()
    }

    private static func cubeRoot(_ value: Float) -> Float {
        Float(cbrt(Double(value)))
    }
}

public struct Palette: Sendable, Equatable {
    public static let size = 5
    private static let accentWeights: [Float] = [0.3, 0.2, 0.2, 0.15, 0.15]
    private static let accentVariations: [(hue: Float, lightness: Float, chroma: Float)] = [
        (0, 0, 1),
        (-0.35, -0.08, 0.85),
        (0.3, 0.05, 0.9),
        (-0.15, 0.1, 0.6),
        (0.5, -0.12, 0.75),
    ]
    public static let darkest: Float = 0.26
    public static let darkestGrey: Float = 0.14
    public static let lightest: Float = 0.54
    public static let lightestGrey: Float = 0.42
    private static let hueless: Float = 0.015
    private static let dullest: Float = 0.055
    private static let richest: Float = 0.17
    private static let chromaLift: Float = 1.12
    private static let compressionKneeShare: Float = 0.55
    private static let compressionCurve: Float = 1.6
    private static let gamutSteps = 12
    private static let gamutShrink: Float = 0.88
    private static let whiteGlareLightness: Float = 0.85
    private static let whiteGlareChroma: Float = 0.045
    private static let vividChroma: Float = 0.035
    private static let colourlessBelowOneIn = 16
    private static let keepNonWhiteFromOneIn = 4
    private static let smallestWeight: Float = 0.06
    private static let clusteringRounds = 6
    private static let seedPercentile = 98

    public let colours: [SIMD3<Float>]
    public let weights: [Float]

    private init(colours: [SIMD3<Float>], weights: [Float]) {
        self.colours = colours
        self.weights = weights
    }

    public static func sampled(from pixels: [SIMD3<Float>]) -> Palette? {
        guard !pixels.isEmpty else { return nil }
        let vivid = pixels.filter(isVivid)

        guard vivid.count * colourlessBelowOneIn >= pixels.count else {
            return shaped(clustered(pixels), smallestWeight: smallestWeight, darkest: darkestGrey)
        }
        let nonWhite = pixels.filter { !isWhiteGlare($0) }
        let chosen = nonWhite.count * keepNonWhiteFromOneIn >= pixels.count ? nonWhite : pixels
        return shaped(clustered(chosen), smallestWeight: smallestWeight)
    }

    public static func around(accent: SIMD3<Float>) -> Palette {
        let lab = Oklab.lab(fromLinear: accent)
        let chroma = (lab.y * lab.y + lab.z * lab.z).squareRoot()
        let hue = Float(atan2(Double(lab.z), Double(lab.y)))
        let colours = accentVariations.map { variation in
            richened(Oklab.polar(
                lightness: lab.x + variation.lightness,
                chroma: chroma * variation.chroma,
                hue: hue + variation.hue
            ))
        }
        return Palette(colours: colours, weights: accentWeights)
    }

    public static func shaped(
        _ clusters: [(centre: SIMD3<Float>, members: Int)],
        smallestWeight: Float,
        darkest floor: Float = darkest
    ) -> Palette {
        let ranked = clusters.sorted { $0.members > $1.members }
        let total = Float(max(ranked.reduce(0) { $0 + $1.members }, 1))
        let raised = ranked.map { max(Float($0.members) / total, smallestWeight) }
        let sum = raised.reduce(0, +)

        return Palette(colours: ranked.map { richened($0.centre, darkest: floor) }, weights: raised.map { $0 / sum })
    }

    public func blended(toward other: Palette, by amount: Float) -> Palette {
        Palette(
            colours: zip(colours, other.colours).map { $0 + ($1 - $0) * amount },
            weights: zip(weights, other.weights).map { $0 + ($1 - $0) * amount }
        )
    }

    private static func isWhiteGlare(_ lab: SIMD3<Float>) -> Bool {
        lab.x >= whiteGlareLightness && Oklab.chroma(of: lab) < whiteGlareChroma
    }

    private static func isVivid(_ lab: SIMD3<Float>) -> Bool {
        !isWhiteGlare(lab) && Oklab.chroma(of: lab) >= vividChroma
    }

    private static func clustered(_ points: [SIMD3<Float>]) -> [(centre: SIMD3<Float>, members: Int)] {
        let byLightness = points.sorted { $0.x < $1.x }
        var centres = [byLightness[byLightness.count / 2]]
        var distances = byLightness.map { distanceSquared($0, centres[0]) }
        let target = min(byLightness.count * seedPercentile / 100, byLightness.count - 1)

        while centres.count < size {
            let order = distances.indices.sorted { distances[$0] < distances[$1] }
            let chosen = byLightness[order[target]]
            centres.append(chosen)
            for index in byLightness.indices {
                distances[index] = min(distances[index], distanceSquared(byLightness[index], chosen))
            }
        }
        var members = [Int](repeating: 0, count: size)

        for _ in 0..<clusteringRounds {
            var sums = [SIMD3<Float>](repeating: .zero, count: size)
            members = [Int](repeating: 0, count: size)
            for point in points {
                let nearest = nearestCentre(to: point, among: centres)
                sums[nearest] += point
                members[nearest] += 1
            }
            for index in 0..<size where members[index] > 0 {
                centres[index] = sums[index] / Float(members[index])
            }
        }
        return zip(centres, members).map { (centre: $0, members: $1) }
    }

    private static func nearestCentre(to point: SIMD3<Float>, among centres: [SIMD3<Float>]) -> Int {
        centres.indices.min { distanceSquared(point, centres[$0]) < distanceSquared(point, centres[$1]) } ?? 0
    }

    private static func distanceSquared(_ first: SIMD3<Float>, _ second: SIMD3<Float>) -> Float {
        let difference = first - second
        return difference.x * difference.x + difference.y * difference.y + difference.z * difference.z
    }

    private static func compressedLightness(_ lightness: Float, floor: Float, ceiling: Float) -> Float {
        guard lightness > floor else { return floor }
        let knee = floor + (ceiling - floor) * compressionKneeShare
        guard lightness > knee else { return lightness }
        let share = (min(lightness, 1) - knee) / (1 - knee)
        return knee + (ceiling - knee) * (1 - Float(pow(Double(1 - share), Double(compressionCurve))))
    }

    private static func richened(_ lab: SIMD3<Float>, darkest floor: Float = darkest) -> SIMD3<Float> {
        let chroma = (lab.y * lab.y + lab.z * lab.z).squareRoot()
        let hue = Float(atan2(Double(lab.z), Double(lab.y)))
        let neutral = chroma < hueless
        let effectiveFloor = neutral ? min(floor, darkestGrey) : floor
        let effectiveCeiling = neutral ? lightestGrey : lightest
        let lightness = compressedLightness(lab.x, floor: effectiveFloor, ceiling: effectiveCeiling)
        var fitted = neutral ? chroma : min(max(chroma * chromaLift, dullest), richest)

        for _ in 0..<gamutSteps {
            let linear = Oklab.linear(fromLab: Oklab.polar(lightness: lightness, chroma: fitted, hue: hue))
            if linear.min() >= 0, linear.max() <= 1 { return linear }
            fitted *= gamutShrink
        }
        let linear = Oklab.linear(fromLab: Oklab.polar(lightness: lightness, chroma: fitted, hue: hue))
        return linear.clamped(lowerBound: SIMD3(repeating: 0), upperBound: SIMD3(repeating: 1))
    }
}

public struct BackdropTone: Equatable, Sendable {
    public static let dark = BackdropTone(lightnessFloor: 0.08, lightnessRange: 0.54, chroma: 0.95, vignette: 0.36)
    public static let light = BackdropTone(lightnessFloor: 0.58, lightnessRange: 0.34, chroma: 0.62, vignette: 0.10)

    public let lightnessFloor: Float
    public let lightnessRange: Float
    public let chroma: Float
    public let vignette: Float

    public init(lightnessFloor: Float, lightnessRange: Float, chroma: Float, vignette: Float) {
        self.lightnessFloor = lightnessFloor
        self.lightnessRange = lightnessRange
        self.chroma = chroma
        self.vignette = vignette
    }

    public static let neutralIntensity: Float = 0.5
    private static let brightestTop: Float = 0.95

    public func at(intensity: Float, darkening: Float) -> BackdropTone {
        let lean = (min(max(intensity, 0), 1) - Self.neutralIntensity) * 2
        guard lean != 0 else { return self }
        let darker = max(-lean, 0)
        let livelier = max(lean, 0)
        let dimming = 1 - darkening * darker
        let top = min((lightnessFloor + lightnessRange) * dimming * (1 + 0.12 * livelier), max(Self.brightestTop, lightnessFloor + lightnessRange))
        let floor = lightnessFloor * dimming

        return BackdropTone(
            lightnessFloor: floor,
            lightnessRange: top - floor,
            chroma: chroma * (1 - 0.4 * darker + 0.5 * livelier),
            vignette: max(vignette + 0.15 * darker - 0.08 * livelier, 0)
        )
    }

    public static func nowPlaying(dark isDark: Bool, intensity: Float) -> BackdropTone {
        isDark ? Self.dark.at(intensity: intensity, darkening: 0.5) : Self.light.at(intensity: intensity, darkening: 0.25)
    }

    public static func page(dark isDark: Bool) -> BackdropTone {
        isDark
            ? BackdropTone(lightnessFloor: 0.08, lightnessRange: 0.31, chroma: 0.85, vignette: 0.2)
            : BackdropTone(lightnessFloor: 0.82, lightnessRange: 0.14, chroma: 0.5, vignette: 0.02)
    }

    public static func ambient(dark isDark: Bool, strength: Float) -> BackdropTone {
        let held = min(max(strength, 0), 1)

        if isDark {
            return BackdropTone(
                lightnessFloor: 0.05,
                lightnessRange: 0.10 + 0.22 * held,
                chroma: 0.5 + 0.5 * held,
                vignette: 0.3
            )
        }
        return BackdropTone(
            lightnessFloor: 0.96 - 0.16 * held,
            lightnessRange: 0.02 + 0.14 * held,
            chroma: 0.3 + 0.5 * held,
            vignette: 0.04
        )
    }
}

public struct FieldBlend: Sendable {
    private static let crossfadeSeconds: TimeInterval = 1.2

    public private(set) var shown: Palette
    private var leaving: Palette
    public private(set) var shownPacked: FieldUniforms.Five
    public private(set) var leavingPacked: FieldUniforms.Five
    private var began = -TimeInterval.infinity

    public init(_ palette: Palette) {
        shown = palette
        leaving = palette
        shownPacked = FieldUniforms.packed(palette)
        leavingPacked = shownPacked
    }

    public mutating func show(_ palette: Palette, at now: TimeInterval, fading: Bool = true) -> Bool {
        guard palette != shown else { return false }
        guard fading else {
            shown = palette
            leaving = palette
            shownPacked = FieldUniforms.packed(palette)
            leavingPacked = shownPacked
            began = -.infinity
            return true
        }
        let reached = Self.eased(progress(at: now))

        leaving = leaving.blended(toward: shown, by: reached)
        shown = palette
        leavingPacked = FieldUniforms.packed(leaving)
        shownPacked = FieldUniforms.packed(shown)
        began = now
        return true
    }

    public func progress(at now: TimeInterval) -> Float {
        Float(min(max((now - began) / Self.crossfadeSeconds, 0), 1))
    }

    public func fading(at now: TimeInterval) -> Bool {
        progress(at: now) < 1
    }

    private static func eased(_ progress: Float) -> Float {
        progress * progress * (3 - 2 * progress)
    }
}

public struct FieldUniforms: Sendable {
    public typealias Five = (SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>, SIMD4<Float>)

    private static let tau: Float = 6.28318530718
    private static let blobPeriods: [SIMD2<Float>] = [
        SIMD2(36, 45), SIMD2(40, 24), SIMD2(30, 40), SIMD2(45, 36), SIMD2(24, 30),
    ]
    private static let blobAnchors: [SIMD2<Float>] = [
        SIMD2(0.28, 0.22), SIMD2(0.74, 0.34), SIMD2(0.30, 0.68), SIMD2(0.70, 0.82), SIMD2(0.52, 0.50),
    ]
    private static let blobPhases: [SIMD2<Float>] = [
        SIMD2(0.0, 1.3), SIMD2(2.1, 0.4), SIMD2(4.2, 3.3), SIMD2(1.1, 5.0), SIMD2(3.6, 2.2),
    ]
    private static let blobReach = SIMD2<Float>(0.26, 0.22)
    private static let blobBaseRadius: Float = 0.38
    private static let blobWeightRadius: Float = 0.30
    private static let blobBaseInfluence: Float = 0.35
    private static let groundInfluence: Float = 0.03
    private static let energyGrowth: Float = 0.25

    public var colours: Five
    public var previous: Five
    public var blobs: Five
    public var previousBlobs: Five
    public var ground: SIMD4<Float>
    public var previousGround: SIMD4<Float>
    public var warp: SIMD4<Float>
    public var frame: SIMD4<Float>
    public var time: Float
    public var energy: Float
    public var progress: Float
    public var aspect: Float
    public var lightnessFloor: Float
    public var lightnessRange: Float
    public var chroma: Float
    public var vignette: Float

    public static let stillMoment: Float = 13

    public init(blend: FieldBlend, time: Float, energy: Float, progress: Float, aspect: Float, tone: BackdropTone) {
        let safeAspect = max(aspect, 0.01)
        let frameSize = SIMD2<Float>(max(safeAspect, 1), max(1 / safeAspect, 1))
        let growth = 1 + Self.energyGrowth * energy
        let centres = Self.blobCentres(at: time, frame: frameSize)
        let current = Self.prepared(blend.shownPacked, centres: centres, growth: growth)
        let prior = Self.prepared(blend.leavingPacked, centres: centres, growth: growth)
        let driftAngle = Double(Self.tau * time / 120)
        let eddyAngle = Double(Self.tau * time / 90)
        let drift = SIMD2<Float>(Float(cos(driftAngle)), Float(sin(driftAngle))) * 1.6
        let eddy = SIMD2<Float>(Float(sin(eddyAngle)), Float(cos(eddyAngle))) * 2.4

        colours = current.colours
        previous = prior.colours
        blobs = current.blobs
        previousBlobs = prior.blobs
        ground = current.ground
        previousGround = prior.ground
        warp = SIMD4(drift.x, drift.y, eddy.x, eddy.y)
        frame = SIMD4(frameSize.x, frameSize.y, current.groundWeight, prior.groundWeight)
        self.time = time
        self.energy = energy
        self.progress = progress
        self.aspect = aspect
        lightnessFloor = tone.lightnessFloor
        lightnessRange = tone.lightnessRange
        chroma = tone.chroma
        vignette = tone.vignette
    }

    public static func still(palette: Palette, tone: BackdropTone, aspect: Float) -> FieldUniforms {
        FieldUniforms(blend: FieldBlend(palette), time: stillMoment, energy: 0, progress: 1, aspect: aspect, tone: tone)
    }

    public static func packed(_ palette: Palette) -> Five {
        let packed = zip(palette.colours, palette.weights).map { colour, weight in
            let lab = Oklab.lab(fromLinear: pointwiseMax(colour, .zero))
            return SIMD4<Float>(lab.x, lab.y, lab.z, weight)
        }
        return (packed[0], packed[1], packed[2], packed[3], packed[4])
    }

    private static func blobCentres(at time: Float, frame: SIMD2<Float>) -> [SIMD2<Float>] {
        (0..<5).map { index in
            let angle = tau * time / blobPeriods[index] + blobPhases[index]
            let wander = SIMD2<Float>(Float(sin(Double(angle.x))), Float(cos(Double(angle.y)))) * blobReach
            return (blobAnchors[index] + wander - 0.5) * frame
        }
    }

    private static func prepared(
        _ packed: Five,
        centres: [SIMD2<Float>],
        growth: Float
    ) -> (colours: Five, blobs: Five, ground: SIMD4<Float>, groundWeight: Float) {
        let items = [packed.0, packed.1, packed.2, packed.3, packed.4]
        var colours: [SIMD4<Float>] = []
        var blobs: [SIMD4<Float>] = []
        colours.reserveCapacity(5)
        blobs.reserveCapacity(5)
        var groundLab = SIMD3<Float>.zero
        var groundChroma: Float = 0
        var weights: Float = 0
        for index in 0..<5 {
            let item = items[index]
            let lab = SIMD3<Float>(item.x, item.y, item.z)
            let weight = item.w
            let chroma = (lab.y * lab.y + lab.z * lab.z).squareRoot()
            let radius = (blobBaseRadius + blobWeightRadius * max(weight, 0).squareRoot()) * growth
            let centre = centres[index]
            colours.append(SIMD4(lab.x, lab.y, lab.z, chroma))
            blobs.append(SIMD4(centre.x, centre.y, -1 / (radius * radius), blobBaseInfluence + weight))
            groundLab += weight * lab
            groundChroma += weight * chroma
            weights += weight
        }
        let weightedGround = SIMD4<Float>(
            groundInfluence * groundLab.x,
            groundInfluence * groundLab.y,
            groundInfluence * groundLab.z,
            groundInfluence * groundChroma
        )
        return (
            (colours[0], colours[1], colours[2], colours[3], colours[4]),
            (blobs[0], blobs[1], blobs[2], blobs[3], blobs[4]),
            weightedGround,
            groundInfluence * weights
        )
    }
}
