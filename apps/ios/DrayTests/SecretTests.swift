import XCTest
@testable import Dray

/// #1605: where a secret card's line lands in a task's turns, and that the
/// prompt carrying the secret's path draws no bubble.
final class SecretTests: XCTestCase {
    private func events(_ lines: [(String, String)]) throws -> [AgentEvent] {
        try lines.map { id, payload in
            try JSONDecoder().decode(AgentEvent.self, from: Data(#"{"id":"\#(id)","sessionId":"s","ts":null,"subagent":null,"payload":\#(payload)}"#.utf8))
        }
    }

    private let asked = #"{"type":"secret_requested","requestId":"r","name":"GH_TOKEN","reason":"gh login"}"#
    private func answered(_ outcome: String) -> String {
        #"{"type":"secret_answered","requestId":"r","name":"GH_TOKEN","outcome":"\#(outcome)"}"#
    }

    /// The server logs the path's prompt, then the answer; either order leads the new turn.
    func testAnswerLeadsTheTurnItsPathOpens() throws {
        let path = #"{"type":"user_message","text":"GH_TOKEN is at /x","kickoff":true}"#
        for (first, second) in [(("k", path), ("a", answered("saved"))), (("a", answered("saved")), ("k", path))] {
            let turns = buildTurns(try events([
                ("p", #"{"type":"user_message","text":"log in"}"#),
                ("q", asked),
                ("t", #"{"type":"assistant_text","text":"Asked for it."}"#),
                ("c", #"{"type":"turn_completed","status":"completed"}"#),
                first, second,
                ("d", #"{"type":"assistant_text","text":"Done."}"#),
            ]), busy: false)
            XCTAssertEqual(turns.count, 2)
            XCTAssertNil(turns[1].prompt, "the path's prompt drew a bubble")
            XCTAssertEqual(turns[1].lead.map(\.id), ["a"])
            XCTAssertTrue(turns[1].secrets.isEmpty)
            XCTAssertTrue(turns[0].secrets.isEmpty && turns[0].lead.isEmpty, "the ask itself drew a line")
        }
    }

    /// Answered while the agent still works: the path's prompt is queued into that turn, and still no bubble.
    func testQueuedPathDrawsNoBubble() throws {
        let turns = buildTurns(try events([
            ("p", #"{"type":"user_message","text":"log in"}"#),
            ("q", asked),
            ("t", #"{"type":"assistant_text","text":"Asked; carrying on."}"#),
            ("k", #"{"type":"user_message","text":"GH_TOKEN is at /x","queued":true,"kickoff":true}"#),
            ("a", answered("saved")),
        ]), busy: true)
        XCTAssertEqual(turns.count, 1)
        XCTAssertFalse(turns[0].work.contains { $0.isPrompt }, "the queued path drew a bubble")
        XCTAssertEqual(turns[0].secrets.map(\.id), ["a"])
    }

    func testReplacedCardDrawsNothing() throws {
        let turns = buildTurns(try events([("p", #"{"type":"user_message","text":"x"}"#), ("a", answered("replaced"))]), busy: false)
        XCTAssertTrue(turns.allSatisfy { $0.secrets.isEmpty && $0.lead.isEmpty })
        XCTAssertTrue(botItems(try events([("a", answered("replaced"))])).isEmpty)
        XCTAssertEqual(botItems(try events([("a", answered("declined"))])).count, 1)
    }

    // MARK: The vault (#2284)

    private let locked = VaultStatus(keeper: "passphrase", state: "locked")
    private let unset = VaultStatus(keeper: "passphrase", state: "no_passphrase")

    private func task(savedThere: Bool, locked: Bool) throws -> SecretTask {
        try JSONDecoder().decode(SecretTask.self, from: Data(
            #"{"sessionId":"t","title":"T","machine":"box","savedThere":\#(savedThere),"locked":\#(locked)}"#.utf8))
    }

    func testWhatAnAnswerNeedsOfTheVault() throws {
        func need(_ v: VaultStatus?, _ task: SecretTask? = nil, pasting: Bool = true, keeps: Bool = false) -> VaultNeed {
            VaultNeed(v, task: task, pasting: pasting, keeps: keeps)
        }
        XCTAssertEqual(need(unset), .none, "a one-time value touches no vault")
        XCTAssertEqual(need(locked), .none)
        XCTAssertEqual(need(unset, keeps: true), .new)
        XCTAssertEqual(need(locked, keeps: true), .unlock)
        XCTAssertEqual(need(locked, pasting: false), .unlock)
        XCTAssertEqual(need(VaultStatus(keeper: "passphrase", state: "open"), keeps: true), .none)
        XCTAssertEqual(need(VaultStatus(keeper: "keychain", state: "locked"), pasting: false), .none, "a keystore takes no passphrase")
        XCTAssertEqual(need(nil, keeps: true), .none, "a server from before the vault")
        // A saved one on the task's machine is read there, whatever this server's vault says.
        XCTAssertEqual(need(locked, try task(savedThere: true, locked: false), pasting: false), .none)
        XCTAssertEqual(need(nil, try task(savedThere: true, locked: true), pasting: false), .unlock)
        XCTAssertEqual(need(locked, try task(savedThere: true, locked: false), keeps: true), .unlock, "a paste is kept here")
        XCTAssertEqual(VaultNeed.of([.none, .unlock, .new]), .unlock)
        XCTAssertEqual(VaultNeed.of([]), .none)
    }

    func testPassphraseRules() {
        XCTAssertEqual(passphraseProblem("short", "short"), "At least 8 characters")
        XCTAssertEqual(passphraseProblem("long enough", "long enoug"), "Passphrases differ")
        XCTAssertNil(passphraseProblem("long enough", "long enough"))
        XCTAssertTrue(wrongPassphrase(DrayError("wrong passphrase")))
        XCTAssertFalse(wrongPassphrase(DrayError("Not connected")))
    }

    /// The desktop's `in_the_clear`, on the addresses its own test names.
    func testPassphraseNeverCrossesInPlainText() {
        for url in ["ws://192.168.1.20:7317", "ws://example.com:7317/", "192.168.1.20:7317", "http://10.0.0.2:7317",
                    "ws://100.128.0.1:7317", "ws://[fe80::1]:7317", "ws://127.0.0.1.example.com", "ws://localhost@example.com"] {
            XCTAssertTrue(exposesPassphrase(url, "a passphrase"), url)
            XCTAssertFalse(exposesPassphrase(url, "") || exposesPassphrase(url, .null) || exposesPassphrase(url, nil), url)
        }
        for url in ["ws://127.0.0.1:7317", "localhost:7317", "ws://[::1]:7317", "ws://100.101.2.3:7317",
                    "ws://box.tail1234.ts.net:7317", "ws://[fd7a:115c:a1e0::1]:7317", "wss://x.relay.drayhq.com", "https://example.com"] {
            XCTAssertFalse(inTheClear(url), url)
        }
    }

    func testVaultOnTheWire() throws {
        func live(_ vault: String) throws -> LiveState {
            try JSONDecoder().decode(LiveState.self, from: Data(#"{"asks":[],"tasks":[]\#(vault)}"#.utf8))
        }
        XCTAssertEqual(try live(#","vault":{"keeper":"passphrase","state":"locked"}"#).vault?.value, locked)
        XCTAssertNil(try live("").vault?.value)
        XCTAssertNil(try live(#","vault":{"keeper":7}"#).vault?.value, "a shape not known yet must not cost the whole frame")

        let asks = try events([
            ("u", #"{"type":"vault_unlock_requested","requestId":"v","names":["A_KEY"]}"#),
            ("n", #"{"type":"vault_unlock_requested","requestId":"w"}"#),
            ("b", #"{"type":"secret_requested","requestId":"r","name":"A_KEY","reason":"x","bot":true}"#),
            ("a", answered("unlocked")),
        ])
        XCTAssertEqual(asks.map(\.payload.secretAskId), ["v", "w", nil, nil])
        XCTAssertTrue(botItems([asks[3]]).isEmpty, "an unlock draws no line")
    }
}
