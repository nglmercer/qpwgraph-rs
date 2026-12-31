package io.qpwgraph.relay

import android.app.Activity
import android.app.Application
import android.content.Intent
import android.os.Build
import com.google.zxing.BarcodeFormat
import com.google.zxing.qrcode.QRCodeWriter
import java.security.SecureRandom
import java.util.UUID
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.json.JSONArray
import org.json.JSONObject

class RelayApplication : Application() {
    // Remote graph control must also work on devices without the audio ABI.
    internal val relay by lazy { PhoneRelay(this) }
}

/** One session per process. A recreated WebView only subscribes to its public state. */
internal class PhoneRelay(application: Application) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val mutex = Mutex()
    private val service = RelayServiceController(application)
    private val preferences = application.getSharedPreferences(TrustedCredentialStore.PREFERENCES_NAME, 0)
    private val trusted = TrustedPeerRepository(TrustedCredentialStore(preferences))
    private val deviceId by lazy {
        preferences.getString("device_id", null) ?: UUID.randomUUID().toString().also {
            check(preferences.edit().putString("device_id", it).commit())
        }
    }
    private val geometry = AudioGeometry(48_000, 2, 20)
    private val device = Build.MODEL
    private val publicState = MutableStateFlow("{}")
    val state = publicState.asStateFlow()
    private var handle = 0L
    private var receiver = false
    private var receiverPort = DEFAULT_HOST_PORT
    private var awaitingCapture = false
    private var pin = ""
    private var target = ""
    private var source = CaptureSource.MICROPHONE
    private var message = ""
    private var sessions = emptyList<RelaySessionInfo>()
    private var addresses = emptyList<String>()
    private var peers = emptyList<DiscoveredPeer>()
    private var saved = emptyList<TrustedRelayPeerSummary>()
    private var polling: Job? = null
    private var browsing = false
    private var discovering = false
    private var hadUsb = false
    private var qrTarget = ""
    private var qrRows = JSONArray()
    private val discovery = DiscoveryController(application, scope, trusted) { snapshot ->
        serialized {
            if (!discovering) return@serialized
            when (snapshot) {
                is DiscoveryController.Snapshot.Failed -> message = snapshot.message
                is DiscoveryController.Snapshot.Peers -> {
                    peers = snapshot.peers
                    snapshot.message?.let { message = it }
                    if (!receiver && handle != 0L) {
                        NativeBridge.updateClientPeers(handle, RelayJson.discoveredPeersJson(peers))
                    }
                }
            }
        }
    }

    init {
        preferences.edit().remove("pin").remove("host_pin").apply()
        scope.launch {
            RelayServiceBridge.events.collect { event ->
                mutex.withLock {
                    val stoppedHandle = when (event) {
                        is RelayServiceEvent.ServiceStopped -> event.handle
                        is RelayServiceEvent.AudioFailure -> event.handle
                    }
                    if (stoppedHandle == handle && handle != 0L) {
                        if (event is RelayServiceEvent.AudioFailure) message = event.message
                        runCatching { closeSession() }.onFailure { message = it.message.orEmpty() }
                        publish()
                    }
                }
            }
        }
        serialized { saved = trusted.summaries() }
    }

    private fun serialized(operation: suspend () -> Unit): Job {
        return scope.launch {
            mutex.withLock {
                try {
                    NativeRuntime.requireAvailable()
                    operation()
                } catch (error: Exception) {
                    message = error.message ?: "Audio unavailable"
                }
                publish()
            }
        }
    }

    fun command(request: JSONObject, projection: Intent? = null): Job = serialized {
        when (request.getString("action")) {
            "start" -> {
                check(handle == 0L) { "Audio is already active" }
                message = ""
                awaitingCapture = false
                try {
                    start(request, projection)
                } catch (error: Exception) {
                    closeSession()
                    throw error
                }
            }
            "stop" -> {
                message = ""
                closeSession()
            }
            "volume" -> RelayService.volume = request.getInt("value").coerceIn(0, 100) / 100f
            "browse" -> {
                browsing = request.getBoolean("enabled")
                syncDiscovery()
            }
            "forget" -> {
                check(handle == 0L) { "Stop audio before forgetting a device" }
                trusted.remove(request.getString("id")).getOrThrow()
                saved = trusted.summaries()
            }
            "refresh" -> Unit
            else -> error("Unknown phone command")
        }
    }

    private suspend fun start(request: JSONObject, projection: Intent?) {
        val mode = request.getString("mode")
        require(mode == "receiver" || mode == "emitter")
        receiver = mode == "receiver"
        val transport = request.optString("transport", "auto")
        require(transport in setOf("auto", "adb"))
        source = if (!receiver && request.optString("source") == "playback") {
            requireNotNull(projection) { "Screen capture consent required" }
            CaptureSource.DEVICE_PLAYBACK
        } else CaptureSource.MICROPHONE
        val credentials = trusted.credentialsJson()
        val entered = request.optString("pin").trim()
        require(entered.isEmpty() || entered.toByteArray().size >= 6) { "PIN too short" }
        if (receiver) {
            pin = entered.ifEmpty { (100000 + SecureRandom().nextInt(900000)).toString() }
            val port = request.optInt("port", DEFAULT_HOST_PORT)
            require(port in 1..65535)
            receiverPort = port
            val created = NativeBridge.hostCreateMode(
                device, deviceId, credentials, pin, port, "opus", transport, mode, 0L,
                geometry.sampleRate, geometry.channels, geometry.frameMs,
            )
            handle = RelayJson.createdHandle(created) { "Receiver unavailable" }
            val started = JSONObject(NativeBridge.hostStart(handle))
            check(started.optString("type") == "host_started") { started.optString("message") }
            updateAddresses(started.getInt("port"), transport, started.optString("address"))
        } else {
            target = request.getString("target").trim()
            require(target.isNotEmpty())
            val selectedId = request.optString("peerId")
            val peer = trusted.peer(selectedId)
            require(selectedId.isEmpty() || peer != null) { "Paired device is unavailable" }
            require(peer != null || entered.isNotEmpty()) { "PIN required" }
            val created = NativeBridge.createMode(
                device, deviceId, credentials, mode, 0L, "opus", transport,
                geometry.sampleRate, geometry.channels, geometry.frameMs,
            )
            handle = RelayJson.createdHandle(created) { "Transmitter unavailable" }
            val response = if (peer == null) NativeBridge.connect(handle, target, entered)
                else NativeBridge.connectTrusted(handle, target, peer.peerId, peer.secret)
            val connected = JSONObject(response)
            check(connected.optString("type") == "connected") { connected.optString("message") }
            val host = connected.optString("host")
            if (peer == null) {
                rememberClient(host)
            } else if (target != peer.address) {
                saveClient(peer.peerId, peer.secret, host)
            }
        }
        service.start(
            if (receiver) RelayService.MODE_HOST else RelayService.MODE_CLIENT,
            handle, if (receiver) "receive" else "emit", geometry, source,
            if (projection != null) Activity.RESULT_OK else Activity.RESULT_CANCELED, projection,
        )
        syncDiscovery()
        val active = handle
        polling = scope.launch {
            var tick = 0
            while (isActive) {
                mutex.withLock {
                    if (handle != active) return@launch
                    try {
                        poll(tick++ % 5 == 0, transport)
                    } catch (error: Exception) {
                        message = error.message.orEmpty()
                        closeSession()
                    }
                    publish()
                }
                delay(200)
            }
        }
    }

    private fun rememberClient(name: String) {
        val record = JSONObject(NativeBridge.clientTrustedPeer(handle))
        if (record.optString("type") != "trusted_peer") return
        saveClient(record.getString("peer_id"), record.getString("secret"), name)
    }

    private fun saveClient(id: String, secret: String, name: String) {
        val result = trusted.save(id, secret, name, target)
        if (result is TrustedPeerRepository.Saved.Failed) message = result.message
        saved = trusted.summaries()
    }

    private fun enroll(event: JSONObject) {
        val transaction = event.getLong("transaction_id")
        val id = event.getString("peer_id")
        val previous = trusted.peer(id)
        val secret = JSONObject(NativeBridge.hostTrustedEnrollmentSecret(handle, transaction))
        val result = trusted.save(id, secret.optString("secret"), event.optString("name"))
        if (!result.stored) {
            NativeBridge.hostRejectTrustedEnrollment(handle, transaction, "Credential storage unavailable")
            message = "Could not save pairing"
        } else if (!NativeBridge.hostAcceptTrustedEnrollment(handle, transaction)) {
            if (previous == null) trusted.remove(id).getOrThrow() else trusted.restore(previous)
            message = "Pairing expired"
        }
        saved = trusted.summaries()
    }

    private suspend fun poll(refreshLinks: Boolean, transport: String) {
        val raw = if (receiver) NativeBridge.hostPollEvents(handle) else NativeBridge.pollEvents(handle)
        RelayJson.pollError(raw)?.let { error(it.message) }
        val events = JSONArray(raw)
        for (i in 0 until events.length()) {
            val event = events.getJSONObject(i)
            when (event.optString("type")) {
                "mode_resolved", "direction_resolved" -> {
                    val next = when (event.optString("direction")) {
                        "mobile_to_desktop" -> "emitter"
                        "desktop_to_mobile" -> "receiver"
                        else -> event.getString("mode")
                    }
                    if ((receiver && next == "emitter") || (!receiver && next == "receiver")) {
                        changeMode(transport)
                        return
                    }
                }
                "trusted_enrollment_requested" -> if (receiver) enroll(event)
                "trusted_peer_available" -> if (!receiver) rememberClient(event.optString("name"))
                "error" -> message = event.optString("message")
                "disconnected" -> if (!receiver) {
                    message = event.optString("message")
                    closeSession()
                    return
                }
            }
        }
        val status = JSONObject(if (receiver) NativeBridge.hostStatus(handle) else NativeBridge.clientStatus(handle))
        check(status.has("sessions")) { status.optString("message") }
        sessions = RelayJson.sessions(status)
        if (refreshLinks) {
            if (receiver) updateAddresses(status.getInt("port"), transport, status.optString("address"))
            else {
                val usb = JSONObject(NativeBridge.usbLink()).optString("type") == "usb_link"
                if (hadUsb && !usb) discovery.usbLinkLost()
                hadUsb = usb
            }
        }
    }

    // The desktop retires the old connection after a flow change. Retire its
    // matching Android worker before starting the new listener. Opening a
    // microphone or a projection always requires a local user action.
    private suspend fun changeMode(transport: String) {
        closeSession()
        message = ""
        if (receiver) {
            receiver = false
            awaitingCapture = true
            return
        }
        start(
            JSONObject()
                .put("mode", "receiver")
                .put("port", receiverPort)
                .put("transport", transport),
            null,
        )
    }

    private suspend fun syncDiscovery() {
        val wanted = browsing || (handle != 0L && !receiver)
        if (wanted == discovering) return
        if (wanted) {
            when (val result = discovery.start(device) { discovering }) {
                is DiscoveryController.Started.Failed ->
                    message = result.message?.takeIf { it.isNotBlank() } ?: "Discovery unavailable"
                is DiscoveryController.Started.Ok -> {
                    discovering = true
                    if (!result.multicastAvailable) message = "Wi-Fi discovery unavailable. Enter the address manually."
                }
                DiscoveryController.Started.AlreadyRunning -> discovering = true
            }
        } else {
            discovering = false
            discovery.stop()
            peers = emptyList()
        }
    }

    private suspend fun closeSession() {
        polling?.takeUnless { it == currentCoroutineContext()[Job] }?.cancel()
        polling = null
        if (handle != 0L) {
            service.stopAndWait()
            if (receiver) {
                val response = JSONObject(NativeBridge.hostStop(handle))
                check(response.optString("type") == "host_stopped") { response.optString("message") }
                check(NativeBridge.hostRelease(handle)) { "Receiver is still stopping" }
            } else {
                NativeBridge.disconnect(handle)
                NativeBridge.release(handle)
            }
        }
        handle = 0L
        pin = ""
        qrTarget = ""
        qrRows = JSONArray()
        addresses = emptyList()
        sessions = emptyList()
        syncDiscovery()
    }

    private fun updateAddresses(port: Int, transport: String, advertised: String) {
        // The relay binds one IPv4 interface and reports it again after migration.
        addresses = when {
            transport == "adb" -> listOf("127.0.0.1:$port")
            advertised.isBlank() || advertised == "null" -> emptyList()
            else -> listOf("$advertised:$port")
        }
        val address = addresses.firstOrNull().orEmpty()
        if (address == qrTarget) return
        qrTarget = address
        qrRows = JSONArray()
        if (address.isEmpty() || pin.length > 128) return
        val uri = "qpw-relay://$address?pinEncoded=" + android.net.Uri.encode(pin)
        val bits = QRCodeWriter().encode(uri, BarcodeFormat.QR_CODE, 1, 1)
        for (y in 0 until bits.height) {
            qrRows.put(buildString {
                for (x in 0 until bits.width) append(if (bits[x, y]) '1' else '0')
            })
        }
    }

    // Allowlist fields. Raw JNI events and stored credentials never cross into the page.
    private fun publish() {
        publicState.value = JSONObject()
            .put("active", handle != 0L)
            .put("awaitingCapture", awaitingCapture)
            .put("mode", if (receiver) "receiver" else "emitter")
            .put("source", if (source == CaptureSource.DEVICE_PLAYBACK) "playback" else "mic")
            .put("volume", (RelayService.volume * 100).roundToInt())
            .put("pin", pin)
            .put("addresses", JSONArray(addresses))
            .put("qr", qrRows)
            .put("message", message)
            .put("peers", JSONArray(RelayJson.discoveredPeersJson(peers)))
            .put("saved", JSONArray(saved.map { JSONObject().put("id", it.peerId).put("name", it.name).put("address", it.address) }))
            .put("sessions", JSONArray(sessions.map {
                JSONObject().put("name", it.name).put("address", it.address).put("link", it.link)
                    .put("audio", it.audioChannelState).put("control", it.controlState)
            }))
            .toString()
    }
}
