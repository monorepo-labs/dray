import XCTest
@testable import Dray

/// Replies (#1937) ride a prompt's `replyTo`, which must never cost the prompt, and go out as `send_msg`'s.
final class ReplyTests: XCTestCase {
    private func payload(_ json: String) throws -> Payload {
        try JSONDecoder().decode(Payload.self, from: Data(json.utf8))
    }

    func testPromptCarriesItsQuote() throws {
        guard case .userMessage(let text, _, _, _, _, _, _, let reply, _, _) = try payload(
            #"{"type":"user_message","text":"Stream it","replyTo":{"eventId":"e1","text":"Keep the cap?","questionId":"q1"}}"#)
        else { return XCTFail("not a prompt") }
        XCTAssertEqual(text, "Stream it")
        XCTAssertEqual(reply, ReplyRef(eventId: "e1", text: "Keep the cap?", questionId: "q1"))
        // A shape this build can't read loses the quote, never the prompt.
        guard case .userMessage(_, _, _, _, _, _, _, let bad, _, _) = try payload(#"{"type":"user_message","text":"hi","replyTo":7}"#)
        else { return XCTFail("a bad quote cost the prompt") }
        XCTAssertNil(bad)
    }

    func testTaskReplyGoesOutWhole() {
        let ref = ReplyRef(eventId: nil, text: "Revenue chart", taskId: "t1", need: "Say go")
        XCTAssertEqual(ref.json, .object(["eventId": .null, "text": "Revenue chart", "taskId": "t1", "need": "Say go"]))
    }
}
