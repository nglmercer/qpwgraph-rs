package io.qpwgraph.relay

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.BitmapFactory
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.webkit.WebView
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.FileProvider
import androidx.lifecycle.lifecycleScope
import androidx.webkit.JavaScriptReplyProxy
import androidx.webkit.WebViewAssetLoader
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import com.google.zxing.BinaryBitmap
import com.google.zxing.RGBLuminanceSource
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

internal class PhoneBridge(private val activity: ComponentActivity) {
    private val relay get() = (activity.application as RelayApplication).relay
    private var page: JavaScriptReplyProxy? = null
    private var subscription: Job? = null
    private var pending: JSONObject? = null
    private var photo: File? = null
    private val permissions = activity.registerForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions(),
    ) {
        val request = pending ?: return@registerForActivityResult
        if (request.optString("mode") == "emitter" && missing(Manifest.permission.RECORD_AUDIO)) {
            fail("microphone")
        } else prepareCapture(request)
    }
    private val projection = activity.registerForActivityResult(
        ActivityResultContracts.StartActivityForResult(),
    ) { result ->
        val request = pending ?: return@registerForActivityResult
        if (result.resultCode == Activity.RESULT_OK && result.data != null) {
            begin(request, result.data)
        } else fail("projection")
    }
    private val camera = activity.registerForActivityResult(ActivityResultContracts.TakePicture()) { ok ->
        val file = photo ?: return@registerForActivityResult
        photo = null
        activity.lifecycleScope.launch {
            val payload = withContext(Dispatchers.IO) {
                try {
                    if (ok) runCatching { decodeQr(file) }.getOrNull() else null
                } finally {
                    file.delete()
                }
            }
            if (payload == null) fail("qr")
            else reply(JSONObject().put("scan", payload).toString())
        }
    }

    fun attach(web: WebView) {
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)) return
        val origin = "http://${WebViewAssetLoader.DEFAULT_DOMAIN}"
        WebViewCompat.addWebMessageListener(web, "phoneAudio", setOf(origin)) { _, message, _, mainFrame, reply ->
            if (!mainFrame) return@addWebMessageListener
            val data = message.data ?: return@addWebMessageListener
            if (data.length > 4096) return@addWebMessageListener
            val request = runCatching { JSONObject(data) }.getOrNull() ?: return@addWebMessageListener
            if (request.optString("action") == "subscribe") {
                page = reply
                subscription?.cancel()
                subscription = activity.lifecycleScope.launch {
                    relay.state.collect { this@PhoneBridge.reply(it) }
                }
                return@addWebMessageListener
            }
            if (page == null || pending != null || photo != null) return@addWebMessageListener
            try {
                when (request.optString("action")) {
                    "start" -> {
                        pending = request
                        val needed = mutableListOf<String>()
                        if (Build.VERSION.SDK_INT >= 33 && missing(Manifest.permission.POST_NOTIFICATIONS)) {
                            needed.add(Manifest.permission.POST_NOTIFICATIONS)
                        }
                        if (request.optString("mode") == "emitter" && missing(Manifest.permission.RECORD_AUDIO)) {
                            needed.add(Manifest.permission.RECORD_AUDIO)
                        }
                        if (needed.isEmpty()) prepareCapture(request) else permissions.launch(needed.toTypedArray())
                    }
                    "scan" -> {
                        val directory = File(activity.cacheDir, "qr").apply { mkdirs() }
                        val file = File.createTempFile("scan", ".jpg", directory)
                        photo = file
                        camera.launch(FileProvider.getUriForFile(activity, "${activity.packageName}.qr", file))
                    }
                    else -> relay.command(request)
                }
            } catch (_: Exception) {
                photo?.delete()
                photo = null
                fail("unavailable")
            }
        }
    }

    private fun missing(permission: String) =
        activity.checkSelfPermission(permission) != PackageManager.PERMISSION_GRANTED

    private fun prepareCapture(request: JSONObject) {
        if (request.optString("mode") != "emitter" || request.optString("source") != "playback") {
            begin(request, null)
            return
        }
        if (Build.VERSION.SDK_INT < 29) return fail("projection")
        val manager = activity.getSystemService(MediaProjectionManager::class.java)
        runCatching { projection.launch(manager.createScreenCaptureIntent()) }.onFailure { fail("projection") }
    }

    private fun begin(request: JSONObject, grant: Intent?) {
        activity.lifecycleScope.launch {
            relay.command(request, grant).join()
            pending = null
            reply("""{"complete":true}""")
        }
    }

    private fun fail(code: String) {
        pending = null
        reply(JSONObject().put("error", code).toString())
    }

    private fun reply(json: String) {
        if (WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)) {
            page?.postMessage(json)
        }
    }

    fun detach() {
        page = null
        val subscribed = subscription != null
        subscription?.cancel()
        subscription = null
        photo?.delete()
        photo = null
        if (subscribed) relay.command(JSONObject().put("action", "browse").put("enabled", false))
    }

    private fun decodeQr(file: File): String {
        val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(file.path, options)
        while (maxOf(options.outWidth, options.outHeight) / options.inSampleSize.coerceAtLeast(1) > 1800) {
            options.inSampleSize = options.inSampleSize.coerceAtLeast(1) * 2
        }
        options.inJustDecodeBounds = false
        val bitmap = requireNotNull(BitmapFactory.decodeFile(file.path, options))
        val pixels = IntArray(bitmap.width * bitmap.height)
        bitmap.getPixels(pixels, 0, bitmap.width, 0, 0, bitmap.width, bitmap.height)
        val source = RGBLuminanceSource(bitmap.width, bitmap.height, pixels)
        bitmap.recycle()
        return QRCodeReader().decode(BinaryBitmap(HybridBinarizer(source))).text
    }
}
