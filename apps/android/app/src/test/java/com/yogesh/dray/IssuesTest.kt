package com.yogesh.dray

import com.yogesh.dray.model.Issue
import com.yogesh.dray.model.IssuePage
import com.yogesh.dray.model.IssueUnavailable
import com.yogesh.dray.model.joinPages
import com.yogesh.dray.model.shortIdentifier
import com.yogesh.dray.store.IssueQuery
import com.yogesh.dray.wire.IssueCardRow
import com.yogesh.dray.wire.wireJson
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class IssuesTest {
    private fun query(repo: String) = IssueQuery("s", "github", "involved", false, repo, null, null, null, null, "")

    @Test fun noRepoAsksEveryRepo() {
        assertEquals(JsonNull, query("").json(false)["teamId"])
        assertEquals(JsonPrimitive("o/r"), query("o/r").json(false)["teamId"])
    }

    @Test fun olderServerRefusalsAreRead() {
        // As a server from before #2048 answers each: the scope it cannot spell, and a null teamId.
        val scope = IssueUnavailable.from(Exception("invalid arguments to list_issues: unknown variant `involved`, expected one of `assigned`, `created`, `all`"))
        val repo = IssueUnavailable.from(Exception("""{"kind":"other","detail":"Pick a repository"}"""))
        assertTrue(scope.olderServer)
        assertTrue(repo.olderServer)
        assertFalse(IssueUnavailable("offline").olderServer)
        assertFalse(IssueUnavailable("other", "rate limited").olderServer)
    }

    @Test fun aPluginsQueryCarriesItsProjectLabelAndType() {
        val q = IssueQuery("s", "jira", "all", false, "o/r", null, "10001", "web", "Bug", "")
        assertEquals(JsonNull, q.json(false)["teamId"])
        assertEquals(JsonPrimitive("10001"), q.json(false)["projectId"])
        assertEquals(JsonPrimitive("web"), q.json(false)["label"])
        assertEquals(JsonPrimitive("Bug"), q.json(false)["issueType"])
        assertEquals(JsonNull, q.copy(tracker = "linear").json(false)["label"])
    }

    @Test fun aPluginsIssueIsNamedByItsKey() {
        assertEquals("WEB-12", shortIdentifier("jira:WEB-12"))
        assertEquals("#12", shortIdentifier("o/r#12"))
        assertEquals("#12", shortIdentifier("localhost:8929/g/p#12"))
        assertEquals("DRA-53", shortIdentifier("DRA-53"))
        assertEquals("WEB-12", IssueCardRow(number = 1, identifier = "jira:WEB-12").name)
        assertEquals("#7", IssueCardRow(number = 7).name)
        assertEquals("Jira no longer accepts the saved sign-in.", IssueUnavailable("unauthorized").sentence("jira", "Jira"))
    }

    private fun row(n: Int, priority: String = "none", created: String = "") =
        Issue(id = "$n", identifier = "DRA-$n", priority = priority, createdAt = created)
    private fun List<Issue>.numbers() = map { it.id.toInt() }

    @Test fun aPageJoinsTheListOnce() {
        val joined = joinPages(listOf(row(1), row(2)), listOf(row(2), row(3)), "github", false)
        assertEquals(listOf(1, 2, 3), joined.numbers())
    }

    @Test fun linearsOpenPagesKeepPriorityOrder() {
        val held = listOf(row(1, "urgent"), row(2, "low"))
        val more = listOf(row(3, "high"), row(4, "low"), row(5, "someday"))
        assertEquals(listOf(1, 3, 2, 4, 5), joinPages(held, more, "linear", false).numbers())
        assertEquals(listOf(1, 2, 3, 4, 5), joinPages(held, more, "linear", true).numbers())
        assertEquals(listOf(1, 2, 3, 4, 5), joinPages(held, more, "jira", false).numbers())
    }

    @Test fun gitlabsPagesAreNewestFirstAcrossHosts() {
        val held = listOf(row(1, created = "2026-12-05T10:00:00Z"), row(2, created = "2026-12-01T10:00:00Z"))
        val more = listOf(row(3, created = "2026-12-03T12:00:00.000+02:00"), row(4))
        assertEquals(listOf(1, 3, 2, 4), joinPages(held, more, "gitlab", false).numbers())
    }

    @Test fun aPageIsReadWithItsCursorAndWhatIsMissing() {
        val first = IssuePage.decode(wireJson.parseToJsonElement(
            """{"issues":[{"id":"1","identifier":"DRA-1"},{"nope":1}],"next":"c1","missing":["git.example.com is quiet."]}"""))
        assertEquals(listOf(1), first.issues.numbers())
        assertEquals("c1", first.next)
        val both = first.plus(IssuePage(listOf(row(2)), null, listOf("git.example.com is quiet.")), "gitlab", false)
        assertEquals(listOf(1, 2), both.issues.numbers())
        assertEquals(null, both.next)
        assertEquals(listOf("git.example.com is quiet."), both.missing)
    }

    @Test fun anOlderServersListIsOnePageAndItsEnd() {
        val page = IssuePage.decode(wireJson.parseToJsonElement("""[{"id":"1","identifier":"DRA-1"}]"""))
        assertEquals(IssuePage(listOf(row(1))), page)
    }
}
