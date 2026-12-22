import ResonateLogic
import ResonateNative
import SwiftUI
import UIKit

struct ArtworkLoad: Equatable {
    let track: UInt64?
    let served: String?
    let revision: UInt64
    let generation: Int
    let portrait: String?
    let portraitGeneration: Int
    let bucket: ArtworkBucket?
}

struct ArtworkView: View {
    private static let settlesWithin: Duration = .milliseconds(300)

    @Environment(Library.self) private var library
    @Environment(\.displayScale) private var displayScale
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.scenePhase) private var phase
    let track: Track?
    var corner: CGFloat = 12
    var circle = false
    var portrait = false
    var handsOver = false
    var lettered: String?
    @State private var image: UIImage?
    @State private var pictured: String?
    @State private var leaving: UIImage?
    @State private var face = 1
    @State private var bucket: ArtworkBucket?
    @State private var wanted: ArtworkBucket?

    init(
        track: Track?,
        corner: CGFloat = 12,
        circle: Bool = false,
        portrait: Bool = false,
        handsOver: Bool = false,
        lettered: String? = nil
    ) {
        self.track = track
        self.corner = corner
        self.circle = circle
        self.portrait = portrait || circle
        self.handsOver = handsOver
        self.lettered = lettered
        let latest = portrait || circle ? nil : ShownArtwork.latest(for: track)
        _image = State(initialValue: latest)
        _pictured = State(initialValue: latest == nil ? nil : track?.pictureKey)
    }

    var body: some View {
        Rectangle()
            .fill(.quaternary)
            .overlay { if image == nil { ArtworkStandIn(circle: circle, lettered: lettered) } }
            .overlay {
                if let leaving {
                    Image(uiImage: leaving)
                        .resizable()
                        .scaledToFill()
                }
            }
            .overlay {
                ZStack {
                    if let image {
                        Image(uiImage: image)
                            .resizable()
                            .scaledToFill()
                            .id(face)
                            .zIndex(Double(face))
                            .transition(.opacity)
                    }
                }
            }
            .modifier(ArtworkClip(circle: circle, corner: corner))
        .onGeometryChange(for: CGFloat.self) { proxy in
            max(proxy.size.width, proxy.size.height)
        } action: { edge in
            measured(ArtworkBucket.fitting(points: edge, scale: displayScale))
        }
        .task(id: load) { await show(load) }
        .task(id: wanted) { await grow(to: wanted) }
        .accessibilityIgnoresInvertColors()
        .accessibilityHidden(true)
    }

    private var portraitMbid: String? {
        guard portrait, let mbid = track?.artistMbid, !mbid.isEmpty else { return nil }
        return mbid
    }

    private var load: ArtworkLoad {
        let features = library.features
        return ArtworkLoad(
            track: track?.id,
            served: track?.isUncatalogued == true ? track?.uri : nil,
            revision: track?.artRevision ?? 0,
            generation: track.map { $0.isUncatalogued ? features.servedGeneration : features.artGeneration(of: $0.id) } ?? 0,
            portrait: portraitMbid,
            portraitGeneration: portraitMbid.map(features.portraitGeneration(of:)) ?? 0,
            bucket: bucket
        )
    }

    private func measured(_ fitting: ArtworkBucket) {
        guard let shown = bucket, image != nil else {
            bucket = fitting
            wanted = nil
            if image == nil, let held = held(at: fitting) {
                image = held
                pictured = track?.pictureKey
            }
            return
        }
        guard fitting.rawValue > shown.rawValue else {
            wanted = nil
            return
        }
        if let held = held(at: fitting) {
            bucket = fitting
            wanted = nil
            image = held
        } else {
            wanted = fitting
        }
    }

    private func grow(to target: ArtworkBucket?) async {
        guard let target else { return }
        try? await Task.sleep(for: Self.settlesWithin)
        guard !Task.isCancelled else { return }
        bucket = target
    }

    private func held(at bucket: ArtworkBucket) -> UIImage? {
        guard let track else { return nil }
        return heldPortrait(at: bucket) ?? library.features.cachedArtwork(track, bucket: bucket)
    }

    private func heldPortrait(at bucket: ArtworkBucket) -> UIImage? {
        portraitMbid.flatMap { library.features.cachedPortrait($0, bucket: bucket) }
    }

    private func show(_ load: ArtworkLoad) async {
        guard let bucket = load.bucket else { return }
        guard let track else {
            image = nil
            return
        }
        let features = library.features
        let portraitOwed = load.portrait.flatMap { mbid in
            heldPortrait(at: bucket) == nil && !features.lacksPortrait(mbid) ? mbid : nil
        }
        if let held = held(at: bucket) {
            if image !== held { present(held, of: track) }
            if portraitOwed == nil { return }
        }
        var shown: UIImage?

        if let portraitOwed { shown = await features.portrait(portraitOwed, bucket: bucket) }
        let portrayed = shown != nil
        if shown == nil { shown = await features.artwork(track, bucket: bucket) }

        guard !Task.isCancelled else { return }
        if image == nil, shown != nil {
            withAnimation(MotionRendering.of(.arrival, reduceMotion: reduceMotion, sceneActive: phase == .active).animation(Arrival.animation)) {
                image = shown
            }
            pictured = track.pictureKey
        } else if image !== shown {
            present(shown, of: track)
        }
        if let shown, !portrayed { ShownArtwork.keep(shown, for: track) }
    }

    private func present(_ shown: UIImage?, of track: Track) {
        let anotherSong = SongChange(from: pictured, to: track.pictureKey).handsOver
        pictured = shown == nil ? nil : track.pictureKey
        if phase != .active { leaving = nil }
        let rendering = MotionRendering.of(.handover, reduceMotion: reduceMotion, sceneActive: phase == .active)
        guard handsOver, anotherSong, let current = image, rendering == .animated else {
            image = shown
            return
        }
        leaving = shown == nil ? nil : current
        let handedOver = face + 1
        withAnimation(Handover.animation, completionCriteria: .logicallyComplete) {
            image = shown
            face = handedOver
        } completion: {
            if face == handedOver { leaving = nil }
        }
    }
}

private struct ArtworkStandIn: View {
    private static let share: CGFloat = 0.72

    let circle: Bool
    let lettered: String?

    var body: some View {
        if let initial = lettered?.first(where: { $0.isLetter || $0.isNumber }) {
            GeometryReader { room in
                Text(String(initial).uppercased())
                    .font(.system(size: room.size.width * Self.share, weight: .heavy))
                    .foregroundStyle(Color.worn.opacity(0.55))
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            .accessibilityHidden(true)
        } else {
            Image(systemName: circle ? "person.fill" : "music.note")
                .font(.title2)
                .foregroundStyle(Color.quiet)
                .accessibilityHidden(true)
        }
    }
}

struct ArtworkClip: ViewModifier {
    let circle: Bool
    let corner: CGFloat

    func body(content: Content) -> some View {
        if circle {
            content.clipShape(.circle)
        } else {
            content.clipShape(.rect(cornerRadius: corner, style: .continuous))
        }
    }
}

@MainActor
enum ShownArtwork {
    private static let budget = 64 * 1024 * 1024

    private final class Shown {
        let revision: UInt64
        let image: UIImage

        init(revision: UInt64, image: UIImage) {
            self.revision = revision
            self.image = image
        }
    }

    private static let kept: NSCache<NSNumber, Shown> = {
        let cache = NSCache<NSNumber, Shown>()
        cache.totalCostLimit = budget
        return cache
    }()

    static func latest(for track: Track?) -> UIImage? {
        guard let track, !track.isUncatalogued, let shown = kept.object(forKey: NSNumber(value: track.id)), shown.revision == track.artRevision else {
            return nil
        }
        return shown.image
    }

    static func keep(_ image: UIImage, for track: Track) {
        guard !track.isUncatalogued else { return }
        let key = NSNumber(value: track.id)
        if let held = kept.object(forKey: key), held.revision == track.artRevision, edge(of: held.image) >= edge(of: image) {
            return
        }
        kept.setObject(Shown(revision: track.artRevision, image: image), forKey: key, cost: ArtworkDecoder.cost(of: image))
    }

    private static func edge(of image: UIImage) -> CGFloat {
        max(image.size.width, image.size.height) * image.scale
    }
}

enum Backdrop {
    private static let sampleEdge = 32
    private static let opaqueEnough: UInt8 = 128
    private static let linearOfByte: [Float] = (0...255).map { byte in
        let encoded = Float(byte) / 255
        return encoded <= 0.04045 ? encoded / 12.92 : Float(pow((Double(encoded) + 0.055) / 1.055, 2.4))
    }

    static func palette(of image: UIImage, accent: SIMD3<Float>) async -> Palette {
        await Task.detached(priority: .utility) { sampled(image) ?? .around(accent: accent) }.value
    }

    private static func sampled(_ image: UIImage) -> Palette? {
        labPixels(of: image).flatMap(Palette.sampled(from:))
    }

    private static func labPixels(of image: UIImage) -> [SIMD3<Float>]? {
        guard let source = image.cgImage, let space = CGColorSpace(name: CGColorSpace.sRGB) else { return nil }
        let edge = sampleEdge
        var bytes = [UInt8](repeating: 0, count: edge * edge * 4)

        let drawn = bytes.withUnsafeMutableBytes { buffer -> Bool in
            guard let context = CGContext(
                data: buffer.baseAddress,
                width: edge,
                height: edge,
                bitsPerComponent: 8,
                bytesPerRow: edge * 4,
                space: space,
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
            ) else { return false }
            context.interpolationQuality = .medium
            context.draw(source, in: CGRect(x: 0, y: 0, width: edge, height: edge))
            return true
        }
        guard drawn else { return nil }

        return stride(from: 0, to: bytes.count, by: 4).compactMap { at in
            let alpha = bytes[at + 3]
            guard alpha >= opaqueEnough else { return nil }
            let rgb = SIMD3<Float>(
                linearOfByte[unpremultiplied(bytes[at], alpha)],
                linearOfByte[unpremultiplied(bytes[at + 1], alpha)],
                linearOfByte[unpremultiplied(bytes[at + 2], alpha)]
            )
            return Oklab.lab(fromLinear: rgb)
        }
    }

    private static func unpremultiplied(_ channel: UInt8, _ alpha: UInt8) -> Int {
        min(Int(channel) * 255 / Int(alpha), 255)
    }
}

struct FavouriteButton: View {
    @Environment(Library.self) private var library
    @Environment(Navigation.self) private var navigation
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let track: Track
    @State private var starred = 0

    var body: some View {
        if !track.isServed {
            heart
        } else if library.features.served.keepsFavourites(of: track) {
            ServedStar(uri: track.uri, title: track.title, favourite: track.favourite)
                .id(track.uri)
        }
    }

    private var heart: some View {
        let favourite = library.isFavourite(track)
        return Button {
            navigation.feelHeart()
            if !favourite { starred += 1 }
            withAnimation(MotionRendering.of(.flip, reduceMotion: reduceMotion, sceneActive: true).animation(Flip.animation)) {
                library.setFavourite(track, !favourite)
            }
        } label: {
            Image(systemName: favourite ? "heart.fill" : "heart")
                .foregroundStyle(favourite ? Color.worn : Color.secondary)
                .contentTransition(reduceMotion ? .identity : .symbolEffect(.replace))
                .symbolEffect(.bounce, value: reduceMotion ? 0 : starred)
                .touchTarget()
                .buttonShape()
        }
        .buttonStyle(.plain)
        .accessibilityLabel(said(favourite ? "favourite.remove" : "favourite.add"))
        .accessibilityInputLabels([
            said("favourite.input.favourite"), said("favourite.input.heart"), said("favourite.input.like"),
            said("favourite.add"), said("favourite.remove"),
        ])
    }
}
