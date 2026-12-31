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
   The default WS port is 48124. For a non-loopback WS address confirm
   unencrypted control on your trusted network before connecting. WSS requires a TLS proxy. Tap **Connect**.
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

## This phone

Open **This phone** from the launcher or graph toolbar. The desktop relay panel
still operates the computer. Both endpoints use Opus at 48 kHz stereo.

- **Receiver** plays desktop audio on Android. Choose a port (48123 by
  default), start audio and enter the displayed address and PIN on the PC
  transmitter. The QR follows the active listener address. The slider adjusts phone playback gain.
- **Transmitter** sends the microphone or eligible app playback to the PC.
  Start the desktop receiver first. Select a discovered receiver, enter its
  address and PIN, paste its QR payload or photograph the QR with the system
  camera. Android requires audio permission and, for app capture, Android 10+
  and a fresh screen capture grant. Select the entire screen when required.
  Apps may opt out. Stop and restart to change sources.
- For ADB set both endpoints to ADB and use loopback. With a phone receiver
  run `adb forward tcp:48123 tcp:48123`. With a PC receiver run
  `adb reverse tcp:48123 tcp:48123`. Normal Wi-Fi and USB tethering use Auto.

When the desktop switches to transmitting, the phone replaces its capture
worker with a receiver on the last listening port (48123 by default).
When a desktop switches to receiving, only its session ends. The phone keeps
playing the other desktops. To transmit, stop the receiver on the phone,
select the desktop and tap
**Start audio** to authorize transmission.

The foreground service runs independently of the WebView. Grant notification
permission for the **Stop** action. Reopening the app subscribes to the same
session. Active sessions use the relay engine's authenticated resume and
discovery for link changes. After a terminal disconnect, select a paired
receiver and start again. Android Keystore protects the pairing credentials.
Use **Paired devices** while stopped to forget one. The PIN stays in memory.

## Build the app

With JDK 17, Android SDK 35, Node.js 24 and Bun 1.5 on PATH:

```bash
(cd apps/desktop && bun install --frozen-lockfile)
sdkmanager "ndk;28.2.13676358"
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
cargo install cargo-ndk --version 4.1.2 --locked
android/build-audio.sh
(cd android && ./gradlew :app:lintDebug :app:assembleDebug :app:assembleDebugAndroidTest)
```

Gradle packages the same Vue sources used on desktop. The Android activity
hosts the WebView and handles system insets, back navigation and renderer
cleanup. The address form, connection, graph and settings all run in Vue.
The address is saved in WebView local storage.

Run the audio build from the repository root with ANDROID_HOME set after
changing the relay engine. Without the JNI libraries the APK supports remote
graph control only. The phone panel needs WebMessageListener support.
