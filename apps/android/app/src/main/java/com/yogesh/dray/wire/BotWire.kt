package com.yogesh.dray.wire

import com.yogesh.dray.model.shortIdentifier
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement

/**
 * A bot's face: a shape name, hue degrees and, from #2034, a colour name. The hue stays beside the
 * name since it is what an older build draws.
 */
@Serializable
data class BotAvatar(val shape: String, val hue: Double, val colour: String? = null)

/** The bot's own face pick; absent for a bot made before there was one, which draws the face its id seeds. */
val Bot.face: BotAvatar? get() = decodeOrNull<BotAvatar>(avatar)

/** `bot_previews`' answer per chat: its row's line, worded by the server ("You: …", "Reacted 👍 to …", or the newest reply), and how many replies came since the reader last wrote. */
@Serializable
data class BotPreview(
    val text: String? = null,
    val replies: Int = 0,
    /** `text` is one plain line already, drawn as it is; false from a server that sends the raw reply. */
    val plain: Boolean = false,
)

/**
 * A flag a server holds for a session on a machine that is down (#1050, #1178): This Mac's, where
 * the desktop set a task aside, or merged its PR and settled it, while its sandbox slept.
 * `held_session_flags` answers them, `held_flags_changed` carries them under `held`.
 */
@Serializable
data class HeldFlag(
    val sessionId: String,
    val aside: Boolean? = null,
    val pinned: Boolean? = null,
    /** Set on a held settle alone. */
    val archived: Boolean? = null,
    /** When it was held; bringing a task back restarts its clock from here, as the desktop does. */
    val at: String? = null,
)

/** `dray session merge-card`'s card: the task, its repo and the PR to land. */
@Serializable
data class MergeCard(
    val taskId: String,
    val title: String = "",
    /** The repo root, where `pr_marks` and `merge_pr` run. */
    val projectPath: String = "",
    val branch: String = "",
    val number: Int,
    val url: String = "",
    /** The machine holding the task, where it is not the chat's; `repo` comes with it. */
    val machine: String? = null,
    val repo: String? = null,
) {
    /** Where `pr_marks` and `merge_pr` run on the chat's server: the checkout, or for a task on another machine its repo's key. */
    val prPath: String get() = repo?.let(::slugKey) ?: projectPath
}

/**
 * The key a server reads a repo's PRs through with no checkout: `github:owner/name`, or a
 * GitLab project's `gitlab:host/group/project` as it already is (`slugKey` in `pr.ts`).
 */
fun slugKey(slug: String): String = if (slug.startsWith("gitlab:")) slug else "github:$slug"


/** `dray session issue-card`'s card: GitHub issues the bot showed the reader, as GitHub had them when posted. */
@Serializable
data class IssueCard(
    /** `owner/name`, or a tracker plugin's id. */
    val repo: String,
    val issues: List<IssueCardRow> = emptyList(),
    /** What that plugin calls itself. */
    val trackerName: String? = null,
)

/** One issue on an [IssueCard]. `closed` is a bool, never a state enum, so a state an older build cannot spell fails nothing. */
@Serializable
data class IssueCardRow(
    val number: Int,
    val title: String = "",
    val url: String = "",
    val closed: Boolean = false,
    val labels: List<IssueLabel> = emptyList(),
    /** A tracker plugin's address, `jira:WEB-12`; null on GitHub's and GitLab's, which `number` names. */
    val identifier: String? = null,
) {
    val name: String get() = identifier?.let { shortIdentifier(it) } ?: "#$number"
}

/** A label in the colour GitHub gave it: six hex digits, no `#`. */
@Serializable
data class IssueLabel(val name: String, val color: String = "")

/** One lesson a bot's turn changed: a file of its instructions or memory, or a skill's whole folder. */
@Serializable
data class Lesson(
    val path: String,
    /** `instructions`, `skill` or `memory`. */
    val kind: String = "",
    /** `added`, `changed` or `removed`. */
    val change: String = "",
    val summary: String = "",
)

/** `bot_learned_diff`'s answer: a lesson before and after its commit, empty where it did not exist; a skill's changed files joined. */
@Serializable
data class LessonDiff(val path: String = "", val before: String = "", val after: String = "")

/**
 * One bot's "Waiting on you" card as its server judged it (#1259): `bot_stalls` answers every
 * bot's, `bot_stalls_changed` carries one, `live_state` all of them.
 */
data class BotStalls(
    val botId: String, val chatId: String, val rows: List<StallRow>, val tasks: Int, val judged: List<String>,
    /** The bot's tasks on machines that are down, as each last answered. */
    val lastKnown: List<LastKnown> = emptyList(),
) {
    companion object {
        fun decode(e: JsonElement?): BotStalls? {
            val botId = e["botId"].str ?: return null
            return BotStalls(botId, e["chatId"].str ?: "", decodeList(e["rows"]), e["tasks"].int ?: 0, decodeList(e["judged"]), decodeList(e["lastKnown"]))
        }
    }
}

/**
 * A task's flags as its machine, down now, last told the bot's server (#2888). Not a change waiting
 * to be sent, as a [HeldFlag] is: it says nothing once the task's own server answers.
 */
@Serializable
data class LastKnown(
    val sessionId: String,
    val archived: Boolean = false,
    /** Null, with the two below, on a task last heard of as settled. */
    val aside: Boolean? = null,
    val pinned: Boolean? = null,
    /** The row's `modified` then. */
    val modified: String? = null,
)

/** A card row, oldest stall first. `key` is what a dismissal stores. */
@Serializable
data class StallRow(
    val key: String,
    /** `waiting` or `ready`. */
    val kind: String,
    /** A ready PR GitHub is working out again after a merge: drawn, not mergeable. */
    val checking: Boolean = false,
    val since: Double = 0.0,
    /** The bot's line for the reader, written since the task last moved. */
    val need: String? = null,
    val pr: PrMark? = null,
    /** The task as its own server indexes it. */
    val item: SessionItem,
    /** The machine a task started with `--machine` runs on; none for the bot's own server. */
    val machine: String? = null,
    /** Its machine did not answer: nothing to open, merged through GitHub by `repo`. */
    val offline: Boolean = false,
    /** `owner/name`, for merging through the bot's server a task the phone cannot reach. */
    val repo: String? = null,
)

/** A bot's scheduled check, as `list_routines` answers it. Read leniently: a field missing or null costs itself, never the list. */
@Serializable
data class Routine(
    val id: String,
    val botId: String = "",
    val name: String = "",
    val prompt: String = "",
    val schedule: RoutineSchedule = RoutineSchedule(),
    val paused: Boolean = false,
    /** RFC3339; none while paused. */
    val nextRun: String? = null,
)

/** Every `everyMinutes`, or at `at` ("09:00") on `days`, 0 being Monday; no days is every day. */
@Serializable
data class RoutineSchedule(val everyMinutes: Int? = null, val at: String? = null, val days: List<Int> = emptyList())

/** A file in a bot's `docs/` folder, as `list_library` lists it. */
@Serializable
data class LibraryDoc(
    /** Absolute, on the bot's server. */
    val path: String,
    /** Under `docs/`, `/`-separated: `marketing/weekly-review.md`. */
    val rel: String = "",
    /** A Markdown doc's first `# ` heading. */
    val title: String? = null,
    /** RFC3339. */
    val modified: String = "",
)

/** A link or a file the bot filed with `dray bot library add`. `kind` is `link` or `file`, a string so a later kind cannot fail the read. */
@Serializable
data class LibraryItem(
    val id: String,
    val kind: String = "",
    /** The URL, or the file's absolute path on the bot's server. */
    val target: String = "",
    val title: String? = null,
    /** RFC3339. */
    val added: String = "",
)

/** A bot's Library (#1741). `pinned` holds `doc:<rel>` and `item:<id>` keys, oldest pin first. */
@Serializable
data class Library(
    val docs: List<LibraryDoc> = emptyList(),
    val items: List<LibraryItem> = emptyList(),
    val pinned: List<String> = emptyList(),
)
