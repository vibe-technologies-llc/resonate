import Foundation
import OSLog
import ResonateLogic
import ResonateNative
import SwiftUI

struct OpenedPlayer: Sendable {
    let player: MobilePlayer
    let scene: LabScene?
}

enum LabStage {
    private static let log = Logger(subsystem: "org.resonate.ios", category: "lab")

    static var launched: LabLaunch {
        #if DEBUG
            return LabLaunch(arguments: ProcessInfo.processInfo.arguments, scenes: labScenes)
        #else
            return .ordinary
        #endif
    }

    static func opened(_ launch: LabLaunch, folder: String, documents: Folders) throws -> OpenedPlayer {
        if let staged = staged(launch) { return staged }
        return OpenedPlayer(player: try MobilePlayer(folder: folder, documents: documents), scene: nil)
    }

    private static func staged(_ launch: LabLaunch) -> OpenedPlayer? {
        switch launch {
        case .ordinary:
            return nil
        case .unnamed:
            log.error("-lab names no scene, so the library opens as it is")
            return nil
        case .noScenesBuilt(let asked):
            log.error("-lab \(asked, privacy: .public) asks for a scene, but the native library was built without the lab's; build it with build-native.py --lab")
            return nil
        case .unknown(let asked, let offered):
            log.error("-lab \(asked, privacy: .public) names no scene; the scenes are \(offered.joined(separator: ", "), privacy: .public)")
            return nil
        case .staged(let scene):
            do {
                let folder = try LabLaunch.freshFolder(for: scene, under: FileManager.default.temporaryDirectory)
                let player = try MobilePlayer.staged(scene: scene.name, folder: folder.path)
                log.notice("staged the lab scene \(scene.name, privacy: .public) in \(folder.path, privacy: .public)")
                return OpenedPlayer(player: player, scene: scene)
            } catch {
                log.error("the lab scene \(scene.name, privacy: .public) could not be staged, so the library opens as it is: \(String(describing: error), privacy: .public)")
                return nil
            }
        }
    }
}

extension LabStage {
    static let look: LabLook = {
        #if DEBUG
            guard ProcessInfo.processInfo.arguments.contains(LabLaunch.argument) else { return .plain }
            return LabLook(arguments: ProcessInfo.processInfo.arguments)
        #else
            return .plain
        #endif
    }()

    static let staging: Bool = {
        #if DEBUG
            return launched.scene != nil
        #else
            return false
        #endif
    }()

    static var playerMode: PlayerMode? {
        guard case .player(let pane) = look.page else { return nil }
        return switch pane {
        case .cover: nil
        case .lyrics: .lyrics
        case .queue: .queue
        }
    }
}

extension LabStage {
    private static let selected = 3

    @MainActor
    static func show(in library: Library, asks: LibraryAsks, selected chosen: SelectedSongs) async {
        #if DEBUG
            guard staging, await library.wholeCatalog() else { return }
            if look.searching { asks.searching = true }
            if look.filtered {
                var filter = library.filter
                filter.unplayed = true
                library.setFilter(filter)
            }
            guard look.selecting else { return }
            chosen.begin()
            for track in library.tracks.prefix(selected) { chosen.toggle(track.id) }
        #endif
    }
}

struct LabOpener: View {
    var body: some View {
        #if DEBUG
            if LabStage.staging { LabOpening() }
        #endif
    }
}

#if DEBUG
    private struct LabOpening: View {
        private static let hearted = 12
        private static let settles: Duration = .milliseconds(1200)
        private static let textSizes: [String: UIContentSizeCategory] = [
            "small": .small,
            "large": .large,
            "xxxl": .extraExtraExtraLarge,
            "ax1": .accessibilityMedium,
            "ax2": .accessibilityLarge,
            "ax3": .accessibilityExtraLarge,
            "ax5": .accessibilityExtraExtraExtraLarge,
        ]

        @Environment(Library.self) private var library
        @Environment(Navigation.self) private var navigation
        @Environment(Welcoming.self) private var welcoming

        var body: some View {
            Color.clear
                .accessibilityHidden(true)
                .task { await open(LabStage.look) }
        }

        private func open(_ look: LabLook) async {
            dress(look)
            guard let native = try? await library.player(), await library.wholeCatalog() else { return }
            if LabStage.look.hearted, library.staged != nil { library.setFavourites(Array(library.allTracks.prefix(Self.hearted)), true) }
            if let page = look.page { show(page, in: native) }
            if let searched = look.searched {
                library.tabSearch.text = searched
                library.librarySearch.text = searched
            }
            guard look.scrolled > 0 else { return }
            try? await Task.sleep(for: Self.settles)
            scroll(to: look.scrolled)
        }

        private func dress(_ look: LabLook) {
            for window in windows {
                switch look.scheme {
                case .light: window.overrideUserInterfaceStyle = .light
                case .dark: window.overrideUserInterfaceStyle = .dark
                case nil: break
                }
                if let size = look.textSize.flatMap({ Self.textSizes[$0] }) {
                    window.traitOverrides.preferredContentSizeCategory = size
                }
            }
        }

        private func show(_ page: LabPage, in native: MobilePlayer) {
            let playing = library.playingTrack ?? library.allTracks.first
            switch page {
            case .tab(let tab): navigation.tab = tab
            case .shelf(let shelf):
                navigation.tab = .library
                navigation.libraryShelf = shelf
            case .page(let destination): push(destination)
            case .playingAlbum: if let album = playing?.albumPage { push(album) }
            case .playingArtist: if let playing { push(.artist(playing.artist)) }
            case .playingDetails: if let playing { push(.inspector(playing)) }
            case .firstPlaylist: if let first = try? native.playlists().first { push(.playlist(first.id)) }
            case .firstMix:
                Task {
                    if let mix = await OfferedMixes.read(in: library)?.home.first { push(.mix(mix.id)) }
                }
            case .player: navigation.nowPlaying = true
            case .welcome: welcoming.open()
            }
        }

        private func push(_ destination: Destination) {
            navigation.tab = destination.belongsToSettings ? .settings : .library
            navigation.open(destination)
        }

        private var windows: [UIWindow] {
            UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.flatMap(\.windows)
        }

        private func scroll(to offset: Double) {
            var front = windows.first(where: \.isKeyWindow)?.rootViewController
            while let presented = front?.presentedViewController { front = presented }
            guard let view = front?.view, let scroller = tallest(in: view) else { return }
            let insets = scroller.adjustedContentInset
            let lowest = scroller.contentSize.height + insets.bottom - scroller.bounds.height
            scroller.setContentOffset(CGPoint(x: 0, y: min(offset - insets.top, lowest)), animated: false)
        }

        private func tallest(in view: UIView) -> UIScrollView? {
            var found: [UIScrollView] = []
            var waiting = [view]
            while let next = waiting.popLast() {
                if let scroller = next as? UIScrollView, scroller.window != nil, !scroller.isHidden,
                    scroller.contentSize.height > scroller.bounds.height
                {
                    found.append(scroller)
                }
                waiting.append(contentsOf: next.subviews)
            }
            return found.max { $0.contentSize.height < $1.contentSize.height }
        }
    }
#endif
