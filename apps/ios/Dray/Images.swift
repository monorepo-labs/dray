import ImageIO
import SwiftUI

// Pictures in a transcript, shared with the island by path: a prompt's
// attachments, a tool's result, a markdown image. Archived ones are read off
// the server's `/file`, the desktop's `fileSrc`.

#if os(macOS)
typealias PlatformImage = NSImage
extension Image { init(platform image: PlatformImage) { self.init(nsImage: image) } }
#else
typealias PlatformImage = UIImage
extension Image { init(platform image: PlatformImage) { self.init(uiImage: image) } }
#endif

extension EnvironmentValues {
    /// The server a transcript's archived images are read from, set where it is drawn.
    @Entry var imageServer: Connection?
}

/// The room a picture is drawn in, in pixels: what it is decoded for. A picture smaller
/// than its room is decoded as it is.
struct ImageRoom: Hashable {
    let width: CGFloat
    let height: CGFloat
    /// Covers the room and is cropped, or else sits whole inside it.
    let fill: Bool

    /// Never under 2x on a Mac, so the island moved between a Retina display and another
    /// asks for the same picture.
    init(_ points: CGSize, scale: CGFloat, fill: Bool) {
        #if os(macOS)
        let scale = max(scale, 2)
        #endif
        width = points.width * scale
        height = points.height * scale
        self.fill = fill
    }

    /// The long side a `size` picture is drawn at here, never more than its own.
    func side(of size: CGSize) -> Int {
        let across = width / size.width, down = height / size.height
        return Int((max(size.width, size.height) * min(1, fill ? max(across, down) : min(across, down))).rounded(.up))
    }
}

/// Loaded images, held in memory alone: nothing a chat shows is written to the device,
/// so a relaunch reads them from the server again.
@MainActor
enum ImageLoader {
    /// Pictures decoded for the room they are drawn in, by decoded size. Whole ones never land
    /// here: three would push out every small one, and a viewer holds its own.
    private static let cache = capped(64 << 20) as NSCache<NSString, PlatformImage>
    /// The files they came from, still compressed, so a viewer opens a picture whole, and one
    /// pushed out of `cache` comes back, with no server asked.
    private static let files = capped(32 << 20) as NSCache<NSString, NSData>
    /// The largest decode of each picture: its long side in pixels, and the file's own size.
    private static var largest: [NSString: (key: NSString, side: Int, whole: CGSize)] = [:]
    /// One decode per picture and room, and one fetch per picture, however many rows ask at once.
    private static var loading: [NSString: Task<PlatformImage?, Never>] = [:]
    private static var fetching: [NSString: Task<Data?, Never>] = [:]
    private static let decoder = ImageDecoder()
    /// Ephemeral, so no response lands in URLCache's store on disk. Builds before this one
    /// read through `URLSession.shared`, whose cache may still hold pictures: cleared here.
    private static let session: URLSession = {
        URLCache.shared.removeAllCachedResponses()
        return URLSession(configuration: .ephemeral)
    }()

    private static func capped<Value>(_ limit: Int) -> NSCache<NSString, Value> {
        let cache = NSCache<NSString, Value>()
        cache.totalCostLimit = limit
        return cache
    }

    /// A picture decoded for `room`, or for a larger one.
    static func cached(_ ref: ImageRef, _ server: Connection?, _ room: ImageRoom) -> PlatformImage? {
        guard let file = key(ref, server) else { return nil }
        if let hit = cache.object(forKey: sized(file, room)) { return hit }
        guard let held = largest[file], held.side >= room.side(of: held.whole) else { return nil }
        return cache.object(forKey: held.key)
    }

    /// Whatever size of a picture is at hand, drawn until the one asked for is decoded.
    static func standIn(_ ref: ImageRef, _ server: Connection?) -> PlatformImage? {
        key(ref, server).flatMap { largest[$0] }.flatMap { cache.object(forKey: $0.key) }
    }

    /// A picture decoded for `room`, or whole where that is nil.
    static func load(_ ref: ImageRef, from server: Connection?, _ room: ImageRoom? = nil) async -> PlatformImage? {
        guard let file = key(ref, server) else { return nil }
        let key = room.map { sized(file, $0) } ?? file
        if let room, let hit = cached(ref, server, room) { return hit }
        if let running = loading[key] { return await running.value }
        let task = Task { () -> PlatformImage? in
            guard let data = await bytes(ref, server, file), let decoded = await decoder.decode(data, room) else { return nil }
            if room != nil {
                cache.setObject(decoded.image, forKey: key, cost: decoded.cost)
                let held = largest[file].map { $0.side > decoded.side && cache.object(forKey: $0.key) != nil } ?? false
                if !held { largest[file] = (key, decoded.side, decoded.whole) }
            }
            return decoded.image
        }
        loading[key] = task
        defer { loading[key] = nil }
        return await task.value
    }

    #if os(macOS)
    /// A picture on this Mac, for a draft's tile: read at once, and again only where the file changed.
    static func local(_ path: String, _ room: ImageRoom) -> PlatformImage? {
        let changed = (try? FileManager.default.attributesOfItem(atPath: path))?[.modificationDate] as? Date
        let key = sized("\(path)|\(changed?.timeIntervalSince1970 ?? 0)" as NSString, room)
        if let hit = cache.object(forKey: key) { return hit }
        guard let data = try? Data(contentsOf: URL(filePath: path), options: .mappedIfSafe),
              let decoded = ImageDecoder.picture(data, room) else { return nil }
        cache.setObject(decoded.image, forKey: key, cost: decoded.cost)
        return decoded.image
    }
    #endif

    private static func bytes(_ ref: ImageRef, _ server: Connection?, _ key: NSString) async -> Data? {
        if let hit = files.object(forKey: key) { return hit as Data }
        if let running = fetching[key] { return await running.value }
        let task = Task { () -> Data? in
            var data: Data?
            if let request = request(ref, server),
               let (body, response) = try? await session.data(for: request),
               (response as? HTTPURLResponse)?.statusCode ?? 200 == 200, PlatformImage(data: body) != nil {
                data = body
            }
            if data == nil { data = await readFile(ref, server) }
            guard let data, PlatformImage(data: data) != nil else { return nil }
            files.setObject(data as NSData, forKey: key, cost: data.count)
            return data
        }
        fetching[key] = task
        defer { fetching[key] = nil }
        return await task.value
    }

    private static func sized(_ file: NSString, _ room: ImageRoom) -> NSString {
        "\(file)|\(room.width)x\(room.height)|\(room.fill)" as NSString
    }

    /// `/file` serves attachments and recordings alone, so any other path an agent
    /// names comes back through `read_file` as a `data:` URL: the desktop's `ProofImage`.
    private static func readFile(_ ref: ImageRef, _ server: Connection?) async -> Data? {
        struct Body: Decodable { let dataUrl: String? }
        guard let server, let raw = ref.path ?? ref.url else { return nil }
        let path = raw.hasPrefix("file://") ? String(raw.dropFirst(7)) : raw
        guard path.hasPrefix("/"),
              let body = try? await server.call("read_file", ["path": .string(path)], as: Body.self),
              let base64 = body.dataUrl?.split(separator: ",", maxSplits: 1).last,
              let data = Data(base64Encoded: String(base64)) else { return nil }
        return data
    }

    /// A path is per server; a URL is the same picture from anywhere.
    private static func key(_ ref: ImageRef, _ server: Connection?) -> NSString? {
        if let path = ref.path { return "\(server?.serverId.uuidString ?? "")|\(path)" as NSString }
        return ref.url as NSString?
    }

    /// An http(s) or `data:` URL is read as it is; anything else is a path the server serves.
    private static func request(_ ref: ImageRef, _ server: Connection?) -> URLRequest? {
        if ref.path == nil, let s = ref.url, let url = URL(string: s), ["http", "https", "data"].contains(url.scheme) {
            return URLRequest(url: url)
        }
        guard let raw = ref.path ?? ref.url, let server, let socket = socketURL(server.url),
              var parts = URLComponents(url: socket, resolvingAgainstBaseURL: false),
              let path = (raw.hasPrefix("file://") ? String(raw.dropFirst(7)) : raw)
                .addingPercentEncoding(withAllowedCharacters: .alphanumerics) else { return nil }
        parts.scheme = parts.scheme == "wss" ? "https" : "http"
        parts.path = (parts.path.hasSuffix("/") ? String(parts.path.dropLast()) : parts.path) + "/file"
        // Encoded by hand: `queryItems` leaves a `+` in a path, which the server reads as a space.
        let via = server.via?.addingPercentEncoding(withAllowedCharacters: .alphanumerics).map { "&via=\($0)" } ?? ""
        parts.percentEncodedQuery = "path=\(path)\(via)"
        guard let url = parts.url else { return nil }
        // The header, not the query: the token rides no URL.
        var request = URLRequest(url: url)
        request.setValue("Bearer \(server.token)", forHTTPHeaderField: "Authorization")
        return request
    }
}

/// Decodes off the main thread. Small ones go one at a time: each is held whole while it is
/// shrunk, and a chat opening on twenty would hold twenty. Whole ones go side by side, since a
/// viewer is up and waiting.
actor ImageDecoder {
    struct Decoded: @unchecked Sendable {
        let image: PlatformImage
        /// Bytes, decoded.
        let cost: Int
        /// The decode's long side in pixels, and the whole picture's size.
        let side: Int
        let whole: CGSize

        init(_ image: PlatformImage, _ pixels: CGImage? = nil, whole: CGSize? = nil) {
            self.image = image
            self.whole = whole ?? image.size
            side = pixels.map { max($0.width, $0.height) } ?? Int(max(image.size.width, image.size.height))
            cost = pixels.map { $0.bytesPerRow * $0.height } ?? Int(image.size.width * image.size.height * 4)
        }
    }

    nonisolated func decode(_ data: Data, _ room: ImageRoom?) async -> Decoded? {
        guard room == nil else { return await inTurn(data, room) }
        return await Task.detached(priority: .userInitiated) { Self.picture(data, nil) }.value
    }

    private func inTurn(_ data: Data, _ room: ImageRoom?) -> Decoded? { Self.picture(data, room) }

    /// The picture upright, at the size its file gives it, whatever it is decoded at: where a
    /// view lays itself out by that size, nothing moves.
    fileprivate static func picture(_ data: Data, _ room: ImageRoom?) -> Decoded? {
        guard let whole = PlatformImage(data: data) else { return nil }
        #if !os(macOS)
        if room == nil { return Decoded(whole.preparingForDisplay() ?? whole) }
        #endif
        guard let source = CGImageSourceCreateWithData(data as CFData, [kCGImageSourceShouldCache: false] as CFDictionary) else {
            return Decoded(whole)
        }
        let index = CGImageSourceGetPrimaryImageIndex(source)
        guard let about = CGImageSourceCopyPropertiesAtIndex(source, index, nil) as? [CFString: Any],
              let width = about[kCGImagePropertyPixelWidth] as? CGFloat, let height = about[kCGImagePropertyPixelHeight] as? CGFloat,
              width > 0, height > 0 else { return Decoded(whole) }
        // Past 4, the file lies on its side.
        let turned = (about[kCGImagePropertyOrientation] as? Int ?? 1) > 4
        let size = turned ? CGSize(width: height, height: width) : CGSize(width: width, height: height)
        let options: [CFString: Any] = [kCGImageSourceCreateThumbnailFromImageAlways: true,
                                        kCGImageSourceCreateThumbnailWithTransform: true,
                                        kCGImageSourceShouldCacheImmediately: true,
                                        kCGImageSourceThumbnailMaxPixelSize: room?.side(of: size) ?? Int(max(width, height))]
        // An SVG has no pixels to read, and draws sharp at any size as it is.
        guard let small = CGImageSourceCreateThumbnailAtIndex(source, index, options as CFDictionary) else {
            return Decoded(whole)
        }
        #if os(macOS)
        let image = NSImage(cgImage: small, size: whole.size)
        #else
        let image = UIImage(cgImage: small, scale: CGFloat(small.width) / whole.size.width, orientation: .up)
        #endif
        return Decoded(image, small, whole: size)
    }
}

/// A prompt's thumbnails in a row, scrolling sideways only where they outgrow the column,
/// so a short row keeps the bubble's trailing alignment.
struct ThumbnailRow<Content: View>: View {
    let spacing: CGFloat
    @ViewBuilder let content: Content

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: spacing) { content }
            ScrollView(.horizontal) { HStack(spacing: spacing) { content } }
                .scrollIndicators(.never)
        }
    }
}

/// One image, loaded on appear. A faint box stands in while it loads, and a
/// glyph where it could not be read. Callers size and clip it.
struct RemoteImage: View {
    @Environment(\.imageServer) private var server
    @Environment(\.displayScale) private var scale
    @Environment(Store.self) private var store
    let ref: ImageRef
    /// The most room the caller gives it, in points, which it is decoded for. Nil decodes it whole.
    let room: CGSize?
    /// Fill the frame and crop, for a thumbnail; otherwise fit it whole.
    var fill = false
    /// Drawn instead of the glyph where the picture cannot be read: the path it stood for.
    var fallback: String?
    /// Kept with what it was asked as, so a view handed another picture never shows the last one
    /// meanwhile, and one on screen outlasts its place in the cache.
    @State private var loaded: (want: Want, image: PlatformImage)?
    /// The newest thing asked for: an earlier one landing late is not drawn.
    @State private var asked: Want?
    @State private var failed = false

    private struct Want: Hashable {
        let ref: ImageRef
        let room: ImageRoom?
    }

    private var want: Want { Want(ref: ref, room: room.map { ImageRoom($0, scale: scale, fill: fill) }) }
    private var cached: PlatformImage? { want.room.flatMap { ImageLoader.cached(ref, server, $0) } }

    var body: some View {
        let up = server.map { store.serverState[$0.serverId] == .connected } ?? false
        Group {
            if let image = (loaded?.want == want ? loaded?.image : nil) ?? cached ?? ImageLoader.standIn(ref, server) {
                Image(platform: image)
                    .resizable()
                    .aspectRatio(contentMode: fill ? .fill : .fit)
            } else if failed, let fallback {
                Text(fallback).foregroundStyle(.secondary)
            } else {
                Rectangle().fill(.primary.opacity(0.06))
                    .overlay {
                        if failed { Image(systemName: "photo").foregroundStyle(.secondary) }
                    }
            }
        }
        .onAppear(perform: fetch)
        .onChange(of: want) { fetch() }
        // A server out of reach for longer than the tries is tried again once it is back (#1347).
        .onChange(of: up) { if up { fetch() } }
    }

    /// Not `.task`: a reopened chat's rows are told they disappeared the instant they
    /// appear, while staying on screen, and that cancelled every load for good (#1357).
    /// A few spaced tries ride out a blip; the loader shares one fetch between them.
    private func fetch() {
        let want = want
        guard loaded?.want != want else { return }
        asked = want
        failed = false
        if let cached { return loaded = (want, cached) }
        Task {
            for wait in [0, 2, 5, 15] {
                try? await Task.sleep(for: .seconds(wait))
                if let image = await ImageLoader.load(want.ref, from: server, want.room) {
                    if asked == want { loaded = (want, image) }
                    return
                }
                failed = true
            }
        }
    }
}
