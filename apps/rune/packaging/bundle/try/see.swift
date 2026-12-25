// Finds words on the screen, and clicks them. Types, too.
//   see <words> <seconds> [click]     waits that long for them; prints where they are
//   see --type <text>                 into whatever has the keyboard, then Return
//   see --command <letter's key code> that key with Command held
import AppKit
import Vision

func press(_ code: CGKeyCode, _ text: String? = nil, _ held: CGEventFlags = []) {
    for down in [true, false] {
        let event = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down)
        event?.flags = held
        if let text { event?.keyboardSetUnicodeString(stringLength: text.utf16.count, unicodeString: Array(text.utf16)) }
        event?.post(tap: .cghidEventTap)
        Thread.sleep(forTimeInterval: 0.05)
    }
}
if CommandLine.arguments[1] == "--type" {
    for letter in CommandLine.arguments[2] { press(0, String(letter)) }
    press(36)
    exit(0)
}
if CommandLine.arguments[1] == "--command" {
    press(CGKeyCode(CommandLine.arguments[2])!, nil, .maskCommand)
    exit(0)
}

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
