package com.yogesh.dray.ui

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.core.content.FileProvider
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File

/**
 * Hands a picture to the system's share sheet as a PNG under the cache's `shared/`, the one
 * folder the FileProvider exposes. The file is replaced on every share, so the folder never grows.
 */
suspend fun shareImage(context: Context, image: ImageBitmap, name: String?) {
    val base = name?.substringAfterLast('/')?.substringBeforeLast('.')?.replace(Regex("[^A-Za-z0-9._-]"), "_")?.ifEmpty { null } ?: "image"
    shareFile(context, "$base.png", "image/png") { f -> f.outputStream().use { image.asAndroidBitmap().compress(Bitmap.CompressFormat.PNG, 100, it) } }
}

/** Hands a file `write` fills to the share sheet, under `shared/` as [shareImage] does. */
suspend fun shareFile(context: Context, name: String, mime: String, write: (File) -> Unit) {
    val file = withContext(Dispatchers.IO) {
        val dir = File(context.cacheDir, "shared").apply { mkdirs() }
        dir.listFiles()?.forEach { it.delete() }
        val safe = name.substringAfterLast('/').replace(Regex("[^A-Za-z0-9._-]"), "_").ifEmpty { "file" }
        File(dir, safe).also(write)
    }
    val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", file)
    val send = Intent(Intent.ACTION_SEND).apply {
        type = mime
        putExtra(Intent.EXTRA_STREAM, uri)
        // The ClipData is what carries the read grant through the chooser to the app picked.
        clipData = ClipData.newRawUri(file.name, uri)
        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    }
    context.startActivity(Intent.createChooser(send, null))
}
