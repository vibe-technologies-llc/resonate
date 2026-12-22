import ResonateLogic
import ResonateNative
import SwiftUI

struct DrivenDevicePage: View {
    @Environment(Library.self) private var library
    let id: String

    var body: some View {
        let status = library.features.syncSummary
        if let device = status?.devices.first(where: { $0.id == id }) {
            DrivenDeviceView(device: device)
        } else if status == nil {
            ProgressView("driven.finding")
        } else {
            ContentUnavailableView(
                "driven.unpaired",
                systemImage: "iphone.slash",
                description: Text("driven.unpaired.detail")
            )
        }
    }
}

private struct Following: Hashable {
    let device: String
    let shown: Bool
}

private struct Pictured: Equatable {
    let epoch: Int
    let rows: [RemoteSong]
}

struct DrivenDeviceView: View {
    @Environment(Library.self) private var library
    @Environment(\.scenePhase) private var phase
    let device: SyncedDevice
    @State private var shown: RemoteDevice?
    @State private var chosen: UInt32?
    @State private var held = HeldSongs()
    @State private var places = DrivenPlaces()

    private static let readEvery: Duration = .milliseconds(500)

    var body: some View {
        let controllable = shown?.controllable ?? false
        ThemedList {
            switch shown?.standing {
            case nil, .waiting:
                note(said("driven.asking", device.name))
            case .refused:
                note(said("driven.refused", device.name))
            case .mirrored, .expired:
                if !controllable { note(said("driven.expired", device.name)) }
                if let zones = shown?.zones, zones.count > 1 {
                    DrivenZones(zones: zones, shown: zone?.zone) { chosen = $0 }
                }
                if let zone {
                    playing(zone).disabled(!controllable)
                    queue(zone).disabled(!controllable)
                }
            }
        }
        .navigationTitle(device.name)
        .navigationBarTitleDisplayMode(.inline)
        .task(id: Following(device: device.id, shown: phase != .background)) {
            guard phase != .background else { return }
            await follow()
        }
        .task(id: Pictured(epoch: library.catalogEpoch, rows: zone?.rows ?? [])) {
            let rows = zone?.rows ?? []
            let tracks = library.allTracks
            let found = try? await Work.aside { HeldSongs(rows, among: tracks) }
            if let found, !Task.isCancelled { held = found }
        }
    }

    private var zone: RemoteZoneState? {
        shown?.zones.first { $0.zone == chosen } ?? shown?.zones.first
    }

    private func note(_ text: String) -> some View {
        Text(text).font(.subheadline).foregroundStyle(Color.quiet)
    }

    private func playing(_ zone: RemoteZoneState) -> some View {
        let parts = DrivenQueue(mirrored: zone.rows.count, firstRow: zone.firstRow, playingRow: zone.playingRow)
        let song = parts.playing.map { zone.rows[$0] }
        return VStack(spacing: 20) {
            DrivenTitles(song: song, track: song.flatMap(held.track))
            if let length = zone.lengthMillis, length > 0 {
                DrivenSeek(zone: zone.zone, places: places, lengthMillis: length) { press(zone, $0) }
            }
            DrivenTransport(sounding: zone.playing == .playing) { press(zone, $0) }
            DrivenVolume(permille: zone.volumePermille) { press(zone, $0) }
        }
        .padding(.bottom, 8)
    }

    @ViewBuilder
    private func queue(_ zone: RemoteZoneState) -> some View {
        let parts = DrivenQueue(mirrored: zone.rows.count, firstRow: zone.firstRow, playingRow: zone.playingRow)
        if zone.queueLength > 0 {
            HStack(alignment: .firstTextBaseline) {
                SectionTitle(title: said("player.queue.up-next"))
                Text(said("driven.queue", Int(zone.queueLength))).figure()
            }
            .sectionTitleRow()
            if parts.ahead.isEmpty {
                Text("player.queue.nothing-more").secondaryInk()
            } else {
                rows(zone, parts.ahead)
            }
            if !parts.heard.isEmpty {
                SectionTitle(title: said("player.queue.history")).sectionTitleRow()
                rows(zone, parts.heard)
            }
        }
    }

    private func rows(_ zone: RemoteZoneState, _ range: Range<Int>) -> some View {
        ForEach(range, id: \.self) { offset in
            let song = zone.rows[offset]
            let row = DrivenRows.row(offset, firstRow: zone.firstRow)
            let up = DrivenRows.moveUp(row)
            let down = DrivenRows.moveDown(row, queueLength: zone.queueLength)
            Button {
                press(zone, .jump(row: row))
            } label: {
                DrivenQueueRow(song: song, track: held.track(for: song))
            }
            .buttonStyle(.plain)
            .songRowInsets()
            .swipeActions(edge: .trailing) {
                Button("driven.queue.remove", systemImage: "minus.circle", role: .destructive) {
                    press(zone, .remove(row: row))
                }
                .tint(.red)
            }
            .contextMenu {
                Section {
                    if let up {
                        Button("driven.queue.move-up", systemImage: "arrow.up") { press(zone, up) }
                    }
                    if let down {
                        Button("driven.queue.move-down", systemImage: "arrow.down") { press(zone, down) }
                    }
                }
                Section {
                    Button("driven.queue.remove", systemImage: "minus.circle", role: .destructive) {
                        press(zone, .remove(row: row))
                    }
                }
            }
            .accessibilityAction(named: "driven.queue.remove") { press(zone, .remove(row: row)) }
        }
    }

    private func follow() async {
        defer {
            let id = device.id
            Task {
                guard let native = try? await library.player() else { return }
                try? await Work.aside { native.syncUnwatch(device: id) }
            }
        }
        while !Task.isCancelled {
            if let native = try? await library.player() {
                let id = device.id
                if let read = try? await Work.aside({ DrivenRead(try native.syncWatch(device: id)) }) {
                    places.take(read.places)
                    if read.still != shown { shown = read.still }
                    if chosen == nil {
                        chosen = read.still.zones.first { $0.playing == .playing }?.zone ?? read.still.zones.first?.zone
                    }
                }
            }
            try? await Task.sleep(for: Self.readEvery)
        }
    }

    private func press(_ zone: RemoteZoneState, _ remote: RemoteControl) {
        guard shown?.controllable == true else { return }
        expect(remote, of: zone.zone)

        let id = device.id
        let number = zone.zone
        let drawn = zone.queueRevision
        Task {
            do {
                let native = try await library.player()
                let answer = try await Work.aside { try native.syncControl(device: id, zone: number, control: remote, queueRevision: drawn) }
                if let refused = Self.refusal(answer) { library.notice(refused) }
            } catch {
                library.report(error)
            }
        }
    }

    private func expect(_ remote: RemoteControl, of zone: UInt32) {
        switch remote {
        case .seek(let millis):
            places.expect(zone, at: millis)
        case .volume(let permille):
            guard let at = shown?.zones.firstIndex(where: { $0.zone == zone }) else { return }
            shown?.zones[at].volumePermille = permille
        default:
            break
        }
    }

    static func clock(_ millis: UInt64) -> String {
        let seconds = millis / 1000
        let (hours, minutes, rest) = (seconds / 3600, seconds / 60 % 60, seconds % 60)
        let two = { (figure: UInt64) in figure < 10 ? "0\(figure)" : "\(figure)" }
        return hours > 0 ? "\(hours):\(two(minutes)):\(two(rest))" : "\(minutes):\(two(rest))"
    }

    static func refusal(_ answer: RemoteAnswer) -> String? {
        switch answer {
        case .done: nil
        case .untrusted: said("driven.refusal.untrusted")
        case .uncontrollable: said("driven.refusal.uncontrollable")
        case .noSuchZone: said("driven.refusal.no-such-zone")
        case .noSuchRow: said("driven.refusal.no-such-row")
        case .failed: said("driven.refusal.failed")
        case .unanswered: said("driven.refusal.unanswered")
        }
    }
}

private struct DrivenZones: View {
    let zones: [RemoteZoneState]
    let shown: UInt32?
    let choose: (UInt32) -> Void

    var body: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 8) {
                ForEach(zones, id: \.zone) { zone in
                    Button {
                        choose(zone.zone)
                    } label: {
                        ShelfChip(
                            title: zone.name,
                            symbol: zone.playing == .playing ? "speaker.wave.2.fill" : "hifispeaker",
                            lit: zone.zone == shown
                        )
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(zone.zone == shown ? .isSelected : [])
                }
            }
        }
        .scrollIndicators(.hidden)
        .tint(Color.worn)
    }
}

private struct DrivenTitles: View {
    @ScaledMetric(relativeTo: .title2) private var cover: CGFloat = 96
    let song: RemoteSong?
    let track: Track?

    var body: some View {
        HStack(spacing: 16) {
            ArtworkView(track: track, corner: Measure.coverCorner)
                .id(track?.pictureKey)
                .frame(width: cover, height: cover)
            VStack(alignment: .leading, spacing: 4) {
                Text(song?.title ?? said("driven.nothing-playing"))
                    .font(.title2.weight(.heavy))
                    .tracking(-0.4)
                    .titleLines(2)
                if let artist = song?.artist, !artist.isEmpty {
                    Text(artist).font(.body).secondaryInk().titleLines()
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .accessibilityElement(children: .combine)
    }
}

private struct DrivenTransport: View {
    @ScaledMetric(relativeTo: .largeTitle) private var edge: CGFloat = 76
    let sounding: Bool
    let press: (RemoteControl) -> Void

    var body: some View {
        HStack(spacing: 0) {
            skip(said("driven.previous"), "backward.fill", .previous)
            Button { press(.toggle) } label: {
                Image(systemName: sounding ? "pause.fill" : "play.fill")
                    .font(.largeTitle.weight(.semibold))
                    .frame(width: edge, height: edge)
            }
            .modifier(CentreOfTheTransport(shown: true))
            .accessibilityLabel(said(sounding ? "common.pause" : "common.play"))
            skip(said("driven.next"), "forward.fill", .next)
        }
        .buttonStyle(.plain)
        .environment(\.layoutDirection, .leftToRight)
    }

    private func skip(_ title: String, _ symbol: String, _ control: RemoteControl) -> some View {
        Button { press(control) } label: {
            Label(title, systemImage: symbol).labelStyle(.iconOnly).touchTarget()
        }
        .font(.title)
        .frame(maxWidth: .infinity)
    }
}

private struct DrivenVolume: View {
    let permille: UInt16
    let press: (RemoteControl) -> Void
    @State private var editing: Double?

    var body: some View {
        HStack(spacing: 4) {
            step(said("driven.quieter"), "speaker.fill", DrivenRows.quieter(permille))
            CommittingSlider(
                title: said("player.volume"),
                value: Double(permille),
                range: 0...Double(DrivenRows.wholeVolume),
                step: 1,
                editing: $editing,
                spoken: { "\(Int(($0 / 10).rounded()))%" },
                commit: { press(DrivenRows.volume($0)) }
            )
            .sliderThumbVisibility(.hidden)
            .tint(.primary)
            .accessibilityAdjustableAction { direction in
                press(direction == .increment ? DrivenRows.louder(permille) : DrivenRows.quieter(permille))
            }
            step(said("driven.louder"), "speaker.wave.3.fill", DrivenRows.louder(permille))
        }
        .environment(\.layoutDirection, .leftToRight)
    }

    private func step(_ title: String, _ symbol: String, _ control: RemoteControl) -> some View {
        Button { press(control) } label: {
            Label(title, systemImage: symbol).labelStyle(.iconOnly).secondaryInk().touchTarget()
        }
        .buttonStyle(.plain)
    }
}

private struct DrivenQueueRow: View {
    @ScaledMetric(relativeTo: .body) private var cover: CGFloat = Measure.songCover
    let song: RemoteSong
    let track: Track?

    var body: some View {
        HStack(spacing: 12) {
            ArtworkView(track: track, corner: Measure.smallCorner)
                .id(track?.pictureKey)
                .frame(width: cover, height: cover)
            VStack(alignment: .leading, spacing: 2) {
                Text(song.title).font(.body).foregroundStyle(Color.primary).titleLines()
                if !song.artist.isEmpty {
                    Text(song.artist).font(.subheadline).secondaryInk().titleLines()
                }
            }
            Spacer(minLength: 0)
            if let length = song.lengthMillis {
                Text(DrivenDeviceView.clock(length)).figure()
            }
        }
        .frame(minHeight: 44)
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }
}

private struct DrivenSeek: View {
    let zone: UInt32
    let places: DrivenPlaces
    let lengthMillis: UInt64
    let commit: (RemoteControl) -> Void
    @State private var editing: Double?

    var body: some View {
        let length = Double(lengthMillis) / 1000
        let at = min(editing ?? Double(places.of(zone)) / 1000, length)
        VStack(spacing: 0) {
            CommittingSlider(
                title: said("driven.position"),
                value: at,
                range: 0...length,
                step: 1,
                editing: $editing,
                spoken: { DrivenDeviceView.clock(UInt64($0 * 1000)) },
                commit: { commit(DrivenRows.seek(to: $0, lengthMillis: lengthMillis)) }
            )
            .sliderThumbVisibility(.hidden)
            .tint(.primary)
            HStack {
                Text(DrivenDeviceView.clock(UInt64(at * 1000)))
                Spacer()
                Text("-" + DrivenDeviceView.clock(UInt64((length - at) * 1000)))
            }
            .font(.caption.monospacedDigit())
            .secondaryInk()
            .accessibilityHidden(true)
        }
        .environment(\.layoutDirection, .leftToRight)
    }
}

struct SyncControlPage: View {
    @Environment(Library.self) private var library

    var body: some View {
        let offered = SyncControlsOffered.shown
        let features = library.features
        ThemedForm {
            if let config = features.syncConfig {
                Section {
                    Picker(offered.asked, selection: Binding(
                        get: { config.control },
                        set: { chosen in
                            guard var next = library.features.syncConfig else { return }
                            next.control = chosen
                            library.features.saveSync(next)
                        }
                    )) {
                        ForEach(offered.choices, id: \.label) { choice in
                            VStack(alignment: .leading, spacing: 2) {
                                Text(choice.label)
                                Text(choice.meaning).font(.caption).foregroundStyle(Color.quiet)
                            }
                            .tag(choice.control)
                        }
                    }
                    .pickerStyle(.inline)
                    .labelsHidden()
                } header: {
                    Text(offered.asked)
                } footer: {
                    Text(offered.told)
                }
            }
        }
        .navigationTitle(offered.title)
    }
}
