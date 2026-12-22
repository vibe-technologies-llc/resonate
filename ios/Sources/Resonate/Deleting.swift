import ResonateLogic
import ResonateNative
import SwiftUI

enum DeletionFailure: LocalizedError {
    case filesKept(Int)
    case copiesUnconfirmed(Int)

    var errorDescription: String? {
        switch self {
        case .filesKept(let count):
            said("deleting.files-kept", count)
        case .copiesUnconfirmed(let count):
            said("deleting.copies-unconfirmed", count)
        }
    }
}

struct SongsToDelete: Identifiable {
    let id = UUID()
    let tracks: [Track]
    var everywhere = false

    var title: String {
        tracks.count == 1 ? said("deleting.song.title", tracks[0].shownTitle) : said("deleting.songs.title", tracks.count)
    }

    func message(syncing: Bool) -> String {
        switch (everywhere, syncing) {
        case (false, _): said("deleting.songs.message", tracks.count)
        case (true, true): said("deleting.everywhere.message", tracks.count)
        case (true, false): said("deleting.everywhere.later.message", tracks.count)
        }
    }
}

extension Library {
    func deleteSongs(_ tracks: [Track], everywhere: Bool = false) {
        let folders = folders
        let doomed = tracks.map { DoomedFile(id: $0.id, uri: $0.uri) }
        Task { [weak self] in
            guard let self, let native = try? await player() else { return }
            let gone = (try? await Work.aside { doomed.filter { folders.deleteSong($0.uri) }.map(\.id) }) ?? []
            let told: SongsForgotten
            do {
                told = try await Work.aside {
                    everywhere ? try native.forgetSongsDeletedEverywhere(ids: gone) : try native.forgetDeletedSongs(ids: gone)
                }
            } catch {
                report(error)
                return
            }
            await songsLeft(told)
            if gone.count < doomed.count {
                report(DeletionFailure.filesKept(doomed.count - gone.count))
            } else {
                notice(tracks.count == 1 ? said("deleting.song.deleted", tracks[0].shownTitle) : said("deleting.songs.deleted", tracks.count))
            }
        }
    }

    func takeDeletionsFromOtherDevices(_ told: [Track]) async {
        guard !told.isEmpty, let native = try? await player() else { return }
        let folders = folders
        let doomed = told.filter(features.songDeletable).map { DoomedFile(id: $0.id, uri: $0.uri) }
        let gone = (try? await Work.aside { doomed.filter { folders.deleteSong($0.uri) }.map(\.id) }) ?? []
        guard !gone.isEmpty else { return }
        do {
            let forgotten = try await Work.aside { try native.forgetDeletedSongs(ids: gone) }
            await songsLeft(forgotten)
        } catch {
            report(error)
        }
    }

    func deleteIdenticalCopies(_ sets: [IdenticalSongs]) async {
        guard let native = try? await player() else { return }
        let folders = folders
        var folded: UInt32 = 0
        var leftTheQueue: UInt32 = 0
        var stuck = 0
        var unconfirmed = 0
        var unfolded: (any Swift.Error)?

        for set in sets {
            let keptUri = set.kept.uri
            let named = set.copies.map { DoomedFile(id: $0.id, uri: $0.uri) }
            let removed = (try? await Work.aside {
                var tally = RemovedCopies()
                for copy in named {
                    guard folders.provenApart(copy.uri, keptUri),
                        native.confirmIdenticalCopy(kept: keptUri, copy: copy.uri)
                    else {
                        tally.unconfirmed += 1
                        continue
                    }
                    if folders.deleteSong(copy.uri) { tally.gone.append(copy.id) } else { tally.stuck += 1 }
                }
                return tally
            }) ?? RemovedCopies(stuck: named.count)
            let gone = removed.gone
            stuck += removed.stuck
            unconfirmed += removed.unconfirmed
            guard !gone.isEmpty else { continue }
            let kept = set.kept.id
            do {
                let told = try await Work.aside { try native.foldIdenticalSongs(kept: kept, copies: gone) }
                folded += told.forgotten
                leftTheQueue += told.leftTheQueue
            } catch {
                unfolded = unfolded ?? error
            }
        }
        await songsLeft(SongsForgotten(forgotten: folded, leftTheQueue: leftTheQueue))
        let stayed = [
            stuck > 0 ? explained(DeletionFailure.filesKept(stuck)) : nil,
            unconfirmed > 0 ? explained(DeletionFailure.copiesUnconfirmed(unconfirmed)) : nil,
        ].compactMap { $0 }.joined(separator: "; ")
        if let unfolded, !stayed.isEmpty {
            report(unfolded, after: stayed)
        } else if let unfolded {
            report(unfolded)
        } else if !stayed.isEmpty {
            fail(stayed)
        } else if folded > 0 {
            notice(said("deleting.identical.deleted", Int(folded)))
        }
    }

    private func songsLeft(_ told: SongsForgotten) async {
        if told.leftTheQueue > 0 { await rereadQueue() }
        guard told.forgotten > 0 else { return }
        await refresh()
        await features.reloadOpenPlaylist()
        features.loadPlaylists()
    }
}

private struct DoomedFile: Sendable {
    let id: UInt64
    let uri: String
}

private struct RemovedCopies: Sendable {
    var gone: [UInt64] = []
    var stuck = 0
    var unconfirmed = 0
}

struct DeleteSongsConfirmation: ViewModifier {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    let insidePlayer: Bool

    func body(content: Content) -> some View {
        let asked = navigation.deleting
        content.confirmationDialog(
            asked?.title ?? "",
            isPresented: Binding(
                get: { asked != nil && navigation.nowPlaying == insidePlayer },
                set: { if !$0 { navigation.deleting = nil } }
            ),
            titleVisibility: .visible,
            presenting: asked
        ) { asked in
            Button(said("deleting.songs.confirm", asked.tracks.count), role: .destructive) {
                library.deleteSongs(asked.tracks, everywhere: asked.everywhere)
            }
        } message: { asked in
            Text(asked.message(syncing: library.features.syncsWithOtherDevices))
        }
    }
}

struct IdenticalSongsView: View {
    @Environment(Library.self) private var library
    @State private var found: [IdenticalSongs]?
    @State private var failure: String?
    @State private var chosen: [UInt64: UInt64] = [:]
    @State private var confirming = false
    @State private var deleting = false
    @State private var asked = 0

    var body: some View {
        let sets = kept
        let copies = sets.reduce(0) { $0 + $1.copies.count }
        ThemedList {
            if let failure {
                ReadFailure(text: failure) { asked += 1 }
            } else if let found {
                if found.isEmpty {
                    ContentUnavailableView(
                        "identical.none",
                        systemImage: "checkmark.circle",
                        description: Text("identical.none.detail")
                    )
                    .listRowSeparator(.hidden)
                }
                ForEach(found, id: \.kept.id) { set in
                    Section {
                        ForEach(members(of: set), id: \.id) { track in
                            IdenticalCopyRow(track: track, kept: keptId(of: set) == track.id) {
                                chosen[set.kept.id] = track.id
                            }
                        }
                    } footer: {
                        Text("identical.footer")
                    }
                }
            } else {
                HStack(spacing: 12) {
                    ProgressView().accessibilityHidden(true)
                    Text("identical.comparing").foregroundStyle(Color.quiet)
                }
            }
        }
        .navigationTitle("tools.identical")
        .toolbar {
            if copies > 0 {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("identical.delete-copies", role: .destructive) { confirming = true }
                        .disabled(deleting)
                }
            }
        }
        .confirmationDialog(
            said("identical.delete.title", copies),
            isPresented: $confirming,
            titleVisibility: .visible
        ) {
            Button(said("identical.delete.confirm", copies), role: .destructive) { delete(sets) }
        } message: {
            Text("identical.delete.message")
        }
        .task(id: asked) { await find() }
    }

    private var kept: [IdenticalSongs] {
        (found ?? []).map { set in
            let members = members(of: set)
            let keeping = keptId(of: set)
            return IdenticalSongs(
                kept: members.first { $0.id == keeping } ?? set.kept,
                copies: members.filter { $0.id != keeping }
            )
        }
    }

    private func members(of set: IdenticalSongs) -> [Track] {
        [set.kept] + set.copies
    }

    private func keptId(of set: IdenticalSongs) -> UInt64 {
        chosen[set.kept.id] ?? set.kept.id
    }

    private func find() async {
        guard let native = try? await library.player() else { return }
        do {
            found = try await Work.aside { try native.identicalSongs() }
            failure = nil
            chosen = [:]
        } catch {
            failure = explained(error)
        }
    }

    private func delete(_ sets: [IdenticalSongs]) {
        deleting = true
        Task {
            await library.deleteIdenticalCopies(sets)
            deleting = false
            asked += 1
        }
    }
}

private struct IdenticalCopyRow: View {
    @Environment(Library.self) private var library
    @ScaledMetric(relativeTo: .body) private var artworkEdge: CGFloat = 44
    let track: Track
    let kept: Bool
    let keep: () -> Void

    var body: some View {
        Button(action: keep) {
            HStack(spacing: 12) {
                ArtworkView(track: track, corner: 6)
                    .frame(width: artworkEdge, height: artworkEdge)
                VStack(alignment: .leading, spacing: 2) {
                    Text(track.shownTitle).titleLines()
                    Text(place).font(.subheadline).foregroundStyle(Color.quiet).titleLines(2)
                }
                Spacer(minLength: 0)
                Image(systemName: kept ? "checkmark.circle.fill" : "trash")
                    .foregroundStyle(kept ? Color.worn : Color.secondary)
                    .accessibilityHidden(true)
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityValue(said(kept ? "identical.copy.kept" : "identical.copy.deleted"))
        .accessibilityHint(kept ? "" : said("identical.copy.keep.hint"))
    }

    private var place: String {
        let root = Folders.root(of: track.uri)
        let folder = library.folderList.first { $0.id == root }
        let named = [folder?.name, track.name].compactMap { $0 }.joined(separator: " › ")
        return folder?.writable == false ? said("identical.copy.read-only", named) : named
    }
}
