package com.rwhatsapp.viewonce

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.core.content.ContextCompat
import androidx.navigation.NavType
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.rememberNavController
import androidx.navigation.navArgument
import com.rwhatsapp.viewonce.delivery.DeliveryHelper
import com.rwhatsapp.viewonce.service.ViewOnceSyncService
import com.rwhatsapp.viewonce.ui.CaptureGridScreen
import com.rwhatsapp.viewonce.ui.PairingScreen
import com.rwhatsapp.viewonce.ui.SettingsScreen
import com.rwhatsapp.viewonce.ui.ViewerScreen
import com.rwhatsapp.viewonce.worker.CaptureDownloadWorker
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity() {

    private var deepLinkCaptureId by mutableStateOf<Long?>(null)

    private val requestNotificationPerm = registerForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) { /* handled gracefully */ }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        handleDeepLink(intent)

        val app = application as ViewOnceApp

        setContent {
            MaterialTheme {
                val navController = rememberNavController()
                val scope = rememberCoroutineScope()

                val isPaired by app.securePrefs.isPaired.collectAsState()
                val autoArchive by app.securePrefs.autoArchive.collectAsState()
                val markAsPlayed by app.securePrefs.markAsPlayed.collectAsState()
                val exportSubfolder by app.securePrefs.exportSubfolder.collectAsState()
                val connectionState by app.bridge.connectionState.collectAsState()

                val captures by app.database.captureDao().observeActive().collectAsState(initial = emptyList())
                val chats by app.database.chatDao().observeAll().collectAsState(initial = emptyList())
                val pendingCount by app.database.captureDao().observePendingCount().collectAsState(initial = 0)
                val totalStoredBytes by app.database.captureDao().observeTotalStoredBytes().collectAsState(initial = 0L)

                var filterChatJid by remember { mutableStateOf<String?>(null) }
                var showBatteryRationale by remember { mutableStateOf(false) }

                LaunchedEffect(Unit) {
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                        val granted = ContextCompat.checkSelfPermission(
                            this@MainActivity,
                            Manifest.permission.POST_NOTIFICATIONS
                        ) == PackageManager.PERMISSION_GRANTED
                        if (!granted) {
                            requestNotificationPerm.launch(Manifest.permission.POST_NOTIFICATIONS)
                        }
                    }
                    val pm = getSystemService(POWER_SERVICE) as PowerManager
                    if (!pm.isIgnoringBatteryOptimizations(packageName)) {
                        showBatteryRationale = true
                    }
                }

                LaunchedEffect(deepLinkCaptureId, isPaired) {
                    val target = deepLinkCaptureId
                    if (target != null && isPaired) {
                        deepLinkCaptureId = null
                        navController.navigate("viewer/$target")
                    }
                }

                if (showBatteryRationale) {
                    AlertDialog(
                        onDismissRequest = { showBatteryRationale = false },
                        title = { Text("Keep archiving in background") },
                        text = {
                            Text(
                                "Allow ViewOnce Companion to ignore battery optimizations so incoming view-once media is downloaded immediately even when the screen is off."
                            )
                        },
                        confirmButton = {
                            TextButton(onClick = {
                                showBatteryRationale = false
                                val i = Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS).apply {
                                    data = Uri.parse("package:$packageName")
                                }
                                startActivity(i)
                            }) {
                                Text("Allow")
                            }
                        },
                        dismissButton = {
                            TextButton(onClick = { showBatteryRationale = false }) {
                                Text("Later")
                            }
                        }
                    )
                }

                val startDest = if (isPaired) "grid" else "pair"
                NavHost(navController = navController, startDestination = startDest) {
                    composable("pair") {
                        PairingScreen(
                            bridge = app.bridge,
                            onPaired = {
                                ViewOnceSyncService.start(this@MainActivity)
                                navController.navigate("grid") {
                                    popUpTo("pair") { inclusive = true }
                                }
                            }
                        )
                    }

                    composable("grid") {
                        CaptureGridScreen(
                            captures = captures,
                            connectionState = connectionState,
                            pendingCount = pendingCount,
                            filterChatJid = filterChatJid,
                            onClearFilter = { filterChatJid = null },
                            onOpenCapture = { id -> navController.navigate("viewer/$id") },
                            onRetryDownload = { item ->
                                CaptureDownloadWorker.enqueue(
                                    this@MainActivity,
                                    item.capture.id,
                                    item.capture.chatJid,
                                    item.capture.messageId
                                )
                            },
                            onOpenSettings = { navController.navigate("settings") }
                        )
                    }

                    composable(
                        route = "viewer/{captureId}",
                        arguments = listOf(navArgument("captureId") { type = NavType.LongType })
                    ) { backStack ->
                        val id = backStack.arguments?.getLong("captureId") ?: -1L
                        ViewerScreen(
                            captures = captures,
                            initialCaptureId = id,
                            onBack = { navController.popBackStack() },
                            onRevealInChat = { chatJid ->
                                filterChatJid = chatJid
                                navController.popBackStack("grid", inclusive = false)
                            },
                            onSave = { capture ->
                                val path = capture.localPath ?: return@ViewerScreen
                                val uri = DeliveryHelper.saveToMediaStore(
                                    this@MainActivity,
                                    path,
                                    capture.mime,
                                    capture.kind,
                                    exportSubfolder
                                )
                                if (uri != null) {
                                    scope.launch {
                                        app.database.captureDao().updateMediaStoreUri(capture.id, uri.toString())
                                    }
                                }
                                Toast.makeText(
                                    this@MainActivity,
                                    if (uri != null) "Saved to $exportSubfolder" else "Save failed",
                                    Toast.LENGTH_SHORT
                                ).show()
                            },
                            onCopy = { capture ->
                                val ok = DeliveryHelper.copyToClipboard(this@MainActivity, capture)
                                Toast.makeText(
                                    this@MainActivity,
                                    if (ok) "Copied to clipboard" else "Copy failed",
                                    Toast.LENGTH_SHORT
                                ).show()
                            },
                            onShare = { capture ->
                                DeliveryHelper.shareCapture(this@MainActivity, capture)
                            },
                            onOpenExternal = { capture ->
                                DeliveryHelper.openExternal(this@MainActivity, capture)
                            }
                        )
                    }

                    composable("settings") {
                        SettingsScreen(
                            autoArchive = autoArchive,
                            markAsPlayed = markAsPlayed,
                            exportSubfolder = exportSubfolder,
                            totalStoredBytes = totalStoredBytes,
                            chats = chats,
                            onToggleAutoArchive = { app.securePrefs.setAutoArchive(it) },
                            onToggleMarkAsPlayed = { app.securePrefs.setMarkAsPlayed(it) },
                            onChangeExportSubfolder = { app.securePrefs.setExportSubfolder(it) },
                            onToggleChatNotify = { jid, enabled ->
                                scope.launch { app.database.chatDao().setNotifyEnabled(jid, enabled) }
                            },
                            onOpenNotificationAccess = {
                                startActivity(Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS))
                            },
                            onLogout = { purge ->
                                scope.launch {
                                    app.bridge.logout(purge)
                                    navController.navigate("pair") {
                                        popUpTo(0) { inclusive = true }
                                    }
                                }
                            },
                            onBack = { navController.popBackStack() }
                        )
                    }
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleDeepLink(intent)
    }

    private fun handleDeepLink(intent: Intent?) {
        val data = intent?.data ?: return
        if (data.scheme == "viewonce" && data.host == "capture") {
            deepLinkCaptureId = data.lastPathSegment?.toLongOrNull()
        }
    }
}
