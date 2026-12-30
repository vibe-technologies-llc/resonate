import Foundation

public enum BalanceControls {
    public static let least = -100
    public static let most = 100
    public static let centreDetent = 3

    public static func snapped(_ raw: Double) -> Int8 {
        let rounded = Int(raw.rounded())
        let clamped = min(max(rounded, least), most)
        return abs(clamped) <= centreDetent ? 0 : Int8(clamped)
    }

    public static func words(_ balance: Int8) -> String {
        let hundredths = Int(balance)
        if hundredths < 0 {
            return said("output.balance.left", abs(hundredths))
        }
        if hundredths > 0 {
            return said("output.balance.right", hundredths)
        }
        return said("output.balance.centre")
    }
}

public struct BalanceHold: Sendable {
    private var held: Int8?

    public init() {}

    public mutating func preview(_ balance: Int8) {
        held = balance
    }

    public mutating func take() -> Int8? {
        let value = held
        held = nil
        return value
    }

    public mutating func clear() {
        held = nil
    }
}
