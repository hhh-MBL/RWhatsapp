package com.rwhatsapp.viewonce.service

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import com.rwhatsapp.viewonce.MainActivity
import com.rwhatsapp.viewonce.ViewOnceApp
import com.rwhatsapp.viewonce.data.AppDatabase
import com.rwhatsapp.viewonce.worker.CaptureDownloadWorker
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.launch
import uniffi.rwhatsapp_android_ffi.ConnectionState

class ViewOnceSyncService : Service() {

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    override fun onCreate() {
        super.onCreate()
        ensureChannel()
        val notification = buildNotification(ConnectionState.CONNECTING, 0)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(
                NOTIFICATION_ID,
                notification,
                ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
            )
        } else {
            startForeground(NOTIFICATION_ID, notification)
        }

        val app = application as ViewOnceApp
        val db = AppDatabase.get(this)

        scope.launch {
            if (app.securePrefs.isPaired.value) {
                runCatching { app.bridge.connect() }
                // Re-arm any pending/failed captures on service startup (e.g. after reboot or force-stop).
                val incomplete = db.captureDao().listIncomplete()
                for (item in incomplete) {
                    CaptureDownloadWorker.enqueue(this@ViewOnceSyncService, item.id, item.chatJid, item.messageId)
                }
            }
        }

        scope.launch {
            combine(
                app.bridge.connectionState,
                db.captureDao().observePendingCount()
            ) { state, pending -> state to pending }
                .collect { (state, pending) ->
                    val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
                    nm.notify(NOTIFICATION_ID, buildNotification(state, pending))
                }
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        return START_STICKY
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onDestroy() {
        scope.cancel()
        super.onDestroy()
    }

    private fun ensureChannel() {
        val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        val channel = NotificationChannel(
            CHANNEL_ID,
            "ViewOnce Companion Sync",
            NotificationManager.IMPORTANCE_LOW
        ).apply {
            description = "Keeps the WhatsApp companion link active for view-once archiving"
        }
        nm.createNotificationChannel(channel)
    }

    private fun buildNotification(state: ConnectionState, pendingCount: Int): Notification {
        val intent = Intent(this, MainActivity::class.java)
        val pi = PendingIntent.getActivity(
            this,
            0,
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        val stateText = when (state) {
            ConnectionState.CONNECTED, ConnectionState.PAIRED -> "Connected"
            ConnectionState.CONNECTING -> "Connecting…"
            ConnectionState.DISCONNECTED -> "Disconnected"
            ConnectionState.LOGGED_OUT -> "Logged out"
        }
        val content = if (pendingCount > 0) {
            "$stateText · $pendingCount pending download(s)"
        } else {
            "$stateText · Auto-archiving view-once media"
        }

        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.stat_notify_sync)
            .setContentTitle("ViewOnce Companion")
            .setContentText(content)
            .setOngoing(true)
            .setPriority(NotificationCompat.PRIORITY_LOW)
            .setContentIntent(pi)
            .build()
    }

    companion object {
        const val CHANNEL_ID = "viewonce_sync_service"
        const val NOTIFICATION_ID = 1001

        fun start(context: Context) {
            val intent = Intent(context, ViewOnceSyncService::class.java)
            context.startForegroundService(intent)
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, ViewOnceSyncService::class.java))
        }
    }
}
