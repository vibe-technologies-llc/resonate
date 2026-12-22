import ResonateLogic
import ResonateNative
import SwiftUI

struct MusicbrainzCopyView: View {
    @Environment(Library.self) private var library
    @Environment(\.scenePhase) private var phase
    @State private var removing = false

    var body: some View {
        let features = library.features
        let keeping = features.syncConfig?.musicbrainzCopy ?? false
        let reading = MusicbrainzCopyReading(features.musicbrainzCopy, keeping: keeping)
        let receiving = features.musicbrainzCopy?.standing == .receiving
        ThemedForm {
            Section("musicbrainz.copy.state.header") {
                VStack(alignment: .leading, spacing: 4) {
                    Text(reading.headline)
                    ForEach(reading.details, id: \.self) { line in
                        Text(line).font(.caption).foregroundStyle(Color.quiet)
                    }
                }
                .accessibilityElement(children: .combine)
            }
            if let progress = reading.progress {
                Section("musicbrainz.copy.progress.header") {
                    VStack(alignment: .leading, spacing: 6) {
                        ProgressView(value: progress.received, total: progress.total)
                            .accessibilityLabel("musicbrainz.copy.receiving")
                            .accessibilityValue(progress.spoken)
                        Text(progress.sizes + " · " + progress.percent)
                            .font(.caption)
                            .foregroundStyle(Color.quiet)
                            .monospacedDigit()
                            .accessibilityHidden(true)
                    }
                }
            }
            Section {
                SyncSwitch(
                    title: said("musicbrainz.copy.keep"),
                    detail: said(keeping ? "musicbrainz.copy.keep.on" : "musicbrainz.copy.keep.off"),
                    choice: \.musicbrainzCopy
                )
            } footer: {
                Text("musicbrainz.copy.keep.footer")
            }
            if reading.removable {
                Section {
                    Button("musicbrainz.copy.remove", role: .destructive) { removing = true }
                }
            }
        }
        .navigationTitle("settings.musicbrainz-copy.title")
        .confirmationDialog("musicbrainz.copy.remove.confirm", isPresented: $removing, titleVisibility: .visible) {
            Button("musicbrainz.copy.remove", role: .destructive) { features.removeMusicbrainzCopy() }
        } message: {
            Text("musicbrainz.copy.remove.confirm.message")
        }
        .task(id: "\(receiving):\(phase == .active)") {
            guard phase == .active else { return }
            await features.followMusicbrainzCopy()
        }
    }
}
