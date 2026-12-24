package com.yogesh.dray.model

import kotlinx.serialization.Serializable

@Serializable
data class Model(
    val id: String,
    val label: String = id,
    val efforts: List<String> = emptyList(),
    val defaultEffort: String? = null,
    val supportsFast: Boolean = false,
    /** Off the shortlist by default: a pinned older generation, reachable but not offered. */
    val secondary: Boolean? = null,
)

@Serializable
data class AgentAvailability(
    val harness: String, val available: Boolean = false, val label: String = harness, val reason: String = "",
    /** Set for an agent added over ACP. */
    val acp: AcpInfo? = null,
)

/** What `agent_availability` says of an added agent: the stances its modes honour and its own ways to sign in. */
@Serializable
data class AcpInfo(val stances: List<String>? = null, val signIn: List<AcpAuthMethod> = emptyList(), val signedOut: Boolean = false)

/** One way an added agent signs in: `terminal` runs its own command on its machine, `agent` asks the agent itself. */
@Serializable
data class AcpAuthMethod(val id: String, val name: String = id, val kind: String = "")

@Serializable
data class BranchList(val current: String? = null, val branches: List<String> = emptyList(), val defaultBase: String? = null, val dirty: Int = 0)

@Serializable
data class GithubRepo(val slug: String, val description: String? = null, val path: String? = null)

@Serializable
data class CloneProgress(val slug: String, val line: String = "")

/**
 * The desktop composer's rules, restated since neither side can call the other: `permission.ts`,
 * `fastMode.ts`, `model.ts` and `liveControls.ts`, as the iOS app's `Picks` restates them too.
 * Change one there, change it here.
 */
object Picks {
    /** `DEFAULT_MODEL_FOR`. Empty is "let the harness decide". */
    val defaultModel = mapOf(
        "claude_code" to "opus", "codex" to "gpt-6.2-sol", "pi" to "", "omp" to "", "fx" to "", "grok" to "grok-4.7",
        "opencode" to "", "antigravity" to "gemini-4-hydrogen",
    )
    /** Whether the agent runs a default of its own with no model named, so Default is a choice: an added agent always does, as on the desktop. */
    fun offersDefault(harness: String): Boolean = defaultModel[harness] == "" || harness.startsWith("acp:")
    const val DEFAULT_EFFORT = "high"
    val agentLabels = mapOf(
        "claude_code" to "Claude Code", "codex" to "Codex", "pi" to "pi", "omp" to "omp", "fx" to "fx", "grok" to "Grok",
        "opencode" to "OpenCode", "antigravity" to "Antigravity",
    )
    /** An agent added on the server (`acp:<id>`) is named by its id here; the server's own label rides `agent_availability`. */
    fun label(harness: String): String = agentLabels[harness] ?: harness.removePrefix("acp:")
    val effortLabels = mapOf("low" to "Low", "medium" to "Medium", "high" to "High", "xhigh" to "Extra High", "max" to "Max", "ultra" to "Ultra")
    val stances = listOf("bypassPermissions" to "Bypass permissions", "manual" to "Ask every time", "plan" to "Plan", "auto" to "Auto")

    /** `HONOURED`: absent means every stance applies. */
    private val honoured = mapOf(
        "codex" to listOf("bypassPermissions", "manual", "auto"),
        "pi" to emptyList(),
        "omp" to listOf("manual", "auto", "plan", "bypassPermissions"),
        "fx" to listOf("manual", "auto", "bypassPermissions"),
        "grok" to listOf("manual", "auto", "bypassPermissions"),
        "opencode" to listOf("manual", "auto", "plan", "bypassPermissions"),
        "antigravity" to listOf("manual", "auto", "plan", "bypassPermissions"),
    )

    /** Each added agent's stances, as the last `agent_availability` read named them: the desktop's `acpStances`. */
    private val acpStances = java.util.concurrent.ConcurrentHashMap<String, List<String>>()

    /** Keeps what a read of `agent_availability` says each added agent honours. */
    fun learn(agents: List<AgentAvailability>) {
        for (a in agents) a.acp?.stances?.let { acpStances[a.harness] = it }
    }

    /** An added agent unread yet has Ask and Bypass, the two every ACP agent takes. */
    fun honours(harness: String, mode: String) =
        (if (harness.startsWith("acp:")) acpStances[harness] ?: listOf("manual", "bypassPermissions") else honoured[harness])?.contains(mode) ?: true

    /** One honoured stance is not a menu, and pi honours none. */
    fun offersStances(harness: String) = stances.count { honours(harness, it.first) } > 1

    /** `stanceFor`: what the session will actually run, which is what the index records. */
    fun stanceFor(harness: String, mode: String): String {
        if (honours(harness, mode)) return mode
        // An added agent's narrowest stance is Ask, which it always has.
        if (harness.startsWith("acp:")) return "manual"
        return when (harness) {
            "fx", "codex" -> if (mode == "plan") "manual" else "auto"
            "grok" -> if (mode == "plan") "manual" else "bypassPermissions"
            // `dontAsk` is the only stance either misses, and the server runs it as Auto.
            "opencode", "antigravity" -> "auto"
            else -> "bypassPermissions"
        }
    }

    /**
     * `taskStance`: [stanceFor] for a task that already exists. A pi task recorded `plan` keeps it,
     * since it got there by moving from a `plan` task and must not come out able to write.
     */
    fun taskStance(harness: String, mode: String) = if (harness == "pi" && mode == "plan") "plan" else stanceFor(harness, mode)

    /** What each harness carries onto a prompt sent while a turn runs; `send_msg`'s gate states it too. */
    private val live = mapOf(
        "claude_code" to setOf("model", "stance", "fast"), "grok" to setOf("model", "effort", "fast"),
        "pi" to setOf("model", "effort"), "omp" to setOf("model", "effort"), "fx" to setOf("model", "effort", "stance", "fast"), "codex" to emptySet(),
        "opencode" to setOf("model", "effort"), "antigravity" to setOf("model", "effort"),
    )

    fun lockedMidTurn(harness: String, control: String, busy: Boolean) = busy && live[harness]?.contains(control) != true

    /** `forksIntoWorktree`: OpenCode and added agents keep a conversation in the folder it started in, so the server refuses. */
    fun forksIntoWorktree(harness: String) = harness != "opencode" && !harness.startsWith("acp:")

    /** The harness needs a route to fast mode (pi has none) and the model a faster tier; fx decides per model itself. */
    fun offersFast(harness: String, model: Model?): Boolean {
        if (harness !in setOf("claude_code", "codex", "fx", "grok")) return false
        return model?.supportsFast ?: (harness == "fx")
    }

    /** `usableModel`: a pick this list cannot run falls to the harness's default, never to the head of the list. */
    fun usableModel(models: List<Model>, picked: String, harness: String): String {
        if (models.isEmpty() || models.any { it.id == picked }) return picked
        val fallback = defaultModel[harness].orEmpty()
        if (fallback.isEmpty()) return ""
        return if (models.any { it.id == fallback }) fallback else models[0].id
    }

    /** `usableEffort`: the pick, else the model's default, else the app's, else the top rung. */
    fun usableEffort(model: Model, remembered: String?): String? {
        if (model.efforts.isEmpty()) return null
        for (wanted in listOf(remembered, model.defaultEffort, DEFAULT_EFFORT)) if (wanted != null && wanted in model.efforts) return wanted
        return model.efforts.last()
    }
}
