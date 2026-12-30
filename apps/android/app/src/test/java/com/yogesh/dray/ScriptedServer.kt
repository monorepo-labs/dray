package com.yogesh.dray

import android.content.Context
import android.content.ContextWrapper
import android.content.SharedPreferences
import android.net.ConnectivityManager
import com.yogesh.dray.net.ConnState
import com.yogesh.dray.store.Cache
import com.yogesh.dray.store.Store
import com.yogesh.dray.wire.bool
import com.yogesh.dray.wire.get
import com.yogesh.dray.wire.jsonOf
import com.yogesh.dray.wire.str
import com.yogesh.dray.wire.wireJson
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainCoroutineDispatcher
import kotlinx.coroutines.Runnable
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import java.io.Closeable
import java.io.DataInputStream
import java.io.File
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.nio.file.Files
import java.security.MessageDigest
import java.util.Base64
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.coroutines.CoroutineContext

/**
 * A `dray-serve` on loopback that a test plays by hand. A command named in [held] waits for the
 * test's [answer]; any other is answered from [says] at once. Frames reach the phone in the order
 * they are written, so a test puts an event ahead of a reply by saying it first.
 */
class ScriptedServer : Closeable {
    class Call(val id: JsonElement, val cmd: String, val args: JsonElement?)

    private val listener = ServerSocket(0, 50, InetAddress.getLoopbackAddress())
    private val waiting = LinkedBlockingQueue<Call>()
    @Volatile private var socket: Socket? = null
    @Volatile var live: JsonObject = JsonObject(emptyMap())
    val held: MutableSet<String> = ConcurrentHashMap.newKeySet()
    val says = ConcurrentHashMap<String, (JsonElement?) -> Any?>()
    /** Every command the phone has made, as `cmd` or `cmd archived` for the settled list. */
    val asked: MutableList<String> = java.util.concurrent.CopyOnWriteArrayList()
    /** What was uploaded, as `name bytes`, and what each answers; empty refuses it. */
    val uploaded: MutableList<String> = java.util.concurrent.CopyOnWriteArrayList()
    @Volatile var lands: (String) -> String = { "/home/u/.dray/attachments/uploads/0/$it" }
    val url = "ws://127.0.0.1:${listener.localPort}"

    init {
        // Each on its own thread: an upload comes while the socket is open.
        Thread {
            while (true) {
                val s = runCatching { listener.accept() }.getOrNull() ?: return@Thread
                Thread { runCatching { serve(s) } }.apply { isDaemon = true }.start()
            }
        }.apply { isDaemon = true }.start()
    }

    private fun serve(s: Socket) {
        val input = DataInputStream(s.getInputStream())
        val asks = line(input)
        if (asks.startsWith("POST /upload?")) return s.use { upload(it, input, asks) }
        val key = generateSequence { line(input).takeIf { it.isNotEmpty() } }.first { it.startsWith("Sec-WebSocket-Key:", ignoreCase = true) }.substringAfter(':').trim()
        while (line(input).isNotEmpty()) Unit
        val accept = Base64.getEncoder().encodeToString(MessageDigest.getInstance("SHA-1").digest("${key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11".toByteArray()))
        s.getOutputStream().write("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: $accept\r\n\r\n".toByteArray())
        socket = s
        frame(input) // hello
        send(jsonOf("v" to 1, "version" to "9.9.9", "app" to true))
        event("live_state", live)
        runCatching {
            while (true) {
                val f = wireJson.parseToJsonElement(frame(input) ?: break)
                val call = Call(f["id"]!!, f["cmd"].str!!, f["args"])
                asked += if (call.args["archived"].bool == true) "${call.cmd} archived" else call.cmd
                if (call.cmd in held) waiting += call else answer(call, says[call.cmd]?.invoke(call.args))
            }
        }
    }

    private fun upload(s: Socket, input: DataInputStream, asks: String) {
        val name = java.net.URLDecoder.decode(asks.substringAfter("name=").substringBefore(' ').substringBefore('&'), "UTF-8")
        val size = generateSequence { line(input).takeIf { it.isNotEmpty() } }.toList().first { it.startsWith("Content-Length:", ignoreCase = true) }.substringAfter(':').trim().toInt()
        input.readFully(ByteArray(size))
        uploaded += "$name $size"
        val path = lands(name)
        s.getOutputStream().write("HTTP/1.1 ${if (path.isEmpty()) "500 No" else "200 OK"}\r\nContent-Length: ${path.length}\r\nConnection: close\r\n\r\n$path".toByteArray())
    }

    private fun line(input: DataInputStream) = buildString { while (true) { val c = input.read(); if (c < 0 || c == '\n'.code) break; if (c != '\r'.code) append(c.toChar()) } }

    private fun frame(input: DataInputStream): String? {
        if (input.readUnsignedByte() and 0x0f == 8) return null
        val short = input.readUnsignedByte() and 0x7f
        val size = when (short) { 126 -> input.readUnsignedShort(); 127 -> input.readLong().toInt(); else -> short }
        val mask = ByteArray(4).also(input::readFully)
        return String(ByteArray(size).also(input::readFully).also { b -> b.indices.forEach { b[it] = (b[it].toInt() xor mask[it % 4].toInt()).toByte() } })
    }

    @Synchronized private fun send(json: JsonObject) {
        val body = json.toString().toByteArray()
        val head = if (body.size < 126) byteArrayOf(0x81.toByte(), body.size.toByte())
        else byteArrayOf(0x81.toByte(), 126, (body.size shr 8).toByte(), body.size.toByte())
        socket?.getOutputStream()?.write(head + body)
    }

    /** The next held call of `cmd`, in the order the phone made them. */
    fun next(cmd: String): Call {
        val skipped = mutableListOf<Call>()
        while (true) {
            val c = checkNotNull(waiting.poll(5, TimeUnit.SECONDS)) { "the phone never called $cmd, only ${skipped.map { it.cmd }}" }
            if (c.cmd == cmd) return c.also { waiting += skipped }
            skipped += c
        }
    }

    fun answer(call: Call, ok: Any?) = send(jsonOf("id" to call.id, "ok" to ok))
    fun refuse(call: Call, why: String) = send(jsonOf("id" to call.id, "err" to why))
    fun event(name: String, payload: JsonObject) = send(jsonOf("event" to name, "payload" to payload))

    /** The link goes, with nothing said. */
    fun drop() { socket?.close() }

    override fun close() { listener.close(); drop() }
}

/** The app's main thread: `immediate` runs in place on it, as Android's does, which is where some of these bugs live. */
private class MainThread : MainCoroutineDispatcher(), Closeable {
    private lateinit var thread: Thread
    private val pool = Executors.newSingleThreadExecutor { r -> Thread(r).also { it.isDaemon = true; thread = it } }
    override fun dispatch(context: CoroutineContext, block: Runnable) = pool.execute(block)
    override val immediate = object : MainCoroutineDispatcher() {
        override val immediate get() = this
        override fun isDispatchNeeded(context: CoroutineContext) = Thread.currentThread() !== thread
        override fun dispatch(context: CoroutineContext, block: Runnable) = pool.execute(block)
    }
    init { pool.submit {}.get() }
    override fun close() { pool.shutdownNow() }
}

private class Prefs : SharedPreferences, SharedPreferences.Editor {
    private val held = ConcurrentHashMap<String, Any>()
    private fun put(k: String, v: Any?) = apply { if (v == null) held.remove(k) else held[k] = v }
    @Suppress("UNCHECKED_CAST") private fun <T> read(k: String?, or: T): T = held[k!!] as T? ?: or
    override fun getAll() = held
    override fun getString(k: String?, or: String?) = read(k, or)
    override fun getStringSet(k: String?, or: MutableSet<String>?) = read(k, or)
    override fun getInt(k: String?, or: Int) = read(k, or)
    override fun getLong(k: String?, or: Long) = read(k, or)
    override fun getFloat(k: String?, or: Float) = read(k, or)
    override fun getBoolean(k: String?, or: Boolean) = read(k, or)
    override fun contains(k: String?) = held.containsKey(k!!)
    override fun edit() = this
    override fun registerOnSharedPreferenceChangeListener(l: SharedPreferences.OnSharedPreferenceChangeListener?) = Unit
    override fun unregisterOnSharedPreferenceChangeListener(l: SharedPreferences.OnSharedPreferenceChangeListener?) = Unit
    override fun putString(k: String, v: String?) = put(k, v)
    override fun putStringSet(k: String, v: MutableSet<String>?) = put(k, v)
    override fun putInt(k: String, v: Int) = put(k, v)
    override fun putLong(k: String, v: Long) = put(k, v)
    override fun putFloat(k: String, v: Float) = put(k, v)
    override fun putBoolean(k: String, v: Boolean) = put(k, v)
    override fun remove(k: String) = put(k, null)
    override fun clear() = apply { held.clear() }
    override fun commit() = true
    override fun apply() = Unit
}

/** Enough of an app to hold a [Store]: preferences in memory, files in `dir`, and no network, so nothing is probed. */
private class PhoneContext(private val dir: File) : ContextWrapper(null) {
    private val prefs = ConcurrentHashMap<String, Prefs>()
    override fun getSharedPreferences(name: String, mode: Int): SharedPreferences = prefs.getOrPut(name) { Prefs() }
    override fun getNoBackupFilesDir() = dir
    override fun getFilesDir() = dir
    override fun getSystemService(name: String): Any? =
        if (name == Context.CONNECTIVITY_SERVICE) ConnectivityManager::class.java.getDeclaredConstructor().apply { isAccessible = true }.newInstance() else null
}

/** The real [Store] on [server], paired as "box", and on `bots`, paired as "bots", where given. */
@OptIn(ExperimentalCoroutinesApi::class)
class Phone(val server: ScriptedServer, bots: ScriptedServer? = null) : Closeable {
    private val main = MainThread().also { Dispatchers.setMain(it) }
    private val dir = Files.createTempDirectory("dray").toFile()
    val context: Context = PhoneContext(dir).apply {
        getSharedPreferences("store", 0).edit().putString("servers", listOfNotNull("box" to server, bots?.let { "bots" to it })
            .joinToString(",", "[", "]") { (id, s) -> """{"id":"$id","name":"$id","url":"${s.url}"}""" })
    }
    var store: Store = onMain { Store(context) }
        private set

    /** What the store kept of `id`'s list, as the next launch draws it. */
    fun cached(id: String) = Cache(File(dir, "dray")).readList(id)

    /** The app killed and opened again: what was in memory goes, what it saved stays. */
    fun relaunch() {
        onMain { store.scope.cancel() }
        store = onMain { Store(context) }
    }

    fun <T> onMain(work: suspend () -> T): T = runBlocking(Dispatchers.Main) { work() }

    /** What a screen launches, on a scope the test closes as leaving does. */
    fun screen(work: suspend () -> Unit): Job = CoroutineScope(Dispatchers.Main).launch { work() }

    fun until(what: String, seconds: Long = 5, seen: () -> Boolean) {
        val end = System.nanoTime() + seconds * 1_000_000_000
        while (!onMain { seen() }) { check(System.nanoTime() < end) { "never: $what" }; Thread.sleep(2) }
    }

    /** Up, and past the reads a connect makes. */
    fun connected() = until("connected") { store.serverState["box"] == ConnState.Connected && "list_session_index_items archived" in server.asked }

    override fun close() {
        onMain { store.scope.cancel() }
        Dispatchers.resetMain()
        main.close()
        dir.deleteRecursively()
    }
}
