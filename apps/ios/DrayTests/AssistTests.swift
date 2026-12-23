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
        XCTAssertEqual(mentionSpan("look at @src/ma")?.query, "src/ma")
        XCTAssertEqual(mentionSpan("@")?.query, "")
        XCTAssertNil(mentionSpan("mail me@example.com"))
        XCTAssertNil(mentionSpan("@a.ts then"))
        XCTAssertEqual(applyMention("look at @ma", "src/main.ts"), "look at @src/main.ts ")
    }

    /// `mention.test.ts`' names, in and out of the composer and the sent message.
    private let quoted = ["my file.ts", "Shot 1.54.58\u{202f}PM.png", "he said \"x\" now.md", "q\".md", "at @home [x] (1).txt", "файл", "end)"]

    func testAPathThatNeedsQuotingRoundTrips() {
        for name in quoted {
            let path = "docs/" + name
            let sent = sentText("see \(mentionOf(path)) now")
            XCTAssertEqual(String(sent.characters), "see @\(name) now")
            XCTAssertEqual(files(sent), [path])
            XCTAssertEqual(mentionSpan("see " + mentionOf(path))?.query, path)
            XCTAssertNil(mentionSpan("see \(mentionOf(path)) now"))
        }
        XCTAssertEqual(applyMention("@a", "docs/my file.md"), "@\"docs/my file.md\" ")
        XCTAssertEqual(applyMention("@a", "say \"hi\".md"), "@\"say \\\"hi\\\".md\" ")
        XCTAssertEqual(applyMention("@a", "src/app/[id]/a@b.ts"), "@src/app/[id]/a@b.ts ")
    }

    func testAnOpenQuoteSearchesOnEveryWord() {
        XCTAssertEqual(mentionSpan("see @\"my fi")?.query, "my fi")
        XCTAssertEqual(applyMention("see @\"my fi", "docs/my file.md"), "see @\"docs/my file.md\" ")
        XCTAssertEqual(applyMention("one\nsee @“my fi", "docs/my file.md"), "one\nsee @\"docs/my file.md\" ")
        XCTAssertEqual(applyMention("@\"a b.ts\" @\"c d", "e.ts"), "@\"a b.ts\" @e.ts ")
        XCTAssertNil(mentionSpan("me@\"x y"))
        XCTAssertNil(mentionSpan("@\"my file.ts\" and more"))
    }

    func testASentMessageLinksTheFilesItNames() {
        let hashed = "/up/take #2 *final* [x] @b.mp4"
        let sent = sentText("look\n@/up/a.txt, @src/b.ts\nAttached file: \(hashed)\nAttached file: /up/c d.mp4")
        XCTAssertEqual(String(sent.characters), "look\n@a.txt, @b.ts\nAttached file: @take #2 *final* [x] @b.mp4\nAttached file: @c d.mp4")
        XCTAssertEqual(files(sent), ["/up/a.txt", "src/b.ts", hashed, "/up/c d.mp4"])
    }

    /// Everything the picker writes bare links, extension or not.
    func testASentMessageLinksEveryBarePick() {
        for path in ["Makefile", ".gitignore", "docs/README", "src/app/[id]/a@b.ts", "a"] {
            XCTAssertEqual(files(sentText("see \(mentionOf(path)), then")), [path])
        }
        XCTAssertEqual(files(sentText("look\n@/up/Makefile")), ["/up/Makefile"])
    }

    func testASentMessageLeavesTheRestAsTyped() {
        for text in ["mail me@example.com", "see @\"docs/my notes.txt", "say \"@\" twice", "@/up/CleanShot 2026-12-23 at 13.54.58.mp4", "ask @",
                     "ask @Release Ops (01a2a23f-fd4e-775d-9600-169d93f695d6) now"] {
            XCTAssertEqual(sentText(text), AttributedString(text))
        }
    }

    private func files(_ sent: AttributedString) -> [String] { sent.runs.compactMap { $0.link.flatMap(sentFile) } }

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
