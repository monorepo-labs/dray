package com.yogesh.dray.store

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.yogesh.dray.model.AgentAvailability
import com.yogesh.dray.model.Model
import com.yogesh.dray.model.Picks
import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.model.githubSlug
import com.yogesh.dray.model.olderThan
import com.yogesh.dray.net.ConnState
import com.yogesh.dray.wire.Bot
import com.yogesh.dray.wire.Project
import com.yogesh.dray.wire.SessionItem
import com.yogesh.dray.wire.DrayError
import com.yogesh.dray.wire.decodeList
import com.yogesh.dray.wire.decodeOrNull
import com.yogesh.dray.wire.get
import com.yogesh.dray.wire.jsonOf
import com.yogesh.dray.wire.sentFrom
import com.yogesh.dray.wire.str
import com.yogesh.dray.wire.wireJson
import kotlinx.coroutines.CancellationException
import kotlinx.serialization.builtins.MapSerializer
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.json.JsonObject
import java.io.File
import java.time.Instant
import java.util.UUID

/** The new task's draft: one for the app, so a closed sheet keeps what was written. */
val NEW_SESSION = SessionKey("", "new")

/** One entry in the project menu; [path] is set only where the server holds two projects of this name. */
data class ProjectChoice(val name: String, val path: String?) {
    val label: String get() = path?.let { "$name — ${File(it).parentFile?.name.orEmpty()}" } ?: name
}

/** How a draft saved on a machine without its project names it, as the desktop's `attachPick.ts` and `projects::ATTACH_PICK` spell it. */
const val ATTACH_PICK = "/:attach/"

/** A GitHub project picked on a machine that lacks it: Start clones it there through that machine's own `gh`. */
data class AttachPick(val server: String, val name: String, val remote: String, val slug: String) {
    val draftPath: String get() = "$ATTACH_PICK$remote"
}

/** Whether a machine's own `gh` reaches a repo: `github_repo_access`'s answer. */
enum class RepoAccess {
    Ok, NoCli, NotAuthenticated, NoAccess, Unknown;

    /** A clone there would fail. `Unknown`, or a server too old to say, starts anyway and lets the clone report. */
    val blocks: Boolean get() = this == NoCli || this == NotAuthenticated || this == NoAccess
}

/** The model a task was last started on with `harness` here, else its default: where a task's agent pick starts. */
fun rememberedModel(context: Context, harness: String): String {
    val saved = context.getSharedPreferences("new", Context.MODE_PRIVATE).getString("models", null)
    val picks = saved?.let { runCatching { wireJson.decodeFromString(MapSerializer(String.serializer(), String.serializer()), it) }.getOrNull() }
    return picks?.get(harness) ?: Picks.defaultModel[harness].orEmpty()
}

/**
 * The new task's picks and the send that starts a task on them: the desktop composer's rules
 * (`Picks`), cut to what the phone offers — machine, project, worktree, agent, model, effort,
 * fast mode and stance. The last picks are the defaults next time. iOS's NewTask.swift.
 */
class NewTask(private val store: Store, context: Context) {
    private val prefs = context.getSharedPreferences("new", Context.MODE_PRIVATE)
    // Above every pick read through `readMap`: declared below them it was still null then, and each read came back empty.
    private val mapSerializer = MapSerializer(String.serializer(), String.serializer())

    /** A project by name, so one repo checked out on two machines is one pick. */
    var projectName by mutableStateOf(prefs.getString("project", null))
        private set
    /** One of two same-named projects on a machine, by path; null where the name is enough. */
    var projectPath by mutableStateOf<String?>(null)
        private set
    /** The machine picked; null or one not connected takes the first holding the last project. */
    var pickedServer by mutableStateOf(prefs.getString("server", null))
        private set
    var harness by mutableStateOf(prefs.getString("harness", null) ?: "claude_code")
        private set
    var stance by mutableStateOf(prefs.getString("stance", null) ?: "auto")
        private set
    var fast by mutableStateOf(prefs.getBoolean("fast", false))
        private set
    var worktree by mutableStateOf(prefs.getBoolean("worktree", false))
        private set
    /** The sandbox provider each project's new tasks go to, by project name; none is the machine picked. */
    private var sandboxPicks by mutableStateOf(readMap("sandboxes"))
    /** Where a sandbox placement is while Start waits on it. */
    var placing by mutableStateOf<Sandboxes.Step?>(null)
        private set
    private var modelPicks by mutableStateOf(readMap("models"))
    private var effortPicks by mutableStateOf(readMap("efforts"))
    var modelId by mutableStateOf("")
        private set
    private val agents = mutableStateMapOf<String, List<AgentAvailability>>()
    private val models = mutableStateMapOf<String, List<Model>>()
    /** Lists that failed to read: not cached, so asking again retries, and no longer holding Start. */
    private val modelsFailed = mutableStateMapOf<String, Boolean>()
    /** Machines whose agents could not be read; the next load asks again. */
    private val agentsFailed = mutableStateMapOf<String, Boolean>()
    var sending by mutableStateOf(false)
        private set
    /** Why the last start or save failed, said over the field. */
    var failure by mutableStateOf<String?>(null)
    /**
     * A bot with no chat yet: the send goes to its folder, which is what starts the chat.
     * Any other machine or project pick leaves it.
     */
    var bot by mutableStateOf<Pair<String, Bot>?>(null)
        private set

    var text: String
        get() = store.drafts[NEW_SESSION].orEmpty()
        set(v) { if (v.isEmpty()) store.drafts.remove(NEW_SESSION) else store.drafts[NEW_SESSION] = v }
    val hasText: Boolean get() = text.isNotBlank()
    private val files get() = store.trays[NEW_SESSION]
    /** Where attached files go ahead of Start; null on a sandbox, which Start has still to make. */
    val uploadTo: String? get() = if (sandbox != null) null else server

    val connected get() = store.live.filter { store.serverState[it.id] == ConnState.Connected }

    /** The server comes first and the project is picked from what it holds, so a machine with nothing attached is still a place to start. */
    val server: String?
        get() {
            val c = connected
            // A bot's folder is on its own machine: down, there is nowhere to send, never another machine.
            bot?.let { (s, _) -> return s.takeIf { id -> c.any { it.id == id } } }
            // So is an open draft's folder: its path names a checkout on the machine it was saved on.
            if (draftFolder != null) draftId?.let { (s, _) -> return s.takeIf { id -> c.any { it.id == id } } }
            return c.firstOrNull { it.id == pickedServer }?.id
                ?: c.firstOrNull { s -> store.projects[s.id].orEmpty().any { it.name == projectName } }?.id
                ?: c.firstOrNull()?.id
        }

    private val held: List<Project> get() = server?.let { store.projects[it] }.orEmpty()

    /**
     * The picked GitHub project on a picked machine that lacks it, which keeps the project rather
     * than falling back to one the machine holds: the desktop's machine picker (#2251). A shared
     * machine, a sandbox's among them, is never one: it belongs to the machine sharing it.
     */
    val attach: AttachPick?
        get() {
            if (bot != null || draftFolder != null) return null
            val s = server ?: return null
            val name = projectName ?: return null
            if (held.any { it.name == name } || store.servers.firstOrNull { it.id == s }?.via != null) return null
            val remote = store.live.asSequence().filter { it.id != s }.flatMap { store.projects[it.id].orEmpty() }
                .firstOrNull { it.name == name && githubSlug(it.remote) != null }?.remote
                ?: draftRemote?.takeIf { githubSlug(it)?.substringAfter('/') == name }
                ?: return null
            return AttachPick(s, name, remote, githubSlug(remote) ?: return null)
        }

    /**
     * The connected machines a pick of this GitHub project would clone it onto, with its repo: the
     * Server menu marks them. Empty for a project with no GitHub remote: nothing to clone.
     */
    val lacking: Map<String, String>
        get() {
            if (bot != null || draftFolder != null) return emptyMap()
            val name = project ?: return emptyMap()
            val slug = attach?.slug ?: githubSlug(held.firstOrNull { it.name == name && (projectPath == null || it.path == projectPath) }?.remote)
                ?: return emptyMap()
            return connected.filter { s -> s.via == null && store.projects[s.id].orEmpty().none { it.name == name } }.associate { it.id to slug }
        }

    /** Each machine's last answer for a repo, by `server\nslug`, asked again after [ACCESS_FRESH_MS]: a sign-in there moves it unseen. */
    private val access = mutableStateMapOf<String, Pair<Long, RepoAccess>>()

    fun accessOf(server: String, slug: String): RepoAccess? = access["$server\n${slug.lowercase()}"]?.second

    /** What the attach pick's machine last said; null until asked. */
    val attachAccess: RepoAccess? get() = attach?.let { accessOf(it.server, it.slug) }

    /** Start is held: the attach pick's machine can't clone the repo. A sandbox clones elsewhere, so it holds nothing. */
    val attachBlocked: Boolean get() = sandbox == null && attachAccess?.blocks == true

    /** Asks `server`'s own `gh` whether it reaches `slug`, about 300ms; a fresh answer is reused. */
    suspend fun checkAccess(server: String, slug: String, force: Boolean = false): RepoAccess {
        val key = "$server\n${slug.lowercase()}"
        access[key]?.takeIf { !force && System.currentTimeMillis() - it.first < ACCESS_FRESH_MS }?.let { return it.second }
        val read = try {
            when (store.call(server, "github_repo_access", jsonOf("slug" to slug), timeoutMs = 20_000)["kind"].str) {
                "ok" -> RepoAccess.Ok
                "no_cli" -> RepoAccess.NoCli
                "not_authenticated" -> RepoAccess.NotAuthenticated
                "no_access" -> RepoAccess.NoAccess
                else -> RepoAccess.Unknown
            }
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            RepoAccess.Unknown
        }
        access[key] = System.currentTimeMillis() to read
        return read
    }

    /** The picked server's projects by name, newest pick first. */
    val projectNames: List<String> get() = held.sortedByDescending { it.lastSelected }.map { it.name }.distinct()

    /** The picked project where this server has it, else the one picked last here. */
    val project: String? get() = bot?.second?.name ?: projectName?.takeIf { it in projectNames || attach != null } ?: projectNames.firstOrNull()

    val cwd: String?
        get() {
            bot?.let { return it.second.path }
            // An open draft starts where it was saved, never in another repo that happens to share its name.
            if (draftId != null) draftFolder?.let { return it }
            val named = held.filter { it.name == project }
            return named.firstOrNull { it.path == projectPath }?.path ?: named.firstOrNull()?.path
        }

    /** The project menu: a name per repo, split by folder where the server holds two of that name. */
    val projectChoices: List<ProjectChoice>
        get() = listOfNotNull(attach?.let { ProjectChoice(it.name, null) }) + projectNames.flatMap { name ->
            val paths = held.filter { it.name == name }.map { it.path }
            if (paths.size > 1) paths.map { ProjectChoice(name, it) } else listOf(ProjectChoice(name, null))
        }

    /** The picked project's GitHub repo: a sandbox clones it, so a project with none gets no sandbox. */
    val slug: String? get() = if (bot != null || draftFolder != null) null else attach?.slug ?: githubSlug(held.firstOrNull { it.path == cwd }?.remote)

    /** Accounts a task here could start on: a GitHub project, and a key on some paired server. */
    val sandboxChoices: List<String> get() = if (slug == null) emptyList() else store.sandboxes.connected

    /** The account this project's next task starts on, or null for the picked machine. A pick from before several accounts names a provider, its first account's id. */
    val sandbox: String? get() = project?.let { sandboxPicks[it] }?.takeIf { it in sandboxChoices }

    fun pickSandbox(account: String?) {
        val name = project ?: return
        sandboxPicks = if (account == null) sandboxPicks - name else sandboxPicks + (name to account)
        writeMap("sandboxes", sandboxPicks)
    }

    val projectChoice: ProjectChoice?
        get() = projectChoices.firstOrNull { it.name == project && it.path == cwd } ?: projectChoices.firstOrNull { it.name == project && it.path == null }

    private val modelsKey get() = "${server.orEmpty()}|$harness"
    val list: List<Model> get() = models[modelsKey].orEmpty()
    val model: Model? get() = list.firstOrNull { it.id == modelId }
    val effort: String? get() = model?.let { Picks.usableEffort(it, effortPicks[modelId]) } ?: effortPicks[modelId]
    val available: List<AgentAvailability> get() = server?.let { agents[it] }.orEmpty()
    private val agent get() = available.firstOrNull { it.harness == harness }
    val stanceLabel: String get() = Picks.stances.firstOrNull { it.first == Picks.stanceFor(harness, stance) }?.second ?: "Auto"

    val ready: Boolean
        get() {
            // An unread availability lets Start stand: `send_msg` refuses a missing agent itself, in words.
            val agentOk = agent?.available == true || server?.let { agentsFailed[it] } == true
            val modelsOk = models[modelsKey] != null || modelsFailed[modelsKey] == true
            return !sending && (hasText || files.isNotEmpty()) && store.trays.ready(NEW_SESSION, uploadTo) && (cwd != null || attach != null) && !attachBlocked && agentOk && modelsOk
        }

    fun aim(at: Bot, on: String) { bot = on to at }

    /** What the agent runs on, as `send_msg` and `prewarm_session` both take it: a warm agent is only used by a send that matches it. */
    private val agentArgs: JsonObject
        get() = jsonOf(
            "harness" to harness,
            "model" to modelId,
            "effort" to effort,
            "permissionMode" to Picks.stanceFor(harness, stance),
            "fast" to (fast && Picks.offersFast(harness, model)),
        )

    val prewarm = Prewarm(store.scope) { server, cmd, args -> store.call(server, cmd, args) }

    /**
     * What typing or dictating a new task warms an agent for; null where the task starts somewhere
     * not there yet (a sandbox, a clone), in a bot's folder, or on picks not read yet. Its worktree
     * holds none, and a server from before it knew that is asked nothing.
     */
    val warmPicks: WarmPicks?
        get() {
            val server = server ?: return null
            val cwd = cwd ?: return null
            if (bot != null || attach != null || sandbox != null) return null
            if (agent?.available != true || models[modelsKey] == null) return null
            if (worktree && (draftBase != null || olderThan(store.release(server), WORKTREE_WARM_SINCE))) return null
            return WarmPicks(server, cwd, worktree, agentArgs)
        }

    /** The saved draft the dock holds, by server and id: dropped once its text goes somewhere else. */
    var draftId by mutableStateOf<Pair<String, String>?>(null)
        private set
    /** The open draft's own folder and `--base`, kept exactly until another pick moves them. */
    private var draftFolder by mutableStateOf<String?>(null)
    private var draftBase by mutableStateOf<String?>(null)
    /** The repo a draft saved on a machine without it names, where no connected machine holds it to say. */
    private var draftRemote by mutableStateOf<String?>(null)

    /** The dock's words were discarded: the draft they came from stays saved, and nothing here drops it later. */
    fun forgetDraft() {
        draftId = null
        leavePlace()
    }

    /** Another machine or project was picked: the draft's folder and its `--base` belong to where it was saved, not there. */
    private fun leavePlace() {
        draftFolder = null
        draftBase = null
        draftRemote = null
    }

    /** Fills the dock from a saved draft, on its own picks. iOS's `NewTask.open`. */
    fun open(draft: DraftItem, on: String) {
        bot = null
        text = draft.prompt
        store.trays.move(draftFiles(on, draft.id), NEW_SESSION)
        draftId = on to draft.id
        draft.project?.let { projectName = it }
        // Saved on a machine without its project: no folder yet, so it opens as that machine's attach pick.
        val remote = draft.projectPath?.takeIf { it.startsWith(ATTACH_PICK) }?.removePrefix(ATTACH_PICK)
        projectPath = draft.projectPath.takeIf { remote == null }
        draftFolder = projectPath
        draftBase = draft.base
        draftRemote = remote
        pickedServer = on
        draft.harness?.let { useHarness(it) }
        draft.model?.let { m ->
            pickModel(m)
            draft.effort?.let { pickEffort(it) }
        }
        draft.permissionMode?.let { stance = it }
        draft.fast?.let { fast = it }
        draft.useWorktree?.let { worktree = it }
    }

    /**
     * The draft a start or save began from goes once its text has gone somewhere else — that one,
     * taken before the request, never whichever is open by the time it answers.
     */
    private suspend fun dropDraft(d: Pair<String, String>?) {
        d ?: return
        if (draftId == d) forgetDraft()
        runCatching { store.call(d.first, "delete_draft", jsonOf("id" to d.second)) }
        store.draftsRevision++
    }

    fun pickServer(id: String?) {
        // The project on screen may only be the old server's fallback, never saved: pinned, it follows onto a server without it.
        if (bot == null) project?.let { if (it != projectName) { projectName = it; prefs.edit().putString("project", it).apply() } }
        bot = null
        failure = null
        leavePlace()
        pickedServer = id
        projectPath = null
        prefs.edit().putString("server", id).apply()
    }

    fun pick(choice: ProjectChoice) {
        failure = null
        leavePlace()
        // The menu lists the bot's machine's projects, so leaving the bot stays on that machine.
        bot?.let { pickServer(it.first) }
        bot = null
        projectName = choice.name
        projectPath = choice.path
        prefs.edit().putString("project", choice.name).apply()
    }

    /** After an attach, the project just added is the pick. */
    fun pickProject(name: String?) {
        failure = null
        leavePlace()
        projectName = name
        projectPath = null
        prefs.edit().putString("project", name).apply()
    }

    fun pickHarness(h: String) { useHarness(h); prefs.edit().putString("harness", h).apply() }
    /** Its model with it, ahead of any list: the old agent's must never go out under the new agent's name. */
    private fun useHarness(h: String) {
        harness = h
        modelId = keptModel(h)
    }

    private fun keptModel(h: String) = Picks.usableModel(list, modelPicks[h] ?: Picks.defaultModel[h].orEmpty(), h)

    fun pickStance(s: String) { stance = s; prefs.edit().putString("stance", s).apply() }
    fun pickFast(on: Boolean) { fast = on; prefs.edit().putBoolean("fast", on).apply() }
    fun pickWorktree(on: Boolean) { worktree = on; prefs.edit().putBoolean("worktree", on).apply() }

    fun pickModel(id: String) {
        modelId = id
        modelPicks = modelPicks + (harness to id)
        writeMap("models", modelPicks)
    }

    fun pickEffort(level: String) {
        effortPicks = effortPicks + (modelId to level)
        writeMap("efforts", effortPicks)
    }

    /** Drops what was read of `harness` on the picked machine, so the next [load] asks again: a sign-in moves both. */
    fun forget(harness: String) {
        val server = server ?: return
        agents.remove(server)
        models.remove("$server|$harness")
    }

    /** What the picks need from the machine they point at: its agents and this agent's models, read once per machine and agent. */
    suspend fun load() {
        val server = server ?: return
        attach?.let { checkAccess(it.server, it.slug) }
        if (agents[server] == null) {
            val read = runCatching { decodeList<AgentAvailability>(store.call(server, "agent_availability")) }.getOrNull()?.also(Picks::learn)
            if (read != null) { agents[server] = read; agentsFailed.remove(server) } else agentsFailed[server] = true
        }
        // A machine without the remembered agent starts on one it has; with only one, no picker shows to fix it.
        // Only while that machine is still the pick: a late answer for another must not move this one's agent.
        val known = agents[server]
        if (server == this.server && known != null && known.none { it.harness == harness && it.available }) {
            known.firstOrNull { it.available }?.let { pickHarness(it.harness) }
        }
        // Taken before the read: the picks can move to another machine while it is out.
        val harness = harness
        val key = "$server|$harness"
        if (models[key] == null) {
            runCatching { decodeList<Model>(store.call(server, "list_models", jsonOf("harness" to harness))) }
                .onSuccess { models[key] = it; modelsFailed.remove(key) }
                .onFailure { modelsFailed[key] = true }
        }
        if (harness == this.harness) modelId = keptModel(harness)
        store.sandboxes.readUnread()
    }

    /**
     * A task with `prompt` in `cwd` on `server`, on the dock's agent and stance, the desktop's
     * `startBaseFix`. Its model and effort only where the dock points at that server; the dock's own words stay.
     */
    suspend fun startWith(server: String, cwd: String, prompt: String): SessionKey {
        val same = server == this.server
        val id = UUID.randomUUID().toString().lowercase()
        val reply = store.call(server, "send_msg", jsonOf(
            "sessionId" to id,
            "prompt" to prompt,
            "attachmentPaths" to emptyList<String>(),
            "harness" to harness,
            "model" to (if (same) modelId.ifEmpty { null } else null),
            "effort" to (if (same) effort else null),
            "permissionMode" to Picks.stanceFor(harness, stance),
            "fast" to false,
            "cwd" to cwd,
            "branch" to null,
            "useWorktree" to worktree,
            "worktreeName" to null,
            "baseRef" to null,
            "isNewSession" to true,
            *sentFrom(),
        ))
        decodeOrNull<SessionItem>(reply["snapshot"])?.let { store.created(server, it) }
        return SessionKey(server, id)
    }

    /** The desktop's `carryAgent`: an added agent goes onto the task's fresh machine, whose server checks it is the same one. */
    private suspend fun carryAgent(harness: String, from: String, to: String) {
        if (!harness.startsWith("acp:") || from == to) return
        val id = harness.removePrefix("acp:")
        val agent = (store.call(from, "acp_agents") as? kotlinx.serialization.json.JsonArray)
            ?.firstOrNull { (it as? kotlinx.serialization.json.JsonObject)?.get("id")?.let { v -> (v as? kotlinx.serialization.json.JsonPrimitive)?.content } == id }
            ?: return
        store.call(to, "acp_agent_adopt", jsonOf("agent" to agent))
    }

    /** The argument set `useSessions.ts` sends for a new session, stance and fast narrowed to what this agent and model honour. */
    suspend fun start(): SessionKey? = store.outlive { startNow() }

    /** The last draft save's id and words: the same words again save over it, since that save may have landed. */
    private var saving: Pair<String, String>? = null

    private suspend fun startNow(): SessionKey? {
        var server = server ?: return null
        val attach = attach
        var cwd = cwd ?: attach?.let { "" } ?: return null
        if (!ready) return null
        sending = true
        failure = null
        val sent = text
        val files = files
        val opened = draftId
        val sandbox = sandbox
        val slug = slug
        // By repo where there is one: a clone the first try made moves the folder.
        val what = (listOf(server, slug ?: cwd, harness, sandbox, sent) + files.map { it.id }).joinToString("\n")
        suspend fun started(key: SessionKey): SessionKey {
            // Before anything can drop it: the task has the warm agent now.
            if (bot == null && sandbox == null) prewarm.taken()
            bot = null
            dropDraft(opened)
            // Words added while the start was out were never sent, so they stay.
            if (text == sent) text = ""
            store.trays.wentOut(NEW_SESSION, key.server, files, emptySet())
            return key
        }
        return try {
            store.startedBefore(PAGE, what, if (bot == null) "task" else "chat")?.let { return started(it) }
            // A sandbox task runs on a machine of its own, made and cloned first: the desktop's `placeTask`.
            if (sandbox != null && slug != null) {
                val origin = server
                try {
                    val (machine, path) = store.sandboxes.place(sandbox, slug) { placing = it }
                    server = machine
                    cwd = path
                } finally {
                    placing = null
                }
                carryAgent(harness, origin, server)
            } else if (attach != null) {
                // The desktop's attach send: that machine clones the repo through its own `gh`, and the task runs in the clone.
                placing = Sandboxes.Step.Cloning
                try {
                    if (checkAccess(attach.server, attach.slug).blocks) throw DrayError("${store.name(server)}'s GitHub can't reach ${attach.slug}.")
                    cwd = try {
                        store.sandboxes.checkout(server, attach.slug)
                    } catch (e: CancellationException) {
                        throw e
                    } catch (e: Exception) {
                        throw DrayError("Couldn't add ${attach.name} to ${store.name(server)}: ${e.message}")
                    }
                    projectPath = cwd
                } finally {
                    placing = null
                }
            }
            val going = store.trays.outgoing(server, sent, files)
            // A sandbox task always gets a worktree, as on the desktop.
            val worktree = (worktree || sandbox != null) && bot == null
            // A draft's `--base`, resolved by the server as `dray session new --base` does.
            val base = if (worktree && sandbox == null) draftBase else null
            val key = store.startNew(PAGE, server, what, branch = base != null) { id ->
                val reply = store.call(server, "send_msg", jsonOf(
                    "sessionId" to id,
                    "prompt" to sent,
                    "attachmentPaths" to going.paths,
                    *agentArgs.toList().toTypedArray(),
                    "cwd" to cwd,
                    "branch" to null,
                    "useWorktree" to worktree,
                    "worktreeName" to null,
                    "baseRef" to base,
                    "isNewSession" to true,
                    *sentFrom(),
                ))
                decodeOrNull<SessionItem>(reply["snapshot"])
            }
            started(key)
        } catch (e: Exception) {
            failure = e.message ?: "The server didn't answer."
            null
        } finally {
            sending = false
        }
    }

    /** Saves the text as a draft in Dray's sidebar, on these picks, and clears it. */
    suspend fun saveDraft(): Boolean = store.outlive { saveNow() }

    private suspend fun saveNow(): Boolean {
        if (sending) return false
        val server = server
        // A draft saved on a machine without its project names the repo; `dray draft start` clones it, as the desktop's does.
        val cwd = cwd ?: attach?.draftPath
        if (server == null || cwd == null || !hasText) {
            failure = "Pick a project first."
            return false
        }
        sending = true
        val saved = text
        val opened = draftId
        val id = saving?.takeIf { it.second == saved }?.first ?: UUID.randomUUID().toString().lowercase()
        saving = id to saved
        return try {
            store.call(server, "create_draft", jsonOf("draft" to jsonOf(
                "id" to id,
                "prompt" to saved,
                "created" to Instant.now().toString(),
                "projectPath" to cwd,
                "harness" to harness,
                "model" to modelId,
                "effort" to effort,
                "permissionMode" to Picks.stanceFor(harness, stance),
                "fast" to (fast && Picks.offersFast(harness, model)),
                "useWorktree" to worktree,
                "base" to draftBase,
            )))
            saving = null
            dropDraft(opened)
            store.draftsRevision++
            if (text == saved) text = ""
            store.trays.move(NEW_SESSION, draftFiles(server, id))
            true
        } catch (e: Exception) {
            failure = e.message ?: "The server didn't answer."
            false
        } finally {
            sending = false
        }
    }


    private companion object {
        /** A saved draft holds words alone, so what was attached waits here for it, as on the desktop. */
        fun draftFiles(server: String, id: String) = SessionKey(server, "draft-$id")
        const val PAGE = "new"
        const val ACCESS_FRESH_MS = 30_000L
        /** The release `prewarm_session` learned to start no agent for a worktree in: the desktop's `SINCE.boatWarm`. */
        const val WORKTREE_WARM_SINCE = "0.28.0"
    }

    private fun readMap(key: String): Map<String, String> =
        prefs.getString(key, null)?.let { runCatching { wireJson.decodeFromString(mapSerializer, it) }.getOrNull() }.orEmpty()

    private fun writeMap(key: String, value: Map<String, String>) =
        prefs.edit().putString(key, wireJson.encodeToString(mapSerializer, value)).apply()
}

/** A task saved for later, as `drafts.json` holds it: only what a row draws and the dock reopens. */
@kotlinx.serialization.Serializable
data class DraftItem(
    val id: String,
    val prompt: String = "",
    val projectPath: String? = null,
    val created: String? = null,
    val harness: String? = null,
    val model: String? = null,
    val effort: String? = null,
    val permissionMode: String? = null,
    val fast: Boolean? = null,
    val useWorktree: Boolean? = null,
    /** Where the worktree starts: `dray draft new --base`'s branch or ref. */
    val base: String? = null,
) {
    val title: String get() = prompt.lineSequence().firstOrNull { it.isNotBlank() } ?: prompt
    val project: String? get() = projectPath?.trimEnd('/')?.substringAfterLast('/')
}
