import AVFoundation
import Foundation
import Observation

/// A bot's reply read aloud by Caramel-2 (huggingface.co/naklecha/caramel-2),
/// an experiment for push-to-talk: armed by a held-⌃ send, it speaks the reply
/// that send's turn ends on. The model runs only in Python on MLX, so it lives
/// in `speak.py` under the checkout's own venv, one process kept warm between
/// replies and quit once idle, since it holds ~5GB.
@MainActor @Observable
final class Voice {
    enum State { case idle, loading, speaking }
    private(set) var state = State.idle { didSet { if state != oldValue { changed() } } }
    /// Who is talking, for the face.
    private(set) var bot: Bot?
    private(set) var key: SessionKey?
    /// The output's peak now, as the microphone's level reads, so the face hears it the same way.
    private(set) var level: Float = 0
    @ObservationIgnored var changed: () -> Void = {}

    /// The send waiting on its reply; `landed` once its prompt reached the chat,
    /// so a turn already running when it was sent never speaks for it.
    @ObservationIgnored private var armed: (key: SessionKey, bot: Bot, landed: Bool)? {
        didSet { waitingKey = armed?.key }
    }
    /// The chat whose turn a held-⌃ send is waiting on, for the face held small meanwhile.
    private(set) var waitingKey: SessionKey? { didSet { if waitingKey != oldValue { changed() } } }
    @ObservationIgnored private var reply: String?

    static let dir = FileManager.default.homeDirectoryForCurrentUser.appending(path: "Library/Caches/DrayIsland/caramel-2")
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
    /// Each utterance's number, so a stopped one's audio, still arriving, is dropped.
    @ObservationIgnored private var gen: Int32 = 0
    @ObservationIgnored private var pending: [AVAudioPCMBuffer] = []
    @ObservationIgnored private var playing = 0
    @ObservationIgnored private var primed = false
    @ObservationIgnored private var ended = false
    /// Audio held before playback starts, and again after it runs dry. The model makes
    /// speech at about 0.9x real time on an M-series laptop, so without it words break up.
    private static let prime = 1.0

    init() {
        engine.attach(player)
        engine.connect(player, to: engine.mainMixerNode, format: format)
        Self.tap(player, self)
    }

    // MARK: Listening for the reply

    /// A held-⌃ send to `bot` is leaving; its turn's last words get spoken. Warms the model meanwhile.
    func arm(_ key: SessionKey, _ bot: Bot) {
        armed = (key, bot, false)
        reply = nil
        Task { _ = await startHelper() }
    }

    func disarm() { armed = nil }

    func heard(_ key: SessionKey, _ e: AgentEvent) {
        guard let a = armed, a.key == key, e.subagent == nil else { return }
        switch e.payload {
        case .userMessage(_, _, let fromId, _, _, let kickoff, let fromBot, _, _) where !kickoff && fromId == nil && fromBot == nil:
            armed?.landed = true
            reply = nil
        case .assistantText(let text) where a.landed:
            if !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { reply = text }
        case .turnCompleted(let failed, let finalText) where a.landed:
            // Speaking first, so the panel never reads a moment with nothing going on and closes.
            if !failed, let text = reply ?? finalText, !text.isEmpty { say(text, bot: a.bot, key: key) }
            armed = nil
        default:
            break
        }
    }

    // MARK: Speaking

    func say(_ text: String, bot: Bot, key: SessionKey) {
        stop()
        self.bot = bot
        self.key = key
        state = .loading
        let g = gen
        Task {
            guard await startHelper(), g == gen else {
                if g == gen { finish() }
                return
            }
            do { try engine.start() } catch { return finish() }
            player.play()
            state = .speaking
            send(["say": text, "id": Int(g)])
        }
    }

    /// Quiet at once; the helper drops the rest of the reply.
    func stop() {
        gen &+= 1
        guard state != .idle else { return }
        send(["stop": true])
        finish()
    }

    private func finish() {
        player.stop()
        engine.stop()
        pending = []
        playing = 0
        primed = false
        ended = false
        level = 0
        bot = nil
        key = nil
        state = .idle
        quitWhenIdle()
    }

    private func frame(_ id: Int32, _ samples: [Float]?) {
        if id == -1 { ready = true; return }
        guard id == gen, state == .speaking else { return }
        if let samples, let buf = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(samples.count)) {
            buf.frameLength = buf.frameCapacity
            samples.withUnsafeBufferPointer { buf.floatChannelData![0].update(from: $0.baseAddress!, count: samples.count) }
            pending.append(buf)
        } else {
            ended = true
        }
        pump()
    }

    /// Plays what has come, once enough is held that the next piece will be in before it runs out.
    private func pump() {
        if !primed {
            let held = pending.reduce(0.0) { $0 + Double($1.frameLength) } / format.sampleRate
            guard held >= Self.prime || ended else { return }
            primed = true
        }
        for buf in pending {
            playing += 1
            Self.schedule(buf, on: player, self, gen)
        }
        pending = []
        if playing == 0, ended { finish() }
    }

    fileprivate func played(_ g: Int32) {
        guard g == gen, state == .speaking else { return }
        playing -= 1
        guard playing == 0 else { return }
        if ended, pending.isEmpty { return finish() }
        // Ran dry mid-reply: hold again rather than stutter word by word.
        primed = false
        pump()
    }

    fileprivate func heardLevel(_ peak: Float) {
        guard state == .speaking else { return }
        level = peak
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
            guard await Self.install() else { return false }
            guard let script = Bundle.main.url(forResource: "speak", withExtension: "py") else { return false }
            let p = Process()
            p.executableURL = Self.dir.appending(path: ".venv/bin/python")
            p.arguments = [script.path]
            p.currentDirectoryURL = Self.dir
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
            // A cold first load is ~45s; a warm one ~3s.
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
        if state != .idle { finish() }
    }

    fileprivate func received(_ data: Data) {
        bytes.append(data)
        var at = 0
        let count = bytes.count
        bytes.withUnsafeBytes { raw in
            while count - at >= 8 {
                let id = raw.loadUnaligned(fromByteOffset: at, as: Int32.self)
                let n = Int(raw.loadUnaligned(fromByteOffset: at + 4, as: Int32.self))
                guard count - at - 8 >= n * 4 else { break }
                var samples: [Float]?
                if n > 0 {
                    samples = (0..<n).map { raw.loadUnaligned(fromByteOffset: at + 8 + $0 * 4, as: Float.self) }
                }
                at += 8 + n * 4
                frame(id, samples)
            }
        }
        bytes = Data(bytes.dropFirst(at))
    }

    private func send(_ cmd: [String: Any]) {
        guard let input, var line = try? JSONSerialization.data(withJSONObject: cmd) else { return }
        line.append(0x0A)
        try? input.write(contentsOf: line)
    }

    /// The model holds ~5GB, so it goes after ten quiet minutes and loads again (~3s) on the next send.
    private func quitWhenIdle() {
        idleQuit?.cancel()
        idleQuit = Task {
            try? await Task.sleep(for: .seconds(600))
            guard !Task.isCancelled, state == .idle, armed == nil else { return }
            helper?.terminate()
        }
    }

    private static func logHandle() -> FileHandle {
        if !FileManager.default.fileExists(atPath: log.path) { FileManager.default.createFile(atPath: log.path, contents: nil) }
        let h = (try? FileHandle(forWritingTo: log)) ?? .nullDevice
        _ = try? h.seekToEnd()
        return h
    }

    /// Each step is skipped where already done, so this is quick after the first time.
    /// A login shell, for `uv` and `git` on the reader's own `PATH`.
    private static func install() async -> Bool {
        let script = """
        set -e
        D="$HOME/Library/Caches/DrayIsland/caramel-2"
        mkdir -p "$(dirname "$D")"
        [ -d "$D/.git" ] || git clone --depth 1 https://github.com/naklecha/caramel-2 "$D"
        cd "$D"
        [ -x .venv/bin/python ] || uv venv --python 3.12 .venv
        [ -x .venv/bin/hf ] || uv pip install --python .venv/bin/python -r requirements.txt
        [ -f weights/model.safetensors ] || .venv/bin/hf download naklecha/caramel-2 config.json tokenizer.json model.safetensors vocoder.safetensors voices.safetensors --local-dir weights
        """
        return await withCheckedContinuation { done in
            let p = Process()
            p.executableURL = URL(fileURLWithPath: "/bin/zsh")
            p.arguments = ["-lc", script]
            p.standardOutput = logHandle()
            p.standardError = logHandle()
            p.terminationHandler = { done.resume(returning: $0.terminationStatus == 0) }
            do { try p.run() } catch { done.resume(returning: false) }
        }
    }

    // Closures the audio and pipe threads call, made outside the main actor so none is checked against it.

    private nonisolated static func tap(_ player: AVAudioPlayerNode, _ voice: Voice) {
        player.installTap(onBus: 0, bufferSize: 1024, format: nil) { [weak voice] buf, _ in
            guard let data = buf.floatChannelData?[0] else { return }
            var peak: Float = 0
            for i in 0..<Int(buf.frameLength) { peak = max(peak, abs(data[i])) }
            DispatchQueue.main.async { MainActor.assumeIsolated { voice?.heardLevel(peak) } }
        }
    }

    private nonisolated static func schedule(_ buf: AVAudioPCMBuffer, on player: AVAudioPlayerNode, _ voice: Voice, _ g: Int32) {
        player.scheduleBuffer(buf, completionCallbackType: .dataPlayedBack) { [weak voice] _ in
            DispatchQueue.main.async { MainActor.assumeIsolated { voice?.played(g) } }
        }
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
