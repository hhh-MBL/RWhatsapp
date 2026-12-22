package com.rwhatsapp.viewonce

import android.app.Application
import coil.ImageLoader
import coil.ImageLoaderFactory
import coil.disk.DiskCache
import coil.memory.MemoryCache
import com.rwhatsapp.viewonce.core.ViewOnceBridge
import com.rwhatsapp.viewonce.data.AppDatabase
import com.rwhatsapp.viewonce.data.SecurePrefs
import com.rwhatsapp.viewonce.service.ViewOnceSyncService

class ViewOnceApp : Application(), ImageLoaderFactory {
    lateinit var securePrefs: SecurePrefs
        private set
    lateinit var database: AppDatabase
        private set
    lateinit var bridge: ViewOnceBridge
        private set

    override fun onCreate() {
        super.onCreate()
        securePrefs = SecurePrefs(this)
        database = AppDatabase.get(this)
        bridge = ViewOnceBridge(this, database, securePrefs)

        if (securePrefs.isPaired.value) {
            ViewOnceSyncService.start(this)
        }
    }

    override fun newImageLoader(): ImageLoader {
        return ImageLoader.Builder(this)
            .memoryCache {
                MemoryCache.Builder(this)
                    .maxSizePercent(0.25)
                    .build()
            }
            .diskCache {
                DiskCache.Builder()
                    .directory(cacheDir.resolve("image_cache"))
                    .maxSizeBytes(128L * 1024 * 1024)
                    .build()
            }
            .respectCacheHeaders(false)
            .allowRgb565(true)
            .crossfade(false)
            .build()
    }
}
