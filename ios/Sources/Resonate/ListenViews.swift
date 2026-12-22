import ResonateLogic
import ResonateNative
import SwiftUI
import UIKit

struct ListenSheet: View {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var token = ""

    var body: some View {
        let listening = library.features.listening
        let shown: HeardSong? = if case .found(let song) = listening.stage { song } else { nil }
        let earlier = listening.heard.filter { $0.key != shown?.key }

        NavigationStack {
            List {
                Section {
                    ListenStageView(listening: listening, find: find, openSettings: openSettings)
                }
                Section {
                    Toggle(
                        "listen.keep",
                        isOn: Binding(get: { listening.keepsListening }, set: { listening.keepListening($0) })
                    )
                    if let note = followingNote(listening.following) {
                        Label(note, systemImage: "waveform")
                            .font(.subheadline)
                            .foregroundStyle(Color.quiet)
                            .symbolEffect(.variableColor.iterative, isActive: listening.following == .listening && !reduceMotion)
                    }
                } footer: {
                    Text(said("listen.keep.footer", Listening.followedEverySeconds))
                }
                if !earlier.isEmpty {
                    Section("listen.earlier") {
                        ForEach(earlier, id: \.key) { song in
                            Button { find(song) } label: { HeardRow(song: song) }
                                .buttonStyle(.plain)
                        }
                    }
                }
                Section {
                    SecureField("listen.audd.token", text: $token)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                    Button("listen.audd.save") { listening.saveAuddToken(token) }
                        .disabled(token == listening.auddToken)
                } header: {
                    Text("listen.recognition")
                } footer: {
                    Text("listen.recognition.footer")
                }
            }
            .navigationTitle("listen.title")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(role: .close) { dismiss() }
                }
            }
            .sensoryFeedback(.success, trigger: listening.named)
        }
        .onAppear {
            token = listening.auddToken
            listening.listen()
        }
        .onChange(of: listening.auddToken) { kept, now in
            if token == kept { token = now }
        }
        .onDisappear { listening.stop() }
        .onChange(of: scenePhase) { _, phase in
            if phase == .background { listening.stop() }
        }
    }

    private func followingNote(_ following: ListenFollowing) -> String? {
        switch following {
        case .off: nil
        case .waiting: said("listen.following.waiting", Listening.followedEverySeconds)
        case .listening: said("listen.following.listening")
        }
    }

    private func find(_ song: HeardSong) {
        dismiss()
        navigation.nowPlaying = false
        navigation.tab = .search
        let heard = [song.artist, song.title].filter { !$0.isEmpty }.joined(separator: " ")
        library.tabSearch.text = heard
    }

    private func openSettings() {
        dismiss()
        navigation.tab = .settings
    }
}

struct ListenStageView: View {
    @Environment(\.openURL) private var openURL
    @ScaledMetric private var control: CGFloat = 88

    let listening: Listening
    let find: (HeardSong) -> Void
    let openSettings: () -> Void

    var body: some View {
        let stage = listening.stage
        VStack(spacing: 16) {
            if case .found(let song) = stage {
                HeardCard(song: song)
            } else {
                ListenControl(listening: listening, edge: control)
            }
            if let note = note(stage) {
                Text(note)
                    .font(.subheadline)
                    .foregroundStyle(Color.quiet)
                    .multilineTextAlignment(.center)
                    .contentTransition(.opacity)
            }
            switch stage {
            case .recording(_, let since):
                ProgressView(
                    timerInterval: since...since.addingTimeInterval(Listening.clipSeconds),
                    countsDown: false,
                    label: { EmptyView() },
                    currentValueLabel: { EmptyView() }
                )
                .accessibilityLabel("listen.recording.spoken")
            case .asking:
                ProgressView().accessibilityLabel("listen.asking.spoken")
            case .found(let song):
                actions(song)
            case .offline:
                Button("listen.open-settings", action: openSettings).buttonStyle(.glass)
            case .denied:
                Button("listen.allow") {
                    if let settings = URL(string: UIApplication.openSettingsURLString) { openURL(settings) }
                }
                .buttonStyle(.glass)
            case .idle, .unknown, .silent, .unreached, .failed:
                EmptyView()
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 12)
        .motion(.smooth, value: stage)
        .onChange(of: stage) { _, now in
            if let spoken = spoken(now) { AccessibilityNotification.Announcement(spoken).post() }
        }
    }

    private func spoken(_ stage: ListenStage) -> String? {
        switch stage {
        case .found(let song): song.artist.isEmpty ? said("listen.heard.spoken", song.title) : said("listen.heard.spoken.by", song.title, song.artist)
        case .unknown, .silent, .unreached, .offline, .denied, .failed: note(stage)
        case .idle, .recording, .asking: nil
        }
    }

    private func actions(_ song: HeardSong) -> some View {
        HStack(spacing: 12) {
            Button { find(song) } label: { Label("listen.find", systemImage: "magnifyingglass") }
                .buttonStyle(.glassProminent)
            if let link = URL(string: song.link), !song.link.isEmpty {
                Button { openURL(link) } label: { Label("listen.open", systemImage: "arrow.up.forward.app") }
                    .buttonStyle(.glass)
            }
            Button { listening.listen() } label: { Label("listen.again", systemImage: "ear") }
                .buttonStyle(.glass)
        }
        .labelStyle(.titleAndIcon)
        .font(.subheadline.weight(.medium))
    }

    private func note(_ stage: ListenStage) -> String? {
        switch stage {
        case .idle: said("listen.note.idle")
        case .recording(1, _): said("listen.note.recording", Int(Listening.clipSeconds))
        case .recording(let nth, _): said("listen.note.again", nth, Listening.triesOnAMiss)
        case .asking: said("listen.note.asking")
        case .found: nil
        case .unknown: said("listen.note.unknown")
        case .silent: said("listen.note.silent")
        case .unreached(let service): said("listen.note.unreached", service)
        case .offline: said("listen.note.offline")
        case .denied: said("listen.note.denied")
        case .failed(let reason): reason
        }
    }
}

struct ListenControl: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let listening: Listening
    let edge: CGFloat

    var body: some View {
        let recording = if case .recording = listening.stage { true } else { false }
        let busy = listening.stage.isListening
        Button {
            if busy { listening.stop() } else { listening.listen() }
        } label: {
            Image(systemName: busy ? "waveform" : "ear")
                .font(.system(size: edge * 0.38, weight: .medium))
                .symbolEffect(.variableColor.iterative, isActive: recording && !reduceMotion)
                .foregroundStyle(busy ? Color.wornInk : Color.worn)
                .frame(width: edge, height: edge)
                .contentShape(.circle)
        }
        .buttonStyle(.plain)
        .glassEffect(busy ? .regular.tint(Color.worn).interactive() : .regular.interactive(), in: .circle)
        .accessibilityLabel(said(busy ? "listen.control.stop" : "listen.control.listen"))
        .accessibilityHint(busy ? "" : said("listen.control.hint"))
    }
}

struct HeardCard: View {
    @ScaledMetric private var edge: CGFloat = 168
    @Environment(\.displayScale) private var displayScale

    let song: HeardSong
    @State private var picture: UIImage?

    var body: some View {
        VStack(spacing: 12) {
            Group {
                if let picture {
                    Image(uiImage: picture).resizable().scaledToFill()
                } else {
                    Rectangle().fill(.quaternary)
                        .overlay { Image(systemName: "music.note").font(.largeTitle).foregroundStyle(Color.quiet) }
                }
            }
            .frame(width: edge, height: edge)
            .clipShape(.rect(cornerRadius: 12, style: .continuous))
            .shadow(color: .black.opacity(0.18), radius: 12, y: 6)
            .accessibilityIgnoresInvertColors()
            .accessibilityHidden(true)

            VStack(spacing: 4) {
                Text(song.title)
                    .font(.title3.weight(.semibold))
                    .accessibilityAddTraits(.isHeader)
                if !song.artist.isEmpty {
                    Text(song.artist).font(.body).foregroundStyle(.tint)
                }
                if let detail = detail {
                    Text(detail).font(.subheadline).foregroundStyle(Color.quiet)
                }
                Text(said("listen.named-by", song.by))
                    .font(.caption)
                    .foregroundStyle(Color.quiet)
            }
            .multilineTextAlignment(.center)
            .accessibilityElement(children: .combine)
        }
        .task(id: song.key) {
            guard let data = song.picture else {
                picture = nil
                return
            }
            let pixels = ArtworkBucket.fitting(points: edge, scale: displayScale).rawValue
            picture = try? await Work.aside { ArtworkDecoder.thumbnail(data, edge: pixels) }
        }
    }

    private var detail: String? {
        let parts = [song.album, song.year.map(String.init) ?? ""].filter { !$0.isEmpty }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }
}

struct HeardRow: View {
    let song: HeardSong

    var body: some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text(song.title).titleLines()
                Text([song.artist, song.album].filter { !$0.isEmpty }.joined(separator: " · "))
                    .font(.subheadline)
                    .foregroundStyle(Color.quiet)
                    .titleLines()
            }
            Spacer(minLength: 8)
            Image(systemName: "magnifyingglass").foregroundStyle(Color.quiet).accessibilityHidden(true)
        }
        .contentShape(.rect)
        .accessibilityHint("listen.heard-row.hint")
    }
}
