package com.yogesh.dray.ui

import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Key
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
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
import com.yogesh.dray.model.AgentAvailability
import com.yogesh.dray.wire.get
import com.yogesh.dray.wire.jsonOf
import com.yogesh.dray.wire.str
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** Added agents the reader already acted on, by `server:harness`: the desktop's `acpHandled`, held for the run. */
private val handled = mutableStateListOf<String>()

/** A send to `harness` failed: its card may come back, even after the reader acted on it once. */
fun acpSignInAgain(server: String, harness: String) {
    handled.remove("$server:$harness")
}

/** The added agent `harness` on `server` while it says it needs signing in and nobody has acted on it yet. */
fun acpSignInDue(server: String?, harness: String, agents: List<AgentAvailability>): AgentAvailability? {
    if (server == null || !harness.startsWith("acp:") || "$server:$harness" in handled) return null
    return agents.firstOrNull { it.harness == harness && it.acp?.signedOut == true }
}

/**
 * An added agent that needs signing in, and its own way in, run on its machine: the desktop's
 * AcpSignInNotice. An agent method signs in at once; a terminal one answers the line to run on
 * that machine, since the phone has no terminal there. Never blocks a send: the next send is the check.
 */
@Composable
fun AcpSignInCard(server: String, agent: AgentAvailability, modifier: Modifier = Modifier, done: () -> Unit = {}) {
    val store = LocalStore.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val methods = agent.acp?.signIn.orEmpty()
    val method = methods.firstOrNull { it.kind == "terminal" } ?: methods.firstOrNull()
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var command by remember { mutableStateOf<String?>(null) }
    val key = "$server:${agent.harness}"
    val finish = { handled.add(key); done() }

    Column(
        modifier.fillMaxWidth().clip(RoundedCornerShape(Dray.Radius.lg)).border(1.dp, Dray.hairline, RoundedCornerShape(Dray.Radius.lg))
            .padding(start = Dray.Space.m, end = Dray.Space.s, top = Dray.Space.s, bottom = Dray.Space.s),
        verticalArrangement = Arrangement.spacedBy(Dray.Space.xs),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Dray.Space.s)) {
            Icon(Icons.Outlined.Key, null, Modifier.size(16.dp), tint = Dray.secondary)
            Text("${agent.label} isn't signed in", Modifier.weight(1f), style = Dray.Font.footnote, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Row(
                Modifier.height(32.dp).clip(CircleShape).background(Dray.raised).clickable(enabled = !busy) {
                    if (method == null) return@clickable finish()
                    scope.launch {
                        busy = true
                        error = null
                        try {
                            val reply = store.call(
                                server, "acp_agent_sign_in",
                                jsonOf("id" to agent.harness.removePrefix("acp:"), "method" to method.id, "row" to null, "home" to false, "n" to null),
                                timeoutMs = 120_000,
                            )
                            reply["command"].str?.let { command = it } ?: finish()
                        } catch (e: CancellationException) {
                            throw e
                        } catch (e: Exception) {
                            error = e.message ?: "The sign-in didn't start."
                        } finally {
                            busy = false
                        }
                    }
                }.padding(horizontal = Dray.Space.m),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Dray.Space.xs),
            ) {
                if (busy) CircularProgressIndicator(Modifier.size(12.dp), color = Dray.text, strokeWidth = 2.dp)
                Text(if (method == null) "Dismiss" else "Sign in", style = Dray.Font.footnoteStrong)
            }
        }
        error?.let { Text(sentence(it), Modifier.padding(start = 24.dp), style = Dray.Font.footnote.copy(color = Dray.destructive)) }
    }

    command?.let { line ->
        AlertDialog(
            { command = null; finish() },
            confirmButton = {
                TextButton({ context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("command", line)) }) {
                    Text("Copy", style = Dray.Font.pill)
                }
            },
            dismissButton = { TextButton({ command = null; finish() }) { Text("Done", style = Dray.Font.pill.copy(color = Dray.secondary)) } },
            title = { Text("Run on ${store.name(server)}", style = Dray.Font.headline) },
            text = { Text(line, Modifier.heightIn(max = 320.dp).verticalScroll(rememberScrollState()), style = Dray.Font.body.copy(color = Dray.secondary)) },
            containerColor = Dray.raised,
        )
    }
}
