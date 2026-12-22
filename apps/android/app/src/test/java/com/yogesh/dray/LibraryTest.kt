package com.yogesh.dray

import com.yogesh.dray.model.LibraryGroup
import com.yogesh.dray.model.LibraryKind
import com.yogesh.dray.model.groupsIn
import com.yogesh.dray.model.isMarkdown
import com.yogesh.dray.model.kindOfPath
import com.yogesh.dray.model.libraryEntries
import com.yogesh.dray.model.linkLabel
import com.yogesh.dray.model.narrow
import com.yogesh.dray.wire.Library
import com.yogesh.dray.wire.decodeOrNull
import com.yogesh.dray.wire.wireJson
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

// The desktop's library.test.ts, against the same shapes.
class LibraryTest {
    private val library = decodeOrNull<Library>(
        wireJson.parseToJsonElement(
            """
            {"docs":[
              {"path":"/b/docs/marketing/weekly.md","rel":"marketing/weekly.md","title":"Weekly review","modified":"2026-11-29T10:00:00Z"},
              {"path":"/b/docs/notes.txt","rel":"notes.txt","modified":"2026-11-28T10:00:00Z"},
              {"path":"/b/docs/old.md","rel":"old.md","modified":"2026-11-01T10:00:00Z"}
            ],
            "items":[
              {"id":"l1","kind":"link","target":"http://localhost:4401/","added":"2026-11-30T09:00:00Z"},
              {"id":"l2","kind":"file","target":"/home/u/chart.png","title":"Signups chart","added":"2026-11-27T09:00:00Z"},
              {"id":"l3","kind":"later","target":"x","added":"2026-11-20T09:00:00Z","extra":1}
            ],
            "pinned":["item:l2","doc:old.md"]}
            """,
        ),
    )!!

    @Test fun pinnedComeFirstInPinOrderThenNewest() {
        val keys = libraryEntries(library).map { it.key }
        assertEquals(listOf("item:l2", "doc:old.md", "item:l1", "doc:marketing/weekly.md", "doc:notes.txt", "item:l3"), keys)
    }

    @Test fun rowsAreNamedAndPlacedAsTheDesktopNamesThem() {
        val by = libraryEntries(library).associateBy { it.key }
        val weekly = by.getValue("doc:marketing/weekly.md")
        assertEquals("Weekly review", weekly.name)
        assertEquals("marketing", weekly.where)
        assertFalse(weekly.filed)
        assertNull(weekly.itemId)
        val old = by.getValue("doc:old.md")
        assertEquals("old", old.name)
        assertNull(old.where)
        assertTrue(old.pinned)
        val link = by.getValue("item:l1")
        assertEquals(LibraryKind.Link, link.kind)
        assertEquals("localhost:4401", link.name)
        assertEquals("l1", link.itemId)
        val chart = by.getValue("item:l2")
        assertEquals(LibraryKind.Image, chart.kind)
        assertEquals("Signups chart", chart.name)
        assertEquals("/home/u", chart.where)
        assertEquals(LibraryKind.Text, by.getValue("doc:notes.txt").kind)
        // A kind a later server files reads as a file, never a failed list.
        assertEquals(LibraryKind.File, by.getValue("item:l3").kind)
    }

    @Test fun filterAndSearchNarrowTogether() {
        val entries = libraryEntries(library)
        assertEquals(listOf(LibraryGroup.Docs, LibraryGroup.Links, LibraryGroup.Images, LibraryGroup.Files), groupsIn(entries))
        assertEquals(listOf("doc:old.md", "doc:marketing/weekly.md", "doc:notes.txt"), narrow(entries, LibraryGroup.Docs, "").map { it.key })
        assertEquals(listOf("doc:marketing/weekly.md"), narrow(entries, null, "MARKETING review").map { it.key })
        assertEquals(listOf("item:l1"), narrow(entries, LibraryGroup.Links, "4401").map { it.key })
        assertTrue(narrow(entries, LibraryGroup.Links, "weekly").isEmpty())
    }

    @Test fun kindsAndLabels() {
        assertEquals(LibraryKind.Doc, kindOfPath("a/b.PDF"))
        assertEquals(LibraryKind.Video, kindOfPath("clip.mov"))
        assertEquals(LibraryKind.File, kindOfPath("data.zip"))
        assertTrue(isMarkdown("x.markdown"))
        assertFalse(isMarkdown("x.pdf"))
        assertEquals("example.com/a", linkLabel("https://example.com/a"))
        assertEquals("example.com", linkLabel("https://example.com/"))
        assertEquals("x.dev/a", linkLabel("http://x.dev/a/"))
    }
}
