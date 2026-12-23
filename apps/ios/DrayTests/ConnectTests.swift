import Network
import XCTest
@testable import Dray

/// What a connect asks for, and in what order (#2417), against a server of its own.
@MainActor
final class ConnectTests: XCTestCase {
    private var held: Data?

    override func setUp() async throws {
        held = UserDefaults.standard.data(forKey: "servers")
        UserDefaults.standard.removeObject(forKey: "servers")
    }

    override func tearDown() async throws { UserDefaults.standard.set(held, forKey: "servers") }

    /// Back from the background: the chat on screen is read while the list is still out, the others after it.
    func testOpenChatReadsBeforeTheListAnswers() async throws {
        let server = try await FakeServer()
        defer { server.stop() }
        let store = Store()
        store.addServer(name: "Test", url: "ws://127.0.0.1:\(server.port)", token: String(repeating: "a", count: 64))
        let id = try XCTUnwrap(store.servers.first?.id)
        defer { store.removeServer(store.servers[0]) }
        try await until("the list") { store.items.count == 3 && store.bots[id] != nil }
        XCTAssertEqual(server.hello?["deflate"] as? Bool, true)

        let keys = ["one", "two", "three"].map { SessionKey(server: id, id: $0) }
        for key in keys { await store.open(key) }
        XCTAssertEqual(keys.compactMap { store.transcripts[$0] }.count, 3, "a compressed reply was not read")

        store.viewing = keys[1]
        server.asked = []
        server.holdsList = true
        server.drop()
        try await until("the open chat's read") { server.asked.contains("two") }
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(server.asked, ["two"], "only the chat on screen goes ahead of the list")

        server.releaseList()
        try await until("the other chats") { server.asked.count == 3 }
        XCTAssertEqual(Set(server.asked), ["one", "two", "three"], "each chat is read once")
    }

    func testInflate() async throws {
        let text = Data(String(repeating: #"{"id":1,"ok":null}"#, count: 20_000).utf8)
        let packed = try (text as NSData).compressed(using: .zlib) as Data
        let whole = try await inflate(packed)
        XCTAssertEqual(whole, text)
        await fails("a frame past the cap") { _ = try await inflate(packed, cap: text.count / 2) }
        await fails("a frame cut short") { _ = try await inflate(packed.prefix(packed.count / 2)) }
        await fails("a frame that is not deflate") { _ = try await inflate(Data(repeating: 0xFF, count: 64)) }
    }

    private func fails(_ what: String, _ work: () async throws -> Void) async {
        do { try await work(); XCTFail("\(what) was read") } catch {}
    }

    private func until(_ what: String, _ done: () -> Bool) async throws {
        for _ in 0..<150 {
            if done() { return }
            try await Task.sleep(for: .milliseconds(100))
        }
        XCTFail("never saw \(what)")
        throw CancellationError()
    }
}

/// As much of `dray-serve` as a connect needs: three sessions, replies compressed once asked for.
@MainActor
private final class FakeServer {
    private let listener: NWListener
    private var client: NWConnection?
    private var heldList: Int?
    var hello: [String: Any]?
    /// Sessions whose transcript was asked for, in order.
    var asked: [String] = []
    var holdsList = false
    var port: UInt16 { listener.port?.rawValue ?? 0 }

    init() async throws {
        let tcp = NWParameters.tcp
        tcp.defaultProtocolStack.applicationProtocols.insert(NWProtocolWebSocket.Options(), at: 0)
        listener = try NWListener(using: tcp, on: .any)
        listener.newConnectionHandler = { c in
            MainActor.assumeIsolated {
                self.client = c
                self.hello = nil
                c.start(queue: .main)
                self.read(c)
            }
        }
        listener.start(queue: .main)
        while port == 0 { try await Task.sleep(for: .milliseconds(20)) }
    }

    func drop() { client?.cancel() }

    /// The handler holds this server and the listener the handler, so neither goes on its own.
    func stop() {
        listener.newConnectionHandler = nil
        listener.cancel()
        drop()
    }

    func releaseList() {
        holdsList = false
        if let id = heldList { answer(id, "list_session_index_items", [:]) }
    }

    private func read(_ c: NWConnection) {
        c.receiveMessage { data, _, _, error in
            MainActor.assumeIsolated {
                guard error == nil, let data, let frame = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return }
                if let id = frame["id"] as? Int, let cmd = frame["cmd"] as? String {
                    self.answer(id, cmd, frame["args"] as? [String: Any] ?? [:])
                } else {
                    self.hello = frame
                    self.send(#"{"v":1}"#, packed: false)
                }
                self.read(c)
            }
        }
    }

    private func answer(_ id: Int, _ cmd: String, _ args: [String: Any]) {
        switch cmd {
        case "list_session_index_items":
            if holdsList { heldList = id; return }
            let rows = ["one", "two", "three"].map {
                #"{"sessionId":"\#($0)","harness":"claude_code","cwd":"/p","projectPath":"/p","title":"\#($0)","model":"haiku","permissionMode":"auto","status":"idle","modified":"2026-12-23T00:00:00Z"}"#
            }
            send(#"{"id":\#(id),"ok":[\#(rows.joined(separator: ","))]}"#)
        case "get_session_by_id":
            asked.append(args["sessionId"] as? String ?? "")
            send(#"{"id":\#(id),"ok":{"events":[],"olderBefore":null}}"#)
        case "list_bots", "list_projects":
            send(#"{"id":\#(id),"ok":[]}"#)
        default:
            send(#"{"id":\#(id),"err":"unknown command"}"#)
        }
    }

    private func send(_ text: String, packed: Bool = true) {
        let data = Data(text.utf8), deflated = packed ? try? (data as NSData).compressed(using: .zlib) as Data : nil
        let context = NWConnection.ContentContext(identifier: "frame", metadata: [NWProtocolWebSocket.Metadata(opcode: deflated == nil ? .text : .binary)])
        client?.send(content: deflated ?? data, contentContext: context, completion: .idempotent)
    }
}
