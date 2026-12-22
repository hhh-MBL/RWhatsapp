package com.rwhatsapp.viewonce.data

import android.content.Context
import android.content.SharedPreferences
import android.system.Os
import androidx.security.crypto.EncryptedSharedPreferences
import androidx.security.crypto.MasterKey
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.io.File

class SecurePrefs(context: Context) {
    private val appContext = context.applicationContext

    private val masterKey = MasterKey.Builder(appContext)
        .setKeyScheme(MasterKey.KeyScheme.AES256_GCM)
        .build()

    private val prefs: SharedPreferences = EncryptedSharedPreferences.create(
        appContext,
        "viewonce_secure_prefs",
        masterKey,
        EncryptedSharedPreferences.PrefKeyEncryptionScheme.AES256_SIV,
        EncryptedSharedPreferences.PrefValueEncryptionScheme.AES256_GCM
    )

    private val _autoArchive = MutableStateFlow(prefs.getBoolean(KEY_AUTO_ARCHIVE, true))
    val autoArchive: StateFlow<Boolean> = _autoArchive.asStateFlow()

    private val _markAsPlayed = MutableStateFlow(prefs.getBoolean(KEY_MARK_AS_PLAYED, false))
    val markAsPlayed: StateFlow<Boolean> = _markAsPlayed.asStateFlow()

    private val _isPaired = MutableStateFlow(prefs.getBoolean(KEY_IS_PAIRED, false))
    val isPaired: StateFlow<Boolean> = _isPaired.asStateFlow()

    private val _exportSubfolder = MutableStateFlow(
        prefs.getString(KEY_EXPORT_SUBFOLDER, "ViewOnce") ?: "ViewOnce"
    )
    val exportSubfolder: StateFlow<String> = _exportSubfolder.asStateFlow()

    @Volatile
    private var cachedCaptureSinceMs: Long = 0L

    val captureSinceMs: Long
        get() {
            val cached = cachedCaptureSinceMs
            if (cached > 0L) return cached
            synchronized(this) {
                val again = cachedCaptureSinceMs
                if (again > 0L) return again
                val stored = prefs.getLong(KEY_CAPTURE_SINCE_MS, 0L)
                val value = if (stored > 0L) {
                    stored
                } else {
                    System.currentTimeMillis().also { now ->
                        prefs.edit().putLong(KEY_CAPTURE_SINCE_MS, now).apply()
                    }
                }
                cachedCaptureSinceMs = value
                return value
            }
        }

    fun resetCaptureSinceNow() {
        val now = System.currentTimeMillis()
        synchronized(this) {
            prefs.edit().putLong(KEY_CAPTURE_SINCE_MS, now).apply()
            cachedCaptureSinceMs = now
        }
    }

    fun setAutoArchive(enabled: Boolean) {
        prefs.edit().putBoolean(KEY_AUTO_ARCHIVE, enabled).apply()
        _autoArchive.value = enabled
    }

    fun setMarkAsPlayed(enabled: Boolean) {
        prefs.edit().putBoolean(KEY_MARK_AS_PLAYED, enabled).apply()
        _markAsPlayed.value = enabled
    }

    fun setPaired(paired: Boolean) {
        prefs.edit().putBoolean(KEY_IS_PAIRED, paired).apply()
        _isPaired.value = paired
    }

    fun setExportSubfolder(folder: String) {
        val clean = folder.trim().ifEmpty { "ViewOnce" }
        prefs.edit().putString(KEY_EXPORT_SUBFOLDER, clean).apply()
        _exportSubfolder.value = clean
    }

    fun sessionDbFile(): File {
        val dir = File(appContext.filesDir, "session").apply { mkdirs() }
        val db = File(dir, "rwhatsapp_companion.db")
        enforce0600(dir, 448) // 0700 on dir
        if (db.exists()) enforce0600(db, 384) // 0600 on file
        return db
    }

    fun mediaDir(): File {
        return File(appContext.filesDir, "media").apply {
            mkdirs()
            enforce0600(this, 448)
        }
    }

    fun clearSession() {
        prefs.edit().putBoolean(KEY_IS_PAIRED, false).apply()
        _isPaired.value = false
    }

    private fun enforce0600(file: File, mode: Int) {
        runCatching { Os.chmod(file.absolutePath, mode) }
    }

    companion object {
        private const val KEY_AUTO_ARCHIVE = "auto_archive"
        private const val KEY_MARK_AS_PLAYED = "mark_as_played"
        private const val KEY_IS_PAIRED = "is_paired"
        private const val KEY_EXPORT_SUBFOLDER = "export_subfolder"
        private const val KEY_CAPTURE_SINCE_MS = "capture_since_ms"
    }
}
