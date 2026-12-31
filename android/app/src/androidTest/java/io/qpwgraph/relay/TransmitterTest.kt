package io.qpwgraph.relay

import android.Manifest
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Test
import org.junit.runner.RunWith
import java.util.UUID

@RunWith(AndroidJUnit4::class)
class TransmitterTest {
    @Test
    fun switchingOneEmitterKeepsTheOtherSessionPlaying() {
        val app = InstrumentationRegistry.getInstrumentation().targetContext.applicationContext as RelayApplication
        val relay = app.relay
        val ids = List(2) { UUID.randomUUID().toString() }
        val clients = mutableListOf<Long>()
        ActivityScenario.launch(MainActivity::class.java).use {
            runBlocking {
                try {
                    val request = JSONObject().put("action", "start").put("mode", "receiver")
                        .put("transport", "auto").put("port", 48128).put("pin", "123456")
                    relay.command(request).join()
                    val address = JSONObject(relay.state.value).getJSONArray("addresses").getString(0)
                    val sessions = ids.mapIndexed { index, id ->
                        val client = RelayJson.createdHandle(
                            NativeBridge.createMode("PC $index", id, "[]", "emitter", 0L, "opus", "auto", 48000, 2, 20),
                        ) { "Client creation failed" }
                        clients.add(client)
                        JSONObject(NativeBridge.connect(client, address, "123456")).getLong("session")
                    }
                    val samples = FloatArray(1920) { 0.25f }
                    withTimeout(8000) {
                        while (true) {
                            clients.forEach { NativeBridge.pushCapture(it, samples, samples.size) }
                            val peers = JSONObject(relay.state.value).getJSONArray("sessions")
                            if (peers.length() == 2) break
                            delay(20)
                        }
                    }
                    val offer = JSONObject(NativeBridge.offerMode(clients.first(), sessions.first(), "receiver", 1L))
                    check(offer.getString("type") == "mode_offered")
                    withTimeout(8000) {
                        while (true) {
                            val state = JSONObject(relay.state.value)
                            check(state.getBoolean("active") && state.getString("mode") == "receiver")
                            val live = state.getJSONArray("sessions")
                            val queued = NativeBridge.pushCapture(clients.last(), samples, samples.size)
                            if (state.getBoolean("awaitingCapture") && live.length() == 1 &&
                                live.getJSONObject(0).getString("name") == "PC 1" && queued == samples.size
                            ) break
                            delay(20)
                        }
                    }
                } finally {
                    clients.forEach { client ->
                        NativeBridge.disconnect(client)
                        NativeBridge.release(client)
                    }
                    relay.command(JSONObject().put("action", "stop")).join()
                    ids.forEach { id -> relay.command(JSONObject().put("action", "forget").put("id", id)).join() }
                }
            }
        }
    }

    @Test
    fun microphoneFramesReachReceiverAfterPinAndTrustedHandshake() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val app = instrumentation.targetContext.applicationContext as RelayApplication
        instrumentation.uiAutomation.grantRuntimePermission(app.packageName, Manifest.permission.RECORD_AUDIO)
        ActivityScenario.launch(MainActivity::class.java).use {
            val id = UUID.randomUUID().toString()
            val host = RelayJson.createdHandle(
                NativeBridge.hostCreateMode(
                    "test receiver", id, "[]", "123456", 48129, "opus", "adb", "receiver",
                    0L, 48000, 2, 20,
                ),
            ) { "Host creation failed" }
            val relay = app.relay
            val stop = JSONObject().put("action", "stop")
            try {
                val started = JSONObject(NativeBridge.hostStart(host))
                check(started.optString("type") == "host_started") { started.optString("message") }
                val request = JSONObject().put("action", "start").put("mode", "emitter")
                    .put("target", "127.0.0.1:48129").put("transport", "adb").put("pin", "123456")
                runBlocking {
                    repeat(2) { attempt ->
                        val start = relay.command(request)
                        withTimeout(15000) {
                            while (true) {
                                val events = JSONArray(NativeBridge.hostPollEvents(host))
                                for (index in 0 until events.length()) {
                                    val event = events.getJSONObject(index)
                                    if (event.optString("type") == "trusted_enrollment_requested") {
                                        check(attempt == 0)
                                        check(NativeBridge.hostAcceptTrustedEnrollment(host, event.getLong("transaction_id")))
                                    }
                                }
                                if (start.isCompleted) {
                                    val state = JSONObject(relay.state.value)
                                    check(state.getBoolean("active")) { state.optString("message") }
                                    val saved = state.getJSONArray("saved")
                                    if ((0 until saved.length()).any { saved.getJSONObject(it).getString("id") == id }) break
                                    check(state.optString("message").isEmpty()) { state.optString("message") }
                                }
                                delay(25)
                            }
                        }
                        check(!relay.state.value.contains("\"secret\""))
                        val samples = FloatArray(1920)
                        withTimeout(8000) {
                            while (NativeBridge.hostPullPlayback(host, samples) <= 0) delay(20)
                        }
                        if (attempt == 1) {
                            val sessions = JSONObject(NativeBridge.hostStatus(host)).getJSONArray("sessions")
                            val session = sessions.getJSONObject(sessions.length() - 1).getLong("id")
                            val offer = JSONObject(NativeBridge.hostOfferMode(host, session, "emitter", 1L))
                            check(offer.getString("type") == "mode_offered")
                            withTimeout(8000) {
                                while (JSONObject(relay.state.value).getString("mode") != "receiver") delay(25)
                            }
                            val switched = JSONObject(relay.state.value)
                            check(switched.getBoolean("active")) { switched.optString("message") }
                            check(switched.getJSONArray("addresses").getString(0) == "127.0.0.1:48123")
                        }
                        relay.command(stop).join()
                        request.put("peerId", id).remove("pin")
                    }
                }
            } finally {
                runBlocking {
                    relay.command(stop).join()
                    relay.command(JSONObject().put("action", "forget").put("id", id)).join()
                }
                NativeBridge.hostStop(host)
                NativeBridge.hostRelease(host)
            }
        }
    }
}
