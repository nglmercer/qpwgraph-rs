# Adaptive noise reduction report

## Decision

The former four-band Wiener/noise-floor implementation was removed from
`pw-graph-effects`. The existing effect ID,
`builtin.adaptive-noise-suppressor`, remains unchanged so saved graphs keep
working.

The replacement uses the native Rust `nnnoiseless` RNNoise-style model from
`vendor/nnnoiseless`. Native integration is used for PipeWire because the
reference WASM bindings expose a `wasm-bindgen` API, while this repository's
WASM effect ABI is a different host contract and currently has no WASM runtime
in the realtime PipeWire backend.

## FastEnhancer models

Open **Effects → Audio**, select a **FastEnhancer** model, and add the node.
Connect a microphone or another audio source to the node's input and route
its output to the destination. The Android WebView can manage those nodes
when connected to the desktop service. Inference runs on the PC.

| Model in Effects | Weights | Hop at 48 kHz | Model delay |
| --- | --- | ---: | ---: |
| Nano | tiny | 512 samples | 10.67 ms |
| Base | base | 512 samples | 10.67 ms |
| Mini | small | 512 samples | 10.67 ms |
| Large (i10) | i10 | 320 samples | 14.67 ms |
| RB50 | rb50 | 320 samples | 14.67 ms |
| RC05 | rc05 | 320 samples | 14.67 ms |

Start with Nano for low CPU use. Each connected channel uses its own model
state. The worker adds at least 40 ms of scheduling headroom to the model's
delay and uses the aligned original signal during startup, bypass and
overload. Reduction sets how much of the original signal is mixed back into
the model output. Use 0 dB for the aligned original signal.

Model files ship with the application. Their source revisions and notices
are in the [vendor provenance](../vendor/nnnoiseless/UPSTREAM.md). Hush and
the Adaptive Neural Noise Suppressor remain available under their existing
effect IDs.

## Adaptive RNNoise runtime design

- `AdaptiveNoiseSuppressor::prepare` creates the neural state, FFT plans,
  resamplers, and fixed-capacity queues.
- Input is assembled into the model's 480-sample, 48 kHz frames and converted
  back to the stream rate when necessary. Common rates from 8 kHz through 192
  kHz are supported.
- Stereo and multichannel audio are deinterleaved into independent model
  states and interleaved again without allocations in `process`.
- The realtime path only mutates prepared buffers. Queue overflow returns an
  effect error instead of allocating or panicking.

## Controls

The persisted control IDs are unchanged:

- `reduction-db` maps to the neural model's maximum attenuation floor.
- `adaptation` maps to gain-decay speed.
- `voice-preserve` maps to VAD gating and gain-release speed.
- `output-gain-db` is a separate post-denoiser gain from -12 dB to +12 dB;
  its default is 0 dB.
- `auto-gain-compensation` optionally matches the pre/post-DSP RMS level with
  a smoothed 0 dB to +6 dB correction. It is disabled by default.
- `bypass` leaves the input untouched.

Output gain is applied after denoising and is clamped to the valid `f32` audio
range. Bypass skips both fixed and automatic compensation, so enabling it does
not change the configured bypass signal level.

Parameter changes rebuild the model stream on the control thread, which resets
the denoiser history as required by the underlying model.

## Verification

The implementation was checked with:

```text
cargo fmt --all -- --check
cargo clippy -p pw-graph-effects --offline --all-targets -- -D warnings
cargo test --workspace --offline
cargo check -p nnnoiseless --no-default-features --features wasm --offline
```
