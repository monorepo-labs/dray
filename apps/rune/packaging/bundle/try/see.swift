// Finds words on the screen, and clicks them.
//   see <words> <seconds> [click]     waits that long for them; prints where they are
import AppKit
import Vision

let words = CommandLine.arguments[1].lowercased()
let until = Date().addingTimeInterval(Double(CommandLine.arguments[2])!)
let clicks = CommandLine.arguments.count > 3
let shot = NSTemporaryDirectory() + "see.png"

func find() -> CGPoint? {
    let capture = Process()
    capture.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
    capture.arguments = ["-x", "-m", shot]
    guard (try? capture.run()) != nil else { return nil }
    capture.waitUntilExit()
    guard let image = NSImage(contentsOfFile: shot)?.cgImage(forProposedRect: nil, context: nil, hints: nil) else { return nil }
    let request = VNRecognizeTextRequest()
    request.recognitionLevel = .accurate
    request.usesLanguageCorrection = false
    try? VNImageRequestHandler(cgImage: image).perform([request])
    let screen = CGDisplayBounds(CGMainDisplayID())
    for line in request.results ?? [] {
        guard let text = line.topCandidates(1).first, let range = text.string.lowercased().range(of: words) else { continue }
        // The words' own box, where the line holds more than them.
        let part = text.string[range]
        let box = (try? text.boundingBox(for: part.startIndex..<part.endIndex))?.boundingBox ?? line.boundingBox
        return CGPoint(x: box.midX * screen.width, y: (1 - box.midY) * screen.height)
    }
    return nil
}

while true {
    if let at = find() {
        print("\(Int(at.x)) \(Int(at.y))")
        if clicks {
            for (type, wait) in [(CGEventType.mouseMoved, 0.3), (.leftMouseDown, 0.1), (.leftMouseUp, 0.1)] {
                CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: at, mouseButton: .left)?.post(tap: .cghidEventTap)
                Thread.sleep(forTimeInterval: wait)
            }
        }
        exit(0)
    }
    if Date() > until { exit(1) }
    Thread.sleep(forTimeInterval: 1)
}
