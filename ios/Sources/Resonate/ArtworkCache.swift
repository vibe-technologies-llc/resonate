import Foundation
import ImageIO
import ResonateLogic
import UIKit

final class PicturesOfSongs: @unchecked Sendable {
    private static let songsAtMost = 20_000

    private final class Held {
        let picture: UInt64?

        init(_ picture: UInt64?) {
            self.picture = picture
        }
    }

    private let cache: NSCache<NSString, Held> = {
        let cache = NSCache<NSString, Held>()
        cache.countLimit = songsAtMost
        return cache
    }()

    func picture(of request: ArtworkRequest) -> UInt64?? {
        cache.object(forKey: request.songName).map(\.picture)
    }

    func keep(_ picture: UInt64?, for request: ArtworkRequest) {
        cache.setObject(Held(picture), forKey: request.songName)
    }
}

final class DecodedPictures: @unchecked Sendable {
    private static let costLimit = 160 * 1024 * 1024

    private let cache: NSCache<NSString, UIImage> = {
        let cache = NSCache<NSString, UIImage>()
        cache.totalCostLimit = costLimit
        return cache
    }()

    func object(forKey name: NSString) -> UIImage? {
        cache.object(forKey: name)
    }

    func setObject(_ image: UIImage, forKey name: NSString, cost: Int) {
        cache.setObject(image, forKey: name, cost: cost)
    }

    func removeObject(forKey name: NSString) {
        cache.removeObject(forKey: name)
    }
}

actor ArtworkCache {
    private static let decodesAtOnce = 4
    private static let lookupsAtOnce = 4
    private static let fetchesAtOnce = 6
    private static let missingAtMost = 20_000

    private let pictures = DecodedPictures()
    private let missing: NSCache<NSString, NSNull> = {
        let cache = NSCache<NSString, NSNull>()
        cache.countLimit = missingAtMost
        return cache
    }()
    private let songs = PicturesOfSongs()
    private let slots = DecodeSlots(decodesAtOnce)
    private let lookups = DecodeSlots(lookupsAtOnce)
    private let fetches = DecodeSlots(fetchesAtOnce)
    private var flights = Flights<UIImage>()

    nonisolated func cached(_ request: ArtworkRequest) -> UIImage? {
        guard case .track = request.subject else { return pictures.object(forKey: request.name) }
        guard let picture = songs.picture(of: request) ?? nil else { return nil }
        return pictures.object(forKey: request.of(picture: picture).name)
    }

    func image(
        _ request: ArtworkRequest,
        identifying: @escaping @Sendable () throws -> UInt64?,
        reading: @escaping @Sendable (UInt64) throws -> Data?
    ) async -> UIImage? {
        guard let picture = await picture(of: request, identifying: identifying) else { return nil }
        return await image(request.of(picture: picture)) { try reading(picture) }
    }

    func unkept(
        _ request: ArtworkRequest,
        identifying: @escaping @Sendable () throws -> UInt64?,
        reading: @escaping @Sendable (UInt64) throws -> Data?
    ) async -> UIImage? {
        if let held = cached(request) { return held }
        guard let picture = await picture(of: request, identifying: identifying) else { return nil }
        do {
            try await slots.acquire()
        } catch {
            return nil
        }
        let edge = request.bucket.rawValue
        let decoded = try? await Work.onScreen { ArtworkDecoder.decoded(try reading(picture), edge: edge) }
        await slots.release()
        return decoded?.image
    }

    private func picture(
        of request: ArtworkRequest,
        identifying: @escaping @Sendable () throws -> UInt64?
    ) async -> UInt64? {
        if let known = songs.picture(of: request) { return known }
        do {
            try await lookups.acquire()
        } catch {
            return nil
        }
        let found: UInt64??
        do {
            found = try await Work.onScreen(identifying)
        } catch {
            found = nil
        }
        await lookups.release()

        guard let found else { return nil }
        songs.keep(found, for: request)
        return found
    }

    func image(
        _ request: ArtworkRequest,
        reading: @escaping @Sendable () throws -> Data?
    ) async -> UIImage? {
        await joined(request) { [slots] in await Self.decoded(request, reading: reading, under: slots) }
    }

    func fetched(
        _ request: ArtworkRequest,
        fetching: @escaping @Sendable () throws -> Data?
    ) async -> UIImage? {
        await joined(request) { [slots, fetches] in
            await Self.decoded(request, fetching: fetching, under: fetches, then: slots)
        }
    }

    private func joined(
        _ request: ArtworkRequest,
        decoded: @escaping @Sendable () async -> DecodedArtwork?
    ) async -> UIImage? {
        let name = request.name
        if let picture = pictures.object(forKey: name) { return picture }
        if missing.object(forKey: name) != nil { return nil }

        let task = flights.join(request) { decoding(request, decoded: decoded) }

        let image = await withTaskCancellationHandler {
            await task.value
        } onCancel: {
            Task { await self.leave(request, task) }
        }
        flights.settle(request, task)
        return Task.isCancelled ? nil : image
    }

    private func decoding(
        _ request: ArtworkRequest,
        decoded: @escaping @Sendable () async -> DecodedArtwork?
    ) -> Task<UIImage?, Never> {
        Task.detached(priority: .userInitiated) { [weak self] in
            guard let decoded = await decoded() else { return nil }
            await self?.keep(decoded, for: request)
            return decoded.image
        }
    }

    private static func decoded(
        _ request: ArtworkRequest,
        reading: @escaping @Sendable () throws -> Data?,
        under slots: DecodeSlots
    ) async -> DecodedArtwork? {
        let edge = request.bucket.rawValue
        do {
            try await slots.acquire()
        } catch {
            return nil
        }
        let decoded = (try? await Work.onScreen { ArtworkDecoder.decoded(try reading(), edge: edge) }) ?? .unread
        await slots.release()
        return decoded
    }

    private static func decoded(
        _ request: ArtworkRequest,
        fetching: @escaping @Sendable () throws -> Data?,
        under fetches: DecodeSlots,
        then slots: DecodeSlots
    ) async -> DecodedArtwork? {
        do {
            try await fetches.acquire()
        } catch {
            return nil
        }
        let fetched = try? await Work.onScreen { FetchedArtwork(bytes: try fetching()) }
        await fetches.release()

        guard let fetched else { return .unread }
        return await decoded(request, reading: { fetched.bytes }, under: slots)
    }

    private func keep(_ decoded: DecodedArtwork, for request: ArtworkRequest) {
        let name = request.name
        switch decoded {
        case .image(let image):
            pictures.setObject(image, forKey: name, cost: ArtworkDecoder.cost(of: image))
        case .absent:
            missing.setObject(NSNull(), forKey: name)
        case .unread:
            return
        }
    }

    private func leave(_ request: ArtworkRequest, _ task: Task<UIImage?, Never>) {
        flights.leave(request, task)
    }
}

private struct FetchedArtwork: Sendable {
    let bytes: Data?
}

enum DecodedArtwork: Sendable {
    case image(UIImage)
    case absent
    case unread

    var image: UIImage? {
        guard case .image(let image) = self else { return nil }
        return image
    }
}

enum ArtworkDecoder {
    static func decoded(_ bytes: Data?, edge: Int) -> DecodedArtwork {
        bytes.flatMap { thumbnail($0, edge: edge) }.map(DecodedArtwork.image) ?? .absent
    }

    static func thumbnail(_ bytes: Data, edge: Int) -> UIImage? {
        guard let source = CGImageSourceCreateWithData(bytes as CFData, nil) else { return nil }
        let options: [CFString: Any] = [
            kCGImageSourceThumbnailMaxPixelSize: edge,
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true,
        ]
        guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else { return nil }
        let picture = UIImage(cgImage: image)
        return picture.preparingForDisplay() ?? picture
    }

    static func cost(of image: UIImage) -> Int {
        guard let bitmap = image.cgImage else { return 1 }
        return max(bitmap.bytesPerRow * bitmap.height, 1)
    }
}
