# qpwgraph-rs

Desktop audio graph and control UI for native PipeWire and Windows Core
Audio backends, with ALSA Sequencer/WinMM MIDI routing, effects, metering,
patchbay persistence, and platform-specific audio relay support.

https://github.com/user-attachments/assets/d7a9b1d4-d6d3-4ef2-b0d1-4cfc2de64650

## Vue desktop and browser demo

The Vue application in `apps/desktop` uses WindRust for CSS. The desktop build
embeds the Vite output in RemakeLive Host Runtime and exchanges graph commands
and snapshots over the WebView IPC bridge. On Linux install GTK 3 and WebKitGTK
4.1 development packages alongside the Rust backend dependencies.

```bash
cd apps/desktop
bun install --frozen-lockfile
bun run dev:native
```

`bun run dev:native` starts the live backend with the default Cargo features,
including PipeWire and ALSA MIDI on Linux. Use `bun run dev:demo` for a
synthetic graph without hardware.

For browser development, run `bun run dev:web` in `apps/desktop` and open the
local URL printed by Vite. The development server defaults to an in-memory
graph. To use the Rust service, start `cargo run -p pw-graph-ui-service -- --demo`
from the repository root and run `VITE_GRAPH_TRANSPORT=ws bun run dev:web`.
Production builds default to `auto`, which detects desktop IPC and falls back
to WebSocket.
For a new guide or plugin panel, place the Vue component under `src/components`
so WindRust scans its classes. Use the graph store for graph commands.

Run `bun run build:native` to build the embedded application, then launch
`target/debug/qpwgraph-rs` from the repository root.
Rebuild the web assets before compiling Rust with the `desktop` feature.
For Linux audio and MIDI, run the default `qpwgraph-rs` build without the demo flag.

## WebView application

```bash
cargo run --release -p pw-graph-app            # native backend
cargo run --release -p pw-graph-app -- --demo  # deterministic demo backend
cargo run --release -p pw-graph-app -- --native-media  # direct PCM and camera routing
```

An unoptimized debug build (`cargo run` without `--release`) is dramatically
slower at graph projection and hit-testing; always compare performance in
release mode.

### Direct audio and video

The desktop app and the WebSocket service accept `--native-media` on
x86-64 and ARM64 Linux and Windows. In this mode, connect a capture port to
one or more playback ports or a camera to **qpw-media Preview**. Each camera
link gets its own window. The desktop preview and WebSocket readers of that
graph reuse its frames. Open node diagnostics for the audio thread CPU time,
scheduling delay and missing frame counts. Removing the last link to a device releases it.
A saved patchbay can also create links. Use `--demo` for synthetic data only.

The normal mode keeps PipeWire or Windows Core Audio for application
sessions, effects, recorders and relay. Both modes use the
[shared media libraries](docs/architecture.md#shared-audio-video-and-midi).
Direct mode requires access to the selected device and a supported format.
Linux sound servers can hold a PCM device exclusively.

### MIDI routing

Both audio modes use `qpw-midi` for native MIDI links. Connect a MIDI input
shown as a source to one or more output sinks. Linux uses the kernel ALSA
Sequencer through `/dev/snd/seq` with the `alsa` feature. The desktop app
enables it by default. Build the WebSocket service with `--features alsa`
to include it on Linux. Windows uses WinMM in every build.
Pass `--no-midi` to the desktop app or service to skip native MIDI discovery.
See [MIDI routing](docs/platform-parity.md#midi-routing) for route lifetimes
and device identity.

### Development CLI and linkers

Run Rust commands through the workspace `xtask` so platform linker selection
is applied automatically:

```powershell
cargo xtask run --release -p pw-graph-app
cargo xtask test --workspace --all-features --locked -- --test-threads=1
cargo xtask build --release --locked -p pw-graph-app
```

Supported commands are `run`, `build`, `check`, `test`, `clippy`, `fmt`,
`doc`, and `clean`; every other option (including `--manifest-path`) is
forwarded to Cargo unchanged. `cargo xtask help` prints the full usage.

On Linux, xtask automatically uses the `mold` linker when it is available on
`PATH`, purely to speed up development linking, and prints `Linker: mold` or
`Linker: system default`. mold is optional: the project builds normally
without it, and `--mold`/`--no-mold` force either choice
(`cargo xtask run --mold`, `cargo xtask test --no-mold`).

For native Windows MSVC builds, install the MSVC Build Tools. LLVM is optional. Commands
launched through `cargo xtask` automatically use `lld-link` when it is
available on `PATH`; otherwise Cargo uses the normal MSVC linker. Explicit
`CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER` and
`CARGO_TARGET_AARCH64_PC_WINDOWS_MSVC_LINKER` environment overrides always
take precedence.

Linux uses WebKitGTK 4.1 and Windows uses WebView2. See the
[synthetic checks](docs/architecture.md#synthetic-checks) for headless tests.

### Windows application and microphone routing

On supported Windows builds, live applications with a stable process identity
appear as read-only process-loopback sources. Connect an application and a
physical microphone to **QPWGraph Relay Sink**; the shared user-space router
mixes them, and conferencing applications can select **QPWGraph Relay
Microphone** as their recording device. Capturing an application this way does
not move it in Windows Volume Mixer, so its normal local playback continues.

The optional virtual-audio driver provides Relay Sink/Relay Microphone and the
separate Virtual Output/Virtual Monitor pair. Set an application's Windows
output to **QPWGraph Virtual Output** only when the original dry path should be
replaced. Routing, gain, effects, resampling, metering, recording, and fan-out
remain in the Rust `RouterCore`; the driver only exposes endpoints and bounded
PCM cables.

Press F1 for the shortcut list. The canonical executable is always
`qpwgraph-rs`.

## Documentation

Every article lives in [`docs/`](docs). This page is the index.

### Using it

| Article | What it covers |
| --- | --- |
| [Features](docs/features.md) | What the application does, per area |
| [Running](docs/running.md) | Launching, backend selection, the CLI, keyboard |
| [Configuration and patchbay files](docs/configuration.md) | Where state lives and what is restored |
| [Effects and metering](docs/effects-and-metering.md) | The effect gallery and the three meter modes |
| [Audio relay](docs/audio-relay.md) | Hosting, pairing, endpoints, embedding the SDK |
| [Platform parity](docs/platform-parity.md) | What each backend can and cannot do, and why |

### Building and shipping

| Article | What it covers |
| --- | --- |
| [Building](docs/building.md) | Feature flags, Windows, Nix, the required checks |
| [Packaging and releases](docs/packaging.md) | AppImage, Flatpak, portable Windows ZIP |

### Internals

| Article | What it covers |
| --- | --- |
| [Workspace architecture](docs/architecture.md) | Crate layout, layering, backend namespacing |
| [The user-mode audio router](docs/audio-router.md) | The PCM routing engine: routes, mixing, conversion, meters |
| [The keyboard contract](docs/keyboard.md) | Shortcut table, focus routing, Escape precedence |
| [Relay wire protocol, version 3](docs/relay-protocol.md) | Control and audio channels, pairing, crypto |
| [Adaptive noise reduction report](docs/adaptive-noise-reduction.md) | Why the four-band suppressor was removed |
| [Audit follow-ups](docs/audit-follow-ups.md) | Resolved audit items and regression coverage |

The relay requires an explicit PIN for first pairing. A successfully paired
identity may use its stored trusted credential on later connections; unknown
discovered peers never auto-connect. The desktop relay panel controls trusted
auto-connect and can forget a device. USB tethering is a real IP transport;
ADB forwarding is a separate explicit localhost TCP control/audio transport.

## Contributing

Before opening a pull request:

```bash
cargo fmt --all -- --check
cargo test --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
```

Use the corresponding `cargo xtask test`, `cargo xtask clippy`, and other
`cargo xtask <command>` forms so the optional linker selection (mold on
Linux, `lld-link` on Windows) is applied.

[Workspace architecture](docs/architecture.md) explains which crate a change
belongs in.
