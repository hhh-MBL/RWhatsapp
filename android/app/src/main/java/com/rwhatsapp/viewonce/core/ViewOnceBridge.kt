package com.rwhatsapp.viewonce.core

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.util.Base64
import android.util.Log
import androidx.core.app.NotificationCompat
import com.rwhatsapp.viewonce.MainActivity
import com.rwhatsapp.viewonce.data.AppDatabase
import com.rwhatsapp.viewonce.data.CaptureEntity
import com.rwhatsapp.viewonce.data.CaptureExtrasEntity
import com.rwhatsapp.viewonce.data.CaptureKind
import com.rwhatsapp.viewonce.data.CaptureState
import com.rwhatsapp.viewonce.data.ChatEntity
import com.rwhatsapp.viewonce.data.SecurePrefs
import com.rwhatsapp.viewonce.delivery.DeliveryHelper
import com.rwhatsapp.viewonce.service.ViewOnceSyncService
import com.rwhatsapp.viewonce.worker.CaptureDownloadWorker
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.channelFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.rwhatsapp_android_ffi.ConnectionState
import uniffi.rwhatsapp_android_ffi.MediaDownloadRequest
import uniffi.rwhatsapp_android_ffi.MediaDownloadResult
import uniffi.rwhatsapp_android_ffi.MediaKindFfi
import uniffi.rwhatsapp_android_ffi.PairResult
import uniffi.rwhatsapp_android_ffi.QrFrame
import uniffi.rwhatsapp_android_ffi.RecoveryResult
import uniffi.rwhatsapp_android_ffi.Session
import uniffi.rwhatsapp_android_ffi.ViewOnceArrivedEvent
import uniffi.rwhatsapp_android_ffi.ViewOnceCore
import uniffi.rwhatsapp_android_ffi.ViewOnceEventListener
import java.io.File
import java.security.MessageDigest

class ViewOnceBridge(
    private val context: Context,
    private val db: AppDatabase,
    private val securePrefs: SecurePrefs
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    private val _connectionState = MutableStateFlow(ConnectionState.DISCONNECTED)
    val connectionState: StateFlow<ConnectionState> = _connectionState.asStateFlow()

    private val _stateDetail = MutableStateFlow<String?>(null)
    val stateDetail: StateFlow<String?> = _stateDetail.asStateFlow()

    private val _recoveryProgress = MutableStateFlow<String?>(null)
    val recoveryProgress: StateFlow<String?> = _recoveryProgress.asStateFlow()

    private val _pairResult = MutableSharedFlow<PairResult>(
        replay = 0,
        extraBufferCapacity = 4,
        onBufferOverflow = BufferOverflow.DROP_OLDEST
    )
    val pairResult: SharedFlow<PairResult> = _pairResult.asSharedFlow()

    private val _qrFrames = MutableSharedFlow<QrFrame>(
        replay = 1,
        extraBufferCapacity = 4,
        onBufferOverflow = BufferOverflow.DROP_OLDEST
    )

    @Volatile
    private var core: ViewOnceCore? = null
    private val initLock = Any()

    @Volatile
    private var cancelRecoveryRequested = false

    fun cancelRecovery() {
        cancelRecoveryRequested = true
    }

    init {
        scope.launch {
            runCatching {
                val since = securePrefs.captureSinceMs
                val purgedStubs = db.captureDao().deleteAllStubs()
                val purgedChats = db.chatDao().deleteOrphanChats()
                if (purgedStubs > 0 || purgedChats > 0) {
                    Log.i(TAG, "Purged $purgedStubs historical stubs and $purgedChats orphan chats (captureSinceMs=$since)")
                }
            }.onFailure { err ->
                Log.w(TAG, "Startup stub cleanup failed: ${err.message}")
            }
        }
    }

    private val listener = object : ViewOnceEventListener {
        override fun onViewOnceArrived(event: ViewOnceArrivedEvent) {
            scope.launch { handleViewOnceArrived(event) }
        }

        override fun onStateChanged(state: ConnectionState, detail: String?) {
            _connectionState.value = state
            _stateDetail.value = detail
            if (state == ConnectionState.PAIRED) {
                securePrefs.setPaired(true)
            } else if (state == ConnectionState.LOGGED_OUT) {
                securePrefs.clearSession()
            }
        }

        override fun onPairResult(result: PairResult) {
            if (result.success) {
                securePrefs.setPaired(true)
                ViewOnceSyncService.start(context)
            }
            _pairResult.tryEmit(result)
        }

        override fun onQrFrame(frame: QrFrame) {
            _qrFrames.tryEmit(frame)
        }
    }

    private fun ensureCore(): ViewOnceCore {
        core?.let { return it }
        synchronized(initLock) {
            core?.let { return it }
            val dbPath = securePrefs.sessionDbFile().absolutePath
            return ViewOnceCore(dbPath, listener).also { core = it }
        }
    }

    suspend fun pairWithCode(phone: String): Session = withContext(Dispatchers.IO) {
        ensureCore().pairWithCode(phone)
    }

    fun pairWithQr(): Flow<QrFrame> = channelFlow {
        val job = launch(Dispatchers.IO) {
            ensureCore().startQrPairing()
        }
        _qrFrames.collect { frame ->
            send(frame)
        }
        job.join()
    }

    suspend fun connect() = withContext(Dispatchers.IO) {
        ensureCore().connect()
    }

    suspend fun disconnect() = withContext(Dispatchers.IO) {
        core?.disconnect()
    }

    suspend fun logout(purgeCaptures: Boolean) = withContext(Dispatchers.IO) {
        ViewOnceSyncService.stop(context)
        core?.logout()
        securePrefs.clearSession()
        securePrefs.resetCaptureSinceNow()
        if (purgeCaptures) {
            db.captureDao().deleteAll()
            db.chatDao().deleteAll()
            securePrefs.mediaDir().listFiles()?.forEach { it.delete() }
        }
    }

    suspend fun sendPlayedReceipt(chatJid: String, msgId: String) = withContext(Dispatchers.IO) {
        ensureCore().sendPlayedReceipt(chatJid, msgId)
    }

    suspend fun requestResend(chatJid: String, msgId: String): String? = withContext(Dispatchers.IO) {
        ensureCore().requestResend(chatJid, msgId)
    }

    suspend fun downloadMediaById(
        chatJid: String,
        msgId: String,
        destPath: String
    ): MediaDownloadResult = withContext(Dispatchers.IO) {
        ensureCore().downloadMediaById(chatJid, msgId, destPath)
    }

    suspend fun recoverViewOnce(capture: CaptureEntity): RecoveryResult = withContext(Dispatchers.IO) {
        val ext = DeliveryHelper.defaultExt(capture.kind)
        val destFile = File(securePrefs.mediaDir(), "capture_${capture.id}.$ext")
        val result = ensureCore().recoverViewOnce(
            capture.chatJid,
            capture.messageId,
            destFile.absolutePath
        )
        when (result) {
            is RecoveryResult.Recovered -> {
                val uri = DeliveryHelper.saveToMediaStore(
                    context = context,
                    localPath = destFile.absolutePath,
                    mime = capture.mime,
                    kind = capture.kind,
                    subfolder = securePrefs.exportSubfolder.value
                )
                db.captureDao().markStored(
                    id = capture.id,
                    localPath = destFile.absolutePath,
                    mediaStoreUri = uri?.toString(),
                    sha256 = result.sha256Hex,
                    sizeBytes = result.sizeBytes.toLong()
                )
            }
            is RecoveryResult.ResendRequested -> {
                db.captureDao().markAttemptState(
                    capture.id,
                    CaptureState.STUB,
                    "PDO sent — awaiting phone reply"
                )
            }
        }
        result
    }

    suspend fun recoverAllStubs(maxBatch: Int = 25): Pair<Int, Int> = withContext(Dispatchers.IO) {
        if (maxBatch <= 0) return@withContext 0 to 0
        cancelRecoveryRequested = false
        val stubs = db.captureDao().listUnrequestedRecoverable(maxBatch)
            .filter { it.error?.contains("PDO sent", ignoreCase = true) != true }
        if (stubs.isEmpty()) {
            _recoveryProgress.value = null
            return@withContext 0 to 0
        }
        var recovered = 0
        var asked = 0
        try {
            for ((idx, cap) in stubs.withIndex()) {
                if (cancelRecoveryRequested) break
                _recoveryProgress.value = "Asking phone ${idx + 1}/${stubs.size} (batch)…"
                runCatching { recoverViewOnce(cap) }
                    .onSuccess { res ->
                        when (res) {
                            is RecoveryResult.Recovered -> recovered++
                            is RecoveryResult.ResendRequested -> asked++
                        }
                    }
                    .onFailure { err ->
                        db.captureDao().markAttemptState(
                            cap.id,
                            CaptureState.STUB,
                            err.message ?: "Request failed"
                        )
                    }
                if (cancelRecoveryRequested) break
                if (idx < stubs.lastIndex) delay(600)
            }
        } finally {
            cancelRecoveryRequested = false
            _recoveryProgress.value = null
        }
        recovered to asked
    }

    suspend fun scanAllChatsForViewOnce(): Int = 0

    suspend fun backfillAllChats(countPerChat: UInt = 50u): Int = withContext(Dispatchers.IO) {
        val chats = runCatching { ensureCore().listAllChats() }
            .getOrElse {
                // Fallback to archive DB chats if session isn't hydrated yet.
                db.chatDao().listAll().map { uniffi.rwhatsapp_android_ffi.ChatSummary(it.jid, it.displayName) }
            }
        var synced = 0
        chats.forEachIndexed { idx, chat ->
            _recoveryProgress.value = "Pulling history ${idx + 1}/${chats.size}…"
            runCatching { ensureCore().backfillHistory(chat.jid, countPerChat) }
                .onSuccess { synced++ }
            if (idx < chats.lastIndex) delay(400)
        }
        // Re-scan the entire companion DB so newly fetched view-once messages appear immediately.
        _recoveryProgress.value = "Scanning newly fetched history…"
        runCatching { ensureCore().scanAllViewOnce() }.getOrNull()?.forEach { ev ->
            handleViewOnceArrived(ev)
        }
        _recoveryProgress.value = null
        synced
    }

    suspend fun downloadAndDecryptMedia(
        req: MediaDownloadRequest,
        destPath: String
    ): MediaDownloadResult = withContext(Dispatchers.IO) {
        ensureCore().downloadAndDecryptMedia(req, destPath)
    }

    private suspend fun handleViewOnceArrived(event: ViewOnceArrivedEvent): Boolean {
        if (event.isStub) return false
        if (event.timestampMs < securePrefs.captureSinceMs - 60_000L) return false

        val captureDao = db.captureDao()
        val chatDao = db.chatDao()

        val displayName = event.chatName?.takeIf { it.isNotBlank() }
            ?: event.senderName?.takeIf { it.isNotBlank() }
            ?: redactJid(event.chatJid)

        chatDao.insertIgnore(ChatEntity(jid = event.chatJid, displayName = displayName))
        if (!event.chatName.isNullOrBlank()) {
            chatDao.updateName(event.chatJid, event.chatName!!)
        }

        // Dedupe on (chat_jid, message_id); never re-download a STORED row,
        // and never overwrite/spam an already-indexed STUB with another STUB.
        val existing = captureDao.findByKey(event.chatJid, event.messageId)
        if (existing != null) {
            if (existing.state == CaptureState.STORED) return false
            if (event.isStub && (existing.state == CaptureState.STUB || existing.state == CaptureState.PENDING)) {
                return false
            }
        }

        val kind = when (event.kind) {
            MediaKindFfi.IMAGE -> CaptureKind.IMAGE
            MediaKindFfi.VIDEO -> CaptureKind.VIDEO
            MediaKindFfi.AUDIO -> CaptureKind.AUDIO
            MediaKindFfi.DOC -> CaptureKind.DOC
        }

        val initialState = if (event.isStub) CaptureState.STUB else CaptureState.PENDING
        val isNewRow = existing == null
        val insertedId = if (existing == null) {
            captureDao.insertIgnore(
                CaptureEntity(
                    chatJid = event.chatJid,
                    messageId = event.messageId,
                    kind = kind,
                    mime = event.mimeType,
                    sizeBytes = 0L,
                    ts = event.timestampMs,
                    state = initialState,
                    error = if (event.isStub) "Resend needed from phone" else null
                )
            )
        } else {
            // Upgrade an existing STUB/FAILED row now that keys arrived!
            if (!event.isStub) {
                captureDao.markAttemptState(existing.id, CaptureState.PENDING, null)
            }
            existing.id
        }

        if (insertedId <= 0L) return false

        val dl = event.downloadRequest
        captureDao.upsertExtras(
            CaptureExtrasEntity(
                captureId = insertedId,
                durationSecs = event.durationSecs?.toInt(),
                waveform = event.waveform,
                directPath = dl?.directPath,
                mediaKeyB64 = dl?.mediaKey?.let { Base64.encodeToString(it, Base64.NO_WRAP) },
                fileEncSha256B64 = dl?.fileEncSha256?.let { Base64.encodeToString(it, Base64.NO_WRAP) },
                fileSha256B64 = dl?.fileSha256?.let { Base64.encodeToString(it, Base64.NO_WRAP) },
                staticUrl = dl?.staticUrl,
                fileLength = dl?.fileLength?.toLong() ?: 0L
            )
        )

        if (event.isStub || !securePrefs.autoArchive.value) {
            Log.i(TAG, "Indexed view-once ${redactJid(event.chatJid)} state=$initialState")
            return isNewRow
        }

        val inlineBytes = event.inlineBytes
        if (inlineBytes != null && inlineBytes.isNotEmpty()) {
            val ext = DeliveryHelper.defaultExt(kind)
            val destFile = File(securePrefs.mediaDir(), "capture_$insertedId.$ext")
            destFile.writeBytes(inlineBytes)
            val shaHex = MessageDigest.getInstance("SHA-256")
                .digest(inlineBytes)
                .joinToString("") { "%02x".format(it) }
            val uri = DeliveryHelper.saveToMediaStore(
                context = context,
                localPath = destFile.absolutePath,
                mime = event.mimeType,
                kind = kind,
                subfolder = securePrefs.exportSubfolder.value
            )
            captureDao.markStored(
                id = insertedId,
                localPath = destFile.absolutePath,
                mediaStoreUri = uri?.toString(),
                sha256 = shaHex,
                sizeBytes = inlineBytes.size.toLong()
            )
            if (securePrefs.markAsPlayed.value) {
                runCatching { sendPlayedReceipt(event.chatJid, event.messageId) }
            }
            val chat = chatDao.getByJid(event.chatJid)
            if (chat?.notifyEnabled != false) {
                postInlineNotification(insertedId, displayName, kind)
            }
        } else {
            CaptureDownloadWorker.enqueue(
                context = context,
                captureId = insertedId,
                chatJid = event.chatJid,
                messageId = event.messageId
            )
        }
        return isNewRow
    }

    private fun postInlineNotification(captureId: Long, chatName: String, kind: CaptureKind) {
        val nm = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        nm.createNotificationChannel(
            NotificationChannel(
                CaptureDownloadWorker.CHANNEL_CAPTURES,
                "Captured View-Once Media",
                NotificationManager.IMPORTANCE_DEFAULT
            )
        )
        val deepLinkIntent = Intent(
            Intent.ACTION_VIEW,
            Uri.parse("viewonce://capture/$captureId"),
            context,
            MainActivity::class.java
        ).apply {
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val pi = PendingIntent.getActivity(
            context,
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
        val n = NotificationCompat.Builder(context, CaptureDownloadWorker.CHANNEL_CAPTURES)
            .setSmallIcon(android.R.drawable.ic_menu_gallery)
            .setContentTitle(chatName)
            .setContentText(label)
            .setAutoCancel(true)
            .setContentIntent(pi)
            .build()
        nm.notify(captureId.toInt() + 10_000, n)
    }

    private fun redactJid(jid: String): String {
        val parts = jid.split("@")
        if (parts.size != 2) return "[redacted]"
        val tail = parts[0].takeLast(4)
        return "***$tail@${parts[1]}"
    }

    companion object {
        private const val TAG = "ViewOnceBridge"
    }
}
