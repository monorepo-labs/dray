// The Mac's windows, for mac-round.mjs: who is in front, one click, a cover, minimise.
//   swiftc -O bench/macwin.swift -o ~/.dray-bench/macwin
import AppKit
import ApplicationServices

let args = CommandLine.arguments
func num(_ at: Int) -> Double { args.count > at ? Double(args[at]) ?? 0 : 0 }
func fail(_ why: String) -> Never { FileHandle.standardError.write(Data((why + "\n").utf8)); exit(1) }

/// The window server's answer: `NSWorkspace` in a process with no run loop can be stale.
func frontPid() -> pid_t {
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

switch args.count > 1 ? args[1] : "" {
case "front":
    let pid = frontPid()
    let name = NSRunningApplication(processIdentifier: pid)?.localizedName ?? "?"
    print("{\"pid\":\(pid),\"name\":\"\(name)\",\"idle\":\(Int(idle()))}")
case "window":
    guard let w = window(pid_t(num(2))) else { fail("no window") }
    print("{\"id\":\(w.id),\"x\":\(w.frame.minX),\"y\":\(w.frame.minY),\"width\":\(w.frame.width),\"height\":\(w.frame.height),\"shown\":\(w.shown)}")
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
    fail("one of: front, window, frame, spent, activate, click, minimise, restore, cover")
}
