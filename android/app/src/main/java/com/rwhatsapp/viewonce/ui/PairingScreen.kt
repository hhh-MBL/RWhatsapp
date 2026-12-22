package com.rwhatsapp.viewonce.ui

import android.graphics.Bitmap
import android.graphics.Color
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Tab
import androidx.compose.material3.TabRow
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import com.google.zxing.BarcodeFormat
import com.google.zxing.qrcode.QRCodeWriter
import com.rwhatsapp.viewonce.core.ViewOnceBridge
import kotlinx.coroutines.launch
import uniffi.rwhatsapp_android_ffi.ConnectionState
import uniffi.rwhatsapp_android_ffi.QrFrame
import uniffi.rwhatsapp_android_ffi.Session

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PairingScreen(
    bridge: ViewOnceBridge,
    onPaired: () -> Unit
) {
    val scope = rememberCoroutineScope()
    val connState by bridge.connectionState.collectAsState()
    var selectedTab by remember { mutableIntStateOf(0) } // 0 = Code (primary), 1 = QR (secondary)
    var phoneInput by remember { mutableStateOf("") }
    var activeSession by remember { mutableStateOf<Session?>(null) }
    var qrFrame by remember { mutableStateOf<QrFrame?>(null) }
    var isLoading by remember { mutableStateOf(false) }
    var errorText by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(connState) {
        if (connState == ConnectionState.PAIRED) {
            onPaired()
        }
    }

    LaunchedEffect(Unit) {
        bridge.pairResult.collect { res ->
            if (res.success) {
                onPaired()
            } else {
                errorText = res.error ?: "Pairing failed"
                isLoading = false
            }
        }
    }

    LaunchedEffect(selectedTab) {
        if (selectedTab == 1) {
            errorText = null
            bridge.pairWithQr().collect { frame ->
                qrFrame = frame
            }
        }
    }

    Scaffold(
        topBar = {
            TopAppBar(title = { Text("Link ViewOnce Companion") })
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
            Card(
                colors = CardDefaults.cardColors(
                    containerColor = MaterialTheme.colorScheme.secondaryContainer
                )
            ) {
                Text(
                    text = "Links as an Android companion (Android 13 profile) so WhatsApp delivers view-once media keys directly for automatic local archiving.",
                    style = MaterialTheme.typography.bodyMedium,
                    modifier = Modifier.padding(12.dp)
                )
            }

            TabRow(selectedTabIndex = selectedTab) {
                Tab(
                    selected = selectedTab == 0,
                    onClick = { selectedTab = 0 },
                    text = { Text("Pair Code") }
                )
                Tab(
                    selected = selectedTab == 1,
                    onClick = { selectedTab = 1 },
                    text = { Text("QR Code") }
                )
            }

            if (selectedTab == 0) {
                OutlinedTextField(
                    value = phoneInput,
                    onValueChange = { phoneInput = it },
                    label = { Text("Phone number with country code") },
                    placeholder = { Text("e.g. 15551234567") },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Phone),
                    modifier = Modifier.fillMaxWidth()
                )

                Button(
                    onClick = {
                        errorText = null
                        isLoading = true
                        scope.launch {
                            runCatching { bridge.pairWithCode(phoneInput.trim()) }
                                .onSuccess { session ->
                                    activeSession = session
                                    isLoading = false
                                }
                                .onFailure { err ->
                                    errorText = err.message?.removePrefix("reason=")
                                        ?: "Failed to request pair code"
                                    isLoading = false
                                }
                        }
                    },
                    enabled = !isLoading && phoneInput.isNotBlank(),
                    modifier = Modifier.fillMaxWidth()
                ) {
                    if (isLoading) {
                        CircularProgressIndicator(
                            modifier = Modifier.size(18.dp),
                            strokeWidth = 2.dp
                        )
                    } else {
                        Text("Get Pairing Code")
                    }
                }

                activeSession?.let { session ->
                    Card(modifier = Modifier.fillMaxWidth()) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(16.dp),
                            horizontalAlignment = Alignment.CenterHorizontally
                        ) {
                            Text(
                                text = "Enter this code in WhatsApp → Linked Devices",
                                style = MaterialTheme.typography.labelMedium
                            )
                            Spacer(Modifier.height(8.dp))
                            Text(
                                text = session.pairCode,
                                style = MaterialTheme.typography.headlineLarge.copy(
                                    fontFamily = FontFamily.Monospace,
                                    fontWeight = FontWeight.Bold
                                )
                            )
                        }
                    }
                }
            } else {
                Column(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(12.dp)
                ) {
                    val bitmap = remember(qrFrame?.code) {
                        qrFrame?.code?.let { generateQrBitmap(it, 640) }
                    }
                    if (bitmap != null) {
                        Image(
                            bitmap = bitmap.asImageBitmap(),
                            contentDescription = "WhatsApp QR Code",
                            modifier = Modifier.size(260.dp)
                        )
                        Text(
                            text = "Scan in WhatsApp → Linked Devices → Link a Device",
                            style = MaterialTheme.typography.bodySmall
                        )
                    } else {
                        CircularProgressIndicator()
                        Text("Generating QR code…", style = MaterialTheme.typography.bodySmall)
                    }
                    OutlinedButton(onClick = {
                        scope.launch {
                            runCatching { bridge.disconnect() }
                            runCatching { bridge.connect() }
                        }
                    }) {
                        Text("Refresh QR")
                    }
                }
            }

            errorText?.let { err ->
                Card(
                    colors = CardDefaults.cardColors(
                        containerColor = MaterialTheme.colorScheme.errorContainer
                    )
                ) {
                    Row(modifier = Modifier.padding(12.dp)) {
                        Text(
                            text = err,
                            color = MaterialTheme.colorScheme.onErrorContainer,
                            style = MaterialTheme.typography.bodyMedium
                        )
                    }
                }
            }
        }
    }
}

private fun generateQrBitmap(content: String, sizePx: Int): Bitmap? = runCatching {
    val matrix = QRCodeWriter().encode(content, BarcodeFormat.QR_CODE, sizePx, sizePx)
    val bmp = Bitmap.createBitmap(sizePx, sizePx, Bitmap.Config.RGB_565)
    for (x in 0 until sizePx) {
        for (y in 0 until sizePx) {
            bmp.setPixel(x, y, if (matrix.get(x, y)) Color.BLACK else Color.WHITE)
        }
    }
    bmp
}.getOrNull()
