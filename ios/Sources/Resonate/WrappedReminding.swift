import Foundation
import Observation
import ResonateLogic
import ResonateNative

@MainActor
@Observable
final class WrappedReminding {
    var offered: WrappedYear?

    @ObservationIgnored private unowned let library: Library
    @ObservationIgnored private let settings = UserDefaults(suiteName: "library-features") ?? .standard
    @ObservationIgnored private var deckShowing: Int64?
    @ObservationIgnored private var reminding = false

    init(library: Library) {
        self.library = library
    }

    func remind(somethingInFront: @escaping @MainActor () -> Bool) async {
        guard !reminding else { return }
        reminding = true
        defer { reminding = false }
        do { try await Task.sleep(for: WrappedReminder.remindedAfter) } catch { return }
        guard let year = await due() else { return }
        while true {
            let quiet = WrappedReminder.quiet(
                foreground: library.features.foreground,
                noticeStanding: library.status != nil,
                somethingInFront: somethingInFront()
            )
            switch WrappedReminder.step(year: year, deckShowing: deckShowing, quiet: quiet) {
            case .wait:
                do { try await Task.sleep(for: WrappedReminder.quietLookedForEvery) } catch { return }
            case .keepUntold:
                WrappedReminder.keep(year, in: settings)
                return
            case .tell:
                WrappedReminder.keep(year, in: settings)
                library.offer(WrappedReminder.ready(year), .openWrapped(year))
                return
            }
        }
    }

    func open(_ year: Int64) {
        Task { [weak self] in
            guard let self else { return }
            do {
                offered = try await library.features.wrapped(of: year)
            } catch {
                library.report(error)
            }
        }
    }

    func deckShown(_ year: Int64) {
        deckShowing = year
    }

    func deckClosed(_ year: Int64) {
        if deckShowing == year { deckShowing = nil }
    }

    private func due() async -> Int64? {
        let reminded = WrappedReminder.reminded(in: settings)
        guard let native = try? await library.player() else { return nil }
        let zone = TimeZone.current
        let identifier = zone.identifier
        let offset = Int32(zone.secondsFromGMT())
        return try? await Work.aside {
            try native.yearToRemindOf(reminded: reminded, timeZone: identifier, utcOffsetSeconds: offset)
        }
    }
}
