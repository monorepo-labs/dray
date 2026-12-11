package com.yogesh.dray

import com.yogesh.dray.model.IssueUnavailable
import com.yogesh.dray.store.IssueQuery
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
}
