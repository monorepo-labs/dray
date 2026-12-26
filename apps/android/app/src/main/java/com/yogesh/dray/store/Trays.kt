package com.yogesh.dray.store

import android.content.Context
import android.net.Uri
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import com.yogesh.dray.model.MAX_PICTURE_BYTES
import com.yogesh.dray.model.MAX_UPLOAD_BYTES
import com.yogesh.dray.model.Outgoing
import com.yogesh.dray.model.sendsAsPicture
import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.net.ConnState
import com.yogesh.dray.net.http
import com.yogesh.dray.wire.DrayError
import java.io.File
import java.io.IOException
import java.util.concurrent.TimeUnit
import java.util.UUID
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import okhttp3.Call
import okhttp3.Callback
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.Request
import okhttp3.RequestBody
import okhttp3.Response
import okio.BufferedSink
import okio.source

/** Where one file is on its way to one server. */
sealed interface Upload {
    data class Going(val progress: Float) : Upload
    /** `path` is where it landed there, which is what a send names. */
    data class Landed(val path: String) : Upload
    data object Failed : Upload
}

/** What a tile draws. */
sealed interface TileState {
    data object Ready : TileState
    data class Uploading(val progress: Float) : TileState
    data object Failed : TileState
    data object Large : TileState
}

/** One thing attached to a message not yet sent. Read into a file of the app's own first, since the app it came from lends it only briefly. */
class Picked internal constructor(val source: Uri?, name: String, size: Long, /** A picture or a video, known before it is read. */ val visual: Boolean = false) {
    val id: String = UUID.randomUUID().toString()
    /** A photo turned into a JPEG takes that name and weight. */
    var name by mutableStateOf(name)
        internal set
    var size by mutableStateOf(size)
        internal set
    var file by mutableStateOf<File?>(null)
        internal set
    /** The picture itself or a video's first frame, small. */
    var thumb by mutableStateOf<ImageBitmap?>(null)
        internal set
    /** A video's length, in ms. */
    var length by mutableStateOf<Long?>(null)
        internal set
    /** It could not be read off the phone. */
    internal var unread by mutableStateOf(false)
    internal val uploads = mutableStateMapOf<String, Upload>()
    internal val running = mutableMapOf<String, Deferred<String>>()
    internal var reading: Job? = null

    val large: Boolean get() = size > MAX_UPLOAD_BYTES
    /** The server shows the agent this one; anything else it names by path. */
    val picture: Boolean get() = sendsAsPicture(name) && size <= MAX_PICTURE_BYTES
    fun landedOn(server: String): String? = (uploads[server] as? Upload.Landed)?.path

    /** `server` null is one not known yet, as a sandbox is until Start makes it: there is nowhere to send, so nothing to wait on. */
    fun state(server: String?): TileState = when {
        large -> TileState.Large
        unread -> TileState.Failed
        server != null && landedOn(server) != null -> TileState.Ready
        file == null -> TileState.Uploading(0f)
        server == null -> TileState.Ready
        else -> when (val u = uploads[server]) {
            is Upload.Going -> TileState.Uploading(u.progress)
            Upload.Failed -> TileState.Failed
            else -> TileState.Uploading(0f)
        }
    }
}

/**
 * What is attached to each message not yet sent, by draft, beside `store.drafts`, and its way to
 * the server: the desktop's `useAttachments` and `uploads.ts`. Each file goes over as it is picked,
 * so Send names copies already there. In memory for the app's life, as the words are.
 */
class Trays(private val store: Store, private val context: Context) {
    private val held = mutableStateMapOf<SessionKey, List<Picked>>()
    /** Files the app was handed by another one (the share menu), waiting for the list to bring New Task forward. */
    var shared by mutableStateOf(false)

    /** Sent files a queue may still give back, by server and the path they landed at. */
    private val sent = mutableMapOf<Pair<String, String>, Picked>()
    private val root by lazy { File(context.filesDir, FOLDER) }

    init {
        // Nothing here outlives the app's process, so whatever the last one left is nobody's. Bar the
        // camera's: Android may stop this app while that is open, and its photo then comes to the next one.
        store.scope.launch(Dispatchers.IO) {
            runCatching {
                val (camera, tiles) = root.listFiles().orEmpty().partition { it.name == CAMERA }
                tiles.filter { it.lastModified() < STARTED }.forEach { it.deleteRecursively() }
                camera.flatMap { it.listFiles().orEmpty().toList() }.filter { it.lastModified() < STARTED - 3_600_000 }.forEach { it.delete() }
            }
        }
    }

    operator fun get(draft: SessionKey): List<Picked> = held[draft].orEmpty()

    internal fun set(draft: SessionKey, files: List<Picked>) {
        if (files.isEmpty()) held.remove(draft) else held[draft] = files
    }

    /** Attaches what the photo picker, the camera, Files, a paste or another app handed over. */
    fun add(draft: SessionKey, uris: List<Uri>) {
        store.scope.launch {
            // Asked off the main thread: a cloud drive's own app can take its time to answer.
            val new = withContext(Dispatchers.IO) { uris.filter { readable(context, it) }.distinct().map { describe(context, it) } }
            set(draft, get(draft) + new)
            new.forEach(::read)
        }
    }

    private fun read(p: Picked) {
        val source = p.source
        if (p.large || source == null) return
        p.unread = false
        p.reading = store.scope.launch {
            try {
                val got = withContext(Dispatchers.IO) { copyIn(context, source, p.name, File(root, p.id)) }
                p.thumb = got.thumb
                p.length = got.length
                p.name = got.file.name
                p.size = got.file.length()
                p.file = got.file
                // The camera's own copy, made in this app's folder for this alone.
                if (source.authority == "${context.packageName}.files") withContext(Dispatchers.IO) { runCatching { context.contentResolver.delete(source, null, null) } }
            } catch (e: CancellationException) {
                throw e
            } catch (_: TooLarge) {
                p.size = MAX_UPLOAD_BYTES + 1
            } catch (_: Exception) {
                p.unread = true
            }
        }
    }

    /** Taken off by the reader: whatever is still going stops. */
    fun remove(draft: SessionKey, p: Picked) {
        set(draft, get(draft) - p)
        discard(p)
    }

    fun clear(draft: SessionKey) {
        val gone = get(draft)
        held.remove(draft)
        gone.forEach(::discard)
    }

    private fun discard(p: Picked) {
        p.reading?.cancel()
        p.running.values.forEach { it.cancel() }
        p.running.clear()
        store.scope.launch(Dispatchers.IO) { File(root, p.id).deleteRecursively() }
    }

    /** Follows the words to another draft: a new task saved for later, and opened again. */
    fun move(from: SessionKey, to: SessionKey) {
        if (from == to) return
        val files = get(from)
        held.remove(from)
        clear(to)
        set(to, files)
    }

    /** They went out: gone from the box, any added since staying. One still queued is kept for its Cancel. */
    internal fun wentOut(draft: SessionKey, server: String, files: List<Picked>, queued: Set<String>) {
        if (files.isEmpty()) return
        set(draft, get(draft) - files.toSet())
        for (p in files) {
            val path = p.landedOn(server)
            if (path != null && path in queued) sent[server to path] = p else discard(p)
        }
    }

    /** Files of a message taken back off `server`'s queue, back in its box. One another device sent is drawn from the server's copy. */
    internal fun putBack(draft: SessionKey, paths: List<String>) {
        val back = paths.map { path ->
            sent.remove(draft.server to path) ?: Picked(null, path.substringAfterLast('/'), 0).also { it.uploads[draft.server] = Upload.Landed(path) }
        }
        set(draft, get(draft) + back)
    }

    /** Every file is where the send needs it, or can go once it is known where. */
    fun ready(draft: SessionKey, server: String?): Boolean = get(draft).all { it.state(server) == TileState.Ready }

    /** Starts whatever has not begun its way to `server`. A failed one waits for the reader's tap. */
    fun start(server: String, files: List<Picked>) {
        for (p in files) if (p.file != null && !p.large && server !in p.uploads) upload(server, p)
    }

    /** A failed tile's tap: reads it again, or sends it again. */
    fun retry(server: String?, p: Picked) {
        if (p.unread) return read(p)
        if (server != null && p.uploads[server] == Upload.Failed) upload(server, p)
    }

    private fun upload(server: String, p: Picked): Deferred<String> {
        p.uploads[server] = Upload.Going(0f)
        return store.scope.async {
            try {
                // A paused Cloud machine is woken for its first file, as it is for a message.
                if (store.serverState[server] != ConnState.Connected) store.wake(server)
                val path = store.upload(server, p.file!!, p.name) { if (p.uploads[server] is Upload.Going) p.uploads[server] = Upload.Going(it) }
                p.uploads[server] = Upload.Landed(path)
                path
            } catch (e: CancellationException) {
                p.uploads.remove(server)
                throw e
            } catch (e: Exception) {
                p.uploads[server] = Upload.Failed
                throw DrayError("Couldn't upload ${p.name}.")
            } finally {
                p.running.remove(server)
            }
        }.also { if (it.isActive) p.running[server] = it }
    }

    /** Sends the words name these: waits for each to be on `server`, starting any that is not on its way. */
    internal suspend fun outgoing(server: String, text: String, files: List<Picked>): Outgoing {
        if (files.isEmpty()) return Outgoing(text)
        val paths = files.map { p -> p.landedOn(server)?.let { done -> store.scope.async { done } } ?: p.running[server] ?: upload(server, p) }.awaitAll()
        return Outgoing(text, paths, files.zip(paths).filterNot { (p, _) -> p.picture }.map { it.second })
    }

    internal companion object {
        const val FOLDER = "attached"
        private val STARTED = System.currentTimeMillis()
    }
}

/**
 * Copies a file to `server` through its `/upload` and answers where it landed: `servers.rs`'s
 * `upload_attachment`. Over the address the socket is on, so it goes wherever that does: the
 * network, Tailscale, Remote access, or through the machine sharing this one.
 */
suspend fun Store.upload(server: String, file: File, name: String, mime: String = "application/octet-stream", progress: (Float) -> Unit = {}): String {
    val c = connection(server) ?: throw DrayError("Not connected")
    val base = c.httpBase?.toHttpUrlOrNull() ?: throw DrayError("Not an address: ${c.url}")
    val url = base.newBuilder().addPathSegment("upload").addQueryParameter("name", name).apply { c.via?.let { addQueryParameter("via", it) } }.build()
    val total = file.length()
    val body = object : RequestBody() {
        override fun contentType() = mime.toMediaType()
        override fun contentLength() = total
        override fun writeTo(sink: BufferedSink) {
            var sent = 0L
            var said = 0f
            file.source().use { from ->
                while (true) {
                    val n = from.read(sink.buffer, 64 * 1024)
                    if (n == -1L) break
                    sink.emitCompleteSegments()
                    sent += n
                    val now = if (total == 0L) 1f else sent.toFloat() / total
                    // A ring moves by the percent: every 64K would be a redraw each.
                    if (now - said >= 0.01f || sent == total) {
                        said = now
                        scope.launch { progress(now) }
                    }
                }
            }
        }
    }
    val request = Request.Builder().url(url).header("Authorization", "Bearer ${c.token}").post(body).build()
    // A machine reached through another answers only once that one has passed the whole file on, at 64 KiB/s at worst.
    val client = http.newBuilder().writeTimeout(30, TimeUnit.SECONDS).readTimeout(60 + total / (64 * 1024), TimeUnit.SECONDS).build()
    val response = client.newCall(request).answer()
    return withContext(Dispatchers.IO) {
        response.use { r ->
            if (r.code != 200) throw DrayError("The upload was refused (${r.code})")
            r.body?.string().orEmpty().ifEmpty { throw DrayError("The server kept nothing") }
        }
    }
}

/** The call off its own thread, stopped where the coroutine is: a tile taken off mid-upload moves no more bytes. */
private suspend fun Call.answer(): Response = suspendCancellableCoroutine { cont ->
    cont.invokeOnCancellation { cancel() }
    enqueue(object : Callback {
        override fun onFailure(call: Call, e: IOException) = cont.resumeWithException(e)
        override fun onResponse(call: Call, response: Response) = cont.resume(response) { _, r, _ -> r.close() }
    })
}
