package com.yogesh.dray.model

import kotlinx.serialization.Serializable
import java.time.DayOfWeek
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.LocalTime
import java.time.ZoneId
import java.time.ZoneOffset
import java.time.temporal.TemporalAdjusters

// byoBoat.ts, cloudAccount.ts and SandboxesSettings.tsx, restated: the reader's own sandbox
// accounts (#1861), their sign-ins and each project's base.

/** Every provider, in the order the desktop draws them. Boat's calls name none, as every client before the others did. */
val PROVIDERS = listOf("boat", "instabox", "agent37", "e2b")

fun providerLabel(p: String): String =
    mapOf("boat" to "Boat", "instabox" to "Instabox", "agent37" to "Agent37", "e2b" to "E2B")[p] ?: p

/** Where each provider makes an API key: Connect's Open row. */
val PROVIDER_KEYS = mapOf(
    "boat" to "https://boat.dev/dashboard?tab=api-keys",
    "instabox" to "https://dashboard.instabox.sh/api-keys",
    "agent37" to "https://www.agent37.com/dashboard",
    "e2b" to "https://e2b.dev/dashboard?tab=keys",
)

/** What a server holds of its key for one account. Never the key. */
@Serializable
data class BoatAccount(val connected: Boolean = false, val login: String? = null, val org: String? = null, val error: String? = null)

/** One account a server holds a key for, as `sandbox_accounts` lists it. */
@Serializable
data class SandboxAccount(val id: String, val provider: String = "", val account: BoatAccount = BoatAccount())

/**
 * An account's id, what every `boat_*` call's `provider` takes: the provider's own for its first
 * account, as every key from before several were kept is, else `boat-1a2b3c4d`, which the server picks.
 */
private val ACCOUNT_ID = Regex("^(boat|instabox|agent37|e2b)(-[0-9a-f]{8})?$")

fun isSandboxId(id: String) = ACCOUNT_ID.matches(id)

fun providerOf(id: String): String = id.substringBefore('-')

/** Boat's first, then each provider's first account before its others, as the desktop orders them. */
fun accountRank(id: String): Int = PROVIDERS.indexOf(providerOf(id)) * 2 + (if (id.contains('-')) 1 else 0)

/** What each account is called: its org, else who the key is, else its provider; a second answering the same is numbered. */
fun sandboxNames(accounts: List<Pair<String, BoatAccount>>): Map<String, String> {
    val seen = mutableMapOf<Pair<String, String>, Int>()
    return accounts.associate { (id, account) ->
        val base = account.org ?: account.login ?: providerLabel(providerOf(id))
        val n = (seen[providerOf(id) to base] ?: 0) + 1
        seen[providerOf(id) to base] = n
        id to if (n == 1) base else "$base $n"
    }
}

/** How New task names account `id`: its provider, with the account's own name only where two share it ("Boat · Dray 2"). */
fun sandboxLabel(id: String, accounts: List<Pair<String, BoatAccount>>): String {
    val provider = providerLabel(providerOf(id))
    if (accounts.count { providerOf(it.first) == providerOf(id) } < 2) return provider
    return "$provider · ${sandboxNames(accounts)[id] ?: provider}"
}

/** An app whose build failed in a base's last build, with the command and its last lines. */
@Serializable
data class AppFailure(val path: String = "", val error: String = "")

@Serializable
data class BaseApp(val name: String = "", val path: String = "", val enabled: Boolean = true, val build: String = "", val test: String = "")

/** A base's saved setup. Env values never come with it; `boat_base_reveal` reads them. */
@Serializable
data class BaseSetup(
    val branch: String = "",
    val runtime: String = "",
    val install: String = "",
    val workspace: String? = null,
    val apps: List<BaseApp> = emptyList(),
    val env: List<String> = emptyList(),
)

/** One step of a build: `waiting`, `running`, `done` or `failed`. */
@Serializable
data class BuildStep(val name: String = "", val detail: String? = null, val state: String = "waiting")

/** When a base rebuilds on its own: `daily` or `weekly`, `day` Monday 0 to Sunday 6, `minute` of the day. UTC on the wire. */
@Serializable
data class AutoRebuild(val every: String = "daily", val day: Int = 0, val minute: Int = 3 * 60)

/** A project's base, as `boat_bases` answers it. */
@Serializable
data class BoatBase(
    val repo: String,
    /** `setup`, `building`, `ready` or `failed`. */
    val status: String = "setup",
    val setup: BaseSetup? = null,
    val steps: List<BuildStep> = emptyList(),
    val builtAt: String? = null,
    val error: String? = null,
    val snapshot: String? = null,
    val kept: String? = null,
    val dray: String? = null,
    /** What runs while building: `build`, `auto` or `updateDray`. */
    val job: String? = null,
    val auto: AutoRebuild? = null,
    val failedApps: List<AppFailure> = emptyList(),
) {
    /** A saved base task machines start from. */
    val ready: Boolean get() = snapshot != null || kept != null
    val building: Boolean get() = status == "building"
    /** Kept through a job on a built base: a save drops the old snapshot before the new one lands. */
    val built: Boolean get() = ready || (building && builtAt != null)
    val rebuildable: Boolean get() = ready && !building
}

@Serializable
data class BoatSize(val id: String, val name: String = "", val vcpu: Int = 0, val memoryGb: Int = 0) {
    /** "4 CPU · 8 GB", the desktop's spec label. */
    val label: String get() = if (vcpu > 0) "$vcpu CPU · $memoryGb GB" else name.ifEmpty { id }
}

@Serializable
data class BoatSizes(val sizes: List<BoatSize> = emptyList(), val picked: String = "")

/** An agent signed in on the provider's sign-ins sandbox, as its own CLI says. */
@Serializable
data class SignedIn(val who: String? = null, val plan: String? = null)

@Serializable
data class SignIns(
    val claude: SignedIn? = null,
    val codex: SignedIn? = null,
    val github: SignedIn? = null,
    val grok: SignedIn? = null,
    val fx: SignedIn? = null,
    val pi: SignedIn? = null,
    val opencode: SignedIn? = null,
    val antigravity: SignedIn? = null,
    /** Agents beyond Claude, Codex and GitHub the reader added, in the order added. */
    val added: List<String> = emptyList(),
) {
    /** By `login.sh`'s name for the agent; `gh` is GitHub. */
    fun of(agent: String): SignedIn? = when (agent) {
        "claude" -> claude; "codex" -> codex; "gh" -> github; "grok" -> grok; "fx" -> fx
        "pi" -> pi; "opencode" -> opencode; "antigravity" -> antigravity; else -> null
    }
}

/** One sign-in as its sheet draws it. `state`: `working`, `waiting`, `checking`, `done` or `failed`. */
@Serializable
data class SignInProgress(
    val agent: String = "",
    val step: String = "",
    val state: String = "working",
    val url: String? = null,
    val code: String? = null,
    /** The page gives back a code to paste here. */
    val paste: Boolean = false,
    val error: String? = null,
)

/** The sign-ins sandbox's Dray: every new base starts as a fork of it. */
@Serializable
data class BoatHome(val dray: String? = null, val exists: Boolean = false, val updating: Boolean = false, val error: String? = null)


/** What `detect_cloud_setup` reads off a checkout, or `detect_cloud_setup_github` off GitHub. */
@Serializable
data class DetectedSetup(
    val runtime: String? = null,
    val install: String? = null,
    val workspace: String? = null,
    val apps: List<DetectedApp> = emptyList(),
    val env: List<String> = emptyList(),
) {
    @Serializable
    data class DetectedApp(val name: String = "", val path: String = "", val build: String? = null, val test: String? = null)
}

/** One env var on the setup page: a null `value` keeps what is saved. */
data class EnvEdit(val name: String, val value: String?)

/** The setup page's working copy, saved as `boat_base_save_setup`'s `setup`. */
data class SetupEdit(
    val branch: String = "",
    val runtime: String = "",
    val install: String = "",
    val workspace: String? = null,
    val apps: List<BaseApp> = emptyList(),
    val env: List<EnvEdit> = emptyList(),
)

/** The agents a base can be signed in to, as the desktop lists them: the three first, then Add agent's. */
val BASE_AGENTS = listOf("claude", "codex", "gh")
val MORE_AGENTS = listOf("pi", "fx", "grok", "opencode", "antigravity")

fun agentLabel(agent: String): String = mapOf(
    "claude" to "Claude", "codex" to "Codex", "gh" to "GitHub", "pi" to "pi", "fx" to "fx",
    "grok" to "Grok", "opencode" to "OpenCode", "antigravity" to "Antigravity",
)[agent] ?: agent

/** The harness whose mark an agent's row draws; GitHub has none. */
fun agentHarness(agent: String): String? = when (agent) {
    "claude" -> "claude_code"; "gh" -> null; else -> agent
}

private val PLANS = mapOf("prolite" to "Pro Lite", "promax" to "Pro Max", "edu_plus" to "Edu Plus", "edu_pro" to "Edu Pro")

/** A sign-in row's detail, "Plus · a@b.dev", or null where none is signed in. */
fun signedInDetail(signed: SignedIn?): String? {
    signed ?: return null
    val plan = signed.plan?.let { p -> PLANS[p] ?: (p.replaceFirstChar { it.uppercase() }.replace('_', ' ')) }
    return listOfNotNull(plan, signed.who).joinToString(" · ").ifEmpty { "Signed in" }
}

/** Whether a base can be set up: GitHub and at least one agent signed in (Yogesh: "connect gh and at least one agent"). */
fun basesReady(signIns: SignIns?): Boolean {
    signIns ?: return false
    val agent = listOf(signIns.claude, signIns.codex, signIns.grok, signIns.fx, signIns.pi, signIns.opencode, signIns.antigravity).any { it != null }
    return signIns.github != null && agent
}

/** A project's `owner/name` where its remote is GitHub, as cloud.ts's `githubSlug`. */
fun githubSlug(remote: String?): String? =
    remote?.let { Regex("^(?:www\\.|ssh\\.)?github\\.com/([^/]+/[^/]+)$").find(it)?.groupValues?.get(1) }

fun sameRepo(a: String, b: String) = a.equals(b, ignoreCase = true)

fun repoName(repo: String) = repo.substringAfterLast('/')

/**
 * The arguments a `boat_*` call takes for account `id`: the first Boat account's name none, so a
 * server from before the others reads them as it always did.
 */
fun providerArgs(id: String): Array<Pair<String, Any?>> =
    if (id == "boat") emptyArray() else arrayOf("provider" to id)

/** The CLI release the other providers came in: an older server ignores `provider` and acts on Boat. */
const val SANDBOXES_SINCE = "0.30.0"
/** The release several accounts on one provider came in: `sandbox_accounts`, `sandbox_add`, an account id in `provider`. */
const val ACCOUNTS_SINCE = "0.30.2"
/** The release Update Dray and auto rebuilds came in (#1959). */
const val UPKEEP_SINCE = "0.27.0"

/** Numeric, part by part, a prerelease's suffix ignored: 0.10.0 is past 0.9.3. */
fun compareRelease(a: String, b: String): Int {
    val x = a.substringBefore('-').split('.').map { it.toIntOrNull() ?: 0 }
    val y = b.substringBefore('-').split('.').map { it.toIntOrNull() ?: 0 }
    for (i in 0 until maxOf(x.size, y.size)) {
        val c = x.getOrElse(i) { 0 }.compareTo(y.getOrElse(i) { 0 })
        if (c != 0) return c
    }
    return 0
}

/** Whether a server on `release` predates `since`. None said (the Mac app, a dev build) never does. */
fun olderThan(release: String?, since: String) = release != null && compareRelease(release, since) < 0

/** Whether a server on `release` can't act on account `id`: it would take another provider for Boat, or refuse a second account. */
fun tooOldFor(id: String, release: String?): Boolean = when {
    id == "boat" -> false
    id.contains('-') -> olderThan(release, ACCOUNTS_SINCE)
    else -> olderThan(release, SANDBOXES_SINCE)
}

/** Whether a sandbox's Dray is older than `latest`. One that says none predates saying, so is behind anything out. */
fun drayBehind(have: String?, latest: String?): Boolean {
    latest ?: return false
    return have == null || compareRelease(have, latest) < 0
}

/** The checkout `clone_github_repo` made for `slug`, as `placeTask` finds it: by remote, else by folder name. */
fun <P> clonedProject(list: List<P>, slug: String, remote: (P) -> String?, path: (P) -> String): P? =
    list.firstOrNull { githubSlug(remote(it))?.let { r -> sameRepo(r, slug) } == true }
        ?: list.firstOrNull { path(it).trimEnd('/').endsWith("/" + slug.substringAfter('/')) }

/** The repos a provider's page lists: every project's GitHub repo and every base, GitHub's casing kept, by name. */
fun baseRepos(projectRemotes: List<String?>, bases: List<BoatBase>): List<String> {
    val repos = mutableListOf<String>()
    for (slug in projectRemotes.map(::githubSlug) + bases.map { it.repo }) {
        if (slug != null && repos.none { sameRepo(it, slug) }) repos += slug
    }
    return repos.sortedBy { repoName(it).lowercase() }
}

/**
 * The setup page's starting point, cloudAccount.ts's `withDetected`: what is saved, with what the
 * checkout says filling what nothing saved yet, and which fields that filled.
 */
fun withDetected(saved: BaseSetup?, found: DetectedSetup?): Pair<SetupEdit, Set<String>> {
    val detected = mutableSetOf<String>()
    fun pick(key: String, mine: String?, theirs: String?): String {
        if (!mine.isNullOrEmpty()) return mine
        if (!theirs.isNullOrEmpty()) detected += key
        return theirs.orEmpty()
    }
    val apps = saved?.apps.orEmpty().toMutableList()
    for (app in found?.apps.orEmpty()) {
        val at = apps.indexOfFirst { it.path == app.path }
        if (at >= 0) {
            val have = apps[at]
            apps[at] = have.copy(build = pick("${app.path}:build", have.build, app.build), test = pick("${app.path}:test", have.test, app.test))
        } else {
            if (!app.build.isNullOrEmpty()) detected += "${app.path}:build"
            if (!app.test.isNullOrEmpty()) detected += "${app.path}:test"
            apps += BaseApp(app.name, app.path, !app.build.isNullOrEmpty() || !app.test.isNullOrEmpty(), app.build.orEmpty(), app.test.orEmpty())
        }
    }
    val env = saved?.env.orEmpty().map { EnvEdit(it, null) }.toMutableList()
    // A name the repo's env example lists and nothing saved yet, its value left to fill.
    for (name in found?.env.orEmpty()) if (env.none { it.name == name }) env += EnvEdit(name, "")
    return SetupEdit(
        branch = saved?.branch.orEmpty(),
        runtime = pick("runtime", saved?.runtime, found?.runtime),
        install = pick("install", saved?.install, found?.install),
        workspace = saved?.workspace ?: found?.workspace,
        apps = apps,
        env = env,
    ) to detected
}

/** A pasted `.env`'s variables, a later line winning, as cloudAccount.ts's `parseDotenv`. */
fun parseDotenv(text: String): List<EnvEdit> {
    val out = LinkedHashMap<String, String>()
    for (raw in text.lines()) {
        val line = raw.trim().removePrefix("export ").trimStart()
        if (line.isEmpty() || line.startsWith("#")) continue
        val eq = line.indexOf('=')
        if (eq < 1) continue
        val name = line.substring(0, eq).trim()
        if (!Regex("^[A-Za-z_][A-Za-z0-9_]*$").matches(name)) continue
        var value = line.substring(eq + 1).trim()
        val quote = value.firstOrNull()
        value = if ((quote == '"' || quote == '\'') && value.length > 1 && value.last() == quote) value.substring(1, value.length - 1)
        else value.replace(Regex("\\s+#.*$"), "")
        out[name] = value
    }
    return out.map { (k, v) -> EnvEdit(k, v) }
}

/** A new schedule starts at 03:00 on a Monday, the quiet end of the week. */
val AUTO_START = AutoRebuild("daily", 0, 3 * 60)

val WEEKDAYS = listOf("Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday")

fun clockTime(minute: Int) = "%02d:%02d".format(minute / 60, minute % 60)

/** A local schedule as a base row says it: "Daily 03:00", "Mon 03:00". */
fun autoLabel(local: AutoRebuild) = "${if (local.every == "daily") "Daily" else WEEKDAYS[local.day].take(3)} ${clockTime(local.minute)}"

/** Moves a schedule between zones on this week's dates, so a time crossing midnight moves its day. */
private fun shift(s: AutoRebuild, from: ZoneId, to: ZoneId, today: LocalDate): AutoRebuild {
    val monday = today.with(TemporalAdjusters.previousOrSame(DayOfWeek.MONDAY))
    val at = LocalDateTime.of(monday.plusDays(s.day.toLong()), LocalTime.of(s.minute / 60, s.minute % 60)).atZone(from).withZoneSameInstant(to)
    return AutoRebuild(s.every, at.dayOfWeek.value - 1, at.hour * 60 + at.minute)
}

/** The reader's local day and time as the server's UTC schedule. */
fun autoToUtc(local: AutoRebuild, zone: ZoneId = ZoneId.systemDefault(), today: LocalDate = LocalDate.now()) = shift(local, zone, ZoneOffset.UTC, today)

/** The server's UTC schedule as the reader's local day and time. */
fun autoToLocal(utc: AutoRebuild, zone: ZoneId = ZoneId.systemDefault(), today: LocalDate = LocalDate.now()) = shift(utc, ZoneOffset.UTC, zone, today)

/** Fix's brief for a failed app (#2015), baseFix.ts's `baseFixPrompt`: mend the base with `dray sandbox`. */
fun baseFixPrompt(repo: String, app: BaseApp, error: String, machine: String?): String {
    val sandbox = if (machine != null) "dray sandbox --machine \"$machine\"" else "dray sandbox"
    return listOf(
        "${app.name} (${if (app.path == ".") "the repo's root" else app.path}) failed to build in the Boat sandbox base for $repo.",
        "",
        "Its build command: `${app.build}`",
        "",
        "The error from the base build:",
        "```",
        error.trim(),
        "```",
        "",
        "Work out what the base is missing, a system package, a setup step or a wrong command, and fix the base's setup with `$sandbox base set $repo …`; `$sandbox base show $repo` shows it. A system package goes in --install, before the project's own install. Then rebuild with `$sandbox base build $repo --no-wait` and follow it with `$sandbox base wait $repo --max-minutes 1` until it ends, again until ${app.name} builds. Change the project's own code only where the build itself is broken, and say so.",
    ).joinToString("\n")
}
