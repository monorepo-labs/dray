import Compression
import Foundation

/// The server protocol version this build speaks; `serve.rs`'s `PROTOCOL`.
let serveProtocol = 1

/// One WebSocket to one `dray-serve`, reconnecting on its own.
@MainActor
final class Connection {
    enum State: Equatable {
        /// `attempt` counts tries since the last good connection; past zero it is a reconnect.
        case connecting(attempt: Int)
        case connected
        /// Backing off, and trying again at `until` on its own.
        case waiting(Problem, until: Date)
        /// Stopped: waiting cannot fix a refused token or a version apart. Retry asks again.
        case failed(Problem)
    }

    /// Why a server is not connected, in the terms its cure needs.
    enum Problem: Equatable {
        case offline
        case unreachable(String)
        /// The token was refused, or none is saved.
        case auth
        /// The server speaks an older protocol than this app, or a newer one.
        case serverOlder, serverNewer
        case badAddress
        case other(String)

        /// Whether trying again later could help, which decides waiting against stopping.
        var retries: Bool {
            switch self {
            case .offline, .unreachable, .other: true
            case .auth, .serverOlder, .serverNewer, .badAddress: false
            }
        }

        /// `judge_hello`'s refusals are sentences; the version one names which side to update.
        init(_ error: Error) {
            if let e = error as? DrayError {
                if e.message == "wrong token" { self = .auth }
                else if e.message.contains("serve protocol") {
                    self = e.message.contains("update the Dray app") ? .serverNewer : .serverOlder
                } else { self = .other(e.message) }
            } else if let u = error as? URLError, [.notConnectedToInternet, .dataNotAllowed, .internationalRoamingOff].contains(u.code) {
                self = .offline
            } else {
                self = .unreachable(error.localizedDescription)
            }
        }
    }

    let serverId: UUID
    private(set) var url: String
    private(set) var token: String
    /// Reads the address afresh before each connect, for a server whose port
    /// moves on every restart — the Island's This Mac. `nil` keeps the first.
    var refresh: (() -> (url: String, token: String)?)?
    /// The last welcome frame: what the server can do and which build it runs.
    private(set) var welcome: Welcome?
    /// Whether the server can transcribe a phone's dictation.
    var dictation: Bool { welcome?.dictation ?? false }
    /// Named in the hello; `"island"` is what the server counts the Island's use by.
    var client: String?
    /// This app's kind, named in every other hello so a server can tell a
    /// phone's use from the desktop's. Nothing else about the device.
    #if os(iOS)
    static let kind: String? = "ios"
    #else
    static let kind: String? = nil
    #endif
    /// A machine the server at `url` shares, by its id there: the socket and
    /// `/file` reach that machine through it, under the server's own token.
    var via: String?
    /// Every event frame, whole, with its name. Decoded by the store, which knows the type.
    var onEvent: (String, Data) -> Void = { _, _ in }
    var onState: (State) -> Void = { _ in }

    private var task: URLSessionWebSocketTask?
    private var connected = false
    /// Set by a problem that will not clear on its own, so coming back to the
    /// front does not ask again; Retry still does.
    private var stopped = false
    /// Its server was switched off or removed: this connection never comes back.
    private(set) var ended = false
    private var attempt = 0
    private var generation = 0
    private var retry: Double = 1
    private var nextId = 1
    /// Probes sent, the newest one answered, and the newest one a frame came in after.
    private var pinged = 0
    private var ponged = 0
    private var framed = 0
    /// Probe calls out, by call id, to the probe each answers.
    private var probes: [Int: Int] = [:]
    private var waiting: [Int: CheckedContinuation<Data, Error>] = [:]

    init(serverId: UUID, url: String, token: String) {
        self.serverId = serverId
        self.url = url
        self.token = token
    }

    /// Reconnects unless already connected. Called on launch and whenever the
    /// app comes back to the front, since iOS drops sockets in the background.
    /// One that reads connected is pinged: the server can have dropped it while
    /// the phone slept, leaving this side open and silent, and the reconnect is
    /// what re-reads the index and every open transcript.
    func resume() {
        if connected { probe(within: .seconds(5), frames: false) } else if !stopped { connect() }
    }

    /// Connects now, whatever it was waiting on.
    func retryNow() {
        if connected { probe(within: .seconds(5), frames: false) } else { connect() }
    }

    /// For a refused token: the next connect sends this one.
    func update(token: String) {
        self.token = token
        connect()
    }

    func stop() {
        ended = true
        generation += 1
        task?.cancel(with: .goingAway, reason: nil)
        task = nil
        drop("Disconnected")
    }

    private func connect() {
        generation += 1
        let gen = generation
        task?.cancel(with: .goingAway, reason: nil)
        drop("Reconnecting")
        stopped = false
        if let fresh = refresh?() { (url, token) = fresh }
        guard let address = socketURL(url) else {
            stopped = true
            onState(.failed(.badAddress))
            return
        }
        let t = URLSession.shared.webSocketTask(with: address)
        // A session's tail can run to megabytes; the default cap is 1MB.
        t.maximumMessageSize = 64 << 20
        task = t
        onState(.connecting(attempt: attempt))
        t.resume()
        Task { await run(t, gen) }
        // A host that drops packets would hold the handshake for the system's
        // minute; past this the attempt counts as unreachable and backs off.
        Task {
            try? await Task.sleep(for: .seconds(12))
            if gen == generation && !connected { t.cancel(with: .goingAway, reason: nil) }
        }
    }

    private func run(_ t: URLSessionWebSocketTask, _ gen: Int) async {
        do {
            // `deltas`: no app compiling this file draws a reply's streamed words.
            var fields: [String: JSON] = ["v": JSON(serveProtocol), "token": .string(token), "deltas": .bool(false)]
            if let kind = client ?? Self.kind { fields["client"] = .string(kind) }
            if let via { fields["via"] = .string(via) }
            // The Island's This Mac is loopback, where compressing is pure CPU.
            if refresh == nil { fields["deflate"] = true }
            let hello = try JSONEncoder().encode(fields)
            try await t.send(.string(String(decoding: hello, as: UTF8.self)))
            let welcome = try await receive(t)
            if let err = try JSONDecoder().decode(Head.self, from: welcome).err {
                throw DrayError(err.message)
            }
            guard gen == generation else { return }
            self.welcome = try? JSONDecoder().decode(Welcome.self, from: welcome)
            connected = true
            retry = 1
            attempt = 0
            onState(.connected)
            Task { await ping(t, gen) }
            while true {
                let data = try await receive(t)
                guard gen == generation else { return }
                framed = pinged
                route(data)
            }
        } catch {
            guard gen == generation else { return }
            drop(error.localizedDescription)
            let problem = Problem(error)
            guard problem.retries else {
                stopped = true
                return onState(.failed(problem))
            }
            let wait = retry
            retry = min(retry * 2, 30)
            attempt += 1
            onState(.waiting(problem, until: Date().addingTimeInterval(wait)))
            try? await Task.sleep(for: .seconds(wait))
            if gen == generation { connect() }
        }
    }

    /// Keeps the tunnel from idling the socket out, and finds a dead one.
    private func ping(_ t: URLSessionWebSocketTask, _ gen: Int) async {
        while gen == generation {
            try? await Task.sleep(for: .seconds(25))
            if gen == generation { probe(within: .seconds(15), frames: true) }
        }
    }

    /// Asks for `live_state`, and cancels the task where no reply comes back in time,
    /// which ends the receive loop and reconnects. A socket whose far end is gone
    /// without a close fails nothing: its answers just never come. A command rather
    /// than a WebSocket ping, which a proxy answers itself for a machine behind it
    /// that is asleep (Android's probe, #1639). `frames` lets any frame answer
    /// instead, for a reply queued behind a long tail on a slow link; never back from
    /// the background, where frames the OS held all night arrive first.
    private func probe(within: Duration, frames: Bool) {
        guard let t = task, connected else { return }
        let gen = generation
        pinged += 1
        let n = pinged
        let id = nextId
        nextId += 1
        probes[id] = n
        let frame = (try? JSONEncoder().encode(Call(id: id, cmd: "live_state", args: [:]))) ?? Data()
        t.send(.string(String(decoding: frame, as: UTF8.self))) { error in
            guard error != nil else { return }
            Task { @MainActor in if gen == self.generation { t.cancel(with: .goingAway, reason: nil) } }
        }
        Task {
            try? await Task.sleep(for: within)
            probes[id] = nil
            if gen == generation && connected && max(ponged, frames ? framed : 0) < n { t.cancel(with: .goingAway, reason: nil) }
        }
    }

    private func receive(_ t: URLSessionWebSocketTask) async throws -> Data {
        switch try await t.receive() {
        case .string(let s): return Data(s.utf8)
        case .data(let d): return try await inflate(d)
        @unknown default: throw DrayError("Unreadable frame")
        }
    }

    private func route(_ data: Data) {
        guard let head = try? JSONDecoder().decode(Head.self, from: data) else { return }
        if let id = head.id {
            // Any reply answers a probe, an error included: a server that knows no such command still heard it.
            if let n = probes.removeValue(forKey: id) {
                ponged = max(ponged, n)
                return
            }
            waiting.removeValue(forKey: id)?.resume(returning: data)
        } else if let event = head.event {
            onEvent(event, data)
        }
    }

    /// Fails every call waiting on a socket that is gone, so nothing hangs.
    private func drop(_ reason: String) {
        connected = false
        probes = [:]
        let pending = waiting
        waiting = [:]
        for (_, c) in pending { c.resume(throwing: DrayError(reason)) }
    }

    /// Calls a server command, with arguments named as the desktop's `invoke` names them.
    /// `timeout` is how long a silent socket may hold the call.
    func call<T: Decodable>(_ cmd: String, _ args: [String: JSON] = [:], as: T.Type = T.self, timeout: Duration = .seconds(60)) async throws -> T {
        let value: T = try await decodeReply(try await callRaw(cmd, args, timeout: timeout))
        // Ended while this decoded: written now, it would bring back what went with the server.
        if ended { throw DrayError("Disconnected") }
        return value
    }

    /// The reply frame whole, for a caller that keeps it: the store files a transcript's read as it came.
    func callRaw(_ cmd: String, _ args: [String: JSON] = [:], timeout: Duration = .seconds(60)) async throws -> Data {
        guard connected, let t = task else { throw DrayError("Not connected") }
        let id = nextId
        nextId += 1
        let frame = try JSONEncoder().encode(Call(id: id, cmd: cmd, args: args))
        let data = try await withCheckedThrowingContinuation { (c: CheckedContinuation<Data, Error>) in
            waiting[id] = c
            t.send(.string(String(decoding: frame, as: UTF8.self))) { error in
                guard let error else { return }
                Task { @MainActor in self.waiting.removeValue(forKey: id)?.resume(throwing: error) }
            }
            // A socket that stops answering without closing would otherwise hold the call forever.
            Task { @MainActor in
                try? await Task.sleep(for: timeout)
                self.waiting.removeValue(forKey: id)?.resume(throwing: DrayError("The server took too long to answer \(cmd)"))
            }
        }
        return data
    }
}

/// A binary frame's JSON, raw deflate (`frame_out` in `serve.rs`). Async to run off the main thread, and
/// capped at what a text frame may hold: a few KB can expand to gigabytes, and the server may not be the reader's.
func inflate(_ data: Data, cap: Int = 64 << 20) async throws -> Data {
    var rest = data[...]
    let filter = try InputFilter(.decompress, using: .zlib) { (n: Int) -> Data? in
        defer { rest = rest.dropFirst(n) }
        return rest.isEmpty ? nil : Data(rest.prefix(n))
    }
    var out = Data()
    while let part = try filter.readData(ofLength: 64 << 10), !part.isEmpty {
        out.append(part)
        if out.count > cap { throw DrayError("Unreadable frame") }
    }
    return out
}

/// Off the main thread: a session's tail runs to megabytes, and decoding it there held the screen.
func decodeReply<T: Decodable>(_ data: Data, as: T.Type = T.self) async throws -> T {
    try await Task.detached(priority: .userInitiated) { try JSONDecoder().decode(Reply<T>.self, from: data).ok }.value
}

private final class UploadProgress: NSObject, URLSessionTaskDelegate {
    let tell: @Sendable (Double) -> Void
    init(_ tell: @escaping @Sendable (Double) -> Void) { self.tell = tell }

    func urlSession(_ session: URLSession, task: URLSessionTask, didSendBodyData bytesSent: Int64,
                    totalBytesSent: Int64, totalBytesExpectedToSend: Int64) {
        if totalBytesExpectedToSend > 0 { tell(Double(totalBytesSent) / Double(totalBytesExpectedToSend)) }
    }
}

extension Connection {
    /// `POST /upload`, the server's own route for a file from another machine.
    /// Answers the path it landed at, on the server's disk. `progress` is told how far it has got, 0 to 1.
    func upload(_ file: URL, name: String, progress: (@Sendable (Double) -> Void)? = nil) async throws -> String {
        guard var parts = socketURL(url).flatMap({ URLComponents(url: $0, resolvingAgainstBaseURL: false) }),
              // Encoded by hand: `queryItems` leaves a `+`, which the server reads as a space.
              let encoded = name.addingPercentEncoding(withAllowedCharacters: .alphanumerics) else {
            throw DrayError("Not an address: \(url)")
        }
        parts.scheme = parts.scheme == "wss" ? "https" : "http"
        parts.path = (parts.path.hasSuffix("/") ? String(parts.path.dropLast()) : parts.path) + "/upload"
        let via = via?.addingPercentEncoding(withAllowedCharacters: .alphanumerics)
        parts.percentEncodedQuery = "name=\(encoded)" + (via.map { "&via=\($0)" } ?? "")
        var request = URLRequest(url: parts.url!)
        request.httpMethod = "POST"
        request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        // A relayed upload is silent while its parent passes the whole file on: 64 KiB/s at worst, as `relay_http` allows.
        if via != nil {
            let size = (try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
            request.timeoutInterval = 60 + Double(size) / 65_536
        }
        let (data, response) = try await URLSession.shared.upload(for: request, fromFile: file, delegate: progress.map(UploadProgress.init))
        guard (response as? HTTPURLResponse)?.statusCode == 200 else {
            throw DrayError("The upload was refused (\((response as? HTTPURLResponse)?.statusCode ?? 0))")
        }
        return String(decoding: data, as: UTF8.self)
    }

    /// `via=` for a relayed server's `/file` and `/upload`, nothing for any other.
    var viaQuery: [URLQueryItem] { via.map { [URLQueryItem(name: "via", value: $0)] } ?? [] }
}

/// An address as a reader types it — `host:port`, `http(s)://`, `ws(s)://` —
/// as the URL the socket opens; `servers.rs`'s reading.
func socketURL(_ text: String) -> URL? {
    let s = text.trimmingCharacters(in: .whitespaces)
    let url: String
    if s.hasPrefix("http://") { url = "ws://" + s.dropFirst(7) }
    else if s.hasPrefix("https://") { url = "wss://" + s.dropFirst(8) }
    else if s.hasPrefix("ws://") || s.hasPrefix("wss://") { url = s }
    else { url = "ws://" + s }
    guard let u = URL(string: url), u.host != nil else { return nil }
    return u
}

/// A connect line is `<address> <64-hex token>`, what `dray server tunnel on` prints.
func parseConnectLine(_ text: String) -> (url: String, token: String)? {
    let parts = text.split(whereSeparator: \.isWhitespace).map(String.init)
    guard parts.count == 2, parts[1].count == 64, parts[1].allSatisfy(\.isHexDigit) else { return nil }
    return (parts[0], parts[1])
}

/// Whether `message` is a failure being offline explains: `Connection`'s own words
/// and URLSession's under them.
func offlineFailure(_ message: String) -> Bool {
    message.range(of: "not connected|disconnected|reconnecting|took too long to answer|timed out|offline|"
        + "could not connect|could not be found|connection was lost|cancelled|ssl error|data connection",
        options: [.regularExpression, .caseInsensitive]) != nil
}
