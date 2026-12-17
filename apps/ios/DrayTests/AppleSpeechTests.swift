import XCTest
@testable import Dray

/// Apple's on-device model reads a real recording, on an iOS 26 phone. The
/// fixture was made on the Mac, where `say -o` writes a file and plays nothing:
///   say -o speech.wav --data-format=LEI16@16000 "Add a dark mode toggle to the settings page"
@MainActor
final class AppleSpeechTests: XCTestCase {
    func testReadsSpeech() async throws {
        #if targetEnvironment(simulator)
        throw XCTSkip("the simulator's analyzer offers no audio format")
        #else
        guard #available(iOS 26, *) else { throw XCTSkip("needs iOS 26") }
        let wav = try XCTUnwrap(Bundle(for: Self.self).url(forResource: "speech", withExtension: "wav"))
        await AppleSpeech.shared.refresh()
        try XCTSkipIf(!AppleSpeech.shared.usable, "no Apple model for this device or language")
        guard case .text(let words) = try await AppleSpeech.shared.transcribe(wav) else {
            return XCTFail("no words read")
        }
        XCTAssertTrue(words.localizedCaseInsensitiveContains("dark mode"), words)
        XCTAssertEqual(AppleSpeech.shared.status, .ready)
        #endif
    }

    /// A long dictation read whole (#1968): fed as one buffer, a 13-minute one came back as its
    /// last two minutes. Takes a WAV of "Sentence 1. …" lines, made as above with `say -f`:
    ///   TEST_RUNNER_DRAY_LONG_WAV=/tmp/long.wav TEST_RUNNER_DRAY_LONG_SENTENCES=160 xcodebuild test …
    /// The words land beside the WAV, as `.txt`. Needs a phone: the simulator has no model.
    func testReadsLongDictationWhole() async throws {
        #if targetEnvironment(simulator)
        throw XCTSkip("the simulator's analyzer has no model")
        #else
        let env = ProcessInfo.processInfo.environment
        guard #available(iOS 26, *), let path = env["DRAY_LONG_WAV"], let count = Int(env["DRAY_LONG_SENTENCES"] ?? "") else {
            throw XCTSkip("set TEST_RUNNER_DRAY_LONG_WAV and TEST_RUNNER_DRAY_LONG_SENTENCES")
        }
        await AppleSpeech.shared.refresh()
        try XCTSkipIf(!AppleSpeech.shared.usable, "no Apple model for this device or language")
        guard case .text(let words) = try await AppleSpeech.shared.transcribe(URL(filePath: path)) else {
            return XCTFail("no words read")
        }
        try? words.write(toFile: path + ".txt", atomically: true, encoding: .utf8)
        // The model writes small numbers out: "Sentence five", "sentence 37".
        let spell = NumberFormatter()
        spell.numberStyle = .spellOut
        spell.locale = Locale(identifier: "en_US")
        let plain = words.lowercased().replacingOccurrences(of: "-", with: " ")
        let missing = (1...count).filter { n in
            let spelled = spell.string(from: n as NSNumber)!.replacingOccurrences(of: "-", with: " ")
            return plain.range(of: "sentence,? (\(n)|\(spelled))\\b", options: .regularExpression) == nil
        }
        // Half, not all: the older DictationTranscriber hears "sentence" as "sent" a third of the
        // time. The bug kept a sixth, all from the end.
        XCTAssertLessThan(missing.count, count / 2, "sentences lost: \(missing)")
        #endif
    }
}
