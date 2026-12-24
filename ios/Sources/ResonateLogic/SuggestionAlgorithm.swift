import Foundation
import ResonateNative

extension SuggestedBy {
    static let chosenKey = "suggestion-algorithm"

    public static let every: [SuggestedBy] = [.resonate, .tidal, .youtubeMusic]

    var spelt: String {
        switch self {
        case .resonate: "resonate"
        case .tidal: "tidal"
        case .youtubeMusic: "youtube-music"
        }
    }

    public var title: String {
        switch self {
        case .resonate: "Resonate"
        case .tidal: "TIDAL"
        case .youtubeMusic: "YouTube Music"
        }
    }

    public var explanation: String {
        switch self {
        case .resonate: said("explore.algorithm.resonate")
        case .tidal: said("explore.algorithm.tidal")
        case .youtubeMusic: said("explore.algorithm.youtube-music")
        }
    }

    public static func kept(in settings: UserDefaults) -> SuggestedBy {
        let spelt = settings.string(forKey: chosenKey)
        return every.first { $0.spelt == spelt } ?? .resonate
    }

    public func keep(in settings: UserDefaults) {
        settings.set(spelt, forKey: Self.chosenKey)
    }
}
