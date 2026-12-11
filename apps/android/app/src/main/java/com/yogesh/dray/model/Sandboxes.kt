package com.yogesh.dray.model

import kotlinx.serialization.Serializable

// byoBoat.ts and SandboxesSettings.tsx, restated: the reader's own sandbox accounts (#1861), cut to
// what the phone shows and starts tasks on.

/** Every provider, in the order the desktop draws them. Boat's calls name none, as every client before the others did. */
val PROVIDERS = listOf("boat", "instabox", "agent37", "e2b")

fun providerLabel(p: String): String =
    mapOf("boat" to "Boat", "instabox" to "Instabox", "agent37" to "Agent37", "e2b" to "E2B")[p] ?: p

/** What a server holds of its key for a provider. Never the key. */
@Serializable
data class BoatAccount(val connected: Boolean = false, val login: String? = null, val error: String? = null)

/** An app whose build failed in a base's last build. */
@Serializable
data class AppFailure(val path: String = "")

/** A project's base, as `boat_bases` answers it: only what a row draws. */
@Serializable
data class BoatBase(
    val repo: String,
    /** `setup`, `building`, `ready` or `failed`. */
    val status: String = "setup",
    val builtAt: String? = null,
    val error: String? = null,
    val snapshot: String? = null,
    val kept: String? = null,
    val failedApps: List<AppFailure> = emptyList(),
) {
    /** A setup saved and a base to rebuild from: what the desktop's Rebuild needs. */
    val rebuildable: Boolean get() = status != "setup" && status != "building"
}

@Serializable
data class BoatSize(val id: String, val name: String = "", val vcpu: Int = 0, val memoryGb: Int = 0) {
    /** "4 CPU · 8 GB", the desktop's spec label. */
    val label: String get() = if (vcpu > 0) "$vcpu CPU · $memoryGb GB" else name.ifEmpty { id }
}

@Serializable
data class BoatSizes(val sizes: List<BoatSize> = emptyList(), val picked: String = "")

/** A project's `owner/name` where its remote is GitHub, as cloud.ts's `githubSlug`. */
fun githubSlug(remote: String?): String? =
    remote?.let { Regex("^(?:www\\.|ssh\\.)?github\\.com/([^/]+/[^/]+)$").find(it)?.groupValues?.get(1) }

fun sameRepo(a: String, b: String) = a.equals(b, ignoreCase = true)

/**
 * The arguments a `boat_*` call takes for `provider`: Boat's name none, so a server from before the
 * others reads them as it always did.
 */
fun providerArgs(provider: String): Array<Pair<String, Any?>> =
    if (provider == "boat") emptyArray() else arrayOf("provider" to provider)

/** The CLI release the other providers came in: an older server ignores `provider` and acts on Boat. */
const val SANDBOXES_SINCE = "0.30.0"

/** Whether a server on `release` would take a non-Boat provider for Boat. None said (the Mac app, a dev build) never is. */
fun tooOldFor(provider: String, release: String?): Boolean {
    if (provider == "boat" || release == null) return false
    val x = release.substringBefore('-').split('.').map { it.toIntOrNull() ?: 0 }
    val y = SANDBOXES_SINCE.split('.').map { it.toIntOrNull() ?: 0 }
    for (i in 0 until maxOf(x.size, y.size)) {
        val c = x.getOrElse(i) { 0 }.compareTo(y.getOrElse(i) { 0 })
        if (c != 0) return c < 0
    }
    return false
}

/** The checkout `clone_github_repo` made for `slug`, as `placeTask` finds it: by remote, else by folder name. */
fun <P> clonedProject(list: List<P>, slug: String, remote: (P) -> String?, path: (P) -> String): P? =
    list.firstOrNull { githubSlug(remote(it))?.let { r -> sameRepo(r, slug) } == true }
        ?: list.firstOrNull { path(it).trimEnd('/').endsWith("/" + slug.substringAfter('/')) }
