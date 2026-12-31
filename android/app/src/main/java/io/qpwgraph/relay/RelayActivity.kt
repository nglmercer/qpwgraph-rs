package io.qpwgraph.relay

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.pm.PackageManager
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.outlined.QrCodeScanner
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CenterAlignedTopAppBar
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ElevatedCard
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExposedDropdownMenuBox
import androidx.compose.material3.ExposedDropdownMenuDefaults
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Tab
import androidx.compose.material3.TabRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.Switch
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import com.google.mlkit.vision.barcode.BarcodeScannerOptions
import com.google.mlkit.vision.barcode.BarcodeScanning
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.common.InputImage
import io.qpwgraph.relay.ui.components.AlertSeverity
import io.qpwgraph.relay.ui.components.AppAlert
import io.qpwgraph.relay.ui.components.AppTooltip
import io.qpwgraph.relay.ui.components.InfoTooltip
import io.qpwgraph.relay.ui.components.SectionCard
import io.qpwgraph.relay.ui.theme.QpwRelayTheme
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

private val LINK_OPTIONS = listOf("auto", "wifi", "bluetooth", "lan", "adb")
private val FRAME_OPTIONS = listOf("5", "10", "20", "40", "60")

@Composable
private fun linkDisplayMap(): Map<String, String> = mapOf(
    "auto" to stringResource(R.string.link_auto),
    "wifi" to stringResource(R.string.link_wifi),
    "bluetooth" to stringResource(R.string.link_bluetooth_pan),
    "lan" to stringResource(R.string.link_lan),
    "adb" to stringResource(R.string.link_adb),
)

class RelayActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            QpwRelayTheme { RelayApp() }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun RelayApp(viewModel: RelayViewModel = viewModel()) {
    val context = LocalContext.current
    val state by viewModel.state.collectAsStateWithLifecycle()
    var showScanner by remember { mutableStateOf(false) }
    var pendingPermissionAction by remember { mutableStateOf<(() -> Unit)?>(null) }
    var pendingRecordAudioPermission by remember { mutableStateOf(false) }
    var pendingHostAction by remember { mutableStateOf(false) }
    var connectAfterProjection by remember { mutableStateOf(false) }
    val snackbarHostState = remember { SnackbarHostState() }

    // Surface transient ViewModel messages in Snackbar as well as inline alerts.
    LaunchedEffect(state.message) {
        if (state.message.isNotBlank() && state.connection == RelayConnectionState.Error) {
            snackbarHostState.showSnackbar(state.message)
        }
    }
    LaunchedEffect(state.hostMessage) {
        if (state.hostMessage.isNotBlank() && state.hostState == RelayHostState.Error) {
            snackbarHostState.showSnackbar(state.hostMessage)
        }
    }

    val permissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions(),
    ) { permissions ->
        val recordAudioGranted = permissions[Manifest.permission.RECORD_AUDIO] != false
        val action = pendingPermissionAction
        val needsRecordAudio = pendingRecordAudioPermission
        val hostAction = pendingHostAction
        pendingPermissionAction = null
        pendingRecordAudioPermission = false
        pendingHostAction = false
        if (needsRecordAudio && !recordAudioGranted) {
            viewModel.permissionDenied(hostAction)
        } else {
            action?.invoke()
        }
    }
    val mediaProjectionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.StartActivityForResult(),
    ) { result ->
        val shouldConnect = connectAfterProjection
        connectAfterProjection = false
        viewModel.onMediaProjectionResult(result.resultCode, result.data)
        if (result.resultCode == Activity.RESULT_OK && shouldConnect && state.mode == RelayMode.Emitter) {
            viewModel.connect()
        }
    }
    val cameraPermissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { granted -> if (granted) showScanner = true }

    fun runWithServicePermissions(
        requiresRecordAudio: Boolean,
        host: Boolean,
        action: () -> Unit,
    ) {
        val permissions = buildList {
            if (requiresRecordAudio) add(Manifest.permission.RECORD_AUDIO)
            if (Build.VERSION.SDK_INT >= 33) add(Manifest.permission.POST_NOTIFICATIONS)
        }
        val missing = permissions.filter {
            ContextCompat.checkSelfPermission(context, it) != PackageManager.PERMISSION_GRANTED
        }
        if (missing.isEmpty()) action()
        else {
            pendingPermissionAction = action
            pendingRecordAudioPermission = requiresRecordAudio
            pendingHostAction = host
            permissionLauncher.launch(missing.toTypedArray())
        }
    }

    fun openScanner() {
        val granted = ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED
        if (granted) showScanner = true
        else cameraPermissionLauncher.launch(Manifest.permission.CAMERA)
    }

    Scaffold(
        topBar = {
            CenterAlignedTopAppBar(
                title = {
                    Column(horizontalAlignment = Alignment.CenterHorizontally) {
                        Text(stringResource(R.string.relay_app_title), style = MaterialTheme.typography.titleMedium)
                        Text(
                            stringResource(R.string.relay_app_subtitle),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                },
                colors = TopAppBarDefaults.centerAlignedTopAppBarColors(
                    containerColor = MaterialTheme.colorScheme.surface,
                ),
            )
        },
        snackbarHost = { SnackbarHost(snackbarHostState) },
        containerColor = MaterialTheme.colorScheme.surface,
    ) { innerPadding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(innerPadding)
                .padding(horizontal = 16.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            var showAdvanced by remember { mutableStateOf(false) }
            ModeTabs(
                mode = state.mode,
                advanced = showAdvanced,
                onSelected = { mode -> showAdvanced = false; viewModel.setMode(mode) },
                onAdvanced = { showAdvanced = true },
            )
            ModeHeader(state)
            UsbStatusBanner(link = state.usbLink)

            // Global inline alert for the currently selected mode.
            val globalError = when (state.mode) {
                RelayMode.Emitter -> if (state.connection == RelayConnectionState.Error) state.message else ""
                RelayMode.Receiver -> if (state.hostState == RelayHostState.Error) state.hostMessage else ""
            }
            val globalSeverity = when (state.mode) {
                RelayMode.Emitter -> if (state.connection == RelayConnectionState.Error) AlertSeverity.Error else AlertSeverity.Info
                RelayMode.Receiver -> if (state.hostState == RelayHostState.Error) AlertSeverity.Error else AlertSeverity.Info
            }
            if (!state.nativeAvailable && state.nativeError.isNotBlank()) {
                AppAlert(message = state.nativeError, severity = AlertSeverity.Error)
            } else if (state.switchingDirection) {
                AppAlert(message = stringResource(R.string.relay_mode_switching), severity = AlertSeverity.Info)
            } else if (globalError.isNotBlank()) {
                AppAlert(message = globalError, severity = globalSeverity)
            }

            if (!showAdvanced) when (state.mode) {
                RelayMode.Emitter -> EmitterCard(
                    state, viewModel,
                    connectWithPermission = {
                        runWithServicePermissions(
                            requiresRecordAudio = captureRequiresRecordAudio(state.mode, state.settings.captureSource),
                            host = false,
                            action = {
                                if (state.settings.captureSource == CaptureSource.DEVICE_PLAYBACK &&
                                    !viewModel.hasMediaProjectionConsent()
                                ) {
                                    connectAfterProjection = true
                                    val mgr = context.getSystemService(Context.MEDIA_PROJECTION_SERVICE) as MediaProjectionManager
                                    mediaProjectionLauncher.launch(mgr.createScreenCaptureIntent())
                                } else viewModel.connect()
                            },
                        )
                    },
                    openScanner = ::openScanner,
                    requestPlaybackConsent = {
                        connectAfterProjection = false
                        val mgr = context.getSystemService(Context.MEDIA_PROJECTION_SERVICE) as MediaProjectionManager
                        mediaProjectionLauncher.launch(mgr.createScreenCaptureIntent())
                    },
                )
                RelayMode.Receiver -> ReceiverCard(
                    state, viewModel,
                    startHost = {
                        runWithServicePermissions(requiresRecordAudio = false, host = true, action = viewModel::startHost)
                    },
                )
            }
            if (showAdvanced) AdvancedSettingsCard(state, viewModel)
            DiscoverySection(
                state,
                viewModel,
                canConnect = state.mode == RelayMode.Emitter,
                connectToPeer = { address ->
                    if (state.mode == RelayMode.Emitter) {
                        runWithServicePermissions(
                            requiresRecordAudio = captureRequiresRecordAudio(state.mode, state.settings.captureSource),
                            host = false,
                            action = { viewModel.connectToPeer(address) },
                        )
                    } else viewModel.connectToPeer(address)
                },
            )
            TrustedDevicesCard(state, viewModel)
            Spacer(Modifier.height(8.dp))
        }
    }
    if (showScanner) {
        QrScannerDialog(
            onDetected = { value -> showScanner = false; viewModel.applyScannedQr(value) },
            onDismiss = { showScanner = false },
        )
    }
}

@Composable
private fun ModeTabs(
    mode: RelayMode,
    advanced: Boolean,
    onSelected: (RelayMode) -> Unit,
    onAdvanced: () -> Unit,
) {
    val tabs = listOf(
        stringResource(R.string.relay_mode_emitter) to RelayMode.Emitter,
        stringResource(R.string.relay_mode_receiver) to RelayMode.Receiver,
    )
    TabRow(selectedTabIndex = if (advanced) 2 else tabs.indexOfFirst { it.second == mode }.coerceAtLeast(0)) {
        tabs.forEach { (label, tabDirection) ->
            Tab(
                selected = !advanced && mode == tabDirection,
                onClick = { onSelected(tabDirection) },
                text = { Text(label, style = MaterialTheme.typography.labelLarge) },
            )
        }
        Tab(
            selected = advanced,
            onClick = onAdvanced,
            text = { Text(stringResource(R.string.relay_mode_advanced), style = MaterialTheme.typography.labelLarge) },
        )
    }
}

@Composable
private fun ModeHeader(state: RelayUiState) {
    SectionCard {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = if (state.mode == RelayMode.Emitter) {
                        stringResource(R.string.relay_mode_emitter_hint)
                    } else stringResource(R.string.relay_mode_receiver_hint),
                    style = MaterialTheme.typography.bodyMedium,
                )
                val peer = state.hostName.ifBlank { state.host.deviceName }
                if (peer.isNotBlank()) {
                    Text(peer, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            AssistChip(
                onClick = {},
                enabled = false,
                label = {
                    Text(
                        if (state.switchingDirection) stringResource(R.string.relay_mode_switching)
                        else if (state.mode == RelayMode.Emitter) stringResource(R.string.relay_mode_emitter)
                        else stringResource(R.string.relay_mode_receiver),
                    )
                },
            )
        }
        if (state.link.isNotBlank()) {
            Spacer(Modifier.height(6.dp))
            Text(
                stringResource(R.string.label_connected_via, state.link, state.transport.ifBlank { stringResource(R.string.label_unknown_link) }),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
private fun UsbStatusBanner(link: UsbLinkInfo?) {
    if (link != null) {
        AppAlert(
            message = stringResource(R.string.relay_usb_detected, link.name, link.addr),
            severity = AlertSeverity.Success,
            title = stringResource(R.string.link_auto),
        )
    } else {
        AppAlert(
            message = stringResource(R.string.relay_usb_none),
            severity = AlertSeverity.Info,
        )
    }
}

// ------------------------------------------------------------------
// Scanner
// ------------------------------------------------------------------

@androidx.annotation.OptIn(androidx.camera.core.ExperimentalGetImage::class)
@Composable
private fun QrScannerDialog(onDetected: (String) -> Unit, onDismiss: () -> Unit) {
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    val executor = remember { Executors.newSingleThreadExecutor() }
    val scanner = remember {
        BarcodeScanning.getClient(BarcodeScannerOptions.Builder().setBarcodeFormats(Barcode.FORMAT_QR_CODE).build())
    }
    val detected = remember { AtomicBoolean(false) }
    var cameraProvider by remember { mutableStateOf<ProcessCameraProvider?>(null) }
    DisposableEffect(Unit) {
        onDispose { cameraProvider?.unbindAll(); executor.shutdown(); scanner.close() }
    }
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Box(modifier = Modifier.size(320.dp).clip(RoundedCornerShape(16.dp))) {
            AndroidView(
                factory = { ctx ->
                    PreviewView(ctx).also { previewView ->
                        val future = ProcessCameraProvider.getInstance(ctx)
                        future.addListener({
                            val provider = future.get()
                            cameraProvider = provider
                            val preview = Preview.Builder().build().also { it.setSurfaceProvider(previewView.surfaceProvider) }
                            val analysis = ImageAnalysis.Builder().setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST).build()
                            analysis.setAnalyzer(executor) { proxy ->
                                val image = proxy.image
                                if (image == null || detected.get()) { proxy.close(); return@setAnalyzer }
                                val input = InputImage.fromMediaImage(image, proxy.imageInfo.rotationDegrees)
                                scanner.process(input)
                                    .addOnSuccessListener { codes ->
                                        val value = codes.firstNotNullOfOrNull { it.rawValue }
                                        if (value != null && detected.compareAndSet(false, true)) onDetected(value)
                                    }
                                    .addOnCompleteListener { proxy.close() }
                            }
                            provider.unbindAll()
                            provider.bindToLifecycle(lifecycleOwner, CameraSelector.DEFAULT_BACK_CAMERA, preview, analysis)
                        }, ContextCompat.getMainExecutor(ctx))
                    }
                }, modifier = Modifier.fillMaxSize(),
            )
            TextButton(onClick = onDismiss, modifier = Modifier.align(Alignment.BottomCenter)) {
                Text(stringResource(R.string.action_cancel))
            }
        }
    }
}

// ------------------------------------------------------------------
// Emitter
// ------------------------------------------------------------------

@Composable
private fun EmitterCard(
    state: RelayUiState,
    viewModel: RelayViewModel,
    connectWithPermission: () -> Unit,
    openScanner: () -> Unit,
    requestPlaybackConsent: () -> Unit,
) {
    SectionCard(title = stringResource(R.string.receiver_host_address_label), tooltip = stringResource(R.string.receiver_host_address_tooltip)) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.Top) {
            OutlinedTextField(
                value = state.settings.target,
                onValueChange = { viewModel.update(state.settings.copy(target = it)) },
                label = { Text(stringResource(R.string.receiver_host_address_label)) },
                placeholder = { Text(stringResource(R.string.receiver_host_address_hint)) },
                modifier = Modifier.weight(1f),
                singleLine = true,
            )
            AppTooltip(text = stringResource(R.string.receiver_scan_qr_tooltip)) {
                OutlinedButton(onClick = openScanner, modifier = Modifier.padding(top = 8.dp)) {
                    Icon(Icons.Outlined.QrCodeScanner, contentDescription = null, modifier = Modifier.size(18.dp))
                    Spacer(Modifier.width(6.dp))
                    Text(stringResource(R.string.receiver_scan_qr))
                }
            }
        }
        Spacer(Modifier.height(8.dp))
        OutlinedTextField(
            value = state.settings.pin,
            onValueChange = { viewModel.update(state.settings.copy(pin = it)) },
            label = { Text(stringResource(R.string.receiver_pin_label)) },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
        )
        Spacer(Modifier.height(8.dp))
        val isConnected = state.connection == RelayConnectionState.Connected || state.connection == RelayConnectionState.Connecting
        Button(
            onClick = if (isConnected) viewModel::disconnect else connectWithPermission,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Text(stringResource(if (isConnected) R.string.action_disconnect else R.string.action_connect))
        }
    }
    SectionCard(title = stringResource(R.string.phone_source_title), tooltip = stringResource(R.string.phone_source_tooltip)) {
        DropdownField(
            label = stringResource(R.string.phone_source_title),
            value = state.settings.captureSource.name.lowercase(),
            options = listOf("microphone", "device_playback"),
            display = mapOf(
                "microphone" to stringResource(R.string.phone_source_microphone),
                "device_playback" to stringResource(R.string.phone_source_playback),
            ),
            onSelected = { value -> viewModel.update(state.settings.copy(captureSource = captureSourceFromString(value))) },
        )
        if (state.settings.captureSource == CaptureSource.DEVICE_PLAYBACK) {
            Spacer(Modifier.height(8.dp))
            Text(stringResource(R.string.phone_source_playback_hint), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            if (!viewModel.hasMediaProjectionConsent()) {
                Spacer(Modifier.height(8.dp))
                OutlinedButton(onClick = requestPlaybackConsent) { Text(stringResource(R.string.emitter_grant_consent)) }
            }
        }
    }
    SectionCard(title = stringResource(R.string.label_status)) {
        Text(
            state.connection.name.lowercase().replace('_', ' '),
            style = MaterialTheme.typography.titleSmall,
            color = when (state.connection) {
                RelayConnectionState.Connected -> MaterialTheme.colorScheme.primary
                RelayConnectionState.Error -> MaterialTheme.colorScheme.error
                else -> MaterialTheme.colorScheme.onSurface
            },
        )
        if (state.hostName.isNotBlank()) Text(stringResource(R.string.label_host, state.hostName), style = MaterialTheme.typography.bodyMedium)
        if (state.sessionId != null) Text(stringResource(R.string.label_session, state.sessionId!!), style = MaterialTheme.typography.bodySmall)
        if (state.transport.isNotBlank()) {
            Text(stringResource(R.string.label_connected_via, state.link.ifBlank { stringResource(R.string.label_unknown_link) }, state.transport), style = MaterialTheme.typography.bodySmall)
        }
        if (state.audioChannelState == "reconnecting") {
            Spacer(Modifier.height(6.dp))
            AppAlert(message = stringResource(R.string.label_reconnecting_audio), severity = AlertSeverity.Warning)
        }
        if (state.message.isNotBlank() && state.connection != RelayConnectionState.Error) {
            Spacer(Modifier.height(6.dp))
            Text(state.message, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Spacer(Modifier.height(10.dp))
        LevelIndicator(level = state.rms)
    }
}

@Composable
private fun ReceiverCard(
    state: RelayUiState,
    viewModel: RelayViewModel,
    startHost: () -> Unit,
) {
    val hostEditable = state.hostState != RelayHostState.Starting && state.hostState != RelayHostState.Running

    SectionCard(title = stringResource(R.string.emitter_device_name_label), tooltip = stringResource(R.string.emitter_device_name_tooltip)) {
        OutlinedTextField(
            value = state.host.deviceName,
            onValueChange = { viewModel.updateHost(state.host.copy(deviceName = it)) },
            enabled = hostEditable,
            label = { Text(stringResource(R.string.emitter_device_name_label)) },
            modifier = Modifier.fillMaxWidth(), singleLine = true,
        )
        Spacer(Modifier.height(8.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
            OutlinedTextField(
                value = state.host.pin,
                onValueChange = { viewModel.updateHost(state.host.copy(pin = it)) },
                enabled = hostEditable,
                label = { Text(stringResource(R.string.emitter_pin_label)) },
                modifier = Modifier.weight(1f), singleLine = true,
            )
            AppTooltip(text = stringResource(R.string.emitter_regenerate_pin_desc)) {
                FilledTonalButton(onClick = { viewModel.regenerateHostPin() }, enabled = hostEditable, modifier = Modifier.padding(top = 4.dp)) {
                    Icon(Icons.Filled.Refresh, contentDescription = stringResource(R.string.emitter_regenerate_pin_desc), modifier = Modifier.size(18.dp))
                }
            }
        }
        Spacer(Modifier.height(8.dp))
        OutlinedTextField(
            value = state.host.port.toString(),
            onValueChange = { value -> value.toIntOrNull()?.let { viewModel.updateHost(state.host.copy(port = it)) } },
            enabled = hostEditable,
            label = { Text(stringResource(R.string.emitter_port_label)) },
            modifier = Modifier.fillMaxWidth(), singleLine = true,
        )
    }

    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
        if (state.hostState == RelayHostState.Running) {
            Button(onClick = viewModel::stopHost, modifier = Modifier.weight(1f), colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.error)) {
                Text(stringResource(R.string.emitter_stop_host))
            }
        } else {
            Button(onClick = startHost, modifier = Modifier.weight(1f)) { Text(stringResource(R.string.emitter_start_host)) }
        }
    }

    SectionCard(title = stringResource(R.string.label_status)) {
        Text(stringResource(R.string.emitter_host_status, state.hostState.name.lowercase(), state.hostAudioState.name.lowercase()), style = MaterialTheme.typography.bodyMedium)
        if (state.hostPort != null) Text(stringResource(R.string.emitter_listening_port, state.hostPort!!), style = MaterialTheme.typography.bodySmall)
        if (state.hostMessage.isNotBlank() && state.hostState != RelayHostState.Error) {
            Spacer(Modifier.height(6.dp)); Text(state.hostMessage, style = MaterialTheme.typography.bodySmall)
        }
        if (state.hostAudioMessage.isNotBlank() && state.hostAudioMessage != state.hostMessage) {
            Spacer(Modifier.height(4.dp))
            AppAlert(message = state.hostAudioMessage, severity = if (state.hostAudioState == RelayHostAudioState.Error) AlertSeverity.Error else AlertSeverity.Info)
        }
        Spacer(Modifier.height(10.dp))
        LevelIndicator(level = state.hostRms)
        Text(stringResource(R.string.relay_mode_receiver), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }

    val hostPort = state.hostPort
    val hostAddress = state.hostAddress
    if (state.hostState == RelayHostState.Running && hostPort != null && hostAddress != null) {
        SectionCard(title = stringResource(R.string.emitter_reachable_title), tooltip = stringResource(R.string.emitter_reachable_tooltip)) {
            Text("$hostAddress:$hostPort", style = MaterialTheme.typography.titleSmall)
        }
    }
    if (state.sessions.isNotEmpty()) {
        SectionCard(title = stringResource(R.string.emitter_active_sessions)) {
            state.sessions.forEach { session ->
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text("${session.name} — ${session.address}", style = MaterialTheme.typography.bodyMedium)
                        if (session.transport.isNotBlank()) {
                            Text(
                                "${session.link.ifBlank { stringResource(R.string.label_unknown_link) }} / ${session.transport}" + if (session.audioChannelState == "reconnecting") " — ${stringResource(R.string.label_reconnecting_audio)}" else "",
                                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                    TextButton(onClick = { viewModel.disconnectSession(session.id) }) { Text(stringResource(R.string.action_disconnect)) }
                }
            }
        }
    }
}

@Composable
private fun AdvancedSettingsCard(state: RelayUiState, viewModel: RelayViewModel) {
    val clientDirection = state.mode == RelayMode.Emitter
    val codec = if (clientDirection) state.settings.codec else state.host.codec
    val transport = if (clientDirection) state.settings.transport else state.host.transport
    val frameMs = if (clientDirection) state.settings.frameMs else state.host.frameMs
    val linkDisplay = linkDisplayMap()

    SectionCard(
        title = stringResource(R.string.advanced_settings_title),
        tooltip = stringResource(R.string.advanced_settings_tooltip),
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            DropdownField(
                label = stringResource(R.string.receiver_codec_label),
                value = codec,
                options = listOf("opus", "pcm"),
                tooltip = stringResource(R.string.receiver_codec_tooltip),
                onSelected = { value ->
                    if (clientDirection) viewModel.update(state.settings.copy(codec = value))
                    else viewModel.updateHost(state.host.copy(codec = value))
                },
                modifier = Modifier.weight(1f),
                enabled = if (clientDirection) {
                    state.connection == RelayConnectionState.Disconnected || state.connection == RelayConnectionState.Error
                } else {
                    state.hostState == RelayHostState.Idle || state.hostState == RelayHostState.Error
                },
            )
            DropdownField(
                label = stringResource(R.string.receiver_link_label),
                value = transport,
                options = LINK_OPTIONS,
                display = linkDisplay,
                tooltip = stringResource(R.string.receiver_link_tooltip),
                onSelected = { value ->
                    if (clientDirection) viewModel.update(state.settings.copy(transport = value))
                    else viewModel.updateHost(state.host.copy(transport = value))
                },
                modifier = Modifier.weight(1f),
                enabled = if (clientDirection) {
                    state.connection == RelayConnectionState.Disconnected || state.connection == RelayConnectionState.Error
                } else {
                    state.hostState == RelayHostState.Idle || state.hostState == RelayHostState.Error
                },
            )
        }
        Spacer(Modifier.height(8.dp))
        DropdownField(
            label = stringResource(R.string.advanced_frame_label),
            value = frameMs.toString(),
            options = FRAME_OPTIONS,
            onSelected = { value ->
                if (clientDirection) viewModel.update(state.settings.copy(frameMs = value.toInt()))
                else viewModel.updateHost(state.host.copy(frameMs = value.toInt()))
            },
            enabled = if (clientDirection) {
                state.connection == RelayConnectionState.Disconnected || state.connection == RelayConnectionState.Error
            } else {
                state.hostState == RelayHostState.Idle || state.hostState == RelayHostState.Error
            },
        )
        Spacer(Modifier.height(10.dp))
        Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
            Text(stringResource(R.string.receiver_trusted_auto_title), style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f).padding(end = 12.dp))
            Switch(checked = state.settings.autoConnectTrusted, onCheckedChange = { viewModel.update(state.settings.copy(autoConnectTrusted = it)) })
        }
        if (state.settings.autoConnectTrusted) {
            Spacer(Modifier.height(8.dp))
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                Text(stringResource(R.string.receiver_trusted_wifi_title), style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f).padding(end = 12.dp))
                InfoTooltip(tooltip = stringResource(R.string.receiver_trusted_wifi_tooltip))
                Switch(checked = state.settings.autoConnectTrustedWifi, onCheckedChange = { viewModel.update(state.settings.copy(autoConnectTrustedWifi = it)) })
            }
            Spacer(Modifier.height(6.dp))
            Text(stringResource(R.string.receiver_trusted_hint), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

@Composable
private fun LevelIndicator(level: Float, modifier: Modifier = Modifier) {
    Column(modifier = modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.SpaceBetween, modifier = Modifier.fillMaxWidth()) {
            Text(stringResource(R.string.cd_level_meter), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Text(stringResource(R.string.label_level, (level * 100).toInt()), style = MaterialTheme.typography.bodySmall)
        }
        LinearProgressIndicator(
            progress = { level.coerceIn(0f, 1f) },
            modifier = Modifier.fillMaxWidth().height(8.dp).clip(RoundedCornerShape(4.dp)),
        )
    }
}

@Composable
private fun TrustedDevicesCard(state: RelayUiState, viewModel: RelayViewModel) {
    if (state.trustedPeers.isEmpty()) return
    SectionCard(title = stringResource(R.string.trusted_devices_title), tooltip = stringResource(R.string.trusted_devices_tooltip)) {
        state.trustedPeers.forEach { peer ->
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(peer.name.ifBlank { peer.peerId }, style = MaterialTheme.typography.bodyMedium)
                    if (peer.address.isNotBlank()) Text(peer.address, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                TextButton(onClick = { viewModel.forgetTrustedPeer(peer.peerId) }) { Text(stringResource(R.string.action_forget)) }
            }
        }
    }
}

// ------------------------------------------------------------------
// Discover
// ------------------------------------------------------------------

@Composable
private fun DiscoverySection(
    state: RelayUiState,
    viewModel: RelayViewModel,
    canConnect: Boolean,
    connectToPeer: (String) -> Unit,
) {
    AppTooltip(text = stringResource(R.string.discover_start_tooltip)) {
        Button(
            onClick = { if (state.discoveryActive) viewModel.stopDiscovery() else viewModel.startDiscovery() },
            modifier = Modifier.fillMaxWidth(),
        ) {
            Icon(if (state.discoveryActive) Icons.Filled.Refresh else Icons.Outlined.Search, contentDescription = null, modifier = Modifier.size(18.dp))
            Spacer(Modifier.width(8.dp))
            Text(if (state.discoveryActive) stringResource(R.string.discover_stop) else stringResource(R.string.discover_start))
        }
    }
    if (state.discoveryMessage.isNotBlank()) {
        AppAlert(message = state.discoveryMessage, severity = AlertSeverity.Info)
    }
    if (state.peers.isEmpty()) {
        Text(stringResource(R.string.discover_empty), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
    state.peers.forEach { peer ->
        ElevatedCard(modifier = Modifier.fillMaxWidth(), elevation = CardDefaults.cardElevation(defaultElevation = 1.dp)) {
            Row(modifier = Modifier.fillMaxWidth().padding(12.dp), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(peer.name, style = MaterialTheme.typography.bodyMedium)
                    Text(peer.address, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    if (peer.link.isNotBlank()) Text(peer.link, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                Spacer(Modifier.width(8.dp))
                AppTooltip(
                    text = stringResource(
                        if (canConnect) R.string.discover_connect_tooltip
                        else R.string.discover_connect_direction_hint,
                    ),
                ) {
                    Button(onClick = { connectToPeer(peer.address) }, enabled = canConnect) {
                        Text(stringResource(R.string.discover_connect))
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun DropdownField(
    label: String,
    value: String,
    options: List<String>,
    onSelected: (String) -> Unit,
    enabled: Boolean = true,
    modifier: Modifier = Modifier,
    display: Map<String, String> = emptyMap(),
    tooltip: String? = null,
) {
    var expanded by remember { mutableStateOf(false) }
    Row(modifier = modifier, verticalAlignment = Alignment.CenterVertically) {
        ExposedDropdownMenuBox(
            expanded = expanded,
            onExpandedChange = { if (enabled) expanded = !expanded },
            modifier = Modifier.weight(1f),
        ) {
            OutlinedTextField(
                value = display[value] ?: value,
                onValueChange = {},
                readOnly = true,
                enabled = enabled,
                label = { Text(label) },
                trailingIcon = { ExposedDropdownMenuDefaults.TrailingIcon(expanded) },
                modifier = Modifier.menuAnchor().fillMaxWidth(),
            )
            ExposedDropdownMenu(expanded = expanded && enabled, onDismissRequest = { expanded = false }) {
                options.forEach { option ->
                    DropdownMenuItem(
                        text = { Text(display[option] ?: option) },
                        onClick = { onSelected(option); expanded = false },
                    )
                }
            }
        }
        if (tooltip != null) {
            Spacer(Modifier.width(4.dp))
            InfoTooltip(tooltip = tooltip)
        }
    }
}
