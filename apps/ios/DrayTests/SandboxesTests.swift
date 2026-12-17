import XCTest
@testable import Dray

/// Sandboxes' rules, as Android's SandboxesTest pins them.
final class SandboxesTests: XCTestCase {
    func testSlugFromGithubRemotesOnly() {
        XCTAssertEqual(Sandbox.slug("github.com/acme/app"), "acme/app")
        XCTAssertEqual(Sandbox.slug("www.github.com/acme/app"), "acme/app")
        XCTAssertNil(Sandbox.slug("gitlab.com/acme/app"))
        XCTAssertNil(Sandbox.slug("github.com/acme/app/extra"))
        XCTAssertNil(Sandbox.slug(nil))
    }

    func testBoatCallsNameNoProvider() {
        XCTAssertEqual(Sandbox.args("boat"), [:])
        XCTAssertEqual(Sandbox.args("e2b"), ["provider": "e2b"])
    }

    func testOlderServersOnlyRefuseOtherProviders() {
        XCTAssertFalse(Sandbox.tooOld("boat", "0.20.0"))
        XCTAssertTrue(Sandbox.tooOld("e2b", "0.29.3"))
        XCTAssertFalse(Sandbox.tooOld("e2b", "0.30.0"))
        XCTAssertFalse(Sandbox.tooOld("e2b", "0.30.0-beta.2"))
        XCTAssertFalse(Sandbox.tooOld("instabox", "1.0.0"))
        XCTAssertFalse(Sandbox.tooOld("agent37", nil), "the Mac app and a dev build name no release")
        XCTAssertTrue(Sandbox.older("0.26.9", than: Sandbox.upkeepSince))
        XCTAssertFalse(Sandbox.older("0.27.0", than: Sandbox.upkeepSince))
    }

    func testClonedProjectByRemoteThenFolder() {
        let list = [
            Project(path: "/home/u/dray/other", name: "other", lastSelected: "", remote: "github.com/acme/other"),
            Project(path: "/home/u/dray/App", name: "App", lastSelected: "", remote: "github.com/Acme/App"),
        ]
        XCTAssertEqual(Sandbox.cloned(list, "acme/app")?.path, "/home/u/dray/App")
        let bare = [Project(path: "/home/u/dray/app/", name: "app", lastSelected: "")]
        XCTAssertEqual(Sandbox.cloned(bare, "acme/app")?.path, "/home/u/dray/app/")
        XCTAssertNil(Sandbox.cloned(bare, "acme/web"))
    }

    func testDecodesBasesAndSizesLeniently() throws {
        let bases = try JSONDecoder().decode([BoatBase].self, from: Data("""
        [{"repo":"acme/app","status":"ready","snapshot":"snap_1","setup":{"runtime":"node"},"steps":[],"failedApps":[{"path":"apps/ios","error":"x"}],"auto":null},
         {"repo":"acme/web","status":"building","job":"build","snapshot":"snap_0"},
         {"repo":"acme/new","status":"setup"}]
        """.utf8))
        XCTAssertEqual(bases.map(\.status), ["ready", "building", "setup"])
        XCTAssertEqual(bases[0].failedApps?.first?.path, "apps/ios")
        XCTAssertEqual(bases.map { $0.ready && !$0.building }, [true, false, false])
        let sizes = try JSONDecoder().decode(BoatSizes.self, from: Data("""
        {"sizes":[{"id":"small","name":"Small","vcpu":2,"memoryGb":4}],"picked":"small"}
        """.utf8))
        XCTAssertEqual(sizes.sizes.first?.label, "2 CPU · 4 GB")
    }

    func testSetupKeepsSavedAndFillsTheRestFromTheCheckout() {
        let saved = BaseSetup(runtime: "node 22", apps: [BaseApp(name: "web", path: "apps/web", enabled: true, build: "pnpm build", test: "")],
                              env: ["TOKEN"])
        let found = DetectedSetup(runtime: "node 20", install: "pnpm install",
                                  apps: [.init(name: "web", path: "apps/web", build: "x", test: "pnpm test"),
                                         .init(name: "api", path: "apps/api", build: "cargo build")],
                                  env: ["TOKEN", "DB_URL"])
        let (setup, marks) = Sandbox.withDetected(saved, found)
        XCTAssertEqual(setup.runtime, "node 22")
        XCTAssertEqual(setup.install, "pnpm install")
        XCTAssertEqual(setup.apps.map(\.build), ["pnpm build", "cargo build"])
        XCTAssertEqual(setup.apps.map(\.test), ["pnpm test", ""])
        XCTAssertEqual(setup.env, [EnvEdit(name: "TOKEN", value: nil), EnvEdit(name: "DB_URL", value: "")])
        XCTAssertEqual(marks, ["install", "apps/web:test", "apps/api:build"])
    }

    func testDotenvLaterLineWinsAndQuotesGo() {
        XCTAssertEqual(Sandbox.parseDotenv("# x\nexport A=1\nB = \"two words\"\n1BAD=x\nC=3 # note\nA='3'\n"),
                       [EnvEdit(name: "A", value: "3"), EnvEdit(name: "B", value: "two words"), EnvEdit(name: "C", value: "3")])
    }

    func testAutoRebuildMovesItsDayAcrossMidnight() {
        let kolkata = TimeZone(identifier: "Asia/Kolkata")!
        let today = ISO8601DateFormatter().date(from: "2026-12-09T06:00:00Z")!
        // Monday 03:00 in India is Sunday 21:30 UTC.
        let utc = Sandbox.toUtc(AutoRebuild(every: "weekly", day: 0, minute: 180), zone: kolkata, today: today)
        XCTAssertEqual(utc, AutoRebuild(every: "weekly", day: 6, minute: 21 * 60 + 30))
        XCTAssertEqual(Sandbox.toLocal(utc, zone: kolkata, today: today), AutoRebuild(every: "weekly", day: 0, minute: 180))
        XCTAssertEqual(Sandbox.autoLabel(AutoRebuild(every: "weekly", day: 0, minute: 180)), "Mon 03:00")
    }

    func testBasesListEachRepoOnceByName() {
        let bases = [BoatBase(repo: "acme/app"), BoatBase(repo: "acme/other")]
        XCTAssertEqual(Sandbox.repos(["github.com/Acme/App", nil, "github.com/acme/web"], bases), ["Acme/App", "acme/other", "acme/web"])
    }

    func testBasesWantGithubAndOneAgent() {
        XCTAssertFalse(Sandbox.basesReady(nil))
        XCTAssertFalse(Sandbox.basesReady(SignIns(github: SignedIn(who: "me"))))
        XCTAssertFalse(Sandbox.basesReady(SignIns(claude: SignedIn())))
        XCTAssertTrue(Sandbox.basesReady(SignIns(github: SignedIn(who: "me"), pi: SignedIn())))
        XCTAssertNil(Sandbox.signedInDetail(nil))
        XCTAssertEqual(Sandbox.signedInDetail(SignedIn()), "Signed in")
        XCTAssertEqual(Sandbox.signedInDetail(SignedIn(who: "a@b.dev", plan: "promax")), "Pro Max · a@b.dev")
    }
}
