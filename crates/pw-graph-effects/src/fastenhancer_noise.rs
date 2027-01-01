//! FastEnhancer neural noise suppressor.
//!
//! Model loading and denoiser construction happen during `prepare()`, which
//! hosts call from their control/setup thread.  The realtime `process()` path
//! only sanitizes samples, advances a preallocated dry delay, and performs
//! bounded SPSC queue operations.

use crate::fastenhancer_delay::DryDelay;
use crate::fastenhancer_worker::{
    FastEnhancerDiagnostics, FastEnhancerRuntime, FASTENHANCER_MAX_BACKLOG_MS,
    FASTENHANCER_SCHEDULING_MS,
};
use crate::neural_model::{Student, STUDENTS};
use crate::{
    apply_parameters,
    gain::{rms_db, GainCompensation},
    AudioSpec, EffectDescriptor, EffectError, EffectIoCapabilities, EffectParameter,
    EffectPrepareRequest, EffectProcessor, EffectProvider, PreparedEffect,
};
use std::sync::{atomic::Ordering, Arc};
use std::thread;
use std::time::{Duration, Instant};

pub const NANO_ID: &str = "builtin.nnnoiseless-nano";
pub const DEFAULT_EFFECT_ID: &str = NANO_ID;
pub const FASTENHANCER_REDUCTION: &str = "reduction-db";
pub const FASTENHANCER_OUTPUT_GAIN_DB: &str = "output-gain-db";
pub const FASTENHANCER_AUTO_GAIN_COMPENSATION: &str = "auto-gain-compensation";
pub const FASTENHANCER_BYPASS: &str = "bypass";

#[inline]
fn channel_is_connected(mask: u16, channel: usize) -> bool {
    channel < u16::BITS as usize && mask & (1u16 << channel) != 0
}

/// Return the only portion of a callback that is safe to read from the wet
/// timeline. The callback's input is submitted immediately before this
/// request, so the requested interval must end no later than its start.
#[inline]
fn safe_wet_request(
    callback_start: u64,
    frames: u32,
    scheduling_frames: usize,
) -> (u64, u32, usize) {
    let prefix = (scheduling_frames as u64)
        .saturating_sub(callback_start)
        .min(frames as u64) as usize;
    let start = callback_start.saturating_sub(scheduling_frames as u64);
    let requested_frames = frames - prefix as u32;
    debug_assert!(start.saturating_add(requested_frames as u64) <= callback_start);
    (start, requested_frames, prefix)
}

fn descriptor(model: &Student) -> EffectDescriptor {
    EffectDescriptor {
        id: format!("builtin.nnnoiseless-{}", model.alias),
        name: format!("FastEnhancer {}", model.name),
        vendor: "RemakeLive / nnnoiseless".into(),
        version: "0.2.0".into(),
        parameters: vec![
            EffectParameter {
                id: FASTENHANCER_REDUCTION.into(),
                name: "Reduction".into(),
                minimum: 0.0,
                maximum: 60.0,
                default: 25.0,
                unit: "dB".into(),
            },
            EffectParameter {
                id: FASTENHANCER_OUTPUT_GAIN_DB.into(),
                name: "Output Gain".into(),
                minimum: -12.0,
                maximum: 12.0,
                default: 0.0,
                unit: "dB".into(),
            },
            EffectParameter {
                id: FASTENHANCER_AUTO_GAIN_COMPENSATION.into(),
                name: "Automatic Gain Compensation".into(),
                minimum: 0.0,
                maximum: 1.0,
                default: 0.0,
                unit: "boolean".into(),
            },
            EffectParameter {
                id: FASTENHANCER_BYPASS.into(),
                name: "Bypass".into(),
                minimum: 0.0,
                maximum: 1.0,
                default: 0.0,
                unit: "boolean".into(),
            },
        ],
    }
}

struct NeuralFactory {
    descriptor: EffectDescriptor,
    student: &'static Student,
}

impl NeuralFactory {
    fn processor(&self) -> FastEnhancerNoiseSuppressor {
        FastEnhancerNoiseSuppressor {
            descriptor: self.descriptor.clone(),
            student: self.student,
            ..Default::default()
        }
    }
}

impl EffectProvider for NeuralFactory {
    fn descriptor(&self) -> &EffectDescriptor {
        &self.descriptor
    }

    fn create(&self) -> Box<dyn EffectProcessor> {
        Box::new(self.processor())
    }

    fn io_capabilities(&self) -> EffectIoCapabilities {
        EffectIoCapabilities::independent(1, 2)
    }

    fn prepare_instance(
        &self,
        request: EffectPrepareRequest,
    ) -> Result<PreparedEffect, EffectError> {
        // FastEnhancerRuntime::spawn() starts its inference thread and returns
        // immediately. The component-manager worker waits here so a Ready
        // event still means the instance can actually process audio; no UI,
        // PipeWire control, or realtime caller waits for initialization.
        let started = Instant::now();
        if request.cancellation.is_cancelled() {
            return Err(EffectError::PreparationCancelled);
        }
        let mut processor = self.processor();
        processor.prepare(request.spec)?;
        apply_parameters(&mut processor, &request.parameters)?;
        if request.cancellation.is_cancelled() {
            return Err(EffectError::PreparationCancelled);
        }
        let diagnostics = processor.fastenhancer_diagnostics().ok_or_else(|| {
            EffectError::WorkerUnavailable("FastEnhancer did not expose worker diagnostics".into())
        })?;
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if request.cancellation.is_cancelled() {
                return Err(EffectError::PreparationCancelled);
            }
            if diagnostics
                .worker_ready
                .load(std::sync::atomic::Ordering::Acquire)
            {
                break;
            }
            if diagnostics
                .worker_failed
                .load(std::sync::atomic::Ordering::Acquire)
            {
                return Err(EffectError::WorkerUnavailable(
                    diagnostics.failure_reason().unwrap_or_else(|| {
                        "FastEnhancer worker failed during initialization".into()
                    }),
                ));
            }
            if Instant::now() >= deadline {
                return Err(EffectError::WorkerUnavailable(
                    "timed out waiting for FastEnhancer worker initialization".into(),
                ));
            }
            thread::sleep(Duration::from_millis(1));
        }
        Ok(PreparedEffect {
            descriptor: processor.descriptor().clone(),
            spec: request.spec,
            processor: Box::new(processor),
            preparation_duration_ms: started.elapsed().as_millis() as u64,
        })
    }
}

/// A FastEnhancer processor with a shared immutable model and one worker per effect.
pub struct FastEnhancerNoiseSuppressor {
    student: &'static Student,
    descriptor: EffectDescriptor,
    spec: Option<AudioSpec>,
    runtime: Option<FastEnhancerRuntime>,
    diagnostics: Option<Arc<FastEnhancerDiagnostics>>,
    reduction_db: f32,
    gain: GainCompensation,
    bypass: bool,
    host_bypass: bool,
    channel_mask: u16,
    generation: u64,
    input_frame_position: u64,
    scheduling_frames: usize,
    synthesis_delay_frames: usize,
    dry_delay: Option<DryDelay>,
    fallback: Vec<f32>,
    wet: Vec<f32>,
}

impl Default for FastEnhancerNoiseSuppressor {
    fn default() -> Self {
        Self {
            descriptor: descriptor(&STUDENTS[0]),
            student: &STUDENTS[0],
            spec: None,
            runtime: None,
            diagnostics: None,
            reduction_db: 25.0,
            gain: GainCompensation::default(),
            bypass: false,
            host_bypass: false,
            channel_mask: 0,
            generation: 0,
            input_frame_position: 0,
            scheduling_frames: 0,
            synthesis_delay_frames: 0,
            dry_delay: None,
            fallback: Vec::new(),
            wet: Vec::new(),
        }
    }
}

impl FastEnhancerNoiseSuppressor {
    fn sync_gain_controls(&mut self) {
        if let Some(controls) = &self.diagnostics {
            let bypass = controls.bypass.load(Ordering::Acquire);
            if self.bypass != bypass {
                self.gain.reset();
                self.bypass = bypass;
            }
            self.gain.set_output_gain_db(f32::from_bits(
                controls.output_gain_bits.load(Ordering::Acquire),
            ));
            self.gain
                .set_automatic(controls.automatic_gain.load(Ordering::Acquire));
        }
    }

    pub(crate) fn factory(student: &'static Student) -> Box<dyn EffectProvider> {
        let descriptor = descriptor(student);
        Box::new(NeuralFactory {
            descriptor,
            student,
        })
    }

    fn parameter(&self, id: &str) -> Option<(f32, f32)> {
        self.descriptor
            .parameters
            .iter()
            .find(|parameter| parameter.id == id)
            .map(|parameter| (parameter.minimum, parameter.maximum))
    }

    fn next_generation(&mut self, reset_delay: bool) {
        self.generation = self.generation.wrapping_add(1);
        self.input_frame_position = 0;
        if let Some(runtime) = &self.runtime {
            runtime.set_generation(self.generation);
            runtime.request_generation_retry();
        }
        if reset_delay {
            if let Some(delay) = &mut self.dry_delay {
                delay.reset();
            }
        }
        self.fallback.fill(0.0);
        self.wet.fill(0.0);
        self.gain.reset();
    }
}

impl EffectProcessor for FastEnhancerNoiseSuppressor {
    fn descriptor(&self) -> &EffectDescriptor {
        &self.descriptor
    }

    fn prepare(&mut self, spec: AudioSpec) -> Result<(), EffectError> {
        spec.validate()?;
        if !matches!(spec.channels, 1 | 2) {
            return Err(EffectError::WorkerUnavailable(format!(
                "FastEnhancer supports one or two channels, got {}",
                spec.channels
            )));
        }
        if let Some(diagnostics) = &self.diagnostics {
            self.reduction_db = f32::from_bits(
                diagnostics
                    .attenuation_bits
                    .load(std::sync::atomic::Ordering::Acquire),
            );
            self.sync_gain_controls();
        }
        let model = self.student;
        model.verify().map_err(EffectError::ModelUnavailable)?;
        let synthesis_delay_frames = model.synthesis_frames(spec.sample_rate);
        let channels = spec.channels as usize;
        let channel_mask = if channels >= 16 {
            u16::MAX
        } else {
            (1u16 << channels) - 1
        };
        let generation = self
            .generation
            .wrapping_add(u64::from(self.runtime.is_some()));
        let runtime = FastEnhancerRuntime::spawn(
            model,
            spec.sample_rate,
            spec.channels,
            spec.max_frames,
            self.reduction_db,
            generation,
        )
        .map_err(EffectError::WorkerUnavailable)?;
        self.channel_mask = channel_mask;
        self.generation = generation;
        // Resamplers center sample zero on source sample zero; their
        // lookahead delays availability, not sample position. The scheduling
        // allowance starts at 40 ms and grows from the observed host quantum;
        // worker cost is measured independently for overload/recovery. Reserve
        // enough capacity for any callback up to max_frames without making
        // that capacity the logical latency.
        self.scheduling_frames =
            (spec.sample_rate as usize * FASTENHANCER_SCHEDULING_MS as usize).div_ceil(1000);
        let logical_delay_frames = synthesis_delay_frames + self.scheduling_frames;
        let delay_capacity_frames = logical_delay_frames
            + self.scheduling_frames.max(spec.max_frames as usize)
            + (spec.sample_rate as usize * FASTENHANCER_MAX_BACKLOG_MS as usize).div_ceil(1000);
        self.fallback = vec![0.0; spec.max_frames as usize * channels];
        self.wet = vec![0.0; spec.max_frames as usize * channels];
        self.dry_delay = Some(DryDelay::new(
            delay_capacity_frames.saturating_mul(channels),
        ));
        self.dry_delay
            .as_mut()
            .unwrap()
            .set_delay(logical_delay_frames * channels);
        self.input_frame_position = 0;
        self.synthesis_delay_frames = synthesis_delay_frames;
        runtime.diagnostics().scheduling_frames.store(
            self.scheduling_frames as u64,
            std::sync::atomic::Ordering::Release,
        );
        runtime.diagnostics().synthesis_delay_frames.store(
            synthesis_delay_frames as u64,
            std::sync::atomic::Ordering::Release,
        );
        runtime.diagnostics().total_latency_frames.store(
            (self.scheduling_frames + synthesis_delay_frames) as u64,
            std::sync::atomic::Ordering::Release,
        );
        runtime.set_generation(self.generation);
        let (output_gain, automatic) = self.gain.settings();
        runtime
            .diagnostics()
            .output_gain_bits
            .store(output_gain.to_bits(), Ordering::Release);
        runtime
            .diagnostics()
            .automatic_gain
            .store(automatic, Ordering::Release);
        runtime
            .diagnostics()
            .bypass
            .store(self.bypass, std::sync::atomic::Ordering::Release);
        runtime
            .diagnostics()
            .host_disabled
            .store(self.host_bypass, std::sync::atomic::Ordering::Release);
        self.diagnostics = Some(runtime.diagnostics().clone());
        self.spec = Some(spec);
        self.runtime = Some(runtime);
        Ok(())
    }

    fn process(&mut self, buffer: &mut [f32], frames: u32) -> Result<(), EffectError> {
        // `AudioSpec` is a small copyable value. Taking an owned snapshot
        // keeps the subsequent generation/quantum update independent of the
        // processor's mutable lifecycle fields and does not allocate.
        let Some(spec) = self.spec else {
            return Err(EffectError::NotPrepared);
        };
        if frames > spec.max_frames {
            return Err(EffectError::FrameLimitExceeded {
                frames,
                max_frames: spec.max_frames,
            });
        }
        let expected = frames as usize * spec.channels as usize;
        if buffer.len() != expected {
            return Err(EffectError::InvalidBufferLength {
                actual: buffer.len(),
                expected,
            });
        }
        self.sync_gain_controls();
        let Some(runtime) = &self.runtime else {
            return Err(EffectError::NotPrepared);
        };
        // The first callback establishes the active host quantum. Later
        // callbacks may vary, but scheduling only grows so the wet timeline
        // never moves earlier and never asks the worker for the callback it
        // has just received.
        if let Some(delay) = &mut self.dry_delay {
            let channels = spec.channels as usize;
            let max_scheduling_frames = delay.capacity() / channels - self.synthesis_delay_frames;
            self.scheduling_frames = runtime.observe_quantum(frames, max_scheduling_frames);
            let delay_frames = self.scheduling_frames + self.synthesis_delay_frames;
            delay.set_delay_preserve(delay_frames * channels);
        }
        for sample in buffer.iter_mut() {
            if !sample.is_finite() {
                *sample = 0.0;
            }
        }
        let input_rms_db = rms_db(buffer);
        // Preserve the sanitized live input for the worker before the dry
        // delay overwrites the callback buffer.
        self.wet[..expected].copy_from_slice(buffer);

        if let Some(delay) = &mut self.dry_delay {
            delay.process(buffer, &mut self.fallback[..expected]);
        } else {
            self.fallback[..expected].copy_from_slice(buffer);
        }
        for frame in 0..frames as usize {
            for channel in 0..spec.channels as usize {
                if !channel_is_connected(self.channel_mask, channel) {
                    self.fallback[frame * spec.channels as usize + channel] = 0.0;
                }
            }
        }
        buffer.copy_from_slice(&self.fallback[..expected]);

        runtime.push(
            self.generation,
            self.input_frame_position,
            frames,
            spec.channels,
            self.channel_mask,
            &self.wet[..expected],
        );
        self.wet[..expected].copy_from_slice(&self.fallback[..expected]);
        let db = f32::from_bits(
            runtime
                .diagnostics()
                .attenuation_bits
                .load(std::sync::atomic::Ordering::Acquire),
        );
        runtime
            .diagnostics()
            .effective_attenuation_bits
            .store(db.to_bits(), std::sync::atomic::Ordering::Release);
        let bypassed = self.host_bypass || self.bypass || db == 0.0;
        let (wet_start, wet_frames, prefix) =
            safe_wet_request(self.input_frame_position, frames, self.scheduling_frames);
        let wet_frames_available = if !runtime
            .diagnostics()
            .worker_failed
            .load(std::sync::atomic::Ordering::Acquire)
        {
            runtime.pop_ready(
                self.generation,
                wet_start,
                wet_frames,
                spec.channels,
                &mut self.wet[prefix * spec.channels as usize..expected],
            )
        } else {
            0
        };
        let mut wet_frames_output = 0usize;
        if wet_frames_available > 0 && !bypassed {
            for channel in 0..spec.channels as usize {
                if !channel_is_connected(self.channel_mask, channel) {
                    for frame in 0..frames as usize {
                        self.wet[frame * spec.channels as usize + channel] = 0.0;
                    }
                }
            }
            // Mix the aligned original signal back at the requested residual level.
            let dry = 10.0_f32.powf(-db / 20.0);
            for (sample, wet) in buffer.iter_mut().zip(&self.wet) {
                *sample = *wet + dry * (*sample - *wet);
            }
            runtime
                .diagnostics()
                .wet_blocks_output
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            wet_frames_output = wet_frames_available;
        }
        let worker_failed = runtime
            .diagnostics()
            .worker_failed
            .load(std::sync::atomic::Ordering::Acquire);
        let resyncing = runtime.is_resyncing();
        let dry_frames = frames as usize - wet_frames_output;
        runtime.diagnostics().wet_frames_output.fetch_add(
            wet_frames_output as u64,
            std::sync::atomic::Ordering::Relaxed,
        );
        runtime
            .diagnostics()
            .dry_frames_output
            .fetch_add(dry_frames as u64, std::sync::atomic::Ordering::Relaxed);
        if bypassed || wet_frames_output < frames as usize {
            runtime
                .diagnostics()
                .dry_fallback_blocks
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if self.host_bypass {
                runtime
                    .diagnostics()
                    .dry_host_disabled_blocks
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            } else if bypassed {
                runtime
                    .diagnostics()
                    .dry_bypass_blocks
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            } else if worker_failed {
                runtime
                    .diagnostics()
                    .dry_worker_failure_blocks
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            } else if resyncing {
                runtime
                    .diagnostics()
                    .dry_resync_blocks
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            } else if self.input_frame_position
                < (self.scheduling_frames + self.synthesis_delay_frames) as u64
            {
                runtime
                    .diagnostics()
                    .dry_startup_blocks
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            } else {
                runtime
                    .diagnostics()
                    .dry_underrun_blocks
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            if !bypassed
                && !worker_failed
                && !resyncing
                && self.channel_mask != 0
                && self.input_frame_position
                    >= (self.scheduling_frames + self.synthesis_delay_frames) as u64
            {
                runtime
                    .diagnostics()
                    .underruns
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
        }
        // The user/host bypass paths intentionally do not pass through the
        // gain stage.  In particular, enabling bypass must not turn a saved
        // output-gain setting into a surprise volume change.
        if !self.host_bypass && !self.bypass {
            let processed_rms_db = rms_db(&buffer[..expected]);
            self.gain.apply(
                &mut buffer[..expected],
                spec.channels as usize,
                spec.sample_rate,
                input_rms_db,
                processed_rms_db,
            );
        }
        self.input_frame_position += frames as u64;
        Ok(())
    }

    fn set_parameter(&mut self, id: &str, value: f32) -> Result<(), EffectError> {
        if let Some(controls) = &self.diagnostics {
            return controls.set_control_parameter(id, value);
        }
        let Some((minimum, maximum)) = self.parameter(id) else {
            return Err(EffectError::UnsupportedParameter(id.into()));
        };
        if !value.is_finite() {
            return Err(EffectError::InvalidParameter {
                id: id.into(),
                value,
            });
        }
        let value = value.clamp(minimum, maximum);
        match id {
            FASTENHANCER_REDUCTION => self.reduction_db = value,
            FASTENHANCER_OUTPUT_GAIN_DB => self.gain.set_output_gain_db(value),
            FASTENHANCER_AUTO_GAIN_COMPENSATION => self.gain.set_automatic(value >= 0.5),
            FASTENHANCER_BYPASS => self.bypass = value >= 0.5,
            _ => unreachable!("descriptor and parameter match are kept together"),
        }
        Ok(())
    }

    fn set_host_bypass(&mut self, bypassed: bool) -> bool {
        let changed = self.host_bypass != bypassed;
        self.host_bypass = bypassed;
        if let Some(diagnostics) = &self.diagnostics {
            diagnostics
                .host_disabled
                .store(bypassed, std::sync::atomic::Ordering::Release);
        }
        if changed && !bypassed {
            if let Some(runtime) = &self.runtime {
                runtime.request_retry();
            }
        }
        true
    }

    fn set_channel_mask(&mut self, mask: u16) {
        let physical_mask = self
            .spec
            .map(|spec| {
                if spec.channels >= 16 {
                    u16::MAX
                } else {
                    (1u16 << spec.channels) - 1
                }
            })
            .unwrap_or(u16::MAX);
        let mask = mask & physical_mask;
        if let Some(diagnostics) = &self.diagnostics {
            diagnostics
                .active_channel_mask
                .store(mask, std::sync::atomic::Ordering::Release);
            diagnostics.active_fastenhancer_channels.store(
                mask.count_ones() as u16,
                std::sync::atomic::Ordering::Release,
            );
        }
        if self.channel_mask != mask {
            self.channel_mask = mask;
            self.next_generation(true);
        }
    }

    fn fastenhancer_diagnostics(&self) -> Option<Arc<FastEnhancerDiagnostics>> {
        self.diagnostics.clone()
    }

    fn diagnostics(&self) -> Option<Arc<dyn crate::EffectDiagnostics>> {
        self.diagnostics
            .clone()
            .map(|diagnostics| diagnostics as Arc<dyn crate::EffectDiagnostics>)
    }

    fn has_failed(&self) -> bool {
        self.diagnostics.as_ref().is_some_and(|diagnostics| {
            diagnostics
                .worker_failed
                .load(std::sync::atomic::Ordering::Acquire)
        })
    }

    fn reset(&mut self) {
        self.next_generation(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AudioSpec, EffectProcessor};

    use std::thread;
    use std::time::{Duration, Instant};

    #[test]
    fn callback_allocates_nothing_through_wet_bypass_and_reset() {
        let mut p = FastEnhancerNoiseSuppressor::default();
        p.prepare(AudioSpec {
            sample_rate: 48_000,
            channels: 2,
            max_frames: 1024,
        })
        .unwrap();
        let mut audio = [0.1; 2048];
        for i in 0..40 {
            let frames = [128, 256, 480, 512, 1024][i % 5];
            crate::allocations::assert_none(|| {
                p.set_host_bypass(i % 3 == 0);
                if i == 20 {
                    p.reset();
                }
                p.process(&mut audio[..frames * 2], frames as u32)
            })
            .unwrap();
            p.runtime.as_ref().unwrap().wait_idle();
        }
    }

    #[test]
    fn fastenhancer_worker_eventually_publishes_processed_audio() {
        use std::sync::atomic::Ordering::Relaxed;
        for (rate, channels, quantums) in [
            (48_000, 1, vec![128]),
            (48_000, 1, vec![256]),
            (48_000, 1, vec![480]),
            (48_000, 1, vec![512]),
            (48_000, 1, vec![1024]),
            (48_000, 2, vec![256, 256, 128, 128, 512, 256, 480, 128]),
            (44_100, 1, vec![128, 512]),
            (96_000, 2, vec![256, 1024]),
        ] {
            let mut p = FastEnhancerNoiseSuppressor::default();
            p.prepare(AudioSpec {
                sample_rate: rate,
                channels,
                max_frames: 1024,
            })
            .unwrap();
            let mut dry =
                DryDelay::new((p.scheduling_frames + p.synthesis_delay_frames) * channels as usize);
            dry.set_delay(dry.capacity());
            let mut changed = false;
            let mut position = 0;
            for index in 0..80 {
                let frames = quantums[index % quantums.len()];
                let mut audio: Vec<f32> = (0..frames)
                    .flat_map(|i| {
                        let t = (position + i) as f32 / rate as f32;
                        let v = 0.2 * (t * 1131.0).sin() + 0.07 * (t * 17321.0).sin();
                        std::iter::repeat_n(v, channels as usize)
                    })
                    .collect();
                let mut reference = vec![0.0; audio.len()];
                dry.process(&audio, &mut reference);
                p.process(&mut audio, frames).unwrap();
                p.runtime.as_ref().unwrap().wait_idle();
                if position > rate / 10 {
                    changed |= audio
                        .iter()
                        .zip(&reference)
                        .any(|(a, b)| (a - b).abs() > 0.01);
                }
                position += frames;
            }
            let d = p.diagnostics.as_ref().unwrap();
            println!("rate={rate} channels={channels} quantums={quantums:?} wet_blocks_output={} dry_fallback_blocks={} underruns={} input_overruns={} output_overruns={}", d.wet_blocks_output.load(Relaxed), d.dry_fallback_blocks.load(Relaxed), d.underruns.load(Relaxed), d.input_overruns.load(Relaxed), d.output_overruns.load(Relaxed));
            assert!(changed, "only aligned dry output at {rate}/{quantums:?}");
            assert!(d.wet_blocks_output.load(Relaxed) > 0);
            assert_eq!(d.underruns.load(Relaxed), 0);
            assert_eq!(d.generation_resets.load(Relaxed), 0);
        }
    }

    #[test]
    fn diagnostics_prove_mono_inference_wet_delivery_and_live_attenuation_updates() {
        use std::sync::atomic::Ordering::{Acquire, Relaxed};

        let mut processor = FastEnhancerNoiseSuppressor::default();
        processor
            .prepare(AudioSpec {
                sample_rate: 48_000,
                channels: 1,
                max_frames: 256,
            })
            .unwrap();
        let diagnostics = processor.diagnostics.as_ref().unwrap().clone();
        let runtime_identity = std::sync::Arc::as_ptr(&diagnostics);

        for block_index in 0..80 {
            let mut block = (0..256)
                .map(|sample| {
                    let position = block_index * 256 + sample;
                    0.2 * (position as f32 * 0.071).sin() + 0.12 * (position as f32 * 0.913).sin()
                })
                .collect::<Vec<_>>();
            processor.process(&mut block, 256).unwrap();
            processor.runtime.as_ref().unwrap().wait_idle();
        }

        assert!(diagnostics.model_init_started.load(Acquire));
        assert!(diagnostics.model_init_completed.load(Acquire));
        assert!(diagnostics.model_initialized.load(Acquire));
        assert_eq!(diagnostics.channels.load(Relaxed), 1);
        assert_eq!(diagnostics.active_fastenhancer_channels.load(Relaxed), 1);
        assert!(diagnostics.fastenhancer_frames_processed.load(Relaxed) > 0);
        assert!(
            diagnostics
                .fastenhancer_channel_frames_processed
                .load(Relaxed)
                > 0
        );
        assert!(diagnostics.wet_frames_output.load(Relaxed) > 0);
        assert!(diagnostics.last_successful_inference_ms.load(Relaxed) > 0);
        let delta_db = f64::from_bits(diagnostics.wet_dry_delta_rms_db_bits.load(Relaxed));
        assert!(delta_db.is_finite() && delta_db > -119.0);
        assert!(diagnostics.status_text().contains("active_channels=1"));

        processor
            .set_parameter(FASTENHANCER_REDUCTION, 40.0)
            .unwrap();
        let mut block = vec![0.2; 256];
        processor.process(&mut block, 256).unwrap();
        processor.runtime.as_ref().unwrap().wait_idle();
        assert_eq!(
            f32::from_bits(diagnostics.effective_attenuation_bits.load(Acquire)),
            40.0
        );
        assert_eq!(
            runtime_identity,
            std::sync::Arc::as_ptr(processor.runtime.as_ref().unwrap().diagnostics())
        );
    }

    #[test]
    fn unsupported_fastenhancer_channel_layout_fails_during_setup() {
        let mut processor = FastEnhancerNoiseSuppressor::default();
        let error = processor
            .prepare(AudioSpec {
                sample_rate: 48_000,
                channels: 3,
                max_frames: 256,
            })
            .unwrap_err();
        assert!(error
            .to_string()
            .contains("FastEnhancer supports one or two channels"));
    }

    #[test]
    fn bypass_and_host_disable_are_aligned_dry_while_wet_stays_active() {
        let spec = AudioSpec {
            sample_rate: 48_000,
            channels: 1,
            max_frames: 256,
        };
        let mut wet = FastEnhancerNoiseSuppressor::default();
        wet.set_parameter(FASTENHANCER_REDUCTION, 40.0).unwrap();
        wet.prepare(spec).unwrap();

        let mut parameter_bypass = FastEnhancerNoiseSuppressor::default();
        parameter_bypass
            .set_parameter(FASTENHANCER_REDUCTION, 40.0)
            .unwrap();
        parameter_bypass.prepare(spec).unwrap();
        parameter_bypass
            .set_parameter(FASTENHANCER_BYPASS, 1.0)
            .unwrap();

        let mut host_disabled = FastEnhancerNoiseSuppressor::default();
        host_disabled
            .set_parameter(FASTENHANCER_REDUCTION, 40.0)
            .unwrap();
        host_disabled.prepare(spec).unwrap();
        assert!(host_disabled.set_host_bypass(true));

        let mut dry = DryDelay::new(wet.scheduling_frames + wet.synthesis_delay_frames);
        dry.set_delay(dry.capacity());
        let mut wet_changed = false;
        for block_index in 0..70 {
            let input: Vec<f32> = (0..256)
                .map(|frame| {
                    let sample = block_index * 256 + frame;
                    0.18 * (sample as f32 * 0.071).sin() + 0.11 * (sample as f32 * 0.913).sin()
                })
                .collect();
            let mut expected = vec![0.0; input.len()];
            dry.process(&input, &mut expected);
            let mut wet_block = input.clone();
            let mut bypass_block = input.clone();
            let mut disabled_block = input.clone();
            wet.process(&mut wet_block, 256).unwrap();
            parameter_bypass.process(&mut bypass_block, 256).unwrap();
            host_disabled.process(&mut disabled_block, 256).unwrap();
            wet.runtime.as_ref().unwrap().wait_idle();
            parameter_bypass.runtime.as_ref().unwrap().wait_idle();
            host_disabled.runtime.as_ref().unwrap().wait_idle();
            assert_eq!(bypass_block, expected, "parameter bypass lost alignment");
            assert_eq!(disabled_block, expected, "host disable lost alignment");
            if block_index > 20 {
                wet_changed |= wet_block
                    .iter()
                    .zip(&expected)
                    .any(|(actual, dry)| (actual - dry).abs() > 0.01);
            }
        }
        assert!(
            wet_changed,
            "bypass OFF never emitted wet FastEnhancer audio"
        );
        assert_ne!(
            parameter_bypass.diagnostics.as_ref().unwrap().health(),
            crate::fastenhancer_worker::FastEnhancerHealth::Overloaded,
            "manual bypass must not be reported as CPU overload"
        );
        assert_ne!(
            host_disabled.diagnostics.as_ref().unwrap().health(),
            crate::fastenhancer_worker::FastEnhancerHealth::Overloaded,
            "host disable must not be reported as CPU overload"
        );

        assert!(host_disabled.set_host_bypass(false));
        let deadline = Instant::now() + Duration::from_secs(30);
        while host_disabled
            .diagnostics
            .as_ref()
            .unwrap()
            .resync_completed
            .load(std::sync::atomic::Ordering::Acquire)
            == 0
        {
            let mut block = vec![0.2; 256];
            let mut expected = vec![0.0; 256];
            dry.process(&vec![0.2; 256], &mut expected);
            host_disabled.process(&mut block, 256).unwrap();
            assert!(Instant::now() < deadline, "host re-enable reset timed out");
            thread::yield_now();
        }
        host_disabled.runtime.as_ref().unwrap().wait_idle();
        let mut resumed_wet = false;
        for block_index in 0..30 {
            let mut block = vec![0.2; 256];
            let mut expected = vec![0.0; 256];
            dry.process(&vec![0.2; 256], &mut expected);
            host_disabled.process(&mut block, 256).unwrap();
            host_disabled.runtime.as_ref().unwrap().wait_idle();
            if block_index > 8 {
                resumed_wet |= block
                    .iter()
                    .zip(&expected)
                    .any(|(actual, dry)| (actual - dry).abs() > 0.01);
            }
        }
        assert!(
            resumed_wet,
            "wet output did not resume after host re-enable"
        );
    }

    #[test]
    fn fastenhancer_catalog_loads_all_embedded_exports() {
        let host = crate::EffectHost::new();
        for model in crate::neural_model::STUDENTS {
            let id = format!("builtin.nnnoiseless-{}", model.alias);
            assert!(host.descriptors().iter().any(|entry| entry.id == id));
            model.verify().unwrap();
            let mut state = model.channel().unwrap();
            let input = vec![0.1; state.hop()];
            let mut output = vec![f32::NAN; state.hop()];
            state.process_frame(&input, &mut output);
            assert!(output.iter().all(|sample| sample.is_finite()));
        }
    }

    #[test]
    fn fastenhancer_worker_aligns_wet_and_bypass_with_irregular_blocks() {
        for model in STUDENTS {
            let mut processor = FastEnhancerNoiseSuppressor {
                student: model,
                ..Default::default()
            };
            processor
                .prepare(AudioSpec {
                    sample_rate: 48_000,
                    channels: 1,
                    max_frames: 512,
                })
                .unwrap();
            let mut direct = model.channel().unwrap();
            let input: Vec<_> = (0..12_288)
                .map(|i| 0.12 * (i as f32 * 0.031).sin() + 0.03 * (i as f32 * 0.377).sin())
                .collect();
            let mut reference = vec![0.0; input.len()];
            for (frame, target) in input
                .chunks_exact(direct.hop())
                .zip(reference.chunks_exact_mut(direct.hop()))
            {
                direct.process_frame(frame, target);
            }

            let mut pos = 0;
            let mut wet_blocks = 0;
            let dry_mix = 10.0_f32.powf(-25.0 / 20.0);
            for frames in [256, 128, 512, 480].into_iter().cycle() {
                if pos + frames > input.len() {
                    break;
                }
                let bypass = pos >= 8_000;
                let mut block = input[pos..pos + frames].to_vec();
                crate::allocations::assert_none(|| {
                    processor.set_host_bypass(bypass);
                    processor.process(&mut block, frames as u32)
                })
                .unwrap();
                processor.runtime.as_ref().unwrap().wait_idle();
                let scheduling = processor.scheduling_frames;
                let delay = processor.synthesis_delay_frames;
                if pos >= scheduling + delay {
                    wet_blocks += usize::from(!bypass);
                    for (i, actual) in block.into_iter().enumerate() {
                        let dry = input[pos + i - scheduling - delay];
                        let wet = reference[pos + i - scheduling];
                        let expected = if bypass {
                            dry
                        } else {
                            wet + dry_mix * (dry - wet)
                        };
                        assert!(
                            (actual - expected).abs() < 2e-5,
                            "{} at {}: {actual} != {expected}",
                            model.name,
                            pos + i
                        );
                    }
                }
                pos += frames;
            }
            assert!(wet_blocks > 0, "{}", model.name);
        }
    }

    #[test]
    fn temporarily_late_worker_recovers_and_failure_keeps_aligned_dry() {
        use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
        let mut p = FastEnhancerNoiseSuppressor::default();
        p.prepare(AudioSpec {
            sample_rate: 48_000,
            channels: 1,
            max_frames: 128,
        })
        .unwrap();
        let d = p.diagnostics.as_ref().unwrap().clone();
        d.paused.store(true, Release);
        // 64 ms of backlog: later than a callback and later than playout,
        // but still inside the bounded catch-up window.
        for _ in 0..24 {
            p.process(&mut [0.2; 128], 128).unwrap();
        }
        assert_eq!(d.wet_blocks_output.load(Relaxed), 0);
        assert!(d.underruns.load(Relaxed) > 0);
        d.paused.store(false, Release);
        p.runtime.as_ref().unwrap().wait_idle();
        for _ in 0..30 {
            p.process(&mut [0.2; 128], 128).unwrap();
            p.runtime.as_ref().unwrap().wait_idle();
        }
        assert!(d.wet_blocks_output.load(Relaxed) > 0);
        // A worker inference taking 8 ms is still usable with a 2.67 ms
        // callback. Synchronize publication, without wall-clock deadlines.
        d.frame_delay_ms.store(8, Release);
        let wet_before = d.wet_blocks_output.load(Relaxed);
        for _ in 0..20 {
            p.process(&mut [0.2; 128], 128).unwrap();
            p.runtime.as_ref().unwrap().wait_idle();
        }
        assert!(d.wet_blocks_output.load(Relaxed) > wet_before);
        d.inject_error.store(true, Release);
        p.process(&mut [0.2; 128], 128).unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        while !d.worker_failed.load(Acquire) {
            assert!(Instant::now() < deadline);
            thread::yield_now();
        }
        let mut audio = [0.2; 128];
        p.process(&mut audio, 128).unwrap();
        assert_eq!(audio, [0.2; 128]);
        assert!(p.has_failed());
        assert!(d.status_text().contains("injected inference failure"));
        p.set_channel_mask(0);
        p.process(&mut audio, 128).unwrap();
        assert_eq!(audio, [0.0; 128]);
        assert!(d.worker_failed.load(Acquire));
    }

    #[test]
    fn backlog_and_queue_overflow_resynchronize_without_latency_drift() {
        use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
        let mut p = FastEnhancerNoiseSuppressor::default();
        p.prepare(AudioSpec {
            sample_rate: 48_000,
            channels: 1,
            max_frames: 128,
        })
        .unwrap();
        let d = p.diagnostics.as_ref().unwrap().clone();
        d.paused.store(true, Release);
        for _ in 0..160 {
            p.process(&mut [0.2; 128], 128).unwrap();
        }
        assert!(d.input_overruns.load(Relaxed) > 0);
        d.paused.store(false, Release);
        let deadline = Instant::now() + Duration::from_secs(30);
        while d.resync_completed.load(Acquire) == 0 {
            assert!(Instant::now() < deadline, "worker resync did not complete");
            thread::yield_now();
        }
        p.runtime.as_ref().unwrap().wait_idle();
        // First fresh input triggers the off-RT state reset after the gap.
        for _ in 0..50 {
            p.process(&mut [0.2; 128], 128).unwrap();
            p.runtime.as_ref().unwrap().wait_idle();
        }
        assert!(d.wet_blocks_output.load(Relaxed) > 0);
        assert!(d.resync_completed.load(Relaxed) > 0);
        assert!(d.stale_input_blocks_dropped.load(Relaxed) > 0);
        assert_eq!(d.generation_resets.load(Relaxed), 0);
        assert!(d.max_input_queue_depth.load(Relaxed) <= 128);
    }

    #[test]
    fn partial_enqueue_failure_requests_one_resync_and_recovers() {
        use crate::fastenhancer_worker::FASTENHANCER_QUEUE_CAPACITY;
        use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
        let mut p = FastEnhancerNoiseSuppressor::default();
        p.prepare(AudioSpec {
            sample_rate: 48_000,
            channels: 1,
            max_frames: 2_048,
        })
        .unwrap();
        let d = p.diagnostics.as_ref().unwrap().clone();
        d.paused.store(true, Release);
        for _ in 0..128 {
            p.process(&mut vec![0.2; 480], 480).unwrap();
        }
        // A large host callback is split into bounded worker slots. With the
        // queue full, a partial enqueue must invalidate the wet epoch rather
        // than leave a silent hole in its timeline.
        p.process(&mut vec![0.2; 2_048], 2_048).unwrap();
        assert!(d.input_frames_rejected.load(Relaxed) > 0);
        assert_eq!(d.resync_requests.load(Relaxed), 1);
        d.paused.store(false, Release);
        let deadline = Instant::now() + Duration::from_secs(30);
        while d.resync_completed.load(Acquire) == 0 {
            assert!(
                Instant::now() < deadline,
                "partial enqueue resync did not complete"
            );
            thread::yield_now();
        }
        for _ in 0..60 {
            p.process(&mut [0.2; 480], 480).unwrap();
            p.runtime.as_ref().unwrap().wait_idle();
        }
        assert!(d.wet_frames_output.load(Relaxed) > 0);
        assert!(d.max_input_queue_depth.load(Relaxed) <= FASTENHANCER_QUEUE_CAPACITY as u64);
    }

    #[test]
    fn repeated_overloads_resynchronize_without_restarting_worker() {
        use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
        let mut p = FastEnhancerNoiseSuppressor::default();
        p.prepare(AudioSpec {
            sample_rate: 48_000,
            channels: 1,
            max_frames: 128,
        })
        .unwrap();
        let d = p.diagnostics.as_ref().unwrap().clone();
        for expected_resync in 1..=2 {
            d.paused.store(true, Release);
            for _ in 0..160 {
                p.process(&mut [0.2; 128], 128).unwrap();
            }
            d.paused.store(false, Release);
            let deadline = Instant::now() + Duration::from_secs(30);
            while d.resync_completed.load(Acquire) < expected_resync {
                assert!(Instant::now() < deadline, "worker resync did not complete");
                thread::yield_now();
            }
            for _ in 0..45 {
                p.process(&mut [0.2; 128], 128).unwrap();
                p.runtime.as_ref().unwrap().wait_idle();
            }
        }
        assert_eq!(d.resync_requests.load(Relaxed), 2);
        assert_eq!(d.resync_completed.load(Relaxed), 2);
        assert!(d.wet_frames_output.load(Relaxed) > 0);
        assert!(!d.worker_failed.load(Acquire));
    }

    #[test]
    fn permanently_slow_worker_stays_bounded_and_uses_dry_fallback() {
        use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
        let mut p = FastEnhancerNoiseSuppressor::default();
        p.prepare(AudioSpec {
            sample_rate: 48_000,
            channels: 1,
            max_frames: 128,
        })
        .unwrap();
        let d = p.diagnostics.as_ref().unwrap().clone();
        // Prime a healthy worker first. The following phase then slows each
        // native inference to a sustained factor above realtime, allowing the
        // persistent estimator—not merely queue overflow—to classify it.
        for _ in 0..24 {
            p.process(&mut [0.2; 128], 128).unwrap();
            p.runtime.as_ref().unwrap().wait_idle();
        }
        // Nano processes 512 samples (10.67 ms) per frame. Add
        // enough artificial work to make the sustained service rate clearly
        // slower than realtime even on a fast release-build host.
        d.frame_delay_ms.store(14, Release);
        let overload_deadline = Instant::now() + Duration::from_secs(30);
        while d.worker_state.load(Acquire)
            != crate::fastenhancer_worker::FastEnhancerWorkerState::Overloaded.as_u32()
        {
            assert!(
                Instant::now() < overload_deadline,
                "slow worker never became overloaded"
            );
            // Keep the synthetic producer 32 ms ahead. That supplies the live
            // backlog needed for CPU classification without tripping the
            // separate 80 ms queue limit on a loaded test machine.
            let ahead = p
                .input_frame_position
                .saturating_sub(d.worker_input_frame.load(Acquire));
            if ahead < 48 * 32 {
                p.process(&mut [0.2; 128], 128).unwrap();
            } else {
                thread::sleep(Duration::from_millis(1));
            }
        }
        p.process(&mut [0.2; 128], 128).unwrap();
        assert!(d.input_blocks_skipped_overloaded.load(Relaxed) > 0);
        assert!(d.dry_frames_output.load(Relaxed) > 0);
        assert!(d.max_input_queue_depth.load(Relaxed) <= 128);
        assert!(!d.worker_failed.load(Acquire));
        assert_eq!(
            d.overload_reason.load(Acquire),
            crate::fastenhancer_worker::FastEnhancerOverloadReason::CpuTooSlow as u32
        );
        assert!(
            d.resync_requests.load(Relaxed)
                <= 1 + crate::fastenhancer_worker::FASTENHANCER_MAX_AUTOMATIC_RETRIES as u64,
            "automatic overload retries must remain bounded"
        );
        assert_eq!(
            d.resync_completed.load(Relaxed),
            d.resync_requests.load(Relaxed)
        );
    }

    #[test]
    fn worker_resync_warmup_preserves_connected_aligned_dry() {
        let mut p = FastEnhancerNoiseSuppressor::default();
        p.set_parameter(FASTENHANCER_REDUCTION, 0.02).unwrap();
        p.prepare(AudioSpec {
            sample_rate: 48_000,
            channels: 1,
            max_frames: 128,
        })
        .unwrap();
        for _ in 0..40 {
            p.process(&mut [0.2; 128], 128).unwrap();
            p.runtime.as_ref().unwrap().wait_idle();
        }
        // Model a real missing input range without clearing the RT dry ring.
        p.input_frame_position += 128;
        for _ in 0..40 {
            let mut audio = [0.2; 128];
            p.process(&mut audio, 128).unwrap();
            p.runtime.as_ref().unwrap().wait_idle();
            assert!(
                audio.iter().all(|sample| *sample > 0.05),
                "synthesis warmup replaced valid dry audio with silence"
            );
        }
    }

    #[test]
    fn reset_that_outlasts_backlog_does_not_trigger_reset_storm() {
        use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
        let mut p = FastEnhancerNoiseSuppressor::default();
        p.prepare(AudioSpec {
            sample_rate: 48_000,
            channels: 1,
            max_frames: 128,
        })
        .unwrap();
        let d = p.diagnostics.as_ref().unwrap().clone();
        d.reset_paused.store(true, Release);
        p.reset();
        p.process(&mut [0.2; 128], 128).unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        while d.recovery_attempts.load(Acquire) == 0 {
            assert!(Instant::now() < deadline);
            thread::yield_now();
        }
        // Stream time advances by more than the maximum backlog while the
        // worker rebuild is held. This deterministically models a slow reset.
        for _ in 0..80 {
            p.process(&mut [0.2; 128], 128).unwrap();
        }
        d.reset_paused.store(false, Release);
        let deadline = Instant::now() + Duration::from_secs(30);
        while d.resync_completed.load(Acquire) == 0 {
            assert!(Instant::now() < deadline, "worker resync did not complete");
            thread::yield_now();
        }
        p.runtime.as_ref().unwrap().wait_idle();
        for _ in 0..40 {
            p.process(&mut [0.2; 128], 128).unwrap();
            p.runtime.as_ref().unwrap().wait_idle();
        }
        assert_eq!(d.generation_resets.load(Relaxed), 1);
        assert!(d.wet_blocks_output.load(Relaxed) > 0);
    }

    #[test]
    fn sinc_roundtrip_impulse_is_centered_without_extra_signal_delay() {
        use nnnoiseless::Resampler;
        for rate in [16_000, 44_100, 48_000, 96_000] {
            let mut input = vec![0.0; rate / 10];
            let impulse = rate / 20;
            input[impulse] = 1.0;
            let mut down = Resampler::new(rate as f64, 48_000.0, 1);
            let mut up = Resampler::new(48_000.0, rate as f64, 1);
            let mut native = Vec::new();
            let mut host = Vec::new();
            for chunk in input.chunks(128) {
                down.process(chunk, &mut native);
            }
            for chunk in native.chunks(512) {
                up.process(chunk, &mut host);
            }
            let peak = host
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
                .unwrap()
                .0;
            assert!(
                peak.abs_diff(impulse) <= 1,
                "rate={rate} peak={peak} expected={impulse}"
            );
            let mut dry = DryDelay::new(rate / 20);
            dry.set_delay(rate / 20);
            let mut out = vec![0.0; input.len()];
            dry.process(&input, &mut out);
            assert_eq!(out.iter().position(|s| *s != 0.0), None); // impulse arrives at the next block boundary
            dry.process(&[0.0], &mut out[..1]);
            assert_eq!(out[0], 1.0);
        }
    }

    #[test]
    fn embedded_model_worker_preserves_silence_and_sanitizes_input() {
        let mut processor = FastEnhancerNoiseSuppressor::default();
        processor
            .prepare(AudioSpec {
                sample_rate: 48_000,
                channels: 2,
                max_frames: 480,
            })
            .expect("pinned FastEnhancer model should prepare");
        for _ in 0..24 {
            let mut silence = vec![0.0; 960];
            processor.process(&mut silence, 480).unwrap();
            assert!(silence.iter().all(|sample| *sample == 0.0));
        }
        let mut invalid = vec![f32::NAN, f32::INFINITY, -f32::INFINITY, 0.0];
        processor.process(&mut invalid, 2).unwrap();
        assert!(invalid.iter().all(|sample| sample.is_finite()));
    }

    #[test]
    fn worker_headroom_is_bounded_by_the_aligned_dry_history() {
        use std::sync::atomic::Ordering::Relaxed;

        let mut processor = FastEnhancerNoiseSuppressor::default();
        processor
            .prepare(AudioSpec {
                sample_rate: 48_000,
                channels: 1,
                max_frames: 256,
            })
            .unwrap();
        processor.set_host_bypass(true);
        let diagnostics = processor.diagnostics.as_ref().unwrap().clone();
        diagnostics.paused.store(true, Relaxed);
        diagnostics.performance_windows.store(100, Relaxed);
        diagnostics
            .stable_worker_p99_ns
            .store(1_000_000_000, Relaxed);

        let capacity = processor.dry_delay.as_ref().unwrap().capacity();
        let mut first = [0.0; 256];
        first[0] = 0.25;
        processor.process(&mut first, 256).unwrap();
        assert!(first.iter().all(|sample| *sample == 0.0));
        assert_eq!(
            processor.scheduling_frames + processor.synthesis_delay_frames,
            capacity
        );
        assert_eq!(
            diagnostics.total_latency_frames.load(Relaxed),
            capacity as u64
        );

        let mut output = Vec::new();
        while output.len() + 256 <= capacity {
            let mut block = [0.0; 256];
            processor.process(&mut block, 256).unwrap();
            output.extend(block);
        }
        assert_eq!(
            output.iter().position(|sample| *sample != 0.0),
            Some(capacity - 256)
        );
        assert_eq!(output[capacity - 256], 0.25);
    }

    #[test]
    fn realtime_process_keeps_prepared_buffer_capacities() {
        let mut processor = FastEnhancerNoiseSuppressor::default();
        processor
            .prepare(AudioSpec {
                sample_rate: 48_000,
                channels: 2,
                max_frames: 480,
            })
            .unwrap();
        let fallback_capacity = processor.fallback.capacity();
        let wet_capacity = processor.wet.capacity();
        let delay_capacity = processor
            .dry_delay
            .as_ref()
            .expect("prepared dry delay")
            .capacity();
        for _ in 0..16 {
            let mut block = vec![0.0; 960];
            processor.process(&mut block, 480).unwrap();
        }
        assert_eq!(processor.fallback.capacity(), fallback_capacity);
        assert_eq!(processor.wet.capacity(), wet_capacity);
        assert_eq!(
            processor
                .dry_delay
                .as_ref()
                .expect("prepared dry delay")
                .capacity(),
            delay_capacity
        );
    }

    #[test]
    fn disconnect_generation_forces_both_channels_to_silence() {
        let mut processor = FastEnhancerNoiseSuppressor::default();
        processor
            .prepare(AudioSpec {
                sample_rate: 16_000,
                channels: 2,
                max_frames: 160,
            })
            .unwrap();
        processor.set_channel_mask(1);
        let mut block = vec![0.0; 320];
        for frame in 0..160 {
            block[frame * 2] = 0.25;
            block[frame * 2 + 1] = -0.75;
        }
        processor.process(&mut block, 160).unwrap();
        assert!(block.chunks_exact(2).all(|stereo| stereo[1] == 0.0));
        processor.process(&mut block, 160).unwrap();
        assert!(block.chunks_exact(2).all(|stereo| stereo[1] == 0.0));
    }

    #[test]
    fn mono_and_partial_stereo_routes_only_run_connected_fastenhancer_channels() {
        use std::sync::atomic::Ordering::Relaxed;

        let mut mono = FastEnhancerNoiseSuppressor::default();
        mono.prepare(AudioSpec {
            sample_rate: 48_000,
            channels: 1,
            max_frames: 480,
        })
        .unwrap();
        for _ in 0..12 {
            mono.process(&mut [0.2; 480], 480).unwrap();
            mono.runtime.as_ref().unwrap().wait_idle();
        }
        let mono_diagnostics = mono.diagnostics.as_ref().unwrap();
        assert_eq!(
            mono_diagnostics.active_fastenhancer_channels.load(Relaxed),
            1
        );
        assert!(mono_diagnostics.fastenhancer_frames_processed.load(Relaxed) > 0);

        let mut partial = FastEnhancerNoiseSuppressor::default();
        partial
            .prepare(AudioSpec {
                sample_rate: 48_000,
                channels: 2,
                max_frames: 480,
            })
            .unwrap();
        partial.set_channel_mask(1);
        let diagnostics = partial.diagnostics.as_ref().unwrap().clone();
        let reset_deadline = Instant::now() + Duration::from_secs(90);
        while diagnostics
            .resync_completed
            .load(std::sync::atomic::Ordering::Acquire)
            == 0
        {
            assert!(
                Instant::now() < reset_deadline,
                "mono channel-mask reset did not complete"
            );
            thread::yield_now();
        }
        for _ in 0..12 {
            let mut block = vec![0.2; 960];
            partial.process(&mut block, 480).unwrap();
            partial.runtime.as_ref().unwrap().wait_idle();
            assert!(block.chunks_exact(2).all(|stereo| stereo[1] == 0.0));
        }
        assert_eq!(diagnostics.active_fastenhancer_channels.load(Relaxed), 1);
        // `fastenhancer_frames_processed` counts native inference calls. With the
        // right input disconnected, it must not double as it would for two
        // independent stereo denoisers.
        assert!(diagnostics.fastenhancer_frames_processed.load(Relaxed) >= 8);
        assert_eq!(
            diagnostics
                .fastenhancer_channel_frames_processed
                .load(Relaxed),
            diagnostics.fastenhancer_frames_processed.load(Relaxed) * 512
        );
    }

    #[test]
    fn bypass_includes_nano_synthesis_latency() {
        let mut processor = FastEnhancerNoiseSuppressor::default();
        processor
            .prepare(AudioSpec {
                sample_rate: 16_000,
                channels: 1,
                max_frames: 1_024,
            })
            .unwrap();
        processor.set_parameter(FASTENHANCER_BYPASS, 1.0).unwrap();

        let mut first = vec![0.25; 160];
        processor.process(&mut first, 160).unwrap();
        assert!(first.iter().all(|sample| *sample == 0.0));

        let mut second = vec![0.5; 160];
        processor.process(&mut second, 160).unwrap();
        assert!(second.iter().all(|sample| *sample == 0.0));

        for _ in 0..3 {
            let mut warmup = vec![0.75; 160];
            processor.process(&mut warmup, 160).unwrap();
            assert!(warmup.iter().all(|sample| *sample == 0.0));
        }
        let mut third = vec![0.75; 160];
        processor.process(&mut third, 160).unwrap();
        // 640 scheduling frames plus ceil(512 / 3) synthesis frames at 16 kHz.
        assert_eq!(&third[..11], &[0.0; 11]);
        assert!(third[11..]
            .iter()
            .all(|sample| (*sample - 0.25).abs() < 1e-6));
    }

    #[test]
    fn pipewire_gain_controls_apply_on_the_next_block_and_survive_reprepare() {
        let spec = AudioSpec {
            sample_rate: 48_000,
            channels: 1,
            max_frames: 256,
        };
        for model in STUDENTS {
            let mut processor = FastEnhancerNoiseSuppressor {
                student: model,
                ..Default::default()
            };
            processor
                .set_parameter(FASTENHANCER_REDUCTION, 0.0)
                .unwrap();
            processor.prepare(spec).unwrap();
            let controls = processor.diagnostics.clone().unwrap();
            controls.paused.store(true, Ordering::Release);
            for _ in 0..12 {
                processor.process(&mut [0.25; 256], 256).unwrap();
            }
            controls
                .set_control_parameter(FASTENHANCER_OUTPUT_GAIN_DB, -6.0)
                .unwrap();
            let mut block = [0.25; 256];
            crate::allocations::assert_none(|| processor.process(&mut block, 256)).unwrap();
            let expected = 0.25 * 10.0_f32.powf(-6.0 / 20.0);
            assert!(block.iter().all(|v| (v - expected).abs() < 1e-6));

            // Raising the input level while the delayed signal is still quiet
            // makes automatic compensation ramp up over the next block.
            controls
                .set_control_parameter(FASTENHANCER_AUTO_GAIN_COMPENSATION, 1.0)
                .unwrap();
            block.fill(0.5);
            processor.process(&mut block, 256).unwrap();
            assert!(block[255] > block[0] && block[0] > expected);
            controls
                .set_control_parameter(FASTENHANCER_BYPASS, 1.0)
                .unwrap();
            block.fill(0.5);
            processor.process(&mut block, 256).unwrap();
            assert_eq!(block, [0.25; 256]);

            controls
                .set_control_parameter(FASTENHANCER_OUTPUT_GAIN_DB, 20.0)
                .unwrap();
            assert!(controls
                .set_control_parameter(FASTENHANCER_OUTPUT_GAIN_DB, f32::NAN)
                .is_err());
            processor.prepare(spec).unwrap();
            assert_eq!(processor.gain.settings(), (12.0, true));
            assert!(processor.bypass);
        }
    }

    #[test]
    fn zero_reduction_includes_nano_synthesis_latency() {
        let mut processor = FastEnhancerNoiseSuppressor::default();
        processor
            .prepare(AudioSpec {
                sample_rate: 16_000,
                channels: 1,
                max_frames: 1_024,
            })
            .unwrap();
        processor
            .diagnostics
            .as_ref()
            .unwrap()
            .set_control_parameter(FASTENHANCER_REDUCTION, 0.0)
            .unwrap();

        let mut first = vec![0.25; 160];
        processor.process(&mut first, 160).unwrap();
        assert!(first.iter().all(|sample| *sample == 0.0));

        let mut second = vec![0.5; 160];
        processor.process(&mut second, 160).unwrap();
        assert!(second.iter().all(|sample| *sample == 0.0));

        for _ in 0..3 {
            let mut warmup = vec![0.75; 160];
            processor.process(&mut warmup, 160).unwrap();
            assert!(warmup.iter().all(|sample| *sample == 0.0));
        }
        let mut third = vec![0.75; 160];
        processor.process(&mut third, 160).unwrap();
        // 640 scheduling frames plus ceil(512 / 3) synthesis frames at 16 kHz.
        assert_eq!(&third[..11], &[0.0; 11]);
        assert!(third[11..]
            .iter()
            .all(|sample| (*sample - 0.25).abs() < 1e-6));
    }

    #[test]
    fn large_quantum_grows_scheduling_before_wet_read() {
        let mut processor = FastEnhancerNoiseSuppressor::default();
        processor
            .set_parameter(FASTENHANCER_REDUCTION, 40.0)
            .unwrap();
        processor
            .prepare(AudioSpec {
                sample_rate: 48_000,
                channels: 2,
                max_frames: 16_384,
            })
            .unwrap();
        let mut block = vec![0.1; 2_048 * 2];
        processor.process(&mut block, 2_048).unwrap();
        assert!(processor.scheduling_frames >= 2_048);
        let diagnostics = processor.diagnostics.as_ref().unwrap();
        assert!(
            diagnostics
                .scheduling_frames
                .load(std::sync::atomic::Ordering::Acquire)
                >= 2_048
        );
        assert!(
            diagnostics
                .max_host_quantum
                .load(std::sync::atomic::Ordering::Acquire)
                >= 2_048
        );
        assert!(
            diagnostics
                .total_latency_frames
                .load(std::sync::atomic::Ordering::Acquire)
                >= processor.scheduling_frames as u64 + processor.synthesis_delay_frames as u64
        );
    }

    #[test]
    fn quantum_latency_only_grows_during_variable_callbacks() {
        let mut processor = FastEnhancerNoiseSuppressor::default();
        processor
            .prepare(AudioSpec {
                sample_rate: 48_000,
                channels: 1,
                max_frames: 2_048,
            })
            .unwrap();
        let mut block = vec![0.1; 256];
        processor.process(&mut block, 256).unwrap();
        let initial = processor.scheduling_frames;
        let mut large = vec![0.1; 2_048];
        processor.process(&mut large, 2_048).unwrap();
        let grown = processor.scheduling_frames;
        assert!(grown >= 2_048);
        let mut small = vec![0.1; 128];
        processor.process(&mut small, 128).unwrap();
        assert!(processor.scheduling_frames >= grown);
        assert!(grown >= initial);
    }

    #[test]
    fn wet_request_never_includes_the_callback_just_submitted() {
        for callback_start in [0, 1, 511, 512, 4_096, 48_000] {
            for frames in [1, 128, 512, 2_048] {
                for schedule in [40, 512, 2_048, 4_096] {
                    let schedule = schedule.max(frames as usize);
                    let (start, requested, _) = safe_wet_request(callback_start, frames, schedule);
                    assert!(
                        start + requested as u64 <= callback_start,
                        "callback_start={callback_start} frames={frames} schedule={schedule}"
                    );
                }
            }
        }
    }

    #[test]
    #[ignore = "30-second release real-time throughput measurement"]
    fn sustained_48k_stereo_256_keeps_wet_audio_dominant() {
        if cfg!(debug_assertions) {
            eprintln!("run this sustained throughput check in release mode");
            return;
        }
        use std::sync::atomic::Ordering::Relaxed;
        let mut processor = FastEnhancerNoiseSuppressor::default();
        processor
            .set_parameter(FASTENHANCER_REDUCTION, 40.0)
            .unwrap();
        processor
            .prepare(AudioSpec {
                sample_rate: 48_000,
                channels: 2,
                max_frames: 256,
            })
            .unwrap();
        let callbacks = 30 * 48_000 / 256;
        let period = Duration::from_secs_f64(256.0 / 48_000.0);
        let started = Instant::now();
        for index in 0..callbacks {
            let mut block = vec![0.0; 512];
            for frame in 0..256 {
                let sample = ((index * 256 + frame) as f32 * 0.071).sin() * 0.18
                    + ((index * 256 + frame) as f32 * 0.913).sin() * 0.11;
                block[frame * 2] = sample;
                block[frame * 2 + 1] = sample;
            }
            processor.process(&mut block, 256).unwrap();
            let next = started + period * (index as u32 + 1);
            if let Some(remaining) = next.checked_duration_since(Instant::now()) {
                thread::sleep(remaining);
            }
        }
        processor.runtime.as_ref().unwrap().wait_idle();
        let diagnostics = processor.diagnostics.as_ref().unwrap();
        let wet = diagnostics.wet_frames_output.load(Relaxed);
        let dry = diagnostics.dry_frames_output.load(Relaxed);
        let ratio = wet as f64 / (wet + dry).max(1) as f64;
        println!(
            "sustained 48k/stereo/256: wet_frames={wet} dry_frames={dry} wet_ratio={:.3} input_overruns={} output_overruns={} underruns={} queue_peak={} resync={}/{}",
            ratio,
            diagnostics.input_overruns.load(Relaxed),
            diagnostics.output_overruns.load(Relaxed),
            diagnostics.underruns.load(Relaxed),
            diagnostics.max_input_queue_depth.load(Relaxed),
            diagnostics.resync_requests.load(Relaxed),
            diagnostics.resync_completed.load(Relaxed),
        );
        assert!(ratio > 0.99);
        assert_eq!(diagnostics.input_overruns.load(Relaxed), 0);
        assert_eq!(diagnostics.output_overruns.load(Relaxed), 0);
    }

    #[test]
    #[ignore = "manual FastEnhancer performance measurement"]
    fn benchmark_fastenhancer_rates() {
        let cases = [
            (16_000, 1, 160),
            (44_100, 1, 441),
            (48_000, 1, 480),
            (48_000, 2, 480),
            (96_000, 1, 960),
            (96_000, 2, 960),
            (48_000, 1, 64),
            (48_000, 1, 128),
            (48_000, 1, 256),
            (48_000, 1, 512),
            (48_000, 1, 1024),
            (48_000, 2, 64),
            (48_000, 2, 128),
            (48_000, 2, 256),
            (48_000, 2, 512),
            (48_000, 2, 1024),
            (48_000, 1, 2048),
            (48_000, 2, 2048),
            (96_000, 1, 256),
            (96_000, 1, 480),
            (96_000, 1, 1024),
            (96_000, 2, 256),
            (96_000, 2, 480),
            (96_000, 2, 1024),
        ];
        for (sample_rate, channels, frames) in cases {
            let mut processor = FastEnhancerNoiseSuppressor::default();
            processor
                .prepare(AudioSpec {
                    sample_rate,
                    channels,
                    max_frames: frames,
                })
                .expect("embedded FastEnhancer model should prepare");
            let diagnostics = processor
                .diagnostics
                .as_ref()
                .expect("worker diagnostics")
                .clone();
            for _ in 0..500 {
                if diagnostics
                    .worker_ready
                    .load(std::sync::atomic::Ordering::Acquire)
                {
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
            let mut callback_us = Vec::with_capacity(120);
            for block_index in 0..120 {
                let mut block = vec![0.0; frames as usize * channels as usize];
                for frame in 0..frames as usize {
                    let sample = (2.0
                        * std::f32::consts::PI
                        * 180.0
                        * (block_index * frames as usize + frame) as f32
                        / sample_rate as f32)
                        .sin()
                        * 0.1;
                    for channel in 0..channels as usize {
                        block[frame * channels as usize + channel] = sample;
                    }
                }
                let started = Instant::now();
                processor.process(&mut block, frames).unwrap();
                callback_us.push(started.elapsed().as_micros());
                thread::sleep(Duration::from_secs_f64(frames as f64 / sample_rate as f64));
            }
            // Keep consuming the delayed output while the worker drains the
            // final input. Ending the producer immediately would make the
            // output queue look full even though a real host callback keeps
            // reading it at the configured cadence.
            let tail_callbacks = (sample_rate / frames * 100 / 1000).max(1);
            for _ in 0..tail_callbacks {
                let mut tail = vec![0.0; frames as usize * channels as usize];
                processor.process(&mut tail, frames).unwrap();
                thread::sleep(Duration::from_secs_f64(frames as f64 / sample_rate as f64));
            }
            processor.runtime.as_ref().unwrap().wait_idle();
            callback_us.sort_unstable();
            let processed = diagnostics
                .processed_blocks
                .load(std::sync::atomic::Ordering::Relaxed);
            let average = callback_us.iter().sum::<u128>() as f64 / callback_us.len() as f64;
            let p95 = callback_us[callback_us.len() * 95 / 100];
            let p99 = callback_us[callback_us.len() * 99 / 100];
            let inference_total = diagnostics
                .inference_ns
                .load(std::sync::atomic::Ordering::Relaxed);
            let inference_average = if processed == 0 {
                0.0
            } else {
                inference_total as f64 / processed as f64 / 1_000.0
            };
            let inference_max = diagnostics
                .max_inference_ns
                .load(std::sync::atomic::Ordering::Relaxed)
                / 1_000;
            let mut timings: Vec<u64> = diagnostics
                .timings
                .lock()
                .unwrap()
                .iter()
                .copied()
                .collect();
            timings.sort_unstable();
            let percentile =
                |pct: usize| timings.get(timings.len() * pct / 100).copied().unwrap_or(0) / 1000;
            let wet_frames = diagnostics
                .wet_frames_output
                .load(std::sync::atomic::Ordering::Relaxed);
            let dry_frames = diagnostics
                .dry_frames_output
                .load(std::sync::atomic::Ordering::Relaxed);
            let latency_frames = diagnostics
                .total_latency_frames
                .load(std::sync::atomic::Ordering::Relaxed);
            let realtime_factor = f64::from_bits(
                diagnostics
                    .realtime_factor_bits
                    .load(std::sync::atomic::Ordering::Relaxed),
            );
            println!("rate={sample_rate} channels={channels} quantum={frames} callback_audio_ms={:.3} latency_ms={:.3} worker_p95_us={} worker_p99_us={} wet_blocks_output={} dry_fallback_blocks={} wet_frames_output={} dry_frames_output={} wet_ratio={:.3} resync={}/{} stale_input/wet={}/{} lifetime_rt_factor={:.3} ewma_rt_factor={:.3} input_frames_rejected={} skipped_overload={} queue_overruns={} output_overruns={}", frames as f64 * 1000.0 / sample_rate as f64, latency_frames as f64 * 1000.0 / sample_rate as f64, percentile(95), percentile(99), diagnostics.wet_blocks_output.load(std::sync::atomic::Ordering::Relaxed), diagnostics.dry_fallback_blocks.load(std::sync::atomic::Ordering::Relaxed), wet_frames, dry_frames, wet_frames as f64 / (wet_frames + dry_frames).max(1) as f64, diagnostics.resync_requests.load(std::sync::atomic::Ordering::Relaxed), diagnostics.resync_completed.load(std::sync::atomic::Ordering::Relaxed), diagnostics.stale_input_blocks_dropped.load(std::sync::atomic::Ordering::Relaxed), diagnostics.stale_output_blocks_dropped.load(std::sync::atomic::Ordering::Relaxed), realtime_factor, f64::from_bits(diagnostics.ewma_realtime_factor_bits.load(std::sync::atomic::Ordering::Relaxed)), diagnostics.input_frames_rejected.load(std::sync::atomic::Ordering::Relaxed), diagnostics.input_blocks_skipped_overloaded.load(std::sync::atomic::Ordering::Relaxed), diagnostics.input_queue_overruns.load(std::sync::atomic::Ordering::Relaxed), diagnostics.output_overruns.load(std::sync::atomic::Ordering::Relaxed));
            println!(
                "rate={sample_rate} channels={channels} quantum={frames} callback_avg_us={average:.2} callback_p95_us={p95} callback_p99_us={p99} input_blocks={processed} fastenhancer_inferences={} fastenhancer_channel_samples={} active_fastenhancer_channels={} worker_avg_us={inference_average:.2} worker_max_us={inference_max} stable_p95_us={} stable_p99_us={} max_input_queue_depth={} max_output_queue_depth={} max_backlog_frames={} underruns={} input_overruns={} input_queue_overruns={} output_overruns={} input_blocks_pushed={} input_blocks_rejected={} skipped_recovery={} skipped_overloaded={} input_frames_rejected={} resets={} recovery_attempts={} recovery_successes={}",
                diagnostics
                    .fastenhancer_frames_processed
                    .load(std::sync::atomic::Ordering::Relaxed),
                diagnostics
                    .fastenhancer_channel_frames_processed
                    .load(std::sync::atomic::Ordering::Relaxed),
                diagnostics.active_fastenhancer_channels.load(std::sync::atomic::Ordering::Relaxed),
                diagnostics.stable_worker_p95_ns.load(std::sync::atomic::Ordering::Relaxed) / 1_000,
                diagnostics.stable_worker_p99_ns.load(std::sync::atomic::Ordering::Relaxed) / 1_000,
                diagnostics
                    .max_input_queue_depth
                    .load(std::sync::atomic::Ordering::Relaxed),
                diagnostics
                    .max_output_queue_depth
                    .load(std::sync::atomic::Ordering::Relaxed),
                diagnostics
                    .max_worker_backlog_frames
                    .load(std::sync::atomic::Ordering::Relaxed),
                diagnostics
                    .underruns
                    .load(std::sync::atomic::Ordering::Relaxed),
                diagnostics
                    .input_overruns
                    .load(std::sync::atomic::Ordering::Relaxed),
                diagnostics
                    .input_queue_overruns
                    .load(std::sync::atomic::Ordering::Relaxed),
                diagnostics
                    .output_overruns
                    .load(std::sync::atomic::Ordering::Relaxed),
                diagnostics
                    .input_blocks_pushed
                    .load(std::sync::atomic::Ordering::Relaxed),
                diagnostics
                    .input_blocks_rejected
                    .load(std::sync::atomic::Ordering::Relaxed),
                diagnostics
                    .input_blocks_skipped_recovery
                    .load(std::sync::atomic::Ordering::Relaxed),
                diagnostics
                    .input_blocks_skipped_overloaded
                    .load(std::sync::atomic::Ordering::Relaxed),
                diagnostics
                    .input_frames_rejected
                    .load(std::sync::atomic::Ordering::Relaxed),
                diagnostics
                    .generation_resets
                    .load(std::sync::atomic::Ordering::Relaxed),
                diagnostics
                    .recovery_attempts
                    .load(std::sync::atomic::Ordering::Relaxed),
                diagnostics
                    .recovery_successes
                    .load(std::sync::atomic::Ordering::Relaxed),
            );
        }
    }
}
