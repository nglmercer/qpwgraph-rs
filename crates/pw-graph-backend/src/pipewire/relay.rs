//! Virtual relay devices: client-owned `pw_filter` nodes that bridge the
//! network relay engine into the PipeWire graph.
//!
//! Two nodes exist while the relay is active:
//!
//! - **Relay Microphone** — an output-only filter published as
//!   `Audio/Source/Virtual`. Audio decoded from peer datagrams is pulled from
//!   the relay engine and published here, so any application can capture a
//!   phone's microphone like a regular input device.
//! - **Relay Speaker** — an input-only filter published as `Audio/Sink`.
//!   Whatever applications play into it is drained, mixed to mono, and
//!   transmitted to receiving peers.
//!
//! The realtime callbacks follow the same discipline as `effects.rs`: no
//! allocation, atomics for port pointers, and only `try_lock`-style access
//! into the engine's PCM queues so a busy network worker can cost at most one
//! bypassed quantum instead of an xrun.

use super::filter_runtime::FilterRuntime;
use super::*;
use pw_graph_relay::{RelayEngine, RelayHandle};
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

mod routing;
use routing::RelayLocalRouter;

/// Quanta larger than this are skipped rather than served. The relay engine
/// sizes its realtime-path buffers from the same constant, so raising this
/// without raising `MAX_REALTIME_QUANTUM_SAMPLES` would reintroduce
/// allocation on the audio thread.
const RELAY_MAX_FRAMES: u32 = pw_graph_relay::MAX_REALTIME_QUANTUM_SAMPLES as u32;
const RELAY_CHANNELS: usize = 2;

pub(super) use pw_graph_core::{
    RELAY_SINK_NODE_NAME as RELAY_SINK_NAME, RELAY_SOURCE_NODE_NAME as RELAY_SOURCE_NAME,
};

/// Which virtual device a filter represents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RelayNodeKind {
    /// Output-only: network audio appears as a capture device.
    Microphone,
    /// Input-only: captured audio is transmitted to peers.
    Speaker,
}

/// Linear gain range 0.0..2.0  (0%..200%, unity=1.0, +6.02dB at 2.0)
pub const RELAY_GAIN_MIN: f32 = 0.0;
pub const RELAY_GAIN_MAX: f32 = 2.0;
pub const RELAY_GAIN_DEFAULT: f32 = 1.0;

/// Display floor for dBFS metering.
pub const DBFS_FLOOR: f32 = -60.0;
const EPSILON: f32 = 1e-6;

/// Clamp gain to valid range.
pub fn clamp_gain(gain: f32) -> f32 {
    gain.clamp(RELAY_GAIN_MIN, RELAY_GAIN_MAX)
}

/// Gain is linear. The virtual microphone hard-clips at full scale.
fn apply_gain(samples: &mut [f32], gain: f32) {
    qpw_audio::dsp::apply_gain(samples, gain);
    for sample in samples {
        *sample = sample.clamp(-1.0, 1.0);
    }
}

/// Compute RMS and peak for a slice.
/// rms = sqrt(sum(sample^2)/N), peak = max(abs(sample))
pub fn compute_levels(samples: &[f32]) -> (f32, f32) {
    let level = qpw_audio::Meter::measure(samples);
    (level.rms.min(1.0), level.peak.min(1.0))
}

/// Convert linear level 0..1 to dBFS with floor.
pub fn linear_to_dbfs(level: f32) -> f32 {
    if level <= EPSILON {
        DBFS_FLOOR
    } else {
        (20.0 * level.max(EPSILON).log10()).max(DBFS_FLOOR)
    }
}

/// Smoothing: attack 30ms fast, release 250ms slow.
pub fn smooth_level(previous: f32, target: f32, dt_ms: f32) -> f32 {
    let tau = if target > previous { 30.0 } else { 250.0 };
    // alpha = exp(-dt / tau)
    let alpha = (-dt_ms / tau).exp();
    previous * alpha + target * (1.0 - alpha)
}

#[derive(Default)]
struct Levels {
    rms: AtomicU32,
    peak: AtomicU32,
}

impl Levels {
    fn update(&self, samples: &[f32], dt_ms: f32) {
        let (rms, peak) = compute_levels(samples);
        for (level, target) in [(&self.rms, rms), (&self.peak, peak)] {
            let previous = f32::from_bits(level.load(Ordering::Relaxed));
            level.store(
                smooth_level(previous, target, dt_ms).to_bits(),
                Ordering::Relaxed,
            );
        }
    }

    fn read(&self) -> (f32, f32) {
        (
            f32::from_bits(self.rms.load(Ordering::Relaxed)),
            f32::from_bits(self.peak.load(Ordering::Relaxed)),
        )
    }
}

/// Realtime-safe shared state between control thread and audio callback.
pub struct RelayPlaybackShared {
    gain_bits: AtomicU32,
    muted: AtomicBool,
    input: Levels,
    output: Levels,
}

impl RelayPlaybackShared {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            gain_bits: AtomicU32::new(RELAY_GAIN_DEFAULT.to_bits()),
            muted: AtomicBool::new(false),
            input: Levels::default(),
            output: Levels::default(),
        })
    }

    pub fn gain(&self) -> f32 {
        f32::from_bits(self.gain_bits.load(Ordering::Relaxed))
    }

    pub fn set_gain(&self, gain: f32) {
        self.gain_bits
            .store(clamp_gain(gain).to_bits(), Ordering::Relaxed);
    }

    pub fn muted(&self) -> bool {
        self.muted.load(Ordering::Relaxed)
    }

    pub fn set_muted(&self, muted: bool) {
        self.muted.store(muted, Ordering::Relaxed);
    }

    fn process(&self, samples: &mut [f32], dt_ms: f32) {
        self.input.update(samples, dt_ms);
        apply_gain(samples, if self.muted() { 0.0 } else { self.gain() });
        self.output.update(samples, dt_ms);
    }

    pub fn snapshot(&self) -> RelayMeterSnapshot {
        let (input_rms, input_peak) = self.input.read();
        let (output_rms, output_peak) = self.output.read();
        let peak = input_peak.max(output_peak);
        RelayMeterSnapshot {
            input_rms,
            input_peak,
            output_rms,
            output_peak,
            input_dbfs: linear_to_dbfs(input_rms),
            output_dbfs: linear_to_dbfs(output_rms),
            peak_dbfs: linear_to_dbfs(peak),
        }
    }
}

/// # Safety
/// Each non-null buffer must be writable for `samples.len()` frames and
/// disjoint from the scratch slice.
unsafe fn publish_mono(samples: &[f32], buffers: [*mut f32; RELAY_CHANNELS]) {
    for output in buffers.into_iter().filter(|output| !output.is_null()) {
        // SAFETY: The caller guarantees valid, disjoint storage for this block.
        unsafe { ptr::copy_nonoverlapping(samples.as_ptr(), output, samples.len()) };
    }
}

/// Callback state owned by one relay filter. Only PipeWire's realtime data
/// thread touches `scratch`; it sits behind a mutex purely for interior
/// mutability under the shared callback pointer, and the callback uses
/// `try_lock` so a pathological hold elsewhere could cost at most one
/// bypassed quantum. The port pointers are published once before the filter
/// connects and never change.
struct RelayCallbackState {
    kind: RelayNodeKind,
    ports: [AtomicPtr<c_void>; RELAY_CHANNELS],
    handle: RelayHandle,
    scratch: Mutex<Vec<f32>>,
    playback: Option<Arc<RelayPlaybackShared>>,
}

impl RelayCallbackState {
    fn new(
        kind: RelayNodeKind,
        handle: RelayHandle,
        playback: Option<Arc<RelayPlaybackShared>>,
    ) -> Self {
        Self {
            kind,
            ports: std::array::from_fn(|_| AtomicPtr::new(ptr::null_mut())),
            handle,
            scratch: Mutex::new(vec![0.0; RELAY_MAX_FRAMES as usize]),
            playback,
        }
    }

    /// # Safety
    ///
    /// PipeWire invokes this on its realtime data thread with the callback
    /// data supplied to `pw_filter_new_simple`. Port pointers were returned
    /// by `pw_filter_add_port` and remain valid until the filter is destroyed.
    unsafe fn process(&self, position: *mut pw::spa::sys::spa_io_position) {
        if position.is_null() {
            return;
        }
        let frames = (*position).clock.duration;
        if frames == 0 || frames > u64::from(RELAY_MAX_FRAMES) {
            return;
        }
        let frames = frames as u32 as usize;
        let ports = self
            .ports
            .each_ref()
            .map(|port| port.load(Ordering::Acquire));
        let Ok(mut scratch_guard) = self.scratch.try_lock() else {
            return;
        };
        let scratch = &mut scratch_guard[..frames];

        let buffers = ports.map(|port| {
            if port.is_null() {
                ptr::null_mut()
            } else {
                pw::sys::pw_filter_get_dsp_buffer(port, frames as u32).cast::<f32>()
            }
        });
        if buffers.iter().all(|buffer| buffer.is_null()) {
            return;
        }

        match self.kind {
            RelayNodeKind::Microphone => {
                let available = self.handle.try_pull_playback(scratch);
                if available < frames {
                    scratch[available..].fill(0.0);
                }
                if let Some(shared) = &self.playback {
                    shared.process(scratch, frames as f32 * 1000.0 / 48000.0);
                } else {
                    apply_gain(scratch, 1.0);
                }
                // SAFETY: PipeWire provided one output block per connected
                // port, separate from this callback's owned scratch vector.
                unsafe { publish_mono(scratch, buffers) };
            }
            RelayNodeKind::Speaker => {
                let [left, right] = buffers;
                for (frame, sample) in scratch.iter_mut().enumerate() {
                    *sample = if left.is_null() {
                        *right.add(frame)
                    } else if right.is_null() {
                        *left.add(frame)
                    } else {
                        (*left.add(frame) + *right.add(frame)) * 0.5
                    };
                }
                self.handle.try_push_capture(scratch);
            }
        }
    }
}

unsafe extern "C" fn relay_filter_process(
    data: *mut c_void,
    position: *mut pw::spa::sys::spa_io_position,
) {
    // `data` is a Box<RelayCallbackState> retained by FilterRuntime until
    // `pw_filter_destroy` has detached all callbacks. Never unwind over C.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        let Some(state) = data.cast::<RelayCallbackState>().as_ref() else {
            return;
        };
        state.process(position);
    }));
}

/// The virtual device a filter represents. Unlike the effect runtime, a relay
/// node owns only one directed port pair, so the callback type carries the
/// device kind rather than a second port set.
pub(super) struct RelayNodeRuntime {
    /// Held for its `Drop`: the inner runtime destroys the filter while the
    /// driver's ThreadLoop lock is held, detaching the realtime callback
    /// before the callback `Box` is released.
    _runtime: FilterRuntime<RelayCallbackState>,
}

impl RelayNodeRuntime {
    pub(super) fn create(
        thread_loop: &pw::thread_loop::ThreadLoop,
        handle: RelayHandle,
        kind: RelayNodeKind,
        playback: Option<Arc<RelayPlaybackShared>>,
    ) -> BackendResult<Self> {
        let (node_name, description, media_class, icon) = match kind {
            RelayNodeKind::Microphone => (
                RELAY_SOURCE_NAME,
                "Relay Microphone",
                "Audio/Source/Virtual",
                "audio-input-microphone",
            ),
            RelayNodeKind::Speaker => {
                (RELAY_SINK_NAME, "Relay Speaker", "Audio/Sink", "audio-card")
            }
        };

        let callback = Box::new(RelayCallbackState::new(kind, handle, playback));
        let properties = pw::properties::properties! {
            NODE_NAME => node_name,
            NODE_DESCRIPTION => description,
            MEDIA_TYPE => MEDIA_TYPE_AUDIO,
            MEDIA_CLASS => media_class,
            PROP_NODE_VIRTUAL => "true",
            // Relay endpoints are patchable graph nodes; never let a session
            // manager silently route them to a default device.
            PROP_NODE_AUTOCONNECT => "false",
            PROP_NODE_GROUP => "qpwgraph-rs",
            "device.icon-name" => icon,
            "qpwgraph-rs.relay.kind" => match kind {
                RelayNodeKind::Microphone => "source",
                RelayNodeKind::Speaker => "sink",
            },
        };
        let runtime = FilterRuntime::create(
            thread_loop,
            node_name,
            properties,
            Some(relay_filter_process),
            callback,
        )?;

        let direction = match kind {
            RelayNodeKind::Microphone => pw::spa::sys::SPA_DIRECTION_OUTPUT,
            RelayNodeKind::Speaker => pw::spa::sys::SPA_DIRECTION_INPUT,
        };
        // `<role>_<channel>`, the same shape PipeWire devices and our effect
        // filters use. The bare channel name has no base for the canvas to
        // group on, which left these cards showing two loose `FL`/`FR` pins
        // in Easy mode where every other node collapses to one.
        let role = match kind {
            RelayNodeKind::Microphone => pw_graph_core::RELAY_SOURCE_PORT_ROLE,
            RelayNodeKind::Speaker => pw_graph_core::RELAY_SINK_PORT_ROLE,
        };
        let mut ports = [ptr::null_mut(); RELAY_CHANNELS];
        for (index, channel) in ["FL", "FR"].iter().enumerate() {
            ports[index] = runtime.add_port(direction, &format!("{role}_{channel}"), channel)?;
        }
        for (callback_port, port) in runtime.callback().ports.iter().zip(ports.iter()) {
            callback_port.store(*port, Ordering::Release);
        }
        runtime.connect()?;

        Ok(Self { _runtime: runtime })
    }
}

/// Everything the PipeWire driver owns for the relay feature.
///
/// `_engine` and the two runtimes are held for their lifetimes: dropping the
/// set tears down the filters (under the ThreadLoop lock, enforced by the
/// driver) and stops the engine's worker threads.
pub(super) struct RelayRuntimeSet {
    _engine: RelayEngine,
    handle: RelayHandle,
    _source: RelayNodeRuntime,
    _sink: RelayNodeRuntime,
    pub playback_shared: Arc<RelayPlaybackShared>,
    pub local_router: RelayLocalRouter,
}

impl RelayRuntimeSet {
    /// Create the engine and both virtual nodes. Caller holds the ThreadLoop
    /// lock.
    pub(super) fn create(
        thread_loop: &pw::thread_loop::ThreadLoop,
        device_name: &str,
    ) -> BackendResult<Self> {
        let config = pw_graph_relay::EngineConfig {
            device_name: device_name.to_owned(),
            ..Default::default()
        };
        let engine = RelayEngine::start(config)
            .map_err(|error| BackendError::native(format!("relay engine start: {error}")))?;
        let handle = engine.handle();
        let playback_shared = RelayPlaybackShared::new();
        let source = RelayNodeRuntime::create(
            thread_loop,
            handle.clone(),
            RelayNodeKind::Microphone,
            Some(playback_shared.clone()),
        )?;
        let sink = match RelayNodeRuntime::create(
            thread_loop,
            handle.clone(),
            RelayNodeKind::Speaker,
            None,
        ) {
            Ok(created) => created,
            Err(error) => {
                // The engine must not outlive a half-built device set.
                engine.shutdown();
                return Err(error);
            }
        };
        Ok(Self {
            _engine: engine,
            handle,
            _source: source,
            _sink: sink,
            playback_shared,
            local_router: RelayLocalRouter::default(),
        })
    }

    pub(super) fn handle(&self) -> &RelayHandle {
        &self.handle
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx_eq(a: f32, b: f32, eps: f32) -> bool {
        (a - b).abs() < eps
    }

    #[test]
    fn gain_at_zero_half_unity_and_double_clips_at_full_scale() {
        for (gain, expected) in [
            (0.0, [0.0, 0.0, 0.0]),
            (0.5, [-0.4, 0.2, 0.4]),
            (1.0, [-0.8, 0.4, 0.8]),
            (2.0, [-1.0, 0.8, 1.0]),
        ] {
            let mut samples = [-0.8, 0.4, 0.8];
            apply_gain(&mut samples, gain);
            assert_eq!(samples, expected);
        }
    }

    #[test]
    fn gain_clamping_limits_range() {
        assert!(approx_eq(clamp_gain(3.0), 2.0, 1e-6));
        assert!(approx_eq(clamp_gain(-1.0), 0.0, 1e-6));
        assert!(approx_eq(clamp_gain(1.5), 1.5, 1e-6));
    }

    #[test]
    fn meter_silence_floor() {
        let (rms, peak) = compute_levels(&[0.0; 128]);
        assert!(approx_eq(rms, 0.0, 1e-6));
        assert!(approx_eq(peak, 0.0, 1e-6));
        assert!(approx_eq(linear_to_dbfs(rms), -60.0, 1e-3));
    }

    #[test]
    fn meter_full_scale_zero_dbfs() {
        let (rms, peak) = compute_levels(&[1.0; 64]);
        assert!(approx_eq(peak, 1.0, 1e-6));
        assert!(approx_eq(rms, 1.0, 1e-6));
        assert!(approx_eq(linear_to_dbfs(peak), 0.0, 1e-3));
    }

    #[test]
    fn meter_constant_signal() {
        let (rms, peak) = compute_levels(&[0.5; 100]);
        assert!(approx_eq(rms, 0.5, 1e-4));
        assert!(approx_eq(peak, 0.5, 1e-4));
        // -6.02 dB for 0.5
        assert!((linear_to_dbfs(rms) - -6.02).abs() < 0.1);
    }

    #[test]
    fn meter_peak_positive_and_negative() {
        let (rms, peak) = compute_levels(&[1.0, -1.0, 0.5, -0.5]);
        assert!(approx_eq(peak, 1.0, 1e-6));
        let expected_rms = ((1.0f64 + 1.0 + 0.25 + 0.25) / 4.0).sqrt() as f32;
        assert!(approx_eq(rms, expected_rms, 1e-4));
    }

    #[test]
    fn meter_sine_approx() {
        let mut samples = Vec::new();
        for i in 0..480 {
            let v = (2.0 * std::f32::consts::PI * i as f32 / 48.0).sin() * 0.7;
            samples.push(v);
        }
        let (rms, peak) = compute_levels(&samples);
        // sine rms = amplitude / sqrt2
        assert!((rms - 0.7 / std::f32::consts::SQRT_2).abs() < 0.02);
        assert!((peak - 0.7).abs() < 0.05);
    }

    #[test]
    fn smoothing_attack_fast_release_slow() {
        let prev = 0.0;
        let target = 1.0;
        let dt = 21.0; // one quantum at 48k
        let attacked = smooth_level(prev, target, dt);
        let released = smooth_level(target, prev, dt);
        // attack should move faster (larger step) than release for same dt
        assert!(attacked > 0.4, "attack {attacked} should be fast");
        assert!(
            released > 0.9,
            "release {released} should be slow (stay high)"
        );
        assert!(
            attacked > (1.0 - released),
            "attack step bigger than release step"
        );
    }

    #[test]
    fn relay_meter_independent_from_gain() {
        let shared = RelayPlaybackShared::new();
        shared.set_gain(0.5);
        // Simulate input -12 dBFS ~ 0.251
        let input_level = 10f32.powf(-12.0 / 20.0);
        let mut samples = [input_level; 128];
        shared.process(&mut samples, 21.0);
        let snap = shared.snapshot();
        assert!((snap.input_rms - smooth_level(0.0, input_level, 21.0)).abs() < 1e-4);
        assert!((snap.output_rms - snap.input_rms * 0.5).abs() < 1e-4);
        // output should be ~6dB lower
        assert!(
            (linear_to_dbfs(snap.output_rms) - linear_to_dbfs(snap.input_rms) + 6.0).abs() < 0.5
        );
    }

    #[test]
    fn dbfs_floor_is_minus_sixty() {
        assert_eq!(linear_to_dbfs(0.0), -60.0);
        assert!(linear_to_dbfs(1e-9) >= -60.0);
    }

    #[test]
    fn relay_playback_state_display() {
        assert_eq!(
            RelayPlaybackState::WaitingForSink.to_string(),
            "Waiting for output device"
        );
        assert_eq!(RelayPlaybackState::Connected.to_string(), "Connected");
        assert_eq!(RelayPlaybackState::Disabled.to_string(), "Disabled");
    }

    #[test]
    fn android_mono_duplicated_to_both_channels() {
        let samples = [0.5, -0.25];
        let mut left = [0.0; 2];
        let mut right = [0.0; 2];
        // SAFETY: Both arrays are separate and match the input length.
        unsafe { publish_mono(&samples, [left.as_mut_ptr(), right.as_mut_ptr()]) };
        assert_eq!(left, samples);
        assert_eq!(right, samples);
        // SAFETY: The only connected port still has space for two frames.
        unsafe { publish_mono(&[0.0; 2], [ptr::null_mut(), right.as_mut_ptr()]) };
        assert_eq!(right, [0.0; 2]);
    }

    #[test]
    fn empty_buffer_gives_silence() {
        let (rms, peak) = compute_levels(&[]);
        assert_eq!(rms, 0.0);
        assert_eq!(peak, 0.0);
    }
}
