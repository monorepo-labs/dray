package com.yogesh.dray.model

import com.yogesh.dray.wire.arr
import com.yogesh.dray.wire.decodeList
import com.yogesh.dray.wire.get
import com.yogesh.dray.wire.parseDate
import com.yogesh.dray.wire.str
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
    val createdAt: String = "",
    val updatedAt: String = "",
    val pullRequests: List<Int> = emptyList(),
    val issueType: TrackerLabel? = null,
) {
    /** `#12` where every row is one repository's, a plugin's key without its tracker; Linear's is already short. */
    val short: String get() = shortIdentifier(identifier)
}

/** `list_issues_page`: [next] is the tracker's own cursor to what follows, [missing] why part of the list isn't here. */
data class IssuePage(val issues: List<Issue>, val next: String? = null, val missing: List<String> = emptyList()) {
    /** This with the page after it joined on. */
    fun plus(more: IssuePage, tracker: String, settled: Boolean) =
        IssuePage(joinPages(issues, more.issues, tracker, settled), more.next, (missing + more.missing).distinct())

    companion object {
        /** The most every tracker takes. */
        const val SIZE = 100

        /** An older server answers the rows alone. */
        fun decode(e: JsonElement): IssuePage =
            IssuePage(decodeList<Issue>(if (e is JsonObject) e["issues"] else e).distinctBy { it.identifier }, e["next"].str, e["missing"].arr.mapNotNull { it.str })
    }
}

/**
 * [more] on the end of [held], one row per issue. Linear orders each page by priority and one
 * GitLab page can span hosts, so both are put back in order over the whole list. `issuePages.ts`.
 */
fun joinPages(held: List<Issue>, more: List<Issue>, tracker: String, settled: Boolean): List<Issue> {
    // An issue filed between two reads moves the rest down a row.
    val rows = (held + more).distinctBy { it.identifier }
    return when {
        tracker == "linear" && !settled -> rows.sortedBy { priorities.indexOf(it.priority).let { i -> if (i < 0) priorities.size else i } }
        tracker == "gitlab" -> rows.sortedByDescending { parseDate(it.createdAt) ?: 0 }
        else -> rows
    }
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
    /** Linear's teams; GitHub's repositories; GitLab's projects. */
    val teams: List<IssueGroup> = emptyList(),
    val projects: List<IssueGroup> = emptyList(),
    val labels: List<TrackerLabel> = emptyList(),
    val issueTypes: List<TrackerLabel> = emptyList(),
)

/** Why a tracker read failed: `{"kind":…,"detail":…}`. */
@Serializable
data class IssueUnavailable(val kind: String, val detail: String? = null) {
    /** `issueErrorText`, with [name] the tracker's own. */
    fun sentence(tracker: String, name: String): String {
        val cli = when (tracker) { "github" -> "gh"; "gitlab" -> "glab"; else -> null }
        return when (kind) {
            "unauthorized" -> if (cli != null) "$name refused that read. Sign in again with $cli auth login." else "$name no longer accepts the saved sign-in."
            "not_connected" -> if (cli != null) "Not signed in to $name. Run $cli auth login." else "$name isn't connected."
            // A plugin's own names the tracker and says what it was.
            "offline" -> detail?.takeIf { tracker !in Integrations.builtIn } ?: "Could not reach $name."
            else -> detail?.replace("`", "") ?: kind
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

        /**
         * A write no answer came back for may have landed, so sending it again can make a second
         * one: the tracker went quiet, or the server did. A server's refusal is always the object.
         */
        fun unanswered(error: Throwable): Boolean {
            val text = error.message.orEmpty()
            val said = runCatching { wireJson.decodeFromString(serializer(), text) }.getOrNull()
            if (said != null) return said.kind == "offline"
            return text != "Not connected" && !text.startsWith("unknown command") && !text.startsWith("invalid arguments") && !text.startsWith("Update Dray")
        }
    }
}

/** The status buckets every tracker but GitHub and GitLab draws, in workflow order: `GROUPS` in `issue.ts`. */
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
