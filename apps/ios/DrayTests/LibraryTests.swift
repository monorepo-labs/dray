import XCTest
@testable import Dray

/// #1753: a bot's Library as rows, the desktop's `library.ts` rules.
final class LibraryTests: XCTestCase {
    private func library(_ json: String) throws -> Library {
        try JSONDecoder().decode(Library.self, from: Data(json.utf8))
    }

    private let sample = #"""
    {"docs":[
      {"path":"/b/docs/plan.md","rel":"plan.md","title":"Launch plan","modified":"2026-11-20T10:00:00Z"},
      {"path":"/b/docs/notes/week.txt","rel":"notes/week.txt","modified":"2026-11-28T10:00:00Z"}
    ],"items":[
      {"id":"a","kind":"link","target":"https://example.com/","added":"2026-11-25T10:00:00Z"},
      {"id":"b","kind":"file","target":"/x/shots/hero.png","title":"","added":"2026-11-29T10:00:00Z"},
      {"id":"c","kind":"file","target":"/x/build.zip","added":"2026-11-10T10:00:00Z"}
    ],"pinned":["item:c","doc:plan.md"]}
    """#

    func testPinnedFirstInPinOrderThenNewest() throws {
        let rows = libraryEntries(try library(sample))
        XCTAssertEqual(rows.map(\.key), ["item:c", "doc:plan.md", "item:b", "doc:notes/week.txt", "item:a"])
        XCTAssertEqual(rows.filter(\.pinned).count, 2)
    }

    func testNamesPlacesAndKinds() throws {
        let rows = Dictionary(uniqueKeysWithValues: libraryEntries(try library(sample)).map { ($0.key, $0) })
        XCTAssertEqual(rows["doc:plan.md"]?.name, "Launch plan")
        XCTAssertNil(rows["doc:plan.md"]?.place)
        XCTAssertEqual(rows["doc:notes/week.txt"]?.name, "week")
        XCTAssertEqual(rows["doc:notes/week.txt"]?.place, "notes")
        XCTAssertEqual(rows["doc:notes/week.txt"]?.kind, .text)
        XCTAssertEqual(rows["item:a"]?.name, "example.com")
        XCTAssertEqual(rows["item:a"]?.kind, .link)
        // An empty title falls back to the file's name, its extension dropped.
        XCTAssertEqual(rows["item:b"]?.name, "hero")
        XCTAssertEqual(rows["item:b"]?.place, "/x/shots")
        XCTAssertEqual(rows["item:b"]?.kind, .image)
        XCTAssertEqual(rows["item:c"]?.kind, .file)
        XCTAssertEqual(rows["item:c"]?.filed, true)
        XCTAssertEqual(rows["doc:plan.md"]?.filed, false)
    }

    func testFilterAndSearch() throws {
        let rows = libraryEntries(try library(sample))
        XCTAssertEqual(libraryGroups(rows), [.docs, .links, .images, .files])
        XCTAssertEqual(narrow(rows, .docs, "").map(\.key), ["doc:plan.md", "doc:notes/week.txt"])
        // Every word must appear, in the name or the place.
        XCTAssertEqual(narrow(rows, nil, "week NOTES").map(\.key), ["doc:notes/week.txt"])
        XCTAssertEqual(narrow(rows, .links, "week"), [])
    }

    func testLinkLabelAndLenientDecode() throws {
        XCTAssertEqual(linkLabel("HTTPS://a.com/b/"), "a.com/b")
        XCTAssertEqual(linkLabel("localhost:3000"), "localhost:3000")
        XCTAssertEqual(linkLabel("file:///"), "file:///")
        XCTAssertTrue(libraryEntries(try library("{}")).isEmpty)
        XCTAssertTrue(isMarkdown("/a/B.MD"))
        XCTAssertFalse(isMarkdown("/a/b.pdf"))
    }
}
