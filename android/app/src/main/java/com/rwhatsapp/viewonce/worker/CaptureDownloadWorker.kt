package com.rwhatsapp.viewonce.worker

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.util.Base64
import androidx.core.app.NotificationCompat
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.Data
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import com.rwhatsapp.viewonce.MainActivity
import com.rwhatsapp.viewonce.ViewOnceApp
import com.rwhatsapp.viewonce.data.AppDatabase
import com.rwhatsapp.viewonce.data.CaptureKind
import com.rwhatsapp.viewonce.data.CaptureState
import com.rwhatsapp.viewonce.delivery.DeliveryHelper
import uniffi.rwhatsapp_android_ffi.MediaDownloadRequest
import uniffi.rwhatsapp_android_ffi.MediaKindFfi
import java.io.File
import java.util.concurrent.TimeUnit

class CaptureDownloadWorker(
    appContext: Context,
    params: WorkerParameters
) : CoroutineWorker(appContext, params) {

    override suspend fun doWork(): Result {
        val captureId = inputData.getLong(KEY_CAPTURE_ID, -1L)
        if (captureId <= 0L) return Result.failure()

        val app = applicationContext as ViewOnceApp
        val db = AppDatabase.get(applicationContext)
        val captureDao = db.captureDao()
        val chatDao = db.chatDao()

        val details = captureDao.getById(captureId) ?: return Result.failure()
        val capture = details.capture

        // Dedupe: never re-download a STORED row.
        if (capture.state == CaptureState.STORED && capture.localPath?.let { File(it).exists() } == true) {
            return Result.success()
        }

        val extras = details.extras
        if (extras?.directPath.isNullOrBlank() || extras?.mediaKeyB64.isNullOrBlank()) {
            captureDao.markAttemptState(captureId, CaptureState.STUB, "Resend needed from phone")
            return Result.failure()
        }

        captureDao.markAttemptState(captureId, CaptureState.DOWNLOADING, null)

        val ext = DeliveryHelper.defaultExt(capture.kind)
        val destFile = File(app.securePrefs.mediaDir(), "capture_${capture.id}.$ext")

        return try {
            val req = MediaDownloadRequest(
                directPath = extras!!.directPath!!,
                mediaKey = Base64.decode(extras.mediaKeyB64!!, Base64.NO_WRAP),
                fileEncSha256 = extras.fileEncSha256B64?.let { Base64.decode(it, Base64.NO_WRAP) }
                    ?: ByteArray(0),
                fileSha256 = extras.fileSha256B64?.let { Base64.decode(it, Base64.NO_WRAP) }
                    ?: ByteArray(0),
                staticUrl = extras.staticUrl,
                fileLength = extras.fileLength.toULong(),
                mimeType = capture.mime,
                kind = when (capture.kind) {
                    CaptureKind.IMAGE -> MediaKindFfi.IMAGE
                    CaptureKind.VIDEO -> MediaKindFfi.VIDEO
                    CaptureKind.AUDIO -> MediaKindFfi.AUDIO
                    CaptureKind.DOC -> MediaKindFfi.DOC
                }
            )

            val result = try {
                app.bridge.downloadAndDecryptMedia(req, destFile.absolutePath)
            } catch (firstErr: Throwable) {
                val msg = firstErr.message.orEmpty().lowercase()
                if ("403" in msg || "410" in msg || "expired" in msg || "rejected" in msg) {
                    app.bridge.downloadMediaById(capture.chatJid, capture.messageId, destFile.absolutePath)
                } else {
                    throw firstErr
                }
            }

            val mediaStoreUri = DeliveryHelper.saveToMediaStore(
                context = applicationContext,
                localPath = destFile.absolutePath,
                mime = capture.mime,
                kind = capture.kind,
                subfolder = app.securePrefs.exportSubfolder.value
            )

            captureDao.markStored(
                id = captureId,
                localPath = destFile.absolutePath,
                mediaStoreUri = mediaStoreUri?.toString(),
                sha256 = result.sha256Hex,
                sizeBytes = result.sizeBytes.toLong()
            )

            if (app.securePrefs.markAsPlayed.value) {
                runCatching { app.bridge.sendPlayedReceipt(capture.chatJid, capture.messageId) }
            }

            val chat = chatDao.getByJid(capture.chatJid)
            if (chat?.notifyEnabled != false) {
                postCaptureNotification(
                    captureId = captureId,
                    chatName = chat?.displayName ?: "ViewOnce",
                    kind = capture.kind
                )
            }

            Result.success()
        } catch (t: Throwable) {
            val (cause, retryable) = classifyError(t.message)
            captureDao.markAttemptState(captureId, CaptureState.FAILED, cause)
            if (retryable) Result.retry() else Result.failure()
        }
    }

    private fun classifyError(raw: String?): Pair<String, Boolean> {
        val msg = raw.orEmpty().lowercase()
        return when {
            "403" in msg || "410" in msg || "expired" in msg ->
                "Expired media link — resend needed" to false
            "decrypt" in msg || "mac" in msg || "hmac" in msg || "sha" in msg ->
                "Decryption failed — integrity check mismatch" to false
            "not connected" in msg || "timeout" in msg || "dns" in msg || "network" in msg || "reset" in msg ->
                "Network interrupted — waiting to retry" to true
            else ->
                "Download failed: ${raw ?: "unknown error"}" to true
        }
    }

    private fun postCaptureNotification(
        captureId: Long,
        chatName: String,
        kind: CaptureKind
    ) {
        val nm = applicationContext.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        val channel = NotificationChannel(
            CHANNEL_CAPTURES,
            "Captured View-Once Media",
            NotificationManager.IMPORTANCE_DEFAULT
        )
        nm.createNotificationChannel(channel)

        val deepLinkIntent = Intent(
            Intent.ACTION_VIEW,
            Uri.parse("viewonce://capture/$captureId"),
            applicationContext,
            MainActivity::class.java
        ).apply {
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }

        val pendingIntent = PendingIntent.getActivity(
            applicationContext,
            captureId.toInt(),
            deepLinkIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        val label = when (kind) {
            CaptureKind.IMAGE -> "Photo archived"
            CaptureKind.VIDEO -> "Video archived"
            CaptureKind.AUDIO -> "Voice message archived"
            CaptureKind.DOC -> "Document archived"
        }

        val notification = NotificationCompat.Builder(applicationContext, CHANNEL_CAPTURES)
            .setSmallIcon(android.R.drawable.ic_menu_gallery)
            .setContentTitle(chatName)
            .setContentText(label)
            .setAutoCancel(true)
            .setContentIntent(pendingIntent)
            .build()

        nm.notify(captureId.toInt() + 10_000, notification)
    }

    companion object {
        private const val KEY_CAPTURE_ID = "capture_id"
        const val CHANNEL_CAPTURES = "viewonce_captures"

        fun enqueue(
            context: Context,
            captureId: Long,
            chatJid: String,
            messageId: String
        ) {
            val uniqueName = "vo_${chatJid.hashCode()}_$messageId"
            val constraints = Constraints.Builder()
                .setRequiredNetworkType(NetworkType.CONNECTED)
                .build()

            val data = Data.Builder()
                .putLong(KEY_CAPTURE_ID, captureId)
                .build()

            val request = OneTimeWorkRequestBuilder<CaptureDownloadWorker>()
                .setConstraints(constraints)
                .setBackoffCriteria(
                    BackoffPolicy.EXPONENTIAL,
                    15L,
                    TimeUnit.SECONDS
                )
                .setInputData(data)
                .build()

            WorkManager.getInstance(context).enqueueUniqueWork(
                uniqueName,
                ExistingWorkPolicy.REPLACE,
                request
            )
        }
    }
}
