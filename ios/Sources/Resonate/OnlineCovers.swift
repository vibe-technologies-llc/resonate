import ResonateNative
import SwiftUI
import UIKit

@MainActor
final class OnlineCovers {
    static let shared = OnlineCovers()

    private static let picturesCost = 16 * 1024 * 1024
    private static let thumbnailsCost = 8 * 1024 * 1024

    private enum Fetched: Sendable {
        case bytes(Data)
        case coverless
        case unanswered
    }

    private let pictures: NSCache<NSString, UIImage> = {
        let cache = NSCache<NSString, UIImage>()
        cache.totalCostLimit = picturesCost
        return cache
    }()

    private let thumbnails: NSCache<NSString, NSData> = {
        let cache = NSCache<NSString, NSData>()
        cache.totalCostLimit = thumbnailsCost
        return cache
    }()

    private var coverless: Set<String> = []
    private var asking: [String: Task<Fetched, Never>] = [:]

    static func key(release: String, group: String) -> String {
        "\(release)/\(group)"
    }

    private static func named(_ key: String, pixels: Int) -> NSString {
        "\(key)@\(pixels)" as NSString
    }

    func kept(_ key: String, pixels: Int) -> UIImage? {
        pictures.object(forKey: Self.named(key, pixels: pixels))
    }

    func picture(release: String, group: String, pixels: Int, from native: MobilePlayer) async -> UIImage? {
        let key = Self.key(release: release, group: group)
        let named = Self.named(key, pixels: pixels)

        if let kept = pictures.object(forKey: named) { return kept }
        if coverless.contains(key) { return nil }

        guard let bytes = await thumbnail(of: key, release: release, group: group, from: native) else { return nil }
        let decoded = try? await Work.onScreen { ArtworkDecoder.thumbnail(bytes, edge: pixels) }
        guard let decoded else { return nil }

        pictures.setObject(decoded, forKey: named, cost: ArtworkDecoder.cost(of: decoded))
        return decoded
    }

    private func thumbnail(of key: String, release: String, group: String, from native: MobilePlayer) async -> Data? {
        if let held = thumbnails.object(forKey: key as NSString) { return held as Data }

        let asked = asking[key] ?? Task { await Self.fetched(release: release, group: group, from: native) }
        asking[key] = asked
        let fetched = await asked.value
        asking[key] = nil

        switch fetched {
        case .bytes(let bytes):
            thumbnails.setObject(bytes as NSData, forKey: key as NSString, cost: bytes.count)
            return bytes
        case .coverless:
            coverless.insert(key)
            return nil
        case .unanswered:
            return nil
        }
    }

    private nonisolated static func fetched(release: String, group: String, from native: MobilePlayer) async -> Fetched {
        do {
            let answer = try await Work.onScreen { try native.onlineCover(release: release, group: group) }
            return answer.map(Fetched.bytes) ?? .coverless
        } catch {
            return .unanswered
        }
    }
}

struct OnlineCover: View {
    @Environment(Library.self) private var library
    @Environment(\.displayScale) private var displayScale
    let release: String
    let group: String
    let edge: CGFloat
    var corner: CGFloat = 8
    @State private var picture: UIImage?
    @State private var pictured: String?

    var body: some View {
        Rectangle()
            .fill(.quaternary)
            .overlay {
                Image(systemName: "music.note")
                    .font(.title2)
                    .foregroundStyle(Color.quiet)
                    .accessibilityHidden(true)
            }
            .overlay {
                if let picture {
                    Image(uiImage: picture)
                        .resizable()
                        .scaledToFill()
                        .transition(.opacity)
                }
            }
            .frame(width: edge, height: edge)
            .modifier(ArtworkClip(circle: false, corner: corner))
            .motion(Arrival.animation, calm: Arrival.animation, value: picture != nil)
            .accessibilityIgnoresInvertColors()
            .accessibilityHidden(true)
            .task(id: asked) { await show(asked) }
    }

    private var pixels: Int {
        Int((edge * displayScale).rounded(.up))
    }

    private var asked: String {
        "\(OnlineCovers.key(release: release, group: group))@\(pixels):\(library.features.online)"
    }

    private func show(_ asked: String) async {
        let covers = OnlineCovers.shared
        let key = OnlineCovers.key(release: release, group: group)

        if let kept = covers.kept(key, pixels: pixels) {
            withTransaction(Transaction(animation: nil)) {
                picture = kept
                pictured = asked
            }
            return
        }
        if pictured != asked {
            withTransaction(Transaction(animation: nil)) {
                picture = nil
                pictured = asked
            }
        }
        guard library.features.online, !(release.isEmpty && group.isEmpty), let native = try? await library.player() else { return }

        let found = await covers.picture(release: release, group: group, pixels: pixels, from: native)
        guard !Task.isCancelled, let found else { return }
        picture = found
    }
}

struct ArtistMonogram: View {
    let name: String
    let edge: CGFloat

    var body: some View {
        Circle()
            .fill(.quaternary)
            .overlay {
                if initials.isEmpty {
                    Image(systemName: "person.fill")
                        .font(.title2)
                        .foregroundStyle(Color.quiet)
                        .accessibilityHidden(true)
                } else {
                    Text(initials)
                        .font(.system(size: edge * 0.36, weight: .semibold, design: .rounded))
                        .foregroundStyle(Color.quiet)
                        .minimumScaleFactor(0.5)
                        .lineLimit(1)
                }
            }
            .frame(width: edge, height: edge)
            .accessibilityHidden(true)
    }

    private var initials: String {
        let words = name.split(whereSeparator: \.isWhitespace).filter { $0.first?.isLetter == true || $0.first?.isNumber == true }
        let ends = words.count > 1 ? [words.first, words.last] : [words.first]
        return ends.compactMap { $0?.first.map { String($0).uppercased() } }.joined()
    }
}
