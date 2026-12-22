package com.rwhatsapp.viewonce.delivery

import android.content.ClipData
import android.content.ClipboardManager
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Environment
import android.provider.MediaStore
import android.webkit.MimeTypeMap
import androidx.core.content.FileProvider
import com.rwhatsapp.viewonce.BuildConfig
import com.rwhatsapp.viewonce.data.CaptureEntity
import com.rwhatsapp.viewonce.data.CaptureKind
import java.io.File

object DeliveryHelper {

    fun fileProviderUri(context: Context, localPath: String): Uri {
        val file = File(localPath)
        return FileProvider.getUriForFile(
            context,
            "${BuildConfig.APPLICATION_ID}.fileprovider",
            file
        )
    }

    /**
     * Save captured media into public MediaStore collections (API 29+, no WRITE_EXTERNAL_STORAGE).
     * Pictures/ViewOnce, Movies/ViewOnce, Music/ViewOnce, Download/ViewOnce by mime.
     */
    fun saveToMediaStore(
        context: Context,
        localPath: String,
        mime: String,
        kind: CaptureKind,
        subfolder: String = "ViewOnce",
        displayName: String? = null
    ): Uri? {
        val file = File(localPath)
        if (!file.exists()) return null

        val cleanMime = mime.substringBefore(';').trim().ifEmpty { defaultMime(kind) }
        val ext = MimeTypeMap.getSingleton().getExtensionFromMimeType(cleanMime)
            ?: defaultExt(kind)
        val name = displayName ?: "VO_${file.nameWithoutExtension}.$ext"

        val (collection, baseDir) = when {
            cleanMime.startsWith("image/") ->
                MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY) to
                    Environment.DIRECTORY_PICTURES
            cleanMime.startsWith("video/") ->
                MediaStore.Video.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY) to
                    Environment.DIRECTORY_MOVIES
            cleanMime.startsWith("audio/") ->
                MediaStore.Audio.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY) to
                    Environment.DIRECTORY_MUSIC
            else ->
                MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY) to
                    Environment.DIRECTORY_DOWNLOADS
        }

        val values = ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, name)
            put(MediaStore.MediaColumns.MIME_TYPE, cleanMime)
            put(MediaStore.MediaColumns.RELATIVE_PATH, "$baseDir/$subfolder")
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }

        val resolver = context.contentResolver
        val uri = resolver.insert(collection, values) ?: return null

        return try {
            resolver.openOutputStream(uri)?.use { out ->
                file.inputStream().use { input ->
                    input.copyTo(out)
                }
            }
            val done = ContentValues().apply {
                put(MediaStore.MediaColumns.IS_PENDING, 0)
            }
            resolver.update(uri, done, null, null)
            uri
        } catch (e: Exception) {
            resolver.delete(uri, null, null)
            null
        }
    }

    /**
     * Copy image (via MediaStore/FileProvider image URI so Android composers paste the bitmap)
     * or file (via FileProvider content:// URI) to the OS clipboard.
     */
    fun copyToClipboard(context: Context, capture: CaptureEntity): Boolean {
        val path = capture.localPath ?: return false
        val file = File(path)
        if (!file.exists()) return false

        val clipboard = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        val mediaStoreUri = if (capture.kind == CaptureKind.IMAGE) {
            capture.mediaStoreUri?.let { runCatching { Uri.parse(it) }.getOrNull() }
                ?.takeIf { uri ->
                    runCatching {
                        context.contentResolver.openInputStream(uri)?.use { true } ?: false
                    }.getOrDefault(false)
                }
        } else {
            null
        }
        val uri = mediaStoreUri ?: fileProviderUri(context, path)

        val clip = ClipData.newUri(context.contentResolver, "ViewOnce ${capture.kind.name}", uri)
        clipboard.setPrimaryClip(clip)
        return true
    }

    /**
     * Share via Intent.ACTION_SEND with FLAG_GRANT_READ_URI_PERMISSION via FileProvider.
     */
    fun shareCapture(context: Context, capture: CaptureEntity) {
        val path = capture.localPath ?: return
        val uri = fileProviderUri(context, path)
        val mime = capture.mime.substringBefore(';').trim().ifEmpty { defaultMime(capture.kind) }

        val intent = Intent(Intent.ACTION_SEND).apply {
            type = mime
            putExtra(Intent.EXTRA_STREAM, uri)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        val chooser = Intent.createChooser(intent, "Share captured media").apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        context.startActivity(chooser)
    }

    /**
     * Open in external app via ACTION_VIEW with FileProvider URI and mime-derived grant.
     */
    fun openExternal(context: Context, capture: CaptureEntity) {
        val path = capture.localPath ?: return
        val uri = fileProviderUri(context, path)
        val mime = capture.mime.substringBefore(';').trim().ifEmpty { defaultMime(capture.kind) }

        val intent = Intent(Intent.ACTION_VIEW).apply {
            setDataAndType(uri, mime)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        context.startActivity(intent)
    }

    fun defaultMime(kind: CaptureKind): String = when (kind) {
        CaptureKind.IMAGE -> "image/jpeg"
        CaptureKind.VIDEO -> "video/mp4"
        CaptureKind.AUDIO -> "audio/ogg"
        CaptureKind.DOC -> "application/octet-stream"
    }

    fun defaultExt(kind: CaptureKind): String = when (kind) {
        CaptureKind.IMAGE -> "jpg"
        CaptureKind.VIDEO -> "mp4"
        CaptureKind.AUDIO -> "ogg"
        CaptureKind.DOC -> "bin"
    }
}
