import XCTest
@testable import Dray

/// A `dray-serve` with a model says `dictation` too (#1731), so only `app`
/// names the desktop's server: the one search and the trackers ask.
@MainActor
final class TrackerServerTests: XCTestCase {
    private func welcome(_ json: String) throws -> Welcome {
        try JSONDecoder().decode(Welcome.self, from: Data(json.utf8))
    }

    func testSearchAsksTheDesktopsServerNotATranscribingVps() throws {
        let vps = UUID(), mac = UUID()
        let welcomes = [
            vps: try welcome(#"{"dictation":true,"transcription":true,"app":false,"release":"0.20.8"}"#),
            mac: try welcome(#"{"dictation":true,"transcription":true,"app":true}"#),
        ]
        XCTAssertEqual(Store.pickTracker([vps, mac]) { welcomes[$0] }, mac)
        XCTAssertEqual(Store.pickTracker([vps]) { welcomes[$0] }, vps)
        XCTAssertNil(Store.pickTracker([]) { welcomes[$0] })
    }

    /// A server from before `app` is read as it was: `dictation` meant the Mac.
    func testAnOldServerWithoutAppFallsBackToDictation() throws {
        let cli = UUID(), mac = UUID()
        let old = [cli: try welcome(#"{"release":"0.20.6"}"#), mac: try welcome(#"{"dictation":true}"#)]
        XCTAssertEqual(Store.pickTracker([cli, mac]) { old[$0] }, mac)
        XCTAssertTrue(old[mac]!.isApp)
        XCTAssertTrue(old[mac]!.macApp)
        XCTAssertFalse(old[cli]!.isApp)
    }

    func testATranscribingServerIsNotUpdatedAsAMac() throws {
        XCTAssertFalse(try welcome(#"{"dictation":true,"app":false}"#).macApp)
        XCTAssertTrue(try welcome(#"{"dictation":true,"app":true}"#).macApp)
        XCTAssertFalse(try welcome(#"{"dictation":true,"app":true,"dev":true}"#).macApp)
    }
}
