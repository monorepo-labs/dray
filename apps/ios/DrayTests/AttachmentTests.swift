import ImageIO
import UniformTypeIdentifiers
import XCTest
@testable import Dray

@MainActor
final class AttachmentTests: XCTestCase {
    /// `size` of noise, which no format packs small, as a file of `type`.
    private func picture(_ name: String, _ type: UTType, _ size: CGSize = .init(width: 64, height: 48), orientation: Int = 1) throws -> URL {
        let w = Int(size.width), h = Int(size.height)
        var pixels = Data(count: w * h * 4)
        pixels.withUnsafeMutableBytes { arc4random_buf($0.baseAddress!, $0.count) }
        let image = CGImage(width: w, height: h, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: w * 4, space: CGColorSpaceCreateDeviceRGB(),
                            bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue), provider: CGDataProvider(data: pixels as CFData)!,
                            decode: nil, shouldInterpolate: false, intent: .defaultIntent)!
        let url = try Attachments.place(name)
        let out = try XCTUnwrap(CGImageDestinationCreateWithURL(url as CFURL, type.identifier as CFString, 1, nil))
        CGImageDestinationAddImage(out, image, [kCGImagePropertyOrientation: orientation] as CFDictionary)
        XCTAssertTrue(CGImageDestinationFinalize(out))
        return url
    }

    private func about(_ url: URL) throws -> (type: String, width: Int, height: Int, bytes: Int) {
        let source = try XCTUnwrap(CGImageSourceCreateWithURL(url as CFURL, nil))
        let p = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as! [CFString: Any]
        return (CGImageSourceGetType(source)! as String, p[kCGImagePropertyPixelWidth] as! Int, p[kCGImagePropertyPixelHeight] as! Int, try Data(contentsOf: url).count)
    }

    func testAHeicGoesOverAsAJpeg() async throws {
        for photo in [true, false] {
            let sent = await Attachments.sendable(try picture("IMG_2043.HEIC", .heic), photo: photo)
            XCTAssertEqual(sent.lastPathComponent, "IMG_2043.jpg")
            let a = try about(sent)
            XCTAssertEqual(a.type, UTType.jpeg.identifier)
            XCTAssertEqual([a.width, a.height], [64, 48])
        }
    }

    func testAPictureTheServerTakesIsLeftAlone() async throws {
        for (name, type) in [("a.png", UTType.png), ("a.jpg", .jpeg), ("a.gif", .gif)] {
            let url = try picture(name, type)
            let sent = await Attachments.sendable(url, photo: true)
            XCTAssertEqual(sent, url)
        }
    }

    func testAPhotoOverTheServersSizeIsMadeToFit() async throws {
        let url = try picture("big.png", .png, .init(width: 3000, height: 2000))
        XCTAssertGreaterThan(try about(url).bytes, 5 << 20)
        // Picked in Files it is sent as it is: the file is what was asked for.
        let file = await Attachments.sendable(url, photo: false)
        XCTAssertEqual(file, url)
        let sent = await Attachments.sendable(url, photo: true)
        XCTAssertEqual(sent.lastPathComponent, "big.jpg")
        XCTAssertLessThanOrEqual(try about(sent).bytes, 5 << 20)
    }

    func testASidewaysPhotoIsTurnedUpright() async throws {
        let sent = await Attachments.sendable(try picture("IMG_1.jpg", .jpeg, orientation: 6), photo: true)
        let a = try about(sent)
        XCTAssertEqual([a.width, a.height], [48, 64])
    }

    func testOnlyWhatTheServerSendsAsAPictureIsOne() {
        XCTAssertEqual(Attachments.kind("a.JPG"), .picture)
        XCTAssertEqual(Attachments.kind("a.webp"), .picture)
        XCTAssertEqual(Attachments.kind("a.mov"), .video)
        for name in ["a.svg", "a.tiff", "a.pdf", "Makefile"] { XCTAssertEqual(Attachments.kind(name), .file, name) }
    }

    /// One still in iCloud: the tile is up at once and holds Send, wherever the message is going.
    func testAFileStillArrivingHoldsTheSend() async throws {
        let key = SessionKey(server: UUID(), id: "slow"), draft = SessionKey(server: key.server, id: "draft"), all = Attachments.shared
        let file = try picture("slow.png", .png)
        let (arrives, arrive) = AsyncStream.makeStream(of: Void.self)
        all.add(key, name: "Photo", kind: .picture, photo: true) {
            for await _ in arrives { break }
            return file
        }
        XCTAssertEqual(all.items(key).count, 1)
        XCTAssertFalse(all.ready(key, on: key.server))
        XCTAssertFalse(all.ready(key, on: nil))
        do { _ = try await all.paths(all.items(key), on: key.server, Store()); XCTFail("sent without it") } catch {}
        // Saved to a draft meanwhile, it lands there.
        all.move(key, to: draft)
        arrive.yield()
        for _ in 0..<200 where all.items(draft).first?.file == nil { try await Task.sleep(for: .milliseconds(20)) }
        XCTAssertEqual(all.items(draft).first?.name, "slow.png")
        XCTAssertTrue(all.ready(draft, on: nil))
        all.clear(draft)
    }

    func testAPickedFileIsCopiedUnderItsName() async throws {
        let key = SessionKey(server: UUID(), id: "file"), all = Attachments.shared
        all.add(key, files: [try picture("a b.png", .png), URL(filePath: "/nowhere/gone.txt")])
        for _ in 0..<200 where all.items(key).contains(where: { $0.file == nil && !$0.unread }) { try await Task.sleep(for: .milliseconds(20)) }
        XCTAssertEqual(all.items(key).first?.file?.lastPathComponent, "a b.png")
        XCTAssertEqual(all.status(all.items(key)[1], on: nil), .failed)
        all.clear(key)
    }

    func testAFileOverTheLimitIsNeverRead() async throws {
        let key = SessionKey(server: UUID(), id: "large"), all = Attachments.shared
        all.add(key, name: "a.mov", kind: .video, size: maxUploadBytes + 1) { XCTFail("read"); throw DrayError("") }
        XCTAssertEqual(all.status(all.items(key)[0], on: key.server), .large)
        XCTAssertFalse(all.ready(key, on: key.server))
        all.clear(key)
        XCTAssertTrue(all.items(key).isEmpty)
    }

    func testAQueuedMessageTakenBackBringsItsFiles() {
        let key = SessionKey(server: UUID(), id: "back"), all = Attachments.shared
        all.putBack(key, ["/up/1/a.png", "/up/2/server.log"])
        all.putBack(key, ["/up/1/a.png"])
        XCTAssertEqual(all.items(key).map(\.name), ["a.png", "server.log"])
        XCTAssertEqual(all.items(key).map(\.kind), [.picture, .file])
        XCTAssertTrue(all.ready(key, on: key.server))
        all.clear(key)
    }

    /// The text's own menu: SwiftUI's text views offer no Paste for a picture.
    func testAComposersTextTakesACopiedPicture() async throws {
        let board = UIPasteboard.general, was = board.items
        defer { board.items = was }
        let key = SessionKey(server: UUID(), id: "paste"), all = Attachments.shared
        let view = WordsView.TextView(), paste = #selector(UIResponderStandardEditActions.paste(_:))
        board.setData(try Data(contentsOf: picture("a.png", .png)), forPasteboardType: UTType.png.identifier)
        XCTAssertFalse(view.canPerformAction(paste, withSender: nil))
        view.key = key
        XCTAssertTrue(view.canPerformAction(paste, withSender: nil))
        view.paste(nil)
        XCTAssertEqual(all.items(key).count, 1)
        all.clear(key)
        // A sheet's cells come as words and a picture of themselves.
        board.items = [["public.utf8-plain-text": "a", "public.png": try Data(contentsOf: picture("b.png", .png))]]
        view.paste(nil)
        XCTAssertTrue(all.items(key).isEmpty)
    }

    func testAWaitingMessageShowsWhatIsAttached() throws {
        func queued(_ text: String, _ paths: [String]) throws -> Queued {
            try JSONDecoder().decode(Queued.self, from: JSONSerialization.data(withJSONObject: ["id": "q", "text": text, "attachmentPaths": paths]))
        }
        let q = try queued("Look", ["/up/a b.log", "/up/1/a.png", "/up/x #2.txt"])
        XCTAssertEqual(q.images().map(\.path), ["/up/1/a.png"])
        XCTAssertEqual(q.said(), "Look\n@\"/up/a b.log\"\nAttached file: /up/x #2.txt")
        XCTAssertEqual(String(sentText(q.said()).characters), "Look\n@a b.log\nAttached file: @x #2.txt")
        XCTAssertEqual(try queued("", ["/up/1/a.png"]).said(), "")
        XCTAssertEqual(try queued("Hi", []).said(), "Hi")
        // Too big to go as a picture, which only the phone that sent it knows.
        XCTAssertTrue(q.images(["/up/1/a.png"]).isEmpty)
        XCTAssertTrue(q.said(["/up/1/a.png"]).contains("@\"/up/1/a.png\""))
    }
}
