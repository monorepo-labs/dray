import XCTest
@testable import Dray

/// A relayed prompt's `from` holds Bools and numbers beside its strings, and must still name its sender.
final class SenderTests: XCTestCase {
    private func event(_ id: String, _ payload: String) throws -> AgentEvent {
        try JSONDecoder().decode(AgentEvent.self, from: Data(#"{"id":"\#(id)","sessionId":"s","ts":null,"subagent":null,"payload":\#(payload)}"#.utf8))
    }

    func testRoutineReportIsHiddenFromTheBotChat() throws {
        let items = botItems([
            // As the server logged it mid-turn on 2026-11-28.
            try event("r", #"{"type":"user_message","text":"[message from the Dray routine \"Morning scan\" (01a2)]\n\nNo issues.","queued":true,"from":{"sessionId":"01a2","title":"Morning scan","machine":null,"routine":true}}"#),
            try event("a", #"{"type":"assistant_text","text":"Nothing to do this morning."}"#),
        ])
        XCTAssertEqual(items.count, 1)
        guard case .assistant = items[0] else { return XCTFail("the report drew a row") }
    }

    func testBotAskStillDrawsAsTheBot() throws {
        let items = botItems([
            try event("b", #"{"type":"user_message","text":"hi","from":{"sessionId":"x","title":"Ops","machine":null,"botId":"ops","chain":"c","hop":2,"ask":true}}"#),
        ])
        guard case .botMessage(_, let botId, let title, _, _) = items.first else { return XCTFail("not a bot message") }
        XCTAssertEqual(botId, "ops")
        XCTAssertEqual(title, "Ops")
    }

    /// #2308: the reply Dray passes back to a bot that asked says so; nothing else does.
    func testTheReplyPassedBackToAnAskerSaysSo() throws {
        let ask = #"{"type":"user_message","text":"status?","from":{"sessionId":"x","title":"Ops","machine":null,"botId":"ops","ask":true}}"#
        let items = botItems([
            try event("q1", ask),
            try event("a1", #"{"type":"assistant_text","text":"Looking"}"#),
            try event("a2", #"{"type":"assistant_text","text":"All green"}"#),
            try event("t1", #"{"type":"turn_completed","status":"success"}"#),
            try event("u1", #"{"type":"user_message","text":"and you?"}"#),
            try event("a3", #"{"type":"assistant_text","text":"Fine"}"#),
            try event("t2", #"{"type":"turn_completed","status":"success"}"#),
            // Answered by hand into the asker's chat: nothing is passed back.
            try event("q2", ask.replacingOccurrences(of: "\"x\"", with: "\"01a2bb00-0000-7000-8000-00000000c4a7\"")),
            try event("c1", #"{"type":"tool_call_started","callId":"c1","name":"Bash","toolType":"command","input":{"command":"dray session send 01a2bb00 \"green\""}}"#),
            try event("c2", #"{"type":"tool_call_completed","callId":"c1","result":{"text":"sent","isError":false}}"#),
            try event("a4", #"{"type":"assistant_text","text":"Told Ops"}"#),
            try event("t3", #"{"type":"turn_completed","status":"success"}"#),
        ])
        let replied: [String] = items.compactMap {
            guard case .assistant(let id, _, _, _, _, let to) = $0 else { return nil }
            return "\(id):\(to.map(\.title).joined())"
        }
        XCTAssertEqual(replied, ["a1:", "a2:Ops", "a3:", "a4:"])
    }

    /// #2100: another agent's message shows one line; the reader's own and a routine's keep twelve.
    func testAgentSentMessagesClampToOneLine() throws {
        let lines = try [
            #"{"type":"user_message","text":"typed"}"#,
            #"{"type":"user_message","text":"hi","from":{"sessionId":"t1","title":"Task","machine":null}}"#,
            #"{"type":"user_message","text":"hi","from":{"sessionId":"b1","title":"Bot","machine":null,"botId":"b"}}"#,
            #"{"type":"user_message","text":"run","from":{"sessionId":"r1","title":"Daily","machine":null,"routine":true}}"#,
        ].enumerated().map { i, m in buildTurns([try event("\(i)", m)], busy: false).first?.prompt?.lines }
        XCTAssertEqual(lines, [promptLines, 1, 1, promptLines])

        let queued = try JSONDecoder().decode(Queued.self, from: Data(#"{"id":"q","text":"hi","from":{"sessionId":"t1","title":"Task"}}"#.utf8))
        XCTAssertEqual(queued.lines, 1)
    }
}
