import Network
import SwiftUI
import XCTest
@testable import Dray

/// What the phone holds when a reply, an event and a drop cross: each case is an order the
/// server can really send, scripted whole.
@MainActor
final class SyncTests: XCTestCase {
    private var held: Data?
    private var server: ScriptedServer!
    private var store: Store!
    private var id: UUID!

    override func setUp() async throws {
        held = UserDefaults.standard.data(forKey: "servers")
        UserDefaults.standard.removeObject(forKey: "servers")
        server = try await ScriptedServer()
        store = Store()
        store.addServer(name: "Test", url: "ws://127.0.0.1:\(server.port)", token: String(repeating: "b", count: 64))
        id = try XCTUnwrap(store.servers.first?.id)
        try await until("the list") { self.store.items.count == 2 && self.store.projects[self.id] != nil }
    }

    override func tearDown() async throws {
        for s in store.servers { store.removeServer(s) }
        server.stop()
        UserDefaults.standard.set(held, forKey: "servers")
    }

    // MARK: The list

    func testNewsHeardWhileTheListIsOutStays() async throws {
        server.hold = ["list_session_index_items"]
        Task { await store.refresh() }
        try await until("the list read") { self.server.held.count == 1 }
        server.event("session_title", #"{"sessionId":"one","title":"Renamed"}"#)
        server.event("session_changed", server.row("two", archived: true))
        server.event("session_created", server.row("three"))
        try await until("the events") { self.store.items[self.key("three")] != nil }
        server.release()
        try await settle()
        XCTAssertEqual(store.items[key("one")]?.title, "Renamed")
        XCTAssertEqual(store.items[key("two")]?.archived, true, "a task settled elsewhere came back")
        XCTAssertNotNil(store.items[key("three")], "a task started elsewhere went missing")
    }

    func testRefusedUnreadKeepsANewerRead() async throws {
        server.hold = ["mark_session_read"]
        Task { await store.markUnread(key("one")) }
        try await until("the mark") { self.server.held.count == 1 }
        server.status["one"] = "in_progress"
        await store.refresh()
        XCTAssertEqual(store.items[key("one")]?.status, "in_progress")
        server.release()
        try await settle()
        XCTAssertEqual(store.items[key("one")]?.status, "in_progress", "a running task reads as idle")
    }

    func testRefusedUnreadStaysWhereItIsUnreadAlready() async throws {
        server.hold = ["mark_session_read"]
        Task { await store.markUnread(key("one")) }
        try await until("the mark") { self.server.held.count == 1 }
        server.status["one"] = "completed"
        server.release()
        try await settle()
        XCTAssertEqual(store.items[key("one")]?.status, "completed", "the unread mark went")
    }

    /// Switched off while its answer decodes: written after that, a list's rows came back for good.
    func testAnAnswerStillDecodingIsDroppedOnceItsServerIsOff() async throws {
        whileDecoding = { self.store.setServerOn(self.id, false) }
        defer { whileDecoding = nil }
        do {
            _ = try await store.call(id, "list_projects", as: Decoding.self)
            XCTFail("an answer from a server switched off was kept")
        } catch { XCTAssertEqual(error.localizedDescription, "Disconnected") }
        await store.refresh()
        XCTAssertTrue(store.items.isEmpty)
        XCTAssertNil(store.loadErrors[id])
    }

    // MARK: What is working (#2885)

    private static let fresh = Date.now.addingTimeInterval(-3600).ISO8601Format()

    /// Leaves "one" cached mid-turn, as a launch finds it.
    private func cacheWorking() async throws {
        server.status["one"] = "in_progress"
        // Inside three days, or the list files it as set aside for its age.
        server.modified = Self.fresh
        await store.refresh()
        XCTAssertTrue(store.working(key("one")))
        try await until("the cache") { (try? String(contentsOf: Cache.list(self.id), encoding: .utf8))?.contains("in_progress") == true }
    }

    private func stage(_ key: SessionKey, in store: Store) -> Stage? {
        store.runs(project: nil).first { $0.rows.contains { $0.key == key } }?.stage
    }

    func testACachedWorkingTaskOnAServerThatStaysDownIsNotWorking() async throws {
        try await cacheWorking()
        server.stop()
        let next = Store()
        for _ in 0..<20 {
            XCTAssertEqual(next.items[key("one")]?.status, "in_progress", "the cache was not drawn")
            XCTAssertFalse(next.working(key("one")), "a server that never answered says it is working")
            try await Task.sleep(for: .milliseconds(100))
        }
        next.setServerOn(id, false)
    }

    func testACachedWorkingTaskWorksAgainOnceItsServerSaysSo() async throws {
        try await cacheWorking()
        server.hold = ["list_session_index_items"]
        let next = Store()
        try await until("the list read") { self.server.held.contains { $0.cmd == "list_session_index_items" } }
        XCTAssertFalse(next.working(key("one")), "working on the cache's word alone")
        server.release()
        try await until("the task") { next.working(self.key("one")) }
        next.setServerOn(id, false)
    }

    /// A quick drop leaves the orb; a server lost takes it, and coming back to the app does not bring it back.
    func testAWorkingTaskStopsOnceItsServerIsLost() async throws {
        server.live = #"{"asks":[],"tasks":[{"id":"t","sessionId":"two","payload":{"type":"background_tasks_changed","tasks":[{"taskId":"b","taskType":"local_bash"}]}}],"queued":[]}"#
        server.status["one"] = "in_progress"
        server.drop()
        try await until("the reconnect") { self.store.working(self.key("one")) && self.store.inBackground(self.key("two")) }
        server.stop()
        try await until("the drop") { self.store.serverState[self.id] != .connected }
        XCTAssertTrue(store.working(key("one")), "the orb blinks on every short drop")
        for _ in 0..<150 where !store.lost.contains(id) { try await Task.sleep(for: .milliseconds(100)) }
        XCTAssertFalse(store.working(key("one")))
        XCTAssertFalse(store.inBackground(key("two")))
        store.resume()
        XCTAssertFalse(store.lost.contains(id))
        XCTAssertFalse(store.working(key("one")), "each return to the app says it works again")
    }

    func testATaskSetAsideElsewhereFilesAsSetAside() async throws {
        try await cacheWorking()
        server.stop()
        let bots = try await ScriptedServer()
        bots.flags = #"[{"machine":"m","sessionId":"one","aside":true,"pinned":false,"at":"2026-12-24T00:00:00Z"}]"#
        let next = Store()
        next.addServer(name: "Bots", url: "ws://127.0.0.1:\(bots.port)", token: String(repeating: "d", count: 64))
        try await until("the flag") { next.task(self.key("one"))?.aside == true }
        XCTAssertFalse(next.working(key("one")))
        XCTAssertEqual(stage(key("one"), in: next), .aside)
        // Brought back elsewhere: its three days start again from then.
        bots.event("held_flags_changed", #"{"held":[{"machine":"m","sessionId":"one","aside":false,"at":"2126-12-24T00:00:00Z"}],"landed":[]}"#)
        try await until("the way back") { next.task(self.key("one"))?.aside == false }
        XCTAssertEqual(next.task(key("one"))?.modified, "2126-12-24T00:00:00Z")
        XCTAssertNotEqual(stage(key("one"), in: next), .aside)
        for s in next.servers { next.removeServer(s) }
        bots.stop()
    }

    // MARK: What a machine that is down last said (#2888)

    private func card(_ known: String) -> String {
        #"{"botId":"b","chatId":"c","rows":[],"tasks":0,"fixes":[],"judged":["one"],"lastKnown":[\#(known)]}"#
    }

    private var asideThen: String { #"{"sessionId":"one","archived":false,"aside":true,"pinned":false,"modified":"\#(Self.fresh)"}"# }

    func testATaskSetAsideBeforeItsServerStoppedFilesAsSetAside() async throws {
        try await cacheWorking()
        server.stop()
        let bots = try await ScriptedServer()
        bots.modified = Self.fresh
        let next = Store()
        next.addServer(name: "Bots", url: "ws://127.0.0.1:\(bots.port)", token: String(repeating: "d", count: 64))
        let there = SessionKey(server: next.servers.last!.id, id: "one")
        try await until("the bots' server") { next.vouched.contains(there.server) }
        XCTAssertEqual(stage(key("one"), in: next), .idle)
        // As a reconnect brings it, then as the card moves.
        bots.live = #"{"asks":[],"tasks":[],"queued":[],"stalls":[\#(card(asideThen))]}"#
        bots.drop()
        try await until("set aside") { next.task(self.key("one"))?.aside == true }
        XCTAssertEqual(stage(key("one"), in: next), .aside)
        XCTAssertNotEqual(next.task(there)?.aside, true, "drawn over a row whose own server answers")
        // A change waiting to be sent goes over what the machine last said.
        bots.event("held_flags_changed", #"{"held":[{"machine":"m","sessionId":"one","aside":false,"at":"\#(Self.fresh)"}],"landed":[]}"#)
        try await until("the way back") { next.task(self.key("one"))?.aside == false }
        XCTAssertEqual(stage(key("one"), in: next), .idle)
        bots.event("held_flags_changed", #"{"held":[],"landed":[]}"#)
        bots.event("bot_stalls_changed", card(#"{"sessionId":"one","archived":true}"#))
        try await until("settled") { next.task(self.key("one"))?.archived == true }
        XCTAssertNil(stage(key("one"), in: next))
        // Turned off, a server's word goes with it.
        next.setServerOn(there.server, false)
        XCTAssertNotEqual(next.task(key("one"))?.archived, true)
        for s in next.servers { next.removeServer(s) }
        bots.stop()
    }

    func testAServerBackUpSpeaksForItselfThoughTheBotsServerHasYetToHearIt() async throws {
        try await cacheWorking()
        server.hold = ["list_session_index_items"]
        let bots = try await ScriptedServer()
        bots.live = #"{"asks":[],"tasks":[],"queued":[],"stalls":[\#(card(asideThen))]}"#
        let next = Store()
        next.addServer(name: "Bots", url: "ws://127.0.0.1:\(bots.port)", token: String(repeating: "d", count: 64))
        try await until("the list read") { self.server.held.contains { $0.cmd == "list_session_index_items" } }
        try await until("set aside, its own list not in yet") { next.task(self.key("one"))?.aside == true }
        server.release()
        try await until("its own word") { next.vouched.contains(self.id) }
        XCTAssertNotEqual(next.task(key("one"))?.aside, true)
        XCTAssertEqual(next.lastKnown["one"]?.aside, true, "the bots' server still says otherwise")
        for s in next.servers { next.removeServer(s) }
        bots.stop()
    }

    func testWhatAMachineLastSaidGoesOverAnOlderCopyAlone() throws {
        func day(_ n: Int) -> String { "2026-12-0\(n)T10:00:00.250Z" }
        func item(aside: Bool = false, pinned: Bool = false, archived: Bool = false) throws -> SessionItem {
            try JSONDecoder().decode(SessionItem.self, from: Data(#"{"sessionId":"a","harness":"claude_code","cwd":"/p","projectPath":"/p","title":"a","model":"haiku","permissionMode":"auto","status":"idle","modified":"\#(day(2))","aside":\#(aside),"pinned":\#(pinned),"archived":\#(archived)}"#.utf8))
        }
        func known(_ aside: Bool, _ at: String, pinned: Bool = false) -> LastKnown {
            LastKnown(sessionId: "a", archived: false, aside: aside, pinned: pinned, modified: at)
        }
        let cached = try item(pinned: true)
        let same = overlayLastKnown(cached, known(true, day(2)))
        XCTAssertEqual([same.aside, same.pinned], [true, false])
        XCTAssertEqual(overlayLastKnown(cached, LastKnown(sessionId: "a", archived: true, aside: nil, pinned: nil, modified: nil)).archived, true)
        // Brought back since this copy: the later `modified` says so, and restarts the clock.
        for old in [try item(aside: true), try item(archived: true)] {
            let back = overlayLastKnown(old, known(false, day(5)))
            XCTAssertEqual([back.aside, back.archived], [false, false])
            XCTAssertEqual(back.modified, day(5))
        }
        // This copy moved since, or was set aside or settled after that machine was last asked.
        XCTAssertEqual(overlayLastKnown(cached, known(true, day(1))), cached)
        XCTAssertEqual(overlayLastKnown(try item(aside: true), known(false, day(2), pinned: true)), try item(aside: true))
        XCTAssertEqual(overlayLastKnown(try item(archived: true), known(true, day(2))), try item(archived: true))
        XCTAssertEqual(overlayLastKnown(cached, nil), cached)
        // A card with nothing down, or from an older server, names none.
        XCTAssertEqual(try JSONDecoder().decode(BotStalls.self, from: Data(#"{"botId":"b","chatId":"c"}"#.utf8)).lastKnown, [])
    }

    // MARK: A chat

    func testMessagesDuringAChatsFirstReadStay() async throws {
        server.hold = ["get_session_by_id"]
        Task { await store.open(key("one")) }
        try await until("the chat's read") { self.server.held.count == 1 }
        server.log("one", #"{"type":"assistant_text","text":"during"}"#)
        try await settle()
        server.release()
        try await until("the chat") { self.store.transcripts[self.key("one")] != nil }
        server.log("one", #"{"type":"assistant_text","text":"after"}"#)
        try await settle()
        XCTAssertEqual(shown("one"), server.ids("one"))
    }

    func testAnOlderPageLandingAfterARereadLeavesNoHole() async throws {
        server.logs["one"] = (0..<4).map { server.entry("one", #"{"type":"user_message","text":"\#($0)"}"#) }
        server.window = 2
        await store.open(key("one"))
        XCTAssertEqual(store.transcripts[key("one")]?.olderBefore, 2)
        // Three more while away, so the read on coming back starts past everything held.
        server.logs["one"]! += (4..<7).map { server.entry("one", #"{"type":"user_message","text":"\#($0)"}"#) }
        server.hold = ["get_session_by_id", "get_session_page"]
        server.drop()
        try await until("the reread") { self.server.held.contains { $0.cmd == "get_session_by_id" } }
        Task { await store.loadOlder(key("one")) }
        try await until("the page") { self.server.held.contains { $0.cmd == "get_session_page" } }
        server.release("get_session_by_id")
        try await until("the newest") { self.shown("one").last == self.server.ids("one").last }
        server.release()
        try await settle()
        XCTAssertEqual(shown("one"), server.ids("one").suffix(shown("one").count), "turns are missing from the middle")
    }

    func testAnOlderPageLandingBeforeARereadStaysOffTheEnd() async throws {
        server.logs["one"] = (0..<4).map { server.entry("one", #"{"type":"user_message","text":"\#($0)"}"#) }
        server.window = 2
        await store.open(key("one"))
        server.logs["one"]! += (4..<7).map { server.entry("one", #"{"type":"user_message","text":"\#($0)"}"#) }
        server.hold = ["get_session_by_id"]
        server.drop()
        try await until("the reread") { self.server.held.contains { $0.cmd == "get_session_by_id" } }
        await store.loadOlder(key("one"))
        server.release()
        try await until("the newest") { self.shown("one").contains(self.server.ids("one").last!) }
        XCTAssertEqual(shown("one"), server.ids("one").suffix(shown("one").count), "old turns are drawn as the newest")
    }

    /// A link that flaps before the read answers leaves what it delivered past a hole.
    func testAReadStartingPastAHoleDoesNotKeepIt() async throws {
        func turn(_ n: Int) -> String { server.entry("one", #"{"type":"user_message","text":"\#(n)"}"#) }
        server.logs["one"] = [turn(0), turn(1)]
        await store.open(key("one"))
        server.logs["one"]! += [turn(2), turn(3)]
        server.hold = ["get_session_by_id"]
        server.drop()
        try await until("the reread") { self.server.held.contains { $0.cmd == "get_session_by_id" } }
        server.log("one", #"{"type":"user_message","text":"4"}"#)
        try await until("the live one") { self.shown("one").count == 3 }
        server.window = 1
        server.drop()
        try await until("the second reread") { self.server.held.contains { $0.cmd == "get_session_by_id" } }
        server.release()
        try await settle()
        XCTAssertEqual(shown("one"), server.ids("one").suffix(shown("one").count), "turns are missing from the middle")
    }

    func testACardStaysWhileTheListIsOut() async throws {
        let ask = #"{"id":"ask","sessionId":"one","payload":{"type":"permission_requested","requestId":"r","toolName":"Bash","options":[]}}"#
        server.drop()
        server.status["one"] = "in_progress"
        server.live = #"{"asks":[\#(ask)],"tasks":[],"queued":[]}"#
        server.hold = ["list_session_index_items"]
        try await until("the card") { self.store.isAsking(self.key("one")) }
        server.event("agent_event", #"{"id":"t","sessionId":"one","payload":{"type":"background_tasks_changed","tasks":[]}}"#)
        try await settle()
        XCTAssertTrue(store.isAsking(key("one")), "the agent waits on a card nobody sees")
        // Once the list says the turn is over, nothing could answer it.
        server.status["one"] = "idle"
        server.held = []
        server.hold = []
        await store.refresh()
        XCTAssertFalse(store.isAsking(key("one")))
    }

    // MARK: Messages

    func testAQueuedMessageAlreadySentLeavesNoRow() async throws {
        await store.open(key("one"))
        server.onSend = { [server] in
            server!.event("queue_changed", #"{"sessionId":"one","queued":[{"id":"q","text":"hi"}]}"#)
            server!.event("queue_changed", #"{"sessionId":"one","queued":[]}"#)
            return #"{"snapshot":null,"queued":{"id":"q","text":"hi"}}"#
        }
        let to = await store.send(key("one"), "hi")
        XCTAssertNotNil(to)
        try await settle()
        XCTAssertNil(store.queued[key("one")], "a message already sent still reads as queued")
    }

    func testAMessageWhoseReplyWasLostGoesOnce() async throws {
        await store.open(key("one"))
        server.onSend = { [server] in
            server!.log("one", #"{"type":"user_message","text":"hi"}"#)
            server!.drop()
            return nil
        }
        let first = await store.send(key("one"), "hi")
        XCTAssertNil(first)
        try await until("the reconnect") { self.store.serverState[self.id] == .connected }
        // A read refused on the way says nothing of the first try.
        server.refuse = ["get_session_by_id"]
        let second = await store.send(key("one"), "hi")
        XCTAssertNil(second)
        server.refuse = []
        let again = await store.send(key("one"), "hi")
        XCTAssertEqual(again, key("one"))
        XCTAssertEqual(server.sends, 1, "the agent was asked twice")
    }

    /// The server names a file after the words, so the logged message is not the words alone.
    func testAMessageWithAFileWhoseReplyWasLostGoesOnce() async throws {
        await store.open(key("one"))
        server.onSend = { [server] in
            server!.log("one", #"{"type":"user_message","text":"hi\n@\"/up/1/a b.log\""}"#)
            server!.drop()
            return nil
        }
        let first = await store.send(key("one"), "hi", attachments: ["/up/1/a b.log"])
        XCTAssertNil(first)
        try await until("the reconnect") { self.store.serverState[self.id] == .connected }
        let again = await store.send(key("one"), "hi", attachments: ["/up/1/a b.log"])
        XCTAssertEqual(again, key("one"))
        XCTAssertEqual(server.sends, 1, "the agent was asked twice")
        server.onSend = nil
        let other = await store.send(key("one"), "hi", attachments: ["/up/2/c.log"])
        XCTAssertNotNil(other)
        XCTAssertEqual(server.sends, 2, "another file is another message")
    }

    func testAMessageSentBeforeItsChatLoadedGoesOnce() async throws {
        server.logs["one"] = [server.entry("one", #"{"type":"user_message","text":"hi"}"#)]
        server.onSend = { [server] in
            server!.log("one", #"{"type":"user_message","text":"hi"}"#)
            server!.drop()
            return nil
        }
        let first = await store.send(key("one"), "hi")
        XCTAssertNil(first)
        try await until("the reconnect") { self.store.serverState[self.id] == .connected }
        let again = await store.send(key("one"), "hi")
        XCTAssertEqual(again, key("one"))
        XCTAssertEqual(server.sends, 1, "the agent was asked twice")
    }

    func testTheSameWordsGoAgainWhereTheFirstNeverArrived() async throws {
        server.logs["one"] = [server.entry("one", #"{"type":"user_message","text":"hi"}"#)]
        await store.open(key("one"))
        server.onSend = { [server] in server!.drop(); return nil }
        let first = await store.send(key("one"), "hi")
        XCTAssertNil(first)
        try await until("the reconnect") { self.store.serverState[self.id] == .connected }
        server.onSend = nil
        let again = await store.send(key("one"), "hi")
        XCTAssertNotNil(again)
        XCTAssertEqual(server.sends, 2, "an older message with the same words is not this one")
    }

    /// The server logs a message before the agent takes it, so one it refused is in the log too.
    func testAMessageTheServerRefusedGoesAgain() async throws {
        await store.open(key("one"))
        server.onSend = { [server] in
            server!.log("one", #"{"type":"user_message","text":"hi"}"#)
            return ""
        }
        let first = await store.send(key("one"), "hi")
        XCTAssertNil(first)
        server.onSend = nil
        let again = await store.send(key("one"), "hi")
        XCTAssertNotNil(again)
        XCTAssertEqual(server.sends, 2, "a message the agent never got was called sent")
    }

    func testWordsTakenBackAsTheLinkDropsReturn() async throws {
        await store.open(key("one"))
        server.event("queue_changed", #"{"sessionId":"one","queued":[{"id":"q","text":"hi"}]}"#)
        try await until("the queued row") { self.store.queued[self.key("one")] != nil }
        server.hold = ["cancel_queued"]
        Task { await store.cancelQueued(key("one")) }
        try await until("the take-back") { self.server.held.count == 1 }
        server.drop()
        try await until("the words") { self.store.drafts[self.key("one")] == "hi" }
        XCTAssertNil(store.queued[key("one")])
    }

    /// The take-back never arrived, and the message went out as the reread was on its way.
    func testAMessageSentAfterALostTakeBackStaysSent() async throws {
        await store.open(key("one"))
        let queue = #"{"sessionId":"one","queued":[{"id":"q","text":"hi"}]}"#
        server.event("queue_changed", queue)
        try await until("the queued row") { self.store.queued[self.key("one")] != nil }
        server.live = #"{"asks":[],"tasks":[],"queued":[\#(queue)]}"#
        server.hold = ["cancel_queued", "get_session_by_id"]
        Task { await store.cancelQueued(key("one")) }
        try await until("the take-back") { self.server.held.count == 1 }
        server.drop()
        try await until("the reread") { self.server.held.contains { $0.cmd == "get_session_by_id" } }
        server.log("one", #"{"type":"user_message","text":"hi","queued":true}"#)
        server.event("queue_changed", #"{"sessionId":"one","queued":[]}"#)
        try await until("the send") { self.store.queued[self.key("one")] == nil }
        server.release()
        try await settle()
        XCTAssertNil(store.drafts[key("one")], "words already sent came back")
    }

    func testEveryMessageTakenBackAsTheLinkDropsReturns() async throws {
        await store.open(key("one"))
        server.event("queue_changed", #"{"sessionId":"one","queued":[{"id":"p","text":"first"},{"id":"q","text":"hi"}]}"#)
        try await until("the queued rows") { self.store.queued[self.key("one")]?.count == 2 }
        // Taken off the queue there, with neither answer nor news of it getting here.
        server.hold = ["cancel_queued"]
        Task { await store.cancelQueued(key("one")) }
        try await until("the take-back") { self.server.held.count == 1 }
        server.live = #"{"asks":[],"tasks":[],"queued":[{"sessionId":"one","queued":[{"id":"p","text":"first"}]}]}"#
        server.hold = ["list_session_index_items", "get_session_by_id"]
        server.drop()
        try await until("the reconnect") { self.store.queued[self.key("one")]?.count == 1 && !self.server.held.isEmpty }
        // Tapped again as the link drops again, before the first is settled.
        server.live = #"{"asks":[],"tasks":[],"queued":[]}"#
        server.hold = ["cancel_queued", "get_session_by_id"]
        Task { await store.cancelQueued(key("one")) }
        try await until("the second") { self.server.held.contains { $0.cmd == "cancel_queued" } }
        server.hold = []
        server.drop()
        try await until("the words") { self.store.drafts[self.key("one")]?.contains("first") == true }
        XCTAssertEqual(store.drafts[key("one")], "hi\nfirst")
    }

    func testWordsSentLeaveOnesTakenBackMeanwhile() async throws {
        await store.open(key("one"))
        store.drafts[key("one")] = "new"
        await store.cancelQueued(key("one"))
        store.clearSent(key("one"), "new")
        XCTAssertEqual(store.drafts[key("one")], "hi", "words already sent are there to send again")
    }

    func testATaskWhoseStartWasLostStartsOnce() async throws {
        let task = NewTask(store: store)
        task.pick(ProjectChoice(name: "p", path: nil))
        await task.load()
        task.text = "build it"
        server.onSend = { [server] in
            server!.logs["new"] = [server!.entry("new", #"{"type":"user_message","text":"build it"}"#)]
            server!.drop()
            return nil
        }
        let first = await task.start()
        XCTAssertNil(first)
        try await until("the reconnect") { self.store.serverState[self.id] == .connected }
        server.refuse = ["get_session_by_id"]
        let second = await task.start()
        XCTAssertNil(second)
        server.refuse = []
        let again = await task.start()
        XCTAssertNotNil(again)
        XCTAssertEqual(server.sends, 1, "the task was started twice")
        XCTAssertEqual(task.text, "")
    }

    func testADraftWhoseSaveWasLostIsSavedOnce() async throws {
        let task = NewTask(store: store)
        task.pick(ProjectChoice(name: "p", path: nil))
        task.text = "save it"
        server.hold = ["create_draft"]
        Task { _ = await task.saveDraft() }
        try await until("the save") { self.server.held.count == 1 }
        server.drop()
        try await until("the reconnect") { self.store.serverState[self.id] == .connected && !task.sending }
        server.hold = []
        let saved = await task.saveDraft()
        XCTAssertTrue(saved)
        XCTAssertEqual(server.drafts.count, 1, "the draft was saved twice")
    }

    // MARK: Attachments

    private func attach(_ draft: SessionKey) async throws -> Attached {
        let file = try Attachments.place("a.txt")
        try Data("a".utf8).write(to: file)
        Attachments.shared.add(draft, name: "a.txt", kind: .file) { file }
        try await until("the file") { Attachments.shared.items(draft).last?.file != nil }
        return Attachments.shared.items(draft).last!
    }

    func testADraftsFilesStayWithIt() async throws {
        defer { Attachments.shared.clear(.newSession) }
        let task = NewTask(store: store)
        task.pick(ProjectChoice(name: "p", path: nil))
        task.text = "one"
        let mine = try await attach(.newSession)
        let saved = await task.saveDraft()
        XCTAssertTrue(saved)
        XCTAssertTrue(Attachments.shared.items(.newSession).isEmpty, "the next task has the last one's file")
        func draft(_ id: String) throws -> DraftItem { try JSONDecoder().decode(DraftItem.self, from: Data(#"{"id":"\#(id)","prompt":"p"}"#.utf8)) }
        let first = try XCTUnwrap(server.drafts.first)
        task.open(try draft(first), on: id)
        XCTAssertEqual(Attachments.shared.items(.newSession).map(\.id), [mine.id])
        task.open(try draft("other"), on: id)
        XCTAssertTrue(Attachments.shared.items(.newSession).isEmpty, "one draft opened with another's file")
        task.open(try draft(first), on: id)
        XCTAssertEqual(Attachments.shared.items(.newSession).map(\.id), [mine.id])
    }

    func testFilesWaitWhileAnotherMachineStandsIn() {
        let task = NewTask(store: store)
        task.pick(server: id)
        XCTAssertEqual(task.uploadServer, id)
        store.addServer(name: "Away", url: "ws://127.0.0.1:1", token: String(repeating: "c", count: 64))
        task.pick(server: store.servers.last!.id)
        XCTAssertEqual(task.server, id)
        XCTAssertNil(task.uploadServer, "files went to a machine nobody picked")
    }

    func testASendTriesAFailedUploadAgain() async throws {
        let draft = key("one"), item = try await attach(draft)
        defer { Attachments.shared.clear(draft) }
        store.setServerOn(id, false)
        do { _ = try await Attachments.shared.paths([item], on: id, store); XCTFail("sent") } catch {
            XCTAssertTrue(error.localizedDescription.contains("Not connected"))
        }
        store.setServerOn(id, true)
        // Nothing listens now, so what tells the two apart is which failure it is.
        server.stop()
        do { _ = try await Attachments.shared.paths([item], on: id, store); XCTFail("sent") } catch {
            XCTAssertFalse(error.localizedDescription.contains("Not connected"), "the first failure was sent again")
        }
    }

    // MARK: Typing during a save (#2840)

    func testWhatIsTypedWhileARoutineSavesStays() async throws {
        let screen = Screen(NavigationStack { BotRoutines(server: id, botId: "bot") }.environment(store))
        defer { screen.close() }
        try await until("the routine") { screen.press("Open Watch") }
        var name: UITextField?, prompt: UITextView?
        try await until("its fields") { name = screen.view(); prompt = screen.view(); return name != nil && prompt != nil }

        try await type(" 2", in: name)
        try await type(" Check CI.", in: prompt)
        server.hold = ["update_routine"]
        try await until("Save") { screen.press("Save changes") }
        try await until("the save") { self.server.held.count == 1 }
        try await type(" Then rest.", in: prompt)
        server.release()
        try await until("the new name") { screen.shows("Watch 2") }
        try await settle()
        XCTAssertEqual(name?.text, "Watch 2")
        XCTAssertEqual(prompt?.text, "Look. Check CI. Then rest.", "what was typed during the save went")

        // The other field, and a save with nothing typed over it leaves nothing to save.
        server.hold = ["update_routine"]
        try await until("Save") { screen.press("Save changes") }
        try await until("the second save") { self.server.held.count == 1 }
        XCTAssertEqual(server.routine.prompt, "Look. Check CI. Then rest.")
        try await type("!", in: name)
        server.release()
        try await settle()
        XCTAssertEqual(name?.text, "Watch 2!", "what was typed during the save went")
        try await until("Save") { screen.press("Save changes") }
        try await until("the third save") { self.server.routine.name == "Watch 2!" }
        try await until("Discard gone") { !screen.shows("Discard") }
    }

    func testWhatIsTypedWhileADocSavesStays() async throws {
        let entry = LibraryEntry(key: "doc:a.md", kind: .doc, name: "a", place: nil, at: "", pinned: false, target: "/a.md", filed: false)
        let screen = Screen(NavigationStack { LibraryDoc(server: id, entry: entry) }.environment(store))
        defer { screen.close() }
        var mode: UISegmentedControl?, text: UITextView?
        try await until("the doc") { mode = screen.view(); return mode?.isEnabled == true }
        mode?.selectedSegmentIndex = 1
        mode?.sendActions(for: .valueChanged)
        try await until("the editor") { text = screen.view(); return text?.isEditable == true }

        try await type(" two", in: text)
        server.hold = ["save_doc"]
        try await until("Save") { screen.press("Save") }
        try await until("the save") { self.server.held.count == 1 }
        try await type(" three", in: text)
        server.release()
        try await settle()
        XCTAssertEqual(text?.text, "one two three", "what was typed during the save went")

        // Made from what was saved, so the next save is no clash with it, and it leaves nothing to save.
        try await until("Save") { screen.press("Save") }
        try await until("the second save") { self.server.doc == "one two three" }
        try await until("Save gone") { !screen.shows("Save") }
    }

    func testWhatIsTypedWhileABotsFirstMessageGoesMovesToItsChat() async throws {
        let task = NewTask(store: store), bot = Bot(id: "bot", name: "Ada", path: "/b", avatar: nil)
        func send(_ during: () -> Void) async throws -> SessionKey {
            task.aim(at: bot, on: id)
            await task.load()
            task.text = "Hi"
            server.hold = ["send_msg"]
            async let started = task.start()
            try await until("the send") { self.server.held.count == 1 }
            during()
            server.release()
            let key = await started
            return try XCTUnwrap(key)
        }
        defer { task.text = "" }

        let added = try await send { task.text = "Hi and the tests" }
        XCTAssertEqual(store.drafts[added], "and the tests")
        XCTAssertEqual(task.text, "", "it stayed in the new task box")

        let none = try await send {}
        XCTAssertNil(store.drafts[none])

        // Back on the list, the box is a new task's.
        let left = try await send { task.bot = nil; task.text = "Another thing" }
        XCTAssertNil(store.drafts[left])
        XCTAssertEqual(task.text, "Another thing")
    }

    /// The sheet closes once saved, so it takes no typing it would drop.
    func testABotsNameIsShutWhileItSaves() async throws {
        let bot = Bot(id: "bot", name: "Ada", path: "/b", avatar: nil)
        let screen = Screen(BotSheet(editing: (id, bot)).environment(store).environment(NewTask(store: store)))
        defer { screen.close() }
        var name: UITextField?
        try await until("the name") { name = screen.view(); return name?.text == "Ada" }
        try await type(" L", in: name)
        server.hold = ["edit_bot"]
        try await until("Save") { screen.press("Save") }
        try await until("the save") { self.server.held.count == 1 }
        try await until("the name shut") { name?.isEnabled == false }
        server.release()
        try await until("the name open again") { name?.isEnabled == true }
        XCTAssertEqual(name?.text, "Ada L")
    }

    private func type(_ text: String, in field: (UIView & UITextInput)?) async throws {
        let field = try XCTUnwrap(field)
        field.becomeFirstResponder()
        field.selectedTextRange = field.textRange(from: field.endOfDocument, to: field.endOfDocument)
        field.insertText(text)
        try await settle()
    }

    // MARK: Helpers

    private func key(_ session: String) -> SessionKey { SessionKey(server: id, id: session) }
    private func shown(_ session: String) -> [String] { store.transcripts[key(session)]?.events.map(\.id) ?? [] }

    /// Longer than anything on loopback takes to land and decode.
    private func settle() async throws { try await Task.sleep(for: .milliseconds(400)) }

    private func until(_ what: String, _ done: () -> Bool) async throws {
        for _ in 0..<500 {
            if done() { return }
            try await Task.sleep(for: .milliseconds(20))
        }
        XCTFail("never saw \(what)")
        throw CancellationError()
    }
}

@MainActor private var whileDecoding: (() -> Void)?

/// Runs `whileDecoding` from inside its own decode, which is off the main thread.
private struct Decoding: Decodable, Sendable {
    init(from decoder: Decoder) throws { DispatchQueue.main.sync { whileDecoding?() } }
}

/// A view on screen in a window of its own, found and pressed the way VoiceOver does.
@MainActor
private final class Screen {
    private let window: UIWindow

    init(_ view: some View) {
        // SwiftUI builds its accessibility tree only for something that reads it.
        Self.automation(true)
        window = UIWindow(windowScene: UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first!)
        window.rootViewController = UIHostingController(rootView: view)
        window.makeKeyAndVisible()
    }

    func close() {
        window.isHidden = true
        window.rootViewController = nil
        Self.automation(false)
    }

    private static func automation(_ on: Bool) {
        guard let lib = dlopen("/usr/lib/libAccessibility.dylib", RTLD_NOW), let f = dlsym(lib, "_AXSSetAutomationEnabled") else { return }
        unsafeBitCast(f, to: (@convention(c) (Int32) -> Void).self)(on ? 1 : 0)
    }

    func view<V: UIView>() -> V? {
        func find(_ v: UIView) -> V? { v as? V ?? v.subviews.lazy.compactMap(find).first }
        return find(window)
    }

    func shows(_ label: String) -> Bool { element(label) != nil }

    /// False where nothing by that name can be pressed yet.
    func press(_ label: String) -> Bool {
        guard let e = element(label), !e.accessibilityTraits.contains(.notEnabled) else { return false }
        return e.accessibilityActivate()
    }

    private func element(_ label: String) -> NSObject? {
        func find(_ o: NSObject, _ depth: Int) -> NSObject? {
            if o.accessibilityLabel == label { return o }
            guard depth < 60 else { return nil }
            let inner = (o.accessibilityElements ?? []).compactMap { $0 as? NSObject } + ((o as? UIView)?.subviews ?? [])
            return inner.lazy.compactMap { find($0, depth + 1) }.first
        }
        return find(window, 0)
    }
}

/// `dray-serve` as a script: a command in `hold` is answered as things stood when it was asked, but only on `release`.
@MainActor
private final class ScriptedServer {
    private let listener: NWListener
    private var client: NWConnection?
    private var entries = 0
    var hold: Set<String> = []
    var held: [(cmd: String, reply: String)] = []
    /// Commands answered with an error.
    var refuse: Set<String> = []
    var status = ["one": "idle", "two": "idle"]
    var modified = "2026-12-23T00:00:00Z"
    var logs: [String: [String]] = ["one": [], "two": []]
    /// How many of a log's newest entries a read answers.
    var window = 100
    var live = #"{"asks":[],"tasks":[],"queued":[]}"#
    var sends = 0
    /// `held_session_flags`' answer.
    var flags = "[]"
    var drafts: Set<String> = []
    var routine = (name: "Watch", prompt: "Look.")
    var doc = "one"
    /// `send_msg`'s own answer; nil from it says nothing.
    var onSend: (() -> String?)?
    var port: UInt16 { listener.port?.rawValue ?? 0 }

    init() async throws {
        let tcp = NWParameters.tcp
        let ws = NWProtocolWebSocket.Options()
        ws.maximumMessageSize = 64 << 20
        tcp.defaultProtocolStack.applicationProtocols.insert(ws, at: 0)
        listener = try NWListener(using: tcp, on: .any)
        listener.newConnectionHandler = { c in
            MainActor.assumeIsolated {
                self.client = c
                c.start(queue: .main)
                self.read(c)
            }
        }
        listener.start(queue: .main)
        while port == 0 { try await Task.sleep(for: .milliseconds(20)) }
    }

    func drop() {
        client?.cancel()
        client = nil
        held = []
        hold.remove("cancel_queued")
    }

    func stop() {
        listener.newConnectionHandler = nil
        listener.cancel()
        drop()
    }

    func release(_ cmd: String? = nil) {
        let out = held.filter { cmd == nil || $0.cmd == cmd }
        held.removeAll { cmd == nil || $0.cmd == cmd }
        hold = cmd.map { hold.subtracting([$0]) } ?? []
        for h in out { send(h.reply) }
    }

    func event(_ name: String, _ payload: String) { send(#"{"event":"\#(name)","payload":\#(payload)}"#) }

    func entry(_ session: String, _ payload: String) -> String {
        entries += 1
        return #"{"id":"e\#(entries)","sessionId":"\#(session)","payload":\#(payload)}"#
    }

    /// Logs an event and sends it, as every logged one goes.
    func log(_ session: String, _ payload: String) {
        let e = entry(session, payload)
        logs[session, default: []].append(e)
        event("agent_event", e)
    }

    func ids(_ session: String) -> [String] {
        logs[session]!.map { ((try! JSONSerialization.jsonObject(with: Data($0.utf8))) as! [String: Any])["id"] as! String }
    }

    func row(_ id: String, archived: Bool = false) -> String {
        #"{"sessionId":"\#(id)","harness":"claude_code","cwd":"/p","projectPath":"/p","title":"\#(id)","model":"haiku","permissionMode":"auto","status":"\#(status[id] ?? "idle")","modified":"\#(modified)","archived":\#(archived)}"#
    }

    private func read(_ c: NWConnection) {
        c.receiveMessage { data, _, _, error in
            MainActor.assumeIsolated {
                guard error == nil, c === self.client, let data,
                      let frame = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return }
                if let id = frame["id"] as? Int, let cmd = frame["cmd"] as? String {
                    if let ok = self.answer(cmd, frame["args"] as? [String: Any] ?? [:]) {
                        let reply = #"{"id":\#(id),\#(ok.isEmpty ? #""err":"unknown command""# : #""ok":\#(ok)"#)}"#
                        if self.hold.contains(cmd) { self.held.append((cmd, reply)) } else { self.send(reply) }
                    }
                } else {
                    self.send(#"{"v":1}"#)
                    self.event("live_state", self.live)
                }
                self.read(c)
            }
        }
    }

    /// The reply's `ok`; empty for a command this server does not know, nil to say nothing.
    private func answer(_ cmd: String, _ args: [String: Any]) -> String? {
        let session = args["sessionId"] as? String ?? ""
        if refuse.contains(cmd) { return "" }
        switch cmd {
        case "list_session_index_items":
            if args["archived"] as? Bool == true { return "[]" }
            return "[" + ["one", "two"].map { row($0) }.joined(separator: ",") + "]"
        case "get_session_by_id":
            // A session the test logged under "new" answers to whatever id the phone gave it.
            let name = logs[session] == nil ? "new" : session
            guard let log = logs[name] else { return "null" }
            let from = max(0, log.count - window), events = args["turns"] as? Int == 0 ? [] : Array(log[from...])
            return String(row(session).dropLast()) + #","events":[\#(events.joined(separator: ","))],"olderBefore":\#(from > 0 ? "\(from)" : "null")}"#
        case "get_session_page":
            let before = args["before"] as! Int, from = max(0, before - window)
            return #"{"events":[\#(logs[session]![from..<before].joined(separator: ","))],"olderBefore":\#(from > 0 ? "\(from)" : "null")}"#
        case "send_msg":
            sends += 1
            guard let onSend else { return #"{"snapshot":null,"queued":null}"# }
            return onSend()
        case "cancel_queued": return #"{"id":"q","text":"hi"}"#
        case "create_draft":
            drafts.insert((args["draft"] as! [String: Any])["id"] as! String)
            return "null"
        case "mark_session_read": return "null"
        case "held_session_flags": return flags
        case "list_projects": return #"[{"path":"/p","name":"p","lastSelected":"2026-12-23T00:00:00Z"}]"#
        case "agent_availability": return #"[{"harness":"claude_code","available":true,"label":"Claude Code","reason":""}]"#
        case "list_models": return #"[{"id":"haiku","label":"Haiku","efforts":[],"supportsFast":false}]"#
        case "list_bots", "list_drafts": return "[]"
        case "list_routines":
            return #"[{"id":"r","name":"\#(routine.name)","prompt":"\#(routine.prompt)","schedule":{"everyMinutes":60},"paused":false}]"#
        case "update_routine":
            routine = (args["name"] as! String, args["prompt"] as! String)
            return "null"
        case "edit_bot": return #"{"id":"bot","name":"\#(args["name"] as! String)","path":"/b"}"#
        case "read_doc": return #""\#(doc)""#
        case "save_doc":
            guard args["expect"] as? String == doc else { return #""stale""# }
            doc = args["text"] as! String
            return #""saved""#
        default: return ""
        }
    }

    private func send(_ text: String) {
        let context = NWConnection.ContentContext(identifier: "frame", metadata: [NWProtocolWebSocket.Metadata(opcode: .text)])
        client?.send(content: Data(text.utf8), contentContext: context, completion: .idempotent)
    }
}
