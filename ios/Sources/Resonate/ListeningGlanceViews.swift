import ResonateLogic
import ResonateNative
import SwiftUI

struct HomeListeningGlance: View {
    let feed: HomeFeed

    var body: some View {
        Section {
            ListeningGlanceLink(glance: feed.glance)
        } header: {
            SeeAllPageHeader(title: said("glance.title"), more: true, page: .statistics)
        }
    }
}

private struct ListeningGlanceLink: View {
    let glance: ListeningGlance?

    var body: some View {
        ScrollView(.horizontal) {
            NavigationLink(value: Destination.statistics) {
                ListeningGlanceCard(read: glance)
                    .containerRelativeFrame(.horizontal)
            }
            .buttonStyle(.plain)
        }
        .scrollDisabled(true)
        .scrollIndicators(.hidden)
        .listRowInsets(.horizontal, 0)
    }
}

private struct ListeningGlanceCard: View {
    private static var readingLabel: String { said("statistics.reading") }
    private static var unread: ListeningGlance { ListeningGlance.unread() }

    @Environment(\.horizontalSizeClass) private var horizontal
    @Environment(\.dynamicTypeSize) private var typeSize
    let read: ListeningGlance?

    var body: some View {
        let glance = read ?? Self.unread
        arranged(glance)
            .padding(18)
            .frame(maxWidth: .infinity, alignment: .leading)
            .tileGround()
            .padding(.horizontal, Measure.gutter)
            .redacted(reason: read == nil ? .placeholder : [])
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(read == nil ? Self.readingLabel : glance.spoken)
            .accessibilityHint("glance.open.hint")
    }

    @ViewBuilder
    private func arranged(_ glance: ListeningGlance) -> some View {
        let drawsWeek = glance.standing != .restingThisWeek
        switch ListeningGlanceArrangement.of(horizontal: SizeClass(horizontal), accessibilityText: typeSize.isAccessibilitySize) {
        case .stacked:
            VStack(alignment: .leading, spacing: 18) {
                ListeningGlanceHeadline(glance: glance)
                if drawsWeek { ListeningWeek(glance: glance) }
                ListeningFacts(facts: glance.facts)
            }
        case .beside:
            HStack(alignment: .bottom, spacing: 32) {
                VStack(alignment: .leading, spacing: 18) {
                    ListeningGlanceHeadline(glance: glance)
                    ListeningFacts(facts: glance.facts)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                if drawsWeek {
                    ListeningWeek(glance: glance).frame(maxWidth: .infinity)
                }
            }
        }
    }
}

private struct ListeningGlanceHeadline: View {
    let glance: ListeningGlance

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(glance.headline)
                    .font(glance.standing == .nothingHeard ? .title3.bold() : .title.bold())
                    .monospacedDigit()
                if glance.standing != .nothingHeard {
                    Text(glance.eyebrow)
                        .font(.subheadline)
                        .foregroundStyle(Color.quiet)
                }
            }
            Text(glance.detail)
                .font(.subheadline)
                .foregroundStyle(Color.quiet)
        }
        .fixedSize(horizontal: false, vertical: true)
    }
}

private struct ListeningWeek: View {
    private static let widestBar: CGFloat = 28
    private static let quietOpacity = 0.42
    private static let quietOpacityUnderContrast = 0.7
    private static let emptyOpacity = 0.12

    @Environment(\.colorSchemeContrast) private var contrast
    @ScaledMetric(relativeTo: .caption) private var height: CGFloat = 76
    let glance: ListeningGlance

    var body: some View {
        HStack(alignment: .bottom, spacing: 0) {
            ForEach(glance.week) { day in
                VStack(spacing: 8) {
                    bar(of: day)
                    Text(day.starts, format: .dateTime.weekday(.narrow))
                        .font(.caption2.weight(day.isToday ? .bold : .medium))
                        .foregroundStyle(day.isToday ? Color.primary : Color.quiet)
                }
                .frame(maxWidth: .infinity)
            }
        }
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
    }

    private func bar(of day: ListeningGlance.Day) -> some View {
        let share = glance.tallestMs == 0 ? 0 : Double(day.listenedMs) / Double(glance.tallestMs)
        return Capsule()
            .fill(Color.primary.opacity(Self.emptyOpacity))
            .overlay(alignment: .bottom) {
                Capsule()
                    .fill(fill(of: day))
                    .frame(height: day.listenedMs == 0 ? 0 : max(height * share, Self.widestBar))
            }
            .frame(width: Self.widestBar, height: height)
    }

    private func fill(of day: ListeningGlance.Day) -> Color {
        if day.isToday { return Color.worn }
        return Color.worn.opacity(contrast == .increased ? Self.quietOpacityUnderContrast : Self.quietOpacity)
    }
}

private struct ListeningFacts: View {
    private static let shownBeside = 3

    @Environment(\.dynamicTypeSize) private var typeSize
    let facts: [ListeningGlance.Fact]

    var body: some View {
        if !facts.isEmpty {
            if typeSize.isAccessibilitySize {
                VStack(alignment: .leading, spacing: 12) {
                    ForEach(facts) { ListeningFactView(fact: $0) }
                }
            } else {
                HStack(alignment: .top, spacing: 12) {
                    ForEach(facts.prefix(Self.shownBeside)) { fact in
                        ListeningFactView(fact: fact).frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
            }
        }
    }
}

private struct ListeningFactView: View {
    let fact: ListeningGlance.Fact

    var body: some View {
        VStack(alignment: .leading, spacing: 1) {
            Text(fact.value)
                .font(.subheadline.weight(.semibold))
            Text(fact.caption)
                .font(.caption)
                .foregroundStyle(Color.quiet)
        }
        .fixedSize(horizontal: false, vertical: true)
    }
}
