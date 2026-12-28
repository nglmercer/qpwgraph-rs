# The user-mode audio router

`pw-graph-backend::router` is a deterministic PCM routing engine: it pulls from
sources, applies gain and effects, meters, converts channels and sample rates,
mixes, and pushes to sinks. It knows nothing about PipeWire, Core Audio, nodes,
or ports.

It exists because of one gap. On Linux, qpwgraph asks PipeWire to make a link
and PipeWire moves the audio. Windows has no equivalent: Core Audio will report
which endpoint an application session is attached to and let you change that
endpoint's volume, but it will not let you re-point the session, insert an
effect into a route, or create a capture device.

The way out is for qpwgraph to own the PCM itself. This module is that
ownership, and `windows::routing` is what plugs it into the graph: a link drawn
between two Windows endpoint ports is a route here, with real WASAPI streams at
both ends.

## What it does not do

It is not a driver. The optional Windows driver under
`drivers/windows-audio` is kept in a separate workspace and will only expose
standard endpoint streams; this router remains the single application-level
graph engine.

With WASAPI endpoints on both ends it carries device-to-device audio today —
microphone into speakers, one playback device's monitor into another. What it
cannot do without the optional driver is present a qpwgraph-owned endpoint
that *other* applications can select: the virtual microphone the relay needs,
and the destination an arbitrary application could be pointed at. The driver
workspace contains an opt-in ACX endpoint runtime and bounded Rust transport,
but its Rust-driver port, WDK/eWDK build, Verifier, HLK, signing, Secure Boot,
and third-party-client evidence remain release-gated.

Capturing a single application is represented by the Windows
`ProcessLoopbackSource`. An ordinary stable session is a read-only source for
local routes, effects, relay, recording, and RMS without changing its Windows
output assignment. Its existing local playback continues. Assigning the app
to QPWGraph Virtual Output instead selects the isolated virtual-output
workflow, in which Virtual Monitor replaces the original dry path.

## The block cycle

One call to `RouterCore::process` moves at most one block:

1. every route pulls a block from its source, once, whatever it feeds;
2. the route's gain is applied;
3. each **branch** takes its own copy, runs its effect chain, and applies its
   own gain;
4. the branch's meter observes the result;
5. for each destination the block is channel-mapped, rate-converted, and
   *added* into that sink's mix accumulator;
6. every sink is written exactly once.

Step 5 is what gives fan-out and mixing from the same code. One source reaching
several sinks is fan-out; several sources reaching one sink is a mix.

Step 3 is what makes "insert an effect into *this* link" mean what it says. A
source feeding a plain destination and an effect-processed one has two
branches, so the effect cannot leak into the sibling path — while the source is
still pulled once, and a chain shared by several destinations still runs once.
`windows::routing` derives the branches by walking the drawn links: paths that
pass through the same effects become one branch, paths that do not become
another.

## Decisions worth knowing

**Meters read post-effect, per branch.** The level is what the destination is
about to receive, not what the source produced. That matches PipeWire, where a
meter sits on the port it is attached to, and it fixes the pre/post ambiguity
cross-platform. A route with several branches has a level per branch, because
the branches genuinely carry different audio; `meter` reports the first and
`branch_meter` the rest.

**RMS is real here.** Windows' `IAudioMeterInformation` is peak-only, which is
why the Core Audio backend reports `rms: 0.0` and declines the RMS capability.
Once the router owns the PCM there is nothing stopping a true RMS, and
`router::meter` computes peak and RMS from the same pass over the block.

**Software gain is not clamped to unity.** A Windows endpoint's own volume
control tops out at unity and is reported as such. Gain above 1.0 lives in the
route qpwgraph owns, which is a separate and honest capability rather than a
claim about the hardware.

**Route tables are replaced atomically.** `set_routes` validates every route
and allocates every buffer before it touches the live table, so a rejected
table leaves the previous one running untouched. A half-applied reroute is a
bug, not a degraded mode.

**Failures are counted, not hidden.** A starved source contributes silence
rather than replaying its last block. A destination that cannot keep up has the
dropped frames counted. A failing, panicking, or non-finite effect is bypassed
for that block, preserving sanitized input for connected channels and silence
for unavailable samples. Each of those sets a `RouteFault` the UI can render.

**Nothing grows without bound.** The device-to-router hand-off is a fixed-size
ring; a consumer that falls behind loses the tail and increments a counter,
rather than trading a dropout for unbounded latency and memory.

## Threading

Device workers hand audio to a bounded `qpw_audio::sample_ring`. The
`router::thread` worker pulls each block, and `RouterCore` processes it
on that same thread. A stalled device cannot block the router. Route changes
run between blocks. A bounded command channel holds up to 64 jobs.
`qpw_runtime::Cadence` maintains deadlines and skips elapsed periods after
a stall. `qpw_router::Matrix` owns branch fan-out, sink accumulators,
channel mapping and variable-rate conversion. Sink fill steers each path
within 20 ppm of its nominal rate.

`RouterCore::process` borrows the current table's report buffer. Each
installed route has storage for a loss indication. The owner drains those
flags between blocks. The integration test in
[realtime.rs](../crates/pw-graph-backend/tests/realtime.rs) counts heap
operations on that thread through mixing, rate conversion, native Rust effects
and device loss. Control jobs and plugin internals have separate budgets.
WASM modules compile before use and run with a fresh instruction allowance
per block. Growth of guest memory is disabled during processing. A Wasmi
trap can allocate internally. Neither the fuel allowance nor panic recovery
gives an arbitrary guest a hard wall-clock guarantee.

Hush uses the same platform-neutral `EffectProcessor` contract here as it does
for PipeWire. The router callback only performs bounded queue operations; its
DeepFilterNet/Tract worker owns frame assembly, 16 kHz conversion, denoiser
state, and the reverse resampling. Missing channels are marked in block
metadata and forced to exact zero even if an old worker block is still in
flight. Generation tags discard output queued before reset, disconnect,
reprepare, or bypass.

The pinned Hush bundle is embedded in `pw-graph-effects`; development builds
may point `QPWGRAPH_HUSH_MODEL` at an explicitly reported replacement model.
Neither
the PipeWire callback nor the Windows router downloads or parses model files.

On Windows, `router::wasapi` opens render, capture, and render-loopback
endpoints. Each gets its own thread owning the COM apartment it initialized and
every interface created in it, the same invariant the Core Audio observation
backend keeps.

If a WASAPI source or sink reports device loss, the paced worker publishes the
route id to the control plane instead of reopening a device from the audio
cycle. The Windows backend drains those notifications during its next graph
refresh, closes the owned worker set only after the route table is empty, opens
the current endpoint identities, reinstalls the link-derived table, and resets
the route's buffers/effects across the discontinuity. A failed reopen remains
degraded and is queued for a later refresh; the link and its diagnostics stay
visible throughout.

## Diagnostics

With direct audio active, open the connected node's diagnostic report in
either UI. It includes discarded capture frames or playback silence, the
nominal block duration, processing time, scheduling delay, skipped periods
and the router thread's cumulative kernel and user CPU time when available.
The processing percentage divides elapsed time by the block's budget.
Hardware and driver latency require an independent measurement.

On refresh the direct driver checks that a device still exists before
retrying a failed audio stream once. A matching format preserves the link
identity and the other workers. A second failure, missing device or format
change retires affected links. Closing a camera window never starts a retry.

Every route carries the counters the parity roadmap asks for: source and sink
underruns and overruns, discontinuities, restarts, frames processed, queue
depth, resampler ratio, clock drift in ppm, and per-block timings for the route
and for its effects. They are atomics, so reading them never touches the audio
thread, and the last fault crosses that boundary as a code rather than a
formatted string.

## Clock drift

Two endpoints nominally at 48 kHz are two separate crystals. A converter locked
to the nominal ratio slowly fills or drains the buffer between them until it
breaks, so sinks that can report their own fill level steer the route's
resampler by a few parts per million towards a half-full buffer. The correction
is clamped well below audibility, because an unclamped error term turns a
transient stall into a permanent pitch shift.

## Tests

Run the portable checks with generated data on Linux or Windows. The
`native::` tests use a fake inventory and synthetic device workers.

```sh
cargo xtask test -p pw-graph-backend --locked --features native-media --lib -- native:: router:: --test-threads=1
cargo xtask test -p pw-graph-backend --locked --test realtime
cargo xtask test -p pw-graph-effects --locked --all-features --lib -- dsp:: wasm::
cargo xtask test -p pw-graph-app-core --locked --lib -- video:: effects:: relay::
```

To compare timing across machines, use the
[synthetic benchmark](https://github.com/nglmercer/qpw-media/blob/fe4516846593ad53d5e0b92aa258605458213d41/crates/native/examples/stress.rs)
at the revision pinned in Cargo.lock. In that repository run
`cargo run --release --frozen --example stress -- 2000` and record CPU,
OS, load and the reported percentiles. No device or display is opened.


`crates/pw-graph-backend/src/router/tests.rs` asserts the routing semantics
against in-memory endpoints — no driver, no audio server, no listening. Fan-out,
mixing, gain, channel and rate conversion, effect insertion and bypass,
transactional rollback, device loss, starvation, and metering are all covered,
and they run on every platform in CI.

The Windows side adds tests that need real devices. Most degrade to a skip when
the machine has none, so headless CI stays green; the one that opens WASAPI
streams and moves actual audio is opt-in behind `PW_GRAPH_TEST_LINKS`, like the
equivalent PipeWire test.

`WindowsAudioDriver::route_metrics` reports the same counters per link, which
is how "this link is drawn but carries nothing" becomes a visible fact. A
microphone-into-speakers route on a development machine reads roughly:

```text
frames=37920 underruns=0 overruns=0 fault=None ratio=0.9999846875 process_us=214
```

37,920 frames over 800 ms is 790 ms of audio at 48 kHz, and the ratio shows the
drift controller compensating for about 15 ppm between the two devices' clocks.
Over four seconds the same route reports 191,520 frames and no fault at all.

A route read very soon after connecting can still report `SourceStarved`: the
capture device takes a moment to fill its first buffer, and the route honestly
had a short block. It clears itself once the device is running.

## Hush timeline and diagnostics

Hush's asynchronous scheduling is implemented in `pw-graph-effects`, shared by
PipeWire, the Windows router, and tests. It schedules continuous host-frame
ranges, independent of the router cycle size, with 50 ms total wet/dry latency.
Host bypass uses `set_host_bypass`: Hush continues advancing its delayed dry
stream; legacy effects retain their existing bypass behavior. The worker keeps
its backlog below an 80 ms useful window and performs a wet-only epoch reset if
that limit or a partial enqueue is exceeded. The dry timeline continues while
the worker warms, so temporary CPU pressure cannot strand the effect on stale
audio or make latency grow without bound.

Router setup exposes a shared `HushDiagnostics` handle. Windows effect snapshots
read this control-thread handle to show worker state and failure details without
locking the audio processor. PipeWire captures the same handle during setup.
See [Hush runtime validation](hush-runtime-validation.md) for tests, queue policy,
measurements, and remaining platform validation.
