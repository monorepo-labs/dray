package com.yogesh.dray.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.outlined.AutoAwesome
import androidx.compose.material.icons.outlined.ContentPaste
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Visibility
import androidx.compose.material.icons.outlined.VisibilityOff
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.yogesh.dray.model.BaseApp
import com.yogesh.dray.model.BoatBase
import com.yogesh.dray.model.EnvEdit
import com.yogesh.dray.model.SetupEdit
import com.yogesh.dray.model.baseFixPrompt
import com.yogesh.dray.model.githubSlug
import com.yogesh.dray.model.parseDotenv
import com.yogesh.dray.model.providerLabel
import com.yogesh.dray.model.repoName
import com.yogesh.dray.model.sameRepo
import com.yogesh.dray.model.withDetected
import com.yogesh.dray.store.KeyAt
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/**
 * A base's setup, the desktop's BasePage: its env, the runtime and install it starts from, and the
 * apps it builds. Save keeps it; Build base saves then builds, and hands back to the provider's page.
 */
@Composable
fun SandboxBasePage(at: KeyAt, repo: String, back: () -> Unit, building: () -> Unit) {
    val store = LocalStore.current
    val sandboxes = store.sandboxes
    val task = LocalNewTask.current
    val open = LocalOpenSession.current
    val scope = rememberCoroutineScope()
    // Undefined until read: nothing can be saved over a setup not seen yet.
    var base by remember { mutableStateOf<BoatBase?>(null) }
    var read by remember { mutableStateOf(false) }
    var setup by remember { mutableStateOf(SetupEdit()) }
    var detected by remember { mutableStateOf(setOf<String>()) }
    var touched by remember { mutableStateOf(false) }
    var revealed by remember { mutableStateOf<Map<String, String>?>(null) }
    var shown by remember { mutableStateOf(setOf<String>()) }
    var openApps by remember { mutableStateOf(setOf<String>()) }
    var current by remember { mutableStateOf(false) }
    var pasting by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var fixing by remember { mutableStateOf<String?>(null) }
    var error by remember { mutableStateOf<String?>(null) }

    val checkout = store.projects[at.server].orEmpty().firstOrNull { githubSlug(it.remote)?.let { r -> sameRepo(r, repo) } == true }
    val name = checkout?.name ?: repoName(repo)

    LaunchedEffect(at, repo) {
        try {
            sandboxes.readBases(at)
            val found = sandboxes.bases[at].orEmpty().firstOrNull { sameRepo(it.repo, repo) }
            base = found
            if (found?.ready == true) current = true
            fun apply(detect: com.yogesh.dray.model.DetectedSetup?) {
                if (touched) return
                val (next, marks) = withDetected(found?.setup, detect)
                setup = next
                detected = marks
                openApps = next.apps.filter { it.enabled }.take(1).map { it.path }.toSet()
            }
            apply(null)
            read = true
            runCatching { sandboxes.detect(at, repo) }.getOrNull()?.let(::apply)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            error = e.message ?: "Couldn't read the base"
        }
    }

    fun edit(undetect: String? = null, change: (SetupEdit) -> SetupEdit) {
        touched = true
        setup = change(setup)
        if (undetect != null) detected = detected - undetect
    }
    fun addEnv(vars: List<EnvEdit>) = edit { s ->
        val env = s.env.toMutableList()
        for (v in vars) {
            val i = env.indexOfFirst { it.name == v.name }
            if (i >= 0) env[i] = v else env += v
        }
        s.copy(env = env)
    }
    fun reveal(key: String) = scope.launch {
        if (revealed == null) revealed = runCatching { sandboxes.reveal(at, repo) }.getOrDefault(emptyMap())
        shown = if (key in shown) shown - key else shown + key
    }
    fun run(work: suspend () -> Unit, after: () -> Unit) {
        busy = true
        error = null
        scope.launch {
            try {
                work()
                after()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                error = e.message ?: "Couldn't save"
            } finally {
                busy = false
            }
        }
    }
    // The task runs on the server holding the key, so its `dray sandbox` needs no machine named.
    fun fix(app: BaseApp, failure: String) {
        fixing = app.path
        error = null
        scope.launch {
            try {
                val cwd = sandboxes.checkout(at.server, repo)
                val key = task.startWith(at.server, cwd, baseFixPrompt(repo, app, failure, null))
                open?.invoke(key)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                error = e.message ?: "Couldn't start the fix"
            } finally {
                fixing = null
            }
        }
    }
    val hasBase = base?.ready == true

    SettingsPage(name, back) {
        Column(Modifier.padding(horizontal = 12.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text(listOf(repo, setup.branch.trim(), providerLabel(at.provider)).filter { it.isNotEmpty() }.joinToString(" · "),
                style = Dray.Font.subhead.copy(color = Dray.secondary), maxLines = 2, overflow = TextOverflow.Ellipsis)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                WideButton("Save", Modifier.weight(1f), enabled = !busy && read, filled = false) { run({ sandboxes.saveSetup(at, repo, setup) }, back) }
                WideButton("Build base", Modifier.weight(1f), enabled = !busy && read) {
                    run({
                        sandboxes.saveSetup(at, repo, setup)
                        sandboxes.build(at, repo, current)
                    }, building)
                }
            }
        }
        error?.let { ErrorLine(it) }

        Section("Environment", action = {
            HeaderButton(Icons.Outlined.ContentPaste, "Paste .env") { pasting = true }
            HeaderButton(Icons.Filled.Add, "Add") { addEnv(listOf(EnvEdit("", ""))) }
        }) {
            RowGroup {
                if (setup.env.isEmpty()) ActionRow(null, "None", dim = true) {}
                setup.env.forEachIndexed { i, v ->
                    if (i > 0) RowDivider()
                    EnvRow(
                        v,
                        visible = v.value == null && v.name in shown,
                        revealed = revealed?.get(v.name).orEmpty(),
                        change = { next -> edit { s -> s.copy(env = s.env.mapIndexed { j, e -> if (j == i) next else e }) } },
                        reveal = { reveal(v.name) },
                        remove = { edit { s -> s.copy(env = s.env.filterIndexed { j, _ -> j != i }) } },
                    )
                }
            }
        }

        Section("Setup") {
            RowGroup {
                if (hasBase) PickMenu("Base", if (current) "Current" else "New", listOf(false to "New", true to "Current"), current, pick = { current = it })
                else PickRow("Base") { Text("New", style = Dray.Font.body.copy(color = Dray.tertiary)) }
                RowDivider()
                Field("Runtime", setup.runtime, "runtime" in detected) { edit("runtime") { s -> s.copy(runtime = it) } }
                RowDivider()
                Field("Install", setup.install, "install" in detected) { edit("install") { s -> s.copy(install = it) } }
            }
        }

        Section("Apps", action = {
            HeaderButton(Icons.Filled.Add, "Add") {
                val path = "app-${setup.apps.size + 1}"
                edit { s -> s.copy(apps = s.apps + BaseApp("", path, true, "", "")) }
                openApps = openApps + path
            }
        }) {
            RowGroup {
                if (setup.apps.isEmpty()) ActionRow(null, "None", dim = true) {}
                setup.apps.forEachIndexed { i, app ->
                    if (i > 0) RowDivider()
                    val failed = base?.failedApps?.firstOrNull { it.path == app.path }?.error
                    key(app.path) { AppRow(
                        app,
                        open = app.path in openApps,
                        detected = detected,
                        failed = failed,
                        fixing = fixing == app.path,
                        fix = if (failed != null) ({ fix(app, failed) }) else null,
                        toggle = { openApps = if (app.path in openApps) openApps - app.path else openApps + app.path },
                    ) { undetect, change -> edit(undetect) { s -> s.copy(apps = s.apps.map { if (it.path == app.path) change(it) else it }) } } }
                }
            }
        }
    }

    if (pasting) PasteEnvSheet({ pasting = false }) { vars -> addEnv(vars); pasting = false }
}

/** A grey header's small action: an icon and its label. */
@Composable
private fun HeaderButton(icon: androidx.compose.ui.graphics.vector.ImageVector, label: String, onClick: () -> Unit) {
    Row(
        Modifier.clip(RoundedCornerShape(Dray.Radius.sm)).clickable(onClick = onClick).padding(horizontal = 8.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Icon(icon, null, Modifier.size(16.dp), tint = Dray.secondary)
        Text(label, style = Dray.Font.footnoteStrong.copy(color = Dray.secondary))
    }
}

/** A labelled one-line field, marked where the checkout filled it. */
@Composable
private fun Field(label: String, value: String, detected: Boolean, change: (String) -> Unit) {
    Row(Modifier.fillMaxWidth().heightIn(min = 52.dp).padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(label, Modifier.width(64.dp), style = Dray.Font.body.copy(color = Dray.secondary), maxLines = 1)
        Input(value, change, Modifier.weight(1f))
        if (detected) Icon(Icons.Outlined.AutoAwesome, "Detected", Modifier.size(16.dp), tint = Dray.accent)
    }
}

@Composable
private fun Input(value: String, change: (String) -> Unit, modifier: Modifier, hint: String? = null, hidden: Boolean = false, words: Boolean = false) {
    Box(modifier.padding(vertical = 12.dp)) {
        if (value.isEmpty() && hint != null) Text(hint, style = Dray.Font.body.copy(color = Dray.tertiary), maxLines = 1)
        BasicTextField(
            value, change, Modifier.fillMaxWidth(),
            textStyle = Dray.Font.body,
            cursorBrush = SolidColor(Dray.text),
            visualTransformation = if (hidden) PasswordVisualTransformation() else VisualTransformation.None,
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, capitalization = if (words) KeyboardCapitalization.Characters else KeyboardCapitalization.None),
        )
    }
}

/** One env var: a new one's name and value to type; a saved one's name, its value hidden until shown. */
@Composable
private fun EnvRow(v: EnvEdit, visible: Boolean, revealed: String, change: (EnvEdit) -> Unit, reveal: () -> Unit, remove: () -> Unit) {
    val saved = v.value == null
    Row(Modifier.fillMaxWidth().heightIn(min = 52.dp).padding(start = 16.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        if (saved) Text(v.name, Modifier.weight(1f), style = Dray.Font.body, maxLines = 1, overflow = TextOverflow.Ellipsis)
        else Input(v.name, { change(v.copy(name = it.filter { c -> c.isLetterOrDigit() || c == '_' })) }, Modifier.weight(1f), hint = "Name", words = true)
        if (saved && !visible) Text("••••••••", Modifier.weight(1f), style = Dray.Font.body.copy(color = Dray.tertiary), maxLines = 1)
        else Input(if (saved) revealed else v.value.orEmpty(), { change(v.copy(value = it)) }, Modifier.weight(1f), hint = "Value")
        if (saved) IconButton(reveal) {
            Icon(if (visible) Icons.Outlined.VisibilityOff else Icons.Outlined.Visibility, if (visible) "Hide" else "Show", Modifier.size(18.dp), tint = Dray.secondary)
        }
        IconButton(remove) { Icon(Icons.Outlined.Delete, "Remove ${v.name}", Modifier.size(18.dp), tint = Dray.tertiary) }
    }
}

/** An app the base builds: its switch and name, Failed with Fix where its build failed, and its commands when open. */
@Composable
private fun AppRow(
    app: BaseApp, open: Boolean, detected: Set<String>, failed: String?, fixing: Boolean, fix: (() -> Unit)?, toggle: () -> Unit,
    change: (String?, (BaseApp) -> BaseApp) -> Unit,
) {
    // Taken once: read off `app.name` live, the first keystroke swapped the field for plain text.
    val naming = remember { app.name.isEmpty() }
    Column {
        Row(Modifier.fillMaxWidth().heightIn(min = 52.dp).padding(start = 16.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            PickSwitch(app.enabled) { on -> change(null) { it.copy(enabled = on) } }
            if (naming) {
                Input(app.name, { change(null) { a -> a.copy(name = it) } }, Modifier.weight(1f), hint = "Name")
            } else Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(app.name, style = Dray.Font.body.copy(color = if (app.enabled) Dray.text else Dray.tertiary), maxLines = 1)
                if (app.path != ".") Text(app.path, style = Dray.Font.footnote.copy(color = Dray.tertiary), maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            if (failed != null) {
                Text("Failed", style = Dray.Font.subhead.copy(color = Dray.destructive))
                fix?.let { if (fixing) Spinner() else SmallPill("Fix", onClick = it) }
            }
            IconButton(toggle) {
                Icon(if (open) Icons.Filled.KeyboardArrowUp else Icons.Filled.KeyboardArrowDown, if (open) "Collapse" else "Expand", Modifier.size(20.dp), tint = Dray.secondary)
            }
        }
        if (open) {
            RowDivider()
            Field("Build", app.build, "${app.path}:build" in detected) { v -> change("${app.path}:build") { it.copy(build = v) } }
            RowDivider()
            Field("Test", app.test, "${app.path}:test" in detected) { v -> change("${app.path}:test") { it.copy(test = v) } }
            failed?.let { Text(it, Modifier.padding(start = 16.dp, end = 16.dp, bottom = 12.dp), style = Dray.Font.footnote.copy(color = Dray.destructive)) }
        }
    }
}

/** A pasted `.env`, read as it is typed: Add takes every variable it holds. */
@Composable
private fun PasteEnvSheet(close: () -> Unit, add: (List<EnvEdit>) -> Unit) {
    var text by remember { mutableStateOf("") }
    val vars = remember(text) { parseDotenv(text) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    Sheet(close) {
        Text("Paste .env", Modifier.padding(horizontal = 4.dp), style = Dray.Font.headline)
        RowGroup {
            Box(Modifier.fillMaxWidth().padding(16.dp)) {
                // The field fills the box, so a tap anywhere in it lands in the text.
                BasicTextField(
                    text, { text = it }, Modifier.fillMaxWidth().heightIn(min = 128.dp).focusRequester(focus),
                    textStyle = Dray.Font.body,
                    cursorBrush = SolidColor(Dray.text),
                    keyboardOptions = KeyboardOptions(autoCorrectEnabled = false),
                )
            }
        }
        WideButton(if (vars.isEmpty()) "Add" else "Add ${vars.size}", enabled = vars.isNotEmpty()) { add(vars) }
    }
}
