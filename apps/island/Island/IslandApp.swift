import AppKit
import Carbon
import SwiftUI

// The status demo compiles the island's views with a `@main` of its own.
#if !ISLAND_DEMO
@main
struct IslandApp: App {
    @NSApplicationDelegateAdaptor(Delegate.self) private var delegate
    var body: some Scene { Settings { EmptyView() } }
}
#endif

/// This Mac's server, as `serve-port` and `serve-token` in Dray's home name it.
/// Read at every connect, since a restarted server listens on a fresh port.
/// Dray hands its home over as `DRAY_HOME`, so a dev build's island reaches the dev server.
func localServer() -> (url: String, token: String)? {
    let home = ProcessInfo.processInfo.environment["DRAY_HOME"].map { URL(fileURLWithPath: $0) }
        ?? FileManager.default.homeDirectoryForCurrentUser.appending(path: ".dray")
    guard let port = (try? String(contentsOf: home.appending(path: "serve-port"), encoding: .utf8))?
            .split(separator: "\n").first,
          let token = try? String(contentsOf: home.appending(path: "serve-token"), encoding: .utf8)
    else { return nil }
    return ("ws://127.0.0.1:\(port)", token.trimmingCharacters(in: .whitespacesAndNewlines))
}

enum Placement: String, CaseIterable {
    case notch, bottom

    var label: String { self == .notch ? "Notch" : "Bottom" }
}

/// Answers the first click, so the pill opens on one press while the panel is not key.
final class FirstClickHostingView<Content: View>: NSHostingView<Content> {
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
}

/// Trackpad pinches, read off a listen-only event tap. AppKit hands a pinch to the
/// active app alone, which the island never is, and a global `NSEvent` monitor
/// hears none either (measured), so the window server's own gesture events are
/// read instead: type 29, zoom where field 110 is 8, step in 113, phase in 132.
enum PinchTap {
    /// Each step's change and its phase (1 began, 2 changed, 4 ended), on the main thread.
    nonisolated(unsafe) static var onPinch: (Double, Int64) -> Void = { _, _ in }
    nonisolated(unsafe) private static var tap: CFMachPort?

    /// False where the system refused the tap; the menu's toggle still works.
    static func start() -> Bool {
        guard tap == nil else { return true }
        tap = CGEvent.tapCreate(tap: .cgSessionEventTap, place: .tailAppendEventTap, options: .listenOnly,
                                eventsOfInterest: 1 << 29, callback: { _, type, e, _ in
            // A slow callback gets the tap disabled; turn it back on.
            if type == .tapDisabledByTimeout || type == .tapDisabledByUserInput {
                if let tap = PinchTap.tap { CGEvent.tapEnable(tap: tap, enable: true) }
            } else if e.getIntegerValueField(CGEventField(rawValue: 110)!) == 8 {
                let zoom = e.getDoubleValueField(CGEventField(rawValue: 113)!)
                let phase = e.getIntegerValueField(CGEventField(rawValue: 132)!)
                DispatchQueue.main.async { PinchTap.onPinch(zoom, phase) }
            }
            return Unmanaged.passUnretained(e)
        }, userInfo: nil)
        guard let tap else { return false }
        CFRunLoopAddSource(CFRunLoopGetMain(), CFMachPortCreateRunLoopSource(nil, tap, 0), .commonModes)
        return true
    }
}

/// A panel that takes keys without making Dray Island the active app, so the
/// app the reader is working in keeps its place in the window order.
final class IslandPanel: NSPanel {
    override var canBecomeKey: Bool { true }
}

extension NSWindow {
    /// WindowServer can leave a window on the desktop Space alone with its all-Spaces
    /// tag still set, so it never shows over a fullscreen app (#650). Clearing the
    /// behavior and setting it back rejoins every Space, but only once the cleared
    /// one has reached WindowServer while the window is ordered in: done in one
    /// turn, AppKit coalesces the pair into nothing, and from a fullscreen Space
    /// even one turn apart lost the race once in four, so it waits 0.1s and checks
    /// again until the window is back. Call after ordering front, on every Space
    /// change and on wake: a window stranded on the Space it came up on only shows
    /// the loss once the reader leaves it. An empty behavior is a repair still
    /// pending, and saving it would restore nothing.
    func rejoinAllSpacesIfLost(tries: Int = 5) {
        guard tries > 0, isVisible, !isOnActiveSpace, !collectionBehavior.isEmpty else { return }
        let behavior = collectionBehavior
        collectionBehavior = []
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) {
            self.collectionBehavior = behavior
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { self.rejoinAllSpacesIfLost(tries: tries - 1) }
        }
    }
}

@MainActor
final class Delegate: NSObject, NSApplicationDelegate {
    private var panel: IslandPanel?
    /// The pills' own window, beside the panel and never key; see `PillsView`.
    private var pills: NSPanel?
    /// Bots' replies; see `BubblesView`. Never key, and clicks on its clear part go through.
    private var bubbles: NSPanel?
    private var composer: Composer?
    private var hotkey: ModifierTap?
    private var keys: Any?
    private var swipes: Any?
    private var presses: Any?
    private var hovers: [Any] = []
    /// One sideways swipe's travel so far, and whether it has stepped the open image yet.
    private var swiped: CGFloat = 0
    private var swipeStepped = false
    /// One pinch's magnification so far: the event carries only each step's change.
    private var pinched: CGFloat = 0
    /// The pinch under way began over the card.
    private var pinchOnCard = false
    /// ⌘Esc from anywhere, held while the panel is open: bare Esc only reaches it while it has focus,
    /// and AppKit never hands ⌘Esc to the key monitor at all.
    private var closeKey: HotKey?
    /// ⌘⇧2, beside macOS's own ⌘⇧3/4/5: a screenshot into the draft from anywhere.
    private var captureKey: HotKey?
    /// ⌘⏎ from anywhere, held while the done pill is up: Open in app on the newest.
    private var openKey: HotKey?
    /// Bare Esc from anywhere, held while the done pill is up: the pill is never key, so no key monitor sees it.
    private var dismissKey: HotKey?
    private static weak var shared: Delegate?
    /// The first of a double tap, while the panel is shut.
    private var lastTap: Date?
    /// A tap is waiting on Dray's selection; another meanwhile must not open twice.
    private var askingApp = false
    /// A tap landed while asking, which is the double tap that opens listening.
    private var dictateOnOpen = false
    private var annotation: Annotation?
    /// A hold under way: when it began, whether it opened the panel, and its microphone starting.
    private var holdStart: Date?
    private var holdOpened = false
    private var holdListening: Task<Void, Never>?
    /// The panel is up only for the voice: a held send's turn, or its reply read aloud.
    private var voiceOpened = false
    /// Over a capture's or a drawing's overlay, so dictation stays in sight and in reach.
    private static let overOverlay = NSWindow.Level(rawValue: NSWindow.Level.screenSaver.rawValue + 1)

    func applicationDidFinishLaunching(_ notification: Notification) {
        waitForServer()
        // Open PRs' checks move on their own; read them while the panel is up, as the phone does on screen.
        Timer.scheduledTimer(withTimeInterval: 30, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let composer = self?.composer, composer.shown else { return }
                Task { await composer.store.pollMarks() }
            }
        }
    }

    /// The recorder is Dray's, so quitting mid-dictation would leave its
    /// microphone open; cancel it first. A `pkill` gets past this.
    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        guard let composer, composer.dictation != .idle else { return .terminateNow }
        Task {
            await composer.cancelDictation()
            sender.reply(toApplicationShouldTerminate: true)
        }
        return .terminateLater
    }

    private static func binaryDate() -> Date? {
        (try? Bundle.main.executableURL?.resourceValues(forKeys: [.contentModificationDateKey]))?.contentModificationDate
    }
    private let startedOn = Delegate.binaryDate()
    /// Dray launched while the panel was open or a screenshot ran; the restart waits for it to end.
    private var updatePending = false
    /// The replacement is launching; a second ping meanwhile would start a second one.
    private var restarting = false

    /// An update swaps the bundle under a running island, and Dray's `open` only
    /// finds this one still up, so every Dray launch pings it and it moves itself
    /// onto the new binary — while hidden, never under the reader's hands. A
    /// screenshot hides the panel without being done with it, so it waits too.
    private func updateIfReplaced() {
        guard !restarting, let now = Self.binaryDate(), now != startedOn else { return }
        guard panel?.isVisible != true, composer?.capturing != true else {
            updatePending = true
            return
        }
        updatePending = false
        restarting = true
        let config = NSWorkspace.OpenConfiguration()
        config.createsNewApplicationInstance = true
        config.environment = ProcessInfo.processInfo.environment
        NSWorkspace.shared.openApplication(at: Bundle.main.bundleURL, configuration: config) { _, error in
            DispatchQueue.main.async {
                if error == nil { NSApp.terminate(nil) } else { self.restarting = false }
            }
        }
    }

    /// Dray starts its server before this, but a server mid-restart has no
    /// `serve-port` yet; nothing works without one, so keep looking.
    private func waitForServer() {
        guard localServer() != nil else {
            DispatchQueue.main.asyncAfter(deadline: .now() + 2) { self.waitForServer() }
            return
        }
        let server = Server(id: UUID(), name: "This Mac", url: "")
        let composer = Composer(store: Store(local: server, read: localServer), server: server.id)
        self.composer = composer
        composer.hide = { [weak self, weak composer] in
            composer?.shown = false
            self?.closeKey?.held = false
            self?.showPills()
            self?.settle()
        }
        composer.present = { [weak self] in self?.show() }
        composer.pillChanged = { [weak self] in
            guard let self, let composer = self.composer, !composer.shown else { return }
            if composer.hasPill { place() }
            showPills()
        }
        composer.reposition = { [weak self] in self?.place() }
        composer.capture = { [weak self] in self?.capture() }

        // One size for good, the cards drawn inside it: SwiftUI can animate a
        // card growing and shrinking, where a window resized under it jumps.
        // Its empty, clear part lets clicks through to whatever is beneath.
        let panel = IslandPanel(
            contentRect: NSRect(origin: .zero, size: Self.size),
            styleMask: [.nonactivatingPanel, .borderless, .fullSizeContentView],
            backing: .buffered, defer: false
        )
        // Above the menu bar, so the notch placement can sit over it.
        panel.level = .statusBar
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
        panel.isOpaque = false
        panel.backgroundColor = .clear
        // The cards draw their own; a window shadow would trace the clear window.
        panel.hasShadow = false
        panel.contentView = FirstClickHostingView(rootView: IslandView(composer: composer).environment(composer.store))
        self.panel = panel
        // A plain borderless panel cannot become key, which is the point of it.
        let pills = NSPanel(contentRect: NSRect(origin: .zero, size: Self.size),
                            styleMask: [.nonactivatingPanel, .borderless, .fullSizeContentView],
                            backing: .buffered, defer: false)
        pills.level = .statusBar
        pills.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
        pills.isOpaque = false
        pills.backgroundColor = .clear
        pills.hasShadow = false
        pills.contentView = FirstClickHostingView(rootView: PillsView(composer: composer).environment(composer.store))
        self.pills = pills
        let bubbles = NSPanel(contentRect: NSRect(origin: .zero, size: Self.size),
                              styleMask: [.nonactivatingPanel, .borderless, .fullSizeContentView],
                              backing: .buffered, defer: false)
        // Under the island's own windows, which it can sit beside.
        bubbles.level = .mainMenu
        bubbles.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
        bubbles.isOpaque = false
        bubbles.backgroundColor = .clear
        bubbles.hasShadow = false
        bubbles.contentView = FirstClickHostingView(rootView: BubblesView(composer: composer).environment(composer.store))
        // It spans the screen, so it takes the mouse only while the pointer is over a bubble:
        // left taking it, the whole window swallowed every click on what lay under it.
        bubbles.ignoresMouseEvents = true
        bubbles.acceptsMouseMovedEvents = true
        hovers = [
            NSEvent.addGlobalMonitorForEvents(matching: .mouseMoved) { [weak self] _ in self?.hoverBubbles() } as Any,
            NSEvent.addLocalMonitorForEvents(matching: .mouseMoved) { [weak self] e in self?.hoverBubbles(); return e } as Any,
        ]
        self.bubbles = bubbles
        composer.bubbles.changed = { [weak self] in self?.showBubbles() }
        // Waking strands a window without moving the reader off their Space.
        for name in [NSWorkspace.activeSpaceDidChangeNotification, NSWorkspace.didWakeNotification, NSWorkspace.screensDidWakeNotification] {
            NSWorkspace.shared.notificationCenter.addObserver(forName: name, object: nil, queue: .main) { [weak panel, weak pills, weak bubbles] _ in
                MainActor.assumeIsolated {
                    panel?.rejoinAllSpacesIfLost()
                    pills?.rejoinAllSpacesIfLost()
                    bubbles?.rejoinAllSpacesIfLost()
                }
            }
        }
        // SwiftUI keeps every timeline ticking in a window nobody can see: an open panel left
        // on another Space burned 11% of a core for a day (#759).
        NotificationCenter.default.addObserver(forName: NSWindow.didChangeOcclusionStateNotification, object: panel, queue: .main) { [weak composer, weak panel] _ in
            MainActor.assumeIsolated { composer?.onScreen = panel?.occlusionState.contains(.visible) ?? false }
        }
        // Only losing the keys moves the hint; getting them back waits for the next open, so it never flickers.
        NotificationCenter.default.addObserver(forName: NSWindow.didResignKeyNotification, object: panel, queue: .main) { [weak composer] _ in
            MainActor.assumeIsolated { composer?.keyed = false }
        }
        // A trackpad pinch over the card: out opens the transcript, in puts it away.
        // Over the card only: the panel's clear part lets a pinch through to the app beneath.
        PinchTap.onPinch = { [weak self, weak composer, weak panel] zoom, phase in
            guard let self, let composer, let panel else { return }
            // Judged once, where the pinch begins: one that starts elsewhere and
            // drifts onto the card is not the card's, and starts its own count.
            if phase == 1 {
                pinched = 0
                pinchOnCard = composer.shown
                    && NSWindow.windowNumber(at: NSEvent.mouseLocation, belowWindowWithWindowNumber: 0) == panel.windowNumber
            }
            guard pinchOnCard, composer.shown else { return }
            pinched += zoom
            let want = pinched > 0.15 ? true : pinched < -0.15 ? false : composer.transcript
            if want != composer.transcript {
                composer.transcript = want
                composer.pinched()
                NSHapticFeedbackManager.defaultPerformer.perform(.levelChange, performanceTime: .now)
            }
        }
        _ = PinchTap.start()
        // The panel's keys, here rather than on views, which answer only
        // while focus sits inside them. Key codes: Escape 53, N 45, F 3, ↓ 125, ↑ 126, A 0, E 14, T 17, P 35, Tab 48.
        keys = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak composer, weak panel] e in
            // A capture's overlay holds the keys while it runs: Esc there cancels it, not the panel.
            guard panel?.isVisible == true, let composer, composer.shown, !composer.capturing else { return e }
            // An open image takes every key: ← → step it, Esc closes it, and nothing
            // reaches the draft under it, or Return would send what the reader cannot see.
            if composer.viewing != nil {
                switch e.keyCode {
                case 53: composer.viewing = nil
                case 123: composer.step(-1)
                case 124: composer.step(1)
                default: break
                }
                return nil
            }
            let mods = e.modifierFlags.intersection([.command, .shift, .option, .control])
            switch (e.keyCode, mods) {
            // Throwing away speech takes ⌘Esc, the hot key below: a bare Esc is too easy a slip mid-sentence.
            case (53, _) where composer.listening: break
            case (53, _): composer.escape()
            // A card takes Return to submit its answers, and digits to pick a permission option.
            case (36, []) where composer.isQuestions && !composer.listing: composer.submits += 1
            case (36, []) where composer.ask == nil:
                if composer.listShown { composer.choose() } else { Task { await composer.send() } }
            // Unless the caret is in a card's text box, where a digit is typed.
            case (let code, []) where composer.ask != nil && Self.digits[code] != nil && !(panel?.firstResponder is NSText):
                // One press, one answer: a key held past the first card went on to answer the next one unread.
                if !e.isARepeat { composer.pickOption(Self.digits[code]!) }
            case (45, .command): composer.pick(.new)
            case (3, .command): composer.searches += 1
            case (36, .command): composer.addTyped()
            case (1, .command) where composer.ask == nil: Task { await composer.saveDraft() }
            // The app's composer chords, only where the bar they drive is drawn.
            case (0, [.command, .shift]) where composer.target == .new: composer.nextAgent()
            case (14, [.command, .shift]) where composer.target == .new: composer.nextEffort()
            case (17, [.command, .shift]) where composer.target == .new: composer.worktree.toggle()
            case (35, [.command, .shift]) where composer.target == .new: composer.nextProject()
            case (48, .shift) where composer.target == .new: composer.nextModel()
            // A closed list opens on an arrow only over an empty input; over
            // text, and in a row's or a card's own box, the arrows belong to the caret.
            case (125, []) where composer.arrowsMoveList: composer.move(1)
            case (126, []) where composer.arrowsMoveList: composer.move(-1)
            default: return Self.forward(e) ? nil : e
            }
            return nil
        }
        // A two-finger sideways swipe steps an open image, once a swipe, the way
        // the fingers went: left for the next. Its momentum is swallowed too.
        presses = NSEvent.addLocalMonitorForEvents(matching: .leftMouseDown) { [weak self, weak composer] e in
            guard let w = e.window, w === self?.bubbles, let composer else { return e }
            let at = { (e: NSEvent) in CGPoint(x: e.locationInWindow.x, y: w.frame.height - e.locationInWindow.y) }
            guard composer.bubbles.mouse(e, at: at(e)) else { return e }
            // A quick click can be up before tracking starts, and tracking then waits on an up already gone.
            if NSEvent.pressedMouseButtons & 1 == 0, let up = NSEvent.mouseEvent(
                with: .leftMouseUp, location: e.locationInWindow, modifierFlags: [], timestamp: e.timestamp,
                windowNumber: e.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 0) {
                composer.bubbles.mouse(up, at: at(up))
                return nil
            }
            // Tracked to the mouse going up, wherever: a thrown bubble's drag ends past the
            // window's edge, where neither the window nor a `DragGesture` ever heard it.
            w.trackEvents(matching: [.leftMouseDragged, .leftMouseUp], timeout: NSEvent.foreverDuration, mode: .eventTracking) { e, stop in
                guard let e else { return }
                composer.bubbles.mouse(e, at: at(e))
                if e.type == .leftMouseUp { stop.pointee = true }
            }
            return nil
        }
        swipes = NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { [weak self, weak composer] e in
            guard let self, let composer else { return e }
            if let w = e.window, w === self.bubbles {
                composer.bubbles.scroll(e, at: CGPoint(x: e.locationInWindow.x, y: w.frame.height - e.locationInWindow.y))
                return nil
            }
            guard composer.viewing != nil else { return Self.sidewaysGoesSomewhere(e) ? e : nil }
            if e.phase == .began { swiped = 0; swipeStepped = false }
            guard e.phase == .changed, !swipeStepped, abs(e.scrollingDeltaX) > abs(e.scrollingDeltaY) else { return nil }
            // Natural scrolling reports the fingers' own direction; the other setting flips it.
            swiped += e.isDirectionInvertedFromDevice ? e.scrollingDeltaX : -e.scrollingDeltaX
            if abs(swiped) > 30 {
                swipeStepped = true
                composer.step(swiped < 0 ? 1 : -1)
            }
            return nil
        }

        hotkey = ModifierTap({ [weak self] in self?.pressed() }, hold: { [weak self] in self?.held($0) })
        composer.voice.changed = { [weak self] in self?.voiceChanged() }
        composer.voice.started = { [weak composer] key, bot, text in
            guard let composer, composer.bubblesOn else { return }
            composer.bubbles.add(key, bot, title: composer.store.items[key]?.title ?? "Task", text)
        }
        composer.bubbles.thrown = { [weak composer] m in composer?.voice.skip(m.key, m.text) }
        composer.bubbles.opened = { [weak composer] m in
            guard let composer else { return }
            composer.voice.skip(m.key, m.text)
            Task { await composer.showInApp(m.key) }
        }
        composer.store.onAgentEvent = { [weak composer] key, e in composer?.heard(key, e) }
        // One chord to remember: mid-recording it throws the speech away, and
        // the next press closes the panel.
        closeKey = HotKey(key: kVK_Escape, mods: cmdKey) { [weak composer] in
            guard let composer else { return }
            if composer.listening { Task { await composer.cancelDictation() } } else { composer.hide() }
        }
        openKey = HotKey(key: kVK_Return, mods: cmdKey) { [weak composer] in
            guard let composer, composer.donePillUp, let key = composer.done.last else { return }
            composer.openDoneInApp(key)
        }
        dismissKey = HotKey(key: kVK_Escape, mods: 0) { [weak composer] in
            guard let composer, composer.donePillUp else { return }
            composer.done = []
        }
        composer.recordingChanged = { [weak self] recording in
            if recording { self?.startAnnotation() } else { self?.endAnnotation() }
        }
        composer.takeKeys = { [weak self] in self?.panel?.makeKeyAndOrderFront(nil) }
        registerCapture()
        // Dray's Settings writes the picks and then says so, through `notifyutil -p`.
        // A C callback captures nothing, so it finds the delegate through a static;
        // `NSApp.delegate` is SwiftUI's adaptor, not this.
        Self.shared = self
        CFNotificationCenterAddObserver(CFNotificationCenterGetDarwinNotifyCenter(), nil, { _, _, _, _, _ in
            DispatchQueue.main.async {
                MainActor.assumeIsolated { Delegate.shared?.prefsChanged() }
            }
        }, "com.yogesh.dray.island.prefs" as CFString, nil, .deliverImmediately)
        CFNotificationCenterAddObserver(CFNotificationCenterGetDarwinNotifyCenter(), nil, { _, _, _, _, _ in
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    Delegate.shared?.prefsChanged()
                    Delegate.shared?.show()
                }
            }
        }, "com.yogesh.dray.island.show" as CFString, nil, .deliverImmediately)
        // Tells Dray this island reads `<id>.<n>` events and their notes: an older one still running reads neither.
        try? FileManager.default.createDirectory(at: Self.doneDir, withIntermediateDirectories: true)
        try? String(ProcessInfo.processInfo.processIdentifier).write(to: Self.eventsMarker, atomically: true, encoding: .utf8)
        // A session finished where Dray would have posted its banner. The ids
        // queue under `island.done`, since a Darwin notification carries none.
        CFNotificationCenterAddObserver(CFNotificationCenterGetDarwinNotifyCenter(), nil, { _, _, _, _, _ in
            DispatchQueue.main.async {
                MainActor.assumeIsolated { Delegate.shared?.sessionsDone() }
            }
        }, "com.yogesh.dray.island.done" as CFString, nil, .deliverImmediately)
        CFNotificationCenterAddObserver(CFNotificationCenterGetDarwinNotifyCenter(), nil, { _, _, _, _, _ in
            DispatchQueue.main.async {
                MainActor.assumeIsolated { Delegate.shared?.updateIfReplaced() }
            }
        }, "com.yogesh.dray.island.update" as CFString, nil, .deliverImmediately)
        // Dray's window connected to a machine or lost one.
        CFNotificationCenterAddObserver(CFNotificationCenterGetDarwinNotifyCenter(), nil, { _, _, _, _, _ in
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    guard let composer = Delegate.shared?.composer else { return }
                    Task { await composer.followApp() }
                }
            }
        }, "com.yogesh.dray.island.links" as CFString, nil, .deliverImmediately)
        // The tap's twin for other processes: Dray.app, or a script driving the panel.
        DistributedNotificationCenter.default().addObserver(forName: .init("com.yogesh.dray.island.tap"), object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.pressed() }
        }
        // The hold's twin, `began` then `released`, for a script trying push-to-talk with no key down.
        DistributedNotificationCenter.default().addObserver(forName: .init("com.yogesh.dray.island.hold"), object: nil, queue: .main) { [weak self] n in
            MainActor.assumeIsolated { self?.held(n.object as? String == "began" ? .began : .released) }
        }
    }

    /// Dray's inbox, one file per event holding its note; `island_done_dir` in apps.rs names it too.
    static let doneDir = FileManager.default.homeDirectoryForCurrentUser
        .appendingPathComponent("Library/Caches/com.yogesh.dray.island/done")
    /// This island's pid, which `island_reads_events` in apps.rs matches against the running one.
    static let eventsMarker = doneDir.deletingLastPathComponent().appendingPathComponent("events-pid")
    /// A bot chat's waiting tasks, `<id>.json`, beside the inbox so an island that reads none never takes one for an event.
    static let waitingDir = doneDir.deletingLastPathComponent().appendingPathComponent("waiting")

    /// Takes the sessions Dray dropped, oldest first, deleting only the files
    /// read, so one landing meanwhile waits for its own notification. A file's
    /// text is what the pill says in place of "Done"; empty, it is a finished turn.
    /// A note's rows, where Dray sent them, wait in `waitingDir`.
    func sessionsDone() {
        let fm = FileManager.default
        let files = (try? fm.contentsOfDirectory(at: Self.doneDir, includingPropertiesForKeys: [.contentModificationDateKey])) ?? []
        func stamp(_ url: URL) -> Date { (try? url.resourceValues(forKeys: [.contentModificationDateKey]))?.contentModificationDate ?? .distantPast }
        for file in files.sorted(by: { stamp($0) < stamp($1) }) {
            let note = (try? String(contentsOf: file, encoding: .utf8)) ?? ""
            try? fm.removeItem(at: file)
            // `<id>.<n>`, one file per event; a bare id is an older Dray's.
            let id = String(file.lastPathComponent.prefix { $0 != "." })
            var rows: [WaitingTask]?
            if !note.isEmpty {
                // Moved aside before the read, so a newer notice's rows landing meanwhile are never deleted unread.
                let held = Self.waitingDir.appendingPathComponent("\(id).json")
                let taken = Self.waitingDir.appendingPathComponent("\(id).\(UUID().uuidString).taken")
                if (try? fm.moveItem(at: held, to: taken)) != nil {
                    rows = (try? Data(contentsOf: taken)).flatMap { try? JSONDecoder().decode([WaitingTask].self, from: $0) }
                    try? fm.removeItem(at: taken)
                }
            }
            composer?.finished(id, note: note.isEmpty ? nil : note, rows: rows?.isEmpty == true ? nil : rows)
        }
    }

    /// The screenshot chord Settings picked: a Carbon key code and modifier
    /// mask, `none` for no chord, ⌘⇧2 when nothing is stored.
    private func registerCapture() {
        captureKey?.held = false
        captureKey = nil
        let stored = UserDefaults.standard.string(forKey: "island.captureKey")
        guard stored != "none" else {
            UserDefaults.standard.set(false, forKey: "island.captureTaken")
            return
        }
        let parts = (stored ?? "").split(separator: " ").compactMap { Int($0) }
        let (key, mods) = parts.count == 2 ? (parts[0], parts[1]) : (kVK_ANSI_2, cmdKey | shiftKey)
        let hotKey = HotKey(key: key, mods: mods) { [weak self] in self?.capture() }
        hotKey.held = true
        captureKey = hotKey
        // Settings reads this back to say the chord does nothing.
        UserDefaults.standard.set(!hotKey.registered, forKey: "island.captureTaken")
    }

    func prefsChanged() {
        composer?.reloadPrefs()
        registerCapture()
        place()
    }

    /// A tap opens the panel; a tap on an open one starts or stops dictating.
    /// So a double tap opens it listening, with no timer to wait out. Settings'
    /// double-tap pick opens only on a second tap close behind the first, read
    /// at every press like the key, so a stray tap never puts the panel up.
    private func pressed() {
        guard let composer else { return }
        if composer.shown, composer.sent {
            // Under Sent the panel is on its way out, so a tap opens it afresh
            // rather than dictating; the new visit cancels the pending close.
            composer.opened()
            panel?.makeKeyAndOrderFront(nil)
        } else if composer.shown, panel?.isOnActiveSpace == false {
            // Open on a Space the reader cannot see: bring it here rather than dictate unseen.
            panel?.rejoinAllSpacesIfLost()
        } else if composer.shown {
            Task { await composer.toggleDictation() }
        } else if askingApp {
            // The panel is on its way up, so this is the tap that dictates.
            dictateOnOpen.toggle()
        } else if UserDefaults.standard.string(forKey: "island.tap") == "double",
                  lastTap.map({ Date().timeIntervalSince($0) > 0.4 }) ?? true {
            lastTap = Date()
        } else {
            lastTap = nil
            open()
        }
    }

    /// The key held: push-to-talk to the chat Dray has open when it is in front,
    /// else to the session the island has picked. Holding pauses a reply being
    /// read aloud and opens the panel listening; letting go sends, the paused
    /// reply carries on, and a bot's answer to it is read aloud after. A hold too
    /// short to hold words, or one a key or click broke, throws the words away.
    private func held(_ h: ModifierTap.Hold) {
        guard let composer else { return }
        switch h {
        case .began:
            guard !composer.capturing, [.idle, .recording].contains(composer.dictation) else { return }
            composer.voice.pause()
            // The key went down when a press became a hold, 0.4s before this.
            holdStart = Date().addingTimeInterval(-0.4)
            holdOpened = !composer.shown
            holdListening = Task {
                // Over Dray, the chat its window has open; elsewhere, the island's own pick.
                if holdOpened, Composer.drayInFront { await composer.adoptAppSelection() }
                show(keyed: false)
                // In the same turn as the show, which clears it, so no frame draws the draft.
                composer.holding = true
                // A release during the setup above leaves nothing to listen to.
                if composer.dictation == .idle, holdStart != nil { await composer.startDictation() }
            }
        case .released:
            guard let start = holdStart else { return }
            holdStart = nil
            // Timed at the release, not after the microphone's start, which can run long.
            let length = Date().timeIntervalSince(start)
            Task {
                // Speech held by the hold carries on once it is over, however it ended.
                defer { composer.voice.resume() }
                await holdListening?.value
                guard length > 0.6 else { return await dropHold() }
                // A new task's draft keeps the words, shown: a hold should never start a task.
                guard let key = composer.key else {
                    await composer.stopDictation()
                    composer.holding = false
                    return
                }
                let bot = composer.store.bot(key)
                if bot != nil, composer.speaks || composer.bubblesOn { composer.voice.arm(key) }
                if await composer.send(flashing: false) {
                    // A bot's face stays up, small, through its turn and its spoken reply; anyone else's send closes.
                    // With bubbles on, the face in the reply's bubble group does the talking instead.
                    guard bot != nil, !composer.bubblesOn, composer.voice.waitingKey != nil || composer.voice.state != .idle else { return composer.hide() }
                    voiceOpened = true
                } else {
                    // A failed send's draft and notice come back on the panel, the one time it shows.
                    composer.voice.disarm()
                    // Nothing heard is a hold that said nothing: it closes as a short one does.
                    if composer.rows.isEmpty, composer.typing.isEmpty { composer.hide() } else { composer.holding = false }
                }
            }
        case .cancelled:
            guard holdStart != nil else { return }
            holdStart = nil
            Task {
                defer { composer.voice.resume() }
                await holdListening?.value
                await dropHold()
            }
        }
    }

    /// A reply read aloud puts the panel up on its bot, drawn as recording is, and
    /// takes it down after; with bubbles on, the face by its bubble talks instead.
    /// Never key: it lands while the reader works elsewhere.
    private func voiceChanged() {
        guard let composer, let panel else { return }
        if composer.voice.state != .idle, let key = composer.voice.key, !composer.bubblesOn {
            // The next reply in the queue is another bot's: its face takes over, unless the reader is talking.
            if composer.shown, voiceOpened, !composer.holding, composer.dictation == .idle, composer.key != key {
                composer.target = .session(key)
            }
            guard !composer.shown else { return }
            composer.target = .session(key)
            place()
            panel.orderFrontRegardless()
            panel.rejoinAllSpacesIfLost()
            composer.shown = true
            voiceOpened = true
        } else if composer.voice.state == .idle, composer.voice.waitingKey == nil, voiceOpened {
            voiceOpened = false
            if composer.shown, composer.dictation == .idle { composer.hide() }
        }
    }

    private func dropHold() async {
        guard let composer else { return }
        await composer.cancelDictation()
        if holdOpened { composer.hide() } else { composer.holding = false }
    }

    /// A tap over Dray's window opens on the session that window has open,
    /// asked before the panel shows so the title never flips under the reader.
    /// The app answers nothing unless its window has focus, so every tap asks.
    private func open() {
        guard let composer, !askingApp else { return }
        askingApp = true
        Task {
            await composer.adoptAppSelection()
            askingApp = false
            show()
            if dictateOnOpen {
                dictateOnOpen = false
                await composer.toggleDictation()
            }
        }
    }

    /// The shot flies into the notch and joins the draft. Mid-recording the
    /// panel stays up under the overlay, so dictation can be seen running on,
    /// and the words so far are cut off ahead of the shot with the microphone
    /// left open, so speech and shots land in the order they came. Otherwise
    /// the panel steps aside, and comes back only if it was open.
    private func capture() {
        // Claimed here, before the first await: a second ⌘⇧2 while the first
        // is still reading the displays would otherwise start a second overlay.
        guard let composer, let panel, !composer.capturing, [.idle, .recording].contains(composer.dictation) else { return }
        composer.capturing = true
        dismissKey?.held = false
        let recording = composer.dictation == .recording, wasShown = composer.shown
        let slot = composer.reserveShot()
        let cut = recording ? Task { await composer.cutDictation(before: slot) } : nil
        if recording {
            // Shown under the overlay, which is ordered in after it, so the
            // overlay takes the mouse. Never `ignoresMouseEvents`: once set
            // either way, the panel's clear part stops passing clicks through
            // for good, and the whole frame swallows every click.
            panel.level = .screenSaver
        } else if wasShown {
            composer.hide()
        }
        Task {
            defer {
                composer.capturing = false
                dismissKey?.held = composer.donePillUp
                // Dictation may have stopped during the flight or the cut, where `endAnnotation` left the level to this.
                panel.level = annotation == nil ? .statusBar : Self.overOverlay
                if updatePending { updateIfReplaced() }
            }
            var shot: Capture.Shot?
            var failed: String?
            do {
                shot = try await Capture.run()
            } catch {
                failed = error.localizedDescription
            }
            panel.level = annotation == nil ? .statusBar : Self.overOverlay
            if recording { panel.makeKeyAndOrderFront(nil) } else if wasShown { show() } else { place() }
            if let shot { await Capture.fly(shot.image, from: shot.frame, to: flyTarget()) }
            // The cut transcribes while the overlay is up; its words go first.
            await cut?.value
            withAnimation(.spring(duration: 0.4, bounce: 0.5)) { composer.fillShot(slot, shot?.path) }
            // After the row, which retires a notice.
            if let failed { composer.notice = failed }
        }
    }

    /// `keyed` false leaves the keys with the app beneath: a held-⌃ visit talks, it never types.
    func show(keyed: Bool = true) {
        guard let panel, let composer else { return }
        // Already open, perhaps on a Space the reader left.
        if composer.shown { return panel.rejoinAllSpacesIfLost() }
        composer.opened()
        place()
        if keyed { panel.makeKeyAndOrderFront(nil) } else { panel.orderFrontRegardless() }
        panel.rejoinAllSpacesIfLost()
        composer.shown = true
        closeKey?.held = true
        openKey?.held = false
        dismissKey?.held = false
    }

    /// The bubbles' window up while there is a bubble, and away after the last one's exit.
    private func showBubbles() {
        guard let bubbles, let composer else { return }
        if !composer.bubbles.queues.isEmpty {
            if !bubbles.isVisible { place() }
            bubbles.orderFrontRegardless()
            bubbles.rejoinAllSpacesIfLost()
        } else {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in
                guard let self, let composer = self.composer, composer.bubbles.queues.isEmpty else { return }
                self.bubbles?.orderOut(nil)
            }
        }
    }

    /// Takes the window down once the close animation has run, unless
    /// something reopened it meanwhile; leaving is what hands the keys back.
    private func settle() {
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) { [weak self] in
            guard let self, let panel, let composer, !composer.shown else { return }
            panel.orderOut(nil)
            // A held transcript takes every event its session sends. The pinned one stays,
            // or every open would read it again and the card grow under the reader.
            composer.store.dropTranscripts(keeping: composer.key)
            if updatePending { updateIfReplaced() }
        }
    }

    /// The pill window up while there is a pill to draw, and away otherwise.
    /// Drawn, never key: a pill must not take keys from the app being typed in.
    private func showPills() {
        guard let pills, let composer else { return }
        openKey?.held = composer.donePillUp
        // A capture's overlay takes Esc to cancel; a hot key would get it first.
        dismissKey?.held = composer.donePillUp && !composer.capturing
        if composer.hasPill {
            pills.orderFrontRegardless()
            pills.rejoinAllSpacesIfLost()
        } else {
            // After the pill's own exit, which the view animates.
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.35) { [weak self] in
                guard let self, let composer = self.composer, !composer.hasPill else { return }
                self.pills?.orderOut(nil)
            }
        }
    }

    /// False for a sideways swipe over nothing that scrolls sideways, which is
    /// dropped: AppKit rubber-bands whatever scroll view sits under it, and the
    /// whole transcript slid with the fingers. A wide code block still scrolls.
    private static func sidewaysGoesSomewhere(_ e: NSEvent) -> Bool {
        guard abs(e.scrollingDeltaX) > abs(e.scrollingDeltaY) else { return true }
        var view = e.window?.contentView?.hitTest(e.locationInWindow)
        while let v = view {
            if let s = v as? NSScrollView, (s.documentView?.frame.width ?? .infinity) > s.contentSize.width + 1 { return true }
            view = v.superview
        }
        return false
    }

    /// Key codes of 1 through 9, which are not in order on the keyboard.
    private static let digits: [UInt16: Int] = [18: 0, 19: 1, 20: 2, 21: 3, 23: 4, 22: 5, 26: 6, 28: 7, 25: 8]

    /// The ⌘ and ⌘⇧ chords a text box answers: A C V X Z by letter, so any
    /// layout's ⌘V still pastes here, and ⌫, ⌦ and the arrows by key.
    private static let editingLetters: Set<String> = ["a", "c", "v", "x", "z"]
    private static let editingKeys: Set<UInt16> = [51, 117, 123, 124, 125, 126]

    private static func editing(_ e: NSEvent) -> Bool {
        editingKeys.contains(e.keyCode) || editingLetters.contains(e.charactersIgnoringModifiers?.lowercased() ?? "")
    }

    /// Hands a chord the panel has no use for to the app beneath, the one
    /// macOS still counts as frontmost behind a nonactivating panel, so ⌘⇧]
    /// switches its tab as if the panel were not there. Posting into another
    /// app takes Accessibility; without it the chord stays here, unanswered,
    /// as it always was, and the first one asks for the grant.
    private static func forward(_ e: NSEvent) -> Bool {
        // ⌃Tab and ⌃⇧Tab too; every other ⌃ chord is the text box's own Emacs keys.
        let mods = e.modifierFlags.intersection([.command, .shift, .option, .control])
        let unused = mods.contains(.command)
            ? !mods.isDisjoint(with: [.option, .control]) || !editing(e)
            : mods.subtracting(.shift) == .control && e.keyCode == 48
        guard unused, let cg = e.cgEvent, let app = NSWorkspace.shared.frontmostApplication,
              app.processIdentifier != getpid() else { return false }
        guard CGPreflightPostEventAccess() else {
            CGRequestPostEventAccess()
            return false
        }
        cg.postToPid(app.processIdentifier)
        // The release too, which the panel would otherwise keep.
        if let up = cg.copy() {
            up.type = .keyUp
            up.postToPid(app.processIdentifier)
        }
        return true
    }

    /// Where a shot flies: into the open card's rows, or into the notch itself
    /// while the panel is away.
    private func flyTarget() -> NSPoint {
        guard let panel, let composer else { return .zero }
        let f = panel.frame
        return switch (composer.placement, composer.shown) {
        case (.notch, true): NSPoint(x: f.midX, y: f.maxY - composer.notchHeight - 40)
        case (.notch, false): NSPoint(x: f.midX, y: f.maxY - composer.notchHeight / 2)
        case (.bottom, true): NSPoint(x: f.midX, y: f.minY + Composer.shadowRoom + 60)
        case (.bottom, false): NSPoint(x: f.midX, y: f.minY + Composer.shadowRoom)
        }
    }

    /// Drawing on the screen is part of dictating: the overlay is up while the
    /// microphone records, and holding ⇧ draws on it.
    private func startAnnotation() {
        guard let composer, let panel, annotation == nil else { return }
        annotation = Annotation(composer: composer) { [weak self] shot in
            guard let self else { return }
            await Capture.fly(shot.image, from: shot.frame, to: flyTarget())
        }
        if annotation != nil { panel.level = Self.overOverlay }
    }

    /// Takes the moment still being drawn, if any, and puts the screen back.
    private func endAnnotation() {
        guard let a = annotation else { return }
        annotation = nil
        // A screenshot still open keeps the island over its overlay; it puts the level back itself.
        if composer?.capturing != true { panel?.level = .statusBar }
        Task { await a.end() }
    }

    /// Room for the composer, the task list and an open dropdown, plus shadow.
    static let size = CGSize(width: Composer.width + 48, height: 680)

    /// Anchors the panel to its placement: hanging from the notch, or centred
    /// above the Dock. A notch pick on a display with none falls to top centre.
    private func place() {
        guard let panel, let composer else { return }
        let notched = NSScreen.screens.first { $0.safeAreaInsets.top > 0 }
        let screen = (composer.placement == .notch ? notched : nil) ?? NSScreen.main ?? NSScreen.screens[0]
        let size = Self.size
        let origin = switch composer.placement {
        case .notch: NSPoint(x: screen.frame.midX - size.width / 2, y: screen.frame.maxY - size.height)
        case .bottom: NSPoint(x: screen.visibleFrame.midX - size.width / 2, y: screen.visibleFrame.minY + Self.hiddenDock(screen) - Composer.shadowRoom)
        }
        composer.notchHeight = composer.placement == .notch ? screen.safeAreaInsets.top : 0
        panel.setFrame(NSRect(origin: origin, size: size), display: true)
        pills?.setFrame(NSRect(origin: origin, size: size), display: true)
        // Bubbles sit top right, across 55–85% of the width, faces just left of that, from a fifth of the way down.
        let sf = screen.frame, vf = screen.visibleFrame
        composer.bubbleWidth = (sf.width * 0.3).rounded()
        composer.bubbleLeft = sf.width * 0.55 - BubblesView.face - BubblesView.gutter
        composer.bubbleTop = max(sf.height * 0.2 - (sf.maxY - vf.maxY), 12)
        // The screen's whole width, so a bubble swiped either way fades out before any edge could cut it.
        bubbles?.setFrame(NSRect(x: sf.minX, y: vf.minY, width: sf.width, height: vf.height), display: true)
    }

    private func hoverBubbles() {
        guard let w = bubbles, w.isVisible, let composer else { return }
        let p = NSEvent.mouseLocation
        let over = composer.bubbles.covers(CGPoint(x: p.x - w.frame.minX, y: w.frame.maxY - p.y))
        if w.ignoresMouseEvents == over { w.ignoresMouseEvents = !over }
    }

    /// A Dock that hides itself reserves nothing in `visibleFrame`, so the panel
    /// sat on the screen's edge and the Dock slid up over it. Its height is
    /// read off its own icon size.
    /// ponytail: tile size plus the Dock's margins, measured at 63pt; magnification
    /// and a Dock on another display are not read.
    private static func hiddenDock(_ screen: NSScreen) -> CGFloat {
        let dock = "com.apple.dock" as CFString
        guard screen.visibleFrame.minY == screen.frame.minY,
              CFPreferencesCopyAppValue("autohide" as CFString, dock) as? Bool == true,
              (CFPreferencesCopyAppValue("orientation" as CFString, dock) as? String ?? "bottom") == "bottom"
        else { return 0 }
        let tile = CFPreferencesCopyAppValue("tilesize" as CFString, dock) as? CGFloat ?? 48
        return tile + 20
    }
}

/// The reader's modifier tapped alone: down and up within 0.4s with no key or
/// click between, so ⌃C and a ⌃-click never count. Only modifier changes are
/// watched, which needs no Accessibility grant — one tied to the build was lost
/// on every rebuild. The keys and clicks between are read off the system's own
/// event counters, which need nothing either. With Hold to talk on, the same key
/// held past 0.4s alone is push-to-talk instead: a key, click or scroll
/// meanwhile cancels it.
final class ModifierTap {
    enum Hold { case began, released, cancelled }
    private var downAt: Date?
    private var inputsAtDown: UInt32 = 0
    private var holding = false
    private var monitors: [Any] = []

    /// Dray's Settings writes `island.key` and `island.hold`; read at every press,
    /// so a change lands without a restart.
    private static var key: NSEvent.ModifierFlags {
        switch UserDefaults.standard.string(forKey: "island.key") {
        case "option": .option
        case "command": .command
        default: .control
        }
    }

    /// The key's symbol, for the placeholder.
    static var symbol: String {
        switch key {
        case .option: "⌥"
        case .command: "⌘"
        default: "⌃"
        }
    }

    init(_ action: @escaping () -> Void, hold: @escaping (Hold) -> Void) {
        let handle: (NSEvent) -> Void = { [weak self] e in
            guard let self else { return }
            let mods = e.modifierFlags.intersection(.deviceIndependentFlagsMask).subtracting([.capsLock, .numericPad, .function])
            if holding {
                holding = false
                downAt = nil
                hold(mods.isEmpty && Self.inputs() == inputsAtDown ? .released : .cancelled)
            } else if mods == Self.key {
                let at = Date()
                downAt = at
                inputsAtDown = Self.inputs()
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { [weak self] in
                    guard let self, downAt == at, Self.inputs() == inputsAtDown,
                          UserDefaults.standard.string(forKey: "island.hold") == "on" else { return }
                    holding = true
                    hold(.began)
                    watch(hold)
                }
            } else if mods.isEmpty, let d = downAt, Date().timeIntervalSince(d) < 0.4, Self.inputs() == inputsAtDown {
                downAt = nil
                action()
            } else {
                downAt = nil
            }
        }
        monitors = [
            NSEvent.addGlobalMonitorForEvents(matching: .flagsChanged, handler: handle) as Any,
            // Global monitors skip this app's own events, so the panel needs its own.
            NSEvent.addLocalMonitorForEvents(matching: .flagsChanged) { handle($0); return $0 } as Any,
        ]
    }

    /// A ⌃C or ⌃-click partway through a hold was never meant for the island: let it go at once.
    private func watch(_ hold: @escaping (Hold) -> Void) {
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { [weak self] in
            guard let self, holding else { return }
            guard Self.inputs() == inputsAtDown else {
                holding = false
                downAt = nil
                return hold(.cancelled)
            }
            watch(hold)
        }
    }

    /// Keys pressed, clicks and scrolls made since login, every source together.
    private static func inputs() -> UInt32 {
        [CGEventType.keyDown, .leftMouseDown, .rightMouseDown, .otherMouseDown, .scrollWheel].reduce(0) {
            $0 &+ CGEventSource.counterForEventType(.combinedSessionState, eventType: $1)
        }
    }
}

/// A Carbon hot key: it reaches the panel whether or not the panel has focus,
/// and needs no Accessibility grant. Held only while wanted, so the chord is
/// every other app's the rest of the time.
final class HotKey {
    private static var actions: [UInt32: () -> Void] = [:]
    private static var installed = false
    private let id: UInt32
    private let key: UInt32
    private let mods: UInt32
    private var ref: EventHotKeyRef?

    init(key: Int, mods: Int, _ action: @escaping () -> Void) {
        Self.install()
        id = UInt32(Self.actions.count + 1)
        self.key = UInt32(key)
        self.mods = UInt32(mods)
        Self.actions[id] = action
    }

    /// Whether the system took the chord; another app's hot key can hold it.
    private(set) var registered = false

    var held = false {
        didSet {
            guard held != oldValue else { return }
            if held {
                registered = RegisterEventHotKey(key, mods, EventHotKeyID(signature: 0x4452_4159, id: id), GetApplicationEventTarget(), 0, &ref) == noErr
            } else if let ref {
                UnregisterEventHotKey(ref)
                self.ref = nil
            }
        }
    }

    /// One handler for every hot key, told apart by the id each registered with.
    private static func install() {
        guard !installed else { return }
        installed = true
        var spec = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
        InstallEventHandler(GetApplicationEventTarget(), { _, event, _ in
            var hit = EventHotKeyID()
            GetEventParameter(event, EventParamName(kEventParamDirectObject), EventParamType(typeEventHotKeyID), nil, MemoryLayout<EventHotKeyID>.size, nil, &hit)
            let id = hit.id
            DispatchQueue.main.async { HotKey.actions[id]?() }
            return noErr
        }, 1, &spec, nil, nil)
    }
}
