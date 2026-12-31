package com.yogesh.dray

import com.yogesh.dray.model.BotFaces
import com.yogesh.dray.model.BotItem
import com.yogesh.dray.model.BotRow
import com.yogesh.dray.model.SentTo
import com.yogesh.dray.model.Unread
import com.yogesh.dray.model.botItems
import com.yogesh.dray.model.AskingBot
import com.yogesh.dray.model.botShots
import com.yogesh.dray.model.botRows
import com.yogesh.dray.model.chatTime
import com.yogesh.dray.model.currentTool
import com.yogesh.dray.model.inReviewTurn
import com.yogesh.dray.model.lessonKind
import com.yogesh.dray.model.previewLine
import com.yogesh.dray.model.runKind
import com.yogesh.dray.model.prStatus
import com.yogesh.dray.model.sentMessages
import com.yogesh.dray.model.unquoted
import com.yogesh.dray.model.unreadStart
import com.yogesh.dray.store.orderBots
import com.yogesh.dray.wire.AgentEvent
import com.yogesh.dray.wire.Bot
import com.yogesh.dray.wire.ImageRef
import com.yogesh.dray.wire.BotAvatar
import com.yogesh.dray.wire.Lesson
import com.yogesh.dray.wire.PrMark
import com.yogesh.dray.wire.arr
import com.yogesh.dray.wire.double
import com.yogesh.dray.wire.get
import com.yogesh.dray.wire.str
import com.yogesh.dray.wire.decodeList
import com.yogesh.dray.wire.wireJson
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlinx.serialization.decodeFromString
import java.time.LocalDateTime
import java.time.ZoneOffset

class BotTest {
    private fun ev(id: String, payload: String) =
        AgentEvent.decode(wireJson.parseToJsonElement("""{"id":"$id","sessionId":"s","ts":"2026-11-21T10:00:00Z","subagent":null,"payload":$payload}"""))!!

    private fun q(s: String) = kotlinx.serialization.json.JsonPrimitive(s).toString()

    private fun user(id: String, text: String, kickoff: Boolean = false) =
        ev(id, """{"type":"user_message","text":${q(text)},"kickoff":$kickoff}""")

    private fun said(id: String, text: String) = ev(id, """{"type":"assistant_text","text":"$text"}""")

    private fun bash(id: String, call: String, cmd: String) =
        ev(id, """{"type":"tool_call_started","callId":"$call","name":"Bash","toolType":"command","input":{"command":${q(cmd)}}}""")

    private fun done(id: String, call: String, text: String) =
        ev(id, """{"type":"tool_call_completed","callId":"$call","result":{"text":${q(text)},"isError":false}}""")

    @Test
    fun anIssueCardKnowsWhatWasStartedFromIt() {
        val card = """{"type":"issue_card","repo":"acme/app","issues":[
            {"number":1,"title":"Fix login","url":"u1","closed":false,"labels":[{"name":"bug","color":"d73a4a"}],"excerpt":"Nothing happens."},
            {"number":2,"title":"Old","url":"u2","closed":true,"labels":[],"author":{"name":"a","avatar":null}}]}"""
        val items = botItems(listOf(
            ev("c1", card),
            ev("x1", """{"type":"issue_approved","cardId":"c1","number":1}"""),
            ev("x2", """{"type":"issue_approved","cardId":"other","number":2}"""),
        ))
        val issues = items.single() as BotItem.Issues
        assertEquals("acme/app", issues.card.repo)
        assertEquals(listOf(1, 2), issues.card.issues.map { it.number })
        assertEquals("d73a4a", issues.card.issues[0].labels.single().color)
        assertTrue(issues.card.issues[1].closed)
        assertEquals(setOf(1), issues.started)
        assertEquals("s", issues.sessionId)
        assertNull(issues.card.trackerName)
    }

    @Test
    fun aPluginsCardCarriesItsTrackersName() {
        val card = botItems(listOf(ev("c1", """{"type":"issue_card","repo":"jira","trackerName":"Jira","issues":[
            {"number":1,"identifier":"jira:WEB-12","title":"Fix login","url":"u1","closed":false,"labels":[]}]}"""))).single() as BotItem.Issues
        assertEquals("Jira", card.card.trackerName)
        assertEquals("WEB-12", card.card.issues.single().name)
    }

    @Test
    fun drawsTheConversationAndNotTheWork() {
        val items = botItems(listOf(
            user("u1", "Kick off", kickoff = true),
            user("u2", "Fix the login"),
            said("a1", "On it."),
            bash("t1", "c1", "ls -la"),
            done("t2", "c1", "file"),
            ev("r1", """{"type":"reaction","messageId":"u2","emoji":"👀"}"""),
            ev("r2", """{"type":"reaction","messageId":"u2","emoji":"✅"}"""),
        ))
        assertEquals(listOf("u2", "a1"), items.map { it.id })
        assertEquals("✅", (items[0] as BotItem.User).reaction)
    }

    @Test
    fun theReadersReactionSitsOnTheReplyAndItsNoteDrawsNothing() {
        val items = botItems(listOf(
            user("u1", "Fix the login"),
            said("a1", "Fixed."),
            ev("r1", """{"type":"reaction","messageId":"a1","emoji":"👍","byUser":true}"""),
            ev("r2", """{"type":"reaction","messageId":"a1","emoji":"❤️","byUser":true}"""),
            user("u2", "The user reacted ❤️ (love) to your message", kickoff = true),
            said("a2", "Glad it works!"),
        ))
        assertEquals(listOf("u1", "a1", "a2"), items.map { it.id })
        assertNull((items[0] as BotItem.User).reaction)
        assertEquals("❤️", (items[1] as BotItem.Assistant).reaction)
        assertEquals("s", (items[1] as BotItem.Assistant).sessionId)
    }

    @Test
    fun theReplyPassedBackToABotThatAskedSaysSo() {
        val chat = "01a2bb00-0000-7000-8000-00000000c4a7"
        fun asked(id: String, botId: String, title: String, ask: Boolean = true) = ev(id,
            """{"type":"user_message","text":"status?","from":{"sessionId":"$chat","title":"$title","botId":"$botId","ask":$ask}}""")
        fun end(id: String) = ev(id, """{"type":"turn_completed","status":"success"}""")
        val keeper = "01a1c02b-16de-76cb-a29f-11a928a113f8"
        val items = botItems(listOf(
            asked("q1", "b1", "Ops"), said("a1", "Looking"), said("a2", "All green"), end("t1"),
            user("u1", "and you?"), said("a3", "Fine"), end("t2"),
            // A plain message from a bot asks nothing back.
            asked("q2", "b1", "Ops", ask = false), said("a4", "Noted"), end("t3"),
            // Answered by hand with `bot send`: nothing is passed back.
            asked("q3", keeper, "Keeper"), bash("c", "c1", "dray bot send Keeper \"done\""),
            done("d", "c1", "Sent to bot \"Keeper\" ($keeper)."), said("a5", "Told Keeper"), end("t4"),
            // Or into the asker's chat by its id, which the server counts the same.
            asked("q4", "b1", "Ops"), bash("c2", "c2", "dray session send ${chat.take(8)} \"green\""),
            done("d2", "c2", "sent"), said("a6", "Told Ops"), end("t5"),
        ))
        val replied = items.filterIsInstance<BotItem.Assistant>().associate { it.id to it.repliedTo.map { b -> b.title } }
        assertEquals(mapOf("a1" to listOf(), "a2" to listOf("Ops"), "a3" to listOf(), "a4" to listOf(), "a5" to listOf(), "a6" to listOf()), replied)
    }

    @Test
    fun aFailedTurnDrawsItsSentenceOnce() {
        val items = botItems(listOf(
            user("u1", "Go"),
            said("a1", "Usage limit reached"),
            ev("t", """{"type":"turn_completed","status":"error","stopReason":"stop_sequence","finalText":"Usage limit reached"}"""),
        ))
        assertEquals(listOf("u1", "t"), items.map { it.id })
        assertEquals("Usage limit reached", (items[1] as BotItem.Notice).text)
    }

    @Test
    fun readsStartsAndSendsFromTheBotsCommands() {
        val id = "3f0c2a9e-1b2c-4d5e-8f90-123456789abc"
        val items = botItems(listOf(
            bash("t1", "c1", "dray session new --title x 'do it'"),
            done("t2", "c1", "$id\n"),
            bash("t3", "c2", "dray session send aaaa1111 'hi' && dray session send bbbb2222 \"yo\""),
            done("t4", "c2", "sent"),
            bash("t5", "c3", "dray bot send Ops 'ship it'"),
            done("t6", "c3", "Sent to bot \"Ops\" (9d3e5a1c-0000-4000-8000-000000000001)."),
        ))
        assertEquals(BotItem.Task("c1", id, null, "2026-11-21T10:00:00Z"), items[0])
        val rows = botRows(items)
        assertEquals(listOf("aaaa1111", "bbbb2222"), (rows[1] as BotRow.Talk).items.map { it.target })
        val sent = (rows[2] as BotRow.One).item as BotItem.BotSent
        assertEquals("Ops", sent.name)
        assertEquals("9d3e5a1c-0000-4000-8000-000000000001", sent.botId)
    }

    @Test
    fun aServerLoggedTaskWinsOverTheShellCall() {
        val id = "3f0c2a9e-1b2c-4d5e-8f90-123456789abc"
        val items = botItems(listOf(
            bash("t1", "c1", "dray session new 'do it'"),
            ev("ts", """{"type":"task_started","taskId":"$id","title":"Do it"}"""),
            done("t2", "c1", "$id\n"),
        ))
        assertEquals(listOf("ts"), items.map { it.id })
    }

    @Test
    fun aHiddenReviewDrawsNothingAndLessonsDrawEach() {
        val items = botItems(listOf(
            user("u1", "Review: The user just corrected you.", kickoff = true),
            said("a1", "Nothing to keep."),
            ev("l", """{"type":"learned","commit":"abc","files":[{"path":"AGENTS.md","kind":"instructions","change":"changed","summary":"Check"},{"path":".claude/skills/fork","kind":"skill","change":"added","summary":"Fork"}]}"""),
            ev("x", """{"type":"learned_undone","commit":"abc","path":".claude/skills/fork"}"""),
        ))
        assertEquals(listOf("l:AGENTS.md", "l:.claude/skills/fork"), items.map { it.id })
        assertFalse((items[0] as BotItem.Learned).undone)
        assertTrue((items[1] as BotItem.Learned).undone)
        assertEquals("New skill", lessonKind(Lesson("p", "skill", "added", "")))
        assertEquals("Rule", lessonKind(Lesson("p", "instructions", "changed", "")))
        assertTrue(inReviewTurn(listOf(user("u1", "Review: x", kickoff = true))))
    }

    private fun learned(id: String, vararg files: String) = ev(id, files.joinToString(",", """{"type":"learned","commit":"c","files":[""", "]}") {
        """{"path":"$it","kind":"memory","change":"added","summary":"$it"}"""
    })

    private fun started(id: String) = ev(id, """{"type":"task_started","taskId":"$id","title":"Docs"}""")

    private fun kinds(vararg events: AgentEvent) = botRows(botItems(events.toList())).map { row ->
        when (row) {
            is BotRow.One -> row.item::class.simpleName
            is BotRow.Talk -> "Talk ${row.items.size}"
            is BotRow.Lessons -> "Lessons ${row.items.size}"
            is BotRow.Started -> "Started ${row.items.size}"
            is BotRow.Routine -> "Routine ${row.items.size}"
        }
    }

    @Test
    fun foldsARunOfLessonsAndLeavesOneAlone() {
        val turnEnd = ev("t", """{"type":"turn_completed","status":"success"}""")
        assertEquals(listOf("Learned"), kinds(learned("a", "one")))
        // Over two turns, whose ends draw nothing. One file twice is two.
        assertEquals(listOf("Lessons 3"), kinds(learned("a", "one"), turnEnd, learned("b", "one", "two")))
        assertEquals(listOf("Learned", "Assistant", "Learned"), kinds(learned("a", "one"), said("s", "Noted."), learned("b", "two")))
    }

    @Test
    fun foldsARunOfStartedTasksAndLeavesOneAlone() {
        assertEquals(listOf("Task"), kinds(started("t1")))
        assertEquals(listOf("Started 3"), kinds(started("t1"), started("t2"), started("t3")))
    }

    @Test
    fun neverFoldsTwoSortsIntoOne() {
        val got = kinds(
            started("t1"), learned("l1", "one"), started("t2"), started("t3"),
            bash("b", "c", "dray session send aaaa1111 'hi'"), done("d", "c", "sent"), learned("l2", "one", "two"),
        )
        assertEquals(listOf("Task", "Learned", "Started 2", "Talk 1", "Lessons 2"), got)
    }

    @Test
    fun aRunKeepsItsIdAsItGrowsAtEitherEnd() {
        val log = listOf(started("t1"), started("t2"), started("t3"))
        fun id(log: List<AgentEvent>, held: Set<String>) = botRows(botItems(log), held).single().id
        val alone = id(log.subList(1, 2), emptySet())
        assertEquals("one landed after it", alone, id(log.subList(1, 3), setOf(alone)))
        val older = botRows(botItems(log), setOf(alone)).single()
        assertEquals("an older page landed before it", alone, older.id)
        assertEquals(listOf("t1", "t2", "t3"), (older as BotRow.Started).items.map { it.id })
    }

    private fun outcome(id: String, routine: String, outcome: String, minutes: Int? = null) =
        ev(id, """{"type":"routine_outcome","routineId":"$routine","name":"Morning scan","outcome":"$outcome"${minutes?.let { ""","minutes":$it""" }.orEmpty()}}""")

    @Test
    fun saysWhatBecameOfARoutineThatDidNotGetThrough() {
        val items = botItems(listOf(
            outcome("1", "a", "missed"),
            outcome("2", "a", "timed_out", 30),
            outcome("3", "a", "failed"),
            outcome("4", "a", "timed_out"),
            // One a later server adds, and one whose shape moved.
            outcome("5", "a", "skipped"),
            ev("6", """{"type":"routine_outcome","routineId":"a","outcome":"missed"}"""),
        )).map { it as BotItem.Routine }
        assertEquals(
            listOf("Missed Morning scan", "Stopped Morning scan after 30m", "Morning scan failed", "Stopped Morning scan"),
            items.map { listOfNotNull(it.fate.before, it.name, it.fate.after).joinToString(" ") },
        )
        assertEquals(setOf("a"), items.map { it.routineId }.toSet())
    }

    @Test
    fun countsTheSameOutcomeOfARoutineUntilAnythingElseIsWritten() {
        assertEquals(listOf("Routine 1"), kinds(outcome("1", "a", "missed")))
        assertEquals(listOf("Routine 3"), kinds(outcome("1", "a", "missed"), outcome("2", "a", "missed"), outcome("3", "a", "missed")))
        assertEquals("another routine", listOf("Routine 1", "Routine 1", "Routine 1"), kinds(outcome("1", "a", "missed"), outcome("2", "b", "missed"), outcome("3", "a", "missed")))
        assertEquals("another outcome", listOf("Routine 1", "Routine 2"), kinds(outcome("1", "a", "failed"), outcome("2", "a", "missed"), outcome("3", "a", "missed")))
        assertEquals("a message between", listOf("Routine 1", "User", "Routine 1"), kinds(outcome("1", "a", "failed"), user("u", "hi"), outcome("2", "a", "failed")))
        assertEquals("one this build doesn't know between", listOf("Routine 2"), kinds(outcome("1", "a", "failed"), outcome("2", "a", "skipped"), outcome("3", "a", "failed")))
    }

    @Test
    fun namesARunOfLessonsByTheKindTheyAllAre() {
        fun of(vararg l: Pair<String, String>) = runKind(l.map { (kind, change) -> Lesson("p", kind, change, "") })
        assertEquals("Memory", of("memory" to "added", "memory" to "removed", "memory" to "changed"))
        assertEquals("Rule", of("instructions" to "changed", "instructions" to "changed"))
        assertEquals("Skill", of("skill" to "added", "skill" to "added"))
        assertEquals("Lesson", of("later" to "added", "newer" to "changed"))
        assertEquals("Learned", of("memory" to "added", "instructions" to "changed"))
    }

    /** A subagent's hand-back opens a turn with no prompt logged, after the review's turn closed (#2239). */
    @Test
    fun aHandBackAfterAReviewDraws() {
        fun closed(id: String) = ev(id, """{"type":"turn_completed","status":"success"}""")
        val events = listOf(
            user("u1", "Launch it"),
            said("a1", "Started it."),
            closed("t1"),
            user("u2", "Review: Your task failed.", kickoff = true),
            said("a2", "Nothing to keep."),
            closed("t2"),
            said("a3", "Subagent says: 42"),
        )
        assertEquals(listOf("u1", "a1", "a3"), botItems(events).map { it.id })
        assertFalse(inReviewTurn(events))
    }

    @Test
    fun readsSendsOutOfEachShellQuoting() {
        assertEquals(listOf(SentTo("abc12345", false)), sentMessages("dray send abc12345 'it'\\''s done'", unquoted("dray send abc12345 'it'\\''s done'")))
        fun sends(cmd: String) = sentMessages(cmd, unquoted(cmd)).map { it.target }
        assertEquals(listOf("abc12345"), sends("dray session send abc12345 \"$(cat <<'EOF'\nline one\nEOF\n)\""))
        assertEquals(emptyList<String>(), sends("dray session ls"))
        assertEquals(listOf("Release Ops", "Research"), sends("dray bot send \"Release Ops\" \"ship it\" && dray bot send Research 'look'"))
        assertEquals(emptyList<String>(), sends("dray bot send Ops"))
        assertEquals(listOf("Ops", "Keeper"), sends("dray bot send Ops 'Reply with dray bot send Research \"done\"' && dray bot send Keeper hi"))
        assertEquals(emptyList<String>(), sends("for id in aaa bbb; do dray session send \"\$id\" \"hello\"; done"))
        assertEquals(listOf("aaaa1111", "cccc3333"), sends("dray session send aaaa1111 \"$(cat <<'EOF'\nthen run dray session send bbbb2222 \"x\"\nEOF\n)\" && dray session send cccc3333 ok"))
        assertEquals(listOf("aaaa1111", "cccc3333"), sends("cat <<'EOF' >/tmp/brief; dray session send aaaa1111 hi\nsay dray session send bbbb2222 no\nEOF\ndray session send cccc3333 ok"))
        assertEquals(listOf("aaaa1111"), sends("cat <<< \"hello\"\ndray session send aaaa1111 hi"))
        assertEquals(listOf("cccc3333"), sends("cat <<END-TEXT\ndray session send bbbb2222 no\nEND-TEXT\ndray session send cccc3333 ok"))
        assertEquals(emptyList<String>(), sends("printf '' <<EOF\ndray session send aaaa1111 \"example only\""))
        assertEquals(listOf("aaaa1111", "bbbb2222"), sends("dray send aaaa1111 \"Explain <<EOF\nsyntax\"; dray send bbbb2222 hi\ncat <<EOF\nbody\nEOF"))
    }

    @Test
    fun readsASendPastItsOptionsWhereverTheySit() {
        fun sends(cmd: String) = sentMessages(cmd, unquoted(cmd))
        val task = listOf(SentTo("abc12345", false))
        // A task on another machine is reached with `--machine`, before or after the target.
        assertEquals(task, sends("dray session send --machine vps abc12345 \"hi there\""))
        assertEquals(task, sends("dray session send --machine=vps abc12345 \"hi there\""))
        assertEquals(task, sends("dray session send abc12345 --machine vps \"hi there\""))
        assertEquals(task, sends("dray session send abc12345 \"hi there\" --machine vps"))
        assertEquals(task, sends("dray --machine vps session send abc12345 \"hi there\""))
        assertEquals(task, sends("dray session --machine=vps send abc12345 \"hi there\""))
        assertEquals(task, sends("dray --machine \"my vps\" send abc12345 \"hi there\""))
        assertEquals(task, sends("dray session send --machine=\"my vps\" abc12345 \"hi there\""))
        assertEquals(task, sends("dray session send --machine vps \\\n  abc12345 \"hi there\""))
        assertEquals(task, sends("dray session send -- abc12345 \"hi there\""))
        assertEquals(task, sends("dray session send abc12345 -- --ask"))
        val bot = listOf(SentTo("Ops", true))
        assertEquals(bot, sends("dray bot send --ask Ops \"is CI green?\""))
        assertEquals(bot, sends("dray bot send Ops --ask \"is CI green?\""))
        assertEquals(bot, sends("dray bot send --machine vps --ask Ops \"is CI green?\""))
        assertEquals(bot, sends("dray --machine vps bot send Ops --ask \"is CI green?\""))
        // The flag's value is no target, and `--help` sends nothing.
        assertEquals(emptyList<SentTo>(), sends("dray session send --machine vps"))
        assertEquals(emptyList<SentTo>(), sends("dray session send --machine abc12345 \"hi\""))
        assertEquals(emptyList<SentTo>(), sends("dray session send --help abc12345 \"hi\""))
        // A command ends at its line, so the next one is no message.
        assertEquals(emptyList<SentTo>(), sends("dray session send abc12345\nls"))
        assertEquals(
            listOf(SentTo("abc12345", false), SentTo("bbbb2222", false)),
            sends("dray session send --machine vps abc12345 hi; dray session send --machine vps bbbb2222 yo"),
        )
    }

    @Test
    fun drawsASendToATaskOnAnotherMachine() {
        val id = "01a1d052-e620-74d4-8ef2-aa9965929e13"
        val items = botItems(listOf(bash("t", "c", "dray session send --machine vps $id \"ship it\""), done("d", "c", "Delivered.")))
        assertEquals(listOf(id), items.filterIsInstance<BotItem.Sent>().map { it.target })
    }

    @Test
    fun theNewDividerWaitsForTheReadersLastMessage() {
        val items = listOf(
            BotItem.User("u", "hi", emptyList(), null, null),
            BotItem.Assistant("a1", "one", null),
            BotItem.Assistant("a2", "two", null),
        )
        assertEquals(Unread("a1"), unreadStart(items, "a2", complete = false))
        assertNull(unreadStart(items.drop(1), "a2", complete = false))
        assertEquals(Unread("a1"), unreadStart(items.drop(1), "a2", complete = true))
        assertEquals(Unread(null), unreadStart(items.take(1), "u", complete = false))
    }

    @Test
    fun theOrbLineNamesTheOpenCall() {
        val events = listOf(user("u", "go"), bash("t1", "c1", "dray session new 'x'"))
        assertTrue(currentTool(events)!!.contains("dray session new"))
        assertNull(currentTool(events + done("t2", "c1", "ok") + ev("e", """{"type":"turn_completed","status":"success"}""")))
    }

    @Test
    fun previewIsOnePlainLine() {
        assertEquals("Done. See the PR and ship.", previewLine("## Done.\n\nSee **the** [PR](http://x)\n```\ncode\n```\nand `ship`."))
    }

    @Test
    fun statusReadsChecksBeforeTheMergeState() {
        val pr = PrMark(1, "b", state = "OPEN", mergeable = "MERGEABLE", mergeStateStatus = "BLOCKED")
        assertEquals("blocked", prStatus(pr))
        assertEquals("checksFailing", prStatus(pr.copy(checksState = "FAILING")))
        assertEquals("ready", prStatus(pr.copy(mergeStateStatus = "CLEAN")))
        assertEquals("conflict", prStatus(pr.copy(mergeable = "CONFLICTING", checksState = "FAILING")))
        assertEquals("merged", prStatus(pr.copy(state = "MERGED")))
    }

    @Test
    fun chatTimeSaysTodayYesterdayAndTheDay() {
        val zone = ZoneOffset.UTC
        val now = LocalDateTime.of(2026, 11, 21, 12, 0).toInstant(zone).toEpochMilli()
        fun at(d: Int, h: Int) = LocalDateTime.of(2026, 11, d, h, 5).toInstant(zone).toEpochMilli()
        assertEquals("Today 09:05", chatTime(at(21, 9), now, zone))
        assertEquals("Yesterday 18:05", chatTime(at(20, 18), now, zone))
        assertTrue(chatTime(at(10, 18), now, zone).endsWith("18:05"))
    }

    @Test
    fun drawsEveryShapeItOffers() {
        for (shape in BotFaces.shapes) {
            assertTrue(shape, BotFaces.paths[shape]!!.startsWith("M"))
            assertTrue(shape, BotFaces.eyes[shape]!!.height > 0)
        }
    }

    @Test
    fun drawsARetiredShapeAsItsHeirAndAnUnknownOneAsRound() {
        assertEquals("round", BotFaces.shapeOf(BotAvatar("organic", 25.0)))
        assertEquals("nub", BotFaces.shapeOf(BotAvatar("sun", 25.0)))
        assertEquals("round", BotFaces.shapeOf(BotAvatar("droplet", 25.0)))
        assertEquals("ghost", BotFaces.shapeOf(BotAvatar("ghost", 25.0)))
    }

    @Test
    fun readsAFaceSavedBeforeColourNamesOffItsHue() {
        assertEquals("teal", BotFaces.colourOf(BotAvatar("round", 185.0))?.name)
        assertEquals("orange", BotFaces.colourOf(BotAvatar("round", 50.0))?.name)
        assertEquals("blue", BotFaces.colourOf(BotAvatar("round", 250.0))?.name)
        // A name wins over its hue.
        assertEquals("yellow", BotFaces.colourOf(BotAvatar("round", 80.0, "yellow"))?.name)
        assertEquals("grey", BotFaces.colourOf(BotAvatar("round", 250.0, "grey"))?.name)
        // A bare hue names none, and paints near the palette's lightness: oklch(0.68 0.15 200).
        assertNull(BotFaces.colourOf(BotAvatar("round", 200.0)))
        assertEquals(0xFF00B2BDL, BotFaces.bodyColour(BotAvatar("round", 200.0)))
    }

    @Test
    fun writesTheHueAnOlderBuildDrawsBesideAPickedName() {
        val yellow = BotFaces.colours.first { it.name == "yellow" }
        assertEquals(BotAvatar("round", 80.0, "yellow"), BotFaces.withColour(BotAvatar("round", 25.0), yellow))
        assertEquals(BotAvatar("round", 250.0, "white"), BotFaces.defaultAvatar)
        // Sent with the colour beside the hue, read back with it.
        assertEquals(BotAvatar("nub", 80.0, "yellow"), wireJson.decodeFromString<BotAvatar>("""{"shape":"nub","hue":80,"colour":"yellow"}"""))
        assertEquals(BotAvatar("nub", 80.0), wireJson.decodeFromString<BotAvatar>("""{"shape":"nub","hue":80}"""))
    }

    /** The desktop's `seededAvatar` and `hashSeed`, run in node for these seeds. */
    @Test
    fun seedsTheDesktopsFaces() {
        val want = mapOf(
            "abc" to Triple("capsule", "purple", 1354L), "new-bot" to Triple("cloud", "purple", 3682L),
            "3f0c2a9e" to Triple("hexagon", "purple", 3577L), "01a1d000-0000-7000-8000-000000000007" to Triple("cloud", "amber", 381L),
            "Developer" to Triple("triangle", "yellow", 1954L), "🤖x" to Triple("clover", "red", 1218L),
        )
        for ((seed, w) in want) {
            val face = BotFaces.seededAvatar(seed)
            assertEquals(seed, w.first to w.second, face.shape to face.colour)
            assertEquals(seed, BotFaces.colourOf(face)!!.hue, face.hue, 0.0)
            assertEquals(seed, w.third, BotFaces.hashSeed(seed) % 5000)
        }
        val colours = (0 until 9).map { BotFaces.seededAvatar("01a1d000-0000-7000-8000-00000000000$it").colour }.toSet()
        assertTrue(colours.size > 3)
    }

    @Test
    fun facesShowTheBotsState() {
        assertEquals(BotFaces.Look(BotFaces.State.Working), BotFaces.faceOf(busy = true, asking = true, unread = true))
        assertEquals(BotFaces.Look(BotFaces.State.Alive, 0.5), BotFaces.faceOf(asking = true, unread = true))
        assertEquals(BotFaces.Look(BotFaces.State.Alive, 0.0), BotFaces.faceOf(unread = true))
        assertEquals(BotFaces.Look(BotFaces.State.Idle), BotFaces.faceOf())
    }

    /** `paceVars`: chillest is half speed, urgent double; working the reference's speed at half reach; rows 0.4 of it. */
    @Test
    fun paceTimesTheMotion() {
        assertEquals(BotFaces.Motion(10.0, 4.0, 1.045f, -3.6f, 2.4f), BotFaces.motion(false, 0.0))
        assertEquals(BotFaces.Motion(5.0, 2.0, 1.075f, -6f, 4f), BotFaces.motion(false, 0.5))
        assertEquals(BotFaces.Motion(2.5, 1.0, 1.105f, -8.4f, 5.6f), BotFaces.motion(false, 1.0))
        val working = BotFaces.motion(false, null)
        assertEquals(5.0 to 2.0, working.cycle to working.blink)
        assertEquals(-3f, working.left, 1e-5f)
        assertEquals(-1.2f, BotFaces.motion(true, null).left, 1e-5f)
    }

    /** CSS `color-mix(in oklab, …)` as Chromium resolves it for the gradient's stops. */
    @Test
    fun glossMixesInOklab() {
        val blue = BotAvatar("round", 250.0, "blue")
        assertEquals(listOf(0xFF80AFFBL, 0xFF3E82F4L, 0xFF2A5CAFL), BotFaces.glossStops(blue))
        assertEquals(0xFFA6C7FEL, BotFaces.rimColour(blue))
        assertEquals(listOf(0xFFFFFFFFL, 0xFFD4D7E7L, 0xFF8589A8L), BotFaces.glossStops(BotAvatar("round", 250.0, "white")))
        assertEquals(0xFF1D2440L, BotFaces.eyeInk(BotFaces.Finish.Gradient))
        assertEquals(0xFF202020L, BotFaces.eyeInk(BotFaces.Finish.Flat))
    }

    @Test
    fun botsFollowTheirOrderAndUnplacedOnesKeepTheListedOrder() {
        fun list(json: String) = decodeList<Bot>(wireJson.parseToJsonElement(json))
        val mac = list("""[{"id":"a","name":"A","path":"/a"},{"id":"b","name":"B","path":"/b","order":2},{"id":"c","name":"C","path":"/c","order":null}]""")
        val box = list("""[{"id":"d","name":"D","path":"/d","order":0},{"id":"e","name":"E","path":"/e"}]""")
        assertEquals(listOf(null, 2L, null), mac.map { it.order })
        val all = orderBots(mac.map { "mac" to it } + box.map { "box" to it })
        assertEquals(listOf("d", "b", "a", "c", "e"), all.map { it.second.id })

        val old = orderBots(list("""[{"id":"x","name":"X","path":"/x"},{"id":"y","name":"Y","path":"/y"}]""").map { "old" to it })
        assertEquals(listOf("x", "y"), old.map { it.second.id })
    }

    @Test
    fun aRepliesPicturesPageTogetherOnTheTappedOne() {
        val reply = "First\n\n![a](https://x.test/a.png)\n\nThen /tmp/b.png and /tmp/c.png\n\n![d](https://x.test/d.png)"
        val items = listOf(
            BotItem.User("u", "look", listOf(ImageRef(path = "/att/mine.png")), null, null),
            BotItem.Assistant("r", reply, null),
            BotItem.Assistant("lone", "Just /tmp/solo.png", null),
        )
        val shots = botShots(items, ImageRef(path = "/tmp/c.png"))!!
        assertEquals(
            listOf(ImageRef(url = "https://x.test/a.png"), ImageRef(url = "https://x.test/d.png"), ImageRef(path = "/tmp/b.png"), ImageRef(path = "/tmp/c.png")),
            shots.map { it.ref },
        )
        assertEquals(listOf(ImageRef(path = "/tmp/solo.png")), botShots(items, ImageRef(path = "/tmp/solo.png"))!!.map { it.ref })
        // The reader's own pictures still page among themselves, and nothing else.
        assertEquals(listOf(ImageRef(path = "/att/mine.png")), botShots(items, ImageRef(path = "/att/mine.png"))!!.map { it.ref })
        assertNull(botShots(items, ImageRef(path = "/tmp/elsewhere.png")))
    }

    @Test
    fun aReplyToAnotherBotPagesNoPicturesSinceItDrawsNoBubble() {
        val items = listOf(
            BotItem.Assistant("passed", "Sent /tmp/p.png and /tmp/q.png", null, repliedTo = listOf(AskingBot("b1", "Ops"))),
            BotItem.Assistant("mine", "Here /tmp/q.png", null),
        )
        assertEquals(listOf(ImageRef(path = "/tmp/q.png")), botShots(items, ImageRef(path = "/tmp/q.png"))!!.map { it.ref })
        assertNull(botShots(items, ImageRef(path = "/tmp/p.png")))
    }
}
