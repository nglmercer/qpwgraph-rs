package io.qpwgraph.relay

import android.annotation.SuppressLint
import android.os.Bundle
import android.view.ViewGroup
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.updatePadding
import androidx.webkit.WebViewAssetLoader

class MainActivity : ComponentActivity() {
    private val bridge = PhoneBridge(this)
    private var browser: WebView? = null

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (WebView.getCurrentWebViewPackage() == null) {
            finish()
            return
        }
        // Serve only packaged files. The HTTP origin allows LAN ws:// without mixed content.
        val assets = WebViewAssetLoader.Builder()
            .setHttpAllowed(true)
            .addPathHandler("/", WebViewAssetLoader.AssetsPathHandler(this))
            .build()
        val web = WebView(this)
        browser = web
        bridge.attach(web)
        web.settings.apply {
            allowFileAccess = false
            allowContentAccess = false
            domStorageEnabled = true
            javaScriptEnabled = true
        }
        web.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest) = true

            override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse =
                assets.shouldInterceptRequest(request.url)
                    ?: WebResourceResponse("text/plain", "utf-8", 404, "Not Found", emptyMap(), null)

            override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
                releaseBrowser()
                if (!isFinishing) recreate()
                return true
            }
        }
        setContentView(web)
        ViewCompat.setOnApplyWindowInsetsListener(findViewById(android.R.id.content)) { view, insets ->
            val safe = insets.getInsets(WindowInsetsCompat.Type.systemBars() or
                WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime())
            view.updatePadding(safe.left, safe.top, safe.right, safe.bottom)
            WindowInsetsCompat.CONSUMED
        }
        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                web.evaluateJavascript(
                    """
                    (() => {
                        const dialog = document.querySelector('dialog[open]');
                        if (dialog) {
                            dialog.close();
                            return true;
                        }
                        const modal = document.querySelector('[role="dialog"][aria-modal="true"]');
                        if (modal) {
                            modal.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape', bubbles: true}));
                            return true;
                        }
                        if (location.hash === '#graph') {
                            history.back();
                            return true;
                        }
                        return false;
                    })()
                    """.trimIndent(),
                ) { handled ->
                    if (handled != "true" && browser === web && !isFinishing) {
                        if (web.canGoBack()) web.goBack() else finish()
                    }
                }
            }
        })
        web.loadUrl("http://${WebViewAssetLoader.DEFAULT_DOMAIN}/index.html")
    }

    private fun releaseBrowser() {
        val web = browser ?: return
        browser = null
        bridge.detach()
        (web.parent as? ViewGroup)?.removeView(web)
        web.destroy()
    }

    override fun onDestroy() {
        releaseBrowser()
        super.onDestroy()
    }
}
