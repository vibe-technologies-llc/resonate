import Foundation
import ResonateNative

public struct LoopBand: Equatable, Sendable {
    public let from: Double
    public let to: Double?

    public init(from: Double, to: Double?) {
        self.from = from
        self.to = to
    }
}

public enum Looping {
    public static func band(_ looped: LoopedPassage?, durationMs: UInt64) -> LoopBand? {
        guard let looped, durationMs > 0 else { return nil }
        let whole = Double(durationMs)
        let share = { (at: UInt64) in min(max(Double(at) / whole, 0), 1) }
        return LoopBand(from: share(looped.startMs), to: looped.endMs.map(share))
    }

    public static func span(_ looped: LoopedPassage) -> String {
        guard let end = looped.endMs else { return said("player.loop.span.open", clock(looped.startMs)) }
        return said("player.loop.span", clock(looped.startMs), clock(end))
    }

    public static func reading(_ looped: LoopedPassage) -> String {
        guard let end = looped.endMs else { return said("player.loop.reading.open", clock(looped.startMs)) }
        return said("player.loop.reading", clock(looped.startMs), clock(end))
    }

    public static func named(_ bookmark: Bookmark) -> String {
        guard let name = bookmark.name else { return clock(bookmark.atMs) }
        return said("player.bookmark.named", clock(bookmark.atMs), name)
    }

    public static func nameKept(_ typed: String) -> String? {
        let trimmed = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }
}
