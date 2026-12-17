package com.yogesh.dray.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.foundation.text.appendInlineContent
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.text.Placeholder
import androidx.compose.ui.text.PlaceholderVerticalAlign
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.unit.sp
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.automirrored.filled.OpenInNew
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.MoreHoriz
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.outlined.Cloud
import androidx.compose.material.icons.outlined.CloudOff
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.ErrorOutline
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.RadioButtonUnchecked
import androidx.compose.material.icons.outlined.Repeat
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.Upgrade
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.unit.dp
import com.yogesh.dray.model.AUTO_START
import com.yogesh.dray.model.AutoRebuild
import com.yogesh.dray.model.BASE_AGENTS
import com.yogesh.dray.model.BoatBase
import com.yogesh.dray.model.BuildStep
import com.yogesh.dray.model.WEEKDAYS
import com.yogesh.dray.model.GithubRepo
import com.yogesh.dray.model.MORE_AGENTS
import com.yogesh.dray.model.PROVIDERS
import com.yogesh.dray.model.PROVIDER_KEYS
import com.yogesh.dray.model.ACCOUNTS_SINCE
import com.yogesh.dray.model.providerOf
import com.yogesh.dray.model.sandboxNames
import com.yogesh.dray.model.SignInProgress
import com.yogesh.dray.model.UPKEEP_SINCE
import com.yogesh.dray.model.agentHarness
import com.yogesh.dray.model.agentLabel
import com.yogesh.dray.model.autoLabel
import com.yogesh.dray.model.autoToLocal
import com.yogesh.dray.model.autoToUtc
import com.yogesh.dray.model.baseRepos
import com.yogesh.dray.model.basesReady
import com.yogesh.dray.model.clockTime
import com.yogesh.dray.model.drayBehind
import com.yogesh.dray.model.githubSlug
import com.yogesh.dray.model.olderThan
import com.yogesh.dray.model.providerLabel
import com.yogesh.dray.model.repoName
import com.yogesh.dray.model.sameRepo
import com.yogesh.dray.model.signedInDetail
import com.yogesh.dray.store.KeyAt
import com.yogesh.dray.wire.parseDate
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.text.DateFormat
import java.util.Date

// SandboxesSettings.tsx, restated for the phone: the accounts, each one's page (its key, size,
// sign-ins and bases), and a base's setup page (SandboxBase.kt). Same server calls, same order.

private sealed interface SandboxPage {
    data class Account(val id: String) : SandboxPage
    data class Base(val at: KeyAt, val repo: String) : SandboxPage
}

/** Settings › Sandboxes, and the pages it opens. */
@Composable
fun SandboxesSettings(back: () -> Unit) {
    val store = LocalStore.current
    val sandboxes = store.sandboxes
    var stack by remember { mutableStateOf(listOf<SandboxPage>()) }
    // The build a Build base started, watched on its provider's page.
    var watching by remember { mutableStateOf<Pair<KeyAt, String>?>(null) }
    BackHandler(stack.isNotEmpty()) { stack = stack.dropLast(1) }
    val servers = sandboxes.servers
    LaunchedEffect(servers) { sandboxes.readAll() }
    LaunchedEffect(Unit) { Releases.refresh() }

    when (val page = stack.lastOrNull()) {
        null -> AccountsPage(back) { stack = stack + SandboxPage.Account(it) }
        is SandboxPage.Account -> {
            val key = sandboxes.keyServer(page.id)
            if (key == null) {
                // Removed here or elsewhere: nothing left to show.
                LaunchedEffect(Unit) { stack = stack.dropLast(1) }
                return
            }
            val at = KeyAt(key, page.id)
            ProviderPage(
                at,
                watching = watching?.takeIf { it.first.account == page.id }?.second,
                watch = { repo -> watching = repo?.let { at to it } },
                back = { stack = stack.dropLast(1) },
                edit = { repo -> stack = stack + SandboxPage.Base(at, repo) },
            )
        }
        is SandboxPage.Base -> SandboxBasePage(
            page.at, page.repo,
            back = { stack = stack.dropLast(1) },
            building = {
                watching = page.at to page.repo
                stack = stack.dropLast(1)
            },
        )
    }
}

/**
 * Every connected account, each opening its page, with Add sandbox at the title's right. Until one
 * is connected, each provider's switch instead.
 */
@Composable
private fun AccountsPage(back: () -> Unit, open: (String) -> Unit) {
    val store = LocalStore.current
    val sandboxes = store.sandboxes
    var connecting by remember { mutableStateOf<String?>(null) }
    var adding by remember { mutableStateOf<String?>(null) }
    val servers = sandboxes.servers
    val connected = sandboxes.connected
    val names = sandboxNames(sandboxes.named)

    SettingsPage("Sandboxes", back, action = { AddSandbox { adding = it } }) {
        if (connected.isNotEmpty()) RowGroup {
            connected.forEachIndexed { i, id ->
                if (i > 0) RowDivider(inset = 48.dp)
                val key = sandboxes.keyServer(id) ?: return@forEachIndexed
                val account = sandboxes.accounts[KeyAt(key, id)]
                val label = providerLabel(providerOf(id))
                val name = names[id] ?: label
                ActionRow(
                    { Icon(Icons.Outlined.Cloud, null, Modifier.size(20.dp), tint = if (account?.error != null) Dray.destructive else Dray.text) },
                    name,
                    detail = listOfNotNull(
                        label.takeIf { it != name },
                        account?.login?.takeIf { it != name },
                        store.name(key).takeIf { servers.size > 1 },
                    ).joinToString(" · ").ifEmpty { null },
                    onClick = { open(id) },
                ) { Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, null, Modifier.size(20.dp), tint = Dray.tertiary) }
            }
        } else if (sandboxes.read) RowGroup {
            PROVIDERS.forEachIndexed { i, p ->
                if (i > 0) RowDivider(inset = 48.dp)
                val old = servers.isNotEmpty() && servers.all { sandboxes.tooOld[KeyAt(it, p)] == true }
                ProviderRow(p, enabled = servers.isNotEmpty() && !old) { connecting = p }
            }
        }
    }

    connecting?.let { p -> ConnectSheet(p, null) { connecting = null } }
    adding?.let { p -> ConnectSheet(p, null, add = true) { adding = null } }
}

/** Add sandbox: a provider, then its Connect. */
@Composable
private fun AddSandbox(pick: (String) -> Unit) {
    Box {
        var menu by remember { mutableStateOf(false) }
        Row(
            Modifier.clip(CircleShape).clickable { menu = true }.padding(horizontal = 10.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Icon(Icons.Filled.Add, null, Modifier.size(18.dp), tint = Dray.text)
            Text("Add sandbox", style = Dray.Font.subhead, maxLines = 1)
        }
        DropdownMenu(menu, { menu = false }, Modifier.widthIn(min = 180.dp), containerColor = Dray.raised) {
            for (p in PROVIDERS) DropdownMenuItem(
                text = { Text(providerLabel(p), style = Dray.Font.body) },
                leadingIcon = { Icon(Icons.Outlined.Cloud, null, Modifier.size(20.dp), tint = Dray.secondary) },
                onClick = { menu = false; pick(p) },
            )
        }
    }
}

/** A provider before any account is connected: its mark and its switch, which opens Connect. */
@Composable
private fun ProviderRow(provider: String, enabled: Boolean, connect: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 52.dp).alpha(if (enabled) 1f else 0.45f).padding(start = 16.dp, end = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Icon(Icons.Outlined.CloudOff, null, Modifier.size(20.dp), tint = Dray.tertiary)
        Text(providerLabel(provider), Modifier.weight(1f), style = Dray.Font.body, maxLines = 1)
        PickSwitch(false, enabled = enabled) { if (it) connect() }
    }
}

/**
 * One provider's page, the desktop's Overview: the key and where it lives, the size new tasks get,
 * the sign-ins every base forks from, and a base per project.
 */
@Composable
private fun ProviderPage(at: KeyAt, watching: String?, watch: (String?) -> Unit, back: () -> Unit, edit: (String) -> Unit) {
    val store = LocalStore.current
    val sandboxes = store.sandboxes
    val scope = rememberCoroutineScope()
    val provider = at.provider
    val label = providerLabel(provider)
    val account = sandboxes.accounts[at]
    // The account's own name: its org, else who the key is, numbered where two answer the same.
    val title = sandboxNames(sandboxes.named)[at.account] ?: label
    val signIns = sandboxes.signIns[at]
    val home = sandboxes.home[at]
    val sizes = sandboxes.sizes[at]
    val bases = sandboxes.bases[at].orEmpty()
    val latest = Releases.cli
    val upkeep = !olderThan(store.release(at.server), UPKEEP_SINCE)
    var error by remember { mutableStateOf<String?>(null) }
    var replacing by remember { mutableStateOf(false) }
    var removing by remember { mutableStateOf(false) }
    var signing by remember { mutableStateOf<String?>(null) }
    var picking by remember { mutableStateOf(false) }
    var scheduling by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(at) { sandboxes.readPage(at) }
    // A build this page did not start (the CLI, an agent, an auto rebuild) is news from the server.
    LaunchedEffect(store.basesRevision[at.server]) { sandboxes.readBases(at) }
    // A build moves on at the provider; an auto rebuild starts unasked, so a page with one set looks now and then.
    val building = bases.any { it.building } || home?.updating == true
    val scheduled = bases.any { it.auto != null }
    LaunchedEffect(building, scheduled) {
        if (!building && !scheduled) return@LaunchedEffect
        while (true) {
            delay(if (building) 2_000 else 30_000)
            sandboxes.readBases(at)
            if (home?.updating == true || building) sandboxes.readHome(at)
        }
    }

    fun act(block: suspend () -> Unit) = scope.launch {
        error = null
        try {
            block()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            error = e.message ?: "Couldn't change it"
        }
    }

    val repos = baseRepos(store.projects.values.flatten().map { it.remote }, bases)
    val baseOf = { repo: String -> bases.firstOrNull { sameRepo(it.repo, repo) } }
    val name = { repo: String -> store.projects.values.flatten().firstOrNull { githubSlug(it.remote)?.let { r -> sameRepo(r, repo) } == true }?.name ?: repoName(repo) }
    val locked = !basesReady(signIns)
    val offerUpdate = { b: BoatBase? -> upkeep && b != null && b.ready && !b.building && drayBehind(b.dray, latest) }
    val behind = bases.filter(offerUpdate)
    val homeBehind = home?.exists == true && !home.updating && drayBehind(home.dray, latest)
    val added = signIns?.added.orEmpty().filter { it in MORE_AGENTS }

    SettingsPage(title, back) {
        RowGroup {
            Box {
                var menu by remember { mutableStateOf(false) }
                Row(
                    Modifier.fillMaxWidth().heightIn(min = 52.dp).padding(start = 16.dp, end = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Icon(Icons.Outlined.Cloud, null, Modifier.size(20.dp), tint = if (account?.error != null) Dray.destructive else Dray.text)
                    Text(listOfNotNull(label.takeIf { it != title }, account?.login?.takeIf { it != title }).joinToString(" · ").ifEmpty { label }, Modifier.weight(1f), style = Dray.Font.body, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    if (sandboxes.servers.size > 1) Text(store.name(at.server), style = Dray.Font.body.copy(color = Dray.secondary), maxLines = 1)
                    IconButton({ menu = true }) { Icon(Icons.Filled.MoreHoriz, "$title options", tint = Dray.secondary) }
                }
                Box(Modifier.align(Alignment.BottomEnd)) {
                    DropdownMenu(menu, { menu = false }, Modifier.widthIn(min = 160.dp), containerColor = Dray.raised) {
                        DropdownMenuItem(text = { Text("Replace key", style = Dray.Font.body) }, onClick = { menu = false; replacing = true })
                        DropdownMenuItem(text = { Text("Remove", style = Dray.Font.body.copy(color = Dray.destructive)) }, onClick = { menu = false; removing = true })
                    }
                }
            }
            if (!sizes?.sizes.isNullOrEmpty()) {
                RowDivider(inset = 48.dp)
                PickMenu("Default size", sizes!!.sizes.firstOrNull { it.id == sizes.picked }?.label.orEmpty(), sizes.sizes.map { it.id to it.label }, sizes.picked,
                    pick = { size -> act { sandboxes.pickSize(at, size) } })
            }
        }
        account?.error?.let { ErrorLine(it) }

        Section("Sign-ins") {
            RowGroup {
                (BASE_AGENTS + added).forEachIndexed { i, agent ->
                    if (i > 0) RowDivider(inset = 48.dp)
                    val signed = signIns?.of(agent)
                    ActionRow({ AgentIcon(agent) }, agentLabel(agent), detail = signedInDetail(signed), onClick = { signing = agent }) {
                        if (signed != null) Icon(Icons.Filled.Check, "Signed in", Modifier.size(20.dp), tint = Dray.add)
                        else SmallPill("Sign in") { signing = agent }
                    }
                }
                val addable = MORE_AGENTS.filter { it !in added }
                if (addable.isNotEmpty()) {
                    RowDivider(inset = 48.dp)
                    Box {
                        var menu by remember { mutableStateOf(false) }
                        ActionRow({ Icon(Icons.Filled.Add, null, Modifier.size(20.dp), tint = Dray.secondary) }, "Add agent", onClick = { menu = true }) {}
                        DropdownMenu(menu, { menu = false }, Modifier.widthIn(min = 200.dp), offset = DpOffset(16.dp, 0.dp), containerColor = Dray.raised) {
                            for (a in addable) DropdownMenuItem(
                                text = { Text(agentLabel(a), style = Dray.Font.body) },
                                leadingIcon = { AgentIcon(a) },
                                onClick = { menu = false; signing = a },
                            )
                        }
                    }
                }
                if (home?.updating == true || homeBehind) {
                    RowDivider(inset = 48.dp)
                    ActionRow({ Icon(Icons.Outlined.Upgrade, null, Modifier.size(20.dp), tint = Dray.accent) }, "Update Dray", detail = latest,
                        onClick = if (home?.updating == true) null else ({ latest?.let { v -> act { sandboxes.updateHomeDray(at, v) } } })) {
                        if (home?.updating == true) Spinner()
                    }
                }
            }
            home?.error?.let { ErrorLine(it) }
        }

        Section("Bases") {
            RowGroup {
                repos.forEachIndexed { i, repo ->
                    if (i > 0) RowDivider(inset = 48.dp)
                    val base = baseOf(repo)
                    BaseRow(
                        name(repo), base, locked = locked, latest = if (offerUpdate(base)) latest else null, upkeep = upkeep,
                        edit = { edit(repo) },
                        watch = { watch(repo) },
                        rebuild = { watch(repo); act { sandboxes.rebuild(at, repo) } },
                        update = { latest?.let { v -> act { sandboxes.updateDray(at, repo, v) } } },
                        schedule = { scheduling = repo },
                    )
                }
                if (repos.isNotEmpty()) RowDivider(inset = 48.dp)
                ActionRow({ GitHubMark(18.dp, if (locked) Dray.dim else Dray.text) }, "Add from GitHub", dim = locked, onClick = if (locked) null else ({ picking = true })) {
                    if (locked) Icon(Icons.Outlined.Lock, "Sign in to GitHub and an agent", Modifier.size(16.dp), tint = Dray.tertiary)
                }
                if (behind.size >= 2) {
                    RowDivider(inset = 48.dp)
                    ActionRow({ Icon(Icons.Outlined.Upgrade, null, Modifier.size(20.dp), tint = Dray.accent) }, "Update all", detail = latest,
                        onClick = { latest?.let { v -> for (b in behind) act { sandboxes.updateDray(at, b.repo, v) }; if (homeBehind) act { sandboxes.updateHomeDray(at, v) } } }) {}
                }
            }
        }
        error?.let { ErrorLine(it) }
    }

    if (replacing) ConnectSheet(at.account, at.server) { replacing = false; scope.launch { sandboxes.readPage(at) } }
    if (removing) DisconnectDialog(title, { removing = false }) {
        removing = false
        act { sandboxes.disconnect(at) }
    }
    signing?.let { agent -> SignInSheet(at, agent) { signing = null; scope.launch { sandboxes.readSignIns(at) } } }
    if (picking) RepoSheet(at, bases, { picking = false }) { repo -> picking = false; edit(repo) }
    scheduling?.let { repo ->
        baseOf(repo)?.let { base ->
            AutoSheet(base, { scheduling = null }) { local -> act { sandboxes.setAuto(at, repo, local?.let { autoToUtc(it) }) } }
        }
    }
    watching?.let { repo ->
        val base = baseOf(repo)
        // A build that finished well lets go, so a later failure of the same base opens nothing unasked.
        var seen by remember(repo) { mutableStateOf(false) }
        LaunchedEffect(base?.building, base?.status) {
            if (base?.building == true) seen = true
            else if (seen && base?.status != "failed") watch(null)
        }
        if (base != null && (base.building || base.status == "failed")) {
            BuildSheet(name(repo), label, base, close = { watch(null) }) {
                act { sandboxes.cancel(at, repo) }
                watch(null)
            }
        }
    }
}

/**
 * A base: its state as an icon and a line, then what can be done with it — Set up before one is
 * built, Rebuild after, the spinner while one runs — and ⋯ for Edit, Update Dray and Auto rebuild.
 */
@Composable
private fun BaseRow(
    name: String, base: BoatBase?, locked: Boolean, latest: String?, upkeep: Boolean,
    edit: () -> Unit, watch: () -> Unit, rebuild: () -> Unit, update: () -> Unit, schedule: () -> Unit,
) {
    val failedApps = base?.failedApps?.size ?: 0
    val auto = base?.auto?.let { autoToLocal(it) }
    val detail = when {
        base == null -> null
        base.building -> if (base.job == "updateDray") "Updating" else "Building"
        base.status == "failed" -> "Failed"
        base.ready && base.builtAt != null -> listOfNotNull(
            "Ready · ${shortDate(base.builtAt)}",
            when (failedApps) { 0 -> null; 1 -> "1 app failed"; else -> "$failedApps apps failed" },
        ).joinToString(" · ")
        else -> null
    }
    val failed = base?.status == "failed"
    Row(
        Modifier.fillMaxWidth().heightIn(min = 60.dp)
            .then(if (failed || base?.building == true) Modifier.clickable(onClick = watch) else Modifier)
            .padding(start = 16.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(Modifier.size(20.dp), contentAlignment = Alignment.Center) {
            when {
                base?.building == true -> Spinner()
                failed -> Icon(Icons.Outlined.ErrorOutline, "Failed", Modifier.size(20.dp), tint = Dray.destructive)
                base?.ready == true -> Icon(Icons.Filled.Check, "Ready", Modifier.size(20.dp), tint = if (failedApps == 0) Dray.add else Dray.urgent)
                else -> Icon(Icons.Outlined.RadioButtonUnchecked, "Not built", Modifier.size(20.dp), tint = Dray.tertiary)
            }
        }
        Column(Modifier.weight(1f).padding(vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(name, style = Dray.Font.body, maxLines = 1, overflow = TextOverflow.Ellipsis)
            // One text that wraps, the schedule's icon inline, so a long state never pushes the schedule off the row.
            if (detail != null || auto != null) Text(
                buildAnnotatedString {
                    detail?.let { append(it) }
                    auto?.let {
                        if (detail != null) append(" · ")
                        appendInlineContent("auto", "Auto rebuild")
                        append(" " + autoLabel(it))
                    }
                },
                style = Dray.Font.footnote.copy(color = if (failed) Dray.destructive else Dray.tertiary),
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                inlineContent = mapOf("auto" to InlineTextContent(Placeholder(12.sp, 12.sp, PlaceholderVerticalAlign.TextCenter)) {
                    Icon(Icons.Outlined.Repeat, "Auto rebuild", Modifier.fillMaxSize(), tint = Dray.tertiary)
                }),
            )
        }
        when {
            base?.building == true -> {}
            base?.ready == true -> {
                if (latest != null) IconButton(update) { Icon(Icons.Outlined.Upgrade, "Update Dray to $latest", Modifier.size(20.dp), tint = Dray.accent) }
                IconButton(rebuild) { Icon(Icons.Filled.Refresh, "Rebuild", Modifier.size(20.dp), tint = Dray.secondary) }
            }
            else -> Box(Modifier.padding(end = 8.dp)) { SmallPill("Set up", enabled = !locked, onClick = edit) }
        }
        if (base?.built == true) {
            Box {
                var menu by remember { mutableStateOf(false) }
                IconButton({ menu = true }) { Icon(Icons.Filled.MoreHoriz, "$name base", tint = Dray.secondary) }
                DropdownMenu(menu, { menu = false }, Modifier.widthIn(min = 180.dp), containerColor = Dray.raised) {
                    DropdownMenuItem(text = { Text("Edit", style = Dray.Font.body) }, onClick = { menu = false; edit() })
                    if (upkeep) DropdownMenuItem(
                        text = { Text("Auto rebuild", style = Dray.Font.body) },
                        trailingIcon = { Text(auto?.let { if (it.every == "daily") "Daily" else "Weekly" } ?: "Off", style = Dray.Font.body.copy(color = Dray.secondary)) },
                        onClick = { menu = false; schedule() },
                    )
                }
            }
        }
    }
}

private fun shortDate(iso: String): String =
    parseDate(iso)?.let { DateFormat.getDateInstance(DateFormat.MEDIUM).format(Date(it)).substringBeforeLast(',') } ?: ""

/**
 * An API key onto a paired server, the one picked or `fixed` for Replace key: as account `account`'s,
 * or with `add` as a new account on that provider, whose id the server picks. Cleared once sent.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ConnectSheet(account: String, fixed: String?, add: Boolean = false, close: () -> Unit) {
    val store = LocalStore.current
    val sandboxes = store.sandboxes
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val provider = providerOf(account)
    val servers = sandboxes.servers.filter {
        if (add) !olderThan(store.release(it), ACCOUNTS_SINCE) else sandboxes.tooOld[KeyAt(it, account)] != true
    }
    var picked by remember { mutableStateOf(fixed ?: servers.firstOrNull()) }
    var picking by remember { mutableStateOf(false) }
    var key by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val focus = remember { FocusRequester() }
    val ready = picked != null && key.isNotBlank() && !busy
    val label = providerLabel(provider)

    fun submit() {
        val server = picked ?: return
        if (!ready) return
        busy = true
        error = null
        scope.launch {
            try {
                if (add) sandboxes.add(server, provider, key.trim()) else sandboxes.connect(KeyAt(server, account), key.trim())
                key = ""
                close()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                error = e.message ?: "Couldn't connect"
                busy = false
            }
        }
    }

    Sheet({ if (!busy) close() }) {
        Text("Connect $label", Modifier.padding(horizontal = 4.dp), style = Dray.Font.headline)
        RowGroup {
            ActionRow({ Icon(Icons.AutoMirrored.Filled.OpenInNew, null, Modifier.size(20.dp), tint = Dray.secondary) }, "Open $label", onClick = {
                PROVIDER_KEYS[provider]?.let { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(it))) }
            }) {}
        }
        RowGroup {
            if (fixed == null && servers.size > 1) {
                Box {
                    SheetField("Server") {
                        Text(picked?.let { store.name(it) }.orEmpty(), Modifier.fillMaxWidth().clickable { picking = true }, style = Dray.Font.body, maxLines = 1)
                    }
                    DropdownMenu(picking, { picking = false }, Modifier.widthIn(min = 200.dp), offset = DpOffset(96.dp, 0.dp), containerColor = Dray.raised) {
                        for (s in servers) DropdownMenuItem(
                            text = { Text(store.name(s), style = Dray.Font.body, maxLines = 1) },
                            trailingIcon = if (s == picked) ({ Icon(Icons.Filled.Check, "Chosen", Modifier.size(20.dp), tint = Dray.text) }) else null,
                            onClick = { picked = s; picking = false },
                        )
                    }
                }
                RowDivider()
            }
            SheetField("Key") {
                if (key.isEmpty()) Text("API key", style = Dray.Font.body.copy(color = Dray.tertiary), maxLines = 1)
                BasicTextField(
                    key, { key = it }, Modifier.fillMaxWidth().focusRequester(focus),
                    enabled = !busy,
                    singleLine = true,
                    textStyle = Dray.Font.body,
                    cursorBrush = SolidColor(Dray.text),
                    // A password keyboard learns nothing, and no password manager offers to keep it.
                    visualTransformation = PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Password, imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = { submit() }),
                )
            }
        }
        error?.let { ErrorLine(it) }
        WideButton(if (busy) "Connecting…" else "Connect", enabled = ready, onClick = ::submit)
    }
}

@Composable
private fun DisconnectDialog(name: String, dismiss: () -> Unit, confirm: () -> Unit) {
    AlertDialog(
        onDismissRequest = dismiss,
        containerColor = Dray.card,
        title = { Text("Disconnect $name?", style = Dray.Font.headline) },
        confirmButton = { TextButton(confirm) { Text("Disconnect", color = Dray.destructive) } },
        dismissButton = { TextButton(dismiss) { Text("Cancel", color = Dray.secondary) } },
    )
}

/**
 * One agent's sign-in on the provider's sign-ins sandbox, the desktop's SignInDialog: each step
 * while the sandbox is made and the agent installed, then its page, its code, and for Claude the
 * code its page gives back.
 */
@Composable
private fun SignInSheet(at: KeyAt, agent: String, close: () -> Unit) {
    val sandboxes = LocalStore.current.sandboxes
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var attempt by remember { mutableIntStateOf(0) }
    var progress by remember { mutableStateOf<SignInProgress?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var code by remember { mutableStateOf("") }
    var tick by remember { mutableIntStateOf(0) }
    var copied by remember { mutableStateOf(false) }

    LaunchedEffect(attempt) {
        progress = null
        error = null
        code = ""
        try {
            progress = sandboxes.signInStart(at, agent)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            error = e.message ?: "The sign-in didn't start"
        }
    }
    val state = progress?.state
    // Each answer arms the next ask; the server asks the sandbox at most every 3s while the reader is at the page.
    // Keyed on `tick` as well: an answer equal to the last one leaves `progress` as it was, which alone would end the polling.
    LaunchedEffect(progress, tick) {
        val p = progress ?: return@LaunchedEffect
        if (p.state == "done" || p.state == "failed") return@LaunchedEffect
        delay(if (p.state == "waiting") 1_500 else 1_000)
        try {
            val next = sandboxes.signInProgress(at)
            if (next?.agent == agent) progress = next else error = "The sign-in ended. Start it again."
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
        }
        tick++
    }
    LaunchedEffect(state) {
        if (state != "done") return@LaunchedEffect
        delay(600)
        close()
    }
    // A code on its way is never walked away from: Claude's answer to it is what the reader waits on.
    val checking = state == "checking"
    fun dismiss() {
        if (checking) return
        if (error == null && state != "done" && state != "failed") scope.launch { runCatching { sandboxes.signInCancel(at) } }
        close()
    }
    fun sendCode() {
        val p = progress ?: return
        if (code.isBlank()) return
        progress = p.copy(state = "checking", step = "Checking code", error = null)
        scope.launch { runCatching { sandboxes.signInCode(at, code.trim()) } }
    }
    val atPage = progress?.url != null && (state == "waiting" || checking)
    val line = progress != null && state != "failed" && !(state == "waiting" && progress?.paste == true)

    Sheet(::dismiss) {
        Row(Modifier.padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            AgentIcon(agent)
            Text("${agentLabel(agent)} on ${providerLabel(at.provider)}", style = Dray.Font.headline)
        }
        if (progress == null && error == null) StepLine("running", "Starting sign-in")
        val p = progress
        if (atPage && p?.url != null) {
            WideButton("Open sign-in page", enabled = !checking, icon = Icons.AutoMirrored.Filled.OpenInNew) {
                context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(p.url)))
            }
            p.code?.let { shown ->
                RowGroup {
                    Row(Modifier.fillMaxWidth().heightIn(min = 52.dp).padding(start = 16.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                        Text(shown, Modifier.weight(1f), style = Dray.Font.headline.copy(textAlign = TextAlign.Center, letterSpacing = Dray.Font.headline.fontSize * 0.1f))
                        IconButton({
                            (context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager).setPrimaryClip(ClipData.newPlainText("Code", shown))
                            copied = true
                        }) { Icon(if (copied) Icons.Filled.Check else Icons.Outlined.ContentCopy, "Copy code", Modifier.size(20.dp), tint = Dray.secondary) }
                    }
                }
            }
            if (p.paste) {
                RowGroup {
                    Row(Modifier.fillMaxWidth().heightIn(min = 52.dp).padding(start = 16.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Box(Modifier.weight(1f)) {
                            if (code.isEmpty()) Text("Code", style = Dray.Font.body.copy(color = Dray.tertiary))
                            BasicTextField(
                                code, { code = it }, Modifier.fillMaxWidth(), enabled = !checking, singleLine = true,
                                textStyle = Dray.Font.body, cursorBrush = SolidColor(Dray.text),
                                visualTransformation = PasswordVisualTransformation(),
                                keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Password, imeAction = ImeAction.Done),
                                keyboardActions = KeyboardActions(onDone = { sendCode() }),
                            )
                        }
                        SmallPill("Done", enabled = !checking && code.isNotBlank(), onClick = ::sendCode)
                    }
                }
            }
        }
        if (line && p != null) StepLine(if (state == "done") "done" else "running", p.step, dim = state == "waiting" || checking)
        if (state == "failed" && p != null) {
            StepLine("failed", p.step)
            p.error?.let { ErrorLine(it) }
        }
        error?.let { ErrorLine(it) }
        if (state == "failed" || error != null) WideButton("Try again") { attempt++ }
    }
}

/** A repo the sign-ins sandbox's GitHub login reaches, to set a base up for: any repo, not only one Dray has a checkout of. */
@Composable
private fun RepoSheet(at: KeyAt, bases: List<BoatBase>, close: () -> Unit, pick: (String) -> Unit) {
    val sandboxes = LocalStore.current.sandboxes
    var repos by remember { mutableStateOf<List<GithubRepo>?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var query by remember { mutableStateOf("") }
    LaunchedEffect(at) {
        try {
            repos = sandboxes.githubRepos(at)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            error = e.message ?: "Couldn't read GitHub"
        }
    }
    val wanted = query.trim().lowercase()
    val shown = repos.orEmpty().filter { wanted.isEmpty() || it.slug.lowercase().contains(wanted) }
    Sheet(close) {
        Row(Modifier.padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            GitHubMark(18.dp, Dray.text)
            Text("Base from GitHub", style = Dray.Font.headline)
        }
        RowGroup {
            Row(Modifier.fillMaxWidth().height(48.dp).padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Icon(Icons.Outlined.Search, null, Modifier.size(20.dp), tint = Dray.tertiary)
                Box(Modifier.weight(1f)) {
                    if (query.isEmpty()) Text("Search repos", style = Dray.Font.body.copy(color = Dray.tertiary))
                    BasicTextField(query, { query = it }, Modifier.fillMaxWidth(), singleLine = true, textStyle = Dray.Font.body, cursorBrush = SolidColor(Dray.text))
                }
            }
        }
        if (repos == null && error == null) StepLine("running", "Reading GitHub repos", dim = true)
        error?.let { ErrorLine(it) }
        repos?.let {
            RowGroup {
                if (shown.isEmpty()) ActionRow(null, "No repos", dim = true) {}
                Column(Modifier.heightIn(max = 384.dp).verticalScroll(rememberScrollState())) {
                    shown.forEachIndexed { i, repo ->
                        if (i > 0) RowDivider()
                        val hasBase = bases.any { b -> sameRepo(b.repo, repo.slug) && b.ready }
                        Row(
                            Modifier.fillMaxWidth().heightIn(min = 60.dp).clickable { pick(repo.slug) }.padding(horizontal = 16.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            Column(Modifier.weight(1f).padding(vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                Text(repoName(repo.slug), style = Dray.Font.body, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                Text(repo.slug.substringBefore('/'), style = Dray.Font.footnote.copy(color = Dray.tertiary), maxLines = 1)
                            }
                            if (hasBase) Icon(Icons.Filled.Check, "Has a base", Modifier.size(20.dp), tint = Dray.add)
                        }
                    }
                }
            }
        }
    }
}

/** A base building, step by step, the desktop's BuildDialog: Cancel, or leave it running. */
@Composable
private fun BuildSheet(name: String, provider: String, base: BoatBase, close: () -> Unit, cancel: () -> Unit) {
    val failed = base.status == "failed"
    Sheet(close) {
        Row(Modifier.padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("$name base", Modifier.weight(1f), style = Dray.Font.headline, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(provider, style = Dray.Font.footnote.copy(color = Dray.secondary))
        }
        RowGroup {
            base.steps.forEachIndexed { i, step ->
                if (i > 0) RowDivider(inset = 48.dp)
                Row(Modifier.fillMaxWidth().heightIn(min = 44.dp).padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    StepMark(step.state)
                    Text(step.name, style = Dray.Font.subhead.copy(color = if (step.state == "waiting") Dray.tertiary else Dray.text), maxLines = 1)
                    step.detail?.let { Text(it, Modifier.weight(1f), style = Dray.Font.footnote.copy(color = Dray.tertiary, textAlign = TextAlign.End), maxLines = 1, overflow = TextOverflow.Ellipsis) }
                }
            }
        }
        if (failed) base.error?.let { ErrorLine(it) }
        if (failed) WideButton("Close", onClick = close)
        else Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            WideButton("Cancel", Modifier.weight(1f), filled = false, onClick = cancel)
            WideButton("Run in background", Modifier.weight(1f), onClick = close)
        }
    }
}

/** Auto rebuild, the desktop's submenu: Off, Daily or Weekly, then the day and the hour, in the reader's own zone. */
@Composable
private fun AutoSheet(base: BoatBase, close: () -> Unit, set: (AutoRebuild?) -> Unit) {
    var auto by remember { mutableStateOf(base.auto?.let { autoToLocal(it) }) }
    fun change(next: AutoRebuild?) { auto = next; set(next) }
    Sheet(close) {
        Text("Auto rebuild", Modifier.padding(horizontal = 4.dp), style = Dray.Font.headline)
        ChipRow {
            for ((value, text) in listOf(null to "Off", "daily" to "Daily", "weekly" to "Weekly")) item(text) {
                PickChip(text, auto?.every == value) { change(value?.let { (auto ?: AUTO_START).copy(every = it) }) }
            }
        }
        auto?.let { a ->
            RowGroup {
                if (a.every == "weekly") {
                    PickMenu("Day", WEEKDAYS[a.day], WEEKDAYS.mapIndexed { i, d -> i to d }, a.day, pick = { change(a.copy(day = it)) })
                    PickDivider()
                }
                PickMenu("At", clockTime(a.minute), (0 until 24).map { it * 60 to clockTime(it * 60) }, a.minute, pick = { change(a.copy(minute = it)) })
            }
        }
    }
}

// Pieces shared with the base page.

/** A sheet's frame: its content 16dp apart, above the keyboard. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun Sheet(close: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    ModalBottomSheet(close, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true), containerColor = Dray.card) {
        Column(
            Modifier.padding(horizontal = 16.dp).padding(bottom = 16.dp).navigationBarsPadding().imePadding(),
            verticalArrangement = Arrangement.spacedBy(16.dp),
            content = content,
        )
    }
}

/** A grey label over its group, 8dp apart. */
@Composable
internal fun Section(label: String, action: (@Composable RowScope.() -> Unit)? = null, content: @Composable () -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(Modifier.fillMaxWidth().heightIn(min = 20.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.weight(1f)) { GroupLabel(label) }
            action?.invoke(this)
        }
        content()
    }
}

/** A 52dp row: an icon in a 20dp lane, its label and a grey detail, then what it holds. */
@Composable
internal fun ActionRow(
    icon: (@Composable () -> Unit)?, label: String, detail: String? = null, dim: Boolean = false,
    onClick: (() -> Unit)? = null, trailing: @Composable RowScope.() -> Unit,
) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 52.dp).then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
            .padding(start = 16.dp, end = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        icon?.let { Box(Modifier.width(20.dp), contentAlignment = Alignment.Center) { it() } }
        Column(Modifier.weight(1f).padding(vertical = 8.dp)) {
            Text(label, style = Dray.Font.body.copy(color = if (dim) Dray.tertiary else Dray.text), maxLines = 1, overflow = TextOverflow.Ellipsis)
            detail?.let { Text(it, style = Dray.Font.footnote.copy(color = Dray.tertiary), maxLines = 1, overflow = TextOverflow.Ellipsis) }
        }
        trailing()
    }
}

/** An agent's mark, or GitHub's. */
@Composable
internal fun AgentIcon(agent: String, size: Dp = 18.dp) {
    val harness = agentHarness(agent)
    if (harness == null) GitHubMark(size, Dray.text) else AgentMark(harness, size, Dray.text)
}

/** A small filled capsule: a row's one action. */
@Composable
internal fun SmallPill(label: String, enabled: Boolean = true, onClick: () -> Unit) {
    Text(
        label,
        Modifier.alpha(if (enabled) 1f else 0.45f).height(32.dp).clip(CircleShape).background(Dray.primary)
            .clickable(enabled = enabled, onClick = onClick).padding(horizontal = 12.dp, vertical = 6.dp),
        style = Dray.Font.subhead.copy(color = Dray.onPrimary),
        maxLines = 1,
    )
}

/** A sheet's or page's full-width button: filled for the main action, outlined beside it. */
@Composable
internal fun WideButton(label: String, modifier: Modifier = Modifier, enabled: Boolean = true, filled: Boolean = true, icon: ImageVector? = null, onClick: () -> Unit) {
    Row(
        modifier.fillMaxWidth().alpha(if (enabled) 1f else 0.45f).height(48.dp).clip(CircleShape)
            .then(if (filled) Modifier.background(Dray.primary) else Modifier.border(1.dp, Dray.border, CircleShape))
            .clickable(enabled = enabled, onClick = onClick).padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.Center,
    ) {
        val color = if (filled) Dray.onPrimary else Dray.text
        Text(label, style = Dray.Font.pill.copy(color = color), maxLines = 1)
        icon?.let {
            Box(Modifier.width(8.dp))
            Icon(it, null, Modifier.size(16.dp), tint = color)
        }
    }
}

@Composable
internal fun Spinner(size: Dp = 16.dp, color: Color = Dray.secondary) =
    CircularProgressIndicator(Modifier.size(size), color = color, strokeWidth = 2.dp)

@Composable
internal fun ErrorLine(text: String) =
    Text(sentence(text), Modifier.padding(horizontal = 12.dp), style = Dray.Font.subhead.copy(color = Dray.destructive))

/** A step's state as its mark: done, running, failed or waiting. */
@Composable
internal fun StepMark(state: String) {
    Box(Modifier.size(16.dp), contentAlignment = Alignment.Center) {
        when (state) {
            "done" -> Icon(Icons.Filled.Check, "Done", Modifier.size(16.dp), tint = Dray.add)
            "running" -> Spinner()
            "failed" -> Box(Modifier.size(12.dp).clip(CircleShape).background(Dray.destructive))
            else -> Icon(Icons.Outlined.RadioButtonUnchecked, null, Modifier.size(16.dp), tint = Dray.dim)
        }
    }
}

@Composable
internal fun StepLine(state: String, label: String, dim: Boolean = false) {
    Row(Modifier.padding(horizontal = 4.dp).heightIn(min = 32.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        StepMark(state)
        Text(label, style = Dray.Font.subhead.copy(color = if (dim) Dray.secondary else Dray.text))
    }
}

/** The divider a [RowGroup] draws under the sheet's own pieces. */
@Composable
internal fun SheetDivider() = HorizontalDivider(color = Dray.hairline)
