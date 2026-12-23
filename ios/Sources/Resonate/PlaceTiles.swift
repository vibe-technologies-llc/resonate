import ResonateLogic
import ResonateNative
import SwiftUI

enum TileLook {
    static let corner: CGFloat = 18
    static let padding: CGFloat = 14
    static let between: CGFloat = 12
    static let ground = Color.primary.opacity(0.07)
}

extension View {
    func tileGround() -> some View {
        let shape = RoundedRectangle(cornerRadius: TileLook.corner, style: .continuous)
        return background(TileLook.ground, in: shape)
            .clipShape(shape)
            .contentShape(shape)
    }
}

struct TileGrid<Tiles: View>: View {
    @Environment(\.dynamicTypeSize) private var typeSize
    @ScaledMetric(relativeTo: .subheadline) private var narrowest: CGFloat = 150
    @ViewBuilder let tiles: Tiles

    var body: some View {
        let column = typeSize.isAccessibilitySize
            ? GridItem(.flexible())
            : GridItem(.adaptive(minimum: narrowest), spacing: TileLook.between, alignment: .top)
        LazyVGrid(columns: [column], alignment: .leading, spacing: TileLook.between) { tiles }
            .listRowSeparator(.hidden)
    }
}

private struct PlaceTile: View {
    @ScaledMetric(relativeTo: .subheadline) private var height: CGFloat = 80
    let title: String
    let symbol: String
    let cover: Track?

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Image(systemName: symbol)
                .font(.body.weight(.semibold))
                .accessibilityHidden(true)
            Spacer(minLength: 0)
            Text(title)
                .font(.subheadline.weight(.semibold))
                .titleLines(2)
                .multilineTextAlignment(.leading)
        }
        .foregroundStyle(.primary)
        .padding(TileLook.padding)
        .frame(maxWidth: .infinity, minHeight: height, alignment: .leading)
        .background(alignment: .trailing) { PlaceTileCover(cover: cover, symbol: symbol) }
        .tileGround()
    }
}

private struct PlaceTileCover: View {
    private static let dissolve = Gradient(stops: [
        Gradient.Stop(color: .clear, location: 0),
        Gradient.Stop(color: .black.opacity(0.1), location: 0.25),
        Gradient.Stop(color: .black.opacity(0.85), location: 0.65),
        Gradient.Stop(color: .black, location: 0.85),
    ])

    private static let ghostInset: CGFloat = 4

    @ScaledMetric(relativeTo: .subheadline) private var ghost: CGFloat = 44
    let cover: Track?
    let symbol: String

    var body: some View {
        if let cover {
            ArtworkView(track: cover, corner: 0)
                .aspectRatio(1, contentMode: .fit)
                .mask {
                    LinearGradient(gradient: Self.dissolve, startPoint: .leading, endPoint: .trailing)
                        .flipsForRightToLeftLayoutDirection(true)
                }
                .allowsHitTesting(false)
                .accessibilityHidden(true)
        } else {
            Image(systemName: symbol)
                .resizable()
                .scaledToFit()
                .fontWeight(.semibold)
                .foregroundStyle(Color.primary.opacity(0.08))
                .frame(width: ghost, height: ghost)
                .padding(.trailing, Self.ghostInset)
                .allowsHitTesting(false)
                .accessibilityHidden(true)
        }
    }
}

struct LibraryPlaces: View {
    @Environment(Library.self) private var library

    var body: some View {
        let covers = library.features.home.placeCovers
        TileGrid {
            place(said("favourites.title"), symbol: "heart", cover: library.favouriteTracks.first, destination: .favourites)
            ForEach(SuggestedMix.searchBrowse) { mix in
                place(mix.title, symbol: mix.mark, cover: covers[mix.id], destination: .mix(mix.id))
            }
            place(said("wanted.title"), symbol: "bookmark", cover: nil, destination: .wanted)
        }
    }

    private func place(_ title: String, symbol: String, cover: Track?, destination: Destination) -> some View {
        NavigationLink(value: destination) { PlaceTile(title: title, symbol: symbol, cover: cover) }
            .buttonStyle(.pressed)
            .navigationLinkIndicatorVisibility(.hidden)
            .simultaneousGesture(TapGesture().onEnded { Keyboard.stow() })
    }
}

struct TogetherTile: View {
    @ScaledMetric(relativeTo: .subheadline) private var symbolRow: CGFloat = 26
    let title: String
    let detail: String
    let symbol: String
    let destination: Destination

    var body: some View {
        NavigationLink(value: destination) {
            VStack(alignment: .leading, spacing: 3) {
                Image(systemName: symbol)
                    .font(.title3.weight(.semibold))
                    .frame(height: symbolRow, alignment: .leading)
                    .padding(.bottom, 10)
                    .accessibilityHidden(true)
                Text(title).font(.subheadline.weight(.semibold)).titleLines(2)
                Text(detail)
                    .font(.caption)
                    .foregroundStyle(Color.quiet)
                    .reservedLines(2)
            }
            .foregroundStyle(.primary)
            .multilineTextAlignment(.leading)
            .padding(TileLook.padding)
            .frame(maxWidth: .infinity, alignment: .leading)
            .tileGround()
            .accessibilityElement(children: .combine)
        }
        .buttonStyle(.pressed)
        .navigationLinkIndicatorVisibility(.hidden)
    }
}
