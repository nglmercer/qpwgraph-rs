# Documentation

[Back to the project](../README.md)

## Using it

| Article | What it covers |
| --- | --- |
| [Features](features.md) | What the application does, per area |
| [Running](running.md) | Launching, backend selection, the CLI, keyboard |
| [Configuration and patchbay files](configuration.md) | Where state lives and what is restored |
| [Effects and metering](effects-and-metering.md) | The effect gallery and the three meter modes |
| [Audio relay](audio-relay.md) | Hosting, pairing, endpoints, embedding the SDK |
| [Windows application routing](windows-app-routing.md) | Mixing applications and microphones |
| [Linux video](linux-video.md) | Capture and virtual displays |
| [Platform parity](platform-parity.md) | What each backend can and cannot do, and why |

## Building and shipping

| Article | What it covers |
| --- | --- |
| [Desktop development](desktop.md) | Vue, browser transports and embedded assets |
| [Building](building.md) | Feature flags, Windows, Nix, the required checks |
| [Packaging and releases](packaging.md) | AppImage, Flatpak, portable Windows ZIP |

## Internals

| Article | What it covers |
| --- | --- |
| [Workspace architecture](architecture.md) | Crate layout, layering, backend namespacing |
| [The user-mode audio router](audio-router.md) | The PCM routing engine: routes, mixing, conversion, meters |
| [The keyboard contract](keyboard.md) | Shortcut table, focus routing, Escape precedence |
| [Relay wire protocol, version 3](relay-protocol.md) | Control and audio channels, pairing, crypto |
| [Adaptive noise reduction report](adaptive-noise-reduction.md) | Why the four-band suppressor was removed |
| [Audit follow-ups](audit-follow-ups.md) | Resolved audit items and regression coverage |
