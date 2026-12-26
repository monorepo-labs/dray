package com.yogesh.dray.store

import android.content.ContentResolver
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.graphics.Matrix
import android.media.ExifInterface
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.os.Build
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.ImageBitmap
import com.yogesh.dray.model.MAX_PICTURE_BYTES
import com.yogesh.dray.model.MAX_UPLOAD_BYTES
import com.yogesh.dray.model.sendsAsPicture
import java.io.File
import java.io.IOException

// Reading what a picker, the camera, the clipboard or another app hands over into a file of the app's own.

internal class TooLarge : IOException()

internal class CopiedIn(val file: File, val thumb: ImageBitmap?, val length: Long?)

/** The longest side a photo is redrawn at. Past what any agent looks at, and a 50MP one held whole is 200MB. */
private const val MAX_SIDE = 4096

/**
 * Only another app's content. A `file:` address or this app's own provider would have Dray read
 * its private files out for whoever named them, and the share menu takes addresses from anyone.
 */
internal fun readable(context: Context, uri: Uri): Boolean =
    // Android drops a `<user>@` before the authority, so it is dropped here too.
    uri.scheme == ContentResolver.SCHEME_CONTENT &&
        (uri.authority?.substringAfterLast('@') != "${context.packageName}.files" || uri.pathSegments.firstOrNull() == CAMERA)

/** The FileProvider's name for the folder the camera writes into. */
const val CAMERA = "camera"

internal class Described(val name: String, val size: Long, val visual: Boolean)

/** Its name and weight as its own app gives them; 0 where it won't say, and the copy then counts. */
internal fun describe(context: Context, uri: Uri): Described {
    var name: String? = null
    var size = 0L
    runCatching {
        context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { c ->
            if (c.moveToFirst()) {
                name = c.getString(0)
                if (!c.isNull(1)) size = c.getLong(1)
            }
        }
    }
    val type = runCatching { context.contentResolver.getType(uri) }.getOrNull()
    val picture = type?.startsWith("image/") == true
    val called = fileName(name, type?.let { MimeTypeMap.getSingleton().getExtensionFromMimeType(it) }, picture)
    return Described(called, size, visual = picture || type?.startsWith("video/") == true)
}

/** A plain file name: no folders, and an extension, which is what the server tells a picture by. */
internal fun fileName(given: String?, extension: String?, picture: Boolean): String {
    val base = given.orEmpty().substringAfterLast('/').filterNot { it.isISOControl() }.trim().trimStart('.')
        .ifEmpty { if (picture) "Pasted image" else "File" }
    // Room for the extension under the 255 bytes a name may take.
    val short = if (base.toByteArray().size > 200) base.take(50) + base.takeLast(10) else base
    return if (extension == null || short.substringAfterLast('.', "").isNotEmpty()) short else "$short.$extension"
}

/** Copies `uri` into `dir`, a photo the agent could not see turned into a JPEG it can. */
internal fun copyIn(context: Context, uri: Uri, name: String, dir: File): CopiedIn {
    dir.mkdirs()
    val raw = File(dir, name)
    val from = context.contentResolver.openInputStream(uri) ?: throw IOException("nothing to read")
    from.use { input ->
        raw.outputStream().use { out ->
            val buf = ByteArray(64 * 1024)
            var total = 0L
            while (true) {
                val n = input.read(buf)
                if (n < 0) break
                total += n
                if (total > MAX_UPLOAD_BYTES) {
                    raw.delete()
                    throw TooLarge()
                }
                out.write(buf, 0, n)
            }
        }
    }
    val type = runCatching { context.contentResolver.getType(uri) }.getOrNull()
        ?: MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substringAfterLast('.', "").lowercase())
    if (type?.startsWith("video/") == true) return video(raw)
    if (type?.startsWith("image/") != true && !sendsAsPicture(name)) return CopiedIn(raw, null, null)
    val file = if (needsJpeg(raw)) runCatching { toJpeg(raw) }.getOrNull() ?: raw else raw
    return CopiedIn(file, if (sendsAsPicture(file.name)) thumb(file) else null, null)
}

/**
 * Whether the server would hand this picture over as a path rather than show it: a type it does
 * not know (HEIC) or one past its limit. One lying on its side too, since only some readers turn
 * it. A GIF stays as it is: a JPEG of it would hold one frame.
 */
private fun needsJpeg(file: File): Boolean {
    if (file.extension.equals("gif", ignoreCase = true)) return false
    if (!sendsAsPicture(file.name) || file.length() > MAX_PICTURE_BYTES) return true
    return file.extension.lowercase() in setOf("jpg", "jpeg") && turned(file) != 0
}

/** How far a JPEG is turned to stand upright, in degrees. */
private fun turned(file: File): Int = runCatching {
    when (ExifInterface(file.path).getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL)) {
        ExifInterface.ORIENTATION_ROTATE_90, ExifInterface.ORIENTATION_TRANSPOSE -> 90
        ExifInterface.ORIENTATION_ROTATE_180 -> 180
        ExifInterface.ORIENTATION_ROTATE_270, ExifInterface.ORIENTATION_TRANSVERSE -> 270
        else -> 0
    }
}.getOrDefault(0)

/** The picture redrawn upright beside `raw`, light enough to send as one; `raw` goes. */
private fun toJpeg(raw: File): File {
    val picture = decode(raw, MAX_SIDE)
    val out = File(raw.parentFile, "${raw.nameWithoutExtension}.jpg")
    // No picked file starts with a dot, so this is never `raw` itself.
    val made = File(raw.parentFile, ".making")
    for (quality in listOf(92, 80, 60, 40)) {
        made.outputStream().use { picture.compress(Bitmap.CompressFormat.JPEG, quality, it) }
        if (made.length() <= MAX_PICTURE_BYTES) break
    }
    picture.recycle()
    raw.delete()
    if (!made.renameTo(out)) throw IOException("could not keep ${out.name}")
    return out
}

/** A picture upright, its longest side near `side` at most. Android 9 up turns it itself, HEIC included. */
private fun decode(file: File, side: Int): Bitmap {
    if (Build.VERSION.SDK_INT >= 28) return ImageDecoder.decodeBitmap(ImageDecoder.createSource(file)) { d, info, _ ->
        // Compressing and drawing small both read the pixels, which a hardware bitmap keeps to itself.
        d.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
        val scale = side.toFloat() / maxOf(info.size.width, info.size.height)
        if (scale < 1f) d.setTargetSize((info.size.width * scale).toInt().coerceAtLeast(1), (info.size.height * scale).toInt().coerceAtLeast(1))
    }
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeFile(file.path, bounds)
    var sample = 1
    while (maxOf(bounds.outWidth, bounds.outHeight) / sample > side) sample *= 2
    val flat = BitmapFactory.decodeFile(file.path, BitmapFactory.Options().apply { inSampleSize = sample }) ?: throw IOException("not a picture")
    val turn = turned(file)
    if (turn == 0) return flat
    return Bitmap.createBitmap(flat, 0, 0, flat.width, flat.height, Matrix().apply { postRotate(turn.toFloat()) }, true)
}

/** Enough for the 56dp tile on the densest phone. */
private fun thumb(file: File): ImageBitmap? = runCatching { decode(file, 512).asImageBitmap() }.getOrNull()

/** The picture for the viewer, as large as a phone can show. */
fun viewable(file: File): ImageBitmap? = runCatching { decode(file, 2048).asImageBitmap() }.getOrNull()

private fun video(file: File): CopiedIn = MediaMetadataRetriever().run {
    try {
        setDataSource(file.path)
        val frame = frameAtTime?.let { f ->
            val scale = 512f / maxOf(f.width, f.height)
            if (scale < 1f) Bitmap.createScaledBitmap(f, (f.width * scale).toInt().coerceAtLeast(1), (f.height * scale).toInt().coerceAtLeast(1), true) else f
        }
        CopiedIn(file, frame?.asImageBitmap(), extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull())
    } catch (_: Exception) {
        CopiedIn(file, null, null)
    } finally {
        release()
    }
}
