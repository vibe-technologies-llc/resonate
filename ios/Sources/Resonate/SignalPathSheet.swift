import ResonateLogic
import ResonateNative
import SwiftUI

struct SignalPathSheet: View {
    @Environment(Library.self) private var library
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                if let path = library.signalPath {
                    SignalPathSections(path: path)
                } else {
                    Text("signal.closed")
                        .foregroundStyle(Color.quiet)
                }
            }
            .navigationTitle("signal.title")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(role: .close) { dismiss() }
                }
            }
        }
    }
}

private struct SignalPathSections: View {
    let path: SignalPath

    var body: some View {
        Section("signal.source") {
            SignalRow(headline: path.source.codec, detail: SignalWords.source(path.source))
        }
        Section("signal.processing") {
            if path.stages.isEmpty {
                Text("signal.untouched")
                    .foregroundStyle(Color.quiet)
            }
            ForEach(Array(path.stages.enumerated()), id: \.offset) { _, stage in
                SignalRow(headline: SignalWords.stage(stage), detail: SignalWords.stageDetail(stage, of: path))
            }
        }
        Section("signal.output") {
            Label {
                SignalRow(headline: SignalWords.route(path.route), detail: SignalWords.format(path.route.format))
            } icon: {
                Image(systemName: SignalWords.symbol(path.route))
                    .accessibilityHidden(true)
            }
            SignalRow(
                headline: SignalWords.mode(path.mode),
                detail: SignalWords.modeDetail(path.mode),
                tint: path.mode == .bitPerfect ? Color.worn : .primary
            )
        }
    }
}

private struct SignalRow: View {
    let headline: String
    let detail: String?
    var tint: Color = .primary

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(headline)
                .foregroundStyle(tint)
            if let detail {
                Text(detail)
                    .font(.footnote)
                    .foregroundStyle(Color.quiet)
            }
        }
        .accessibilityElement(children: .combine)
    }
}
