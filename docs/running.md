# Running qpwgraph-rs

Launching the application, choosing a backend, and the command line.

## Run

```bash
cargo run -p pw-graph-app
cargo run -p pw-graph-app -- --demo
cargo run -p pw-graph-app -- --no-midi
```

Without `--demo`, the application opens the available native drivers. A
MIDI failure leaves the audio driver available. Both the desktop app and the
WebSocket service accept `--no-midi` to skip ALSA Sequencer or WinMM discovery.
This also works with `--native-media`. PipeWire MIDI ports still belong to
PipeWire. For synthetic data only, pass `--demo`.

## Direct audio and video

The desktop app and the WebSocket service accept `--native-media` on
x86-64 and ARM64 Linux and Windows. In this mode, connect a capture port to
one or more playback ports or a camera to **qpw-media Preview**. Each camera
link gets its own window. The desktop preview and WebSocket readers of that
graph reuse its frames. Open node diagnostics for the audio thread CPU time,
scheduling delay and missing frame counts. Removing the last link to a device releases it.
A saved patchbay can also create links. Use `--demo` for synthetic data only.

The normal mode keeps PipeWire or Windows Core Audio for application
sessions, effects, recorders and relay. Both modes use the
[shared media libraries](architecture.md#shared-audio-video-and-midi).
Direct mode requires access to the selected device and a supported format.
Linux sound servers can hold a PCM device exclusively.

## MIDI routing

Both audio modes use `qpw-midi` for native MIDI links. Connect a MIDI input
shown as a source to one or more output sinks. Linux uses the kernel ALSA
Sequencer through `/dev/snd/seq` with the `alsa` feature. The desktop app
enables it by default. Build the WebSocket service with `--features alsa`
to include it on Linux. Windows uses WinMM in every build.
Pass `--no-midi` to the desktop app or service to skip native MIDI discovery.
See [MIDI routing](platform-parity.md#midi-routing) for route lifetimes
and device identity.

## CLI

```text
--no-midi              skip the optional MIDI backend
--demo                 use the deterministic demo backend
--demo-nodes <COUNT>    set the size of the synthetic graph
--native-media         select direct PCM and camera links
--listen <HOST:PORT>    set the WebSocket service address
--help                 show accepted arguments
```

Choose the UI language in Preferences.

## Connecting nodes

Use the connection mode button in the sidebar to switch modes.

- **Easy** — drag an Automatic output to an Automatic input or drop a node
  header onto another node. A single line represents all matching channels
  in that direction. Delete disconnects the route and Undo restores it.
- **Advanced** — drag from one port row to another to connect a single
  pair. For example, dragging FR to FL routes the right channel to the left.
  With **Connect through nodes** enabled, dropping a port on the target
  body picks a compatible port. Dropping a header on another node uses
  the first compatible pair.

With **Repel overlapping nodes** enabled, dropping a card over another
moves it to a free position when the gesture is a move.

## Keyboard

Press F1 for the complete shortcut list. Graph shortcuts are ignored while a
text input owns keyboard focus or a dialog is open, `Ctrl` is `Cmd` on macOS,
and the Windows/Super key is never an application modifier. The full contract —
focus routing, auto-repeat, Escape precedence — is in
[the keyboard contract](keyboard.md).

## Related

- [Building](building.md) — feature flags and release builds.
- [Configuration and patchbay files](configuration.md) — where settings live.
