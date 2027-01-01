package com.yogesh.dray.model

import com.yogesh.dray.wire.Library
import com.yogesh.dray.wire.parseDate

// The desktop's library.ts: a bot's Library as rows, pinned first, with its filter and search.

/** What a row draws its icon for. `File` is anything else. */
enum class LibraryKind { Doc, Text, Image, Video, Link, File }

/** What the filter splits by, in the menu's order. Text files go with docs: to a reader both are something to read. */
enum class LibraryGroup(val label: String) { Docs("Docs"), Links("Links"), Images("Images"), Videos("Videos"), Files("Files") }

data class LibraryEntry(
    /** `doc:<rel>` or `item:<id>`, which is also what a pin names. */
    val key: String,
    val kind: LibraryKind,
    val name: String,
    /** A doc's folder under `docs/`, a link's address, a filed file's folder; null for a doc at the top of `docs/`. */
    val where: String?,
    /** RFC3339: a doc's last change, or when an item was filed. */
    val at: String,
    val pinned: Boolean,
    /** The URL for a link, the absolute path for anything else. */
    val target: String,
    /** Filed with `dray bot library add`, so it can be taken out again. A file in `docs/` is the bot's to delete. */
    val filed: Boolean,
) {
    val itemId: String? get() = if (filed) key.removePrefix("item:") else null
}

private val DOC = Regex("""\.(md|markdown|mdx|pdf|docx?|rtf|odt|pages)$""", RegexOption.IGNORE_CASE)
private val TEXT = Regex("""\.(txt|log|csv|tsv)$""", RegexOption.IGNORE_CASE)
private val IMAGE = Regex("""\.(png|jpe?g|gif|webp|svg|avif|heic|bmp|ico)$""", RegexOption.IGNORE_CASE)
private val VIDEO = Regex("""\.(mp4|mov|webm|mkv|m4v|avi|m4a)$""", RegexOption.IGNORE_CASE)
private val MARKDOWN = Regex("""\.(md|markdown|mdx)$""", RegexOption.IGNORE_CASE)

fun kindOfPath(path: String): LibraryKind = when {
    DOC.containsMatchIn(path) -> LibraryKind.Doc
    TEXT.containsMatchIn(path) -> LibraryKind.Text
    IMAGE.containsMatchIn(path) -> LibraryKind.Image
    VIDEO.containsMatchIn(path) -> LibraryKind.Video
    else -> LibraryKind.File
}

fun isMarkdown(path: String): Boolean = MARKDOWN.containsMatchIn(path)

fun groupOf(kind: LibraryKind): LibraryGroup = when (kind) {
    LibraryKind.Doc, LibraryKind.Text -> LibraryGroup.Docs
    LibraryKind.Link -> LibraryGroup.Links
    LibraryKind.Image -> LibraryGroup.Images
    LibraryKind.Video -> LibraryGroup.Videos
    LibraryKind.File -> LibraryGroup.Files
}

/** A link's host and path, without the scheme or a lone trailing slash. */
fun linkLabel(url: String): String =
    url.replace(Regex("^https?://", RegexOption.IGNORE_CASE), "").replace(Regex("(?<=[^/])/$"), "")

/** The extension goes, as Attachments drops it: the icon already says it. */
private fun bare(file: String): String = file.replace(Regex("(.)\\.[^.]+$"), "$1")

/** Every doc and filed item as one list: pinned first in the order they were pinned, then the rest newest first. */
fun libraryEntries(library: Library): List<LibraryEntry> {
    val pinned = library.pinned.toSet()
    val docs = library.docs.map { doc ->
        val parts = doc.rel.split("/")
        val key = "doc:${doc.rel}"
        LibraryEntry(
            key = key,
            kind = kindOfPath(doc.rel),
            name = doc.title?.ifBlank { null } ?: bare(parts.last()),
            where = if (parts.size > 1) parts.dropLast(1).joinToString("/") else null,
            at = doc.modified,
            pinned = key in pinned,
            target = doc.path,
            filed = false,
        )
    }
    val items = library.items.map { item ->
        val key = "item:${item.id}"
        val link = item.kind == "link"
        val cut = maxOf(item.target.lastIndexOf('/'), item.target.lastIndexOf('\\'))
        val dir = if (cut > 0) item.target.substring(0, cut) else ""
        LibraryEntry(
            key = key,
            kind = if (link) LibraryKind.Link else kindOfPath(item.target),
            name = item.title?.ifBlank { null } ?: if (link) linkLabel(item.target) else bare(item.target.substring(cut + 1)),
            where = if (link) linkLabel(item.target) else dir.ifEmpty { null },
            at = item.added,
            pinned = key in pinned,
            target = item.target,
            filed = true,
        )
    }
    val entries = docs + items
    val order = library.pinned.withIndex().associate { it.value to it.index }
    val top = entries.filter { it.pinned }.sortedBy { order[it.key] }
    val rest = entries.filter { !it.pinned }.sortedByDescending { parseDate(it.at) ?: 0L }
    return top + rest
}

/** The groups `entries` holds, in the filter's order. */
fun groupsIn(entries: List<LibraryEntry>): List<LibraryGroup> {
    val present = entries.map { groupOf(it.kind) }.toSet()
    return LibraryGroup.entries.filter { it in present }
}

/** `entries` under a filter (null is all) and a search, every word of which must appear in the name or the `where` line. */
fun narrow(entries: List<LibraryEntry>, filter: LibraryGroup?, query: String): List<LibraryEntry> {
    val words = query.lowercase().split(Regex("\\s+")).filter { it.isNotEmpty() }
    return entries.filter { e ->
        if (filter != null && groupOf(e.kind) != filter) return@filter false
        val hay = "${e.name} ${e.where ?: ""}".lowercase()
        words.all { it in hay }
    }
}
