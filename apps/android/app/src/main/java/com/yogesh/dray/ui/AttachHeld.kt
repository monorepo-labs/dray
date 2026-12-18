package com.yogesh.dray.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.yogesh.dray.store.NewTask
import com.yogesh.dray.store.RepoAccess
import com.yogesh.dray.wire.bool
import com.yogesh.dray.wire.get
import com.yogesh.dray.wire.jsonOf
import com.yogesh.dray.wire.str
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/**
 * Why Start is held on a machine whose GitHub can't reach the picked project, and the way to fix
 * it there: Sign in to GitHub, or Install GitHub CLI where it has none. The desktop's AttachLine.
 */
@Composable
fun AttachHeld(task: NewTask, modifier: Modifier = Modifier) {
    val store = LocalStore.current
    val scope = rememberCoroutineScope()
    val attach = task.attach
    var signingIn by remember { mutableStateOf(false) }
    var installing by remember { mutableStateOf(false) }
    var failed by remember(attach) { mutableStateOf(false) }
    LaunchedEffect(attach) { attach?.let { task.checkAccess(it.server, it.slug) } }
    if (attach == null || !task.attachBlocked) return
    val access = task.attachAccess
    val machine = store.name(attach.server)
    val noCli = access == RepoAccess.NoCli
    val line = when {
        failed -> "Couldn't install GitHub CLI on $machine"
        noCli -> "$machine has no GitHub CLI"
        access == RepoAccess.NotAuthenticated -> "GitHub isn't signed in on $machine"
        else -> "$machine's GitHub can't reach ${attach.slug}"
    }
    Row(modifier, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Dray.Space.s)) {
        Text(line, Modifier.weight(1f, fill = false), style = Dray.Font.footnote.copy(color = Dray.secondary), maxLines = 1, overflow = TextOverflow.Ellipsis)
        Row(
            Modifier.clip(RoundedCornerShape(Dray.Radius.sm)).clickable(enabled = !installing) {
                if (!noCli) { signingIn = true; return@clickable }
                scope.launch {
                    installing = true
                    failed = false
                    try {
                        failed = store.call(attach.server, "install_gh", timeoutMs = 15 * 60_000).bool != true
                    } catch (e: CancellationException) {
                        throw e
                    } catch (_: Exception) {
                        failed = true
                    } finally {
                        installing = false
                        task.checkAccess(attach.server, attach.slug, force = true)
                    }
                }
            }.padding(Dray.Space.xs),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Dray.Space.xs),
        ) {
            if (installing) CircularProgressIndicator(Modifier.size(12.dp), color = Dray.text, strokeWidth = 2.dp)
            Text(if (!noCli) "Sign in to GitHub" else if (installing) "Installing…" else "Install GitHub CLI", style = Dray.Font.footnoteStrong, maxLines = 1)
        }
    }
    if (signingIn) GitHubSignIn(attach.server) {
        signingIn = false
        scope.launch { task.checkAccess(attach.server, attach.slug, force = true) }
    }
}

/**
 * `gh`'s own device sign-in, run on `server`: its code, and GitHub's page to type it at. Closes
 * itself once `gh` says it is done; closed early, the sign-in there is cancelled.
 */
@Composable
fun GitHubSignIn(server: String, close: () -> Unit) {
    val store = LocalStore.current
    val context = LocalContext.current
    var url by remember { mutableStateOf<String?>(null) }
    var code by remember { mutableStateOf<String?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var done by remember { mutableStateOf(false) }
    LaunchedEffect(server) {
        try {
            val start = store.call(server, "agent_login_start", jsonOf("agent" to "gh"))
            url = start["url"].str
            code = start["code"].str
            // Each wait answers within about 20s: true once gh has signed in.
            while (store.call(server, "agent_login_wait", timeoutMs = 60_000).bool != true) Unit
            done = true
            close()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            error = e.message ?: "The sign-in stopped."
        }
    }
    // A sign-in left open keeps gh waiting on that machine.
    DisposableEffect(server) { onDispose { if (!done) store.scope.launch { runCatching { store.call(server, "agent_login_cancel") } } } }
    AlertDialog(
        close,
        confirmButton = {
            url?.let { link ->
                TextButton({
                    code?.let { context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("code", it)) }
                    runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(link))) }
                }) { Text(if (code != null) "Copy code and open GitHub" else "Open GitHub", style = Dray.Font.pill) }
            }
        },
        dismissButton = { TextButton(close) { Text("Cancel", style = Dray.Font.pill.copy(color = Dray.secondary)) } },
        title = { Text("Sign in to GitHub on ${store.name(server)}", style = Dray.Font.headline) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(Dray.Space.m)) {
                when {
                    error != null -> Text(sentence(error!!), style = Dray.Font.body.copy(color = Dray.destructive))
                    code != null -> Text(code!!, style = Dray.Font.title.copy(fontSize = 28.sp, lineHeight = 36.sp, letterSpacing = 2.sp))
                    url == null -> CircularProgressIndicator(Modifier.size(20.dp), color = Dray.secondary, strokeWidth = 2.dp)
                }
            }
        },
        containerColor = Dray.raised,
    )
}
