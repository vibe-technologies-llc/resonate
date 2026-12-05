import ResonateNative

public struct SingingAlong: Equatable, Sendable {
    public let chosen: Bool
    public let refused: SingAlongRefusal?

    public init(chosen: Bool, refused: SingAlongRefusal?) {
        self.chosen = chosen
        self.refused = refused
    }

    public var reason: String? { refused?.words }

    public var hint: String { said("lyrics.sing-along.hint") }
}

extension SingAlongRefusal {
    public var words: String {
        switch self {
        case .monoSource: said("lyrics.sing-along.mono")
        case .surroundSource: said("lyrics.sing-along.surround")
        case .outputNotStereo: said("lyrics.sing-along.not-stereo")
        case .reachesTheDeviceUntouched: said("lyrics.sing-along.untouched")
        }
    }
}

extension Snapshot {
    public var singingAlong: SingingAlong {
        SingingAlong(chosen: singAlong, refused: singAlongRefused)
    }
}
