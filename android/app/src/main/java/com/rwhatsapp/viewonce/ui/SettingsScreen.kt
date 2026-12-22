package com.rwhatsapp.viewonce.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.rwhatsapp.viewonce.data.ChatEntity

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SettingsScreen(
    autoArchive: Boolean,
    markAsPlayed: Boolean,
    exportSubfolder: String,
    totalStoredBytes: Long,
    chats: List<ChatEntity>,
    onToggleAutoArchive: (Boolean) -> Unit,
    onToggleMarkAsPlayed: (Boolean) -> Unit,
    onChangeExportSubfolder: (String) -> Unit,
    onToggleChatNotify: (String, Boolean) -> Unit,
    onOpenNotificationAccess: () -> Unit,
    onLogout: (Boolean) -> Unit,
    onBack: () -> Unit
) {
    var folderDraft by remember(exportSubfolder) { mutableStateOf(exportSubfolder) }
    var showLogoutDialog by remember { mutableStateOf(false) }
    var purgeOnLogout by remember { mutableStateOf(false) }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("Settings") },
                navigationIcon = {
                    IconButton(onClick = onBack) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back")
                    }
                }
            )
        }
    ) { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .padding(16.dp)
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(16.dp)
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text("Auto-archive view-once", style = MaterialTheme.typography.titleMedium)
                    Text(
                        "Automatically download and decrypt incoming view-once media",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                }
                Switch(checked = autoArchive, onCheckedChange = onToggleAutoArchive)
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text("Mark as played", style = MaterialTheme.typography.titleMedium)
                    Text(
                        "Off by default so your primary phone keeps its own copy",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                }
                Switch(checked = markAsPlayed, onCheckedChange = onToggleMarkAsPlayed)
            }

            HorizontalDivider()

            Text("Export Subfolder", style = MaterialTheme.typography.titleMedium)
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                OutlinedTextField(
                    value = folderDraft,
                    onValueChange = { folderDraft = it },
                    singleLine = true,
                    modifier = Modifier.weight(1f),
                    label = { Text("Pictures/<folder>, Movies/<folder>") }
                )
                OutlinedButton(onClick = { onChangeExportSubfolder(folderDraft) }) {
                    Text("Apply")
                }
            }

            Text(
                text = "Archive storage used: ${formatBytes(totalStoredBytes)}",
                style = MaterialTheme.typography.bodyMedium
            )

            HorizontalDivider()

            OutlinedButton(
                onClick = onOpenNotificationAccess,
                modifier = Modifier.fillMaxWidth()
            ) {
                Text("Enable notification safety net")
            }

            if (chats.isNotEmpty()) {
                HorizontalDivider()
                Text("Per-chat notifications", style = MaterialTheme.typography.titleMedium)
                chats.forEach { chat ->
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Text(
                            text = chat.displayName,
                            style = MaterialTheme.typography.bodyMedium,
                            modifier = Modifier.weight(1f)
                        )
                        Switch(
                            checked = chat.notifyEnabled,
                            onCheckedChange = { enabled -> onToggleChatNotify(chat.jid, enabled) }
                        )
                    }
                }
            }

            HorizontalDivider()

            Button(
                onClick = { showLogoutDialog = true },
                colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.error),
                modifier = Modifier.fillMaxWidth()
            ) {
                Text("Log out & unlink device")
            }
        }
    }

    if (showLogoutDialog) {
        AlertDialog(
            onDismissRequest = { showLogoutDialog = false },
            title = { Text("Log out?") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("This disconnects the companion session and wipes WhatsApp credentials.")
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(
                            checked = purgeOnLogout,
                            onCheckedChange = { purgeOnLogout = it }
                        )
                        Text("Also purge archived captures from this device")
                    }
                }
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        showLogoutDialog = false
                        onLogout(purgeOnLogout)
                    }
                ) {
                    Text("Log out")
                }
            },
            dismissButton = {
                TextButton(onClick = { showLogoutDialog = false }) {
                    Text("Cancel")
                }
            }
        )
    }
}

private fun formatBytes(bytes: Long): String = when {
    bytes < 1024 -> "$bytes B"
    bytes < 1024 * 1024 -> "${bytes / 1024} KB"
    else -> String.format("%.1f MB", bytes / (1024.0 * 1024.0))
}
