import UIKit
import XCTest
@testable import Dray

/// OpenCode and Antigravity follow the desktop's rules: every stance, no fast mode, a stance
/// locked mid-turn, and their own tools read as verbs rather than wire names.
final class AgentPicksTests: XCTestCase {
    func testOpenCodeAndAntigravityTakeEveryStanceAndNoFastMode() {
        for h in ["opencode", "antigravity"] {
            XCTAssertTrue(Picks.offersStances(h))
            XCTAssertEqual(Picks.stanceFor(h, "plan"), "plan")
            XCTAssertEqual(Picks.stanceFor(h, "dontAsk"), "auto")
            XCTAssertFalse(Picks.offersFast(h, nil))
            XCTAssertTrue(Picks.lockedMidTurn(h, "stance", true))
            XCTAssertFalse(Picks.lockedMidTurn(h, "effort", true))
            XCTAssertNotNil(UIImage(named: "agent-" + h))
        }
        XCTAssertEqual(Picks.agentLabels["antigravity"], "Antigravity")
        XCTAssertEqual(Picks.defaultModel["antigravity"], "gemini-4-hydrogen")
        XCTAssertEqual(Picks.defaultModel["opencode"], "")
        XCTAssertEqual(groupLabel("run_command", count: 2, pending: false), "Ran 2 commands")
        XCTAssertEqual(groupLabel("replace_file_content", count: 2, pending: false), "Edited 2 files")
        XCTAssertEqual(groupLabel("glob", count: 2, pending: false), "Searched 2 patterns")
    }

    func testOnlyOpenCodeAndAddedAgentsCannotForkIntoAWorktree() {
        for h in Picks.agentLabels.keys { XCTAssertEqual(Picks.forksIntoWorktree(h), h != "opencode", h) }
        XCTAssertFalse(Picks.forksIntoWorktree("acp:kimi"))
    }
}
