import Foundation

public enum WrappedReminder {
    static let remindedKey = "wrapped-reminded"

    public static let remindedAfter: Duration = .seconds(5)
    public static let quietLookedForEvery: Duration = .seconds(1)

    public enum Step: Equatable, Sendable {
        case wait
        case keepUntold
        case tell
    }

    public static func reminded(in settings: UserDefaults) -> Int64? {
        (settings.object(forKey: remindedKey) as? Int).map(Int64.init)
    }

    public static func keep(_ year: Int64, in settings: UserDefaults) {
        settings.set(Int(year), forKey: remindedKey)
    }

    public static func quiet(foreground: Bool, noticeStanding: Bool, somethingInFront: Bool) -> Bool {
        foreground && !noticeStanding && !somethingInFront
    }

    public static func step(year: Int64, deckShowing: Int64?, quiet: Bool) -> Step {
        if deckShowing == year { return .keepUntold }
        if deckShowing != nil || !quiet { return .wait }
        return .tell
    }

    public static func ready(_ year: Int64) -> String {
        said("wrapped.reminder.ready", String(year))
    }
}
