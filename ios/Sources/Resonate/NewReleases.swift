import Foundation
import Observation
import ResonateLogic
import ResonateNative

@MainActor
@Observable
final class NewReleasesState {
    private static let chosenKey = "new-releases"

    private(set) var found: [NewReleaseFound] = []
    var chosen: Bool {
        didSet {
            settings.set(chosen, forKey: Self.chosenKey)
            guard chosen != oldValue else { return }
            follow()
        }
    }

    @ObservationIgnored private unowned let library: Library
    @ObservationIgnored private let settings = UserDefaults(suiteName: "library-features") ?? .standard
    @ObservationIgnored private var looking: Task<Void, Never>?
    @ObservationIgnored private var generation = 0

    init(library: Library) {
        self.library = library
        chosen = settings.object(forKey: Self.chosenKey) == nil ? true : settings.bool(forKey: Self.chosenKey)
    }

    private var mayLook: Bool {
        let features = library.features
        return NewReleasesPace.mayLook(chosen: chosen, online: features.online, foreground: features.foreground)
    }

    func begin() {
        Task { [weak self] in
            guard let self, let native = try? await library.player() else { return }
            await read(native)
        }
        follow()
    }

    func follow() {
        guard mayLook else {
            looking?.cancel()
            looking = nil
            generation += 1
            return
        }
        guard looking == nil, library.native != nil else { return }
        generation += 1
        let generation = generation
        looking = Task { [weak self] in await self?.lookNowAndThen(generation) }
    }

    func want(_ release: NewReleaseFound) {
        act { [weak self] native in
            let group = release.group
            let saved = try await Work.aside { try native.wantNewRelease(group: group) }
            await self?.read(native)
            await self?.library.features.rereadWanted()
            self?.library.features.downloads.wantsChanged()
            self?.library.notice(said("wanted.saved", Int(saved)))
        }
    }

    func dismiss(_ release: NewReleaseFound) {
        act { [weak self] native in
            let group = release.group
            _ = try await Work.aside { try native.dismissNewRelease(group: group) }
            await self?.read(native)
        }
    }

    private func lookNowAndThen(_ generation: Int) async {
        defer {
            if self.generation == generation { looking = nil }
        }
        var wait = NewReleasesPace.firstLook
        while !Task.isCancelled {
            do { try await Task.sleep(for: wait) } catch { return }
            wait = NewReleasesPace.lookEvery
            guard mayLook, let native = try? await library.player() else { return }
            await look(native, generation)
        }
    }

    private func look(_ native: MobilePlayer, _ generation: Int) async {
        while !Task.isCancelled, self.generation == generation, mayLook {
            guard let looked = try? await Work.aside({ try native.lookForNewReleases() }),
                NewReleasesPace.goesOn(looked)
            else { break }
        }
        guard let untold = try? await Work.aside({ try native.newReleasesUntold() }) else { return }
        if let told = NewReleasesWords.told(untold) {
            library.notice(told)
            let groups = untold.map(\.group)
            _ = try? await Work.aside { try native.tellOfNewReleases(groups: groups) }
        }
        await read(native)
    }

    private func read(_ native: MobilePlayer) async {
        guard let read = try? await Work.aside({ try native.newReleases() }), read != found else { return }
        found = read
    }

    private func act(_ action: @escaping @MainActor (MobilePlayer) async throws -> Void) {
        Task {
            do {
                let native = try await library.player()
                try await action(native)
            } catch is CancellationError {
            } catch {
                library.report(error)
            }
        }
    }
}
