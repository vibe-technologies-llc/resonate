import ResonateNative
import SwiftUI

struct MosaicArtwork<Tile: View>: View {
    private static var tilesASide: Int { 2 }
    private static var markShare: CGFloat { 0.2 }
    private static var centredShare: CGFloat { 0.3 }
    private static var nameShare: CGFloat { 0.1 }
    private static var insetShare: CGFloat { 0.09 }
    private static var letteredFrom: CGFloat { 100 }
    private static var nameLines: Int { 3 }

    let count: Int
    let mark: String
    let name: String
    let corner: CGFloat
    let tile: (Int, CGFloat) -> Tile

    init(count: Int, mark: String, name: String, corner: CGFloat = 12, tile: @escaping (Int, CGFloat) -> Tile) {
        self.count = count
        self.mark = mark
        self.name = name
        self.corner = corner
        self.tile = tile
    }

    var body: some View {
        GeometryReader { proxy in
            drawn(side: min(proxy.size.width, proxy.size.height))
        }
        .aspectRatio(1, contentMode: .fit)
        .clipShape(.rect(cornerRadius: corner, style: .continuous))
        .accessibilityIgnoresInvertColors()
        .accessibilityHidden(true)
    }

    @ViewBuilder
    private func drawn(side: CGFloat) -> some View {
        switch count {
        case 0:
            if corner == 0, name.isEmpty { centred(side: side) } else { lettered(side: side) }
        case 1:
            tile(0, side)
                .frame(width: side, height: side)
        default:
            let edge = side / CGFloat(Self.tilesASide)
            Grid(horizontalSpacing: 0, verticalSpacing: 0) {
                ForEach(0..<Self.tilesASide, id: \.self) { row in
                    GridRow {
                        ForEach(0..<Self.tilesASide, id: \.self) { column in
                            let at = row * Self.tilesASide + column
                            tile(at < count ? at : Self.tilesASide * Self.tilesASide - 1 - at, edge)
                                .frame(width: edge, height: edge)
                        }
                    }
                }
            }
        }
    }

    private func centred(side: CGFloat) -> some View {
        Image(systemName: mark)
            .resizable()
            .scaledToFit()
            .frame(width: side * Self.centredShare, height: side * Self.centredShare)
            .foregroundStyle(Color.worn.opacity(0.55))
            .accessibilityHidden(true)
            .frame(width: side, height: side)
            .background(.quaternary)
    }

    private func lettered(side: CGFloat) -> some View {
        let markSide = side * Self.markShare
        return VStack(alignment: .leading, spacing: 0) {
            Image(systemName: mark)
                .resizable()
                .scaledToFit()
                .frame(width: markSide, height: markSide, alignment: .topLeading)
                .foregroundStyle(.tertiary)
                .accessibilityHidden(true)
            Spacer(minLength: 0)
            if side >= Self.letteredFrom, !name.isEmpty {
                Text(name)
                    .font(.system(size: side * Self.nameShare, weight: .semibold))
                    .lineLimit(Self.nameLines)
                    .foregroundStyle(Color.quiet)
            }
        }
        .padding(side * Self.insetShare)
        .frame(width: side, height: side, alignment: .topLeading)
        .background(.quaternary)
    }
}

extension MosaicArtwork where Tile == ArtworkView {
    init(covers: [Track], mark: String, name: String, corner: CGFloat = 12) {
        self.init(count: covers.count, mark: mark, name: name, corner: corner) { at, _ in
            ArtworkView(track: covers[at], corner: 0)
        }
    }
}
