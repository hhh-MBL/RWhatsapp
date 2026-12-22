package com.rwhatsapp.viewonce.service

import android.app.Notification
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import android.util.Log
import com.rwhatsapp.viewonce.data.SecurePrefs

/**
 * Optional, user-granted Android NotificationListenerService safety net.
 * When WhatsApp posts a notification (e.g. for an incoming view-once photo/video/voice note),
 * wakes ViewOnceSyncService immediately so the companion socket captures it even after Doze.
 * Uses only official Android notification APIs — never reads WhatsApp's private storage.
 */
class ViewOnceNotificationListener : NotificationListenerService() {

    override fun onNotificationPosted(sbn: StatusBarNotification?) {
        val pkg = sbn?.packageName ?: return
        if (pkg != WHATSAPP_PKG && pkg != WHATSAPP_BUS_PKG) return

        val extras = sbn.notification?.extras ?: return
        val text = (extras.getCharSequence(Notification.EXTRA_TEXT)
            ?: extras.getCharSequence(Notification.EXTRA_BIG_TEXT))?.toString().orEmpty()

        val looksViewOnce = text.contains("photo", ignoreCase = true) ||
            text.contains("video", ignoreCase = true) ||
            text.contains("voice", ignoreCase = true) ||
            text.contains("view once", ignoreCase = true) ||
            text.contains("תמונה", ignoreCase = true) ||
            text.contains("סרטון", ignoreCase = true) ||
            text.contains("הודעה קולית", ignoreCase = true)

        if (!looksViewOnce) return

        val prefs = SecurePrefs(applicationContext)
        if (prefs.isPaired.value) {
            Log.i(TAG, "WhatsApp media notification seen — ensuring sync service is active")
            runCatching { ViewOnceSyncService.start(applicationContext) }
        }
    }

    companion object {
        private const val TAG = "ViewOnceNotifListener"
        private const val WHATSAPP_PKG = "com.whatsapp"
        private const val WHATSAPP_BUS_PKG = "com.whatsapp.w4b"
    }
}
