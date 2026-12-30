package com.yogesh.dray.store

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.yogesh.dray.model.Entry
import com.yogesh.dray.model.HeldAnswers
import com.yogesh.dray.model.Kids
import com.yogesh.dray.model.beginsInside
import com.yogesh.dray.model.kidsByParent
import com.yogesh.dray.model.subtasksOf
import com.yogesh.dray.model.Picks
import com.yogesh.dray.model.ProjectKey
import com.yogesh.dray.model.Run
import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.model.Stage
import com.yogesh.dray.model.Transcript
import com.yogesh.dray.model.pickMark
import com.yogesh.dray.model.sessionBranch
import com.yogesh.dray.model.stageRuns
import com.yogesh.dray.net.ConnState
import com.yogesh.dray.net.Connection
import com.yogesh.dray.net.http
import com.yogesh.dray.net.exposesPassphrase
import com.yogesh.dray.net.Network
import com.yogesh.dray.net.connectionFailure
import com.yogesh.dray.net.socketUrl
import com.yogesh.dray.push.Push
import com.yogesh.dray.wire.AgentEvent
import com.yogesh.dray.wire.BackgroundTask
import com.yogesh.dray.wire.Bot
import com.yogesh.dray.wire.DeletedEvent
import com.yogesh.dray.wire.DrayError
import com.yogesh.dray.wire.Payload
import com.yogesh.dray.wire.PrMark
import com.yogesh.dray.wire.OpenQuestion
import com.yogesh.dray.wire.Project
import com.yogesh.dray.wire.QueueChanged
import com.yogesh.dray.wire.Queued
import com.yogesh.dray.wire.ReplyRef
import com.yogesh.dray.wire.ServingEvent
import com.yogesh.dray.wire.SessionItem
import com.yogesh.dray.wire.Sharing
import com.yogesh.dray.wire.Snapshot
import com.yogesh.dray.wire.StatusEvent
import com.yogesh.dray.wire.TitleEvent
import com.yogesh.dray.wire.VaultStatus
import com.yogesh.dray.wire.WakeRoute
import com.yogesh.dray.wire.decodeList
import com.yogesh.dray.wire.decodeOrNull
import com.yogesh.dray.wire.get
import com.yogesh.dray.wire.jsonOf
import com.yogesh.dray.wire.sentFrom
import com.yogesh.dray.wire.str
import com.yogesh.dray.wire.wireJson
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.Transient
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.builtins.MapSerializer
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.io.File
import java.net.URLEncoder
import java.security.MessageDigest
import java.util.UUID

@Serializable
data class Server(
    val id: String,
    val name: String,
    val url: String,
    /** The phone's own switch: off, it neither connects nor shows the server's tasks. Never sent. */
    val on: Boolean = true,
    /** A machine reached through a paired server that shares its list (#847). Never saved. */
    @Transient val via: Via? = null,
)

/** A relayed server's way in: the paired server it goes through, whose token it uses, and its id there. */
data class Via(val parent: String, val machine: String) {
    val key: String get() = "$parent/$machine"
}

/** A relayed machine's id, the same on every launch so its transcripts survive a reconnect. */
private fun relayedId(parent: String, machine: String): String {
    val d = MessageDigest.getInstance("SHA-256").digest("$parent/$machine".toByteArray())
    val msb = d.take(8).fold(0L) { a, b -> (a shl 8) or (b.toLong() and 0xff) }
    val lsb = d.drop(8).take(8).fold(0L) { a, b -> (a shl 8) or (b.toLong() and 0xff) }
    return UUID(msb, lsb).toString().uppercase()
}

/**
 * What a server's welcome names it by, from the token the phone holds for it: `server_id` in
 * serve.rs and `serverId` in Store.swift, which must hash it the same way.
 */
fun serverId(token: String): String =
    MessageDigest.getInstance("SHA-256").digest("dray-server\u0000$token".toByteArray()).take(8).joinToString("") { "%02x".format(it) }

/**
 * The paired server a shared machine is held back for (#1404): one paired directly, holding the
 * token the copy's welcome hashes, and not failing. One switched off still counts, so its copy
 * through another server stays away too (#2177); a server down but on lets its copy back.
 */
internal fun twinOf(via: Via, identity: String?, servers: List<Server>, unreachable: Set<String>, directId: (String) -> String?): String? {
    if (identity == null) return null
    return servers.firstOrNull {
        it.via == null && it.id != via.parent && (!it.on || it.id !in unreachable) && directId(it.id) == identity
    }?.id
}

/** Whether a server's share list draws rows: an off server's is kept for when it comes back, and draws nothing meanwhile (#2177). */
internal fun drawsShares(parent: Server): Boolean = parent.via == null && parent.on

/** Every machine shared by a server that draws its shares: an off server's kept list offers no copy to come back. */
internal fun drawnShares(shared: Map<String, List<Sharing.Machine>>, servers: List<Server>): List<Via> =
    shared.filterKeys { p -> servers.any { it.id == p && drawsShares(it) } }.flatMap { (p, ms) -> ms.map { Via(p, it.id) } }

/** One address however it was typed: `http`, a missing scheme, case or a trailing slash. */
private fun address(url: String) = (socketUrl(url) ?: url).lowercase().trim('/')

/** The order held transcripts are read again in after a drop: the chat on screen, then the newest moved. */
internal fun catchUpOrder(keys: Set<SessionKey>, viewing: SessionKey?, modified: (SessionKey) -> String?): List<SessionKey> =
    keys.sortedWith(compareByDescending<SessionKey> { it == viewing }.thenByDescending { modified(it).orEmpty() })

/** One folder however it was written: a bot's path and its chat's cwd differ by a trailing slash at most. */
fun samePath(a: String, b: String) = a.trim('/') == b.trim('/')

/**
 * Every server's sessions, merged, and what the phone holds about each: the iOS app's
 * `Store`, ported. Everything here is touched on the main thread.
 */
class Store(private val context: Context) {
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val prefs = context.getSharedPreferences("store", Context.MODE_PRIVATE)
    private val secrets = Secrets(context)
    // Not `cacheDir`, which the system clears under pressure: a machine asleep then has nothing to draw.
    private val cache = Cache(File(context.noBackupFilesDir, "dray"))
    /** Each Cloud machine's way to be woken, by server id, from its last welcome (`WakeRoute`). */
    private val wakeRoutes = mutableMapOf<String, WakeRoute>().apply {
        prefs.getString("wakeRoutes", null)?.let { runCatching { putAll(wireJson.decodeFromString(wakeRoutesSerializer, it)) } }
    }

    var servers by mutableStateOf(listOf<Server>())
        private set
    val serverState = mutableStateMapOf<String, ConnState>()
    var items by mutableStateOf(mapOf<SessionKey, SessionItem>())
        private set
    val transcripts = mutableStateMapOf<SessionKey, Transcript>()
    val asks = mutableStateMapOf<SessionKey, List<AgentEvent>>()
    val queued = mutableStateMapOf<SessionKey, List<Queued>>()
    /** Counts the phone's own sends per session: a send brings its chat back to the bottom. */
    val sends = mutableStateMapOf<SessionKey, Int>()
    /** Counts `session_changed` per session, so a send can tell whether the server already spoke for it. */
    private val announced = mutableMapOf<SessionKey, Int>()
    /** Counts `queue_changed` per session, the same way. */
    internal val queueMoves = mutableMapOf<SessionKey, Int>()
    var projects by mutableStateOf(mapOf<String, List<Project>>())
        private set
    /** Each repo's PR marks by branch, as `pr_marks` last answered. */
    val marks = mutableStateMapOf<ProjectKey, Map<String, PrMark>>()
    /** Each session's unsent reply, kept across leaving the screen. */
    val drafts = mutableStateMapOf<SessionKey, String>()
    /** What is attached to each of them: Trays.kt. */
    val trays by lazy { Trays(this, context) }
    /** What each composer replies to, sent with its next message: Questions.kt. Not kept past a launch. */
    val replies = mutableStateMapOf<SessionKey, ReplyRef>()
    /** Each session's open questions (#1937), as its server last said: Questions.kt. */
    val questions = mutableStateMapOf<SessionKey, List<OpenQuestion>>()
    /** Each session's suggested next prompt, the reply dock's ghost: Suggestions.kt. */
    val suggestions = mutableStateMapOf<SessionKey, String>()
    private var shownError by mutableStateOf<String?>(null)
    /** An action's failure, for the toast. One being offline explains is left out: the offline line says it already. */
    var lastError: String?
        get() = shownError
        set(value) {
            if (value == null || online || !connectionFailure(value)) shownError = value
        }
    /** False while the phone reaches no internet, captive portal included, which every server shares. */
    var online by mutableStateOf(true)
        private set
    private lateinit var network: Network
    /** A server that connected and then failed to read its sessions. */
    val loadErrors = mutableStateMapOf<String, String>()
    /** A transcript that could not be read with nothing of it held yet. */
    val transcriptErrors = mutableStateMapOf<SessionKey, String>()
    /** Transcripts a server read has landed for since launch. */
    var serverRead by mutableStateOf(setOf<SessionKey>())
        internal set
    /** An older page that could not be read; the newer turns stay on screen. */
    val olderErrors = mutableStateMapOf<SessionKey, String>()
    var olderLoading by mutableStateOf(setOf<SessionKey>())
        private set
    val tasks = mutableStateMapOf<SessionKey, List<BackgroundTask>>()
    /** The ports a session serves where servers are all its background work is (`session_serving`). */
    val serving = mutableStateMapOf<SessionKey, List<Int>>()
    /** Each server's bots: their chats are theirs, never task rows. */
    var bots by mutableStateOf(mapOf<String, List<Bot>>())
        private set
    /** Servers whose index and bots were read this launch: before that, an empty list is one not read yet. */
    var listed by mutableStateOf(setOf<String>())
        private set
    var botsRead by mutableStateOf(setOf<String>())
        private set
    /** Servers whose list this launch drew from the cache before any read. */
    var cached by mutableStateOf(setOf<String>())
        private set
    /** Servers down long enough to say so, or refused outright. A quick drop says nothing. */
    var lost by mutableStateOf(setOf<String>())
        private set
    /**
     * Servers whose word on what is running still stands: their list was read this launch and they
     * are not `lost` since. A cached or dropped row can say `in_progress` for good (#2888).
     */
    var vouched by mutableStateOf(setOf<String>())
        private set
    /** Calls whose last read failed: a cut row draws nothing of its own, so it says so instead. */
    var callErrors by mutableStateOf(mapOf<SessionKey, Set<String>>())
        private set
    /** A clone's latest progress line per server and repo, while Attach project waits on it. */
    val cloneProgress = mutableStateMapOf<String, Map<String, String>>()

    /** Bot chats' previews, stall cards and pending agent picks: StoreBots.kt. */
    val botState = BotState()
    val lostCalls = LostCalls()

    /** The pull requests and issues pages' last reads, drawn at once when either opens. */
    val pulls by lazy { PullsModel(this, cache) }
    val issues by lazy { IssuesModel(this, cache, prefs) }
    /** The reader's sandbox accounts, on whichever paired server holds each key. */
    val sandboxes by lazy { Sandboxes(this) }

    /** A server came up: push hands it this phone's handle, and presence says again what is on screen. */
    val onConnected = mutableListOf<(String) -> Unit>()
    /** A server is about to be removed, while its token can still be read. */
    var onRemoving: (Server) -> Unit = {}

    private val connections = mutableMapOf<String, Connection>()
    private val statuses = mutableMapOf<SessionKey, StatusEvent>()
    /** When each repo's held marks were asked for: the merge card's settle wait is measured from it. */
    internal val marksAt = mutableMapOf<ProjectKey, Long>()
    private val marking = mutableSetOf<ProjectKey>()
    private val downSince = mutableMapOf<String, Long>()
    private val reading = mutableSetOf<String>()
    /** Transcripts opened while their server was down, read once it connects. */
    private val waiting = mutableSetOf<SessionKey>()
    /** Held transcripts not yet read again since their server came back. */
    private val stale = mutableSetOf<SessionKey>()
    /** Chats read since their server last connected, which hold everything said there. */
    private val current = mutableSetOf<SessionKey>()
    private val callAsks = mutableMapOf<SessionKey, MutableSet<String>>()
    private val callBatch = mutableMapOf<SessionKey, MutableSet<String>>()
    private var listSaving = false

    /** What each paired server last shared, so a copy held back comes back without asking it again. */
    private val shared = mutableMapOf<String, List<Sharing.Machine>>()
    /** Each shared machine's `identity` by `Via.key`, kept across launches so a copy is held back before it ever connects. */
    private val copyIds = mutableStateMapOf<String, String>().apply {
        prefs.getString("copyIds", null)?.let { runCatching { putAll(wireJson.decodeFromString(copyIdsSerializer, it)) } }
    }
    /** Paired servers' `identity`, hashed from their tokens once. */
    private val directIds = mutableMapOf<String, String>()
    /** Paired servers down long enough to count as failing, which lets their copies back. Coming to the front clears `lost`, never this. */
    private val unreachable = mutableSetOf<String>()
    /** A held-back copy's id and the paired server shown in its place, both ways, so an alert tagged with either still lands. */
    private val standIns = mutableMapOf<String, String>()

    fun read(id: String) = id in listed && id in botsRead
    fun known(id: String) = id in cached || read(id)

    init {
        prefs.getString("servers", null)?.let { saved ->
            servers = runCatching { wireJson.decodeFromString(ListSerializer(Server.serializer()), saved) }.getOrDefault(emptyList())
        }
        for (s in servers) if (s.on) start(s)
        watchNetwork()
    }

    private fun watchNetwork() {
        network = Network(context, scope) { up, wake ->
            online = up
            if (!up && shownError?.let(::connectionFailure) == true) shownError = null
            // The network coming back retries every server at once, rather than each sitting out its backoff.
            if (wake) resume(now = true)
        }
        online = network.online
    }

    // Servers

    val live: List<Server> get() = covered.let { c -> servers.filter { it.on && it.id !in c } }

    /**
     * Paired servers shown through a sharing Mac instead, while they are unreachable themselves
     * (#1404): their own rows are the last read's, and would draw every session twice.
     */
    val covered: Set<String>
        get() {
            val shown = servers.mapNotNull { s -> s.via?.let { copyIds[it.key] } }.toSet()
            if (shown.isEmpty()) return emptySet()
            return servers.filter { it.via == null && directId(it.id) in shown }.map { it.id }.toSet()
        }

    /** The server an alert tagged `id` now goes to: a copy held back answers as its paired server, and back. */
    fun shownAs(id: String): String =
        if (servers.any { it.id == id }) id else standIns[id]?.takeIf { s -> servers.any { it.id == s } } ?: id

    private fun directId(id: String): String? = directIds[id] ?: secrets.get(id)?.let(::serverId)?.also { directIds[id] = it }

    private fun twin(via: Via): String? = twinOf(via, copyIds[via.key], servers, unreachable, ::directId)

    /** Brings every share back in line after a paired server came, went or changed state. */
    private fun reshare() {
        for ((parent, machines) in shared.toMap()) share(parent, machines)
    }

    private fun saveCopyIds() {
        prefs.edit().putString("copyIds", wireJson.encodeToString(copyIdsSerializer, copyIds.toMap())).apply()
    }

    fun connection(server: String): Connection? = connections[server]
    fun name(of: String): String = servers.firstOrNull { it.id == of }?.name ?: "Server"
    fun token(server: String): String? = secrets.get(servers.firstOrNull { it.id == server }?.via?.parent ?: server)

    /** The saved server this address or token names: a token is the server's own, so either matching is the same machine. */
    fun saved(url: String, token: String): Server? =
        servers.firstOrNull { it.via == null && (address(it.url) == address(url) || secrets.get(it.id) == token) }

    /** Adds a server, or where it is already saved, takes the new address and token and turns it on. */
    fun addServer(name: String, url: String, token: String) {
        val held = saved(url, token)
        if (held != null) {
            if (address(held.url) == address(url)) {
                if (secrets.get(held.id) != token) updateToken(held.id, token)
                return setServerOn(held.id, true)
            }
            // A tunnel that restarted keeps its token and moves: reconnect, same id, at the new address.
            drop(held.id)
            val moved = held.copy(url = url, on = true)
            servers = servers.map { if (it.id == held.id) moved else it }
            secrets.set(held.id, token)
            directIds.remove(held.id)
            save()
            start(moved)
            return reshare()
        }
        val s = Server(UUID.randomUUID().toString().uppercase(), name, url)
        secrets.set(s.id, token)
        servers = servers + s
        save()
        start(s)
        // Its copy through a Mac goes now, not once it connects: until it fails it is the way in.
        reshare()
    }

    fun removeServer(s: Server) {
        // A copy coming back in its place takes the push handle over on that same server; unregistering
        // would race its registering, and the server drops a handle whatever tag it was given under.
        val heldFor = drawnShares(shared, servers).filter { twin(it) == s.id }
        if (heldFor.isEmpty()) onRemoving(s)
        for (gone in servers.filter { it.via?.parent == s.id }) onRemoving(gone)
        forget(s.id)
        secrets.delete(s.id)
        directIds.remove(s.id)
        if (copyIds.keys.removeAll { it.startsWith("${s.id}/") }) saveCopyIds()
        heldFor.firstOrNull()?.let { standIns[s.id] = relayedId(it.parent, it.machine) }
        save()
        // Only copies held back for this server come back: twin() asks each who it is held for.
        reshare()
    }

    fun renameServer(id: String, name: String) {
        servers = servers.map { if (it.id == id) it.copy(name = name) else it }
        save()
    }

    /** Off drops the connection and all held of it; on connects afresh and reads everything again. */
    fun setServerOn(id: String, on: Boolean) {
        val s = servers.firstOrNull { it.id == id } ?: return
        if (s.on == on) return
        val next = s.copy(on = on)
        servers = servers.map { if (it.id == id) next else it }
        save()
        if (on) start(next) else drop(id)
        reshare()
    }

    /** A new token for a server whose old one was refused, tried at once. */
    fun updateToken(id: String, token: String) {
        secrets.set(id, token)
        directIds.remove(id)
        connections[id]?.update(token)
        for (s in servers) if (s.via?.parent == id) connections[s.id]?.update(token)
        reshare()
    }

    private fun save() {
        prefs.edit().putString("servers", wireJson.encodeToString(ListSerializer(Server.serializer()), servers.filter { it.via == null })).apply()
    }

    private fun forget(id: String) {
        val gone = setOf(id) + servers.filter { it.via?.parent == id }.map { it.id }
        drop(id)
        transcripts.keys.filter { it.server in gone }.forEach { transcripts.remove(it) }
        servers = servers.filter { it.id != id }
        // Off keeps its list for when it comes back (#2177); only removing a server forgets it.
        shared.remove(id)
        gone.forEach { cache.forget(it) }
        keepWakeRoute(id, null)
    }

    /** Transcripts stay: a session left open across off and on is reloaded by `connected`. */
    private fun drop(id: String) {
        for (s in servers.filter { it.via?.parent == id }) {
            drop(s.id)
            servers = servers.filter { it.id != s.id }
        }
        connections.remove(id)?.stop()
        serverState.remove(id)
        vaults.remove(id)
        items = items.filterKeys { it.server != id }
        asks.keys.filter { it.server == id }.forEach { asks.remove(it) }
        marks.keys.filter { it.server == id }.forEach { marks.remove(it) }
        marksAt.keys.removeAll { it.server == id }
        botState.held.remove(id)
        tasks.keys.filter { it.server == id }.forEach { tasks.remove(it) }
        serving.keys.filter { it.server == id }.forEach { serving.remove(it) }
        queued.keys.filter { it.server == id }.forEach { queued.remove(it) }
        projects = projects - id
        bots = bots - id
        loadErrors.remove(id)
        listed = listed - id
        vouched = vouched - id
        botsRead = botsRead - id
        cached = cached - id
        lost = lost - id
        downSince.remove(id)
        unreachable.remove(id)
    }

    /**
     * Coming back to the front reconnects, and probes a socket still reading connected, which may be
     * dead without knowing it. `now` also asks servers that stopped, as a Retry does.
     */
    fun resume(now: Boolean = false) {
        for ((id, state) in serverState.toMap()) {
            if (state == ConnState.Connected || state is ConnState.Failed) continue
            lost = lost - id
            downSince.remove(id)
            track(id, state)
        }
        for (c in connections.values) if (now) c.retryNow() else c.resume()
    }

    private fun track(id: String, state: ConnState) {
        when (state) {
            ConnState.Connected -> {
                downSince.remove(id)
                lost = lost - id
                if (unreachable.remove(id)) reshare()
            }
            // Waiting cannot fix a refused token or a version apart.
            is ConnState.Failed -> failing(id)
            else -> {
                if (downSince[id] != null) return
                val since = System.currentTimeMillis()
                downSince[id] = since
                scope.launch {
                    delay(LOST_AFTER_MS)
                    if (downSince[id] == since) failing(id)
                }
            }
        }
    }

    /** Down long enough to say so: a paired server's copy through a Mac comes back in its place. */
    private fun failing(id: String) {
        lost = lost + id
        vouched = vouched - id
        for (key in waiting) if (key.server == id) unheld(key)
        if (servers.any { it.id == id && it.via == null } && unreachable.add(id)) reshare()
    }

    /** One server's Retry: reconnect where it is down, re-read where it is up. */
    fun retry(server: String) {
        if (serverState[server] == ConnState.Connected) scope.launch { loadIndex(server) } else connections[server]?.retryNow()
    }

    suspend fun refresh() = outlive {
        for (s in servers.filter { serverState[it.id] == ConnState.Connected }) {
            loadShared(s.id)
            loadIndex(s.id)
            loadProjects(s.id)
            loadMarks(s.id, force = true)
        }
    }

    /** A command on one server, for a screen reading what the store does not hold. */
    suspend fun call(server: String, cmd: String, args: JsonObject = JsonObject(emptyMap()), timeoutMs: Long = 60_000): JsonElement {
        val c = connections[server] ?: throw DrayError("Not connected")
        if (exposesPassphrase(c.url, args["passphrase"].str)) throw DrayError(
            "${name(server)} is reached over an unencrypted address, so its vault passphrase can't be sent. Connect over Tailscale or Remote access.",
        )
        return c.call(cmd, args, timeoutMs).ok
    }

    private fun start(s: Server) {
        // No token saved connects anyway: the server refuses it, which draws as a refused token.
        val token = secrets.get(s.via?.parent ?: s.id) ?: ""
        val c = Connection(s.id, s.url, token, scope) { online }
        c.via = s.via?.machine
        c.onState = { state ->
            serverState[s.id] = state
            track(s.id, state)
            current.removeAll { it.server == s.id }
            // A server that stopped answering may be this phone's network, not the server.
            if (state is ConnState.Waiting && ::network.isInitialized) network.suspect()
            if (state == ConnState.Connected) scope.launch { connected(s.id) }
        }
        c.onEvent = { name, frame -> handle(s.id, name, frame) }
        connections[s.id] = c
        restoreList(s.id)
        c.resume()
    }

    /**
     * Brings `parent`'s relayed servers in line with what it shares, bar a machine the phone also
     * pairs directly (#1404): that copy is held back while the direct way works, which it does
     * with the Mac off too, and while the direct one is switched off (#2177).
     */
    private fun share(parent: String, machines: List<Sharing.Machine>) {
        val p = servers.firstOrNull { it.id == parent && it.via == null } ?: return
        shared[parent] = machines
        if (!drawsShares(p)) return
        for (s in servers.filter { it.via?.parent == parent }) {
            val via = s.via ?: continue
            if (machines.none { it.id == via.machine }) forget(s.id) else twin(via)?.let { hold(s, it) }
        }
        for (m in machines) {
            val id = relayedId(parent, m.id)
            val twin = twin(Via(parent, m.id))
            if (twin != null) {
                standIns[id] = twin
                continue
            }
            if (servers.any { it.id == id }) {
                servers = servers.map { if (it.id == id) it.copy(name = m.name) else it }
                continue
            }
            val s = Server(id, m.name, p.url, via = Via(parent, m.id))
            // Listed under the server it goes through.
            val after = servers.indexOfLast { it.id == parent || it.via?.parent == parent }
            servers = servers.toMutableList().apply { add(after + 1, s) }
            start(s)
        }
    }

    /**
     * Takes a copy off the list for `twin`. A copy that connected handed the phone's push handle
     * to that same server under its own tag, and the server keeps one tag per handle, so the twin
     * takes it back rather than the copy unregistering, which would drop the twin's too.
     */
    private fun hold(s: Server, twin: String) {
        val wasUp = serverState[s.id] == ConnState.Connected
        forget(s.id)
        standIns[s.id] = twin
        standIns.remove(twin)
        if (wasUp && serverState[twin] == ConnState.Connected) onConnected.forEach { it(twin) }
    }

    /** The CLI release a server's welcome named, where it named one; the Mac app's server names its app version instead. */
    fun release(server: String): String? = connections[server]?.welcome?.takeIf { !it.isApp }?.release

    /**
     * Machine `machine` of paired server `parent`, once it is shared here and connected: a sandbox
     * that server just made for a task. Its `machines_shared` usually lands first; the share list
     * is read again every few seconds in case that was missed.
     */
    suspend fun awaitShared(parent: String, machine: String, timeoutMs: Long = 90_000): String {
        val id = relayedId(parent, machine)
        val end = System.currentTimeMillis() + timeoutMs
        var asked = 0L
        while (System.currentTimeMillis() < end) {
            if (serverState[id] == ConnState.Connected) return id
            // A copy held back for a direct pairing of the same machine is reached through that one.
            standIns[id]?.let { twin -> if (serverState[twin] == ConnState.Connected) return twin }
            if (System.currentTimeMillis() - asked > 5_000) {
                asked = System.currentTimeMillis()
                loadShared(parent)
            }
            delay(300)
        }
        throw DrayError("its machine never answered here")
    }

    private suspend fun loadShared(server: String) {
        if (servers.firstOrNull { it.id == server }?.via != null) return
        // A server from before sharing answers `unknown command`, and shares nothing.
        val sharing = runCatching { decodeOrNull<Sharing>(call(server, "share_machines")) }.getOrNull()
        if (sharing != null) share(server, sharing.machines)
    }

    // Cache

    /** What the list last held of a server, so a cold open draws it before any socket is up. */
    private fun restoreList(id: String) {
        if (items.keys.any { it.server == id }) return
        val held = cache.readList(id) ?: return
        items = items + held.items.associateBy { SessionKey(id, it.sessionId) }
        projects = projects + (id to held.projects)
        bots = bots + (id to held.bots)
        cached = cached + id
    }

    /** Writes every live server's list a moment after the last change, off the main thread. */
    private fun keepList() {
        if (listSaving) return
        listSaving = true
        scope.launch {
            delay(2000)
            listSaving = false
            for (s in live) {
                // Only what both reads answered: a launch trusts this file to say which rows are bots.
                if (!read(s.id)) continue
                val held = CachedList(
                    items.filter { it.key.server == s.id && it.value.archived != true }.values.toList(),
                    projects[s.id].orEmpty(), bots[s.id].orEmpty(),
                )
                withContext(Dispatchers.IO) { cache.writeList(s.id, held) }
            }
        }
    }

    private fun putItems(next: Map<SessionKey, SessionItem>) {
        items = next
        keepList()
    }

    internal fun setItem(key: SessionKey, item: SessionItem?) {
        putItems(if (item == null) items - key else items + (key to item))
    }

    /** A session this phone started, put in the list before its `session_created` lands. */
    fun created(server: String, item: SessionItem) {
        // Already announced, the row has heard what came since: a title, or its turn's end.
        if (SessionKey(server, item.sessionId) !in items) setItem(SessionKey(server, item.sessionId), item)
        scope.launch { loadMarks(server, force = false, only = setOf(item.projectPath)) }
    }

    /** The project list an attach or clone answered with. */
    fun attached(server: String, list: List<Project>) {
        projects = projects + (server to list)
        keepList()
    }

    /** A fresh connection re-reads the index and the tail of every open transcript, so nothing missed while down is lost. */
    private suspend fun connected(server: String) {
        // A copy names who it is only here, the first time; learnt, it may be one to hold back before anything of it is read.
        servers.firstOrNull { it.id == server }?.via?.let { via ->
            val identity = connections[server]?.welcome?.identity
            if (identity != null && copyIds[via.key] != identity) {
                copyIds[via.key] = identity
                saveCopyIds()
                reshare()
            }
        }
        if (servers.none { it.id == server }) return
        // A welcome without one forgets nothing: a server too old to name it says nothing either way.
        connections[server]?.welcome?.wake?.let { keepWakeRoute(server, it) }
        scope.launch { loadBots(server) }
        scope.launch { loadHeld(server) }
        scope.launch { loadShared(server) }
        scope.launch { flushHeld(server) }
        onConnected.forEach { it(server) }
        // Heard on the old socket, so older than the read below; a read never moves `modified`, so a stale `completed` would win.
        statuses.keys.removeAll { it.server == server }
        val opened = waiting.filter { it.server == server }
        waiting.removeAll(opened.toSet())
        val behind = (transcripts.keys + transcriptErrors.keys + opened).filter { it.server == server }.toSet()
        stale += behind
        // The chat on screen first, ahead of the index, where what is held already says how to read it.
        val front = Push.viewing?.takeIf { it in behind && known(server) && items[it] != null }?.let { scope.launch { catchUp(it) } }
        loadIndex(server)
        front?.join()
        for (key in catchUpOrder(behind, Push.viewing) { items[it]?.modified }) catchUp(key)
        loadProjects(server)
        // Once per connection: the Settled button and the day's count want them, and events keep them current after.
        readSettled(server)
        // After the transcripts: a mark costs a `gh` call per repo, missed messages must not wait on it.
        loadMarks(server, force = false)
        keepBotChats(server)
    }

    /** Reads a held transcript again unless something already has since its server came back. */
    private suspend fun catchUp(key: SessionKey) {
        if (stale.remove(key)) reload(key)
    }

    /** Saves a welcome's wake route; null forgets it, with the server. */
    private fun keepWakeRoute(server: String, route: WakeRoute?) {
        if (wakeRoutes[server] == route) return
        if (route == null) wakeRoutes.remove(server) else wakeRoutes[server] = route
        prefs.edit().putString("wakeRoutes", wireJson.encodeToString(wakeRoutesSerializer, wakeRoutes.toMap())).apply()
    }

    /**
     * Writes each bot chat's newest turns to the cache without opening it, so a chat never opened on
     * this phone still draws once its machine is asleep. Chats held in memory are kept by their own reads.
     */
    private suspend fun keepBotChats(server: String) {
        val chats = bots[server].orEmpty().mapNotNull { botChat(server, it).lastOrNull() }
        for (key in chats) if (transcripts[key] == null) keepChat(key)
    }

    private suspend fun keepChat(key: SessionKey) {
        val c = connections[key.server] ?: return
        val reply = runCatching { c.call("get_session_by_id", readArgs(key, jsonOf("sessionId" to key.id, "turns" to 8))) }.getOrNull() ?: return
        if (reply.ok !is JsonNull) withContext(Dispatchers.IO) { cache.writeTranscript(key, reply.ok.toString()) }
    }

    /** Whether a send to `server` while it is down can wake it first. */
    fun canWake(server: String) = server in wakeRoutes && servers.any { it.id == server && it.via == null }

    /**
     * Wakes `server`'s machine where its welcome said how, and waits for it to answer: a message to
     * a paused Cloud machine goes once it is up. False where it can't be woken or never answered.
     */
    internal suspend fun wake(server: String): Boolean {
        if (serverState[server] == ConnState.Connected) return true
        if (!canWake(server)) return false
        val route = wakeRoutes[server] ?: return false
        val token = token(server) ?: return false
        val body = jsonOf("machine" to route.machine, "sandbox" to route.sandbox).toString().toRequestBody("application/json".toMediaType())
        val request = Request.Builder().url(route.url).header("Authorization", "Bearer $token").post(body).build()
        val woken = withContext(Dispatchers.IO) { runCatching { http.newCall(request).execute().use { it.isSuccessful } }.getOrDefault(false) }
        if (!woken) return false
        val until = System.currentTimeMillis() + WAKE_WAIT_MS
        while (System.currentTimeMillis() < until) {
            if (serverState[server] == ConnState.Connected) return true
            // Not the backoff's schedule, which grows to 30s: the machine is known to be coming up.
            // An attempt under way is left to finish.
            if (serverState[server] !is ConnState.Connecting) connections[server]?.retryNow()
            delay(1_000)
        }
        return serverState[server] == ConnState.Connected
    }

    internal suspend fun loadBots(server: String) {
        // A server from before bots answers `unknown command`, and holds none.
        val list = runCatching { decodeList<Bot>(call(server, "list_bots")) }.getOrNull()
        botsRead = botsRead + server
        if (list != null) {
            bots = bots + (server to list)
            keepList()
            loadPreviews(server)
        }
    }

    /** The bot whose chat this session is: one running in its folder. */
    fun bot(key: SessionKey): Bot? {
        val cwd = items[key]?.cwd ?: return null
        return bots[key.server]?.firstOrNull { samePath(it.path, cwd) }
    }

    private suspend fun loadProjects(server: String) {
        runCatching { decodeList<Project>(call(server, "list_projects")) }.getOrNull()?.let {
            projects = projects + (server to it)
            keepList()
        }
    }

    // PR marks

    private fun repos(server: String): Set<String> =
        items.filter { it.key.server == server && it.value.hidden != true && it.value.archived != true }.values.map { it.projectPath }.toSet()

    /** One `pr_marks` per repo, fresh for two minutes unless forced. A failed read leaves the last good marks. */
    internal suspend fun loadMarks(server: String, force: Boolean, only: Set<String>? = null) {
        if (connections[server] == null) return
        for (path in only ?: repos(server)) {
            val key = ProjectKey(server, path)
            if (key in marking) continue
            if (!force && (marksAt[key]?.let { System.currentTimeMillis() - it < 120_000 } == true)) continue
            marking += key
            try {
                val asked = System.currentTimeMillis()
                val list = runCatching { decodeList<PrMark>(call(server, "pr_marks", jsonOf("cwd" to path))) }.getOrNull() ?: continue
                marksAt[key] = asked
                marks[key] = list.groupBy { it.headRefName }.mapNotNull { (b, prs) -> pickMark(prs)?.let { b to it } }.toMap()
            } finally {
                marking -= key
            }
        }
    }

    /** One repo's marks read again now, after an action moved its PR. */
    suspend fun refreshMarks(server: String, path: String) = loadMarks(server, force = true, only = setOf(path))

    /** Re-reads every repo holding an open PR — the only mark that moves on its own. Every 30s while on screen. */
    suspend fun pollMarks() {
        for (s in servers.filter { serverState[it.id] == ConnState.Connected }) {
            val now = System.currentTimeMillis()
            val open = marks.keys.filter { k ->
                k.server == s.id && marks[k]?.values?.any { it.state == "OPEN" } == true && now - (marksAt[k] ?: 0) >= 30_000
            }.map { it.path }.toSet()
            if (open.isNotEmpty()) loadMarks(s.id, force = true, only = open)
        }
    }

    fun prMark(key: SessionKey, item: SessionItem): PrMark? =
        // The sidebar's guess: no observed HEAD, which would cost a spawn per row.
        sessionBranch(item.branch, item.worktreeName, item.worktreeRemoved ?: false, null)
            ?.let { marks[ProjectKey(key.server, item.projectPath)]?.get(it) }

    /** What events did to the list while a read of `server`'s rows is out. */
    private class RowRead(val server: String) {
        val moves = mutableListOf<(Map<SessionKey, SessionItem>) -> Map<SessionKey, SessionItem>>()
    }
    private val rowReads = mutableListOf<RowRead>()

    /** An event's change to the list, kept for every read out over it. */
    private fun move(server: String, change: (Map<SessionKey, SessionItem>) -> Map<SessionKey, SessionItem>) {
        rowReads.forEach { if (it.server == server) it.moves += change }
        putItems(change(items))
    }

    /** Runs `read` and lays its rows on the list. An event can overtake the reply, so what came meanwhile goes on again, over it. */
    private suspend fun <T> readRows(server: String, read: suspend () -> T, lay: (T) -> Map<SessionKey, SessionItem>): T {
        val out = RowRead(server).also { rowReads += it }
        try {
            val got = read()
            putItems(out.moves.fold(lay(got)) { rows, change -> change(rows) })
            return got
        } finally {
            rowReads -= out
        }
    }

    private suspend fun loadIndex(server: String) {
        try {
            readRows(server, { decodeList<SessionItem>(call(server, "list_session_index_items", jsonOf("archived" to false))) }) { list ->
                // Settled rows are the settled view's to replace; built apart and written once, so the list redraws once.
                val next = items.filter { it.key.server != server || it.value.archived == true }.toMutableMap()
                for (item in list) {
                    val key = SessionKey(server, item.sessionId)
                    next[key] = merged(key, item)
                }
                next
            }
            loadErrors.remove(server)
            listed = listed + server
            vouched = vouched + server
        } catch (e: Exception) {
            // The rows already listed stay; the list says this read failed beside them.
            loadErrors[server] = e.message ?: "Couldn't read sessions"
        }
    }

    /** Every connected server's settled sessions, which the live read leaves out: the settled view's opening, pull and Retry. */
    suspend fun loadSettled() = outlive {
        for (s in servers.filter { serverState[it.id] == ConnState.Connected }) readSettled(s.id)
    }

    private suspend fun readSettled(server: String) {
        val held = items.filter { it.key.server == server && it.value.archived == true }.mapValues { it.value.modified }
        try {
            readRows(server, { decodeList<SessionItem>(call(server, "list_session_index_items", jsonOf("archived" to true))) }) { list ->
                val listedIds = list.map { it.sessionId }.toSet()
                val next = items.toMutableMap()
                // A row the reply leaves out was deleted, unless an event moved it meanwhile.
                for ((key, modified) in held) if (key.id !in listedIds) {
                    val now = next[key]
                    if (now != null && now.archived == true && now.modified == modified) next.remove(key)
                }
                for (item in list) next[SessionKey(server, item.sessionId)] = merged(SessionKey(server, item.sessionId), item)
                next
            }
            settledErrors.remove(server)
        } catch (e: Exception) {
            settledErrors[server] = e.message ?: "The server didn't answer."
        }
    }

    /** Moves when any client saves a draft or this one drops one: the drafts view reads again. */
    var draftsRevision by mutableIntStateOf(0)
    /** Per server, moves on each `secrets_changed`. */
    val secretsRevision = mutableStateMapOf<String, Int>()
    /** Each server's vault as it last said. Absent from one too old to have a vault. */
    val vaults = mutableStateMapOf<String, VaultStatus>()
    /** Per server, moves on each `boat_bases_changed`: a build started or moved on, from any client or an auto rebuild. */
    val basesRevision = mutableStateMapOf<String, Int>()

    private val settledErrors = mutableStateMapOf<String, String>()
    /** Why the last settled read failed on a server, so the settled view offers Retry rather than "Nothing settled." */
    val settledError: String? get() = live.firstNotNullOfOrNull { s -> settledErrors[s.id]?.takeIf { serverState[s.id] == ConnState.Connected } }

    /** A status event that arrived while a read was out is newer than the read, so it wins. */
    internal fun merged(key: SessionKey, read: SessionItem): SessionItem {
        dropStalePick(key, read)
        val s = statuses[key] ?: return read
        val m = s.modified ?: return read
        return if (m >= read.modified) read.copy(status = s.status, modified = m) else read
    }

    // Sessions

    /**
     * What the list draws, in the desktop sidebar's runs: the live sessions or the settled ones,
     * narrowed to one project by name — by name, so a repo on two machines is one project.
     */
    fun runs(project: String?, settled: Boolean = false): List<Run> {
        val chats = bots.mapValues { (_, list) -> list.map { it.path } }
        val hidden = covered
        // A row on a machine that is down files as its flags held elsewhere say, the desktop's `draw_held`.
        val list = overlaidItems().filter { (key, item) ->
            key.server !in hidden && item.hidden != true && (item.archived == true) == settled &&
                (project == null || project == item.project) &&
                // A bot's chat is its row in the bots section, never a task row.
                !(!settled && chats[key.server].orEmpty().any { samePath(it, item.cwd) }) &&
                // The index lands before the bots, and a bot's chat would draw as a task row until they do.
                (settled || known(key.server))
        }.map { Entry(it.key, it.value) }
        return stageRuns(list, pins = !settled) { stage(it.key, it.item) }
    }

    /** The desktop's `sessionState`: a merged PR holds its session whatever the turn says. */
    private fun stage(key: SessionKey, item: SessionItem): Stage {
        if (isAsking(key)) return Stage.Asking
        val mark = prMark(key, item)
        val open = if (mark?.state == "OPEN") mark else null
        if (open == null && mark?.state == "MERGED") return Stage.Merged
        if (item.status == "completed") return if (open == null) Stage.Completed else Stage.UnreadPr
        if (open == null) return Stage.Idle
        return if (open.checksState == "RUNNING") Stage.Checks else Stage.Pr
    }

    fun isAsking(key: SessionKey) = !asks[key].isNullOrEmpty()

    /** Background work the agent waits on: tasks, unless they are only a server left up for the reader. */
    fun inBackground(key: SessionKey) = running(key).isNotEmpty() && serving[key].isNullOrEmpty()

    /** Whether to draw a session as working: mid-turn, by a server whose word still stands. */
    fun working(key: SessionKey): Boolean = key.server in vouched && items[key]?.busy == true

    /** What a session left running past its turn, by the same rule. */
    fun running(key: SessionKey): List<BackgroundTask> = if (key.server in vouched) tasks[key].orEmpty() else emptyList()

    private fun shownEntries(): List<Entry> = covered.let { c -> overlaidItems().filter { it.key.server !in c }.map { Entry(it.key, it.value) } }

    /** Every session's unsettled subtasks by the id they hang under; `only` narrows which count. */
    fun kids(only: (SessionItem) -> Boolean = { true }): Map<String, Kids> = kidsByParent(shownEntries(), { isAsking(it) || !working(it) }, only)

    /** A task's direct unsettled subtasks, newest started first. */
    fun subtasks(key: SessionKey): List<SessionKey> = subtasksOf(shownEntries(), key.id).map { it.key }

    suspend fun open(key: SessionKey) {
        load(key)
        val item = items[key]
        if (item?.status == "completed") {
            setItem(key, item.copy(status = "idle"))
            runCatching { call(key.server, "mark_session_read", jsonOf("sessionId" to key.id, "read" to true)) }
        }
    }

    /** Starts following a transcript: what was read last time draws at once, and the read lays the newest turns over it. */
    suspend fun load(key: SessionKey) {
        if (transcripts[key] != null) {
            // Opened while the others are still catching up: this one goes next.
            if (key in stale && serverState[key.server] == ConnState.Connected) scope.launch { catchUp(key) }
            return
        }
        val held = withContext(Dispatchers.IO) { cache.readTranscript(key)?.let { Snapshot.decode(it) } }
        if (held != null && transcripts[key] == null) transcripts[key] = Transcript.of(held.events, held.olderBefore)
        // Down, the connect reads it: a read now only fails.
        if (serverState[key.server] != ConnState.Connected) {
            waiting += key
            if (key.server in lost) unheld(key)
            return
        }
        // In the store's scope, one per chat: a screen that leaves cancels only its wait, never the
        // read, which a later open would skip since the held copy already stands in for it.
        val read = firstReads[key] ?: scope.launch(start = CoroutineStart.LAZY) {
            try { reload(key) } finally { firstReads.remove(key) }
        }.also { firstReads[key] = it; it.start() }
        read.join()
    }

    private val firstReads = mutableMapOf<SessionKey, Job>()

    /**
     * A chat opened on a server that stays down, with nothing cached of it: said, rather than a
     * spinner waiting on a read that can't start. The connect re-reads every key holding an error.
     */
    private fun unheld(key: SessionKey) {
        if (transcripts[key] == null && transcriptErrors[key] == null) transcriptErrors[key] = "Not connected"
    }

    fun isLoading(key: SessionKey) = transcripts[key] == null && transcriptErrors[key] == null

    /** A chat's first read since launch is out: said once per chat, later opens read quietly. */
    fun checking(key: SessionKey) = key !in serverRead && transcriptErrors[key] == null && serverState[key.server] == ConnState.Connected

    fun retryLoad(key: SessionKey) {
        if (serverState[key.server] == ConnState.Connected) scope.launch { reload(key) } else connections[key.server]?.retryNow()
    }

    /**
     * Re-reads the newest turns and lays them over what is held: older pages the read starts
     * inside are kept, the read's own events follow in log order, and anything that arrived live
     * while it was out goes last. A held event keeps its held copy, since a call a row read whole
     * stays whole under the cut copy the read brings.
     */
    private suspend fun reload(key: SessionKey) {
        val c = connections[key.server] ?: return
        val before = transcripts[key]?.ids.orEmpty()
        if (transcripts[key] == null) early.getOrPut(key) { mutableListOf() }
        try {
            val reply = c.call("get_session_by_id", readArgs(key, jsonOf("sessionId" to key.id, "turns" to 8), part = key !in serverRead))
            val snap = withContext(Dispatchers.Default) { Snapshot.decode(reply.ok) }
            if (snap != null) {
                val raw = reply.ok.toString()
                scope.launch(Dispatchers.IO) { cache.writeTranscript(key, raw) }
            } else {
                // Deleted from another client. Said, or the transcript waits on a read that already answered.
                transcriptErrors[key] = "Session not found."
                return
            }
            val readIds = snap.events.map { it.id }.toSet()
            val held = transcripts[key]?.events.orEmpty()
            val heldById = held.associateBy { it.id }
            val live = (held + early[key].orEmpty()).filter { it.id !in before && it.id !in readIds }
            val first = snap.events.firstOrNull()
            // A part never joins what is held, only the cache and what landed since: it may open on one of those, past a gap.
            val i = if (first == null || beginsInside(snap.events, snap.olderBefore)) -1 else held.indexOfFirst { it.id == first.id }
            val older = if (i > 0) held.subList(0, i) else emptyList()
            val olderBefore = if (i >= 0) transcripts[key]?.olderBefore else snap.olderBefore
            transcripts[key] = Transcript.of(older + snap.events.map { heldById[it.id] ?: it } + live, olderBefore)
            transcriptErrors.remove(key)
            olderErrors.remove(key)
            serverRead = serverRead + key
            current += key
            settleTakenBack(key)
            settleSends(key)
        } catch (e: CancellationException) {
            // The screen that asked went away or restarted its effect (an unread chat's open marks it
            // read, which restarts the status-keyed one): nothing failed, and the next read answers.
            throw e
        } catch (e: Exception) {
            transcriptErrors[key] = e.message ?: "Couldn't load"
        } finally {
            early.remove(key)
        }
    }

    /** What lands for a chat whose first read is out: that read may predate it, and no transcript holds it yet. */
    private val early = mutableMapOf<SessionKey, MutableList<AgentEvent>>()

    /**
     * How a transcript is asked for, the desktop's `readAs`: a bot's chat as the conversation alone,
     * anything else over a network with its tool bodies cut, which a row reads by its call.
     * `part`: of a newest turn too long to come at once its newest part will do (#2788), which a
     * server from before it ignores, sending the turn whole. Only for a chat's first read: a later one
     * is laid over what is held, which a part may not reach back to.
     */
    private fun readArgs(key: SessionKey, args: JsonObject, part: Boolean = false): JsonObject {
        val yes = JsonPrimitive(true)
        return JsonObject(args + if (bot(key) != null) mapOf("bot" to yes) else if (part) mapOf("lite" to yes, "part" to yes) else mapOf("lite" to yes))
    }

    fun callFailed(key: SessionKey, callId: String) = callErrors[key]?.contains(callId) == true

    /** Reads one tool call's whole events for a row whose body a `lite` read cut. Asks within a frame go out as one read. */
    fun completeCall(key: SessionKey, callId: String) {
        if (callAsks[key]?.contains(callId) == true) return
        callAsks.getOrPut(key) { mutableSetOf() } += callId
        val first = callBatch.isEmpty()
        callBatch.getOrPut(key) { mutableSetOf() } += callId
        if (!first) return
        scope.launch {
            delay(16)
            val batch = callBatch.toMap()
            callBatch.clear()
            for ((k, ids) in batch) scope.launch { readCalls(k, ids.toSet()) }
        }
    }

    private suspend fun readCalls(key: SessionKey, ids: Set<String>) {
        try {
            val whole = AgentEvent.list(call(key.server, "get_session_calls", jsonOf("sessionId" to key.id, "callIds" to ids.toList())))
            callErrors = callErrors + (key to (callErrors[key].orEmpty() - ids))
            val byId = whole.associateBy { it.id }
            val t = transcripts[key] ?: return
            if (byId.isEmpty()) return
            transcripts[key] = t.copy(events = t.events.map { byId[it.id] ?: it })
        } catch (e: Exception) {
            callErrors = callErrors + (key to (callErrors[key].orEmpty() + ids))
        } finally {
            callAsks[key]?.removeAll(ids)
        }
    }

    /** Reads the page above what is held: older turns, or first the rest of the turn it begins inside. */
    fun loadOlder(key: SessionKey) {
        val c = connections[key.server] ?: return
        val held = transcripts[key] ?: return
        val before = held.olderBefore ?: return
        val turns = if (held.beginsInside) 1 else 16
        if (key in olderLoading) return
        olderLoading = olderLoading + key
        olderErrors.remove(key)
        scope.launch {
            try {
                val reply = c.call("get_session_page", readArgs(key, jsonOf("sessionId" to key.id, "before" to before, "turns" to turns)))
                val page = withContext(Dispatchers.Default) { Snapshot.decode(reply.ok) } ?: throw DrayError("Session not found.")
                val t = transcripts[key] ?: return@launch
                // A catch-up replaced what this page sat above: laid down now it would leave a gap between them.
                if (t.olderBefore != before) return@launch
                val older = page.events.filter { it.id !in t.ids }
                transcripts[key] = Transcript(older + t.events, t.ids + older.map { it.id }, page.olderBefore)
            } catch (e: Exception) {
                olderErrors[key] = e.message ?: "Couldn't load"
            } finally {
                olderLoading = olderLoading - key
            }
        }
    }

    /**
     * Sends a reply carrying the session's own recorded settings back, so `send_msg` finds nothing
     * changed and respawns nothing. They are read fresh first: another client moving the model
     * broadcasts nothing, and a held copy sent back would undo its change. Each pick that is null
     * keeps the session's as just re-read. Another `harness` moves the task there first (#1417).
     */
    suspend fun send(
        key: SessionKey, text: String, model: String? = null, effort: String? = null,
        stance: String? = null, fast: Boolean? = null, effortMoved: Boolean = false, harness: String? = null,
        replyTo: ReplyRef? = null, files: List<Picked> = emptyList(),
    ): Boolean = sending(key) {
        sendNow(key, text, model, effort, stance, fast, effortMoved, harness, replyTo, files).also { if (it) wentOut(key, text, replyTo, files) }
    }

    /**
     * Empties the box a send came from, which the dock can't once it has closed. Words typed, a queued
     * message taken back under them and a Reply picked while it was out all stay.
     */
    internal fun wentOut(key: SessionKey, text: String, replyTo: ReplyRef?, files: List<Picked>) {
        val box = drafts[key]?.trim()
        if (box == text) drafts.remove(key) else if (box?.startsWith("$text\n") == true) drafts[key] = box.removePrefix("$text\n")
        if (replies[key] == replyTo) replies.remove(key)
        if (files.isNotEmpty()) trays.wentOut(key, files)
    }

    /** Chats with a send out, kept here since a chat left and opened again must not offer the same words to send. */
    var sending by mutableStateOf(setOf<SessionKey>())
        private set

    internal suspend fun <T> sending(key: SessionKey, send: suspend () -> T): T = outlive {
        sending = sending + key
        try { send() } finally {
            sending = sending - key
            // Seen while it was still being answered.
            lostCalls.sends[key]?.let { settleSends(it.to) }
        }
    }

    /** Runs `work` to its end even where the screen that asked closes first: the server may already have heard it. */
    internal suspend fun <T> outlive(work: suspend () -> T): T = scope.async { work() }.await()

    private suspend fun sendNow(
        key: SessionKey, text: String, model: String?, effort: String?, stance: String?, fast: Boolean?, effortMoved: Boolean, harness: String?,
        replyTo: ReplyRef?, files: List<Picked>,
    ): Boolean {
        // A paused Cloud machine is woken first, and the message goes once it answers. One that
        // can't be woken fails below as any server down does, and the dock keeps the words.
        if (serverState[key.server] != ConnState.Connected) wake(key.server)
        val c = connections[key.server] ?: return false.also { lastError = "Not connected" }
        // The same words again after a send whose answer was lost: they may have landed all the same.
        val last = lostCalls.sends[key]?.takeIf { it.to == key && it.text == text && it.files == files }
        var log = emptyList<AgentEvent>()
        var out: LostSend? = null
        return try {
            // Its last turn tells this send from an older one, where what is held may be short of it.
            val turns = if (last != null) 8 else if (key in current && transcripts[key] != null) 0 else 1
            var read: JsonElement? = null
            var item = readRows(key.server, {
                read = c.call("get_session_by_id", readArgs(key, jsonOf("sessionId" to key.id, "turns" to turns))).ok
                decodeOrNull<SessionItem>(read) ?: throw DrayError("Session not found")
            }) { items + (key to merged(key, it)) }
            if (turns > 0) log = withContext(Dispatchers.Default) { Snapshot.decode(read) }?.events.orEmpty()
            if (last != null && (harness == null || harness == item.harness)) {
                last.hear(log, queued[key].orEmpty())
                // Not there yet is not never: its event may still come.
                while (!last.seen && last.landing.isActive) delay(100)
                if (last.seen) {
                    lostCalls.sends.remove(key)
                    sends[key] = (sends[key] ?: 0) + 1
                    return true
                }
            }
            if (harness != null && harness != item.harness) {
                switchAgent(c, key, merged(key, item), harness, model ?: item.model, effort, stance, fast)
                item = item.copy(harness = harness)
            }
            val heard = announced[key]
            val moved = queueMoves[key]
            val sent = item.copy(
                model = model ?: item.model,
                effort = if (effortMoved) effort else effort ?: item.effort,
                permissionMode = Picks.taskStance(item.harness, stance ?: item.permissionMode),
                fast = fast ?: item.fast ?: false,
            )
            val going = trays.outgoing(key.server, text, files)
            out = LostSend(
                key, going, replyTo, files, transcripts[key]?.ids.orEmpty() + log.map { it.id }, queued[key].orEmpty().count(going::isQueued),
                scope.launch { delay(lostCalls.messageLandsMs) },
            )
            lostCalls.sends[key] = out
            val reply = c.call(
                "send_msg",
                jsonOf(
                    "sessionId" to key.id,
                    "prompt" to text,
                    "attachmentPaths" to going.paths,
                    "harness" to sent.harness,
                    "model" to sent.model,
                    "effort" to sent.effort,
                    "permissionMode" to sent.permissionMode,
                    "fast" to sent.fast,
                    "cwd" to item.cwd,
                    "branch" to null,
                    "useWorktree" to false,
                    "worktreeName" to null,
                    "baseRef" to null,
                    "isNewSession" to false,
                    *sentFrom(),
                    // A server from before #1937 reads no such argument and sends the words alone.
                    *replyArg(replyTo),
                ),
            ).ok
            lostCalls.sends.remove(key)
            decodeOrNull<SessionItem>(reply["snapshot"])?.let { setItem(SessionKey(key.server, it.sessionId), it) }
            // What `send_msg` wrote to the index, for a server too old to say so in `session_changed`:
            // without it the dock falls back to the model the session just left. A newer server's word
            // wins, since it may have refused a pick. An unset model keeps the old.
            if (announced[key] == heard) items[key]?.let {
                setItem(key, it.copy(model = sent.model.ifEmpty { it.model }, effort = sent.effort, permissionMode = sent.permissionMode, fast = sent.fast))
            }
            // The server's `queue_changed` usually lands before this reply, and may have said since that it went out.
            if (queueMoves[key] == moved) decodeOrNull<Queued>(reply["queued"])?.let { q -> queued[key] = queued[key].orEmpty() + q }
            sends[key] = (sends[key] ?: 0) + 1
            true
        } catch (e: Exception) {
            // Refused, the words may be in the log all the same: they are written before the agent takes them.
            if (out != null && (e as? DrayError)?.answered == true) lostCalls.sends.remove(key)
            else if ((out ?: last)?.seen == true) {
                lostCalls.sends.remove(key)
                sends[key] = (sends[key] ?: 0) + 1
                return true
            }
            lastError = e.message
            false
        }
    }

    /**
     * Moves a task to `harness` ahead of the send that picked it. Its own command, so a server from
     * before #1417 refuses it and nothing is sent, rather than the old agent answering.
     */
    private suspend fun switchAgent(
        c: Connection, key: SessionKey, item: SessionItem, harness: String, model: String, effort: String?, stance: String?, fast: Boolean?,
    ) {
        val name = Picks.label(harness)
        // The switch stops the agent, which would cut its turn off.
        if (item.busy) throw DrayError("Wait for this turn to finish before switching to $name.")
        try {
            c.call(
                "switch_agent",
                jsonOf(
                    "sessionId" to key.id, "harness" to harness, "model" to model, "effort" to effort,
                    "permissionMode" to Picks.taskStance(harness, stance ?: item.permissionMode), "fast" to (fast ?: item.fast ?: false),
                ),
            )
        } catch (e: DrayError) {
            throw if (e.message.orEmpty().contains("unknown command")) DrayError("Update this server to switch a task to $name.") else e
        }
        botState.unsent.remove(key)
    }

    /** The reader's emoji on a bot's message `messageId`. The badge and the bot's answer come back as events. */
    fun react(key: SessionKey, messageId: String, emoji: String) = scope.launch {
        runCatching { call(key.server, "react_to_message", jsonOf("sessionId" to key.id, "messageId" to messageId, "emoji" to emoji)) }
            .onFailure { lastError = it.message }
    }

    fun interrupt(key: SessionKey) = scope.launch {
        runCatching { call(key.server, "interrupt_session", jsonOf("sessionId" to key.id)) }.onFailure { lastError = it.message }
    }

    suspend fun respond(key: SessionKey, requestId: String, optionId: String): Boolean =
        answered(key, requestId, "respond_permission", jsonOf("sessionId" to key.id, "requestId" to requestId, "optionId" to optionId))

    /** Answers keyed by each question's own text, which is how the CLI matches them. */
    suspend fun answer(key: SessionKey, requestId: String, answers: Map<String, String>): Boolean =
        answered(key, requestId, "answer_questions", jsonOf("sessionId" to key.id, "requestId" to requestId, "answers" to answers))

    private suspend fun answered(key: SessionKey, requestId: String, cmd: String, args: JsonObject): Boolean = outlive {
        try {
            answerCard(key, cmd, args, listOf(requestId))
            retire(key, requestId)
            true
        } catch (e: Exception) {
            lastError = e.message
            false
        }
    }

    /**
     * Answers `dray secret request`: a pasted `value`, the saved one named `from`, or neither to
     * decline. The value goes to the session's own server and nowhere else on the phone. `passphrase`
     * sets the vault's on its first save, or opens a locked one for this answer.
     */
    suspend fun answerSecret(
        key: SessionKey, requestId: String, value: String?, keep: Boolean, useSaved: Boolean, always: Boolean, from: String?,
        passphrase: String? = null,
    ) {
        val args = jsonOf(
            "sessionId" to key.id, "requestId" to requestId, "value" to value, "keep" to keep,
            "useSaved" to useSaved, "always" to always, "from" to from,
            "passphrase" to passphrase,
        )
        answerSecretCard(key, "answer_secret_request", args, listOf(requestId), declined = value == null && !useSaved)
        retire(key, requestId)
    }

    /** Answers a grouped secret card whole, one `secretReply` per field, so the agent gets one prompt. */
    suspend fun answerSecrets(key: SessionKey, answers: List<Map<String, Any>>, passphrase: String? = null) {
        val ids = answers.map { it["requestId"] as String }
        val args = jsonOf("sessionId" to key.id, "answers" to answers, "passphrase" to passphrase)
        answerSecretCard(key, "answer_secret_requests", args, ids, declined = answers.all { it.size == 1 })
        ids.forEach { retire(key, it) }
    }

    /**
     * Unlocks `server`'s vault, or sets its passphrase where it has none; empty asks a keystore again.
     * Every Unlock vault card on it closes and the asks behind them go ahead.
     */
    suspend fun unlockVault(server: String, passphrase: String) {
        decodeOrNull<VaultStatus>(call(server, "unlock_vault", jsonOf("passphrase" to passphrase)))?.let { vaults[server] = it }
    }

    private val heldAnswers = HeldAnswers()

    /**
     * Answers a card on its session's server. Where that server can't be reached, the card closes
     * here at once and the answer goes once it is back ([HeldAnswers]).
     */
    private suspend fun answerCard(key: SessionKey, cmd: String, args: JsonObject, requestIds: List<String>) {
        if (up(key.server)) {
            try {
                call(key.server, cmd, args)
                return
            } catch (e: Exception) {
                if (up(key.server)) throw e
            }
        }
        heldAnswers.hold(HeldAnswers.Held(key.server, cmd, args, requestIds))
    }

    /** A decline is held like any answer; a value first wakes a machine this phone can wake. */
    private suspend fun answerSecretCard(key: SessionKey, cmd: String, args: JsonObject, requestIds: List<String>, declined: Boolean) {
        if (declined) return answerCard(key, cmd, args, requestIds)
        if (serverState[key.server] != ConnState.Connected) wake(key.server)
        call(key.server, cmd, args)
    }

    private suspend fun flushHeld(server: String) =
        heldAnswers.flush(server, up = { up(server) }) { call(server, it.cmd, it.args) }

    /** The socket's own word: it fails its calls before `serverState` hears that it dropped. */
    private fun up(server: String) = connections[server]?.connected == true

    private fun retire(key: SessionKey, requestId: String) {
        asks[key]?.let { list -> asks[key] = list.filter { it.payload.askId != requestId } }
    }

    /** The agents a server runs, for the reply dock's agent row. */
    suspend fun agents(server: String): List<com.yogesh.dray.model.AgentAvailability> =
        runCatching { decodeList<com.yogesh.dray.model.AgentAvailability>(call(server, "agent_availability")) }.getOrDefault(emptyList())
            .also(com.yogesh.dray.model.Picks::learn)

    /** The models a harness offers on a server, for the reply dock's picks. */
    suspend fun models(server: String, harness: String): List<com.yogesh.dray.model.Model> =
        runCatching { decodeList<com.yogesh.dray.model.Model>(call(server, "list_models", jsonOf("harness" to harness))) }.getOrDefault(emptyList())

    // Events

    private fun handle(server: String, name: String, frame: JsonObject) {
        val payload = frame["payload"]
        botFrame(server, name, payload)
        questionFrame(server, name, payload)
        suggestionFrame(server, name, payload)
        when (name) {
            "agent_event" -> AgentEvent.decode(payload)?.let { apply(SessionKey(server, it.sessionId), it) }
            "live_state" -> {
                val live = payload ?: return
                val vault = decodeOrNull<VaultStatus>(live["vault"])
                if (vault != null) vaults[server] = vault else vaults.remove(server)
                // Replaces what is held: a card answered while the socket was down goes.
                asks.keys.filter { it.server == server }.forEach { asks.remove(it) }
                tasks.keys.filter { it.server == server }.forEach { tasks.remove(it) }
                // Open secret cards ride apart from `asks`, logged and outliving the turn; absent from an older server.
                for (a in AgentEvent.list(live["asks"]) + AgentEvent.list(live["secrets"])) {
                    // Answered here while it was down: closed until that answer lands.
                    if (heldAnswers.has(a.payload.askId)) continue
                    val k = SessionKey(server, a.sessionId)
                    if (asks[k].orEmpty().none { it.payload.askId == a.payload.askId }) asks[k] = asks[k].orEmpty() + a
                }
                for (t in AgentEvent.list(live["tasks"])) {
                    (t.payload as? Payload.BackgroundTasks)?.let { tasks[SessionKey(server, t.sessionId)] = it.tasks }
                }
                live["queued"]?.let { held ->
                    queued.keys.filter { it.server == server }.forEach { queued.remove(it) }
                    for (q in decodeList<QueueChanged>(held)) if (q.queued.isNotEmpty()) queued[SessionKey(server, q.sessionId)] = q.queued
                    lostCalls.sends.values.map { it.to }.filter { it.server == server }.toSet().forEach { settleSends(it) }
                }
                serving.keys.filter { it.server == server }.forEach { serving.remove(it) }
                for (s in decodeList<ServingEvent>(live["serving"])) if (s.ports.isNotEmpty()) serving[SessionKey(server, s.sessionId)] = s.ports
            }
            "session_serving" -> decodeOrNull<ServingEvent>(payload)?.let { s ->
                val k = SessionKey(server, s.sessionId)
                if (s.ports.isEmpty()) serving.remove(k) else serving[k] = s.ports
            }
            "queue_changed" -> decodeOrNull<QueueChanged>(payload)?.let { q ->
                // Every client's sends, the desktop's and the CLI's included; `send_msg` answers only its caller.
                val k = SessionKey(server, q.sessionId)
                queueMoves[k] = (queueMoves[k] ?: 0) + 1
                if (q.queued.isEmpty()) queued.remove(k) else queued[k] = q.queued
                settleSends(k)
            }
            "session_status" -> decodeOrNull<StatusEvent>(payload)?.let { s ->
                val key = SessionKey(server, s.sessionId)
                statuses[key] = s
                notice(key)
                val item = items[key]
                val ended = item?.busy == true && s.status != "in_progress"
                move(server) { rows ->
                    rows[key]?.let { rows + (key to it.copy(status = s.status, modified = s.modified ?: it.modified)) } ?: rows
                }
                // A turn ending is when a pull request appears.
                if (ended) scope.launch { loadMarks(server, force = true, only = setOf(item!!.projectPath)) }
                if (s.status != "in_progress") strand(key)
                // Live events reach memory alone; the turn's end re-reads it so a cold open has the reply.
                if (ended && transcripts[key] != null) scope.launch { reload(key) }
                // A bot chat not open here is kept too, so its machine pausing leaves the reply readable.
                else if (ended && bot(key) != null) scope.launch { keepChat(key) }
            }
            "session_title" -> decodeOrNull<TitleEvent>(payload)?.let { t ->
                val key = SessionKey(server, t.sessionId)
                move(server) { rows -> rows[key]?.let { rows + (key to it.copy(title = t.title)) } ?: rows }
            }
            "session_deleted" -> decodeOrNull<DeletedEvent>(payload)?.let {
                val key = SessionKey(server, it.sessionId)
                forget(key)
                move(server) { rows -> rows - key }
            }
            "bots_changed" -> scope.launch { loadBots(server) }
            // Any client saved or dropped a draft, the CLI included: the drafts view reads again.
            "drafts_changed" -> draftsRevision++
            // Saved secrets moved on that server, from any client or a card: Settings › Secrets reads again.
            "secrets_changed" -> secretsRevision[server] = (secretsRevision[server] ?: 0) + 1
            "vault_changed" -> decodeOrNull<VaultStatus>(payload)?.let { vaults[server] = it }
            "plugins_changed" -> issues.trackersMoved(server)
            "boat_bases_changed" -> basesRevision[server] = (basesRevision[server] ?: 0) + 1
            "clone_progress" -> decodeOrNull<com.yogesh.dray.model.CloneProgress>(payload)?.let { p ->
                cloneProgress[server] = cloneProgress[server].orEmpty() + (p.slug to p.line)
            }
            "machines_shared" -> decodeOrNull<Sharing>(payload)?.let { share(server, it.machines) }
            "session_created", "session_changed" -> decodeOrNull<SessionItem>(payload)?.let { item ->
                SessionKey(server, item.sessionId).let { announced[it] = (announced[it] ?: 0) + 1 }
                dropStalePick(SessionKey(server, item.sessionId), item)
                move(server) { rows -> rows + (SessionKey(server, item.sessionId) to item) }
                scope.launch { loadMarks(server, force = false, only = setOf(item.projectPath)) }
                // An older server sends `bots_changed` for the CLI alone, so a bot the app made is first seen as its chat.
                if (name == "session_created" && bots[server].orEmpty().none { it.path == item.cwd }) scope.launch { loadBots(server) }
            }
        }
    }

    /** An id the index does not name re-reads it, once per burst: what is left for a server from before `session_created`. */
    private fun notice(key: SessionKey) {
        if (items[key] != null || key.server in reading) return
        reading += key.server
        scope.launch {
            loadIndex(key.server)
            reading -= key.server
            loadMarks(key.server, force = false)
        }
    }

    private fun apply(key: SessionKey, e: AgentEvent) {
        notice(key)
        when (val p = e.payload) {
            is Payload.PermissionRequested, is Payload.QuestionsAsked, is Payload.VaultUnlockRequested ->
                if (asks[key].orEmpty().none { it.payload.askId == p.askId }) asks[key] = asks[key].orEmpty() + e
            is Payload.PermissionDecided -> retire(key, p.requestId)
            // A task's ask of its bot on another machine is that chat's card, never this one's.
            is Payload.SecretRequested ->
                if (!p.request.bot && asks[key].orEmpty().none { it.payload.askId == p.askId }) asks[key] = asks[key].orEmpty() + e
            is Payload.SecretAnswered -> retire(key, p.answer.requestId)
            is Payload.BackgroundTasks -> {
                tasks[key] = p.tasks
                serving.remove(key)
                if (p.tasks.isEmpty() && items[key]?.busy != true) strand(key)
            }
            is Payload.UserMessage -> {
                queued[key]?.let { q -> queued[key] = q.filter { it.text != p.text } }
                settleSends(key, e)
            }
            // A move made anywhere, even where its `session_changed` was missed: logged, so a catch-up carries it too.
            is Payload.AgentSwitched -> {
                items[key]?.let { if (it.harness != p.to) setItem(key, it.copy(harness = p.to)) }
                if (botState.unsent[key]?.harness == p.to) botState.unsent.remove(key)
            }
            else -> {}
        }
        if (!e.payload.isTransient) transcripts[key]?.let { transcripts[key] = it.plus(e) } ?: early[key]?.add(e)
    }

    /**
     * A pick naming the agent a task already runs is spent: kept, a missed `agent_switched` would
     * move the task back unasked. A bot chat's keeps a model the sheet changed. Store.swift's.
     */
    private fun dropStalePick(key: SessionKey, item: SessionItem) {
        val p = botState.unsent[key] ?: return
        if (p.harness == item.harness && (bot(key) == null || p.model == item.model)) botState.unsent.remove(key)
    }

    /**
     * Drops a session's cards once nothing could answer them: no turn running and no task left — the
     * server's own rule. Secret and Unlock vault cards stay: neither is answered to the child.
     */
    private fun strand(key: SessionKey) {
        if (items[key]?.busy == true || !tasks[key].isNullOrEmpty()) return
        val kept = asks[key].orEmpty().filter { it.payload is Payload.SecretRequested || it.payload is Payload.VaultUnlockRequested }
        if (kept.isEmpty()) asks.remove(key) else asks[key] = kept
    }

    /** `/file`'s URL for a path on a server, without the token: images send it as a header. */
    fun fileUrl(server: String, path: String, withToken: Boolean = false): String? {
        val c = connections[server] ?: return null
        val base = c.httpBase ?: return null
        val enc = { s: String -> URLEncoder.encode(s, "UTF-8").replace("+", "%20") }
        val p = path.removePrefix("file://")
        return buildString {
            append("$base/file?")
            if (withToken) append("token=${enc(c.token)}&")
            append("path=${enc(p)}")
            c.via?.let { append("&via=${enc(it)}") }
        }
    }

    companion object {
        /** How long a server may stay down before a session on it says so. */
        const val LOST_AFTER_MS = 10_000L
        private val copyIdsSerializer = MapSerializer(String.serializer(), String.serializer())
        private val wakeRoutesSerializer = MapSerializer(String.serializer(), WakeRoute.serializer())
        /** How long a send waits for a woken machine to answer: a Cloud start is measured in tens of seconds. */
        const val WAKE_WAIT_MS = 120_000L
    }
}

@Serializable
data class CachedList(val items: List<SessionItem>, val projects: List<Project>, val bots: List<Bot>)

/** Each server's last list and transcripts, read again from it whenever it answers. */
class Cache(private val root: File) {
    private fun folder(server: String) = File(root, server)

    fun forget(server: String) {
        folder(server).deleteRecursively()
    }

    fun readList(server: String): CachedList? =
        runCatching { wireJson.decodeFromString(CachedList.serializer(), File(folder(server), "list.json").readText()) }.getOrNull()

    fun writeList(server: String, list: CachedList) = write(File(folder(server), "list.json"), wireJson.encodeToString(CachedList.serializer(), list))

    /** The id is the server's to pick, so it is encoded down to one name that cannot leave the folder. */
    private fun transcriptFile(key: SessionKey) = File(folder(key.server), "t-" + URLEncoder.encode(key.id, "UTF-8") + ".json")

    fun readTranscript(key: SessionKey): JsonElement? =
        runCatching { wireJson.parseToJsonElement(transcriptFile(key).readText()) }.getOrNull()?.takeUnless { it is JsonNull }

    fun writeTranscript(key: SessionKey, raw: String) = write(transcriptFile(key), raw)

    /** A page's last read across every server, by page name: the pull requests and issues lists. */
    fun readPage(name: String): String? = runCatching { File(root, "page-$name.json").readText() }.getOrNull()

    fun writePage(name: String, text: String) = write(File(root, "page-$name.json"), text)

    private fun write(file: File, text: String) {
        runCatching {
            file.parentFile?.mkdirs()
            val tmp = File(file.parentFile, file.name + ".tmp")
            tmp.writeText(text)
            tmp.renameTo(file)
        }
    }
}
