# Workspace architecture

How the code is split, and why the boundaries fall where they do. Start here
before adding a crate or moving logic between layers.

## Crates

The code is split into focused crates:

- `pw-graph-core`: graph models, typed durable endpoint selectors, explicit
  resolution outcomes, validation, and layout.
- `pw-graph-effects`: realtime-safe effect processor API and built-in effects.
- `pw-graph-backend`: driver abstraction, demo backend, native PipeWire graph,
  Windows Core Audio endpoint/session graph, shared MIDI adapter, audio controls,
  metering, and the user-mode audio router (`router`, see
  [audio-router.md](audio-router.md)).
- `pw-graph-command`: undoable graph commands and command history.
- `pw-graph-patchbay`: qpwgraph-compatible persistence and activation.
- `pw-graph-config`: TOML settings, compatibility preservation, and native
  platform configuration paths.
- `pw-graph-i18n`: localized message catalogs.
- `pw-graph-app-core` selects and composes the desktop drivers.
- `pw-graph-ui-protocol` defines WebSocket requests and snapshots.
- `pw-graph-ui-service` runs the graph for WebSocket clients.
- `pw-graph-video` associates frames with graph timing, effects and previews.
- `pw-graph-app`: canonical Slint application shell and UI bridge.
- `pw-graph-utils`: shared helpers — atomic file writes, hex, string-enum
  macros — depended on across the workspace.

Three further crates carry the relay:

- `pw-graph-relay`: the relay engine, session handling, crypto, and codecs.
- `pw-graph-relay-sdk`: the stable third-party API over that engine.
- `pw-graph-relay-android`: the JNI bindings that expose the SDK to Android.

The optional Windows driver is a separate nested workspace at
`drivers/windows-audio`; it is deliberately excluded from normal application
builds and never replaces the user-mode router.

## Layering

Both frontends call [`DesktopBackend::open`](../crates/pw-graph-app-core/src/desktop.rs)
with the same `BackendOptions`. The returned `ApplicationDriver` gives
commands and patchbay reconciliation direct access to the selected driver.
Slint keeps window state, localization and user preferences in its bridge.
The WebSocket [service](../crates/pw-graph-ui-service/src/service.rs) keeps
request handling, reconciliation, snapshots and relay events on one owner
thread. Socket threads exchange owned messages with that thread.

| Change | Implementation |
| --- | --- |
| Graph, metering, effects, recording or relay contracts | [Backend API](../crates/pw-graph-backend/src/api) |
| Route a graph mutation or schedule a device scan | [Composite driver](../crates/pw-graph-app-core/src/composite) |
| Open a direct device or a preview window | [Native workers](../crates/pw-graph-backend/src/native) |
| Project MIDI ports and subscriptions into the graph | [MIDI adapter](../crates/pw-graph-backend/src/midi.rs) |
| Validate the route table or process one audio block | [Audio engine](../crates/pw-graph-backend/src/router/engine) |
| Drain a recorder or recover an unfinished WAV file | [Recorder](../crates/pw-graph-backend/src/router/recorder) |
| Publish a session graph | [PipeWire](../crates/pw-graph-backend/src/pipewire) and [Windows](../crates/pw-graph-backend/src/windows/driver) |
| Simulate devices, effects or a recorder | [Demo driver](../crates/pw-graph-backend/src/demo) |

## Shared audio, video and MIDI

The workspace pins the ten [qpw-media](https://github.com/nglmercer/qpw-media)
crates to one Git revision. Update all entries together with Cargo.lock.
A fresh checkout builds without a local copy of the library.

| Shared code | Responsibility in qpwgraph-rs |
| --- | --- |
| `qpw_audio` handles sample cleanup, gain, channel mapping, mixing, variable-rate conversion, PCM, WAV, level measurement and the sample ring | The graph negotiates endpoint formats and keeps stream state between relay packets. |
| `qpw_video` provides frame storage, RGBA composition, transforms and bounded channels | The graph carries sequence numbers and timestamps, selects the original sampling and rounding rules, and supplies thumbnail buffers to the two frontends. |
| `qpw_midi` discovers ports, validates routes and manages ALSA Sequencer subscriptions or WinMM handles | `MidiDriver` maps each snapshot into the existing platform namespace, preserves node positions and exposes link permissions. |
| `qpw_devices` discovers device paths and names | The direct driver maintains graph IDs through inventory changes and removes links to departed devices. |
| `qpw_native` opens PCM streams, cameras and display windows | Device workers own the native handles and transfer audio through three-block rings. |
| `qpw_router` preallocates the streaming matrix, mixes branches and corrects drift from sink fill levels | The graph validates route identities, effect compatibility and endpoint lifetimes. |
| `qpw_runtime` owns the stream worker handshake, shutdown and absolute deadlines | The host opens devices on their owner threads and handles retries on refresh. |
| `qpw_dsp` implements gain, RMS, filters, EQ, dynamics and a gate | The host maps effect descriptors and parameters to processors. |
| `qpw_effects` runs guarded blocks with caller-provided dry buffers | The host owns the plugin ABI, Wasmi instruction limits and Hush inference. |
| `qpw_recording` drains a bounded queue to WAV and repairs unfinished files | The host chooses when to start, resume, save and offer recovery. |

Slint and the WebSocket service use the same [video commands](../crates/pw-graph-app-core/src/video.rs),
[relay policy](../crates/pw-graph-app-core/src/relay.rs) and [node reports](../crates/pw-graph-app-core/src/diagnostics.rs).
The frontends retain their presentation, translation and persistence code.
Relay handover tracks offers by generation and session so a late reply cannot
complete a newer switch.

The effect catalog includes gain, high-pass and low-pass filters, a parametric
EQ band, compressor and limiter. Chain multiple bands for a wider equalizer.
Changing a filter or dynamics parameter rebuilds its kernel and resets its
history. The graph keeps the requested cutoff and limits the active value to
49.9% of the stream rate. Both UIs reserve instance IDs when they submit a
request and skip IDs already present in the graph or saved configuration.

### Backend selection

The usual session backend remains the default for system graphs, process
audio, effect hosting, virtual devices, recording and network relay.
Both `qpwgraph-rs` and `qpwgraph-ui-service` accept `--native-media` for
direct device links. This selects a dedicated backend namespace. MIDI stays
independent. Demo mode takes precedence over direct access.

Discovery creates no capture streams. A successful audio link joins one
interleaved source to a playback sink. Multiple destinations share a single
capture worker and each playback device receives the mixed signal. Gain
and mute are software controls. The router runs at 48 kHz with 480 frames
per block. Capture requests stereo with mono fallback and output requests
stereo. Direct PCM uses the ALSA kernel interface on Linux and WinMM on
Windows. A device in use by a sound server can refuse direct access.

Connecting a camera to the preview sink requests 640×480 YUYV at 30 fps
through V4L2 or Media Foundation. The worker uses the negotiated dimensions
and presents RGBA to X11/XWayland or Win32 GDI. Closing a window retires
its link on refresh. Each reader in the owning graph shares the most recent
immutable frame with the display worker. An active camera advertises a
`videoPreviewTarget` string. Pass that value to `getVideoPreview` without
converting the graph ID to a JavaScript number. Opening the panel never starts
a camera. Separate processes have separate graphs. An unsupported format or
failed open leaves the previous connections intact. Direct access is built on x86-64 and ARM64 Linux and
Windows. The backend crate exposes it through its `native-media` feature.

Each driver owns its links and runtime objects. The composite routes mutations
by backend namespace and keeps one refresh deadline per driver. The service
looks up recorder nodes by recorder ID on each snapshot because saving a
recording can replace its PipeWire node.

Both frontends pass a local relay mode and generation to the driver. The
transport boundary derives the one-way peer roles and compatibility fields.
The session driver handles a resolved mode once and the composite publishes
the resulting graph.

### Synthetic checks

The following tests use generated PCM, pixels, device inventories and
simulated transfers. The MIDI tests inject an in-memory backend so they
can change endpoints and fail a route without opening the system sequencer
or WinMM. The native media driver tests exercise the real paced
router, open failures, fan-out, mixing, mute, meter policy, device removal
and preview shutdown.

```sh
cargo xtask test -p pw-graph-backend --features alsa --lib --locked -- midi::tests::
cargo xtask test -p pw-graph-backend -p pw-graph-video --features native-media --lib --locked -- native:: router:: demo:: filters:: preview::
cargo xtask test -p pw-graph-backend --test parity_contract --test effect_nodes --locked
cargo xtask test -p pw-graph-app-core --no-default-features --lib --locked
cargo xtask test -p pw-graph-ui-service --locked -- --test-threads=1
cargo xtask test -p pw-graph-app --bin qpwgraph-rs --locked -- source::tests:: bridge::tests:: --test-threads=1
```

These checks do not establish physical latency, camera or MIDI device
compatibility, permissions or stability across independent hardware clocks.

## Effect lifecycle

The effect SDK separates persisted intent, provider metadata, preparation, and
realtime processing. `ChannelPolicy` records `Auto` or an explicit fixed
layout; backend negotiation produces the live `AudioSpec` without rewriting
that policy. `EffectProvider` owns effect-specific construction and can
override its non-realtime `prepare_instance` hook for model or module-backed
resources. `EffectComponentManager` runs those hooks on a small bounded loader
pool and emits ticketed progress/ready/failure events.

Slint, the service and the demo backend use `EffectCreateRequest` for both
standalone nodes and insertions. `begin_create_effect` returns a ticket.
The service associates each ticket with the requesting socket and request
ID so it can handle other clients while preparation runs. A driver activates
the processor, performs any link replacement, then reports `Ready`. The
composite updates its graph before publishing that event so a caller can
read the new ports and position immediately.

`EffectProcessor::process` remains a
synchronous, preallocated realtime interface. Model loading, module
initialization, filesystem access, waits, and worker joins stay outside the
audio callback; Hush additionally sends deferred worker joins to a bounded
reaper.

## Backend namespacing

Graph IDs use explicit backend namespaces, so each native driver receives only
resources it owns. PipeWire and Windows WinMM MIDI support mutable routes.
ALSA subscriptions are editable when both endpoints allow external patching.
Windows Core Audio endpoint/session relationships are observed, so their
connection, disconnection, and rerouting requests report unsupported.
See [MIDI routing](platform-parity.md#midi-routing) for endpoint identities.
Windows virtual endpoint names are classified into semantic roles, and
persisted application routes use process selectors rather than transient PIDs.

## Assets

Shared SVG assets live in [`assets/icons`](../assets/icons).

## Durable graph identity and reconciliation

PipeWire registry records capture node properties and join parent Client
metadata before building graph nodes. `NodeIdentity` deliberately separates
durable application hints (`application.id`, process binary/name, effect
instance) from current-session diagnostics (`object.serial`, client/global
IDs). `EndpointSelector` and `EndpointResolution` live in `pw-graph-core`, so
matching never depends on Slint or on a numeric-ID tie breaker. The resolver
returns `Exact`, `UniqueFallback`, `Ambiguous`, or `Missing`; equal candidates
are therefore safe to inspect rather than unsafe to guess.

`pw-graph-patchbay` owns schema-v2 selectors, legacy migration, qpwgraph XML
compatibility, and the control-plane `PatchbayReconciler`. An activated
patchbay marks itself dirty on registry changes, waits for a short settle
window, resolves all desired routes, and then performs only idempotent missing
connects (or safe exclusive cleanup). Missing dynamic applications remain
pending, ambiguous matches remain untouched, and backend failures retry with a
bounded backoff. Manual deletion updates desired state so the reconciler does
not fight the user.

The Slint bridge requests compact Hush snapshots during ordinary synchronization
and asks the effect driver for a full report only for the diagnostics dialog.
The reusable `DiagnosticsView` and `DiagnosticsDialog` components in
`ui/components/` provide the selectable report, copy action, optional summary,
and close behavior for effects, PipeWire identity, patchbay reconciliation, or
any future support/debug surface. Feature-specific dialogs only adapt their
data and callbacks. None of these control-plane operations enter the Hush
realtime callback; model loading, inference, filesystem I/O, locks, waits, and
joins remain worker/control-plane work.

## Further reading

- [Slint UI structure](ui-components.md) — how `src/bridge/` translates
  application models into Slint rows.
- [Platform parity](platform-parity.md) — what each backend can and cannot do.
