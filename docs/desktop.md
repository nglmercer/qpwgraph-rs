# Desktop development

Run the commands below from the repository root with Bun 1.5.0.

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

## Browser preview

For browser development, run `bun run dev:web` in `apps/desktop` and open the
local URL printed by Vite. The development server defaults to an in-memory
graph. To use the Rust service, start `cargo run -p pw-graph-ui-service -- --demo`
from the repository root. In another terminal, run
`VITE_GRAPH_TRANSPORT=ws bun run dev:web` in `apps/desktop`.
Production builds default to `auto`, which detects desktop IPC and falls back
to WebSocket.

For a new guide or plugin panel, place the Vue component under `src/components`
so WindRust scans its classes. Use the graph store for graph commands.

## Embedded build

Run `bun run build:native` in `apps/desktop` to build the embedded application, then launch
`target/debug/qpwgraph-rs` from the repository root.
Rebuild the web assets before compiling Rust with the `desktop` feature.
For Linux audio and MIDI, run the default `qpwgraph-rs` build without the demo flag.

## Checks

From `apps/desktop`, run `bun run lint`, `bun run test` and `bun run build:web`.
The build runs both TypeScript checks before bundling. Use `bun run coverage`
to inspect the Vitest report.

See [Building](building.md) for the platform toolchains and Cargo feature matrix.
