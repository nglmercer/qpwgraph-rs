package io.qpwgraph.relay

import android.os.SystemClock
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
    fun bundledGraphLoadsWithoutService() {
        withGraph("ws://127.0.0.1:1") { view ->
            awaitScript(view, "!!document.querySelector('[role=status]')?.textContent && !document.querySelector('[data-graph-node]')")
        }
    }

    // Opt in only with a disposable Rust --demo service (see android/README.md).
    @Test
    fun demoVolumeSurvivesNewConnection() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("rustDemo") == "true")
        val endpoint = "ws://127.0.0.1:48125"
        val slider = """document.querySelector('[data-graph-node="1"] input[type=range]')"""
        var target = "0.42"
        withGraph(endpoint) { view ->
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
            awaitScript(view, "$slider.value === '$target'")
            SystemClock.sleep(1000)
        }
        withGraph(endpoint) { view ->
            awaitScript(view, "$slider?.value === '$target'")
        }
    }

    private fun withGraph(endpoint: String, test: (WebView) -> Unit) {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            lateinit var graph: WebView
            scenario.onActivity { activity ->
                graph = remoteGraphView(activity, endpoint) { error("Renderer failed") } as WebView
                activity.setContentView(graph)
            }
            try {
                test(graph)
            } finally {
                scenario.onActivity {
                    it.setContentView(android.view.View(it))
                    graph.destroy()
                }
            }
        }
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
