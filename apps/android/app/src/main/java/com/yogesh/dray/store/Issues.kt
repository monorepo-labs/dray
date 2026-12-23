package com.yogesh.dray.store

import android.content.SharedPreferences
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.yogesh.dray.model.Integrations
import com.yogesh.dray.model.Issue
import com.yogesh.dray.model.IssueDetail
import com.yogesh.dray.model.IssueDraft
import com.yogesh.dray.model.IssueFilters
import com.yogesh.dray.model.IssuePage
import com.yogesh.dray.model.IssueUnavailable
import com.yogesh.dray.model.PluginListing
import com.yogesh.dray.model.carryGithub
import com.yogesh.dray.model.openOrClosed
import com.yogesh.dray.wire.DrayError
import com.yogesh.dray.wire.decodeList
import com.yogesh.dray.wire.decodeOrNull
import com.yogesh.dray.wire.jsonOf
import com.yogesh.dray.wire.wireJson
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonObject

/** Everything one `list_issues` read is asked with; [key] is what its answer is filed under. */
data class IssueQuery(
    val server: String,
    val tracker: String,
    val scope: String,
    val closed: Boolean,
    val repo: String,
    val team: String?,
    val project: String?,
    val label: String?,
    val issueType: String?,
    val text: String,
) {
    /** Open or closed and nothing between: GitHub and GitLab, whose [repo] is a repository or a project. */
    val flat: Boolean get() = openOrClosed(tracker)
    val key: String get() = listOf(server, tracker, scope, closed, repo, team, project, label, issueType, text).joinToString("\u0001")
    /** The same picks with no words: the list a search narrows while the tracker's own answer is out. */
    val unsearched: IssueQuery get() = copy(text = "")

    fun json(settled: Boolean) = jsonOf(
        "tracker" to tracker, "text" to text.ifEmpty { null }, "scope" to scope,
        "teamId" to if (flat) repo.ifEmpty { null } else team, "projectId" to if (flat) null else project,
        "label" to if (tracker == "linear") null else label, "issueType" to if (tracker == "linear") null else issueType, "settled" to settled,
    )
}

@Serializable
private data class IssuesCache(
    val lists: Map<String, List<Issue>> = emptyMap(),
    val integrations: Map<String, Integrations> = emptyMap(),
    val filters: Map<String, IssueFilters> = emptyMap(),
    val home: String? = null,
)

/** Where a list goes on from, null at its end; [loading] and [failed] are the last ask for more. */
data class IssueTail(val next: String? = null, val missing: List<String> = emptyList(), val loading: Boolean = false, val failed: IssueUnavailable? = null)

/** A comment being written on an issue, and why posting it was refused. */
data class IssueReply(val text: String = "", val posting: Boolean = false, val refusal: Exception? = null)

/** The Issues page's picks that outlive it, as iOS keeps them in its app storage. */
class IssuePicks(private val prefs: SharedPreferences) {
    var tracker by mutableStateOf(prefs.getString("issues.tracker", "linear")!!)
    /** Each one's own, so a trip through another tracker leaves it. */
    private var githubRepo by mutableStateOf(prefs.getString("issues.repo", "").orEmpty())
    private var gitlabRepo by mutableStateOf(prefs.getString("issues.gitlabRepo", "").orEmpty())
    private var linearScope by mutableStateOf(prefs.getString("issues.linearScope", "assigned")!!)
    /** A plugin's, whichever is up; one it does not offer falls to its default. */
    private var pluginScope by mutableStateOf(prefs.getString("issues.pluginScope", "assigned")!!)
    private var githubScope by mutableStateOf(prefs.getString("issues.githubScope", "assigned")!!)
    /** GitHub's pick with no repository: one search across every repo, so its own pair and default. */
    private var allScope by mutableStateOf(prefs.getString("issues.githubAllScope", "involved")!!)
    private var gitlabScope by mutableStateOf(prefs.getString("issues.gitlabScope", "assigned")!!)

    /** The repository or project a flat list reads; empty for all of them. */
    fun repo(tracker: String): String = when (tracker) { "github" -> githubRepo; "gitlab" -> gitlabRepo; else -> "" }

    fun pickRepo(tracker: String, repo: String) {
        if (tracker == "gitlab") gitlabRepo = repo
        else {
            githubRepo = repo
            // Each view lands on its own default.
            if (repo.isEmpty()) allScope = "involved" else githubScope = "assigned"
        }
        save()
    }

    /** The scope in force out of [offered], falling to its first. */
    fun scope(tracker: String, allRepos: Boolean, offered: List<String>): String {
        val pick = when {
            tracker == "linear" -> linearScope
            tracker == "gitlab" -> gitlabScope
            tracker == "github" -> if (allRepos) allScope else githubScope
            else -> pluginScope
        }
        return pick.takeIf { it in offered } ?: offered.firstOrNull() ?: "assigned"
    }

    fun pickScope(tracker: String, allRepos: Boolean, scope: String) {
        when {
            tracker == "linear" -> linearScope = scope
            tracker == "gitlab" -> gitlabScope = scope
            tracker == "github" -> if (allRepos) allScope = scope else githubScope = scope
            else -> pluginScope = scope
        }
        save()
    }

    fun pickTracker(id: String) {
        tracker = id
        save()
    }

    /** Whether this phone read GitHub issues before the page asked which trackers go on it, asked once per server. */
    val usedGithub: Boolean get() = prefs.getString("issues.tracker", null) == "github" || githubRepo.isNotEmpty()
    fun carried(server: String): Boolean = prefs.getBoolean("issues.carried.$server", false)
    fun carry(server: String) = prefs.edit().putBoolean("issues.carried.$server", true).apply()

    /** Where the last issue filed on a tracker went, which the next one starts on. */
    fun place(tracker: String): String? = prefs.getString("issues.place.$tracker", null)
    fun rememberPlace(tracker: String, place: String) = prefs.edit().putString("issues.place.$tracker", place).apply()

    private fun save() = prefs.edit().putString("issues.tracker", tracker).putString("issues.repo", githubRepo)
        .putString("issues.gitlabRepo", gitlabRepo).putString("issues.linearScope", linearScope).putString("issues.githubScope", githubScope)
        .putString("issues.githubAllScope", allScope).putString("issues.gitlabScope", gitlabScope).putString("issues.pluginScope", pluginScope).apply()
}

/**
 * What the issues page reads, kept for the app's life and on disk: a list per set of picks, each
 * server's trackers and each tracker's filters. Opening the page draws the last answer for its
 * picks at once and reads behind it. A search's answers are kept only in memory.
 */
class IssuesModel(private val store: Store, private val cache: Cache, prefs: SharedPreferences) {
    val picks = IssuePicks(prefs)
    val lists = mutableStateMapOf<String, List<Issue>>()
    val settled = mutableStateMapOf<String, List<Issue>>()
    /** What follows each of [lists] and [settled], and how reading on went. */
    val tails = mutableStateMapOf<String, IssueTail>()
    val settledTails = mutableStateMapOf<String, IssueTail>()
    val errors = mutableStateMapOf<String, IssueUnavailable>()
    val integrations = mutableStateMapOf<String, Integrations>()
    val integrationsFailed = mutableStateMapOf<String, Boolean>()
    val filters = mutableStateMapOf<String, IssueFilters>()
    /** Servers from before #2048, which refuse a GitHub list with no repository: they keep the pick-a-repo flow. */
    val legacy = mutableStateMapOf<String, Boolean>()
    /** The tracker server last read through, so its answers draw before any server is up. */
    var home by mutableStateOf<String?>(null)
        private set
    var loading by mutableStateOf(0)
        private set
    /** When each list last landed, this launch only: a kept list draws, then reads again once a minute old. */
    private val readAt = mutableMapOf<String, Long>()
    /** Lists in the order they were read, so the file keeps the latest few. */
    private val order = ArrayDeque<String>()

    init {
        cache.readPage("issues")?.let { text ->
            runCatching { wireJson.decodeFromString(IssuesCache.serializer(), text) }.getOrNull()?.let { c ->
                lists.putAll(c.lists)
                order.addAll(c.lists.keys)
                integrations.putAll(c.integrations)
                filters.putAll(c.filters)
                home = c.home
            }
        }
    }

    private fun save() {
        val kept = order.filter { it.substringAfterLast('\u0001').isEmpty() }.takeLast(KEEP)
        val snapshot = IssuesCache(kept.mapNotNull { k -> lists[k]?.let { k to it.take(IssuePage.SIZE) } }.toMap(), integrations.toMap(), filters.toMap(), home)
        store.scope.launch(Dispatchers.IO) { cache.writePage("issues", wireJson.encodeToString(IssuesCache.serializer(), snapshot)) }
    }

    /** Moved by every write that lands, so a read asked before one can't put back what it changed. */
    private var writes = 0
    /** Moved as a server's trackers or issues did, so the page on screen reads its list again. */
    val revision = mutableStateMapOf<String, Int>()
    /** Trackers whose saved sign-in the last read was refused with, by server and tracker. */
    val refused = mutableStateMapOf<Pair<String, String>, Boolean>()
    /** The plugin marketplace, as the last server asked reads it: every one reads the same index. */
    var listings by mutableStateOf<List<PluginListing>?>(null)
        private set

    suspend fun readIntegrations(server: String) {
        val at = writes
        try {
            var next = decodeOrNull<Integrations>(store.call(server, "get_integrations")) ?: return
            if (!picks.carried(server)) carryGithub(next, picks.usedGithub)?.let { carry ->
                // Before it is drawn, or a reader of GitHub issues met the list of trackers to add.
                if (carry) decodeOrNull<Integrations>(store.call(server, "set_issue_tracker", jsonOf("tracker" to "github", "on" to true)))?.let { next = it }
                picks.carry(server)
            }
            if (at == writes) integrations[server] = next
            integrationsFailed.remove(server)
            home = server
            save()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            integrationsFailed[server] = true
        }
    }

    suspend fun readListings(server: String) {
        // Not from an older server: its marketplace has trackers it cannot add.
        if (integrations[server]?.managed != true) return
        listings = decodeList<PluginListing>(store.call(server, "plugin_listings", jsonOf("fresh" to false)))
    }

    /** `plugins_changed`: `dray plugin add` or `dray issue connect`, or any app, moved that server's trackers. */
    fun trackersMoved(server: String) {
        // Read as the page opens anyway, where nothing here has asked yet.
        if (server !in integrations) return
        store.scope.launch { readIntegrations(server); forget(server) }
    }

    /** A sign-in moved or an issue was filed: which list it belongs to is the tracker's to say, so each is read again. */
    private fun forget(server: String) {
        readAt.keys.removeAll { it.substringBefore('\u0001') == server }
        errors.keys.removeAll { it.substringBefore('\u0001') == server }
        revision[server] = (revision[server] ?: 0) + 1
    }

    /**
     * A write that answers with the trackers as they now stand. It runs on past the sheet that
     * asked, so closing one mid-way still draws what landed.
     */
    private suspend fun write(server: String, cmd: String, args: JsonObject = JsonObject(emptyMap())): Integrations = store.scope.async {
        val next = decodeOrNull<Integrations>(asked(server) { store.call(server, cmd, args) }) ?: throw DrayError("The server's answer could not be read.")
        writes++
        integrations[server] = next
        forget(server)
        save()
        next
    }.await()

    /** An older server lacks the command, met only where it was swapped for one while the page was up. */
    private suspend fun <T> asked(server: String, call: suspend () -> T): T = try {
        call()
    } catch (e: DrayError) {
        throw if (e.message?.startsWith("unknown command") == true) DrayError("Update Dray on ${store.name(server)}.") else e
    }

    /** Signs in to Linear or a plugin with what its fields ask for, checked by the tracker before any of it is kept. */
    suspend fun connect(server: String, id: String, fields: Map<String, String>) {
        if (id == "linear") write(server, "connect_linear", jsonOf("key" to fields["key"].orEmpty().trim()))
        else write(server, "connect_tracker", jsonOf("id" to id, "fields" to fields.mapValues { it.value.trim() }.filterValues { it.isNotEmpty() }))
        refused.remove(server to id)
    }

    /** Puts a signed-in GitHub or GitLab on Issues. An older server shows GitHub by itself. */
    suspend fun use(server: String, id: String) {
        if (integrations[server]?.managed == true) write(server, "set_issue_tracker", jsonOf("tracker" to id, "on" to true))
        refused.remove(server to id)
    }

    /** Takes a tracker off Issues. GitHub and GitLab keep their sign-in, which the rest of Dray uses; the others' is forgotten. */
    suspend fun disconnect(server: String, id: String) {
        when {
            id == "linear" -> write(server, "disconnect_linear")
            openOrClosed(id) -> write(server, "set_issue_tracker", jsonOf("tracker" to id, "on" to false))
            else -> write(server, "disconnect_tracker", jsonOf("id" to id))
        }
        refused.remove(server to id)
        // Its issues go with it, off the disk too.
        for (kept in listOf(lists, settled, tails, settledTails, settledDepth)) kept.keys.removeAll { it.startsWith("$server\u0001$id\u0001") }
        filters.keys.removeAll { it.startsWith("$server\u0001$id\u0001") }
        save()
    }

    /** Whether GitHub's or GitLab's CLI is signed in by now, putting it on Issues where it is. */
    suspend fun recheck(server: String, id: String): Boolean {
        runCatching { store.call(server, "recheck_gh") }.onFailure { if (it is CancellationException) throw it }
        readIntegrations(server)
        // glab's sign-ins take up to ten seconds to read where a host is out of reach.
        var tries = 0
        while (id == "gitlab" && integrations[server]?.gitlabReading == true && tries++ < 4) {
            delay(3_000)
            readIntegrations(server)
        }
        val view = integrations[server] ?: throw DrayError("The server's trackers could not be read.")
        if ((if (id == "github") view.github else view.gitlab) == null) return false
        use(server, id)
        return true
    }

    /** Installs the listing at the commit the reader was shown: the server refuses if it moved since. */
    suspend fun install(server: String, listing: PluginListing) = store.scope.async {
        asked(server) { store.call(server, "plugin_add", jsonOf("source" to "${listing.name}@${listing.commit}"), timeoutMs = 120_000) }
        readIntegrations(server)
    }.await()

    /**
     * Takes a plugin off the server, letting go of its account first, a connected one being refused
     * otherwise. One job: the first half moves the row that asked off screen.
     */
    suspend fun removePlugin(server: String, id: String) = store.scope.async {
        if (integrations[server]?.plugin(id)?.account != null) disconnect(server, id)
        store.call(server, "plugin_remove", jsonOf("id" to id))
        readIntegrations(server)
    }.await()

    /** What is being written on the New issue page, kept as the reader looks elsewhere until it is filed. */
    var draft by mutableStateOf<IssueDraft?>(null)

    /** Whether [file] is out, what it made and why it was refused, kept here since a rotation rebuilds the page mid-way. */
    var filing by mutableStateOf(false)
        private set
    var made by mutableStateOf<Issue?>(null)
    var refusal by mutableStateOf<Exception?>(null)

    /** Files [draft] in [place], once: the page draws how it went. */
    fun file(server: String, draft: IssueDraft, place: String?) {
        if (filing) return
        filing = true
        refusal = null
        store.scope.launch {
            try {
                val next = decodeOrNull<Issue>(asked(server) {
                    store.call(server, "create_issue", jsonOf("tracker" to draft.tracker, "issue" to draft.wire(place)))
                }) ?: throw DrayError("The server's answer could not be read.")
                place?.let { picks.rememberPlace(draft.tracker, it) }
                picks.pickTracker(next.tracker)
                this@IssuesModel.draft = null
                filed[next.id] = next
                forget(server)
                made = next
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                refusal = e
            } finally {
                filing = false
            }
        }
    }

    /** Issues filed here, which open before any list holds them. */
    private val filed = mutableMapOf<String, Issue>()

    /** Any issue's address on a tracker, the one way to know a plugin's site. */
    fun heldUrl(server: String, tracker: String): String? =
        lists.entries.firstOrNull { it.key.startsWith("$server\u0001$tracker\u0001") && it.value.isNotEmpty() }?.value?.first()?.url

    private fun filtersKey(server: String, tracker: String, place: String) = "$server\u0001$tracker\u0001$place"

    /**
     * The filters for `place`, a GitHub repository, a GitLab project or a plugin's. Until a project's own
     * land, the projects alone draw: another one's labels and types are not its.
     */
    fun filtersFor(server: String, tracker: String, place: String): IssueFilters? =
        filters[filtersKey(server, tracker, place)]
            ?: if (openOrClosed(tracker)) null else filters[filtersKey(server, tracker, "")]?.copy(labels = emptyList(), issueTypes = emptyList())

    suspend fun readFilters(server: String, tracker: String, place: String) {
        val read = runCatching {
            decodeOrNull<IssueFilters>(store.call(server, "list_issue_filters",
                jsonOf("tracker" to tracker, "repo" to place.ifEmpty { null })))
        }.getOrNull() ?: return
        filters[filtersKey(server, tracker, place)] = read
        save()
    }

    /** One page of [q] from [after], or the first. A server from before pages answers its first hundred and no more. */
    private suspend fun page(q: IssueQuery, settled: Boolean, after: String?): IssuePage = try {
        IssuePage.decode(store.call(q.server, "list_issues_page", jsonOf("query" to q.json(settled), "after" to after, "limit" to IssuePage.SIZE)))
    } catch (e: DrayError) {
        if (after != null || e.message?.startsWith("unknown command") != true) throw e
        IssuePage.decode(store.call(q.server, "list_issues", jsonOf("query" to q.json(settled), "limit" to IssuePage.SIZE)))
    }

    /** [q] from its start, as deep as the reader had loaded it. */
    private suspend fun pages(q: IssueQuery, settled: Boolean, depth: Int): IssuePage {
        var read = page(q, settled, null)
        while (read.next != null && read.issues.size < depth) read = read.plus(page(q, settled, read.next), q.tracker, settled)
        return read
    }

    /** Reads from the top under way, by list, where a page asked for beside one would not follow it. */
    private val reading = mutableMapOf<Pair<String, Boolean>, Int>()
    /** How deep Done and Cancelled was read when a refresh behind its closed fold let go of it. */
    private val settledDepth = mutableMapOf<String, Int>()
    /** Moved by each of those, so a page asked for before one is dropped. */
    private val turns = mutableMapOf<Pair<String, Boolean>, Int>()

    private suspend fun <T> fromTop(q: IssueQuery, settled: Boolean, read: suspend () -> T): T {
        val at = q.key to settled
        val tails = if (settled) settledTails else tails
        reading[at] = (reading[at] ?: 0) + 1
        turns[at] = (turns[at] ?: 0) + 1
        tails[q.key]?.let { tails[q.key] = it.copy(loading = false, failed = null) }
        try {
            return read()
        } finally {
            reading[at] = (reading[at] ?: 1) - 1
        }
    }

    /** A failed read keeps what was on screen; the line above it says it is stale. */
    suspend fun list(q: IssueQuery, force: Boolean, withSettled: Boolean) {
        if (!force && System.currentTimeMillis() - (readAt[q.key] ?: 0) < 60_000) {
            if (withSettled && q.key !in settled) listSettled(q)
            return
        }
        loading++
        try {
            val read = fromTop(q, false) { pages(q, q.flat && q.closed, lists[q.key]?.size ?: 0) }
            lists[q.key] = read.issues
            tails[q.key] = IssueTail(read.next, read.missing)
            errors.remove(q.key)
            refused.remove(q.server to q.tracker)
            readAt[q.key] = System.currentTimeMillis()
            order.remove(q.key)
            order.addLast(q.key)
            if (withSettled) listSettled(q) else settled.remove(q.key)?.let { settledDepth[q.key] = it.size }
            save()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            val why = IssueUnavailable.from(e)
            // gh signed out since is `not_connected`: the server still holds who it was.
            if (why.kind == "unauthorized" || why.kind == "not_connected") refused[q.server to q.tracker] = true
            if (q.tracker == "github" && q.repo.isEmpty() && why.olderServer) legacy[q.server] = true
            else errors[q.key] = why
        } finally {
            loading--
        }
    }

    /**
     * Done and Cancelled, on every tracker but GitHub and GitLab, read only once their fold is
     * opened. It runs on past the page, which would come back to a fold nothing is reading.
     */
    suspend fun listSettled(q: IssueQuery) = store.scope.async {
        try {
            val read = fromTop(q, true) { pages(q, true, settled[q.key]?.size ?: settledDepth[q.key] ?: 0) }
            settled[q.key] = read.issues
            settledTails[q.key] = IssueTail(read.next, read.missing)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            settledTails[q.key] = (settledTails[q.key] ?: IssueTail()).copy(failed = IssueUnavailable.from(e))
        }
    }.await()

    /** Reads the next page onto the end. A failure keeps the list and its cursor, so asking again asks for the same page. */
    fun more(q: IssueQuery, done: Boolean) {
        val at = q.key to done
        val (rows, tails) = if (done) settled to settledTails else lists to tails
        val tail = tails[q.key] ?: return
        if (tail.loading || (reading[at] ?: 0) > 0) return
        val turn = turns[at]
        // Done and Cancelled whose first read failed has nothing to go on from.
        if (tail.next == null) {
            if (done) store.scope.launch { listSettled(q) }
            return
        }
        tails[q.key] = tail.copy(loading = true, failed = null)
        store.scope.launch {
            val asked = done || (q.flat && q.closed)
            try {
                val next = page(q, asked, tail.next)
                if (turns[at] != turn) return@launch
                val joined = IssuePage(rows[q.key].orEmpty(), tail.next, tail.missing).plus(next, q.tracker, asked)
                rows[q.key] = joined.issues
                tails[q.key] = IssueTail(joined.next, joined.missing)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                if (turns[at] == turn) tails[q.key] = tail.copy(loading = false, failed = IssueUnavailable.from(e))
            }
        }
    }

    /**
     * Puts an edited or freshly read issue back where it now belongs in every list holding it:
     * GitHub's and GitLab's Open and Closed are two lists, every other's Done and Cancelled draw from [settled].
     */
    fun edited(next: Issue) {
        val closed = next.state.kind in setOf("completed", "canceled")
        val done = !openOrClosed(next.tracker) && closed
        for ((k, list) in lists.toMap()) {
            val i = list.indexOfFirst { it.id == next.id }
            if (i < 0) continue
            val leaves = done || (openOrClosed(next.tracker) && closed != closedList(k))
            lists[k] = if (leaves) list.filterNot { it.id == next.id } else list.toMutableList().also { it[i] = next }
            settled[k]?.let { s -> settled[k] = if (done) s.filterNot { it.id == next.id } + next else s.filterNot { it.id == next.id } }
        }
        for ((k, list) in settled.toMap()) {
            val i = list.indexOfFirst { it.id == next.id }
            if (i < 0) continue
            if (done) settled[k] = list.toMutableList().also { it[i] = next }
            else { settled[k] = list.filterNot { it.id == next.id }; lists[k]?.let { l -> lists[k] = l + next } }
        }
        save()
    }

    /** An issue's own read: a row listed before it moved on its tracker follows it, so the list never shows a closed issue open. */
    fun refreshed(next: Issue) {
        if ((lists.values + settled.values).any { l -> l.any { it.id == next.id && it.state.id != next.state.id } }) edited(next)
    }

    /** A row any list holds, by its id: what an issue's page opens on before its own read lands. */
    fun issue(id: String): Issue? = (lists.values + settled.values).firstNotNullOfOrNull { l -> l.firstOrNull { it.id == id } } ?: filed[id]

    /** Opened issues this launch, so going back to one draws it at once. */
    val details = mutableStateMapOf<String, IssueDetail>()

    private var asks = 0
    /** Which of [asks] each detail came from, so a slow read can't take a newer one's comments off. */
    private val answered = mutableMapOf<String, Int>()

    /** An opened issue read again, its rows following it. */
    suspend fun read(server: String, id: String, identifier: String) {
        val ask = ++asks
        val read = IssueDetail.decode(store.call(server, "get_issue", jsonOf("identifier" to identifier, "id" to id)))
            ?: throw IllegalStateException("The issue could not be read.")
        if (ask < (answered[id] ?: 0)) return
        answered[id] = ask
        details[id] = read
        refreshed(read.issue)
    }

    /** What is half written on each issue, by its id, kept while the reader looks at another. */
    val replies = mutableStateMapOf<String, IssueReply>()

    fun reply(id: String, text: String) {
        if (text.isEmpty()) replies.remove(id) else replies[id] = (replies[id] ?: IssueReply()).copy(text = text)
    }

    /**
     * Posts what is written on an issue, once, on past its page. The issue is read again before
     * the words clear, so the comment is on screen by then; a failed read is not a failed comment.
     */
    fun comment(server: String, id: String, identifier: String) {
        val reply = replies[id]?.takeIf { !it.posting && it.text.isNotBlank() } ?: return
        replies[id] = reply.copy(posting = true, refusal = null)
        store.scope.launch {
            try {
                asked(server) { store.call(server, "comment_issue", jsonOf("identifier" to identifier, "id" to id, "body" to reply.text.trim())) }
                runCatching { read(server, id, identifier) }.onFailure { if (it is CancellationException) throw it }
                replies.remove(id)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                replies[id] = reply.copy(refusal = e)
            }
        }
    }

    private companion object {
        const val KEEP = 24

        /** Whether [IssueQuery.key] names a Closed list: `closed` is its fourth field. */
        fun closedList(key: String) = key.split('\u0001').getOrNull(3) == "true"
    }
}
