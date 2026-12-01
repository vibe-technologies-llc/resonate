import Foundation
import ResonateNative

public func musicbrainzDumpDate(_ dump: String) -> Date? {
    let parts = dump.split(separator: "-", omittingEmptySubsequences: false)
    guard parts.count == 2, parts[0].count == 8, parts[1].count == 6,
        let day = Int(parts[0]), let time = Int(parts[1]), parts[0].allSatisfy(\.isASCII), parts[1].allSatisfy(\.isASCII)
    else { return nil }
    var components = DateComponents()
    components.year = day / 10_000
    components.month = day / 100 % 100
    components.day = day % 100
    components.hour = time / 10_000
    components.minute = time / 100 % 100
    components.second = time % 100
    let date = MusicbrainzCopyReading.calendar.date(from: components)
    let read = date.map { MusicbrainzCopyReading.calendar.dateComponents([.year, .month, .day, .hour, .minute, .second], from: $0) }
    return read == components ? date : nil
}

public struct MusicbrainzCopyProgress: Equatable {
    public let received: Double
    public let total: Double
    public let sizes: String
    public let percent: String
    public let spoken: String

    init?(_ copy: MusicbrainzCopy, locale: Locale) {
        guard copy.of > 0 else { return nil }
        received = Double(min(copy.received, copy.of))
        total = Double(copy.of)
        sizes = said("musicbrainz.copy.progress", gigabytes(copy.received), gigabytes(copy.of))
        percent = (received / total).formatted(.percent.precision(.fractionLength(0)).locale(locale))
        spoken = [percent, sizes].joined(separator: ", ")
    }
}

public struct MusicbrainzCopyReading: Equatable {
    static let calendar: Calendar = {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC") ?? .gmt
        return calendar
    }()

    public let headline: String
    public let details: [String]
    public let progress: MusicbrainzCopyProgress?
    public let removable: Bool

    public init(_ copy: MusicbrainzCopy?, keeping: Bool, locale: Locale = .current) {
        let dump = copy?.dump
        let receiving = copy?.standing == .receiving
        headline = Self.headline(copy, keeping: keeping)
        details = copy.flatMap { held in dump.map { Self.held(held, dump: $0, locale: locale) } } ?? []
        progress = receiving ? copy.flatMap { MusicbrainzCopyProgress($0, locale: locale) } : nil
        removable = dump != nil || receiving
    }

    public var line: String {
        [headline, progress?.percent].compactMap { $0 }.joined(separator: " · ")
    }

    private static func headline(_ copy: MusicbrainzCopy?, keeping: Bool) -> String {
        let dump = copy?.dump
        if copy?.standing == .receiving { return said("musicbrainz.copy.receiving") }
        if copy?.standing == .noRoom { return said("musicbrainz.copy.no-room") }
        if dump != nil { return said("musicbrainz.copy.held") }
        if !keeping { return said("musicbrainz.copy.off") }
        switch copy?.standing {
        case .waitingForTransfers?: return said("musicbrainz.copy.waiting")
        case .noDeviceHoldsOne?: return said("musicbrainz.copy.none-held")
        default: return said("musicbrainz.copy.looking")
        }
    }

    private static func held(_ copy: MusicbrainzCopy, dump: String, locale: Locale) -> [String] {
        let exported = musicbrainzDumpDate(dump).map { date in
            date.formatted(
                Date.FormatStyle(date: .long, time: .omitted, locale: locale, calendar: calendar, timeZone: calendar.timeZone)
            )
        }
        return [
            said("musicbrainz.copy.export", exported ?? dump),
            said("musicbrainz.copy.size", gigabytes(copy.bytes)),
            amended(copy, locale: locale),
        ]
    }

    private static func amended(_ copy: MusicbrainzCopy, locale: Locale) -> String {
        guard let packet = copy.amendedTo else { return said("musicbrainz.copy.unamended") }
        guard let at = copy.amendedAt, at > 0 else { return said("musicbrainz.copy.amended.undated", String(packet)) }
        let ago = Date(timeIntervalSince1970: TimeInterval(at)).formatted(
            Date.RelativeFormatStyle(presentation: .named, unitsStyle: .wide, locale: locale)
        )
        return said("musicbrainz.copy.amended", String(packet), ago)
    }
}
