package com.yogesh.dray.model

import com.yogesh.dray.wire.wireJson
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.decodeFromJsonElement

// Issues.swift's wire and rules: `list_issues` rows, an opened issue, a tracker's filters.

@Serializable
data class IssueState(
    val id: String = "",
    val name: String = "",
    /** `triage`, `backlog`, `unstarted`, `started`, `completed`, `canceled` or `other`. */
    val kind: String = "other",
    val color: String = "",
)

@Serializable
data class IssuePerson(val name: String = "", val avatar: String? = null)

@Serializable
data class TrackerLabel(val name: String = "", val color: String = "")

@Serializable
data class IssueGroup(val id: String = "", val name: String = "")

/** One row of `list_issues`. */
@Serializable
data class Issue(
    val tracker: String = "linear",
    val id: String,
    /** `DRA-53`, or `owner/name#12` on GitHub. */
    val identifier: String = "",
    val title: String = "",
    val url: String = "",
    val state: IssueState = IssueState(),
    /** `urgent`, `high`, `medium`, `low` or `none`. */
    val priority: String = "none",
    val assignee: IssuePerson? = null,
    val author: IssuePerson? = null,
    val labels: List<TrackerLabel> = emptyList(),
    val team: String? = null,
    val project: String? = null,
    val updatedAt: String = "",
    val pullRequests: List<Int> = emptyList(),
    val issueType: TrackerLabel? = null,
) {
    /** `#12` where every row is one repository's, a plugin's key without its tracker; Linear's is already short. */
    val short: String get() = shortIdentifier(identifier)
}

/** A plugin's address, `jira:WEB-12`: `addressTracker` in `trackerPlugins.ts`. */
private val pluginAddress = Regex("^[a-z][a-z0-9]{1,31}:([A-Za-z0-9][\\w.-]*)$")

/** `shortIdentifier` in `issue.ts`. */
fun shortIdentifier(identifier: String): String =
    pluginAddress.find(identifier)?.groupValues?.get(1)
        ?: identifier.lastIndexOf('#').let { if (it >= 0) identifier.substring(it) else identifier }

@Serializable
data class IssueComment(val author: IssuePerson = IssuePerson(), val body: String = "", val createdAt: String = "", val url: String? = null)

/** `get_issue`'s answer: the row's fields at its top, its text and talk, and its team's workflow. */
data class IssueDetail(val issue: Issue, val description: String?, val comments: List<IssueComment>, val states: List<IssueState>) {
    companion object {
        @Serializable
        private data class Extra(
            val description: String? = null,
            val comments: List<IssueComment> = emptyList(),
            val states: List<IssueState> = emptyList(),
        )

        fun decode(e: JsonElement): IssueDetail? {
            if (e !is JsonObject) return null
            val issue = runCatching { wireJson.decodeFromJsonElement<Issue>(e) }.getOrNull() ?: return null
            val extra = runCatching { wireJson.decodeFromJsonElement<Extra>(e) }.getOrDefault(Extra())
            return IssueDetail(issue, extra.description, extra.comments, extra.states)
        }
    }
}

@Serializable
data class IssueFilters(
    /** Linear's teams; GitHub's repositories. */
    val teams: List<IssueGroup> = emptyList(),
    val projects: List<IssueGroup> = emptyList(),
    val labels: List<TrackerLabel> = emptyList(),
    val issueTypes: List<TrackerLabel> = emptyList(),
)

@Serializable
data class TrackerAccount(val userName: String = "", val orgName: String = "")

/** A tracker plugged into the server. `account` is null where nobody has signed in to it. */
@Serializable
data class TrackerPlugin(
    val id: String,
    val name: String = "",
    val account: TrackerAccount? = null,
    /** Whose issues it lists, its default first: `assigned`, `created`, `all`. */
    val scopes: List<String> = emptyList(),
    /** What it can do past reading: `update`, `priority`. */
    val commands: List<String> = emptyList(),
)

@Serializable
data class Integrations(val linear: TrackerAccount? = null, val github: TrackerAccount? = null, val plugins: List<TrackerPlugin> = emptyList()) {
    fun plugin(tracker: String): TrackerPlugin? = plugins.firstOrNull { it.id == tracker }

    fun connected(tracker: String): Boolean = when (tracker) {
        "github" -> github != null
        "linear" -> linear != null
        else -> plugin(tracker)?.account != null
    }

    /** The trackers the switch offers. A plugin joins it once signed in, which happens on the desktop. */
    val trackers: List<Pair<String, String>>
        get() = listOf("github" to "GitHub", "linear" to "Linear") + plugins.filter { it.account != null }.map { it.id to it.name.ifEmpty { it.id } }

    /** Whether issues there have a priority to set. */
    fun priority(tracker: String): Boolean = tracker == "linear" || plugin(tracker)?.commands?.contains("priority") == true

    companion object {
        /** The picks a tracker's chips offer, its default first. */
        fun scopeTitle(scope: String) = when (scope) {
            "assigned" -> "Assigned to me"
            "created" -> "Created"
            "involved" -> "Involves me"
            else -> "All"
        }
    }
}

/** Why a tracker read failed: `{"kind":…,"detail":…}`. */
@Serializable
data class IssueUnavailable(val kind: String, val detail: String? = null) {
    /** `issueErrorText`. */
    fun sentence(tracker: String, plugin: String? = null): String {
        val linear = tracker == "linear"
        if (!linear && tracker != "github") {
            val name = plugin?.ifEmpty { null } ?: tracker
            return when (kind) {
                "unauthorized" -> "$name refused the saved sign-in. Connect it again on the desktop app."
                "not_connected" -> "$name is not connected."
                "offline" -> detail ?: "Could not reach $name."
                else -> detail ?: kind
            }
        }
        return when (kind) {
            "unauthorized" -> if (linear) "Linear rejected the saved key. Disconnect it in Settings, then paste a new one."
            else "GitHub refused that read. Sign in again with `gh auth login`."
            "offline" -> if (linear) "Could not reach Linear." else "Could not reach GitHub."
            "not_connected" -> if (linear) "No issue tracker connected." else "Not signed in to GitHub. Run `gh auth login`."
            else -> detail ?: kind
        }
    }

    /**
     * A server from before #2048 refusing a GitHub list with no repository: `involved` is a scope
     * it cannot spell, and a missing `teamId` it answers "Pick a repository".
     */
    val olderServer: Boolean
        get() = kind == "other" && detail != null && (detail == "Pick a repository" || "unknown variant `involved`" in detail)

    companion object {
        fun from(error: Throwable): IssueUnavailable {
            val text = error.message ?: "Failed"
            return runCatching { wireJson.decodeFromString(serializer(), text) }.getOrNull() ?: IssueUnavailable("other", text)
        }
    }
}

/** The status buckets every tracker but GitHub draws, in workflow order: `GROUPS` in `issue.ts`. */
val issueGroups = listOf(
    "started" to "In Progress", "triage" to "Triage", "unstarted" to "Todo", "backlog" to "Backlog",
    "completed" to "Done", "canceled" to "Cancelled", "other" to "Other",
)

val priorityLabels = mapOf("urgent" to "Urgent", "high" to "High priority", "medium" to "Medium priority", "low" to "Low priority", "none" to "No priority")
val priorities = listOf("urgent", "high", "medium", "low", "none")

/** The tag a prompt names an issue by: `issueTag`, which the server resolves on send. */
fun issueTag(identifier: String, title: String) = if (title.isEmpty()) "#$identifier" else "#$identifier $title"

/** A GitHub issue's `owner/name`, off its `owner/name#12` identifier; null for Linear, which names no repository. `issueRepo`. */
fun issueRepo(issue: Issue): String? {
    if (issue.tracker != "github") return null
    val at = issue.identifier.lastIndexOf('#')
    return if (at > 0) issue.identifier.substring(0, at) else null
}

/**
 * Where a task for [issue] can run. A GitHub issue's: every checkout of its repo on a connected
 * machine, then a clone on each machine with none. A Linear issue names no repo, so every project.
 */
fun issueMachines(issue: Issue, connected: List<String>, projects: (String) -> List<com.yogesh.dray.wire.Project>): List<PrCheckout> {
    val repo = issueRepo(issue) ?: return connected.flatMap { s ->
        projects(s).sortedByDescending { it.lastSelected }.map { PrCheckout(PrCheckout.Kind.Here, s, it.path) }
    }
    // `Project.remote` is the server's `repo_key`: host and path, lowercased.
    val key = "github.com/$repo".lowercase()
    val real = connected.flatMap { s ->
        projects(s).filter { it.remote == key }.sortedByDescending { it.lastSelected }.map { PrCheckout(PrCheckout.Kind.Here, s, it.path) }
    }
    val name = repo.substringAfterLast('/')
    return real + connected.filter { s -> real.none { it.server == s } }.map { PrCheckout(PrCheckout.Kind.Clone, it, "~/dray/$name") }
}

/** The checkout an issue's task takes unless another is picked: one on the machine it was read on, else any, else a clone. */
fun issueInitial(server: String, all: List<PrCheckout>): PrCheckout? =
    all.firstOrNull { it.server == server && it.kind == PrCheckout.Kind.Here }
        ?: all.firstOrNull { it.kind == PrCheckout.Kind.Here }
        ?: all.firstOrNull { it.server == server }
        ?: all.firstOrNull()

/** A task for an issue starts on its tag (which links it), its link, its body, then the reader's note. `issuePrompt`. */
fun issuePrompt(issue: Issue, body: String?, note: String): String {
    val head = listOf(issueTag(issue.identifier, issue.title), issue.url).filter { it.isNotEmpty() }.joinToString("\n")
    return listOfNotNull(head, body?.trim(), note.trim()).filter { it.isNotEmpty() }.joinToString("\n\n")
}

/**
 * Whether a held row answers the search box while the tracker's own search is still out: every
 * word in its title, identifier, assignee or author.
 */
fun Issue.matches(query: String): Boolean {
    val words = query.trim().lowercase().split(Regex("\\s+")).filter { it.isNotEmpty() }
    val fields = listOfNotNull(title, identifier, assignee?.name, author?.name).map { it.lowercase() }
    return words.all { w -> fields.any { it.contains(w.removePrefix("#")) } }
}

/** A tracker's `#rrggbb` (GitHub leaves the `#` off) as ARGB; grey for anything else. */
fun trackerColor(hex: String): Long {
    val h = hex.removePrefix("#")
    val rgb = if (h.length == 6) h.toLongOrNull(16) else null
    return 0xFF000000 or (rgb ?: 0xBEC2C8)
}
