package com.yogesh.dray

import com.yogesh.dray.model.Composer
import com.yogesh.dray.wire.SlashCommand
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import java.time.ZoneId
import java.time.ZonedDateTime
import java.util.Locale

/** The desktop's `slash.test.ts` and `mention.test.ts`, on the ported rules. */
class ComposerTest {
    @Test fun slashOpensOnlyOnALeadingSlashWithTheCaretInTheName() {
        assertEquals("", Composer.slashQuery("/", 1))
        assertEquals("rev", Composer.slashQuery("/rev", 4))
        assertEquals("review", Composer.slashQuery("/review some args", 3))
        assertNull(Composer.slashQuery("/review some args", 10))
        assertNull(Composer.slashQuery("see /usr/bin", 6))
        assertNull(Composer.slashQuery("/x", 0))
    }

    @Test fun commandsRankAPrefixAheadOfADescription() {
        val cmds = listOf(
            SlashCommand("compact", "Shrink the context"),
            SlashCommand("railway:deploy", "Ship it"),
            SlashCommand("review", "Review a pull request to deploy"),
            SlashCommand("model", "Switch model", aliases = listOf("m")),
        )
        assertEquals(cmds, Composer.filterCommands(cmds, ""))
        assertEquals(listOf("railway:deploy", "review"), Composer.filterCommands(cmds, "dep").map { it.name })
        assertEquals(listOf("model", "compact"), Composer.filterCommands(cmds, "m").map { it.name })
        assertEquals(emptyList<String>(), Composer.filterCommands(cmds, "zzz").map { it.name })
    }

    @Test fun aPickedCommandKeepsItsArguments() {
        assertEquals(Composer.Edit("/review ", 8), Composer.applyCommand("/rev", "review"))
        assertEquals(Composer.Edit("/review 12", 8), Composer.applyCommand("/re 12", "review"))
    }

    @Test fun mentionsOpenOnAWordStartingWithAt() {
        assertEquals(Composer.Mention(0, 1, ""), Composer.mention("@", 1))
        assertEquals(Composer.Mention(4, 11, "src/ap"), Composer.mention("fix @src/ap now", 7))
        assertEquals("src/app.ts", Composer.mention("fix @src/app.ts now", 8)?.query)
        assertNull(Composer.mention("me@example.com", 5))
        assertNull(Composer.mention("fix @a now", 9))
        // Where a picked command leaves the caret.
        assertNull(Composer.mention("/compact ", 9))
        assertNull(Composer.mention("a b", 2))
    }

    @Test fun aPickedFileLeavesOneSpaceAfterIt() {
        val text = "fix @ap"
        assertEquals(Composer.Edit("fix @src/app.ts ", 16), Composer.applyMention(text, Composer.mention(text, 7)!!, "src/app.ts"))
        val mid = "fix @ap now"
        assertEquals(Composer.Edit("fix @src/app.ts now", 16), Composer.applyMention(mid, Composer.mention(mid, 7)!!, "src/app.ts"))
    }

    @Test fun aPickedFileWithASpaceIsQuoted() {
        fun picked(path: String) = Composer.applyMention("@a", Composer.mention("@a", 2)!!, path).text
        assertEquals("@\"docs/my file.md\" ", picked("docs/my file.md"))
        assertEquals("@\"Shot 1.54\u202fPM.png\" ", picked("Shot 1.54\u202fPM.png"))
        assertEquals("@\"say \\\"hi\\\".md\" ", picked("say \"hi\".md"))
        assertEquals("@\"end)\" ", picked("end)"))
        assertEquals("@app/[id]/a@b.ts ", picked("app/[id]/a@b.ts"))
    }

    @Test fun resetTimeSaysTomorrowPastMidnight() {
        val zone = ZoneId.of("UTC")
        val now = ZonedDateTime.of(2026, 12, 3, 23, 0, 0, 0, zone).toInstant().toEpochMilli()
        fun at(d: Int, h: Int) = ZonedDateTime.of(2026, 12, d, h, 30, 0, 0, zone).toInstant().toEpochMilli()
        assertEquals("11:30 PM", Composer.resetTime(at(3, 23), now, zone, Locale.US).replace(' ', ' '))
        assertEquals("1:30 AM tomorrow", Composer.resetTime(at(4, 1), now, zone, Locale.US).replace(' ', ' '))
        assertEquals("1:30 AM on Dec 6", Composer.resetTime(at(6, 1), now, zone, Locale.US).replace(' ', ' '))
    }
}
