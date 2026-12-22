import Observation
import ResonateNative

public enum SyncControls {
    public static func of(_ stored: String?) -> SyncControl {
        switch stored {
        case "transport": .transport
        case "nothing": .nothing
        default: .everything
        }
    }

    public static func spelt(_ control: SyncControl) -> String {
        switch control {
        case .everything: "everything"
        case .transport: "transport"
        case .nothing: "nothing"
        }
    }
}

public struct SessionAsked: Sendable {
    private var asked = false

    public init() {}

    public mutating func ask() {
        asked = true
    }

    public mutating func owed(by snapshot: Snapshot) -> Bool {
        guard snapshot.anyZoneSounds else {
            asked = false
            return false
        }
        defer { asked = true }
        return !asked
    }
}

public enum DrivenRows {
    public static let wholeVolume: UInt16 = 1000
    private static let volumeStep = 100.0

    public static func row(_ offset: Int, firstRow: UInt32) -> UInt32 {
        UInt32(clamping: UInt64(firstRow) + UInt64(clamping: offset))
    }

    public static func moveUp(_ row: UInt32) -> RemoteControl? {
        row == 0 ? nil : .move(from: row, to: row - 1)
    }

    public static func moveDown(_ row: UInt32, queueLength: UInt32) -> RemoteControl? {
        row < queueLength && queueLength - row > 1 ? .move(from: row, to: row + 1) : nil
    }

    public static func seek(to seconds: Double, lengthMillis: UInt64) -> RemoteControl {
        let asked = UInt64((max(seconds, 0) * 1000).rounded())
        return .seek(millis: min(asked, lengthMillis))
    }

    public static func volume(_ permille: Double) -> RemoteControl {
        .volume(permille: UInt16(min(max(permille, 0), Double(wholeVolume)).rounded()))
    }

    public static func louder(_ permille: UInt16) -> RemoteControl {
        volume(Double(permille) + volumeStep)
    }

    public static func quieter(_ permille: UInt16) -> RemoteControl {
        volume(Double(permille) - volumeStep)
    }
}

public struct DrivenQueue: Equatable, Sendable {
    public let heard: Range<Int>
    public let playing: Int?
    public let ahead: Range<Int>

    public init(mirrored: Int, firstRow: UInt32, playingRow: UInt32?) {
        guard let playingRow else {
            heard = 0..<0
            playing = nil
            ahead = 0..<mirrored
            return
        }

        let before = playingRow >= firstRow ? min(Int(playingRow - firstRow), mirrored) : 0
        let holdsThePlaying = playingRow >= firstRow && before < mirrored

        heard = 0..<before
        playing = holdsThePlaying ? before : nil
        ahead = (holdsThePlaying ? before + 1 : before)..<mirrored
    }
}

public struct HeldSongs: Equatable, Sendable {
    private struct Name: Hashable, Sendable {
        let title: String
        let artist: String

        init(title: String, artist: String) {
            self.title = title.lowercased()
            self.artist = artist.lowercased()
        }
    }

    private var tracks: [Name: Track] = [:]

    public init() {}

    public init(_ rows: [RemoteSong], among held: [Track]) {
        let wanted = Set(rows.map { Name(title: $0.title, artist: $0.artist) })
        for track in held {
            let name = Name(title: track.shownTitle, artist: track.artist)
            if wanted.contains(name), tracks[name] == nil { tracks[name] = track }
        }
    }

    public func track(for song: RemoteSong) -> Track? {
        tracks[Name(title: song.title, artist: song.artist)]
    }
}

public extension RemoteDevice {
    var controllable: Bool {
        standing == .mirrored
    }
}

public struct DrivenRead: Equatable, Sendable {
    public let still: RemoteDevice
    public let places: [UInt32: UInt64]

    public init(_ read: RemoteDevice) {
        var still = read
        for at in still.zones.indices { still.zones[at].positionMillis = 0 }
        self.still = still
        places = Dictionary(read.zones.map { ($0.zone, $0.positionMillis) }, uniquingKeysWith: { kept, _ in kept })
    }
}

@MainActor
@Observable
public final class DrivenPlaces {
    public private(set) var millis: [UInt32: UInt64] = [:]

    public init() {}

    public func take(_ read: [UInt32: UInt64]) {
        if millis != read { millis = read }
    }

    public func expect(_ zone: UInt32, at position: UInt64) {
        millis[zone] = position
    }

    public func of(_ zone: UInt32) -> UInt64 {
        millis[zone] ?? 0
    }
}
