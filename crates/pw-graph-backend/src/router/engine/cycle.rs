//! One audio block. Buffers and sink feedback paths are prepared in routes.

use super::{
    AudioFormat, ChannelMap, Destination, Mix, ProcessReport, ProcessorSlot, RouteDiagnostics,
    RouteTable, RouterCore, StreamHealth,
};
use crate::router::RouteFault;
use qpw_audio::dsp;
use std::time::Instant;

/// Proportional gain of the drift controller, in ratio units per unit of
/// fill-level error. Small on purpose: correcting a full buffer in one block
/// would be audible, and the error it fights accumulates over minutes.
const DRIFT_GAIN: f64 = 20.0 / 1_000_000.0;

impl ProcessorSlot {
    /// Keep the last good signal when a plugin fails partway through a block.
    fn process(&mut self, block: &mut [f32], fallback: &mut [f32], frames: usize) -> bool {
        let aligned_bypass = self.processor.set_host_bypass(self.bypassed);
        if self.bypassed && !aligned_bypass {
            return true;
        }
        fallback.copy_from_slice(block);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.processor.process(block, frames as u32)
        }));
        if !matches!(result, Ok(Ok(()))) || !block.iter().all(|sample| sample.is_finite()) {
            block.copy_from_slice(fallback);
            return false;
        }
        // Stateful workers can supply an aligned dry signal while failed.
        !self.processor.has_failed()
    }
}

impl Destination {
    /// Map channels before converting the rate. Unconsumed frames stay in
    /// staging across blocks, even when drift correction returns to unity.
    fn mix_block(
        &mut self,
        input: &[f32],
        source: AudioFormat,
        mix: &mut Mix,
        diagnostics: &RouteDiagnostics,
    ) -> bool {
        let channels = usize::from(mix.channels);
        let signal = if self.map == ChannelMap::Identity
            && self.staged_frames == 0
            && self.resampler.is_passthrough()
        {
            input
        } else {
            let frames = source.frames(input.len());
            let mapped = self.map.apply(
                input,
                source.channels,
                &mut self.staging[self.staged_frames * channels..],
                mix.channels,
            );
            if mapped < frames {
                diagnostics.note_source_overrun((frames - mapped) as u64);
            }
            self.staged_frames += mapped;
            let available = self.staged_frames * channels;
            let converted = self
                .resampler
                .process_or_copy(&self.staging[..available], &mut self.converted);
            if converted.consumed != 0 {
                self.staging
                    .copy_within(converted.consumed * channels..available, 0);
                self.staged_frames -= converted.consumed;
            }
            &self.converted[..converted.produced * channels]
        };
        let written = dsp::mix_into(signal, &mut mix.buffer, self.gain);
        mix.frames = mix.frames.max(written / channels);
        if written < signal.len() {
            diagnostics.note_sink_overrun(((signal.len() - written) / channels) as u64);
            return false;
        }
        true
    }
}

impl RouterCore {
    /// Move one block using preallocated buffers. Only device loss needs
    /// space in the returned list. Ordinary dropouts update route counters.
    pub fn process(&mut self) -> ProcessReport {
        let block_frames = self.config.block_frames;
        let mut report = ProcessReport {
            frames: block_frames,
            lost: Vec::new(),
        };

        let RouterCore {
            sources,
            sinks,
            processors,
            table,
            frame_clock,
            ..
        } = self;
        let RouteTable { routes, mixes } = table;

        // A short contributor must never replay a previous cycle's tail.
        for mix in mixes.iter_mut() {
            mix.buffer.fill(0.0);
            mix.frames = 0;
        }

        for route in routes.iter_mut() {
            let route_started = Instant::now();
            let Some(slot) = sources.get_mut(&route.source) else {
                // A source cannot vanish while routed -- `remove_source`
                // refuses -- so this is unreachable rather than tolerated.
                route.diagnostics.set_fault(RouteFault::DeviceLost);
                report.lost.push(route.id);
                continue;
            };

            let wanted = route.format.samples(block_frames);
            let read = slot.source.read(&mut route.input[..wanted]);
            if read.health == StreamHealth::Lost {
                route.diagnostics.set_fault(RouteFault::DeviceLost);
                report.lost.push(route.id);
                continue;
            }
            let frames = read.frames.min(block_frames);
            if frames < block_frames {
                route
                    .diagnostics
                    .note_source_underrun((block_frames - frames) as u64);
                // A partial block is already a dropout; waiting for a fully
                // empty one to say so would hide the interesting case, where
                // a device is keeping up almost but not quite.
                route.diagnostics.set_fault(RouteFault::SourceStarved);
                if frames == 0 {
                    // Nothing to carry: leave the destinations alone so a
                    // starved route contributes silence to a mix rather than
                    // the previous block again.
                    continue;
                }
            }
            let samples = route.format.samples(frames);
            dsp::sanitize(&mut route.input[..samples]);
            let input = &route.input[..samples];
            // The device's own level, before this route touched it. This is
            // the reading an endpoint node shows, and the one Core Audio can
            // only give as a peak.
            route.source_meter.observe(input, *frame_clock);

            let mut queue_depth = 0u64;
            let mut ratio = 1.0;
            let mut drift_ppm = 0.0;
            let mut destination_backed_up = false;
            let mut processor_failed = false;
            let mut effect_us = 0u64;

            for branch in route.branches.iter_mut() {
                // Each branch works on its own copy, which is what keeps an
                // effect inserted into one link out of a sibling fan-out.
                let block = &mut branch.block[..samples];
                block.copy_from_slice(input);
                dsp::apply_gain(block, route.gain);

                let effects_started = Instant::now();
                for id in &branch.processors {
                    if let Some(slot) = processors.get_mut(id) {
                        processor_failed |=
                            !slot.process(block, &mut branch.fallback[..samples], frames);
                    }
                }
                effect_us += effects_started.elapsed().as_micros() as u64;

                dsp::apply_gain(block, branch.gain);

                // Post-effect, at the branch's output: what its destinations
                // are about to receive.
                branch.meter.observe(block, *frame_clock);

                for destination in branch.destinations.iter_mut() {
                    destination_backed_up |= !destination.mix_block(
                        block,
                        route.format,
                        &mut mixes[destination.mix],
                        &route.diagnostics,
                    );
                    queue_depth += destination.staged_frames as u64;
                    ratio = destination.resampler.ratio();
                    drift_ppm = destination.resampler.drift_ppm();
                }
            }

            route.diagnostics.set_queue_depth(queue_depth);
            route.diagnostics.set_conversion(ratio, drift_ppm);
            route.diagnostics.note_frames(frames as u64);
            route
                .diagnostics
                .set_timings(route_started.elapsed().as_micros() as u64, effect_us);
            if processor_failed {
                route.diagnostics.set_fault(RouteFault::ProcessorFailed);
            } else if destination_backed_up {
                route.diagnostics.set_fault(RouteFault::SinkBackedUp);
            } else if frames == block_frames {
                route.diagnostics.clear_fault();
            }
        }

        for mix in mixes.iter_mut() {
            let Some(slot) = sinks.get_mut(&mix.sink) else {
                continue;
            };
            let samples = mix.frames * mix.channels as usize;
            if samples == 0 {
                continue;
            }
            let written = slot.sink.write(&mix.buffer[..samples]);
            let backlog = slot.sink.backlog();
            for &(route, branch, destination) in &mix.contributors {
                let route = &mut routes[route];
                let destination = &mut route.branches[branch].destinations[destination];
                if written.health == StreamHealth::Lost {
                    route.diagnostics.set_fault(RouteFault::DeviceLost);
                    if !report.lost.contains(&route.id) {
                        report.lost.push(route.id);
                    }
                    continue;
                }
                if written.frames < mix.frames {
                    route
                        .diagnostics
                        .note_sink_overrun((mix.frames - written.frames) as u64);
                    route.diagnostics.set_fault(RouteFault::SinkBackedUp);
                }
                // Steer the conversion so the destination's own buffer settles
                // at half full: too empty and it will underrun on the next
                // hiccup, too full and latency grows for no benefit.
                if let Some(backlog) = backlog {
                    destination
                        .resampler
                        .set_drift((backlog.fill() - 0.5) * DRIFT_GAIN * 2.0);
                }
            }
        }

        *frame_clock += block_frames as u64;
        report
    }
}
