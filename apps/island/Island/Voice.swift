import AppKit
import AVFoundation
import Foundation
import Observation

/// A bot's reply read aloud when its turn ends, a Labs switch, by Phonon 31m
/// (huggingface.co/gradium/phonon-31m-en). It runs in Python, so it lives in
/// `speak.py` under a venv of its own, which Dray's Settings downloads; one
/// process kept warm between replies and quit once idle.
///
/// Replies queue: each is spoken whole, in the order its turn ended, and the
/// helper makes the next while the one before plays. A hold pauses the voice
/// and the queue behind it; letting go carries on where it stopped.
@MainActor @Observable
final class Voice {
    enum State { case idle, loading, speaking }
    private(set) var state = State.idle { didSet { if state != oldValue { changed() } } }
    /// Who is talking, for the face.
    private(set) var bot: Bot?
    private(set) var key: SessionKey? { didSet { if key != oldValue { changed() } } }
    /// Held by a ⌃ hold: nothing plays, and what comes waits.
    private(set) var paused = false
    /// The output's peak now, as the microphone's level reads, so the face hears it the same way.
    private(set) var level: Float = 0
    @ObservationIgnored var changed: () -> Void = {}
    /// A reply's sound reached the output (or never will): its bubble shows now.
    @ObservationIgnored var started: (SessionKey, Bot, String) -> Void = { _, _, _ in }

    /// Sends waiting on their reply, oldest first; `landed` once its prompt reached
    /// the chat, so a turn already running when it was sent never speaks for it.
    @ObservationIgnored private var armed: [(key: SessionKey, landed: Bool)] = [] {
        didSet { waitingKey = armed.last?.key }
    }
    /// The chat whose turn a held-⌃ send is waiting on, for the face held small meanwhile.
    private(set) var waitingKey: SessionKey? { didSet { if waitingKey != oldValue { changed() } } }

    static let dir = FileManager.default.homeDirectoryForCurrentUser.appending(path: "Library/Caches/DrayIsland/phonon")
    /// Settings' Voice replies download, done: the venv and the weights, `.done` written last.
    static var installed: Bool {
        ["model/model.q8.gguf", ".venv/bin/python", ".done"].allSatisfy {
            FileManager.default.fileExists(atPath: dir.appending(path: $0).path)
        }
    }
    private static let log = dir.deletingLastPathComponent().appending(path: "voice.log")
    @ObservationIgnored private var helper: Process?
    @ObservationIgnored private var input: FileHandle?
    @ObservationIgnored private var ready = false
    @ObservationIgnored private var starting: Task<Bool, Never>?
    @ObservationIgnored private var bytes = Data()
    @ObservationIgnored private var idleQuit: Task<Void, Never>?

    @ObservationIgnored private let engine = AVAudioEngine()
    @ObservationIgnored private let player = AVAudioPlayerNode()
    @ObservationIgnored private let format = AVAudioFormat(standardFormatWithSampleRate: 48000, channels: 1)!

    /// One chunk of a reply as it comes: played once enough is in that the rest
    /// will keep up. The model makes speech ~15× faster than it plays, so a
    /// tenth of a second held is plenty.
    private struct Chunk {
        var need: Double
        var bufs: [AVAudioPCMBuffer] = []
        var complete = false
        var playing = false
    }
    private final class Reply {
        let id: Int32, key: SessionKey, bot: Bot, text: String
        /// The answer to a held-⌃ send, spoken even over Dray.
        var fromHold = false
        var chunks: [Chunk] = []
        var ended = false
        var shown = false
        var heard = false
        /// When the first sound was scheduled, for the start time in the log.
        var asked = Date()
        init(_ id: Int32, _ key: SessionKey, _ bot: Bot, _ text: String) { (self.id, self.key, self.bot, self.text) = (id, key, bot, text) }
    }
    @ObservationIgnored private var queue: [Reply] = []
    @ObservationIgnored private var nextId: Int32 = 0
    /// Buffers scheduled on the player and not yet played, and their length in seconds.
    @ObservationIgnored private var scheduled = 0
    @ObservationIgnored private var ahead = 0.0
    @ObservationIgnored private var fallback: Task<Void, Never>?
    @ObservationIgnored private var pausedAt = 0.0

    init() {
        engine.attach(player)
        engine.connect(player, to: engine.mainMixerNode, format: format)
        Self.tap(player, self)
        Self.watchDray(self)
    }

    /// Dray came to the front: the reader is there to read, so what was queued or
    /// speaking goes quiet, bubbles and all, bar the answer to a held-⌃ send.
    fileprivate func draySeen() {
        let front = queue.first
        queue.removeAll { r in
            guard !r.fromHold else { return false }
            r.shown = true
            send(["cancel": Int(r.id)])
            return true
        }
        if let front, queue.first !== front {
            Self.note("Dray in front: reply \(front.id) and those queued behind it went quiet")
            reset()
            begin()
        }
    }

    // MARK: Listening for the reply

    /// A held-⌃ send to `bot` is leaving; its turn's last words get spoken. Warms the model meanwhile.
    func arm(_ key: SessionKey) {
        armed.append((key, false))
        Task { _ = await startHelper() }
    }

    /// The newest send's, which failed.
    func disarm() { if !armed.isEmpty { armed.removeLast() } }

    /// True where this event ended the turn a held-⌃ send was waiting on.
    @discardableResult
    func heard(_ key: SessionKey, _ e: AgentEvent) -> Bool {
        // Two sends to one chat are two turns, answered in the order they were sent.
        guard e.subagent == nil, armed.contains(where: { $0.key == key }) else { return false }
        let i = armed.firstIndex { $0.key == key && $0.landed } ?? -1
        switch e.payload {
        case .userMessage(_, _, let fromId, _, _, let kickoff, let fromBot, _, _, _) where !kickoff && fromId == nil && fromBot == nil:
            if let j = armed.firstIndex(where: { $0.key == key && !$0.landed }) { armed[j].landed = true }
        case .turnCompleted where i >= 0:
            armed.remove(at: i)
            return true
        default:
            break
        }
        return false
    }

    // MARK: Speaking

    /// Queued behind whatever is speaking; the helper starts on it at once, after those before it.
    func say(_ text: String, bot: Bot, key: SessionKey, asked: Bool = false) {
        nextId &+= 1
        let r = Reply(nextId, key, bot, text)
        r.fromHold = asked
        queue.append(r)
        // Started while the first sound is made, not after it.
        if !engine.isRunning { try? engine.start() }
        if queue.count == 1 { begin() }
        Task {
            guard await startHelper(), queue.contains(where: { $0 === r }) else {
                if let i = queue.firstIndex(where: { $0 === r }) { drop(at: i) }
                return
            }
            // Dray's Labs picks the voice; read per reply, so a change lands on the next one.
            // The bubble draws the pictures; their paths and any video's are never read out.
            send(["say": ReplyMedia(text).text, "id": Int(r.id), "voice": UserDefaults.standard.string(forKey: "island.phononVoice") ?? "zoey"])
        }
    }

    /// The queue's front becomes the voice.
    private func begin() {
        // Dray came to the front while these waited: the reader is there to read them.
        while let r = queue.first, !r.fromHold, Composer.drayInFront {
            queue.removeFirst()
            r.shown = true
            send(["cancel": Int(r.id)])
        }
        guard let r = queue.first else { return finish() }
        bot = r.bot
        key = r.key
        r.asked = Date()
        if state == .idle { state = .loading }
        pump()
    }

    /// A hold: the voice stops mid-word, and the queue waits behind it.
    func pause() {
        guard !paused else { return }
        pausedAt = position
        if state != .idle { Self.note(String(format: "paused at %.2fs of reply %d", pausedAt, queue.first?.id ?? 0)) }
        paused = true
        player.pause()
        level = 0
    }

    /// Where it stopped, then on through the queue.
    func resume() {
        guard paused else { return }
        if state != .idle { Self.note(String(format: "resumed at %.2fs of reply %d, %d queued behind", pausedAt, queue.first?.id ?? 0, queue.count - 1)) }
        paused = false
        if engine.isRunning, scheduled > 0 { player.play() }
        pump()
    }

    /// Quiet at once, the queue with it; the helper drops what it was making.
    func stop() {
        for r in queue { show(r) }
        queue = []
        send(["stop": true, "next": Int(nextId &+ 1)])
        finish()
    }

    /// A bubble swiped away takes its reply's voice with it, and the next one starts.
    func skip(_ key: SessionKey, _ text: String) {
        guard let i = queue.firstIndex(where: { $0.key == key && $0.text == text && $0.shown }) else { return }
        Self.note("reply \(queue[i].id) swiped away, \(queue.count - 1) left")
        drop(at: i)
    }

    /// Off, or its model deleted: quiet, and the helper's memory given back now rather than after its idle wait.
    func unload() {
        stop()
        idleQuit?.cancel()
        helper?.terminate()
    }

    /// How far into the front reply the player is, for the log.
    private var position: Double {
        guard let t = player.lastRenderTime, let p = player.playerTime(forNodeTime: t) else { return 0 }
        return Double(p.sampleTime) / p.sampleRate
    }

    private func drop(at i: Int) {
        let r = queue.remove(at: i)
        show(r)
        send(["cancel": Int(r.id)])
        if i == 0 { reset(); begin() }
    }

    /// Its bubble, once: at its first sound, or now where it will never make one.
    private func show(_ r: Reply) {
        guard !r.shown else { return }
        r.shown = true
        started(r.key, r.bot, r.text)
    }

    private func reset() {
        player.stop()
        scheduled = 0
        ahead = 0
        fallback?.cancel()
        fallback = nil
    }

    private func finish() {
        reset()
        engine.stop()
        level = 0
        bot = nil
        key = nil
        state = .idle
        quitWhenIdle()
    }

    private func frame(_ id: Int32, _ count: Int32, _ samples: [Float]?) {
        if id == -1 { ready = true; return }
        guard let r = queue.first(where: { $0.id == id }) else { return }
        if count < 0 {
            if !r.chunks.isEmpty { r.chunks[r.chunks.count - 1].complete = true }
            r.chunks.append(Chunk(need: 0.1))
        } else if let samples, let buf = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(samples.count)), !r.chunks.isEmpty {
            buf.frameLength = buf.frameCapacity
            samples.withUnsafeBufferPointer { buf.floatChannelData![0].update(from: $0.baseAddress!, count: samples.count) }
            r.chunks[r.chunks.count - 1].bufs.append(buf)
        } else {
            if !r.chunks.isEmpty { r.chunks[r.chunks.count - 1].complete = true }
            r.ended = true
        }
        if r === queue.first { pump() }
    }

    private func seconds(_ bufs: [AVAudioPCMBuffer]) -> Double {
        bufs.reduce(0.0) { $0 + Double($1.frameLength) } / format.sampleRate
    }

    /// Hands the front reply's sound to the player, a chunk once what is held
    /// and what is still to play will carry it through.
    private func pump() {
        guard let r = queue.first else { return }
        for i in r.chunks.indices {
            if !r.chunks[i].playing {
                guard ahead + seconds(r.chunks[i].bufs) >= r.chunks[i].need || r.chunks[i].complete else { break }
                r.chunks[i].playing = true
            }
            if !r.chunks[i].bufs.isEmpty {
                if !engine.isRunning {
                    do { try engine.start() } catch { return drop(at: 0) }
                }
                for buf in r.chunks[i].bufs {
                    scheduled += 1
                    ahead += Double(buf.frameLength) / format.sampleRate
                    Self.schedule(buf, on: player, self, r.id)
                }
                r.chunks[i].bufs = []
                if !paused, !player.isPlaying { player.play() }
                state = .speaking
                // The tap says when it is heard; should it never, the bubble is not held for good.
                if !r.shown, fallback == nil {
                    fallback = Task { [weak self, r] in
                        while !Task.isCancelled {
                            try? await Task.sleep(for: .seconds(1.5))
                            guard !Task.isCancelled, let self else { return }
                            if !self.paused { return self.show(r) }
                        }
                    }
                }
            }
            if !r.chunks[i].complete { break }
        }
        if r.ended, scheduled == 0, r.chunks.allSatisfy({ $0.complete && $0.bufs.isEmpty }) {
            show(r)
            queue.removeFirst()
            reset()
            begin()
        }
    }

    fileprivate func played(_ id: Int32, _ length: Double) {
        guard id == queue.first?.id else { return }
        scheduled -= 1
        ahead -= length
        if scheduled == 0, let r = queue.first, let i = r.chunks.firstIndex(where: { $0.playing && !$0.complete }) {
            // Ran dry mid-chunk: hold a little again rather than stutter word by word.
            r.chunks[i].playing = false
            r.chunks[i].need = 0.5
        }
        pump()
    }

    /// The player rendering sound: the front reply is heard now, give or take the output's own latency.
    fileprivate func heardLevel(_ peak: Float) {
        guard state == .speaking, !paused else { return }
        level = peak
        guard peak > 0.001, let r = queue.first, !r.heard else { return }
        r.heard = true
        fallback?.cancel()
        let late = engine.outputNode.presentationLatency
        Self.note(String(format: "reply %d heard %.0fms after it was due, output latency %.0fms: ", r.id, Date().timeIntervalSince(r.asked) * 1000, late * 1000) + r.text.prefix(40))
        if late > 0.02 {
            DispatchQueue.main.asyncAfter(deadline: .now() + late) { [weak self] in self?.show(r) }
        } else {
            show(r)
        }
    }

    // MARK: The helper

    /// Sets the checkout up where it is missing (clone, venv, weights: minutes, once),
    /// then starts `speak.py` and waits for the model to load.
    private func startHelper() async -> Bool {
        idleQuit?.cancel()
        if ready, helper?.isRunning == true { return true }
        if let starting { return await starting.value }
        let task = Task { () -> Bool in
            defer { starting = nil }
            guard Self.installed else { return false }
            guard let script = Bundle.main.url(forResource: "speak", withExtension: "py") else { return false }
            let p = Process()
            p.executableURL = Self.dir.appending(path: ".venv/bin/python")
            p.arguments = [script.path, Self.dir.appending(path: "model").path]
            let stdin = Pipe(), stdout = Pipe()
            p.standardInput = stdin
            p.standardOutput = stdout
            p.standardError = Self.logHandle()
            Self.read(stdout, p, self)
            ready = false
            bytes = Data()
            do { try p.run() } catch { return false }
            helper = p
            input = stdin.fileHandleForWriting
            // A load measures ~0.3s; the wait is long for a first one off a slow disk.
            for _ in 0..<1800 where !ready && p.isRunning {
                try? await Task.sleep(for: .milliseconds(100))
            }
            return ready && p.isRunning
        }
        starting = task
        return await task.value
    }

    fileprivate func exited(_ p: Process) {
        guard p === helper else { return }
        helper = nil
        input = nil
        ready = false
        if state != .idle { stop() }
    }

    fileprivate func received(_ data: Data) {
        bytes.append(data)
        var at = 0
        let count = bytes.count
        bytes.withUnsafeBytes { raw in
            while count - at >= 8 {
                let id = raw.loadUnaligned(fromByteOffset: at, as: Int32.self)
                let n32 = raw.loadUnaligned(fromByteOffset: at + 4, as: Int32.self)
                let n = max(Int(n32), 0)
                guard count - at - 8 >= n * 4 else { break }
                var samples: [Float]?
                if n > 0 {
                    samples = (0..<n).map { raw.loadUnaligned(fromByteOffset: at + 8 + $0 * 4, as: Float.self) }
                }
                at += 8 + n * 4
                frame(id, n32, samples)
            }
        }
        bytes = Data(bytes.dropFirst(at))
    }

    private func send(_ cmd: [String: Any]) {
        guard let input, var line = try? JSONSerialization.data(withJSONObject: cmd) else { return }
        line.append(0x0A)
        try? input.write(contentsOf: line)
    }

    /// The model holds ~250MB, so it goes after ten quiet minutes and loads again (~0.3s) on the next send.
    private func quitWhenIdle() {
        idleQuit?.cancel()
        idleQuit = Task {
            try? await Task.sleep(for: .seconds(600))
            guard !Task.isCancelled, state == .idle, armed.isEmpty else { return }
            helper?.terminate()
        }
    }

    private static func logHandle() -> FileHandle {
        if !FileManager.default.fileExists(atPath: log.path) { FileManager.default.createFile(atPath: log.path, contents: nil) }
        let h = (try? FileHandle(forWritingTo: log)) ?? .nullDevice
        _ = try? h.seekToEnd()
        return h
    }

    // Closures the audio and pipe threads call, made outside the main actor so none is checked against it.

    private nonisolated static func watchDray(_ voice: Voice) {
        NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.didActivateApplicationNotification, object: nil, queue: .main) { [weak voice] n in
            guard (n.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication)?.bundleIdentifier == "com.yogesh.dray" else { return }
            MainActor.assumeIsolated { voice?.draySeen() }
        }
    }

    private nonisolated static func tap(_ player: AVAudioPlayerNode, _ voice: Voice) {
        player.installTap(onBus: 0, bufferSize: 1024, format: nil) { [weak voice] buf, _ in
            guard let data = buf.floatChannelData?[0] else { return }
            var peak: Float = 0
            for i in 0..<Int(buf.frameLength) { peak = max(peak, abs(data[i])) }
            DispatchQueue.main.async { MainActor.assumeIsolated { voice?.heardLevel(peak) } }
        }
    }

    private nonisolated static func schedule(_ buf: AVAudioPCMBuffer, on player: AVAudioPlayerNode, _ voice: Voice, _ id: Int32) {
        let length = Double(buf.frameLength) / buf.format.sampleRate
        player.scheduleBuffer(buf, completionCallbackType: .dataPlayedBack) { [weak voice] _ in
            DispatchQueue.main.async { MainActor.assumeIsolated { voice?.played(id, length) } }
        }
    }

    private static func note(_ line: String) {
        let h = logHandle()
        h.write(Data("[voice] \(line)\n".utf8))
        try? h.close()
    }

    private nonisolated static func read(_ pipe: Pipe, _ p: Process, _ voice: Voice) {
        pipe.fileHandleForReading.readabilityHandler = { [weak voice] h in
            let data = h.availableData
            if data.isEmpty { h.readabilityHandler = nil; return }
            DispatchQueue.main.async { MainActor.assumeIsolated { voice?.received(data) } }
        }
        p.terminationHandler = { [weak voice] p in
            DispatchQueue.main.async { MainActor.assumeIsolated { voice?.exited(p) } }
        }
    }
}
