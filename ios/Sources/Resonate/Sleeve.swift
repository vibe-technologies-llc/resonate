import ResonateLogic
import SwiftUI

enum Measure {
    static let sectionGap: CGFloat = 12
    static let settingRow: CGFloat = 7
    static let touch: CGFloat = 44
    static let fieldCorner: CGFloat = 12
    static let gutter: CGFloat = 16
    static let songCover: CGFloat = 46
    static let songRow: CGFloat = 5
    static let smallCorner: CGFloat = 6
    static let coverCorner: CGFloat = 8
}

extension HeadlineScale {
    var font: Font {
        switch self {
        case .grand: .largeTitle.weight(.heavy)
        case .broad: .title.weight(.heavy)
        case .plain: .title2.weight(.heavy)
        }
    }
}

extension Text {
    func headline(for title: String) -> some View {
        font(HeadlineScale.of(title).font).tracking(-0.6).fixedSize(horizontal: false, vertical: true)
    }
}

extension View {
    func spec() -> some View {
        font(.caption.weight(.medium).monospacedDigit())
    }

    func figure() -> some View {
        font(.footnote.monospacedDigit()).secondaryInk()
    }

    func songRowInsets() -> some View {
        listRowInsets(.vertical, Measure.songRow).listRowSeparator(.hidden)
    }

    func bareRow() -> some View {
        listRowBackground(Color.clear).listRowSeparator(.hidden)
    }
}

struct Dissolving: ViewModifier {
    let beside: Bool

    func body(content: Content) -> some View {
        if beside {
            content
                .mask(LinearGradient(stops: Self.stops, startPoint: .top, endPoint: .bottom))
                .mask(LinearGradient(stops: Self.stops, startPoint: .leading, endPoint: .trailing))
        } else {
            content.mask(LinearGradient(stops: Self.stops, startPoint: .top, endPoint: .bottom))
        }
    }

    static let stops = SleeveFade.stops.map { Gradient.Stop(color: .black.opacity($0.strength), location: $0.location) }
}

struct SleeveCover<Artwork: View>: View {
    let beside: Bool
    @ViewBuilder let artwork: Artwork

    var body: some View {
        Color.clear
            .overlay { artwork.scaledToFill() }
            .clipped()
            .modifier(Dissolving(beside: beside))
            .visualEffect { content, proxy in
                let pulled = max(0, proxy.frame(in: .scrollView).minY)
                return content.scaleEffect(1 + pulled / max(proxy.size.height, 1), anchor: .bottom)
            }
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}

struct SleeveArrangement: Layout {
    private static let between: CGFloat = 24

    let shape: SleeveShape

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.replacingUnspecifiedDimensions().width
        let cover = shape.cover(within: Double(width))
        let words = words(subviews, within: width, beside: cover.width)
        return CGSize(width: width, height: shape.beside ? max(cover.height, words.height) : cover.height - rise(cover.height) + words.height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        guard subviews.count == 2 else { return }
        let cover = shape.cover(within: Double(bounds.width))
        let words = words(subviews, within: bounds.width, beside: cover.width)

        subviews[0].place(at: bounds.origin, proposal: ProposedViewSize(width: cover.width, height: cover.height))
        if shape.beside {
            subviews[1].place(
                at: CGPoint(x: bounds.minX + cover.width + Self.between, y: bounds.maxY - words.height),
                proposal: ProposedViewSize(words)
            )
        } else {
            subviews[1].place(at: CGPoint(x: bounds.minX, y: bounds.minY + cover.height - rise(cover.height)), proposal: ProposedViewSize(words))
        }
    }

    private func rise(_ height: Double) -> Double {
        shape.wordsRise(over: height)
    }

    private func words(_ subviews: Subviews, within width: CGFloat, beside cover: Double) -> CGSize {
        let room = shape.beside ? width - cover - Self.between : width
        guard subviews.count == 2 else { return .zero }
        return CGSize(width: room, height: subviews[1].sizeThatFits(ProposedViewSize(width: room, height: nil)).height)
    }
}

struct SleeveHeader<Artwork: View>: View {
    @Environment(\.horizontalSizeClass) private var horizontal
    @Environment(\.verticalSizeClass) private var vertical
    @Environment(\.dynamicTypeSize) private var typeSize
    let title: String
    let subtitle: String
    let summary: String
    var spec: String?
    var openSubtitle: (() -> Void)?
    let playable: Bool
    var offersPlayback = true
    let play: () -> Void
    let shuffle: (() -> Void)?
    @ViewBuilder let artwork: () -> Artwork
    @State private var acted = 0

    var body: some View {
        let shape = SleeveShape.of(
            horizontal: SizeClass(horizontal),
            vertical: SizeClass(vertical),
            accessibilityText: typeSize.isAccessibilitySize
        )
        SleeveArrangement(shape: shape) {
            SleeveCover(beside: shape.beside, artwork: artwork)
            words
        }
        .sensoryFeedback(.success, trigger: acted)
        .listRowInsets(EdgeInsets())
        .bareRow()
    }

    private var words: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title)
                .headline(for: title)
                .accessibilityAddTraits(.isHeader)
            if !subtitle.isEmpty { credited }
            VStack(alignment: .leading, spacing: 3) {
                Text(summary).font(.footnote).secondaryInk()
                if let spec, !spec.isEmpty { Text(SpecLine.inOrder(spec)).spec().secondaryInk() }
            }
            .padding(.top, 4)
            if offersPlayback {
                PlaybackButtons(play: { act(play) }, shuffle: shuffle.map { shuffle in { act(shuffle) } })
                    .disabled(!playable)
                    .padding(.top, 12)
            }
        }
        .multilineTextAlignment(.leading)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, Measure.gutter)
        .padding(.bottom, 14)
    }

    @ViewBuilder
    private var credited: some View {
        if let openSubtitle {
            Button(action: openSubtitle) {
                HStack(spacing: 5) {
                    Text(subtitle)
                    Image(systemName: "chevron.forward")
                        .font(.footnote.weight(.bold))
                        .secondaryInk()
                        .accessibilityHidden(true)
                }
                .font(.title3.weight(.semibold))
                .frame(minHeight: 44)
                .contentShape(.rect)
                .padding(.vertical, -9)
            }
            .buttonStyle(.plain)
        } else {
            Text(subtitle).font(.title3.weight(.semibold)).secondaryInk()
        }
    }

    private func act(_ action: () -> Void) {
        acted += 1
        action()
    }
}

extension EnvironmentValues {
    @Entry var coverGround = false
}

struct SleevePage: ViewModifier {
    @Environment(\.horizontalSizeClass) private var horizontal
    @Environment(\.verticalSizeClass) private var vertical
    @Environment(\.dynamicTypeSize) private var typeSize
    let title: String
    @State private var place = SleeveTitlePlace.below
    @State private var barHeight = 0.0

    func body(content: Content) -> some View {
        let shape = SleeveShape.of(
            horizontal: SizeClass(horizontal),
            vertical: SizeClass(vertical),
            accessibilityText: typeSize.isAccessibilitySize
        )
        content
            .environment(\.coverGround, true)
            .scrollEdgeEffectHidden(place == .below, for: .top)
            .ignoresSafeArea(.container, edges: .top)
            .onScrollGeometryChange(for: SleeveTitlePlace.self) { [barHeight] geometry in
                shape.titlePlace(
                    scrolled: Double(geometry.contentOffset.y),
                    within: Double(geometry.containerSize.width),
                    under: barHeight
                )
            } action: { _, now in
                place = now
            }
            .onGeometryChange(for: Double.self) { Double($0.safeAreaInsets.top) } action: { barHeight = $0 }
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .principal) {
                    Text(title)
                        .font(.headline)
                        .lineLimit(1)
                        .opacity(place == .passed ? 1 : 0)
                        .motion(.smooth, value: place)
                        .accessibilityHidden(place != .passed)
                }
            }
    }
}

struct PlaybackButtons: View {
    let play: () -> Void
    let shuffle: (() -> Void)?

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 12) { buttons }
            VStack(alignment: .leading, spacing: 12) { buttons }
        }
    }

    @ViewBuilder
    private var buttons: some View {
        PrimaryAction(title: said("common.play"), symbol: "play.fill", action: play)
        if let shuffle { RoundAction(title: said("common.shuffle"), symbol: "shuffle", action: shuffle) }
    }
}

struct PrimaryAction: View {
    @Environment(\.isEnabled) private var enabled
    @ScaledMetric(relativeTo: .headline) private var height: CGFloat = 48
    let title: String
    let symbol: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 8) {
                Image(systemName: symbol).accessibilityHidden(true)
                Text(title).fixedSize(horizontal: false, vertical: true)
            }
            .font(.headline)
            .foregroundStyle(Color.wornInk)
            .padding(.horizontal, 28)
            .frame(minWidth: 132, minHeight: height)
            .background(Color.worn, in: .capsule)
            .contentShape(.capsule)
        }
        .buttonStyle(.pressed)
        .accessibilityLabel(title)
        .opacity(enabled ? 1 : 0.5)
    }
}

struct RoundAction: View {
    private static let largest: CGFloat = 72

    @Environment(\.isEnabled) private var enabled
    @ScaledMetric(relativeTo: .headline) private var height: CGFloat = 48
    let title: String
    let symbol: String
    let action: () -> Void

    var body: some View {
        let edge = min(height, Self.largest)
        Button(action: action) {
            Image(systemName: symbol)
                .font(.headline)
                .foregroundStyle(.primary)
                .frame(width: edge, height: edge)
                .background(.quaternary, in: .circle)
                .contentShape(.circle)
                .accessibilityHidden(true)
        }
        .buttonStyle(.pressed)
        .accessibilityLabel(title)
        .accessibilityShowsLargeContentViewer { Label(title, systemImage: symbol) }
        .opacity(enabled ? 1 : 0.5)
    }
}

struct PressedStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.opacity(configuration.isPressed ? 0.65 : 1)
    }
}

extension ButtonStyle where Self == PressedStyle {
    static var pressed: PressedStyle { PressedStyle() }
}

struct SectionTitle: View {
    let title: String
    var opens = false

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 5) {
            Text(title)
                .font(.title3.weight(.bold))
                .tracking(-0.2)
                .foregroundStyle(Color.primary)
                .fixedSize(horizontal: false, vertical: true)
            if opens {
                Image(systemName: "chevron.forward")
                    .font(.footnote.weight(.bold))
                    .foregroundStyle(Color.quiet)
                    .accessibilityHidden(true)
            }
        }
        .textCase(nil)
        .multilineTextAlignment(.leading)
        .frame(maxWidth: .infinity, minHeight: opens ? 44 : nil, alignment: .leading)
        .contentShape(.rect)
        .padding(.vertical, opens ? -8 : 0)
    }
}

extension View {
    func sectionTitleRow(first: Bool = false) -> some View {
        listRowInsets(EdgeInsets(top: first ? 8 : 26, leading: Measure.gutter, bottom: 8, trailing: Measure.gutter))
            .bareRow()
            .environment(\.defaultMinListRowHeight, 1)
    }
}
