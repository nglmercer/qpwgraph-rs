//! One audio block. Buffers and sink feedback paths are prepared in routes.

use super::{ProcessReport, RouteTable, RouterCore, StreamHealth};
use crate::router::RouteFault;
use qpw_audio::dsp;
use std::time::Instant;

impl RouterCore {
    /// Report storage belongs to the installed graph, even during simultaneous
    /// device failures. Clone the report on the control side if it must escape.
    pub fn process(&mut self) -> &ProcessReport {
        let block_frames = self.config.block_frames;
        let RouterCore {
            sources,
            sinks,
            processors,
            table,
            frame_clock,
            report,
            pending,
            ..
        } = self;
        report.frames = block_frames;
        report.lost.clear();
        let RouteTable {
            routes,
            mixes,
            matrix,
        } = table;
        matrix.begin();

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
                        processor_failed |= !qpw_effects::process_guarded(
                            slot.processor.as_mut(),
                            slot.bypassed,
                            block,
                            &mut branch.fallback,
                            frames as u32,
                        );
                    }
                }
                effect_us += effects_started.elapsed().as_micros() as u64;

                dsp::apply_gain(block, branch.gain);

                // Post-effect, at the branch's output: what its destinations
                // are about to receive.
                branch.meter.observe(block, *frame_clock);

                let stats = matrix
                    .send(branch.lane, block)
                    .expect("validated branch geometry");
                if stats.input_drops != 0 {
                    route
                        .diagnostics
                        .note_source_overrun(stats.input_drops as u64);
                }
                if stats.output_drops != 0 {
                    route
                        .diagnostics
                        .note_sink_overrun(stats.output_drops as u64);
                    destination_backed_up = true;
                }
                queue_depth += stats.queued_frames as u64;
                if stats.drift_ppm.abs() >= f64::abs(drift_ppm) {
                    ratio = stats.ratio;
                    drift_ppm = stats.drift_ppm;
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

        for (output, mix) in mixes.iter().enumerate() {
            let Some(slot) = sinks.get_mut(&mix.sink) else {
                continue;
            };
            let pcm = matrix.output(output).expect("validated matrix output");
            if pcm.is_empty() {
                continue;
            }
            let frames = pcm.len() / usize::from(mix.channels);
            let written = slot.sink.write(pcm);
            if let Some(backlog) = slot.sink.backlog() {
                matrix
                    .set_fill(output, backlog.fill())
                    .expect("validated matrix output");
            }
            for &index in &mix.contributors {
                let route = &routes[index];
                if written.health == StreamHealth::Lost {
                    route.diagnostics.set_fault(RouteFault::DeviceLost);
                    if !report.lost.contains(&route.id) {
                        report.lost.push(route.id);
                    }
                    continue;
                }
                if written.frames < frames {
                    route
                        .diagnostics
                        .note_sink_overrun((frames - written.frames) as u64);
                    route.diagnostics.set_fault(RouteFault::SinkBackedUp);
                }
            }
        }

        for id in &report.lost {
            *pending.get_mut(id).expect("registered loss flag") = true;
        }
        *frame_clock += block_frames as u64;
        report
    }
}
