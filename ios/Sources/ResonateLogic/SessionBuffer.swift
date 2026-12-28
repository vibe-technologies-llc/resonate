import Foundation
import Synchronization

public final class SessionBuffer: Sendable {
    public static let inSight: TimeInterval = 2048.0 / 44_100.0
    public static let framesASliceHolds = 4096.0

    private static let rateBeforeOneIsKnown = 48_000.0

    private let isAway = Mutex(false)

    public init() {}

    public func duration(at rate: Double) -> TimeInterval {
        let longest = Self.framesASliceHolds / (rate > 0 ? rate : Self.rateBeforeOneIsKnown)

        return isAway.withLock { $0 } ? longest : min(Self.inSight, longest)
    }

    public func moves(away: Bool) -> Bool {
        isAway.withLock { held in
            guard held != away else { return false }
            held = away
            return true
        }
    }
}
