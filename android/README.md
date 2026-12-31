# qpwgraph Android

## Remote control

The launcher opens **Remote control**. The APK bundles the desktop Vue app
and connects its WebSocket transport directly to the desktop service. This
mode requires Android System WebView and works without the audio JNI library.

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

## Phone audio relay

Open **Phone audio relay** to use the existing capture and playback controls.
These require the native library below.

## Build the native library

Install Android Studio, the Android SDK/NDK, Rust Android targets, and
`cargo-ndk`. The supported development/release ABIs are `arm64-v8a` and
`x86_64`; `armeabi-v7a` remains available for 32-bit ARM devices:

```bash
rustup target add aarch64-linux-android x86_64-linux-android armv7-linux-androideabi
cargo install cargo-ndk
cargo ndk -t arm64-v8a -o android/app/src/main/jniLibs build \
  -p pw-graph-relay-android --release
cargo ndk -t x86_64 -o android/app/src/main/jniLibs build \
  -p pw-graph-relay-android --release
```

Set `ANDROID_NDK_HOME`, `ANDROID_NDK_ROOT`, and `ANDROID_NDK` to the same
installed NDK before running `cargo ndk`; the vendored Opus build uses that
CMake toolchain.
Do not commit generated `.so` files.

## Build the app

Install Bun 1.5 and Node.js 24. Run `bun install --frozen-lockfile` in
`apps/desktop` first. Gradle builds the Vue assets into the app build directory
with Bun on PATH. Run the Gradle commands below from `android/`.

Open `android/` in Android Studio, or run the Gradle task from a machine with
the Android SDK configured:

```bash
./gradlew :app:assembleDebug
./gradlew :app:installDebug
```

The app requests `RECORD_AUDIO` for either capture source in **Phone → PC**:
microphone capture additionally needs the runtime microphone grant, while
device-playback capture needs `RECORD_AUDIO` plus one fresh Android 10+
MediaProjection consent. **PC → Phone** is playback-only on Android and does
not request microphone permission. Android 13+ notification permission is
requested for the foreground audio service. Pairing PINs are entered for the
current client or host lifetime and are not persisted; there is no insecure
app-wide default.

The app mirrors the desktop relay panel with two direction tabs:

- **Phone → PC** — connect to a desktop host and send phone audio.
- **PC → Phone** — run a receive-only Android host so the desktop can send
  audio to the phone. The default control port is `48123`, which the desktop
  probes for when it scans USB tether subnets, so keep it unless you have a
  conflict.

Discovery and trusted devices are secondary sections below the active
direction; they are not audio roles.

USB is not a manual link option: the app (like the desktop) auto-detects an
active USB tether, shows it under the tab bar, and `Auto` prefers it. After a
successful PIN pairing, the app stores a per-host credential encrypted with a
non-exportable Android Keystore AES-256-GCM key. Only ciphertext and peer
metadata are kept in `relay.xml`, and the file is excluded from backup/device
transfer. A later discovery result with the same stable peer ID can connect
without another PIN; unknown peers are never auto-connected. Phone → PC
settings provide global trusted auto-connect and a separate Wi-Fi opt-in; USB
is the default background candidate. Use Forget in Trusted devices to revoke a
credential immediately.

## Pair by QR code

The desktop **Phone → PC** tab renders the host's addresses and port and offers
a **Show QR** button while the host runs. The QR carries a
`qpw-relay://host:port?pin=123456` payload. In the Android **Phone → PC** tab,
tap **Scan QR** (camera permission required) to fill in the address and PIN
automatically, then press **Connect**. Plain `host:port` QR codes work too.

## Test over USB tethering

For the zero-configuration cable workflow, enable **USB tethering** on the
Android device and use the USB network address assigned to the phone/Linux
host:

1. Enable Android **USB tethering** and keep the phone unlocked.
2. On Linux, identify the USB/RNDIS interface, usually `usb0`, `rndis0`, or
   an `enx...` address; the desktop relay panel shows the detected link and
   its address automatically.
3. Start the desktop relay host with a PIN; its application default is the
   fixed TCP port `48123`, so the USB scanner can find it. If that port is
   occupied, choose another explicit port and enter that address manually.
4. Keep the preferred link on **Auto**: the relay panel auto-detects the USB
   tether and shows its address (for example `usb0 · 192.168.42.129`), and
   prefers the USB link automatically.
5. In Android, open the **Phone → PC** direction and start discovery from the
   Discovery section — the desktop host is probed over the USB tether directly.
   For the first connection, tap **Connect** and enter the same PIN used by the
   desktop host. The successful pairing is remembered; later USB appearances
   for that same host connect automatically.
6. Confirm the desktop shows a relay session and that the Relay Microphone or
   Relay Speaker node carries audio.

If Linux cannot ping the phone-side USB address, USB tethering is not active.
ADB connectivity does not prove network reachability.

## Relay over an ADB-only cable

ADB debugging can carry relay audio when the app's transport is set to **ADB
forwarding**. This mode uses two authenticated TCP streams (control plus a
length-framed encrypted audio stream), so it does not need UDP or USB
tethering. It is explicit rather than discoverable: set the target to
`127.0.0.1:48123` and create the matching ADB tunnel before connecting.

For **Phone → PC**, where the Android client connects to a desktop host, run on
the desktop:

```bash
adb reverse tcp:48123 tcp:48123
```

For **PC → Phone**, where the desktop client connects to an Android host, run
on the desktop:

```bash
adb forward tcp:48123 tcp:48123
```

Select **ADB forwarding** in the active direction's advanced settings, use
`127.0.0.1:48123`, and pair once with the host PIN. Keep the host on port
`48123` or use the same explicit port in the ADB command and target. ADB
forwarding does not provide peer discovery; QR and automatic USB discovery
still require a network link.

If ADB is selected but `127.0.0.1:48123` refuses the connection, create the
matching rule and retry. The app reports this as an ADB forwarding diagnostic,
not as a bad PIN. The secondary audio TCP stream reconnects independently from
the control stream with a fresh authenticated challenge/proof; removing and
recreating the forwarding rule should therefore restore audio without a new
PIN pairing.

## Use

1. Start the desktop qpwgraph-rs application with the default `relay` feature.
2. For Phone → PC, open the desktop relay panel, select the direction, set a
   six-digit PIN, and start the host.
3. In Android's **Phone → PC** tab, enter the desktop `host:port` and PIN, scan
   the host's QR code, or find it in the Discovery section.
4. Press **Connect**. For PC → Phone, select that direction on both devices,
   start the Android host, then connect from the desktop's PC → Phone tab.

Manual address entry remains supported as a fallback. The relay protocol uses
TCP control and UDP audio, so both devices must be able to reach each other
on the local network. VPNs, guest Wi-Fi isolation, and firewalls can block
the connection.

The app never auto-connects to an arbitrary discovered peer. The first pairing
requires the current PIN and explicit user approval; subsequent automatic
connections are limited to the stored credential and stable identity of that
same peer. USB tethering uses TCP plus encrypted UDP. ADB forwarding uses the
explicit TCP audio mode described above.

## Android verification

The fast checks do not need a device. From this directory, run:

```bash
./gradlew --no-daemon :app:testDebugUnitTest
./gradlew --no-daemon :app:lintDebug
./gradlew --no-daemon :app:assembleDebugAndroidTest
```

Instrumentation tests require a connected ARM64 device or an x86_64 emulator.
The suite includes native-library loading, invalid-handle safety, repeated JNI
handle creation/release, and receive-service start/stop cycles:

```bash
./gradlew --no-daemon :app:connectedDebugAndroidTest
```

Before installing a debug APK, verify that the native bridge was packaged for
the runtime ABI:

```bash
unzip -l app/build/outputs/apk/debug/app-debug.apk \
  | grep libpw_graph_relay_android.so
```

An x86_64 emulator must show `lib/x86_64/`; a modern physical ARM device must
show `lib/arm64-v8a/`. A missing ABI is a packaging error, not an audio
permission failure.

Microphone sessions best-effort enable Android's Acoustic Echo Canceler, Noise
Suppressor, and Automatic Gain Control when the device reports them as
available. Unsupported or failed optional effects do not prevent capture;
device-playback capture does not attach microphone effects.

### Physical-device validation checklist

For Phone → PC over USB tether: start the host, pair once,
confirm trusted credential creation, enable USB tethering, confirm the same
stable peer is discovered and reconnects without a PIN, verify audio, disable
USB, and verify the intended Wi-Fi resume/failover behavior.

For a live Wi-Fi → USB transition: establish audio, plug in USB and enable
tethering, verify whether policy keeps Wi-Fi until failure or the product's
authenticated migration path moves immediately, and confirm the status reports
the actual link.

For ADB: enable USB debugging, create the correct reverse/forward rule, select
ADB in the chosen direction, connect to `127.0.0.1:48123`, pair, verify
one-way audio, delete the forwarding rule, observe `Reconnecting audio`,
recreate it, and verify audio returns without PIN pairing. Also exercise
service death, process death, restart, retained trusted credentials, and
direction switching for stale handles.

The stable installation ID and encrypted trusted bearer credentials live in
Android's private `relay` preferences. The file is excluded from cloud backup
and device transfer so a restored copy cannot impersonate the original
installation. Deleting a trusted credential does not regenerate the stable ID.

## Troubleshooting

- **No microphone audio:** grant `RECORD_AUDIO`; check Android's active input
  route and verify the app is not muted by system privacy controls.
- **No connection:** use the host's actual TCP port, verify the PIN, and test
  LAN reachability without guest-network isolation.
- **Connected but silent:** ensure the selected direction matches the peer,
  keep the app's foreground notification active, and check the desktop graph's
  Relay Microphone/Relay Speaker virtual nodes.
- **Discovery:** mDNS is optional; while discovery runs, the desktop also
  probes USB tether subnets directly (mDNS often does not cross a USB
  tether). Manual `host:port` remains supported when neither works.
