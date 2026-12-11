package com.yogesh.dray.store

import androidx.compose.runtime.mutableStateMapOf
import com.yogesh.dray.model.BoatAccount
import com.yogesh.dray.model.BoatBase
import com.yogesh.dray.model.BoatSizes
import com.yogesh.dray.model.PROVIDERS
import com.yogesh.dray.model.clonedProject
import com.yogesh.dray.model.providerArgs
import com.yogesh.dray.model.providerLabel
import com.yogesh.dray.model.tooOldFor
import com.yogesh.dray.net.ConnState
import com.yogesh.dray.wire.DrayError
import com.yogesh.dray.wire.Project
import com.yogesh.dray.wire.decodeList
import com.yogesh.dray.wire.decodeOrNull
import com.yogesh.dray.wire.jsonOf
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope

/** A provider on one paired server: where its key, bases and sizes live. */
data class KeyAt(val server: String, val provider: String)

/**
 * byoBoat.ts, restated for the phone: each provider's account on the paired servers, the one
 * holding its key, and that key's bases and sizes. Every call goes to a paired server, never a
 * machine it shares: a task's sandbox holds no key.
 */
class Sandboxes(private val store: Store) {
    val accounts = mutableStateMapOf<KeyAt, BoatAccount>()
    val bases = mutableStateMapOf<KeyAt, List<BoatBase>>()
    val sizes = mutableStateMapOf<KeyAt, BoatSizes>()
    /** Providers a server is too old to tell apart from Boat. */
    val tooOld = mutableStateMapOf<KeyAt, Boolean>()

    /** Paired servers up now, the only ones a key can be on. */
    val servers: List<String>
        get() = store.live.filter { it.via == null && store.serverState[it.id] == ConnState.Connected }.map { it.id }

    /** The server holding `provider`'s key, the first that says so. */
    fun keyServer(provider: String): String? = servers.firstOrNull { accounts[KeyAt(it, provider)]?.connected == true }

    /** Providers with a key on some paired server, in the desktop's order. */
    val connected: List<String> get() = PROVIDERS.filter { keyServer(it) != null }

    private suspend fun call(at: KeyAt, cmd: String, vararg args: Pair<String, Any?>, timeoutMs: Long = 60_000) =
        store.call(at.server, cmd, jsonOf(*args, *providerArgs(at.provider)), timeoutMs)

    /** Reads one provider on one server: its account, and with a key, its bases and sizes. */
    suspend fun read(at: KeyAt) {
        if (tooOldFor(at.provider, store.release(at.server))) {
            tooOld[at] = true
            accounts.remove(at)
            return
        }
        tooOld.remove(at)
        // A server from before sandboxes answers `unknown command`: no key there.
        val account = runCatching { decodeOrNull<BoatAccount>(call(at, "boat_account")) }.getOrNull() ?: BoatAccount()
        accounts[at] = account
        if (!account.connected) {
            bases.remove(at)
            sizes.remove(at)
            return
        }
        runCatching { decodeList<BoatBase>(call(at, "boat_bases")) }.onSuccess { bases[at] = it }
        runCatching { decodeOrNull<BoatSizes>(call(at, "boat_sizes")) }.onSuccess { s -> if (s != null) sizes[at] = s }
    }

    /** Every provider on every paired server, at once. */
    suspend fun readAll() = coroutineScope {
        servers.flatMap { s -> PROVIDERS.map { p -> async { read(KeyAt(s, p)) } } }.awaitAll()
    }

    /** Only the servers not read yet: what New task needs to offer a sandbox, without asking again on every open. */
    suspend fun readUnread() = coroutineScope {
        servers.flatMap { s -> PROVIDERS.map { KeyAt(s, it) } }.filter { it !in accounts && it !in tooOld }
            .map { async { read(it) } }.awaitAll()
    }

    suspend fun readBases(at: KeyAt) {
        runCatching { decodeList<BoatBase>(call(at, "boat_bases")) }.onSuccess { bases[at] = it }
    }

    suspend fun connect(at: KeyAt, key: String) {
        call(at, "boat_connect", "key" to key)
        read(at)
    }

    suspend fun disconnect(at: KeyAt) {
        call(at, "boat_disconnect")
        read(at)
    }

    /** Builds `repo`'s base again on the base there is, as the desktop's Rebuild does. */
    suspend fun rebuild(at: KeyAt, repo: String) {
        decodeOrNull<BoatBase>(call(at, "boat_base_build", "repo" to repo, "current" to true))?.let { built ->
            bases[at] = bases[at].orEmpty().map { if (it.repo.equals(repo, true)) built else it }
        }
    }

    /** The size new tasks get, kept by the key's server so the desktop and its bots get it too. */
    suspend fun pickSize(at: KeyAt, size: String) {
        sizes[at]?.let { sizes[at] = it.copy(picked = size) }
        try {
            call(at, "boat_set_size", "size" to size)
        } catch (e: Exception) {
            read(at)
            throw e
        }
    }

    /** Where a placement is, for the dock: starting the machine, then cloning onto it. */
    enum class Step { Starting, Cloning }

    /**
     * A fresh sandbox on `provider` for one task in `slug`, the project cloned there: the server holding
     * the key makes it and shares it here, as it does for the desktop (#1957). Answers the machine's
     * server id and the clone's path. A machine that fails to clone is dropped.
     */
    suspend fun place(provider: String, slug: String, onStep: (Step) -> Unit): Pair<String, String> {
        val key = keyServer(provider) ?: throw DrayError("No ${providerLabel(provider)} key on a connected server")
        val at = KeyAt(key, provider)
        onStep(Step.Starting)
        // Minutes from a cold image; the server deletes a machine that never answers, so a retry starts clean.
        val machine = try {
            decodeOrNull<String>(call(at, "boat_start_machine", "repo" to slug, "size" to sizes[at]?.picked?.ifEmpty { null }, timeoutMs = 15 * 60_000))
                ?: throw DrayError("the server named no machine")
        } catch (e: Exception) {
            // A refused size moves the saved one.
            runCatching { decodeOrNull<BoatSizes>(call(at, "boat_sizes")) }.getOrNull()?.let { sizes[at] = it }
            throw DrayError("Couldn't start a ${providerLabel(provider)} machine: ${e.message}")
        }
        onStep(Step.Cloning)
        return try {
            val server = store.awaitShared(key, machine)
            val cloned = decodeList<Project>(store.call(server, "clone_github_repo", jsonOf("slug" to slug), timeoutMs = 10 * 60_000))
            store.attached(server, cloned)
            val project = clonedProject(cloned, slug, { it.remote }, { it.path }) ?: throw DrayError("the machine didn't list it afterwards")
            server to project.path
        } catch (e: Exception) {
            runCatching { store.call(key, "boat_drop", jsonOf("id" to machine)) }
            throw DrayError("Couldn't clone $slug onto its ${providerLabel(provider)} machine: ${e.message}")
        }
    }
}
