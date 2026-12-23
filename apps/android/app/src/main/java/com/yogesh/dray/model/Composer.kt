package com.yogesh.dray.model

import com.yogesh.dray.wire.SlashCommand
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.time.temporal.ChronoUnit
import java.util.Locale

/**
 * Where the reply field's `/` and `@` pickers open, what they list and how a pick lands back in
 * the text: the desktop's `slash.ts` and `mention.ts`. Pure, since the caret arithmetic is what a
 * glance at the screen won't catch.
 */
object Composer {
    /** The text and where the caret sits after a pick. */
    data class Edit(val text: String, val caret: Int)

    /** The `@` token the caret sits in. `query` runs to the token's end, not the caret's. */
    data class Mention(val start: Int, val end: Int, val query: String)

    /**
     * The command name being typed, or null. Only a leading slash counts, as only that one is a
     * command to the CLI, and the caret must sit inside the first token.
     */
    fun slashQuery(text: String, caret: Int): String? {
        if (!text.startsWith("/")) return null
        val end = text.indexOfFirst { it.isWhitespace() }.let { if (it == -1) text.length else it }
        if (caret < 1 || caret > end) return null
        return text.substring(1, end)
    }

    /** Commands matching `query`, best first; an empty query keeps the CLI's own order. */
    fun filterCommands(commands: List<SlashCommand>, query: String): List<SlashCommand> {
        val q = query.lowercase()
        return commands.mapNotNull { c -> score(c, q)?.let { c to it } }.sortedBy { it.second }.map { it.first }
    }

    private fun score(c: SlashCommand, q: String): Int? {
        val name = c.name.lowercase()
        return when {
            name.startsWith(q) -> 0
            c.aliases.any { it.lowercase().startsWith(q) } -> 1
            // `railway:deploy` is found by "deploy" ahead of anything that only mentions it.
            name.substringAfter(':').startsWith(q) -> 2
            q in name -> 3
            q in c.description.lowercase() -> 4
            else -> null
        }
    }

    /** Puts `name` in place of the command being typed, keeping any arguments, the caret past one space. */
    fun applyCommand(text: String, name: String): Edit {
        val space = text.indexOfFirst { it.isWhitespace() }
        val args = if (space == -1) "" else text.substring(space)
        val head = "/$name"
        return Edit(head + args.ifEmpty { " " }, head.length + 1)
    }

    /** The mention being typed, or null. An `@` must open its word, which is what rules out an email. */
    fun mention(text: String, caret: Int): Mention? {
        if (caret < 1 || caret > text.length) return null
        var start = caret
        while (start > 0 && !text[start - 1].isWhitespace()) start--
        // A caret just past a space has no token under it; the walk stopped on the caret itself.
        if (start == text.length || text[start] != '@') return null
        var end = caret
        while (end < text.length && !text[end].isWhitespace()) end++
        return Mention(start, end, text.substring(start + 1, end))
    }

    /** `path` as a mention, quoted where a bare one would stop short of its end: `mentionOf` in the desktop's `mention.ts`. */
    private fun mentionOf(path: String): String {
        val bare = path.none { it.isWhitespace() } && !path.startsWith('"') && path.last().let { it in 'a'..'z' || it in 'A'..'Z' || it in '0'..'9' || it == '_' || it == '/' }
        return if (bare) "@$path" else "@\"" + path.replace("\"", "\\\"") + "\""
    }

    /** Puts `@path` in place of the mention, always one space after it: two run together parse as one. */
    fun applyMention(text: String, span: Mention, path: String): Edit {
        val head = text.substring(0, span.start) + mentionOf(path)
        val tail = text.substring(span.end)
        return Edit(head + if (tail.startsWith(" ")) tail else " $tail", head.length + 1)
    }

    /**
     * When the auto-continue goes out, as the desktop's `resetTime` says it: the time today,
     * "tomorrow" past midnight, else with its date.
     */
    fun resetTime(at: Long, now: Long = System.currentTimeMillis(), zone: ZoneId = ZoneId.systemDefault(), locale: Locale = Locale.getDefault()): String {
        val then = Instant.ofEpochMilli(at).atZone(zone)
        val time = then.format(DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT).withLocale(locale))
        // Not `LocalDate.ofInstant`: Android has it only from API 34, and minSdk is 26.
        val days = ChronoUnit.DAYS.between(Instant.ofEpochMilli(now).atZone(zone).toLocalDate(), then.toLocalDate())
        return when {
            days <= 0 -> time
            days == 1L -> "$time tomorrow"
            else -> "$time on ${then.format(DateTimeFormatter.ofPattern("MMM d", locale))}"
        }
    }
}
