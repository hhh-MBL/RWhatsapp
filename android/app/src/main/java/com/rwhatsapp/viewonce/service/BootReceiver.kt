package com.rwhatsapp.viewonce.service

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import com.rwhatsapp.viewonce.data.SecurePrefs

class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val action = intent.action ?: return
        if (action == Intent.ACTION_BOOT_COMPLETED || action == Intent.ACTION_MY_PACKAGE_REPLACED) {
            val prefs = SecurePrefs(context)
            if (prefs.isPaired.value) {
                ViewOnceSyncService.start(context)
            }
        }
    }
}
