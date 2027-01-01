import Foundation
import ResonateNative

public enum RadioShelf: String, CaseIterable, Identifiable, Sendable {
    case live
    case stations
    case shows

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .live: said("radio.live")
        case .stations: said("radio.stations")
        case .shows: said("radio.shows")
        }
    }

    public func stations(of radio: RadioShelves) -> [Station] {
        switch self {
        case .live: radio.live
        case .stations: radio.stations
        case .shows: radio.shows
        }
    }
}

extension RadioShelves {
    public var isEmpty: Bool { live.isEmpty && stations.isEmpty && shows.isEmpty }

    public var filled: [RadioShelf] { RadioShelf.allCases.filter { !$0.stations(of: self).isEmpty } }
}

public struct ReadFrom<Value: Equatable & Sendable>: Equatable, Sendable {
    public enum Standing: Equatable, Sendable {
        case reading
        case read(Value)
        case unreached(String)
    }

    public private(set) var of = ""
    public private(set) var standing = Standing.reading
    private var latest = 0

    public init() {}

    public var value: Value? {
        if case .read(let value) = standing { value } else { nil }
    }

    public mutating func ask(_ name: String) -> Int {
        latest += 1
        if of != name || value == nil { standing = .reading }
        of = name
        return latest
    }

    public mutating func land(_ value: Value, to request: Int) {
        guard request == latest else { return }
        standing = .read(value)
    }

    public mutating func fail(_ sentence: String, to request: Int) {
        guard request == latest, value == nil else { return }
        standing = .unreached(sentence)
    }
}

extension StationPage {
    public var onAir: Bool { kind != .ofSongs }

    public var playable: Bool { !songs.isEmpty }

    public var summary: String {
        switch kind {
        case .live: said("radio.live")
        case .show: said("radio.show")
        case .ofSongs: said("radio.station")
        }
    }
}
