package com.yogesh.dray.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.outlined.Cloud
import androidx.compose.material.icons.outlined.CloudOff
import androidx.compose.material.icons.outlined.ErrorOutline
import androidx.compose.material.icons.outlined.RadioButtonUnchecked
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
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
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.unit.dp
import com.yogesh.dray.model.BoatBase
import com.yogesh.dray.model.PROVIDERS
import com.yogesh.dray.model.providerLabel
import com.yogesh.dray.store.KeyAt
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

// SandboxesSettings.tsx, cut to the phone: each provider on or off, and each connected one's bases
// with their state and Rebuild. Setting a base up stays on the desktop.

/** Settings › Sandboxes. */
@Composable
fun SandboxesSettings(back: () -> Unit) {
    val store = LocalStore.current
    val sandboxes = store.sandboxes
    val scope = rememberCoroutineScope()
    var connecting by remember { mutableStateOf<String?>(null) }
    var disconnecting by remember { mutableStateOf<KeyAt?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    val servers = sandboxes.servers
    val revisions = servers.sumOf { store.basesRevision[it] ?: 0 }

    LaunchedEffect(servers) { sandboxes.readAll() }
    // Any client's build, or an auto rebuild, moves the bases.
    LaunchedEffect(revisions) {
        if (revisions > 0) for (p in sandboxes.connected) sandboxes.keyServer(p)?.let { sandboxes.readBases(KeyAt(it, p)) }
    }
    // A build moves on at the provider; its row follows it.
    val building = sandboxes.bases.values.any { list -> list.any { it.status == "building" } }
    LaunchedEffect(building) {
        while (building) {
            delay(3_000)
            for (p in sandboxes.connected) sandboxes.keyServer(p)?.let { sandboxes.readBases(KeyAt(it, p)) }
        }
    }

    fun act(block: suspend () -> Unit) = scope.launch {
        error = null
        runCatching { block() }.onFailure { error = it.message ?: "Couldn't change it" }
    }

    SettingsPage("Sandboxes", back) {
        RowGroup {
            PROVIDERS.forEachIndexed { i, p ->
                if (i > 0) RowDivider(inset = 48.dp)
                val key = sandboxes.keyServer(p)
                val at = key?.let { KeyAt(it, p) }
                val account = at?.let { sandboxes.accounts[it] }
                val old = servers.isNotEmpty() && servers.all { sandboxes.tooOld[KeyAt(it, p)] == true }
                ProviderRow(
                    p,
                    on = key != null,
                    failing = account?.error != null,
                    where = key?.takeIf { servers.size > 1 }?.let { store.name(it) },
                    enabled = servers.isNotEmpty() && !old,
                ) { on -> if (on) connecting = p else disconnecting = at }
            }
        }
        error?.let { Text(sentence(it), Modifier.padding(horizontal = 12.dp), style = Dray.Font.subhead.copy(color = Dray.destructive)) }
        for (p in sandboxes.connected) {
            val at = KeyAt(sandboxes.keyServer(p) ?: continue, p)
            val bases = sandboxes.bases[at].orEmpty().sortedBy { it.repo.substringAfter('/').lowercase() }
            if (bases.isEmpty()) continue
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                GroupLabel(if (sandboxes.connected.size > 1) "${providerLabel(p)} bases" else "Bases")
                RowGroup {
                    bases.forEachIndexed { i, b ->
                        if (i > 0) RowDivider(inset = 48.dp)
                        BaseRow(b) { act { sandboxes.rebuild(at, b.repo) } }
                    }
                }
            }
        }
    }

    connecting?.let { p -> ConnectSheet(p) { connecting = null } }
    disconnecting?.let { at ->
        AlertDialog(
            onDismissRequest = { disconnecting = null },
            containerColor = Dray.card,
            title = { Text("Disconnect ${providerLabel(at.provider)}?", style = Dray.Font.headline) },
            confirmButton = {
                TextButton({
                    disconnecting = null
                    act { sandboxes.disconnect(at) }
                }) { Text("Disconnect", color = Dray.destructive) }
            },
            dismissButton = { TextButton({ disconnecting = null }) { Text("Cancel", color = Dray.secondary) } },
        )
    }
}

/** A provider: its mark, lit while a key is held and red where the key stopped working, and its switch. */
@Composable
private fun ProviderRow(provider: String, on: Boolean, failing: Boolean, where: String?, enabled: Boolean, set: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 52.dp).alpha(if (enabled || on) 1f else 0.45f).padding(start = 16.dp, end = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Icon(
            if (on) Icons.Outlined.Cloud else Icons.Outlined.CloudOff, null, Modifier.size(20.dp),
            tint = when { failing -> Dray.destructive; on -> Dray.text; else -> Dray.tertiary },
        )
        Text(providerLabel(provider), Modifier.weight(1f), style = Dray.Font.body, maxLines = 1)
        where?.let { Text(it, Modifier.widthIn(max = 140.dp), style = Dray.Font.body.copy(color = Dray.secondary), maxLines = 1, overflow = TextOverflow.Ellipsis) }
        PickSwitch(on, enabled = enabled || on, set = set)
    }
}

/** A base: its state as an icon, its repo, and Rebuild once it has a setup to build from. */
@Composable
private fun BaseRow(base: BoatBase, rebuild: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 52.dp).padding(start = 16.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(Modifier.size(20.dp), contentAlignment = Alignment.Center) {
            when (base.status) {
                "building" -> CircularProgressIndicator(Modifier.size(16.dp), color = Dray.secondary, strokeWidth = 2.dp)
                "ready" -> Icon(Icons.Filled.Check, "Ready", Modifier.size(20.dp), tint = if (base.failedApps.isEmpty()) Dray.text else Dray.urgent)
                "failed" -> Icon(Icons.Outlined.ErrorOutline, "Failed", Modifier.size(20.dp), tint = Dray.destructive)
                else -> Icon(Icons.Outlined.RadioButtonUnchecked, "Not built", Modifier.size(20.dp), tint = Dray.tertiary)
            }
        }
        Text(base.repo.substringAfter('/'), Modifier.weight(1f), style = Dray.Font.body, maxLines = 1, overflow = TextOverflow.Ellipsis)
        IconButton(rebuild, enabled = base.rebuildable) {
            Icon(Icons.Filled.Refresh, "Rebuild", Modifier.size(20.dp), tint = if (base.rebuildable) Dray.secondary else Dray.dim)
        }
    }
}

/** The provider's API key, onto a paired server: the one picked where there are several. Cleared once sent. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ConnectSheet(provider: String, close: () -> Unit) {
    val store = LocalStore.current
    val sandboxes = store.sandboxes
    val scope = rememberCoroutineScope()
    val servers = sandboxes.servers.filter { sandboxes.tooOld[KeyAt(it, provider)] != true }
    var picked by remember { mutableStateOf(servers.firstOrNull()) }
    var picking by remember { mutableStateOf(false) }
    var key by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
    val ready = picked != null && key.isNotBlank() && !busy

    fun submit() {
        val server = picked ?: return
        if (!ready) return
        busy = true
        error = null
        scope.launch {
            try {
                sandboxes.connect(KeyAt(server, provider), key.trim())
                key = ""
                close()
            } catch (e: Exception) {
                error = e.message ?: "Couldn't connect"
                busy = false
            }
        }
    }

    ModalBottomSheet({ if (!busy) close() }, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true), containerColor = Dray.card) {
        Column(Modifier.padding(horizontal = 16.dp).padding(bottom = 16.dp).navigationBarsPadding().imePadding(), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Text("Connect ${providerLabel(provider)}", Modifier.padding(horizontal = 4.dp), style = Dray.Font.headline)
            RowGroup {
                if (servers.size > 1) {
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
            error?.let { Text(sentence(it), Modifier.padding(horizontal = 4.dp), style = Dray.Font.footnote.copy(color = Dray.destructive)) }
            Text(
                if (busy) "Connecting…" else "Connect",
                Modifier.fillMaxWidth().height(48.dp).clip(CircleShape).background(Dray.primary).alpha(if (ready) 1f else 0.45f)
                    .clickable(enabled = ready, onClick = ::submit).padding(vertical = 12.dp),
                style = Dray.Font.headline.copy(color = Dray.onPrimary, textAlign = TextAlign.Center),
            )
        }
    }
}
