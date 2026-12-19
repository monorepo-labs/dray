import XCTest
@testable import Dray

/// One server is one saved entry, however it was added (#1244): copies an older
/// build saved fold on launch, and a moved address updates the entry it names.
@MainActor
final class ServerDedupeTests: XCTestCase {
    private var held: Data?
    private var heldIdentities: Data?
    private var made: [UUID] = []

    override func setUp() async throws {
        held = UserDefaults.standard.data(forKey: "servers")
        heldIdentities = UserDefaults.standard.data(forKey: "sharedIdentities")
        // Every fold here matches on the token in the Keychain, which an unsigned build
        // (CODE_SIGNING_ALLOWED=NO) cannot write: say so once rather than as a dozen missed folds.
        let probe = "dedupe-probe-\(UUID().uuidString)"
        Keychain.set("x", for: probe)
        defer { Keychain.delete(probe) }
        _ = try XCTUnwrap(Keychain.get(probe), "The Keychain refused a write: run DrayTests from a signed build, without CODE_SIGNING_ALLOWED=NO")
    }

    override func tearDown() async throws {
        UserDefaults.standard.set(held, forKey: "servers")
        UserDefaults.standard.set(heldIdentities, forKey: "sharedIdentities")
        for id in made { Keychain.delete(id.uuidString) }
    }

    private func save(_ servers: [(Server, String)]) {
        for (s, token) in servers {
            Keychain.set(token, for: s.id.uuidString)
            made.append(s.id)
        }
        UserDefaults.standard.set(try! JSONEncoder().encode(servers.map(\.0)), forKey: "servers")
    }

    func testCopiesFoldOnLaunch() {
        let first = Server(id: UUID(), name: "Studio Mac", url: "ws://10.0.0.5:7777")
        let respelled = Server(id: UUID(), name: "Office Mac", url: "http://10.0.0.5:7777/")
        let moved = Server(id: UUID(), name: "Moved", url: "wss://new.example")
        let other = Server(id: UUID(), name: "VPS", url: "wss://vps.example")
        save([(first, String(repeating: "a", count: 64)), (respelled, String(repeating: "b", count: 64)),
              (moved, String(repeating: "b", count: 64)), (other, String(repeating: "c", count: 64))])

        let store = Store()
        XCTAssertEqual(store.servers.map(\.id), [first.id, other.id])
        XCTAssertEqual(store.servers[0].name, "Studio Mac", "the first copy's name stays")
        XCTAssertEqual(store.servers[0].url, "wss://new.example", "the newest copy's address wins")
        XCTAssertEqual(Keychain.get(first.id.uuidString), String(repeating: "b", count: 64), "the newest copy's token wins")
        XCTAssertNil(Keychain.get(respelled.id.uuidString))
        let saved = try! JSONDecoder().decode([Server].self, from: UserDefaults.standard.data(forKey: "servers")!)
        XCTAssertEqual(saved.map(\.id), [first.id, other.id], "the fold is saved")
    }

    /// The kept entry moves to B, yet a later copy at A still folds in.
    func testFoldKeepsEveryAddress() {
        let a1 = Server(id: UUID(), name: "Studio Mac", url: "ws://10.0.0.5:7777")
        let b1 = Server(id: UUID(), name: "Tunnel", url: "wss://tunnel.example")
        let a2 = Server(id: UUID(), name: "Again", url: "ws://10.0.0.5:7777")
        save([(a1, String(repeating: "1", count: 64)), (b1, String(repeating: "1", count: 64)), (a2, String(repeating: "2", count: 64))])

        let store = Store()
        XCTAssertEqual(store.servers.map(\.id), [a1.id])
        XCTAssertEqual(store.servers[0].url, "ws://10.0.0.5:7777")
        XCTAssertEqual(Keychain.get(a1.id.uuidString), String(repeating: "2", count: 64))
    }

    /// A relayed welcome's `identity` is matched against this hash of the token the phone
    /// holds (#1404). Pinned to the value `server_id` in serve.rs pins.
    func testServerIdIsTheServersOwnHash() {
        XCTAssertEqual(serverId(token: "test-token"), "4b3f3d0f73afd9cc")
    }

    func testMovedAddressUpdatesTheEntry() {
        let token = String(repeating: "d", count: 64)
        let s = Server(id: UUID(), name: "Studio Mac", url: "wss://old.example")
        save([(s, token)])

        let store = Store()
        store.addServer(name: "Studio Mac 2", url: "wss://new.example", token: token)
        XCTAssertEqual(store.servers.map(\.id), [s.id])
        XCTAssertEqual(store.servers[0].url, "wss://new.example")
        XCTAssertEqual(store.connection(s.id)?.url, "wss://new.example", "reconnected at the new address")

        store.addServer(name: "Again", url: "wss://NEW.example/", token: String(repeating: "e", count: 64))
        XCTAssertEqual(store.servers.count, 1, "the same address under another token")
        XCTAssertEqual(Keychain.get(s.id.uuidString), String(repeating: "e", count: 64))
    }

    /// Off holds on every route (#2177): a machine paired directly and switched off stays
    /// away when another server shares it, and an off server's shares draw nothing.
    func testOffHoldsAcrossShares() {
        let macToken = String(repeating: "f", count: 64)
        let mac = Server(id: UUID(), name: "Mac", url: "ws://10.0.0.9:7777", on: false)
        let vps = Server(id: UUID(), name: "bot-vps", url: "ws://10.0.0.8:7777")
        save([(mac, macToken), (vps, String(repeating: "9", count: 64))])
        let known = [Via(parent: vps.id, machine: "mac"): serverId(token: macToken)]
        UserDefaults.standard.set(try! JSONEncoder().encode(known), forKey: "sharedIdentities")

        let store = Store()
        store.share(vps.id, [.init(id: "mac", name: "Mac"), .init(id: "box", name: "Box")])
        XCTAssertEqual(store.servers.compactMap(\.via?.machine), ["box"], "the off Mac is not drawn through bot-vps")
        store.share(mac.id, [.init(id: "review", name: "App Review")])
        XCTAssertFalse(store.servers.contains { $0.via?.parent == mac.id }, "the off Mac shares nothing")

        store.setServerOn(mac.id, true)
        store.share(mac.id, [.init(id: "review", name: "App Review")])
        XCTAssertTrue(store.servers.contains { $0.via?.machine == "review" }, "back on, its shares return")
    }
}
