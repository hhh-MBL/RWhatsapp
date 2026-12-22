package com.rwhatsapp.viewonce.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.AudioFile
import androidx.compose.material.icons.filled.Description
import androidx.compose.material.icons.filled.ErrorOutline
import androidx.compose.material.icons.filled.PlayCircleOutline
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import coil.compose.AsyncImage
import coil.request.ImageRequest
import coil.size.Precision
import com.rwhatsapp.viewonce.data.CaptureKind
import com.rwhatsapp.viewonce.data.CaptureState
import com.rwhatsapp.viewonce.data.CaptureWithDetails
import uniffi.rwhatsapp_android_ffi.ConnectionState
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun CaptureGridScreen(
    captures: List<CaptureWithDetails>,
    connectionState: ConnectionState,
    pendingCount: Int,
    filterChatJid: String?,
    onClearFilter: () -> Unit,
    onOpenCapture: (Long) -> Unit,
    onRetryDownload: (CaptureWithDetails) -> Unit,
    onOpenSettings: () -> Unit
) {
    val locale = Locale.getDefault()
    val dateFmt = remember(locale) { SimpleDateFormat("MMM d, yyyy", locale) }

    val visible = remember(captures, filterChatJid) {
        captures.filter { item ->
            item.capture.state != CaptureState.STUB &&
                (filterChatJid == null || item.capture.chatJid == filterChatJid)
        }
    }

    val grouped = remember(visible, dateFmt) {
        visible.groupBy { item ->
            val chatTitle = item.chat?.displayName ?: item.capture.chatJid
            val dateStr = dateFmt.format(Date(item.capture.ts))
            "$chatTitle · $dateStr"
        }
    }

    Scaffold(
        topBar = {
            TopAppBar(
                title = {
                    Column {
                        Text("ViewOnce Archive")
                        Text(
                            text = statusSubtitle(connectionState, pendingCount),
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                    }
                },
                actions = {
                    IconButton(onClick = onOpenSettings) {
                        Icon(Icons.Default.Settings, contentDescription = "Settings")
                    }
                }
            )
        }
    ) { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
        ) {
            if (filterChatJid != null) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 12.dp, vertical = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween
                ) {
                    AssistChip(
                        onClick = onClearFilter,
                        label = { Text("Filtered to chat · Tap to show all") }
                    )
                }
            }

            if (visible.isEmpty()) {
                Box(
                    modifier = Modifier.fillMaxSize(),
                    contentAlignment = Alignment.Center
                ) {
                    Column(
                        horizontalAlignment = Alignment.CenterHorizontally,
                        modifier = Modifier.padding(32.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp)
                    ) {
                        Text(
                            text = "Ready for new view-once media",
                            style = MaterialTheme.typography.titleMedium,
                            textAlign = TextAlign.Center
                        )
                        Text(
                            text = "\u200EAny new view-once photo, video, voice note, or document sent from now on will be saved here automatically.\u200E",
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            textAlign = TextAlign.Center
                        )
                    }
                }
            } else {
                LazyVerticalGrid(
                    columns = GridCells.Adaptive(minSize = 116.dp),
                    contentPadding = PaddingValues(12.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                    modifier = Modifier.fillMaxSize()
                ) {
                    grouped.forEach { (header, itemsInGroup) ->
                        item(
                            key = "hdr_$header",
                            span = { GridItemSpan(maxLineSpan) },
                            contentType = "header"
                        ) {
                            Text(
                                text = header,
                                style = MaterialTheme.typography.titleSmall,
                                fontWeight = FontWeight.SemiBold,
                                modifier = Modifier.padding(top = 8.dp, bottom = 4.dp)
                            )
                        }
                        items(
                            items = itemsInGroup,
                            key = { it.capture.id },
                            contentType = { it.capture.state }
                        ) { item ->
                            CaptureGridTile(
                                item = item,
                                onClick = { onOpenCapture(item.capture.id) },
                                onRetry = { onRetryDownload(item) }
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun CaptureGridTile(
    item: CaptureWithDetails,
    onClick: () -> Unit,
    onRetry: () -> Unit
) {
    val cap = item.capture
    Card(
        modifier = Modifier
            .fillMaxWidth()
            .aspectRatio(1f)
            .clickable(enabled = cap.state == CaptureState.STORED, onClick = onClick),
        colors = CardDefaults.cardColors(
            containerColor = MaterialTheme.colorScheme.surfaceVariant
        )
    ) {
        Box(modifier = Modifier.fillMaxSize()) {
            when (cap.state) {
                CaptureState.STORED -> {
                    val file = cap.localPath?.let { File(it) }
                    if ((cap.kind == CaptureKind.IMAGE || cap.kind == CaptureKind.VIDEO) && file != null) {
                        val context = LocalContext.current
                        val request = remember(file.absolutePath, cap.sizeBytes) {
                            ImageRequest.Builder(context)
                                .data(file)
                                .size(320)
                                .precision(Precision.INEXACT)
                                .memoryCacheKey(file.absolutePath)
                                .diskCacheKey(file.absolutePath)
                                .build()
                        }
                        AsyncImage(
                            model = request,
                            contentDescription = cap.kind.name,
                            contentScale = ContentScale.Crop,
                            modifier = Modifier.fillMaxSize()
                        )
                        if (cap.kind == CaptureKind.VIDEO) {
                            Icon(
                                imageVector = Icons.Default.PlayCircleOutline,
                                contentDescription = "Video",
                                tint = MaterialTheme.colorScheme.onPrimary,
                                modifier = Modifier
                                    .size(36.dp)
                                    .align(Alignment.Center)
                            )
                        }
                    } else {
                        Column(
                            modifier = Modifier
                                .fillMaxSize()
                                .padding(8.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.Center
                        ) {
                            Icon(
                                imageVector = if (cap.kind == CaptureKind.AUDIO) {
                                    Icons.Default.AudioFile
                                } else {
                                    Icons.Default.Description
                                },
                                contentDescription = cap.kind.name,
                                modifier = Modifier.size(36.dp)
                            )
                            Text(
                                text = cap.kind.name,
                                style = MaterialTheme.typography.labelSmall
                            )
                        }
                    }
                }

                CaptureState.PENDING, CaptureState.DOWNLOADING -> {
                    Column(
                        modifier = Modifier
                            .fillMaxSize()
                            .padding(8.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.Center
                    ) {
                        CircularProgressIndicator(modifier = Modifier.size(24.dp), strokeWidth = 2.dp)
                        Text(
                            text = if (cap.state == CaptureState.DOWNLOADING) "Downloading…" else "Queued",
                            style = MaterialTheme.typography.labelSmall,
                            modifier = Modifier.padding(top = 6.dp)
                        )
                    }
                }

                CaptureState.FAILED -> {
                    Column(
                        modifier = Modifier
                            .fillMaxSize()
                            .background(MaterialTheme.colorScheme.errorContainer.copy(alpha = 0.4f))
                            .padding(8.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.Center
                    ) {
                        Icon(
                            imageVector = Icons.Default.ErrorOutline,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.error,
                            modifier = Modifier.size(20.dp)
                        )
                        Text(
                            text = cap.error ?: "Download failed",
                            style = MaterialTheme.typography.labelSmall,
                            maxLines = 3,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.padding(top = 4.dp)
                        )
                        IconButton(onClick = onRetry, modifier = Modifier.size(28.dp)) {
                            Icon(Icons.Default.Refresh, contentDescription = "Retry")
                        }
                    }
                }

                CaptureState.STUB -> Unit
            }
        }
    }
}

private fun statusSubtitle(state: ConnectionState, pendingCount: Int): String {
    val base = when (state) {
        ConnectionState.CONNECTED, ConnectionState.PAIRED -> "Connected"
        ConnectionState.CONNECTING -> "Connecting…"
        ConnectionState.DISCONNECTED -> "Disconnected"
        ConnectionState.LOGGED_OUT -> "Logged out"
    }
    return if (pendingCount > 0) "$base · $pendingCount pending" else base
}
