import Foundation
import ResonateNative

public struct Pace: Equatable, Sendable {
    public static let normalSpeed = 1.0
    public static let normal = Pace(chosen: normalSpeed, pitchFollows: false, heard: normalSpeed, held: nil)

    public let chosen: Double
    public let pitchFollows: Bool
    public let heard: Double
    public let held: SpeedHold?

    public init(chosen: Double, pitchFollows: Bool, heard: Double, held: SpeedHold?) {
        self.chosen = chosen
        self.pitchFollows = pitchFollows
        self.heard = heard
        self.held = held
    }

    public init(_ snapshot: Snapshot) {
        self.init(
            chosen: snapshot.speed,
            pitchFollows: snapshot.pitchFollowsSpeed,
            heard: snapshot.speedHeard,
            held: snapshot.speedHeld
        )
    }

    public var moved: Bool { chosen != Self.normalSpeed }

    public var heldBecause: String? { held.map(Pacing.heldBecause) }
}

public enum Pacing {
    private static let fractionDigitsAtMost = 2

    public static func figure(_ speed: Double, locale: Locale) -> String {
        speed.formatted(.number.precision(.fractionLength(0...fractionDigitsAtMost)).locale(locale))
    }

    public static func reading(_ speed: Double, locale: Locale = .current) -> String {
        said("player.speed.reading", figure(speed, locale: locale))
    }

    public static func asked(_ rate: Float, steps: [Double]) -> Double? {
        guard let slowest = steps.min(), let fastest = steps.max(), rate.isFinite, rate > 0 else { return nil }
        return min(max(Double(rate), slowest), fastest)
    }

    public static func nowPlayingRate(_ transport: Transport, heard: Double) -> Double {
        transport == .playing ? heard : 0
    }

    public static func heldBecause(_ hold: SpeedHold) -> String {
        switch hold {
        case .party: said("player.speed.held.party")
        case .listeningTest: said("player.speed.held.listening-test")
        case .stream: said("player.speed.held.stream")
        }
    }
}
