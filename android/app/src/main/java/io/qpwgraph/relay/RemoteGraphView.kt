package io.qpwgraph.relay

import android.annotation.SuppressLint
import android.content.Context
import android.net.Uri
import android.view.View
import android.webkit.*
import androidx.webkit.WebViewAssetLoader

@SuppressLint("SetJavaScriptEnabled")
internal fun remoteGraphView(context: Context, endpoint: String, onFailure: () -> Unit): View {
    val view = try {
        WebView(context)
    } catch (error: RuntimeException) {
        return View(context).apply { post(onFailure) }
    }
    // Match the asset origin to the socket scheme to avoid enabling mixed content.
    val scheme = if (endpoint.startsWith("wss:")) "https" else "http"
    val loader = WebViewAssetLoader.Builder()
        .setHttpAllowed(scheme == "http")
        .addPathHandler("/", WebViewAssetLoader.AssetsPathHandler(context))
        .build()
    view.settings.apply {
        allowFileAccess = false
        allowContentAccess = false
        domStorageEnabled = true
        javaScriptEnabled = true
    }
    view.webViewClient = object : WebViewClient() {
        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest) = true

        override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse =
            loader.shouldInterceptRequest(request.url)
                ?: WebResourceResponse("text/plain", "utf-8", 404, "Not Found", emptyMap(), null)

        override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
            onFailure()
            return true
        }
    }
    view.loadUrl("$scheme://${WebViewAssetLoader.DEFAULT_DOMAIN}/index.html#${Uri.encode(endpoint)}")
    return view
}
