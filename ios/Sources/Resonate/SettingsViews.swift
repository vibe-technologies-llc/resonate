import AVFoundation
import ResonateLogic
import ResonateNative
import SwiftUI
import UniformTypeIdentifiers

struct SettingsView: View {
    @Environment(Library.self) private var library
    @State private var search = LabStage.look.searched ?? ""
    @State private var confirmingErase = false

    var body: some View {
        let searching = !search.trimmingCharacters(in: .whitespaces).isEmpty
        let matches = SettingsSearch.matching(search, hiding: hidden)
        ThemedList {
            if !searching { SoundingThrough() }
            ForEach(SettingsGroup.allCases) { group in
                let rows = matches.filter { $0.place.group == group && (searching || $0.place != .output) }
                if !rows.isEmpty {
                    Section {
                        ForEach(rows) { match in
                            SettingsEntry(match: match, searching: searching) { confirmingErase = true }
                        }
                    } header: {
                        Text(group.title)
                    } footer: {
                        if group == .app, !searching {
                            Text("settings.erase.footer")
                        }
                    }
                }
            }
        }
        .searchable(text: $search, placement: .navigationBarDrawer(displayMode: .always), prompt: "settings.search")
        .overlay {
            if matches.isEmpty {
                ContentUnavailableView(
                    said("settings.search.none", search.trimmingCharacters(in: .whitespaces)),
                    systemImage: "magnifyingglass",
                    description: Text("settings.search.none.detail")
                )
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(Color(.systemBackground))
            }
        }
        .confirmationDialog("settings.erase.confirm", isPresented: $confirmingErase, titleVisibility: .visible) {
            Button("settings.erase.confirm.action", role: .destructive) { library.eraseEverything() }
        } message: {
            Text("settings.erase.confirm.message")
        }
        .navigationTitle("settings.title")
        .toolbarTitleDisplayMode(.inlineLarge)
        .contentMargins(.top, 0, for: .scrollContent)
    }

    private var hidden: Set<SettingsPlace> {
        var hidden: Set<SettingsPlace> = []
        if !library.features.serving { hidden.insert(.server) }
        if library.features.served.radios.isEmpty { hidden.insert(.radio) }
        if !library.features.explore { hidden.insert(.suggestionAlgorithm) }
        if !library.boundRoutes.contains(where: { $0.id != library.route?.id }) { hidden.insert(.otherOutputs) }
        return hidden
    }

    static func sleepSummary(_ timer: SleepTimer?, secondsLeft: UInt64?) -> String {
        switch timer {
        case .after: secondsLeft.map { said("settings.sleep.pauses-in", clock($0 * 1000)) } ?? said("settings.sleep.after")
        case .endOfTrack: said("settings.sleep.end-of-song")
        case .endOfQueue: said("settings.sleep.end-of-queue")
        case nil: said("settings.sleep.none")
        }
    }
}

private struct SoundingThrough: View {
    @Environment(Library.self) private var library

    var body: some View {
        NavigationLink(value: Destination.output) {
            VStack(alignment: .leading, spacing: 4) {
                Text(SettingsPlace.output.title)
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(Color.quiet)
                Text(name)
                    .font(.title2.weight(.heavy))
                    .tracking(-0.5)
                    .titleLines(2)
                if !facts.isEmpty { Text(SpecLine.inOrder(facts)).spec().padding(.top, 2) }
            }
            .padding(.vertical, 4)
            .accessibilityElement(children: .combine)
        }
    }

    private var name: String {
        library.routeReading.outputs.first?.name ?? SettingsPlace.output.summary
    }

    private var facts: String {
        let reading = library.routeReading
        let rate = reading.sampleRate > 0 ? said("units.khz", String(format: "%g", reading.sampleRate / 1000)) : nil
        return [rate, reading.outputs.first.map { channels($0.channels) }].compactMap { $0 }.joined(separator: " · ")
    }

    private func channels(_ count: Int) -> String {
        switch count {
        case 1: said("signal.mono")
        case 2: said("signal.stereo")
        default: said("signal.channels", count)
        }
    }
}

private struct SettingsEntry: View {
    let match: SettingsMatch
    let searching: Bool
    let erase: () -> Void

    var body: some View {
        let place = match.place
        let matched = searching ? match.said : nil
        switch place.opening {
        case .page(let destination):
            NavigationLink(value: destination) {
                SettingsStatusRow(match: match, searching: searching)
            }
        case .sleepTimer:
            SleepTimerButton(matched: matched)
        case .online:
            OnlineSwitch(matched: matched)
        case .explore:
            ExploreSwitch(matched: matched)
        case .version:
            ToolRow(title: place.title, detail: Self.version, symbol: place.symbol, detailLines: 2)
        case .welcome:
            WelcomeTourRow(matched: matched)
        case .erase:
            EraseRow(erase: erase)
        }
    }

    private static var version: String {
        let info = Bundle.main.infoDictionary
        let shown = info?["CFBundleShortVersionString"] as? String ?? said("settings.version.unknown")
        let build = info?["CFBundleVersion"] as? String
        return build.map { $0 == shown ? said("settings.version", shown) : said("settings.version.build", shown, $0) } ?? said("settings.version", shown)
    }
}

private struct SettingsStatusRow: View {
    @Environment(Library.self) private var library
    let match: SettingsMatch
    let searching: Bool

    var body: some View {
        let place = match.place
        let matched = searching ? match.said : nil
        switch place {
        case .searchHistory:
            SearchHistoryStatus(matched: matched)
        case .notices:
            NoticesStatus(matched: matched)
        default:
            HStack(spacing: 12) {
                ToolRow(
                    title: place.title,
                    detail: searching ? match.detail(status: status) : status,
                    symbol: place.symbol,
                    detailLines: 2
                )
                .frame(maxWidth: .infinity, alignment: .leading)
                if place == .accent, !searching {
                    Circle().fill(Color.worn).frame(width: 22, height: 22).accessibilityHidden(true)
                }
            }
        }
    }

    private var status: String {
        match.place.status(in: library)
    }
}

extension SettingsPlace {
    @MainActor
    func status(in library: Library) -> String {
        let features = library.features
        switch self {
        case .equaliser:
            guard let preferences = library.preferences else { return summary }
            return preferences.equaliserEnabled ? said("settings.equaliser.on", preferences.equaliser.summary) : said("common.off")
        case .processing:
            switch library.preferences?.replayGain {
            case .track: return said("settings.processing.track-gain")
            case .album: return said("settings.processing.album-gain")
            case .auto: return said("settings.processing.auto-gain")
            default: return summary
            }
        case .output:
            return library.routeReading.outputs.first.map { said("settings.output.playing-through", $0.name) } ?? summary
        case .folders:
            let folders = library.folderList
            let readable = folders.filter(\.readable).count
            return folders.isEmpty ? said("settings.folders.none") : said("settings.folders.available", folders.count, readable)
        case .enrichment:
            guard features.online else { return said("settings.enrichment.offline") }
            let enrichment = features.enrichment
            guard enrichment.automatic else { return said("settings.enrichment.asked") }
            return said(enrichment.unmeteredOnly ? "settings.enrichment.automatic-wifi" : "settings.enrichment.automatic")
        case .musicbrainzCopy:
            return MusicbrainzCopyReading(features.musicbrainzCopy, keeping: features.syncConfig?.musicbrainzCopy ?? false).line
        case .storage:
            let run = library.recompressing
            guard run.running, run.total > 0 else { return summary }
            return said("storage.run.progress", min(run.tally.done + 1, run.total), run.total)
        case .suggestionAlgorithm:
            return features.suggestedBy.title
        case .providers:
            return providersDetail(features.downloadAccounts)
        case .appleMusic:
            return features.providers.appleMusicSignedIn ? said("apple-music.signed-in") : summary
        case .searchOrder:
            let asked = features.orders.asked(among: features.searchPlaces).filter { $0.answers == .ready }
            return asked.isEmpty ? summary : asked.map(\.title).joined(separator: " · ")
        case .radio:
            return features.served.radios.map(\.title).joined(separator: " · ")
        case .scrobbling:
            let account = features.scrobbleAccount
            let services = [
                account?.listenbrainzToken.isEmpty == false ? said("service.listenbrainz") : nil,
                account?.lastfmSession.isEmpty == false ? said("service.lastfm") : nil,
            ].compactMap { $0 }
            return services.isEmpty ? said("settings.scrobbling.none") : services.joined(separator: " · ")
        case .sync:
            switch features.syncActivityCounted {
            case .fetching(let songs, _): return said("settings.sync.fetching", songs)
            case .syncing: return said("sync.syncing")
            case nil: break
            }
            let standing = syncStanding(features.syncSummary, config: features.syncConfig, online: features.online)
            return features.syncUpToDate ? said("settings.sync.up-to-date", standing) : standing
        case .accent:
            return AppearanceState.shared.accent.map { $0.name.capitalized } ?? "Resonate"
        case .background:
            let appearance = AppearanceState.shared
            guard appearance.themedBackground else { return said("common.off") }
            return said(appearance.movingBackground ? "settings.background.flowing" : "settings.background.still")
        case .roomCorrection:
            return RoomCorrectionRow.status(of: features.room)
        default:
            return summary
        }
    }
}

private struct SearchHistoryStatus: View {
    @AppStorage(SearchModel.historyKeptKey, store: SearchHistoryStore.defaults) private var kept = true
    let matched: String?

    var body: some View {
        ToolRow(
            title: SettingsPlace.searchHistory.title,
            detail: matched ?? said(kept ? "settings.search-history.kept" : "common.off"),
            symbol: SettingsPlace.searchHistory.symbol,
            detailLines: 2
        )
    }
}

private struct NoticesStatus: View {
    @AppStorage(Library.unaskedNoticesKey, store: Library.unaskedNoticeSettings) private var told = false
    let matched: String?

    var body: some View {
        ToolRow(
            title: SettingsPlace.notices.title,
            detail: matched ?? said(told ? "settings.notices.unasked" : "settings.notices.asked"),
            symbol: SettingsPlace.notices.symbol,
            detailLines: 2
        )
    }
}

struct OnlineSwitch: View {
    @Environment(Library.self) private var library
    let matched: String?

    var body: some View {
        let features = library.features
        Toggle(isOn: Binding(get: { features.online }, set: { features.setOnline($0) })) {
            ToolRow(
                title: SettingsPlace.online.title,
                detail: matched ?? said(features.online ? "settings.online.on" : "settings.online.off"),
                symbol: SettingsPlace.online.symbol,
                detailLines: 2
            )
        }
    }
}

private struct ExploreSwitch: View {
    @Environment(Library.self) private var library
    let matched: String?

    var body: some View {
        let features = library.features
        Toggle(isOn: Binding(get: { features.explore }, set: { features.explore = $0 })) {
            ToolRow(
                title: SettingsPlace.explore.title,
                detail: matched ?? SettingsPlace.explore.summary,
                symbol: SettingsPlace.explore.symbol,
                detailLines: 3
            )
        }
    }
}

struct SuggestionAlgorithmView: View {
    @Environment(Library.self) private var library

    var body: some View {
        let features = library.features
        ThemedForm {
            Section {
                Picker(
                    "explore.algorithm",
                    selection: Binding(get: { features.suggestedBy }, set: { features.suggest(by: $0) })
                ) {
                    ForEach(SuggestedBy.every, id: \.self) { algorithm in
                        ExplainedChoice(title: algorithm.title, explanation: algorithm.explanation).tag(algorithm)
                    }
                }
                .pickerStyle(.inline)
                .labelsHidden()
            }
        }
        .navigationTitle("explore.algorithm")
    }
}

struct ExplainedChoice: View {
    let title: String
    let explanation: String

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title)
            Text(explanation)
                .font(.footnote)
                .foregroundStyle(Color.quiet)
                .fixedSize(horizontal: false, vertical: true)
        }
    }
}

private struct WelcomeTourRow: View {
    @Environment(Welcoming.self) private var welcoming
    let matched: String?

    var body: some View {
        Button { welcoming.open() } label: {
            ToolRow(
                title: SettingsPlace.welcome.title,
                detail: matched ?? SettingsPlace.welcome.summary,
                symbol: SettingsPlace.welcome.symbol,
                detailLines: 2
            )
        }
        .accessibilityHint("settings.welcome.hint")
    }
}

private struct EraseRow: View {
    @Environment(Library.self) private var library
    let erase: () -> Void

    var body: some View {
        Button(role: .destructive, action: erase) {
            ToolRow(
                title: SettingsPlace.erase.title,
                detail: SettingsPlace.erase.summary,
                symbol: SettingsPlace.erase.symbol,
                ink: Color.failure,
                detailLines: 2
            )
        }
        .disabled(library.erasing)
    }
}

private struct SleepTimerButton: View {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    let matched: String?

    var body: some View {
        Button { navigation.sleepTimer = true } label: { SleepTimerRow(matched: matched) }
            .disabled(!library.loaded)
    }
}

private struct SleepTimerRow: View {
    @Environment(Library.self) private var library
    let matched: String?

    var body: some View {
        ToolRow(
            title: SettingsPlace.sleepTimer.title,
            detail: matched ?? SettingsView.sleepSummary(library.sleepTimer, secondsLeft: library.clock.sleepSecondsLeft),
            symbol: SettingsPlace.sleepTimer.symbol,
            detailLines: 2
        )
    }
}

extension MusicProvider {
    var title: String {
        switch self {
        case .monochrome: "Monochrome"
        case .hifiApi: "hifi-api"
        case .subsonic: "Subsonic"
        case .jellyfin: "Jellyfin"
        case .tidal: "TIDAL"
        case .appleMusic: "Apple Music"
        }
    }
}

struct CommittingSlider<Value: BinaryFloatingPoint & Sendable>: View where Value.Stride: BinaryFloatingPoint {
    let title: String
    let value: Value
    let range: ClosedRange<Value>
    let step: Value.Stride
    @Binding var editing: Value?
    let spoken: (Value) -> String
    var onMove: ((Value) -> Void)?
    let commit: (Value) -> Void
    @State private var dragging = false
    @State private var settling: Task<Void, Never>?

    private static var settle: Duration { .milliseconds(400) }

    var body: some View {
        Slider(
            value: Binding(get: { editing ?? value }, set: moved),
            in: range,
            step: step
        ) { active in
            dragging = active
            settling?.cancel()
            if !active, let editing { finish(editing) }
        }
        .accessibilityLabel(title)
        .accessibilityValue(spoken(editing ?? value))
    }

    private func moved(_ chosen: Value) {
        editing = chosen
        onMove?(chosen)
        settling?.cancel()
        guard !dragging else { return }
        settling = Task {
            try? await Task.sleep(for: Self.settle)
            guard !Task.isCancelled, !dragging else { return }
            finish(chosen)
        }
    }

    private func finish(_ chosen: Value) {
        commit(chosen)
        editing = nil
    }
}

struct ProcessingView: View {
    @Environment(Library.self) private var library

    var body: some View {
        ThemedForm {
            if let settings = library.preferences {
                Section("processing.volume") {
                    Slider(
                        value: Binding(
                            get: { Double(library.volume) },
                            set: { library.setVolume(Float($0)) }
                        ),
                        in: 0...1
                    )
                    .accessibilityLabel("processing.volume")
                }
                Section {
                    Picker("processing.replay-gain", selection: binding(settings.replayGain) { $0.replayGain = $1 }) {
                        Text("common.off").tag(GainMode.off)
                        Text("processing.replay-gain.track").tag(GainMode.track)
                        Text("processing.replay-gain.album").tag(GainMode.album)
                        Text("processing.replay-gain.auto").tag(GainMode.auto)
                    }
                    Toggle("processing.true-peak", isOn: binding(settings.truePeak) { $0.truePeak = $1 })
                } footer: {
                    Text("processing.replay-gain.footer")
                }
                Section("processing.resampling") {
                    Picker("processing.resampling.quality", selection: binding(settings.quality) { $0.quality = $1 }) {
                        Text("processing.resampling.low-latency").tag(ResamplingQuality.lowLatency)
                        Text("processing.resampling.balanced").tag(ResamplingQuality.balanced)
                        Text("processing.resampling.high").tag(ResamplingQuality.high)
                        Text("processing.resampling.very-high").tag(ResamplingQuality.veryHigh)
                    }
                    Picker("processing.phase", selection: binding(settings.phase) { $0.phase = $1 }) {
                        Text("processing.phase.linear").tag(ResamplingPhase.linear)
                        Text("processing.phase.intermediate").tag(ResamplingPhase.intermediate)
                        Text("processing.phase.minimum").tag(ResamplingPhase.minimum)
                    }
                }
                Section {
                    Picker("processing.crossfeed", selection: binding(settings.crossfeed) { $0.crossfeed = $1 }) {
                        Text("common.off").tag(CrossfeedLevel.off)
                        Text("processing.crossfeed.light").tag(CrossfeedLevel.light)
                        Text("processing.crossfeed.moderate").tag(CrossfeedLevel.moderate)
                        Text("processing.crossfeed.strong").tag(CrossfeedLevel.strong)
                    }
                } header: {
                    Text("processing.crossfeed.header")
                } footer: {
                    Text(said("processing.crossfeed.footer", Self.crossfeedMeaning(settings.crossfeed)))
                }
                Section {
                    Picker("processing.restoration", selection: binding(settings.restoration) { $0.restoration = $1 }) {
                        Text("common.off").tag(LossyRestoration.off)
                        Text("processing.restoration.repair").tag(LossyRestoration.repair)
                        Text("processing.restoration.extend").tag(LossyRestoration.extend)
                    }
                } footer: {
                    Text("processing.restoration.footer")
                }
            }
        }
        .navigationTitle("processing.title")
    }

    private static func crossfeedMeaning(_ level: CrossfeedLevel) -> String {
        switch level {
        case .off: said("processing.crossfeed.off.meaning")
        case .light: said("processing.crossfeed.light.meaning")
        case .moderate: said("processing.crossfeed.moderate.meaning")
        case .strong: said("processing.crossfeed.strong.meaning")
        }
    }

    private func binding<Value: Sendable>(
        _ value: Value,
        _ apply: @escaping @Sendable (inout PlaybackPreferences, Value) -> Void
    ) -> Binding<Value> {
        Binding(get: { value }, set: { chosen in
            library.updatePreferences { current in
                var next = current
                apply(&next, chosen)
                return next
            }
        })
    }
}

struct PlaybackView: View {
    @Environment(Library.self) private var library

    var body: some View {
        ThemedForm {
            if let settings = library.preferences {
                Section {
                    Toggle(isOn: binding(settings.carriesTheQueueOver) { $0.carriesTheQueueOver = $1 }) {
                        Text("settings.playback.inner.carry-the-queue-over")
                        Text("playback.carry-over.off")
                    }
                } header: {
                    Text("playback.resuming")
                } footer: {
                    Text("playback.resuming.footer")
                }
                Section {
                    Picker("settings.playback.inner.shuffle-style", selection: binding(settings.shuffle) { $0.shuffle = $1 }) {
                        Text("playback.shuffle.random").tag(ShuffleStyle.random)
                        Text("playback.shuffle.smart").tag(ShuffleStyle.smart)
                        Text("playback.shuffle.albums").tag(ShuffleStyle.albums)
                    }
                    if settings.shuffle == .smart {
                        Toggle(isOn: binding(settings.shuffleSpreadsArtists) { $0.shuffleSpreadsArtists = $1 }) {
                            Text("playback.spread-artists")
                            Text("playback.spread-artists.detail")
                        }
                        Toggle(isOn: binding(settings.shuffleSpreadsAlbums) { $0.shuffleSpreadsAlbums = $1 }) {
                            Text("playback.spread-albums")
                            Text("playback.spread-albums.detail")
                        }
                        Toggle(isOn: binding(settings.shuffleFreshFirst) { $0.shuffleFreshFirst = $1 }) {
                            Text("playback.fresh-first")
                            Text("playback.fresh-first.detail")
                        }
                    }
                } header: {
                    Text("playback.shuffling")
                } footer: {
                    Text(Self.shuffleMeaning(settings.shuffle))
                }
                Section("playback.repeating") {
                    Toggle(isOn: binding(settings.skipRepeatsTheQueue) { $0.skipRepeatsTheQueue = $1 }) {
                        Text("settings.playback.inner.skip-repeats-the-queue")
                        Text("playback.skip-repeats.off")
                    }
                }
                Section("playback.previous") {
                    Toggle(isOn: binding(settings.previousRestarts) { $0.previousRestarts = $1 }) {
                        Text("settings.playback.inner.previous-restarts")
                        Text("playback.previous-restarts.off")
                    }
                }
            }
        }
        .navigationTitle("settings.playback.title")
    }

    private static func shuffleMeaning(_ style: ShuffleStyle) -> String {
        switch style {
        case .random: said("playback.shuffle.random.meaning")
        case .smart: said("playback.shuffle.smart.meaning")
        case .albums: said("playback.shuffle.albums.meaning")
        }
    }

    private func binding<Value: Sendable>(
        _ value: Value,
        _ apply: @escaping @Sendable (inout PlaybackPreferences, Value) -> Void
    ) -> Binding<Value> {
        Binding(get: { value }, set: { chosen in
            library.updatePreferences { current in
                var next = current
                apply(&next, chosen)
                return next
            }
        })
    }
}

struct OutputView: View {
    @Environment(Library.self) private var library
    @State private var buffer: Double?
    @State private var balanceDraft: Double?
    @State private var catalogName = ""
    @AppStorage(NowPlaying.followsSongRateKey, store: NowPlaying.playbackSettings) private var followsSongRate = true

    var body: some View {
        let reading = library.routeReading
        ThemedForm {
            Section("output.route") {
                ForEach(reading.outputs, id: \.id) { output in
                    VStack(alignment: .leading) {
                        Text(output.name)
                        Text(said("output.route.active", output.channels)).font(.caption).foregroundStyle(.tint)
                    }
                }
                HStack {
                    Text("output.route.choose")
                    Spacer()
                    RoutePicker().frame(width: 44, height: 44)
                }
            }
            if let route = library.route {
                OutputSetupsSection(route: route)
            }
            Section {
                LabeledContent("output.stream", value: said("output.stream.value", Int(library.clock.outputRate > 0 ? library.clock.outputRate : UInt32(reading.sampleRate))))
                LabeledContent("output.hardware-rate", value: said("output.hertz", Int(reading.sampleRate)))
                LabeledContent("output.latency", value: said("output.milliseconds", String(format: "%.1f", reading.latencyMs)))
                LabeledContent("output.underruns", value: "\(library.clock.underruns)")
                if library.clock.overs > 0 {
                    LabeledContent("output.clamped", value: "\(library.clock.overs)")
                }
            } header: {
                Text("output.current-stream")
            } footer: {
                Text("output.current-stream.footer")
            }
            Section {
                Toggle("output.follow-song-rate", isOn: $followsSongRate)
                    .onChange(of: followsSongRate) { library.nowPlaying.songRateFollowingChanged() }
            } footer: {
                Text("output.follow-song-rate.footer")
            }
            if let settings = library.preferences {
                Section {
                    Picker("output.channels", selection: Binding(
                        get: { settings.channelFold },
                        set: { fold in library.updatePreferences { var next = $0; next.channelFold = fold; return next } }
                    )) {
                        Text("output.channels.source").tag(ChannelFold.source)
                        Text("output.channels.stereo").tag(ChannelFold.stereo)
                        Text("output.channels.mono").tag(ChannelFold.mono)
                    }
                } footer: {
                    Text(said("output.channels.footer", Self.foldMeaning(settings.channelFold)))
                }
                Section {
                    let shownBalance = balanceDraft.map(BalanceControls.snapped) ?? settings.balance
                    VStack(alignment: .leading, spacing: 8) {
                        HStack {
                            VStack(alignment: .leading) {
                                Text("output.balance")
                                Text(BalanceControls.words(shownBalance))
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                            Spacer()
                            Button("output.balance.centre") {
                                balanceDraft = nil
                                library.commitBalance(0)
                            }
                            .buttonStyle(.borderless)
                            .disabled(shownBalance == 0)
                        }
                        HStack {
                            Text("output.balance.left-mark")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                            CommittingSlider(
                                title: said("output.balance"),
                                value: Double(settings.balance),
                                range: Double(BalanceControls.least)...Double(BalanceControls.most),
                                step: 1,
                                editing: $balanceDraft,
                                spoken: { BalanceControls.words(BalanceControls.snapped($0)) },
                                onMove: { library.previewBalance(BalanceControls.snapped($0)) }
                            ) { chosen in
                                library.commitBalance(BalanceControls.snapped(chosen))
                            }
                            Text("output.balance.right-mark")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                        .environment(\.layoutDirection, .leftToRight)
                    }
                    Toggle("output.swap-channels", isOn: Binding(
                        get: { settings.swapChannels },
                        set: { swapped in library.updatePreferences { var next = $0; next.swapChannels = swapped; return next } }
                    ))
                    Picker("output.polarity", selection: Binding(
                        get: { settings.invertPolarity },
                        set: { polarity in library.updatePreferences { var next = $0; next.invertPolarity = polarity; return next } }
                    )) {
                        Text("output.polarity.normal").tag(Polarity.normal)
                        Text("output.polarity.left").tag(Polarity.invertLeft)
                        Text("output.polarity.right").tag(Polarity.invertRight)
                        Text("output.polarity.both").tag(Polarity.invertBoth)
                    }
                } footer: {
                    Text(said("output.balance.footer", Self.polarityMeaning(settings.invertPolarity)))
                }
            }
            Section {
                Toggle("output.catalog.share", isOn: Binding(get: { library.catalogShared }, set: { library.shareCatalog($0) }))
                LabeledContent("output.catalog.name") {
                    TextField("output.catalog.name", text: $catalogName, prompt: Text("output.catalog.name.default"))
                        .multilineTextAlignment(.trailing)
                        .autocorrectionDisabled()
                        .submitLabel(.done)
                        .onSubmit { library.nameCatalog(catalogName) }
                }
            } header: {
                Text("output.catalog")
            } footer: {
                Text("output.catalog.footer")
            }
            if let settings = library.preferences {
                Section {
                    Text(said("output.buffer.value", Int(buffer ?? Double(settings.bufferMs))))
                    CommittingSlider(
                        title: said("output.buffer"),
                        value: Double(settings.bufferMs),
                        range: 50...2000,
                        step: 50,
                        editing: $buffer,
                        spoken: { said("output.buffer.spoken", Int($0)) }
                    ) { chosen in
                        library.updatePreferences { var next = $0; next.bufferMs = UInt32(chosen); return next }
                    }
                    Toggle("output.dsd-like-pcm", isOn: Binding(
                        get: { settings.dsdLikePcm },
                        set: { value in library.updatePreferences { var next = $0; next.dsdLikePcm = value; return next } }
                    ))
                }
            }
        }
        .navigationTitle("output.title")
        .onAppear { catalogName = library.catalogName }
        .onChange(of: library.catalogName) { _, kept in catalogName = kept }
    }

    private static func foldMeaning(_ fold: ChannelFold) -> String {
        switch fold {
        case .source: said("output.channels.source.meaning")
        case .stereo: said("output.channels.stereo.meaning")
        case .mono: said("output.channels.mono.meaning")
        }
    }

    private static func polarityMeaning(_ polarity: Polarity) -> String {
        switch polarity {
        case .normal: said("output.polarity.normal.meaning")
        case .invertLeft: said("output.polarity.left.meaning")
        case .invertRight: said("output.polarity.right.meaning")
        case .invertBoth: said("output.polarity.both.meaning")
        }
    }
}

struct OutputSetupsSection: View {
    @Environment(Library.self) private var library
    let route: OutputRoute
    @State private var typed = ""
    @State private var removing: String?

    var body: some View {
        let setups = library.outputSetups
        let blank = typed.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        Section {
            setupChoice(said("output.setups.standard"), detail: said("output.setups.standard.detail"), chosen: setups.chosen == nil) {
                library.chooseOutputSetup(nil)
            }
            ForEach(setups.names, id: \.self) { name in
                setupChoice(name, detail: nil, chosen: setups.chosen == name) { library.chooseOutputSetup(name) }
            }
            TextField("output.setups.name", text: $typed)
                .autocorrectionDisabled()
                .submitLabel(.done)
            Button("output.setups.save") {
                library.saveOutputSetup(typed, roomCorrection: library.features.room.on)
                typed = ""
            }
            .disabled(blank)
            if let chosen = setups.chosen {
                Button("output.setups.rename") {
                    library.renameOutputSetup(chosen, to: typed)
                    typed = ""
                }
                .disabled(blank)
                Button("output.setups.remove", role: .destructive) { removing = chosen }
            }
        } header: {
            Text(said("output.setups", route.name))
        } footer: {
            Text("output.setups.footer")
        }
        .confirmationDialog(
            said("output.setups.remove.title", removing ?? ""),
            isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
            titleVisibility: .visible
        ) {
            Button("output.setups.remove", role: .destructive) {
                if let removing { library.forgetOutputSetup(removing) }
                removing = nil
            }
        } message: {
            Text("output.setups.remove.message")
        }
    }

    private func setupChoice(_ title: String, detail: String?, chosen: Bool, choose: @escaping () -> Void) -> some View {
        Button(action: choose) {
            HStack {
                VStack(alignment: .leading) {
                    Text(title)
                    if let detail { Text(detail).font(.caption).foregroundStyle(Color.quiet) }
                }
                Spacer()
                if chosen { Image(systemName: "checkmark").foregroundStyle(.tint).accessibilityHidden(true) }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(chosen ? .isSelected : [])
    }
}

struct HistoryFile: FileDocument {
    static let kind = UTType(filenameExtension: "jsonl", conformingTo: .data) ?? .data
    static let readableContentTypes: [UTType] = [kind]

    let file: URL

    init(file: URL) {
        self.file = file
    }

    init(configuration: ReadConfiguration) throws {
        throw CocoaError(.featureUnsupported)
    }

    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        try FileWrapper(url: file, options: .immediate)
    }
}

struct ScrobblingView: View {
    @Environment(Library.self) private var library
    @Environment(\.openURL) private var openURL
    @State private var account = ScrobbleAccount(listenbrainzToken: "", lastfmKey: "", lastfmSecret: "", lastfmSession: "")
    @State private var history = false
    @State private var forgetting: KeptHistory?
    @State private var exported: HistoryFile?
    @State private var exporting = false
    @State private var importing = false

    var body: some View {
        let features = library.features
        ThemedForm {
            Section {
                SecureField("scrobbling.listenbrainz.token", text: $account.listenbrainzToken)
            } header: {
                Text("service.listenbrainz")
            } footer: {
                Text("scrobbling.listenbrainz.footer")
            }
            Section("service.lastfm") {
                SecureField("scrobbling.lastfm.key", text: $account.lastfmKey)
                SecureField("scrobbling.lastfm.secret", text: $account.lastfmSecret)
                SecureField("scrobbling.lastfm.session", text: $account.lastfmSession)
                Button(said(features.lastfmBusy ? "scrobbling.lastfm.waiting" : "scrobbling.lastfm.sign-in")) {
                    features.signInLastFm(account)
                }
                .disabled(account.lastfmKey.isEmpty || account.lastfmSecret.isEmpty || features.lastfmBusy)
                if features.lastfmBusy {
                    Button("scrobbling.lastfm.cancel", role: .cancel) { features.cancelLastFmSignIn() }
                }
                if let address = features.lastfmAddress, let url = URL(string: address) {
                    Button("scrobbling.lastfm.open-again") { openURL(url) }
                    Text("scrobbling.lastfm.allow")
                        .foregroundStyle(Color.quiet)
                }
            }
            .onChange(of: features.lastfmAddress) { _, address in
                if let address, let url = URL(string: address) { openURL(url) }
            }
            Section {
                Toggle("scrobbling.include-history", isOn: $history)
                Button("scrobbling.save") { features.saveScrobbling(account, includeHistory: history) }
                Button("scrobbling.validate") { features.validateScrobbling(account) }
            } footer: {
                Text("scrobbling.footer")
            }
            if let status = features.scrobbleStatus {
                Text(status).foregroundStyle(Color.quiet)
            }
            historySection
        }
        .confirmationDialog(
            "scrobbling.history.forget.title",
            isPresented: Binding(get: { forgetting != nil }, set: { if !$0 { forgetting = nil } }),
            titleVisibility: .visible,
            presenting: forgetting
        ) { asked in
            Button("scrobbling.history.forget", role: .destructive) { features.keepHistory(asked) }
        } message: { _ in
            Text("scrobbling.history.forget.message")
        }
        .fileExporter(
            isPresented: $exporting,
            document: exported,
            contentType: HistoryFile.kind,
            defaultFilename: ListeningHistory.fileName
        ) { result in
            if case .failure(let failure) = result { library.report(failure) }
            exported = nil
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: [HistoryFile.kind, .json, .plainText, .data]) { result in
            switch result {
            case .success(let url): features.importHistoryFile(url)
            case .failure(let failure): library.report(failure)
            }
        }
        .navigationTitle("scrobbling.title")
        .onAppear { if let saved = features.scrobbleAccount { account = saved } }
        .onChange(of: features.scrobbleAccount) { _, saved in if let saved { account = saved } }
    }
}

extension ScrobblingView {
    @ViewBuilder
    private var historySection: some View {
        let features = library.features
        let saved = features.scrobbleAccount
        Section {
            Picker("scrobbling.history.kept", selection: Binding(
                get: { features.historyKept },
                set: { asked in
                    if ListeningHistory.forgetsListens(keeping: features.historyKept, asked: asked) {
                        forgetting = asked
                    } else {
                        features.keepHistory(asked)
                    }
                }
            )) {
                ForEach(historySpansOffered(), id: \.self) { kept in
                    Text(ListeningHistory.label(kept)).tag(kept)
                }
            }
            Button("scrobbling.history.export") {
                Task {
                    guard let file = await features.exportHistory() else { return }
                    exported = HistoryFile(file: file)
                    exporting = true
                }
            }
            .disabled(features.historyBusy)
            Button("scrobbling.history.import-file") { importing = true }
                .disabled(features.historyBusy)
            if saved?.listenbrainzToken.isEmpty == false {
                Button("scrobbling.history.import.listenbrainz") { features.importHistory(.listenBrainz) }
                    .disabled(features.historyBusy || !features.online)
            }
            if saved?.lastfmSession.isEmpty == false {
                Button("scrobbling.history.import.lastfm") { features.importHistory(.lastFm) }
                    .disabled(features.historyBusy || !features.online)
            }
            if features.historyBusy {
                Text("scrobbling.history.working").foregroundStyle(Color.quiet)
            } else if let status = features.historyStatus {
                Text(status).foregroundStyle(Color.quiet)
            }
        } header: {
            Text("scrobbling.history")
        } footer: {
            Text("scrobbling.history.footer")
        }
    }
}

struct NoticesView: View {
    @AppStorage(Library.unaskedNoticesKey, store: Library.unaskedNoticeSettings) private var told = false

    var body: some View {
        ThemedForm {
            Section {
                Toggle(isOn: $told) {
                    ToolRow(
                        title: said("notices.unasked"),
                        detail: said("notices.unasked.detail"),
                        symbol: "bell.badge"
                    )
                }
            } footer: {
                Text("notices.footer")
            }
        }
        .navigationTitle("notices.title")
    }
}

@MainActor
enum SearchHistoryStore {
    static let defaults = UserDefaults(suiteName: SearchModel.historySuite)
}

struct SearchHistoryView: View {
    @Environment(Library.self) private var library
    @AppStorage(SearchModel.historyKeptKey, store: SearchHistoryStore.defaults) private var kept = true

    var body: some View {
        ThemedForm {
            Section {
                Toggle(isOn: $kept) {
                    ToolRow(title: said("search-history.keep"), detail: said("search-history.keep.detail"), symbol: "clock.arrow.circlepath")
                }
                .onChange(of: kept) { _, now in
                    guard !now else { return }
                    library.librarySearch.forgetRecents()
                    library.tabSearch.forgetRecents()
                }
            } footer: {
                Text("search-history.footer")
            }
        }
        .navigationTitle("search-history.title")
    }
}
