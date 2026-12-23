import XCTest
@testable import Dray

/// #1506: an issue card decodes off the wire, and a hand-off marks its own card's row alone.
final class IssueCardTests: XCTestCase {
    private func events(_ lines: [(String, String)]) throws -> [AgentEvent] {
        try lines.map { id, payload in
            try JSONDecoder().decode(AgentEvent.self, from: Data(#"{"id":"\#(id)","sessionId":"s","ts":null,"subagent":null,"payload":\#(payload)}"#.utf8))
        }
    }

    func testHandOffMarksItsOwnCard() throws {
        let card = ##"{"type":"issue_card","repo":"o/r","issues":[{"number":1,"title":"One","url":"u","closed":false,"labels":[{"name":"bug","color":"#d73a4a"}]},{"number":6,"title":"Six","url":"u","closed":true,"labels":[]}]}"##
        let items = botItems(try events([
            ("c1", card),
            ("c2", card),
            ("a", #"{"type":"issue_approved","cardId":"c2","number":1}"#),
        ]))
        XCTAssertEqual(items.count, 2)
        guard case .issues(_, let first, let session, let firstStarted, _) = items[0],
              case .issues(_, _, _, let secondStarted, _) = items[1] else { return XCTFail("not two issue cards") }
        XCTAssertEqual(first.repo, "o/r")
        XCTAssertEqual(first.issues.map(\.number), [1, 6])
        XCTAssertEqual(first.issues[1].closed, true)
        XCTAssertEqual(first.issues[0].labels.first?.name, "bug")
        XCTAssertEqual(session, "s")
        XCTAssertEqual(firstStarted, [])
        XCTAssertEqual(secondStarted, [1])
        XCTAssertNil(first.trackerName)
    }

    /// A plugin's card names its tracker itself: nothing else may have been read yet.
    func testPluginCardCarriesItsTrackersName() throws {
        let card = #"{"type":"issue_card","repo":"jira","trackerName":"Jira","issues":[{"number":1,"identifier":"jira:WEB-12","title":"Fix login","url":"u","closed":false,"labels":[]}]}"#
        guard case .issues(_, let read, _, _, _) = botItems(try events([("c1", card)])).first else { return XCTFail("not an issue card") }
        XCTAssertEqual(read.trackerName, "Jira")
        XCTAssertEqual(read.issues[0].name, "WEB-12")
    }

    /// An issue opened from a card asks again only where its tracker is a plugin not listed yet.
    func testAPluginNotListedYetIsUnknown() throws {
        let read = try JSONDecoder().decode(Integrations.self, from: Data(#"{"linear":null,"github":null,"plugins":[{"id":"jira","name":"Jira","account":null,"scopes":[],"commands":["update","priority"]}]}"#.utf8))
        XCTAssertTrue(read.knows("jira"))
        XCTAssertTrue(read.knows("github"))
        XCTAssertFalse(read.knows("trello"))
        XCTAssertTrue(read.priority("jira"))
        XCTAssertFalse(read.priority("trello"))
    }
}
