// The Mac's windows, for mac-round.mjs: who is in front, one click, a cover, minimise.
//   swiftc -O bench/macwin.swift -o ~/.dray-bench/macwin
import AppKit
import ApplicationServices
import ScreenCaptureKit

let args = CommandLine.arguments
func num(_ at: Int) -> Double { args.count > at ? Double(args[at]) ?? 0 : 0 }
func fail(_ why: String) -> Never { FileHandle.standardError.write(Data((why + "\n").utf8)); exit(1) }

/// `NSWorkspace` learns of a change on the run loop, which nothing else turns here.
func frontPid() -> pid_t {
    RunLoop.main.run(mode: .default, before: Date())
    let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
    let first = all.first { ($0[kCGWindowLayer as String] as? Int) == 0 && ($0[kCGWindowAlpha as String] as? Double ?? 1) > 0 }
    return NSWorkspace.shared.frontmostApplication?.processIdentifier ?? first?[kCGWindowOwnerPID as String] as? pid_t ?? 0
}

func window(_ pid: pid_t) -> (id: Int, frame: CGRect, shown: Bool)? {
    let all = CGWindowListCopyWindowInfo([.optionAll, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
    return all.compactMap { w -> (Int, CGRect, Bool)? in
        guard w[kCGWindowOwnerPID as String] as? pid_t == pid, w[kCGWindowLayer as String] as? Int == 0,
              let b = w[kCGWindowBounds as String] as? NSDictionary, let r = CGRect(dictionaryRepresentation: b), r.width > 400
        else { return nil }
        return (w[kCGWindowNumber as String] as? Int ?? 0, r, w[kCGWindowIsOnscreen as String] as? Bool ?? false)
    }.max { !$0.2 && $1.2 }
}

/// Whose window a click at `at` would land on.
func owner(_ at: CGPoint) -> pid_t? {
    let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
    return all.first { w in
        guard let b = w[kCGWindowBounds as String] as? NSDictionary, let r = CGRect(dictionaryRepresentation: b) else { return false }
        return r.contains(at) && (w[kCGWindowAlpha as String] as? Double ?? 1) > 0 && w[kCGWindowLayer as String] as? Int ?? 0 < 25
    }?[kCGWindowOwnerPID as String] as? pid_t
}

func element(_ pid: pid_t) -> AXUIElement {
    var windows: CFTypeRef?
    AXUIElementCopyAttributeValue(AXUIElementCreateApplication(pid), kAXWindowsAttribute as CFString, &windows)
    guard let first = (windows as? [AXUIElement])?.first else { fail("no window to move") }
    return first
}

/// Seconds since a key or the pointer was touched: a click of this tool's counts as well.
let idle = { CGEventSource.secondsSinceLastEventType(.hidSystemState, eventType: CGEventType(rawValue: ~0)!) }

/// Milliseconds on the clock frames are stamped with.
func ms(_ ticks: UInt64 = mach_absolute_time()) -> Double {
    var base = mach_timebase_info_data_t()
    mach_timebase_info(&base)
    return Double(ticks) * Double(base.numer) / Double(base.denom) / 1e6
}
let printing = NSLock()
func say(_ t: Double, _ what: String) { printing.withLock { print(String(format: "%.2f ", t) + what) } }

/// Every new frame of one part of the screen: when it was shown, and which picture it is.
final class Watch: NSObject, SCStreamOutput {
    var stream: SCStream?
    var kept = Data()
    var picture: UInt64 = 0

    /// Whether anyone could see this frame from the one kept: a colour moved by more than 2 of 255.
    /// Rune settles its last pixels by one step, half a second after they look the same.
    func seen(_ base: UnsafeMutableRawPointer, _ row: Int, _ wide: Int, _ high: Int) -> Bool {
        kept.withUnsafeBytes { old in
            for y in 0..<high where memcmp(base + y * row, old.baseAddress! + y * row, wide * 64) != 0 {
                for x in 0..<wide {
                    let a = (base + y * row + x * 64).loadUnaligned(as: SIMD64<UInt8>.self)
                    let b = (old.baseAddress! + y * row + x * 64).loadUnaligned(as: SIMD64<UInt8>.self)
                    let apart = pointwiseMax(a, b) &- pointwiseMin(a, b)
                    if any(apart .> 2) { return true }
                }
            }
            return false
        }
    }

    func start(_ part: CGRect) async throws {
        let all = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
        let config = SCStreamConfiguration()
        config.sourceRect = part
        (config.width, config.height) = (Int(part.width) * 2, Int(part.height) * 2)
        config.minimumFrameInterval = CMTime(value: 1, timescale: 120)
        config.queueDepth = 8
        config.showsCursor = false
        config.pixelFormat = kCVPixelFormatType_32BGRA
        let made = SCStream(filter: SCContentFilter(display: all.displays[0], excludingWindows: []), configuration: config, delegate: nil)
        try made.addStreamOutput(self, type: .screen, sampleHandlerQueue: DispatchQueue(label: "frames"))
        try await made.startCapture()
        stream = made
    }
    func stream(_ stream: SCStream, didOutputSampleBuffer buffer: CMSampleBuffer, of type: SCStreamOutputType) {
        guard let info = (CMSampleBufferGetSampleAttachmentsArray(buffer, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]])?.first,
              info[.status] as? Int == SCFrameStatus.complete.rawValue, let shown = info[.displayTime] as? UInt64,
              let image = buffer.imageBuffer else { return }
        CVPixelBufferLockBaseAddress(image, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(image, .readOnly) }
        let (row, wide, high) = (CVPixelBufferGetBytesPerRow(image), CVPixelBufferGetWidth(image) * 4 / 64, CVPixelBufferGetHeight(image))
        let base = CVPixelBufferGetBaseAddress(image)!
        if kept.count != row * high || seen(base, row, wide, high) {
            kept = Data(bytes: base, count: row * high)
            picture = 14_695_981_039_346_656_037
            for y in 0..<high {
                let line = (base + y * row).assumingMemoryBound(to: UInt64.self)
                for x in 0..<wide * 8 { picture = (picture ^ line[x]) &* 1_099_511_628_211 }
            }
        }
        say(ms(shown), "frame \(picture)")
    }
}

let KEYS: [Character: CGKeyCode] = ["a": 0, "s": 1, "d": 2, "f": 3, "h": 4, "g": 5, "z": 6, "x": 7, "c": 8, "v": 9, "b": 11, "q": 12, "w": 13, "e": 14, "r": 15, "y": 16, "t": 17, "o": 31, "u": 32, "i": 34, "p": 35, "l": 37, "j": 38, "k": 40, "n": 45, "m": 46, " ": 49]

switch args.count > 1 ? args[1] : "" {
case "front":
    let pid = frontPid()
    let name = NSRunningApplication(processIdentifier: pid)?.localizedName ?? "?"
    print("{\"pid\":\(pid),\"name\":\"\(name)\",\"idle\":\(Int(idle()))}")
case "drive":
    // Watches x y width height of the screen while it takes steps from stdin, all on one clock.
    let watch = Watch()
    let part = CGRect(x: num(2), y: num(3), width: num(4), height: num(5))
    let ready = DispatchSemaphore(value: 0)
    Task {
        do { try await watch.start(part) } catch { fail("cannot watch the screen: \(error)") }
        ready.signal()
    }
    ready.wait()
    usleep(500_000)
    let source = CGEventSource(stateID: .privateState)
    while let line = readLine() {
        let step = line.split(separator: " ", maxSplits: 3).map(String.init)
        switch step[0] {
        case "sleep": usleep(UInt32(step[1])! * 1000)
        case "launch":
            let child = Process()
            child.executableURL = URL(fileURLWithPath: step[1])
            let log = FileHandle(forWritingAtPath: step[2])!
            log.seekToEndOfFile()
            (child.standardInput, child.standardOutput, child.standardError) = (FileHandle.nullDevice, log, log)
            say(ms(), "in")
            try! child.run()
            say(ms(), "pid \(child.processIdentifier)")
        case "click":
            let pid = pid_t(step[1])!
            guard let w = window(pid), w.shown else { fail("no window on screen") }
            let at = CGPoint(x: w.frame.minX + Double(step[2])!, y: w.frame.minY + Double(step[3])!)
            guard frontPid() == pid, owner(at) == pid else { fail("not in front: nothing clicked") }
            for kind in [CGEventType.mouseMoved, .leftMouseDown, .leftMouseUp] {
                if kind == .leftMouseUp { say(ms(), "in") }
                CGEvent(mouseEventSource: source, mouseType: kind, mouseCursorPosition: at, mouseButton: .left)?.post(tap: .cgSessionEventTap)
                usleep(30_000)
            }
        case "wheel":
            // `wheel <pid> <notches> <px a notch> <ms apart> <x> <y>`, the pointer resting at x, y.
            let (pid, rest) = (pid_t(step[1])!, step[3].split(separator: " ").map { Double($0)! })
            guard let w = window(pid), w.shown else { fail("no window on screen") }
            let at = CGPoint(x: w.frame.minX + rest[2], y: w.frame.minY + rest[3])
            var start = 0.0
            for n in 0..<Int(step[2])! {
                guard frontPid() == pid, owner(at) == pid else { fail("not in front: scrolling stopped") }
                if n == 0 {
                    CGEvent(mouseEventSource: source, mouseType: .mouseMoved, mouseCursorPosition: at, mouseButton: .left)?.post(tap: .cgSessionEventTap)
                    usleep(200_000)
                    start = ms()
                }
                let turn = CGEvent(scrollWheelEvent2Source: source, units: .pixel, wheelCount: 1, wheel1: Int32(rest[0]), wheel2: 0, wheel3: 0)!
                turn.location = at
                say(ms(), "in")
                turn.post(tap: .cgSessionEventTap)
                // From the first, or each notch's own cost adds up and some refreshes get none.
                usleep(UInt32(max(0, start + Double(n + 1) * rest[1] - ms()) * 1000))
            }
        case "key":
            // `key <pid> <code> [cmd]`
            let pid = pid_t(step[1])!
            guard frontPid() == pid else { fail("not in front: no key sent") }
            for down in [true, false] {
                let key = CGEvent(keyboardEventSource: source, virtualKey: CGKeyCode(step[2])!, keyDown: down)!
                key.flags = step.count > 3 ? .maskCommand : []
                key.postToPid(pid)
                usleep(25_000)
            }
        case "type":
            // To the one process, so no key can reach an app the reader brings forward.
            let pid = pid_t(step[1])!
            for c in step[3] {
                guard frontPid() == pid else { fail("not in front: typing stopped") }
                let due = ms() + Double(step[2])!
                for down in [true, false] {
                    let key = CGEvent(keyboardEventSource: source, virtualKey: KEYS[c] ?? 49, keyDown: down)!
                    var u = Array(String(c).utf16)
                    key.keyboardSetUnicodeString(stringLength: u.count, unicodeString: &u)
                    // Or a Command pressed by the step before would still be down.
                    key.flags = []
                    if down { say(ms(), "in") }
                    key.postToPid(pid)
                }
                usleep(UInt32(max(0, due - ms()) * 1000))
            }
        case "clear":
            // Command A, delete: what was typed is kept as a draft otherwise.
            for (key, flags) in [(CGKeyCode(0), CGEventFlags.maskCommand), (51, [])] {
                for down in [true, false] {
                    let event = CGEvent(keyboardEventSource: source, virtualKey: key, keyDown: down)!
                    event.flags = flags
                    event.postToPid(pid_t(step[1])!)
                }
                usleep(100_000)
            }
        default: fail("no step \(step[0])")
        }
    }
    say(ms(), "idle \(Int(idle() * 1000))")
    fflush(stdout)
    exit(0)
case "window":
    guard let w = window(pid_t(num(2))) else { fail("no window") }
    print("{\"id\":\(w.id),\"x\":\(w.frame.minX),\"y\":\(w.frame.minY),\"width\":\(w.frame.width),\"height\":\(w.frame.height),\"shown\":\(w.shown)}")
case "shot":
    let shot = Process()
    shot.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
    shot.arguments = ["-x", "-o", "-l", String(window(pid_t(num(2)))!.id), args[3]]
    try! shot.run()
    shot.waitUntilExit()
case "spent":
    // Instructions and nanojoules since each process began, summed: unlike time, neither hangs on which core ran it.
    var (instructions, energy) = (UInt64(0), UInt64(0))
    for pid in args.dropFirst(2).compactMap({ pid_t($0) }) {
        var u = rusage_info_v6()
        let ok = withUnsafeMutablePointer(to: &u) { p in
            p.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) { proc_pid_rusage(pid, RUSAGE_INFO_V6, $0) }
        }
        guard ok == 0 else { fail("no usage of \(pid)") }
        instructions += u.ri_instructions
        energy += u.ri_energy_nj
    }
    print("{\"instructions\":\(instructions),\"energy\":\(energy)}")
case "activate":
    // `NSRunningApplication.activate` may be refused to a process that is not in front itself.
    AXUIElementSetAttributeValue(AXUIElementCreateApplication(pid_t(num(2))), kAXFrontmostAttribute as CFString, kCFBooleanTrue)
case "click":
    // In the window's own points. Never lands in an app the reader has just brought forward.
    let pid = pid_t(num(2))
    guard let w = window(pid), w.shown else { fail("no window on screen") }
    let at = CGPoint(x: w.frame.minX + num(3), y: w.frame.minY + num(4))
    let source = CGEventSource(stateID: .privateState)
    guard frontPid() == pid, owner(at) == pid else { fail("not in front: nothing clicked") }
    for kind in [CGEventType.mouseMoved, .leftMouseDown, .leftMouseUp] {
        CGEvent(mouseEventSource: source, mouseType: kind, mouseCursorPosition: at, mouseButton: .left)?.post(tap: .cgSessionEventTap)
        usleep(60_000)
    }
case "frame":
    let first = element(pid_t(num(2)))
    var (at, size) = (CGPoint(x: num(3), y: num(4)), CGSize(width: num(5), height: num(6)))
    AXUIElementSetAttributeValue(first, kAXPositionAttribute as CFString, AXValueCreate(.cgPoint, &at)!)
    AXUIElementSetAttributeValue(first, kAXSizeAttribute as CFString, AXValueCreate(.cgSize, &size)!)
case "minimise", "restore":
    let first = element(pid_t(num(2)))
    let to = args[1] == "minimise" ? kCFBooleanTrue! : kCFBooleanFalse!
    guard AXUIElementSetAttributeValue(first, kAXMinimizedAttribute as CFString, to) == .success else { fail("could not") }
case "cover":
    // One plain window over the whole screen, in front, drawing nothing again.
    let app = NSApplication.shared
    app.setActivationPolicy(.accessory)
    let cover = NSWindow(contentRect: NSScreen.main!.frame, styleMask: [.borderless], backing: .buffered, defer: false)
    cover.backgroundColor = .darkGray
    cover.isOpaque = true
    cover.setFrame(NSScreen.main!.frame, display: true)
    cover.orderFrontRegardless()
    app.activate(ignoringOtherApps: true)
    DispatchQueue.main.asyncAfter(deadline: .now() + num(2)) { exit(0) }
    app.run()
default:
    fail("one of: front, drive, window, frame, spent, activate, click, minimise, restore, cover")
}
