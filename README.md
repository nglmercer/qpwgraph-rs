# qpwgraph-rs

Desktop audio graph and control UI for native PipeWire and Windows Core
Audio backends, with ALSA Sequencer/WinMM MIDI routing, effects, metering,
patchbay persistence, and platform-specific audio relay support.

Watch Audacious play through PipeWire in Easy mode. One Automatic connection
carries both stereo channels. The demo shows playback, disconnecting,
reconnecting, and adjusting the node volume.

[Watch the desktop demo](demo.mp4) · [WebM](demo.webm)

## Quick start

Install the [native build dependencies](docs/building.md) and Bun 1.5.0.
From the repository root, build the embedded Vue assets and launch the app.

```bash
cd apps/desktop
bun install --frozen-lockfile
bun run dev:native
```

For a synthetic graph, run `bun run dev:demo` instead. Press F1 for shortcuts.
For performance measurements, use a release build.

## Documentation

- [Running and connecting nodes](docs/running.md) covers backend selection,
  MIDI, direct media and the two connection modes.
- [Desktop development](docs/desktop.md) explains the browser mock, WebSocket
  service and embedded WebView.
- [Android remote control](android/README.md) explains how to build the
  WebView app and connect it to the desktop over Wi-Fi or USB.
- [Windows application routing](docs/windows-app-routing.md) covers process
  loopback, relay endpoints and virtual audio devices.
- [Documentation index](docs/README.md) links to configuration, effects,
  relay, architecture, builds and packaging.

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
