package io.qpwgraph.relay

import android.content.Intent
import android.os.Bundle
import android.webkit.WebView
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import io.qpwgraph.relay.ui.theme.QpwRelayTheme

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            QpwRelayTheme {
                Surface(Modifier.fillMaxSize()) {
                    RemoteControl()
                }
            }
        }
    }

    @Composable
    private fun RemoteControl() {
        val preferences = remember { getSharedPreferences("remote", MODE_PRIVATE) }
        var address by rememberSaveable { mutableStateOf(preferences.getString("address", "").orEmpty()) }
        var endpoint by rememberSaveable { mutableStateOf<String?>(null) }
        var failed by remember { mutableStateOf(false) }
        val target = endpoint
        if (target != null) {
            BackHandler { endpoint = null }
            Column(Modifier.safeDrawingPadding()) {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Text(target, Modifier.weight(1f).padding(start = 12.dp), maxLines = 1)
                    TextButton(onClick = { endpoint = null }) { Text(stringResource(R.string.remote_disconnect)) }
                }
                AndroidView(
                    modifier = Modifier.fillMaxSize(),
                    factory = { context ->
                        remoteGraphView(context, target) {
                            failed = true
                            endpoint = null
                        }
                    },
                    onRelease = { (it as? WebView)?.destroy() },
                )
            }
            return
        }

        val url = remoteEndpoint(address)
        val invalid = address.isNotBlank() && url == null
        Column(
            Modifier.safeDrawingPadding().verticalScroll(rememberScrollState()).padding(24.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text(stringResource(R.string.remote_title), style = MaterialTheme.typography.headlineMedium)
            OutlinedTextField(
                value = address,
                onValueChange = { address = it },
                modifier = Modifier.fillMaxWidth(),
                label = { Text(stringResource(R.string.remote_address)) },
                placeholder = { Text("192.168.1.10:48124") },
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                singleLine = true,
                isError = invalid,
            )
            if (invalid || failed) {
                Text(
                    stringResource(if (invalid) R.string.remote_invalid else R.string.remote_error),
                    color = MaterialTheme.colorScheme.error,
                )
            }
            Button(
                enabled = url != null,
                onClick = {
                    preferences.edit().putString("address", address.trim()).apply()
                    failed = false
                    endpoint = url
                },
                modifier = Modifier.fillMaxWidth(),
            ) { Text(stringResource(R.string.remote_connect)) }
            TextButton(onClick = { startActivity(Intent(this@MainActivity, RelayActivity::class.java)) }) {
                Text(stringResource(R.string.remote_relay))
            }
        }
    }
}
