import Foundation

public enum SleeveFade {
    public static let wholeUntil = 0.56
    public static let goneAt = 0.94
    private static let steps = 10

    public struct Stop: Equatable, Sendable {
        public let location: Double
        public let strength: Double
    }

    public static let stops: [Stop] = (0...steps).map { step in
        let place = wholeUntil + (goneAt - wholeUntil) * Double(step) / Double(steps)
        return Stop(location: place, strength: strength(at: place))
    }

    public static func strength(at place: Double) -> Double {
        let gone = min(max((place - wholeUntil) / (goneAt - wholeUntil), 0), 1)
        return 1 - gone * gone * (3 - 2 * gone)
    }
}

public enum SpecLine {
    private static let separator = " · "
    private static let isolateOpens = "\u{2068}"
    private static let isolateCloses = "\u{2069}"
    private static let rightToLeft: [ClosedRange<UInt32>] = [0x0590...0x08FF, 0xFB1D...0xFDFF, 0xFE70...0xFEFF]

    public static func inOrder(_ line: String) -> String {
        guard line.unicodeScalars.contains(where: { letter in rightToLeft.contains { $0.contains(letter.value) } }) else { return line }
        return line.components(separatedBy: separator)
            .map { isolateOpens + $0 + isolateCloses }
            .joined(separator: separator)
    }
}

public enum PlayerCover {
    public static let wholeUntil = 0.72
    public static let topVeil = 0.55
    public static let veiledUntil = 0.2
    public static let titlesRise = 0.08
    public static let controlsNeed = 440.0

    public static func bleeds(width: Double, height: Double, under topInset: Double) -> Bool {
        width > 0 && width <= height && height - room(width: width, under: topInset) >= controlsNeed
    }

    public static func room(width: Double, under topInset: Double) -> Double {
        max(width * (1 - titlesRise) - topInset, 0)
    }
}

public struct SleeveShape: Equatable, Sendable {
    public static let largeTextHeight = 0.62
    public static let besideShare = 0.42
    public static let besideWidest = 380.0
    private static let titleHeight = 52.0

    public let beside: Bool
    public let heightOverWidth: Double

    public static func of(horizontal: SizeClass, vertical: SizeClass, accessibilityText: Bool) -> SleeveShape {
        SleeveShape(
            beside: horizontal == .regular || vertical == .compact,
            heightOverWidth: accessibilityText ? largeTextHeight : 1
        )
    }

    public func cover(within width: Double) -> (width: Double, height: Double) {
        guard beside else { return (width, width * heightOverWidth) }
        let edge = min(width * Self.besideShare, Self.besideWidest)
        return (edge, edge)
    }

    public func wordsRise(over coverHeight: Double) -> Double {
        beside ? 0 : coverHeight * (1 - SleeveFade.goneAt)
    }

    public func titlePlace(scrolled: Double, within width: Double, under barHeight: Double) -> SleeveTitlePlace {
        let reachesTheBar = cover(within: width).height * (beside ? 0.6 : SleeveFade.goneAt) - barHeight
        if scrolled <= reachesTheBar { return .below }
        return scrolled > reachesTheBar + Self.titleHeight ? .passed : .passing
    }
}

public enum SleeveTitlePlace: Equatable, Sendable {
    case below
    case passing
    case passed
}

public enum QuietInk {
    public static let strength = 0.62
    public static let increasedStrength = 0.88

    public static func strength(increased: Bool) -> Double {
        increased ? increasedStrength : strength
    }
}

public enum HeadlineScale: Equatable, Sendable {
    case grand
    case broad
    case plain

    private static let grandAtMost = 24
    private static let broadAtMost = 48

    public static func of(_ title: String) -> HeadlineScale {
        switch title.count {
        case ...grandAtMost: .grand
        case ...broadAtMost: .broad
        default: .plain
        }
    }
}
