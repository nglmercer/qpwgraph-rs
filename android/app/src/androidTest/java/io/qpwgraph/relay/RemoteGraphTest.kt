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
        enterAddress(view, "192.168.1.10")
        awaitScript(view, "!!document.querySelector('.consent input') && document.querySelector('form button').disabled")
        evaluate(view, "document.querySelector('.consent input').click()")
        awaitScript(view, "!document.querySelector('form button').disabled")
        enterAddress(view, "192.168.1.11")
        awaitScript(view, "document.querySelector('form button').disabled")
        submitAddress(view, "http://127.0.0.1")
        awaitScript(view, "document.querySelector('#address')?.getAttribute('aria-invalid') === 'true'")
        connect(view, "ws://127.0.0.1:48126")
        awaitScript(view, "!!document.querySelector('[role=status]')?.textContent && !document.querySelector('[data-graph-node]')")
        evaluate(view, "document.querySelector('.phone').click()")
        awaitScript(view, "!!document.querySelector('dialog[open]')")
        scenario.onActivity { it.onBackPressedDispatcher.onBackPressed() }
        awaitScript(view, "!document.querySelector('dialog[open]') && location.hash === '#graph'")
        scenario.onActivity { it.onBackPressedDispatcher.onBackPressed() }
        SystemClock.sleep(1_000)
        awaitScript(view, "document.querySelector('#address')?.value === 'ws://127.0.0.1:48126'")
        scenario.recreate()
        awaitScript(webView(scenario), "document.querySelector('#address')?.value === 'ws://127.0.0.1:48126'")
    }

    @Test
    fun receiverSurvivesBackgroundAndRecreationUntilNotificationStop() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val app = instrumentation.targetContext.applicationContext as RelayApplication
        if (android.os.Build.VERSION.SDK_INT >= 33) {
            instrumentation.uiAutomation.grantRuntimePermission(app.packageName, android.Manifest.permission.POST_NOTIFICATIONS)
        }
        withGraph { scenario, view ->
            val show = "document.querySelector('.phone').click()"
            val stop = "!!document.querySelector('#phone-stop')"
            evaluate(view, show)
            awaitScript(view, "!!document.querySelector('#phone-start:enabled')")
            evaluate(view, "document.querySelector('#phone-start').click()")
            try {
                awaitScript(view, stop)
                val initial = org.json.JSONObject(app.relay.state.value)
                val manager = app.getSystemService(android.app.NotificationManager::class.java)
                scenario.moveToState(androidx.lifecycle.Lifecycle.State.CREATED)
                SystemClock.sleep(1200)
                scenario.moveToState(androidx.lifecycle.Lifecycle.State.RESUMED)
                scenario.recreate()
                val next = webView(scenario)
                awaitScript(next, "!!document.querySelector('.phone')")
                evaluate(next, show)
                awaitScript(next, stop)
                check(initial.getString("pin") == org.json.JSONObject(app.relay.state.value).getString("pin"))
                val notification = manager.activeNotifications.single { it.id == 48123 }
                notification.notification.actions.single().actionIntent.send()
                awaitScript(next, "!document.querySelector('#phone-stop')")
                check(manager.activeNotifications.none { it.id == 48123 })
            } finally {
                kotlinx.coroutines.runBlocking { app.relay.command(org.json.JSONObject().put("action", "stop")).join() }
            }
        }
    }

    // Opt in only with a disposable Rust --demo service (see android/README.md).
    @Test
    fun demoVolumeSurvivesNewConnection() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("rustDemo") == "true")
        val address = "127.0.0.1:48125"
        val slider = """document.querySelector('[data-graph-node="1"] input[type=range]')"""
        var target = "0.42"
        withGraph { scenario, view ->
            connect(view, address)
            awaitScript(view, "!!$slider")
            evaluate(view, """document.querySelector('aside button[aria-label="Preferences"]').click()""")
            awaitScript(view, "!!document.querySelector('[role=dialog]')")
            scenario.onActivity { it.onBackPressedDispatcher.onBackPressed() }
            awaitScript(view, "!document.querySelector('[role=dialog]') && !!$slider")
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

    private fun enterAddress(view: WebView, address: String) {
        evaluate(view, """
            (() => {
                const field = document.querySelector('#address')
                field.value = '$address'
                field.dispatchEvent(new Event('input', { bubbles: true }))
            })()
        """.trimIndent())
    }

    private fun submitAddress(view: WebView, address: String) {
        enterAddress(view, address)
        awaitScript(view, "document.querySelector('#address')?.value === '$address' && !document.querySelector('form button')?.disabled")
        evaluate(view, "document.querySelector('#address').form.requestSubmit()")
    }

    private fun awaitScript(view: WebView, script: String) {
        val deadline = SystemClock.elapsedRealtime() + 30_000
        while (SystemClock.elapsedRealtime() < deadline) {
            if (evaluate(view, script) == "true") return
            SystemClock.sleep(200)
        }
        error("Timed out waiting for $script. Body: " + evaluate(view, "document.querySelector('[role=alert]')?.innerText"))
    }

    private fun evaluate(view: WebView, script: String): String {
        val result = CompletableFuture<String>()
        view.post { view.evaluateJavascript(script) { result.complete(it) } }
        return result.get(10, TimeUnit.SECONDS)
    }
}
