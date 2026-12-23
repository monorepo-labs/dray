package com.yogesh.dray.model

import com.yogesh.dray.wire.AgentEvent
import com.yogesh.dray.wire.Payload
import com.yogesh.dray.wire.SecretRequest
import com.yogesh.dray.wire.SecretTask
import com.yogesh.dray.wire.VaultStatus

/** More saved secrets than this and the card's picker opens with a search. The desktop and iOS pickers use the same number. */
const val SECRET_SEARCH_AFTER = 6

/**
 * The saved names a search keeps, in their order: every word must appear in the name, case aside,
 * and `_` counts as a space, so "github token" finds GITHUB_TOKEN. The desktop's `matchSecrets`.
 */
fun matchSecrets(names: List<String>, query: String): List<String> {
    val words = query.lowercase().split(Regex("[\\s_]+")).filter { it.isNotEmpty() }
    if (words.isEmpty()) return names
    return names.filter { n -> val name = n.lowercase(); words.all { name.contains(it) } }
}

/**
 * The asks one secret card draws, the desktop's `secretCard`: a name asked alone is its own card,
 * and a group draws where its first open ask stands, the rest of it there too. Empty for any other
 * member of a group, which that first card already holds.
 */
fun secretCard(asks: List<AgentEvent>, ask: SecretRequest): List<SecretRequest> {
    val group = ask.group ?: return listOf(ask)
    val members = asks.mapNotNull { (it.payload as? Payload.SecretRequested)?.request?.takeIf { r -> r.group == group } }
    return if (members.firstOrNull()?.requestId == ask.requestId) members else emptyList()
}

/** A chat's open cards, one per group: the asks [secretCard] draws nothing for are left out. */
fun cardAsks(asks: List<AgentEvent>): List<AgentEvent> = asks.filter { e ->
    val secret = (e.payload as? Payload.SecretRequested)?.request ?: return@filter true
    secretCard(asks, secret).isNotEmpty()
}

/** One row of a grouped card as the reader has it. `auto` implies keeping a pasted one. */
data class SecretField(
    val pasting: Boolean,
    val pick: String,
    val value: String = "",
    val keep: Boolean = false,
    val auto: Boolean = false,
    val declined: Boolean = false,
) {
    val filled: Boolean get() = value.isNotBlank()

    companion object {
        /** Opens on Use saved where a saved one comes close, else on the paste field. */
        fun fresh(ask: SecretRequest) =
            SecretField(pasting = ask.closest == null, pick = ask.closest ?: ask.savedNames.firstOrNull() ?: ask.name)
    }
}

/**
 * `answer_secret_requests`' entry for one row, as the desktop card sends it: a declined row, or
 * every row where the whole card is declined, is `{requestId}` alone; a saved one names `from`.
 */
fun secretReply(requestId: String, field: SecretField, declineAll: Boolean = false): Map<String, Any> = when {
    declineAll || field.declined -> mapOf("requestId" to requestId)
    !field.pasting -> mapOf("requestId" to requestId, "useSaved" to true, "always" to field.auto, "from" to field.pick)
    else -> mapOf("requestId" to requestId, "value" to field.value.trim(), "keep" to (field.keep || field.auto), "always" to field.auto)
}

/** Share waits on every pasted row not declined, and needs one row not declined. */
fun secretCardReady(fields: List<SecretField>): Boolean {
    val open = fields.filter { !it.declined }
    return open.isNotEmpty() && open.all { !it.pasting || it.filled }
}

/** The fewest characters a new passphrase takes, as the server checks it. */
const val MIN_PASSPHRASE = 8

/** Why a new passphrase and its repeat cannot be set yet, or null where they can. The desktop's `passphraseProblem`. */
fun passphraseProblem(passphrase: String, repeat: String): String? = when {
    passphrase.codePointCount(0, passphrase.length) < MIN_PASSPHRASE -> "At least $MIN_PASSPHRASE characters"
    passphrase != repeat -> "Passphrases differ"
    else -> null
}

/** What an answer needs of the vault it reads or saves in: nothing, a first passphrase, or the one that opens it. */
enum class VaultNeed { None, New, Unlock }

/**
 * A row's need, as the desktop card works it out. A saved one is read where the card says it is, the
 * task's machine or `vault`'s; a pasted one is kept in `vault`, and touches none where it isn't kept.
 */
fun vaultNeed(vault: VaultStatus?, task: SecretTask?, field: SecretField): VaultNeed {
    if (field.declined) return VaultNeed.None
    if (!field.pasting && task?.savedThere == true) return if (task.locked) VaultNeed.Unlock else VaultNeed.None
    if (field.pasting && !field.keep && !field.auto) return VaultNeed.None
    return when {
        vault == null -> VaultNeed.None
        vault.locked && vault.takesPassphrase -> VaultNeed.Unlock
        vault.unset -> VaultNeed.New
        else -> VaultNeed.None
    }
}

/** A whole card's need: a locked vault's passphrase over a first one, since an answer carries one. */
fun vaultNeed(needs: List<VaultNeed>): VaultNeed = needs.maxOrNull() ?: VaultNeed.None

/** Whether a refused answer was the passphrase's fault, which reddens its field in place of the words. */
fun wrongPassphrase(message: String?): Boolean = message?.contains("wrong passphrase") == true

/**
 * A sign-in card's `answer_secret_requests` entry: a pasted code goes as `value`, Done as `done`,
 * and a decline is the id alone, as the desktop's `SignInRequest` sends them.
 */
fun signInReply(requestId: String, done: Boolean, code: String? = null): Map<String, Any> = when {
    code != null -> mapOf("requestId" to requestId, "value" to code.trim())
    done -> mapOf("requestId" to requestId, "done" to true)
    else -> mapOf("requestId" to requestId)
}

/** The link's host for a sign-in button: github.com for https://www.github.com/login/device. */
fun signInHost(url: String): String = runCatching { java.net.URI(url).host?.removePrefix("www.") }.getOrNull() ?: url
