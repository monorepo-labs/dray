package com.yogesh.dray.store

import androidx.compose.runtime.mutableStateMapOf
import com.yogesh.dray.model.AutoRebuild
import com.yogesh.dray.model.BoatAccount
import com.yogesh.dray.model.BoatBase
import com.yogesh.dray.model.BoatHome
import com.yogesh.dray.model.BoatSizes
import com.yogesh.dray.model.DetectedSetup
import com.yogesh.dray.model.GithubRepo
import com.yogesh.dray.model.PROVIDERS
import com.yogesh.dray.model.SetupEdit
import com.yogesh.dray.model.SignInProgress
import com.yogesh.dray.model.SignIns
import com.yogesh.dray.model.clonedProject
import com.yogesh.dray.model.githubSlug
import com.yogesh.dray.model.sameRepo
import com.yogesh.dray.wire.obj
import com.yogesh.dray.wire.str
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
    val signIns = mutableStateMapOf<KeyAt, SignIns>()
    val home = mutableStateMapOf<KeyAt, BoatHome>()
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

    /** Everything a provider's page draws: the account and bases as [read], and its sign-ins and sign-ins sandbox. */
    suspend fun readPage(at: KeyAt) {
        read(at)
        if (accounts[at]?.connected != true) return
        readSignIns(at)
        readHome(at)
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
    suspend fun rebuild(at: KeyAt, repo: String) = build(at, repo, current = true)

    /** Starts a build from the saved setup: on the base there is, else fresh from the sign-ins. */
    suspend fun build(at: KeyAt, repo: String, current: Boolean) =
        keep(at, decodeOrNull<BoatBase>(call(at, "boat_base_build", "repo" to repo, "current" to current)))

    suspend fun cancel(at: KeyAt, repo: String) = keep(at, decodeOrNull<BoatBase>(call(at, "boat_base_cancel", "repo" to repo)))

    suspend fun updateDray(at: KeyAt, repo: String, latest: String) =
        keep(at, decodeOrNull<BoatBase>(call(at, "boat_base_update_dray", "repo" to repo, "channel" to "stable", "atLeast" to latest)))

    /** `auto` is UTC, as the server keeps it; null turns it off. */
    suspend fun setAuto(at: KeyAt, repo: String, auto: AutoRebuild?) =
        keep(at, decodeOrNull<BoatBase>(call(at, "boat_base_set_auto", "repo" to repo, "auto" to auto?.let {
            jsonOf("every" to it.every, "day" to it.day, "minute" to it.minute)
        })))

    /** Saves the setup page's copy; a null env value keeps the saved one. */
    suspend fun saveSetup(at: KeyAt, repo: String, setup: SetupEdit) = keep(at, decodeOrNull<BoatBase>(call(
        at, "boat_base_save_setup", "repo" to repo,
        "setup" to jsonOf(
            "branch" to setup.branch.trim(),
            "runtime" to setup.runtime,
            "install" to setup.install,
            "workspace" to setup.workspace,
            "apps" to setup.apps.map { jsonOf("name" to it.name, "path" to it.path, "enabled" to it.enabled, "build" to it.build, "test" to it.test) },
            "env" to setup.env.filter { it.name.isNotBlank() }.map { jsonOf("name" to it.name.trim(), "value" to it.value) },
        ),
    )))

    /** Every saved env value of `repo`'s base, by name, read only when the reader asks to see one. */
    suspend fun reveal(at: KeyAt, repo: String): Map<String, String> =
        call(at, "boat_base_reveal", "repo" to repo).obj?.mapValues { it.value.str.orEmpty() }.orEmpty()

    /** The repos the sign-ins sandbox's GitHub login reaches. */
    suspend fun githubRepos(at: KeyAt): List<GithubRepo> = decodeList(call(at, "boat_github_repos", timeoutMs = 120_000))

    /** A repo's setup read off a checkout on the key's server where it has one, else off GitHub there. */
    suspend fun detect(at: KeyAt, repo: String): DetectedSetup? {
        val checkout = store.projects[at.server].orEmpty().firstOrNull { githubSlug(it.remote)?.let { r -> sameRepo(r, repo) } == true }
        return if (checkout != null) decodeOrNull(store.call(at.server, "detect_cloud_setup", jsonOf("path" to checkout.path)))
        else decodeOrNull(store.call(at.server, "detect_cloud_setup_github", jsonOf("repo" to repo), timeoutMs = 120_000))
    }

    suspend fun readSignIns(at: KeyAt) {
        runCatching { decodeOrNull<SignIns>(call(at, "boat_sign_ins")) }.getOrNull()?.let { signIns[at] = it }
    }

    suspend fun readHome(at: KeyAt) {
        runCatching { decodeOrNull<BoatHome>(call(at, "boat_home")) }.getOrNull()?.let { home[at] = it }
    }

    suspend fun updateHomeDray(at: KeyAt, latest: String) {
        decodeOrNull<BoatHome>(call(at, "boat_home_update_dray", "channel" to "stable", "atLeast" to latest))?.let { home[at] = it }
    }

    suspend fun signInStart(at: KeyAt, agent: String): SignInProgress? =
        decodeOrNull(call(at, "boat_sign_in_start", "agent" to agent, timeoutMs = 10 * 60_000))

    suspend fun signInProgress(at: KeyAt): SignInProgress? = decodeOrNull(call(at, "boat_sign_in_progress"))

    suspend fun signInCode(at: KeyAt, code: String) { call(at, "boat_sign_in_code", "code" to code) }

    suspend fun signInCancel(at: KeyAt) { call(at, "boat_sign_in_cancel") }

    /** A build's answer replaces its base's row, or adds one for a repo set up just now. */
    private fun keep(at: KeyAt, base: BoatBase?): BoatBase? {
        base ?: return null
        val list = bases[at].orEmpty()
        bases[at] = if (list.any { sameRepo(it.repo, base.repo) }) list.map { if (sameRepo(it.repo, base.repo)) base else it } else list + base
        return base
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

    /** `slug`'s checkout on `server`, cloned there where it has none: where Fix's task runs. */
    suspend fun checkout(server: String, slug: String): String {
        store.projects[server].orEmpty().firstOrNull { githubSlug(it.remote)?.let { r -> sameRepo(r, slug) } == true }?.let { return it.path }
        val cloned = decodeList<Project>(store.call(server, "clone_github_repo", jsonOf("slug" to slug), timeoutMs = 10 * 60_000))
        store.attached(server, cloned)
        return clonedProject(cloned, slug, { it.remote }, { it.path })?.path ?: throw DrayError("the clone of $slug didn't list")
    }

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
