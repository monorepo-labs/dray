package com.yogesh.dray

import com.yogesh.dray.model.Integrations
import com.yogesh.dray.model.IssueDraft
import com.yogesh.dray.model.IssueFilters
import com.yogesh.dray.model.IssueGroup
import com.yogesh.dray.model.IssueUnavailable
import com.yogesh.dray.model.PluginListing
import com.yogesh.dray.model.TrackerAccount
import com.yogesh.dray.model.TrackerField
import com.yogesh.dray.model.accountPlace
import com.yogesh.dray.model.carryGithub
import com.yogesh.dray.model.placesOf
import com.yogesh.dray.model.trackerOffer
import com.yogesh.dray.model.trackerOffers
import com.yogesh.dray.model.trackerPage
import com.yogesh.dray.wire.wireJson
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class TrackersTest {
    private fun view(json: String) = wireJson.decodeFromString<Integrations>(json)
    private val ada = """{"userId":"","userName":"Ada","orgName":"acme"}"""
    private val jira = """{"id":"jira","name":"Jira","listed":"a1","account":$ada,"scopes":["assigned","all"],"commands":["create","priority"]}"""
    private val trello = """{"id":"trello","name":"Trello","account":null,"scopes":["all"],"commands":[]}"""
    private val listings = listOf(
        PluginListing("jira", "issues", "Jira", "Dray", "o/jira", "a2"),
        PluginListing("shortcut", "issues", "Shortcut", "Grace", "o/shortcut", "b1", path = "plugin"),
        PluginListing("cubicle", "sandbox", "Cubicle"),
    )

    @Test fun onlyWhatIsConnectedIsOnThePage() {
        val v = view("""{"linear":$ada,"github":$ada,"on":[],"off":[],"plugins":[$jira,$trello]}""")
        assertEquals(listOf("linear", "jira"), v.onIssues.map { it.id })
        assertEquals("jira", v.onPage("jira")?.id)
        assertEquals("linear", v.onPage("github")?.id)
        assertNull(view("""{"on":[],"off":[]}""").onPage("linear"))
    }

    @Test fun aSignedOutTrackerStaysToBeMended() {
        val v = view("""{"github":null,"gitlab":null,"gitlabReading":true,"on":["github","gitlab"],"off":[]}""")
        assertEquals(listOf(true, false), v.onIssues.map { it.signedOut })
        assertEquals(listOf("linear"), trackerOffers(v, emptyList()).map { it.id })
    }

    @Test fun anOlderServerOffersOnlyWhatItCanAdd() {
        val v = view("""{"linear":null,"github":$ada,"plugins":[]}""")
        assertFalse(v.managed)
        assertEquals(listOf("github"), v.onIssues.map { it.id })
        assertEquals(listOf("linear"), trackerOffers(v, listings).map { it.id })
        assertFalse(v.creates("github"))
        // Before plugins too, the list being absent.
        assertEquals(listOf("github", "linear"), trackerOffers(view("""{"linear":null,"github":null}"""), listings).map { it.id })
    }

    @Test fun offersAreTheBuiltInThenPluginsThenTheMarketplace() {
        val v = view("""{"github":$ada,"on":[],"off":[],"plugins":[$trello]}""")
        val offers = trackerOffers(v, listings)
        assertEquals(listOf("github", "linear", "gitlab", "trello", "jira", "shortcut"), offers.map { it.id })
        assertTrue(offers.first().signedIn)
        assertEquals("https://github.com/o/shortcut/tree/b1/plugin", offers.last().maker?.source)
        assertFalse(offers[3].behind)
        assertTrue(trackerOffer(view("""{"on":[],"plugins":[$jira]}"""), listings, "jira").behind)
    }

    @Test fun whatATrackerCanDo() {
        val v = view("""{"on":[],"plugins":[$jira,$trello]}""")
        assertTrue(v.creates("jira") && v.creates("linear") && v.priority("jira"))
        assertFalse(v.creates("trello") || v.priority("trello") || v.priority("github") || v.creates("gone"))
    }

    @Test fun whereAnIssueTakesComments() {
        val talks = """{"id":"asana","name":"Asana","account":$ada,"scopes":["all"],"commands":["comment"]}"""
        val v = view("""{"on":[],"plugins":[$jira,$talks]}""")
        assertTrue(v.comments("asana") && v.comments("github") && v.comments("linear"))
        assertFalse(v.comments("jira"))
        assertFalse("an older server lacks the command", view("""{"github":$ada}""").comments("github"))
    }

    @Test fun githubIsCarriedOnlyForAReaderOfItsIssues() {
        val signedIn = view("""{"github":$ada,"on":[],"off":[]}""")
        assertEquals(true, carryGithub(signedIn, used = true))
        assertEquals(false, carryGithub(signedIn, used = false))
        assertEquals(false, carryGithub(view("""{"github":$ada,"on":[],"off":["github"]}"""), used = true))
        // Not answered yet: an older server, and a gh signed out for now.
        assertNull(carryGithub(view("""{"github":$ada}"""), used = true))
        assertNull(carryGithub(view("""{"github":null,"on":[],"off":[]}"""), used = true))
    }

    @Test fun aFieldsPageWaitsOnTheOneItNames() {
        val key = TrackerField("apiKey", "API key")
        val token = TrackerField("token", "Token", secret = true, url = "https://t.example/authorize?key={apiKey}")
        val site = TrackerField("site", "Site")
        val page = TrackerField("t", "T", url = "{site}/tokens")
        assertTrue(token.waits(listOf(key, token), emptyMap()))
        assertFalse(token.waits(listOf(key, token), mapOf("apiKey" to "k")))
        assertNull(token.page(emptyMap()))
        assertEquals("https://t.example/authorize?key=a%26b%20%7Bc%7D", token.page(mapOf("apiKey" to "a&b {c}")))
        assertEquals("https://acme.example/tokens", page.page(mapOf("site" to "acme.example/")))
        assertEquals("http://localhost:8080/tokens", page.page(mapOf("site" to "http://localhost:8080")))
        assertNull(page.page(mapOf("site" to "javascript://x")))
        assertFalse(site.waits(listOf(site, page), emptyMap()))
    }

    @Test fun aDraftGoesWhereItsTrackerNamesOne() {
        val one = listOf(IssueGroup("WEB", "Website"))
        val two = one + IssueGroup("API", "Api")
        assertEquals("WEB", IssueDraft("jira").placeIn(one))
        assertNull(IssueDraft("jira").placeIn(two))
        assertNull(IssueDraft("jira", place = "gone").placeIn(two))
        assertEquals("API", IssueDraft("jira", place = "API").placeIn(two))
        val sent = IssueDraft("jira", title = " Fix it ", labels = listOf("web")).wire("WEB")
        assertEquals("Fix it", sent["title"])
        assertEquals("WEB", sent["project"])
        assertNull(sent["team"])
        assertNull(sent["priority"])
        assertNull(sent["body"])
        assertEquals("o/r", IssueDraft("github").wire("o/r")["team"])
        val filters = IssueFilters(teams = one, projects = two)
        assertEquals("Repository" to one, placesOf("github", filters))
        assertEquals("Project" to two, placesOf("jira", filters))
    }

    @Test fun aTrackersPageAndPlace() {
        assertEquals("https://github.com/o/r/issues/new", trackerPage("github", "o/r", null))
        assertEquals("https://acme.example", trackerPage("jira", null, "https://acme.example/browse/WEB-1"))
        assertNull(trackerPage("jira", null, null))
        assertEquals("acme", accountPlace("jira", "Jira", TrackerAccount(orgName = "acme")))
        assertNull(accountPlace("trello", "Trello", TrackerAccount(orgName = "Trello")))
        assertNull(accountPlace("github", "GitHub", TrackerAccount(orgName = "github.com")))
    }

    @Test fun onlyAWriteLeftUnansweredMayHaveLanded() {
        assertTrue(IssueUnavailable.unanswered(Exception("""{"kind":"offline","detail":"Jira timed out"}""")))
        assertTrue(IssueUnavailable.unanswered(Exception("The server didn't answer.")))
        assertFalse(IssueUnavailable.unanswered(Exception("""{"kind":"other","detail":"Title is too long"}""")))
        assertFalse(IssueUnavailable.unanswered(Exception("Not connected")))
        assertFalse(IssueUnavailable.unanswered(Exception("Update Dray on Test.")))
    }
}
