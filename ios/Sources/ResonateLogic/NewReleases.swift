import Foundation
import ResonateNative

public enum NewReleasesPace {
    public static let firstLook: Duration = .seconds(120)
    public static let lookEvery: Duration = .seconds(3600)

    public static func mayLook(chosen: Bool, online: Bool, foreground: Bool) -> Bool {
        chosen && online && foreground
    }

    public static func goesOn(_ looked: NewReleasesLooked) -> Bool {
        looked.stopped == nil
    }
}

public enum NewReleasesWords {
    public static func line(_ release: NewReleaseFound) -> String {
        [release.artist, release.kind, release.released].filter { !$0.isEmpty }.joined(separator: " · ")
    }

    public static func told(_ untold: [NewReleaseFound]) -> String? {
        switch untold.count {
        case 0: nil
        case 1: said("new-releases.told.one", untold[0].artist, untold[0].title)
        default: said("new-releases.told", untold.count)
        }
    }

    public static func want(_ release: NewReleaseFound) -> String {
        said("new-releases.want", release.title)
    }

    public static func dismiss(_ release: NewReleaseFound) -> String {
        said("new-releases.dismiss", release.title)
    }
}
