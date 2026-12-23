package com.yogesh.dray

import com.yogesh.dray.model.Integrations
import com.yogesh.dray.model.IssueUnavailable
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

    private val plugged = wireJson.decodeFromString<Integrations>(
        """{"linear":null,"github":{"userName":"ada","orgName":"github.com"},"plugins":[
          {"id":"jira","name":"Jira","icon":null,"account":{"tracker":"jira","userId":"","userName":"Ada","orgName":"acme"},"fields":[],"scopes":["assigned","all"],"commands":["update","priority"]},
          {"id":"trello","name":"Trello","account":null,"fields":[],"scopes":["all"],"commands":["update"]}]}""",
    )

    @Test fun onlyASignedInPluginJoinsTheSwitch() {
        assertEquals(listOf("github", "linear", "jira"), plugged.trackers.map { it.first })
        assertTrue(plugged.connected("jira"))
        assertFalse(plugged.connected("trello"))
        assertFalse(plugged.connected("gone"))
        assertTrue(plugged.priority("jira"))
        assertFalse(plugged.priority("trello"))
        // A server from before plugins answers without the list.
        assertEquals(2, wireJson.decodeFromString<Integrations>("""{"linear":null,"github":null}""").trackers.size)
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
        assertTrue(IssueUnavailable("unauthorized").sentence("jira", "Jira").startsWith("Jira refused"))
    }
}
