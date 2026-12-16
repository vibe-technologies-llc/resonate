import Foundation
import ResonateNative

public struct FeelRow: Equatable, Sendable {
    public let label: String
    public let value: String
}

public enum FeelWords {
    public static func rows(_ feel: SongFeel?) -> [FeelRow] {
        guard let feel else { return [] }
        return [
            feel.beatsAMinute.map { FeelRow(label: said("feel.tempo"), value: said("feel.tempo.value", Int($0))) },
            feel.key.map {
                FeelRow(label: said("feel.key"), value: said("feel.key.value", $0.name, $0.camelot, Int($0.surePercent)))
            },
            feel.energyOutOfTen.map { FeelRow(label: said("feel.energy"), value: said("feel.energy.value", Int($0))) },
        ]
        .compactMap { $0 }
    }
}
