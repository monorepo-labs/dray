import XCTest
@testable import Dray

/// The composer's `/` and `@` rules, restated from `slash.ts` and `mention.ts`.
final class AssistTests: XCTestCase {
    private func command(_ name: String, _ description: String = "", aliases: [String] = []) -> SlashCommand {
        try! JSONDecoder().decode(SlashCommand.self, from: JSONSerialization.data(withJSONObject: [
            "name": name, "description": description, "argumentHint": "", "aliases": aliases,
        ]))
    }

    func testSlashOpensOnALeadingWordOnly() {
        XCTAssertEqual(slashQuery("/"), "")
        XCTAssertEqual(slashQuery("/rev"), "rev")
        XCTAssertNil(slashQuery("/review now"))
        XCTAssertNil(slashQuery("see /usr"))
    }

    func testMentionIsTheLastWordAndNeverAnEmail() {
        XCTAssertEqual(mentionQuery("look at @src/ma"), "src/ma")
        XCTAssertEqual(mentionQuery("@"), "")
        XCTAssertNil(mentionQuery("mail me@example.com"))
        XCTAssertNil(mentionQuery("@a.ts then"))
        XCTAssertEqual(applyMention("look at @ma", "src/main.ts"), "look at @src/main.ts ")
    }

    func testCommandsRankPrefixAheadOfDescription() {
        let list = [command("compact", "review the context"), command("review"), command("pr:review-it"), command("model", aliases: ["rev"])]
        XCTAssertEqual(filterCommands(list, "rev").map(\.name), ["review", "model", "pr:review-it", "compact"])
        XCTAssertEqual(filterCommands(list, "").map(\.name), list.map(\.name))
    }

    func testResetTimeSaysTomorrow() {
        let now = parseDate("2026-12-03T12:00:00Z")!
        let next = Calendar.current.date(byAdding: .day, value: 1, to: now)!
        XCTAssertTrue(resetTime(ISO8601DateFormatter().string(from: next), now: now).hasSuffix("tomorrow"))
        XCTAssertEqual(resetTime("2026-12-03T12:05:00Z", now: now), parseDate("2026-12-03T12:05:00Z")!.formatted(date: .omitted, time: .shortened))
    }
}
