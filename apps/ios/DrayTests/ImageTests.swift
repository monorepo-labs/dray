import UniformTypeIdentifiers
import XCTest
@testable import Dray

/// Images ride two payloads and must never cost the event they arrive on.
final class ImageTests: XCTestCase {
    private func payload(_ json: String) throws -> Payload {
        try JSONDecoder().decode(Payload.self, from: Data(json.utf8))
    }

    func testPromptImagesDecodeLeniently() throws {
        guard case .userMessage(_, _, _, _, let images, _, _, _, _, _) = try payload(
            #"{"type":"user_message","text":"hi","images":[{"path":"/a.png","url":null,"mimeType":"image/png"},{"path":5},"x"]}"#)
        else { return XCTFail("not a prompt") }
        XCTAssertEqual(images.map(\.path), ["/a.png"])
        for bad in [#""images":7,"#, #""images":null,"#, ""] {
            guard case .userMessage(let text, _, _, _, let images, _, _, _, _, _) = try payload(#"{"type":"user_message",\#(bad)"text":"hi"}"#)
            else { return XCTFail("not a prompt: \(bad)") }
            XCTAssertEqual(text, "hi")
            XCTAssertTrue(images.isEmpty)
        }
    }

    func testToolResultImages() throws {
        guard case .toolCompleted(_, let result) = try payload(
            #"{"type":"tool_call_completed","callId":"c","result":{"text":"","isError":false,"images":[{"path":"/b.png"}]}}"#)
        else { return XCTFail("not a result") }
        XCTAssertEqual(result.images.first?.path, "/b.png")
    }

    func testMarkdownImageBlock() {
        guard case .image(let alt, let url)? = markdownBlocks("Here:\n\n![shot](https://x.test/a.png \"t\")\n\nDone").dropFirst().first
        else { return XCTFail("no image block") }
        XCTAssertEqual(alt, "shot")
        XCTAssertEqual(url, "https://x.test/a.png")
        // Inside a sentence it stays prose.
        guard case .prose? = markdownBlocks("see ![a](b.png) here").first else { return XCTFail("not prose") }
    }

    /// A reply's viewer pages in the order `MarkdownText` draws: image lines, then named paths, once each.
    func testMessageShotsOrder() {
        let text = "Saved /tmp/c.png and /tmp/d.png\n\n![one](/tmp/a.png)\n\nthen\n\n![two](https://x.test/b.png)\n\n![again](/tmp/a.png)"
        XCTAssertEqual(messageShots(text).map { $0.ref.path ?? $0.ref.url }, ["/tmp/a.png", "https://x.test/b.png", "/tmp/c.png", "/tmp/d.png"])
        XCTAssertEqual(messageShots(text).first?.target, "one")
        XCTAssertTrue(messageShots("no pictures").isEmpty)
    }

    /// A picture as a file holds it: `width` by `height` pixels, on its side where `orientation` says.
    private func file(_ width: Int, _ height: Int, orientation: Int = 1) throws -> Data {
        let context = try XCTUnwrap(CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                                              space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        context.setFillColor(CGColor(red: 1, green: 0, blue: 0, alpha: 1))
        context.fill(CGRect(x: 0, y: 0, width: width, height: height))
        let data = NSMutableData()
        let out = try XCTUnwrap(CGImageDestinationCreateWithData(data, UTType.png.identifier as CFString, 1, nil))
        CGImageDestinationAddImage(out, try XCTUnwrap(context.makeImage()), [kCGImagePropertyOrientation: orientation] as CFDictionary)
        XCTAssertTrue(CGImageDestinationFinalize(out))
        return data as Data
    }

    /// #2844: a thumbnail costs what it draws, not the screenshot it is of, and is laid out the same.
    func testPicturesDecodeAtTheirRoom() async throws {
        let shot = try file(2880, 1800), decoder = ImageDecoder()
        func decode(_ data: Data, _ side: CGFloat, fill: Bool) async throws -> ImageDecoder.Decoded {
            let decoded = await decoder.decode(data, ImageRoom(CGSize(width: side, height: side), scale: 3, fill: fill))
            return try XCTUnwrap(decoded)
        }
        let thumb = try await decode(shot, 72, fill: true)
        XCTAssertEqual(thumb.image.cgImage?.height, 216, "the short side covers 72pt at 3x")
        XCTAssertLessThan(thumb.cost, 400_000)
        let inline = try await decode(shot, 320, fill: false)
        XCTAssertEqual(inline.image.cgImage?.width, 960, "the long side fits 320pt at 3x")
        for image in [thumb.image, inline.image] {
            XCTAssertEqual(image.size.width / image.size.height, 1.6, accuracy: 0.01)
            XCTAssertEqual(image.size.width, 2880, accuracy: 0.5)
        }
        // Smaller than its room, a picture is left as it is.
        let small = try await decode(file(40, 30), 72, fill: true)
        XCTAssertEqual(small.image.cgImage?.width, 40)
        // On its side in the file, upright on screen: its room is taken from the turned shape.
        let turned = try await decode(file(2880, 1800, orientation: 6), 320, fill: false)
        XCTAssertEqual(turned.image.cgImage?.height, 960)
        XCTAssertLessThan(turned.image.size.width, turned.image.size.height)
        let whole = await decoder.decode(shot, nil)
        XCTAssertEqual(whole?.image.cgImage?.width, 2880, "a viewer gets every pixel")
    }

    /// A larger decode at hand serves a smaller view, so a viewer's strip reads nothing again.
    @MainActor func testALargerDecodeServesASmallerRoom() async throws {
        let ref = ImageRef(path: nil, url: "data:image/png;base64,\(try file(1440, 900).base64EncodedString())", mimeType: nil)
        let large = ImageRoom(CGSize(width: 320, height: 320), scale: 3, fill: false)
        let small = ImageRoom(CGSize(width: 72, height: 72), scale: 3, fill: true)
        XCTAssertNil(ImageLoader.cached(ref, nil, small))
        let whole = await ImageLoader.load(ref, from: nil)
        XCTAssertEqual(whole?.cgImage?.width, 1440)
        XCTAssertNil(ImageLoader.standIn(ref, nil), "a whole picture is the viewer's to hold, never the cache's")
        let drawn = await ImageLoader.load(ref, from: nil, large)
        XCTAssertNotNil(drawn)
        XCTAssertTrue(ImageLoader.cached(ref, nil, small) === drawn)
        XCTAssertTrue(ImageLoader.standIn(ref, nil) === drawn)
    }
}
