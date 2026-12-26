package com.yogesh.dray.model

import com.yogesh.dray.wire.ImageRef
import com.yogesh.dray.wire.Payload
import com.yogesh.dray.wire.Queued

// attachments.rs's rules and the desktop's `sentFiles.ts`, restated: what a file sends as, and how a sent message names one.

/** The most a server takes per file: `MAX_UPLOAD_BYTES`. */
const val MAX_UPLOAD_BYTES = 100L * 1024 * 1024

/** The most a picture may weigh and still reach the agent as one: `MAX_IMAGE_BYTES`. Over it the server sends a path. */
const val MAX_PICTURE_BYTES = 5L * 1024 * 1024

private val pictureTypes = setOf("png", "jpg", "jpeg", "gif", "webp")

/** Whether the server hands a file of this name to the agent as a picture: `IMAGE_TYPES`, by extension as it judges. */
fun sendsAsPicture(name: String): Boolean = name.substringAfterLast('.', "").lowercase() in pictureTypes

/** What went out: the words, and where each file with them landed on the server. [files] are the ones the server names by path. */
data class Outgoing(val text: String, val paths: List<String> = emptyList(), val files: List<String> = emptyList()) {
    /**
     * Whether this logged message is that send. The server writes each file into the words by its
     * path, which no other send shares, and re-files a picture under a name of its own, so
     * pictures are only counted.
     */
    fun isLogged(m: Payload.UserMessage): Boolean {
        if (m.images.size < paths.size - files.size) return false
        if (files.isEmpty()) return m.text.trim() == text
        return m.text.startsWith(text) && files.all { it in m.text }
    }

    fun isQueued(q: Queued): Boolean = q.text == text && q.attachmentPaths.toSet() == paths.toSet()
}

/** A queued message as the send it was, to find it in the log by. */
fun outgoing(q: Queued) = Outgoing(q.text, q.attachmentPaths, q.attachmentPaths.filterNot(::sendsAsPicture))

/** A run of a sent message: words, or a file it names. */
data class SentRun(val text: String, val file: Boolean)

/** `Attached file: /a/b.pdf` on a line of its own, `@"/a/b c.pdf"`, or `@/a/b.pdf`: the three ways attachments.rs names a file. */
private val named = Regex("""(?m)^Attached file: (/.+)$|(?<!\S)@"(/[^"\n]+)"|(?<!\S)@(/\S+)""")

/** Where a server keeps what was uploaded to it: `attachments::uploads_dir`. A path anywhere else was typed, and stays as written. */
private const val UPLOADS = "/attachments/uploads/"

/** A sent message's words with each uploaded file cut to `@name`, since its folder is the server's own and says nothing. */
fun sentRuns(text: String): List<SentRun> {
    val out = mutableListOf<SentRun>()
    var at = 0
    for (m in named.findAll(text)) {
        val path = m.groupValues.drop(1).first { it.isNotEmpty() }
        if (UPLOADS !in path) continue
        if (m.range.first > at) out += SentRun(text.substring(at, m.range.first), false)
        out += SentRun("@" + path.substringAfterLast('/'), true)
        at = m.range.last + 1
    }
    if (at < text.length) out += SentRun(text.substring(at), false)
    return out
}

/** A queued message's words as they will read once sent: the server names its files only as it goes out. */
fun queuedText(q: Queued): String {
    val files = q.attachmentPaths.filterNot(::sendsAsPicture).joinToString(" ") { "@\"$it\"" }
    return listOf(q.text, files).filter { it.isNotBlank() }.joinToString("\n")
}

/** Its pictures, off the copies it waits with. */
fun queuedPictures(q: Queued): List<ImageRef> = q.attachmentPaths.filter(::sendsAsPicture).map { ImageRef(path = it) }

/** "0:14", as a video tile says its length. */
fun videoLength(ms: Long): String {
    val s = ms / 1000
    return if (s >= 3600) "%d:%02d:%02d".format(s / 3600, s / 60 % 60, s % 60) else "%d:%02d".format(s / 60, s % 60)
}
