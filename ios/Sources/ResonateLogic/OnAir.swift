import Foundation
import ResonateNative

extension Snapshot {
    public var onAir: Bool { live || current?.live == true }

    public var asDrawn: Snapshot {
        guard onAir, transport == .stopped, current != nil else { return self }
        var drawn = self
        drawn.transport = .paused
        return drawn
    }

    public var mayBeSought: Bool { seekable && !onAir }
}
