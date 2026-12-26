package com.yogesh.dray.ui

import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.Manifest
import android.net.Uri
import android.webkit.MimeTypeMap
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.result.PickVisualMediaRequest
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.foundation.Image
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.ContentPaste
import androidx.compose.material.icons.outlined.Folder
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material.icons.outlined.Keyboard
import androidx.compose.material.icons.outlined.PhotoCamera
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.WarningAmber
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.ripple
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.layout
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.model.Shot
import com.yogesh.dray.model.videoLength
import com.yogesh.dray.store.CAMERA
import com.yogesh.dray.store.Picked
import com.yogesh.dray.store.TileState
import com.yogesh.dray.wire.ImageRef
import java.io.File
import java.time.format.DateTimeFormatter
import java.time.LocalDateTime
import kotlinx.coroutines.delay

// Attachments in a composer: the plus and its menu, the tiles, and the viewer over them.

/** What a dock's picks row is handed: the plus and the keyboard, and whether it hangs under the text field, where it lines up with the words. */
class DockTools(val plus: (@Composable () -> Unit)?, val keyboard: (@Composable () -> Unit)?, val start: Boolean)

/** The picks row under every dock: the plus, then what the dock says its message runs on. */
@Composable
fun PicksRow(tools: DockTools, content: @Composable RowScope.() -> Unit = {}) {
    Row(
        Modifier.fillMaxWidth().height(28.dp).padding(start = if (tools.start) 16.dp else 0.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp, if (tools.start) Alignment.Start else Alignment.CenterHorizontally),
    ) {
        tools.plus?.invoke()
        content()
    }
}

/** A bare icon taking `room` in its row, with a finger's 44dp around it. */
@Composable
private fun BareIcon(icon: ImageVector, label: String, size: Dp, room: Dp, onClick: () -> Unit) {
    Box(Modifier.size(room), contentAlignment = Alignment.Center) {
        Box(
            Modifier.requiredSize(44.dp).clickable(remember { MutableInteractionSource() }, ripple(bounded = false, radius = 22.dp), onClick = onClick),
            contentAlignment = Alignment.Center,
        ) { Icon(icon, label, Modifier.size(size), tint = Dray.secondary) }
    }
}

@Composable
internal fun KeyboardIcon(onClick: () -> Unit) = BareIcon(Icons.Outlined.Keyboard, "Type", 18.dp, 24.dp, onClick)

/** The ways in, each landing in the draft's tray. */
class Attach(val photos: () -> Unit, val camera: () -> Unit, val files: () -> Unit, val add: (List<Uri>) -> Unit)

@Composable
fun rememberAttach(draft: SessionKey): Attach {
    val store = LocalStore.current
    val context = LocalContext.current
    val add = { uris: List<Uri> -> if (uris.isNotEmpty()) store.trays.add(draft, uris) }
    val photos = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia()) { add(it) }
    val files = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { add(it) }
    // Saved, since the camera can push this activity out of memory before it answers.
    var shot by rememberSaveable { mutableStateOf<Uri?>(null) }
    val camera = rememberLauncherForActivityResult(ActivityResultContracts.TakePicture()) { taken -> shot?.takeIf { taken }?.let { add(listOf(it)) } }
    fun shoot() {
        val uri = photoUri(context)
        shot = uri
        runCatching { camera.launch(uri) }.onFailure { store.lastError = "This phone has no camera app." }
    }
    // Dray names the camera in its manifest for the QR scanner, and Android then refuses the camera app without it.
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) shoot() else store.lastError = "Dray can't use the camera. Allow it in Android's settings, under Apps, Dray, Permissions."
    }
    return remember(draft) {
        Attach(
            photos = { photos.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo)) },
            camera = {
                if (ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) shoot() else ask.launch(Manifest.permission.CAMERA)
            },
            files = { files.launch(arrayOf("*/*")) },
            add = add,
        )
    }
}

private fun photoUri(context: Context): Uri {
    val dir = File(context.filesDir, "attached/$CAMERA").apply { mkdirs() }
    val name = "IMG_${LocalDateTime.now().format(DateTimeFormatter.ofPattern("yyyyMMdd_HHmmss"))}.jpg"
    return FileProvider.getUriForFile(context, "${context.packageName}.files", File(dir, name))
}

/** Read off the description alone: opening the clip itself has Android say the app read it. */
private fun pictureCopied(context: Context): Boolean =
    context.getSystemService(ClipboardManager::class.java)?.primaryClipDescription?.hasMimeType("image/*") == true

private fun copied(context: Context): List<Uri> =
    context.getSystemService(ClipboardManager::class.java)?.primaryClip?.let { clip -> (0 until clip.itemCount).mapNotNull { clip.getItemAt(it).uri } }.orEmpty()

/** The plus and its menu. Paste shows while a picture is copied. */
@Composable
fun AttachButton(attach: Attach, room: Dp = 24.dp) {
    val context = LocalContext.current
    var open by remember { mutableStateOf(false) }
    var paste by remember { mutableStateOf(false) }
    Box {
        BareIcon(Icons.Outlined.Add, "Attach", 24.dp, room) { paste = pictureCopied(context); open = true }
        DropdownMenu(open, { open = false }, Modifier.width(250.dp), shape = RoundedCornerShape(4.dp), containerColor = Dray.raised) {
            @Composable
            fun row(label: String, icon: ImageVector, go: () -> Unit) = DropdownMenuItem(
                text = { Text(label, Modifier.padding(start = 2.dp), style = Dray.Font.body) },
                leadingIcon = { Icon(icon, null, Modifier.size(21.dp), tint = Dray.text) },
                onClick = { open = false; go() },
                contentPadding = PaddingValues(horizontal = 16.dp),
            )
            row("Photos", Icons.Outlined.Image, attach.photos)
            row("Camera", Icons.Outlined.PhotoCamera, attach.camera)
            row("Files", Icons.Outlined.Folder, attach.files)
            if (paste) {
                HorizontalDivider(Modifier.padding(vertical = 4.dp), color = Dray.border)
                row("Paste", Icons.Outlined.ContentPaste) { attach.add(copied(context)) }
            }
        }
    }
}

/** Sends the draft's files to `server` as they are picked. `wait` holds them back first, so stepping past several machines leaves copies on none. */
@Composable
fun KeepUploading(draft: SessionKey, server: String?, wait: Long = 0) {
    val trays = LocalStore.current.trays
    LaunchedEffect(draft, server) {
        if (server == null) return@LaunchedEffect
        delay(wait)
        snapshotFlow { trays[draft].filter { it.file != null && server !in it.uploads } }.collect { trays.start(server, it) }
    }
}

/** How far the tiles run past the box they sit in, to the edges of what holds it. */
private fun Modifier.runPast(start: Dp, end: Dp): Modifier = layout { measurable, constraints ->
    val left = start.roundToPx()
    val wide = constraints.maxWidth + left + end.roundToPx()
    val row = measurable.measure(constraints.copy(minWidth = wide, maxWidth = wide))
    layout(constraints.maxWidth, row.height) { row.place(-left, 0) }
}

/**
 * What is attached, in one row that scrolls sideways out to the edges. `fill` is a file's tile;
 * `server` is where they go, null while that is not known.
 */
@Composable
fun Tray(draft: SessionKey, server: String?, modifier: Modifier = Modifier, fill: Color = Dray.card, bleedStart: Dp = 20.dp, bleedEnd: Dp = 20.dp) {
    val store = LocalStore.current
    val context = LocalContext.current
    val files = store.trays[draft]
    var viewing by remember { mutableStateOf<String?>(null) }
    if (files.isEmpty()) return
    CompositionLocalProvider(LocalImageServer provides server) {
        LazyRow(
            modifier.fillMaxWidth().runPast(bleedStart, bleedEnd),
            contentPadding = PaddingValues(start = bleedStart, end = bleedEnd),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            items(files, key = { it.id }) { p ->
                val state = p.state(server)
                Tile(p, state, fill, server, remove = { store.trays.remove(draft, p) }) {
                    when {
                        state == TileState.Failed -> store.trays.retry(server, p)
                        inViewer(p) -> viewing = p.id
                        else -> p.file?.let { openInPhone(context, it) }
                    }
                }
            }
        }
        val pictures = files.filter(::inViewer)
        val at = pictures.indexOfFirst { it.id == viewing }
        if (at >= 0) Dialog({ viewing = null }, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
            val shots = pictures.map { Shot(ImageRef(path = server?.let(it::landedOn)), "Attached", it.name, it.file) }
            val remove = { i: Int ->
                viewing = (pictures.getOrNull(i + 1) ?: pictures.getOrNull(i - 1))?.id
                pictures.getOrNull(i)?.let { store.trays.remove(draft, it) }
                Unit
            }
            ImageViewer(shots, at, remove, moved = { i -> viewing = pictures.getOrNull(i)?.id }) { viewing = null }
        }
    }
}

/** A picture the viewer can show: this phone's file, or the server's copy of one taken back off the queue. */
private fun inViewer(p: Picked) = p.length == null && !p.large && (p.thumb != null || p.file == null && p.picture && p.source == null)

/** Not one taken back off a queue, bar a picture: the phone's copy went when it was sent. */
private fun opens(p: Picked) = p.file != null || inViewer(p)

/** A video or a file opens in the phone's own app for it, where it has one. */
private fun openInPhone(context: Context, file: File) {
    val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", file)
    val type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension.lowercase()) ?: "*/*"
    runCatching { context.startActivity(Intent(Intent.ACTION_VIEW).setDataAndType(uri, type).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)) }
}

private val TILE = 56.dp

/** One picked thing: a picture or a video as itself, anything else as its glyph and name. One too large is named like a file, with what it weighs. */
@Composable
private fun Tile(p: Picked, state: TileState, fill: Color, server: String?, remove: () -> Unit, tap: () -> Unit) {
    val shape = RoundedCornerShape(Dray.Radius.md)
    val bad = state == TileState.Failed || state == TileState.Large
    val taken = p.source == null && p.picture
    val square = state != TileState.Large && (p.thumb != null || taken || p.visual && p.file == null)
    val label = when (state) {
        TileState.Failed -> "Try ${p.name} again"
        TileState.Large -> "${p.name}, too large"
        else -> if (opens(p)) "Open ${p.name}" else p.name
    }
    Box(Modifier.height(TILE).width(if (square) TILE else if (state == TileState.Large) 156.dp else 140.dp)) {
        Box(
            Modifier.fillMaxSize().clip(shape).background(fill)
                .then(if (bad) Modifier.border(1.5.dp, Dray.destructive, shape) else if (square) Modifier else Modifier.border(1.dp, Dray.border, shape))
                .clickable(enabled = state == TileState.Failed || opens(p), onClick = tap).semantics { contentDescription = label },
        ) {
            if (square) {
                val thumb = p.thumb
                if (thumb != null) Image(thumb, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
                else if (taken) server?.let(p::landedOn)?.let { RemoteImage(ImageRef(path = it), Modifier.fillMaxSize(), ContentScale.Crop) }
                if (state == TileState.Ready) p.length?.let { VideoLength(it, Modifier.align(Alignment.BottomStart)) }
                else Box(Modifier.fillMaxSize().background(Dray.page.copy(alpha = 0.75f)).padding(6.dp), contentAlignment = Alignment.BottomStart) {
                    if (state is TileState.Uploading) Ring(state.progress, 22.dp)
                    else Icon(Icons.Outlined.Refresh, null, Modifier.size(22.dp), tint = Dray.destructive)
                }
                // Over the dimming, which would take the edge of it.
                if (bad) Box(Modifier.fillMaxSize().border(1.5.dp, Dray.destructive, shape))
            } else Column(Modifier.fillMaxSize().padding(horizontal = 8.dp, vertical = 6.dp), verticalArrangement = Arrangement.SpaceBetween) {
                Row(Modifier.height(20.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    when (state) {
                        is TileState.Uploading -> Ring(state.progress, 20.dp)
                        TileState.Failed -> Icon(Icons.Outlined.Refresh, null, Modifier.size(20.dp), tint = Dray.destructive)
                        TileState.Large -> {
                            Icon(Icons.Outlined.WarningAmber, null, Modifier.size(18.dp), tint = Dray.destructive)
                            Text("${megabytes(p.size)} / 100 MB", style = Dray.Font.footnoteStrong.copy(color = Dray.destructive, fontFeatureSettings = "tnum"), maxLines = 1)
                        }
                        TileState.Ready -> FileIcon(p.name, size = 20.dp)
                    }
                }
                Text(p.name, style = Dray.Font.footnote, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        Box(
            Modifier.align(Alignment.TopEnd).size(36.dp).clip(shape).clickable(onClickLabel = "Remove ${p.name}", onClick = remove).padding(4.dp),
            contentAlignment = Alignment.TopEnd,
        ) {
            Box(Modifier.size(22.dp).clip(CircleShape).background(if (square) Color.Black.copy(alpha = 0.65f) else Dray.text.copy(alpha = 0.12f)), contentAlignment = Alignment.Center) {
                Icon(Icons.Filled.Close, "Remove ${p.name}", Modifier.size(14.dp), tint = if (square) Color.White else Dray.text)
            }
        }
    }
}

/** Rounded up, so one a hair over the limit never reads as within it. */
internal fun megabytes(size: Long): Long = (size + (1L shl 20) - 1) shr 20

@Composable
private fun VideoLength(ms: Long, modifier: Modifier) {
    Row(
        modifier.fillMaxWidth().background(Brush.verticalGradient(listOf(Color.Transparent, Color.Black.copy(alpha = 0.75f)))).padding(start = 6.dp, end = 6.dp, top = 16.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Icon(Icons.Filled.PlayArrow, null, Modifier.size(10.dp), tint = Color.White)
        Text(videoLength(ms), style = Dray.Font.footnote.copy(fontSize = 12.sp, lineHeight = 16.sp, fontWeight = FontWeight.SemiBold, color = Color.White, fontFeatureSettings = "tnum"), maxLines = 1)
    }
}

@Composable
private fun Ring(of: Float, size: Dp) {
    Canvas(Modifier.size(size).semantics { progressBarRangeInfo = ProgressBarRangeInfo(of, 0f..1f) }) {
        val wide = this.size.width * 3 / 28
        val box = Size(this.size.width - wide * 5 / 3, this.size.height - wide * 5 / 3)
        val at = Offset(wide * 5 / 6, wide * 5 / 6)
        drawArc(Dray.text.copy(alpha = 0.3f), 0f, 360f, false, at, box, style = Stroke(wide))
        if (of > 0f) drawArc(Dray.text, -90f, 360f * of, false, at, box, style = Stroke(wide, cap = StrokeCap.Round))
    }
}
