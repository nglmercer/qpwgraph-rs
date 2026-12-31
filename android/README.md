# qpwgraph Android

## Remote control

The launcher opens **Remote control** in Android System WebView. The bundled
Vue app connects directly to the desktop service using its WebSocket transport.

1. Start the service on the computer. For example, replace the example IP
   with the computer's address on a trusted private network.

   ```bash
   cargo run -p pw-graph-ui-service --features pipewire --bin qpwgraph-ui-service -- --listen 192.168.1.10:48124
   ```

   The socket grants graph control without authentication. Restrict access
   to the phone using a firewall. Plain WS traffic is unencrypted. For USB
   testing keep the default loopback listener, run
   `adb reverse tcp:48124 tcp:48124` and enter `127.0.0.1` on the phone.
2. Enter the host, `host:port`, or a full `ws://` or `wss://` address.
   The default WS port is 48124. WSS requires a TLS proxy. Tap **Connect**.
3. Drag the canvas to pan and use +/− to zoom. Tap a link and use the
   disconnect action in the sidebar to remove it. Drag between ports to
   reconnect. **Disconnect** in the top bar returns to the address form.
   The app remembers the address and reconnects when returning to the graph.

### WebView integration check

Start a disposable service from the repository root with
`cargo run -p pw-graph-ui-service -- --demo --listen 127.0.0.1:48125`.
With the debug and test APKs installed on an emulator, run the following
to change node 1's volume and read it back through a fresh WebView.

```bash
adb reverse tcp:48125 tcp:48125
adb shell am instrument -w -e class io.qpwgraph.relay.RemoteGraphTest -e rustDemo true io.qpwgraph.relay.test/androidx.test.runner.AndroidJUnitRunner
```

## Build the app

With JDK 17, Android SDK 35, Node.js 24 and Bun 1.5 on PATH:

```bash
(cd apps/desktop && bun install --frozen-lockfile)
(cd android && ./gradlew :app:lintDebug :app:assembleDebug :app:assembleDebugAndroidTest)
```

Gradle packages the same Vue sources used on desktop. The Android activity
hosts the WebView and handles system insets, back navigation and renderer
cleanup. The address form, connection, graph and settings all run in Vue.
The address is saved in WebView local storage.

The WebView controls the remote desktop, including its existing relay panel.
Phone capture and playback would need a WebView-based relay implementation.
