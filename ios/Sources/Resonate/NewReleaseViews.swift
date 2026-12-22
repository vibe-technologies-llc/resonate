import ResonateLogic
import ResonateNative
import SwiftUI

struct HomeNewReleases: View {
    @Environment(Library.self) private var library
    @ScaledMetric(relativeTo: .subheadline) private var edge: CGFloat = 140

    var body: some View {
        let state = library.features.newReleases
        if !state.found.isEmpty {
            Section {
                Shelf(spacing: 14) {
                    ForEach(state.found, id: \.group) { release in
                        NewReleaseCard(release: release, edge: edge, state: state)
                    }
                }
                .listRowInsets(EdgeInsets(top: 8, leading: 0, bottom: 8, trailing: 0))
                .listRowSeparator(.hidden)
            } header: {
                SectionTitle(title: said("new-releases.title")).accessibilityAddTraits(.isHeader)
            }
        }
    }
}

private struct NewReleaseCard: View {
    let release: NewReleaseFound
    let edge: CGFloat
    let state: NewReleasesState

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            NavigationLink(value: Destination.artist(release.artist)) {
                VStack(alignment: .leading, spacing: 6) {
                    UnheldSleeve(group: release.group, covered: release.covered, edge: edge)
                    Text(release.title)
                        .font(.subheadline.weight(.medium))
                        .titleLines()
                    Text(NewReleasesWords.line(release))
                        .font(.caption)
                        .foregroundStyle(Color.quiet)
                        .lineLimit(2)
                }
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            HStack(spacing: 16) {
                Button(NewReleasesWords.want(release), systemImage: "arrow.down.circle") {
                    state.want(release)
                }
                Button(NewReleasesWords.dismiss(release), systemImage: "xmark.circle") {
                    state.dismiss(release)
                }
            }
            .labelStyle(.iconOnly)
            .buttonStyle(.borderless)
            .font(.title3)
        }
        .frame(width: edge, alignment: .leading)
        .contextMenu {
            Button(NewReleasesWords.want(release), systemImage: "arrow.down.circle") { state.want(release) }
            Button(NewReleasesWords.dismiss(release), systemImage: "xmark.circle") { state.dismiss(release) }
        }
    }
}
