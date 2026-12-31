package io.qpwgraph.relay

import android.os.SystemClock
import android.view.ViewGroup
import android.webkit.WebView
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.util.concurrent.CompletableFuture
import java.util.concurrent.TimeUnit

@RunWith(AndroidJUnit4::class)
class RemoteGraphTest {
    @Test
    fun invalidOfflineAndBack() = withGraph { scenario, view ->
        submitAddress(view, "http://127.0.0.1")
        awaitScript(view, "document.querySelector('#address')?.getAttribute('aria-invalid') === 'true'")
        connect(view, "ws://127.0.0.1:48126")
        awaitScript(view, "!!document.querySelector('[role=status]')?.textContent && !document.querySelector('[data-graph-node]')")
        scenario.onActivity { it.onBackPressedDispatcher.onBackPressed() }
        SystemClock.sleep(1_000)
        awaitScript(view, "document.querySelector('#address')?.value === 'ws://127.0.0.1:48126'")
        scenario.recreate()
        awaitScript(webView(scenario), "document.querySelector('#address')?.value === 'ws://127.0.0.1:48126'")
    }

    // Opt in only with a disposable Rust --demo service (see android/README.md).
    @Test
    fun demoVolumeSurvivesNewConnection() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("rustDemo") == "true")
        val address = "127.0.0.1:48125"
        val slider = """document.querySelector('[data-graph-node="1"] input[type=range]')"""
        var target = "0.42"
        withGraph { _, view ->
            connect(view, address)
            awaitScript(view, "!!$slider")
            if (evaluate(view, "$slider.value === '0.42'") == "true") target = "0.68"
            val script = """
                (() => {
                    const slider = $slider
                    slider.value = '$target'
                    return slider.dispatchEvent(new Event('input', { bubbles: true }))
                })()
            """.trimIndent()
            assertEquals("true", evaluate(view, script))
            // A successful write enables undo once the server has acknowledged it.
            awaitScript(view, "!!document.querySelector('aside button[aria-label=\"Undo\"]:enabled')")
            evaluate(view, "document.querySelector('header button').click()")
            awaitScript(view, "document.querySelector('#address')?.value === '$address'")
        }
        withGraph { _, view ->
            connect(view, address)
            awaitScript(view, "$slider?.value === '$target'")
        }
    }

    private fun withGraph(test: (ActivityScenario<MainActivity>, WebView) -> Unit) {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            val graph = webView(scenario)
            awaitScript(graph, "!!document.querySelector('#address')")
            test(scenario, graph)
        }
    }

    private fun webView(scenario: ActivityScenario<MainActivity>): WebView {
        lateinit var graph: WebView
        scenario.onActivity { activity ->
            graph = activity.findViewById<ViewGroup>(android.R.id.content).getChildAt(0) as WebView
        }
        return graph
    }

    private fun connect(view: WebView, address: String) {
        submitAddress(view, address)
        awaitScript(view, "!!document.querySelector('header button')")
    }

    private fun submitAddress(view: WebView, address: String) {
        evaluate(view, """
            (() => {
                const field = document.querySelector('#address')
                field.value = '$address'
                field.dispatchEvent(new Event('input', { bubbles: true }))
            })()
        """.trimIndent())
        awaitScript(view, "document.querySelector('#address')?.value === '$address' && !document.querySelector('form button')?.disabled")
        evaluate(view, "document.querySelector('#address').form.requestSubmit()")
    }

    private fun awaitScript(view: WebView, script: String) {
        val deadline = SystemClock.elapsedRealtime() + 30_000
        while (SystemClock.elapsedRealtime() < deadline) {
            if (evaluate(view, script) == "true") return
            SystemClock.sleep(200)
        }
        error("Timed out waiting for $script. Body: " + evaluate(view, "document.body?.innerText"))
    }

    private fun evaluate(view: WebView, script: String): String {
        val result = CompletableFuture<String>()
        view.post { view.evaluateJavascript(script) { result.complete(it) } }
        return result.get(10, TimeUnit.SECONDS)
    }
}
