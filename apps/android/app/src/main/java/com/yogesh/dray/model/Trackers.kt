package com.yogesh.dray.model

import java.net.URI
import java.net.URLEncoder
import kotlinx.serialization.Serializable

// The desktop's issueTracker.ts, trackerPlugins.ts, trackerOffers.ts and newIssue.ts, restated.

@Serializable
data class TrackerAccount(val userId: String = "", val userName: String = "", val orgName: String = "")

/** One thing the reader fills in to connect a tracker. */
@Serializable
data class TrackerField(
    val id: String = "",
    val label: String = "",
    val secret: Boolean = false,
    val optional: Boolean = false,
    /** The page it is found on, `{id}` standing for another field's answer. */
    val url: String? = null,
) {
    /** Its page with the other answers put in, or null while one it names is empty. `fieldUrl`. */
    fun page(given: Map<String, String>): String? {
        var url = url ?: return null
        while (true) {
            val at = url.indexOf('{')
            if (at < 0) break
            val end = url.indexOf('}', at)
            if (end < 0) return null
            val value = given[url.substring(at + 1, end)].orEmpty().trim().trimEnd('/')
            if (value.isEmpty()) return null
            // At the front it is an address; anywhere else it goes in a query.
            val put = when {
                at > 0 -> URLEncoder.encode(value, "UTF-8").replace("+", "%20")
                "://" in value -> value
                else -> "https://$value"
            }
            // Past what was put in: a brace in the reader's own answer is no field.
            url = url.substring(0, at) + put.replace("{", "%7B") + url.substring(end + 1)
        }
        return url.takeIf { it.startsWith("https://") || it.startsWith("http://") }
    }

    /** Whether its page still waits on another field, which then comes first. */
    fun waits(fields: List<TrackerField>, given: Map<String, String>): Boolean =
        fields.any { url?.contains("{${it.id}}") == true && given[it.id].isNullOrBlank() }
}

/** Who made a plugin, and the page its code is on. */
@Serializable
data class PluginMaker(val author: String = "", val source: String? = null)

/** A tracker plugged into the server. `account` is null where nobody has signed in to it. */
@Serializable
data class TrackerPlugin(
    val id: String,
    val name: String = "",
    /** A `data:` URL of its own mark. */
    val icon: String? = null,
    /** The commit it was installed at, where the marketplace listed it. */
    val listed: String? = null,
    val maker: PluginMaker? = null,
    val account: TrackerAccount? = null,
    val fields: List<TrackerField> = emptyList(),
    /** Whose issues it lists, its default first: `assigned`, `created`, `all`. */
    val scopes: List<String> = emptyList(),
    /** What it can do past reading: `create`, `comment`, `update`, `priority`. */
    val commands: List<String> = emptyList(),
)

/** One plugin in the marketplace. */
@Serializable
data class PluginListing(
    val name: String,
    val kind: String = "sandbox",
    val title: String = "",
    val author: String = "",
    val repo: String = "",
    val commit: String = "",
    val path: String? = null,
    val icon: String? = null,
) {
    /** Where its code is, at the commit that installs. */
    val source: String get() = "https://github.com/$repo/tree/$commit" + path?.let { "/$it" }.orEmpty()
}

/** Whether issues there are open or closed and nothing between, so a list is one or the other rather than groups. */
fun openOrClosed(tracker: String) = tracker == "github" || tracker == "gitlab"

/** A tracker on the Issues page. `account` is null where its CLI is signed out, which [reading] says is not known yet. */
data class OnIssues(val id: String, val account: TrackerAccount?, val reading: Boolean = false) {
    val signedOut: Boolean get() = account == null && !reading
}

/** What a server answers `get_integrations` with. */
@Serializable
data class Integrations(
    val linear: TrackerAccount? = null,
    val github: TrackerAccount? = null,
    val gitlab: TrackerAccount? = null,
    /** `gitlab` is still being read, so its absence says nothing yet. */
    val gitlabReading: Boolean = false,
    /** Signed in and taken off Issues; null on a server from before #2395. */
    val off: List<String>? = null,
    /** GitHub and GitLab where the reader put them on Issues; null on a server from before #2395. */
    val on: List<String>? = null,
    val plugins: List<TrackerPlugin> = emptyList(),
) {
    /** Whether the server has #2395's commands: to add a tracker, take GitHub off and file an issue. */
    val managed: Boolean get() = on != null

    fun plugin(tracker: String): TrackerPlugin? = plugins.firstOrNull { it.id == tracker }

    fun name(tracker: String): String = builtIn[tracker] ?: plugin(tracker)?.name?.ifEmpty { null } ?: tracker

    /** What the Issues page's title offers: `trackersOnIssues`. One signed out since stays, to be mended. */
    val onIssues: List<OnIssues>
        get() = buildList {
            linear?.let { add(OnIssues("linear", it)) }
            if (if (on != null) "github" in on else github != null && off?.contains("github") != true) add(OnIssues("github", github))
            if (on?.contains("gitlab") == true) add(OnIssues("gitlab", gitlab, gitlabReading))
            for (p in plugins) p.account?.let { add(OnIssues(p.id, it)) }
        }

    /** The page's tracker: the pick while it is on Issues, else the first that is. `trackerOnPage`. */
    fun onPage(pick: String): OnIssues? = onIssues.let { rows -> rows.firstOrNull { it.id == pick } ?: rows.firstOrNull() }

    /** Whether issues there have a priority to set. */
    fun priority(tracker: String): Boolean = tracker == "linear" || can(tracker, "priority")

    /** Whether an issue can be filed there. */
    fun creates(tracker: String): Boolean = managed && (tracker in builtIn || can(tracker, "create"))

    /** Whether an issue there can be commented on. */
    fun comments(tracker: String): Boolean = managed && (tracker in builtIn || can(tracker, "comment"))

    private fun can(tracker: String, command: String) = plugin(tracker)?.commands?.contains(command) == true

    companion object {
        val builtIn = mapOf("github" to "GitHub", "linear" to "Linear", "gitlab" to "GitLab")

        /** A scope as its chip says it. */
        fun scopeTitle(scope: String) = when (scope) {
            "assigned" -> "Assigned to me"
            "created" -> "Created"
            "involved" -> "Involves me"
            else -> "All"
        }
    }
}

/** Whose workspace a tracker's sign-in is on, where that says more than the tracker's own name. */
fun accountPlace(tracker: String, name: String, account: TrackerAccount): String? =
    account.orgName.takeIf { it.isNotEmpty() && it != name && tracker != "github" }

/** A tracker the reader can put on the Issues page. */
data class TrackerOffer(
    val id: String,
    val name: String,
    /** Signed in through its own CLI already, so there is nothing to fill in. */
    val signedIn: Boolean = false,
    /** Whether it is signed in is still being asked. */
    val reading: Boolean = false,
    val plugin: TrackerPlugin? = null,
    val listing: PluginListing? = null,
) {
    val icon: String? get() = plugin?.icon ?: listing?.icon

    /** Who made it: its own install says for one here, its listing for the rest. `pluginMaker`. */
    val maker: PluginMaker? get() = if (plugin != null) plugin.maker else listing?.let { PluginMaker(it.author, it.source) }

    /** Whether its listing has moved on. One added from a folder or git names no commit, so is never behind. */
    val behind: Boolean get() = listing != null && plugin?.listed != null && plugin.listed != listing.commit
}

/** One tracker as an offer, on the Issues page or not. */
fun trackerOffer(view: Integrations, listings: List<PluginListing>, id: String): TrackerOffer {
    val listing = listings.firstOrNull { it.kind == "issues" && it.name == id }?.takeIf { id !in Integrations.builtIn }
    val plugin = view.plugin(id)
    return TrackerOffer(
        id, Integrations.builtIn[id] ?: plugin?.name?.ifEmpty { null } ?: listing?.title?.ifEmpty { null } ?: id,
        signedIn = (id == "github" && view.github != null) || (id == "gitlab" && view.gitlab != null),
        reading = id == "gitlab" && view.gitlabReading,
        plugin = plugin, listing = listing,
    )
}

/**
 * What is left to add: built in, then installed plugins, then the rest of the marketplace.
 * `trackerOffers`, less one signed out since, which its own row mends. A server from before
 * #2395 can add none but its own two.
 */
fun trackerOffers(view: Integrations, listings: List<PluginListing>): List<TrackerOffer> {
    val on = view.onIssues.map { it.id }
    val ids = if (!view.managed) listOf("github", "linear")
    else listOf("github", "linear", "gitlab") + view.plugins.map { it.id } + listings.filter { it.kind == "issues" }.map { it.name }
    return ids.distinct().filter { it !in on }.map { trackerOffer(view, listings, it) }
}

/**
 * Whether this phone read GitHub issues before the page asked which trackers go on it, so the
 * server's update leaves them there. `carryGithub`: null where it is not known yet, and asked again.
 */
fun carryGithub(view: Integrations, used: Boolean): Boolean? {
    val on = view.on ?: return null
    val undecided = "github" !in on && view.off?.contains("github") != true
    if (used && undecided && view.github == null) return null
    return used && undecided
}

/** What the New issue page holds. */
data class IssueDraft(
    val tracker: String,
    /** The project, repository or team it goes in, as the tracker names one. */
    val place: String? = null,
    val title: String = "",
    val body: String = "",
    val type: String? = null,
    val priority: String = "none",
    val labels: List<String> = emptyList(),
) {
    val empty: Boolean get() = title.isBlank() && body.isBlank()

    /** Where it goes: its own pick, else the only place there is. `placeFor`. */
    fun placeIn(places: List<IssueGroup>): String? = (places.firstOrNull { it.id == place } ?: places.singleOrNull())?.id

    /** As `create_issue` takes it. `toNewIssue`. */
    fun wire(place: String?): Map<String, Any?> {
        val inTeam = tracker == "linear" || openOrClosed(tracker)
        return mapOf(
            "title" to title.trim(), "body" to body.trim().ifEmpty { null },
            "team" to place.takeIf { inTeam }, "project" to place.takeUnless { inTeam },
            "type" to type, "priority" to priority.takeIf { it != "none" }, "labels" to labels,
        )
    }
}

/** What a tracker files an issue under, and what to call one. `placesOf`. */
fun placesOf(tracker: String, filters: IssueFilters?): Pair<String, List<IssueGroup>> = when (tracker) {
    "linear" -> "Team" to filters?.teams.orEmpty()
    "github" -> "Repository" to filters?.teams.orEmpty()
    "gitlab" -> "Project" to filters?.teams.orEmpty()
    else -> "Project" to filters?.projects.orEmpty()
}

/**
 * Where the reader can finish an issue Dray couldn't file. [held] is any issue's address there,
 * the one way to know a plugin's site. `trackerPage`.
 */
fun trackerPage(tracker: String, place: String?, held: String?): String? = when (tracker) {
    "github" -> if (place != null) "https://github.com/$place/issues/new" else "https://github.com"
    "linear" -> "https://linear.app"
    else -> held?.let { runCatching { URI(it) }.getOrNull() }?.takeIf { it.scheme in setOf("http", "https") && it.authority != null }?.let { "${it.scheme}://${it.authority}" }
}
