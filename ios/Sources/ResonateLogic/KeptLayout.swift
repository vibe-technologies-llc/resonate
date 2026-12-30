import Foundation

public enum KeptLayout {
    public static let key = "organise-pattern"
    public static let bracketsAsLettersKey = "organise-layout"

    public static func read(_ settings: UserDefaults, upgrade: (String) -> String) -> String? {
        settings.string(forKey: key) ?? settings.string(forKey: bracketsAsLettersKey).map(upgrade)
    }

    public static func keep(_ layout: String, in settings: UserDefaults) {
        settings.set(layout, forKey: key)
        settings.removeObject(forKey: bracketsAsLettersKey)
    }
}
