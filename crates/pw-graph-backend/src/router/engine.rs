//! Host scheduling for the portable audio primitives.
//!
//! Each cycle pulls a source once, processes its branches independently and
//! sums their contributions before writing each sink once. Endpoint adapters
//! exchange interleaved PCM through bounded rings. Control changes run between
//! cycles, after validating the complete replacement route table.

mod contracts;
mod cycle;
mod routes;

pub use contracts::*;

use pw_graph_effects::{AudioSpec, EffectProcessor};
use qpw_router::Matrix;
use std::collections::BTreeMap;
use std::sync::Arc;

use super::diagnostics::RouteDiagnostics;
use super::format::AudioFormat;
use super::meter::MeterCell;

struct SourceSlot {
    source: Box<dyn AudioSource>,
    format: AudioFormat,
}

struct SinkSlot {
    sink: Box<dyn AudioSink>,
    format: AudioFormat,
}

struct ProcessorSlot {
    processor: Box<dyn EffectProcessor>,
    spec: AudioSpec,
    /// Bypassed effects keep their configuration and their place in the
    /// chain; §12.1 requires bypass not to destroy either.
    bypassed: bool,
}

/// One live processed path out of a route.
struct Branch {
    processors: Vec<ProcessorId>,
    gain: f32,
    lane: usize,
    /// This branch's own copy of the block, so its effects cannot reach a
    /// sibling branch's audio.
    block: Vec<f32>,
    /// The input to the processor currently being called. It is preallocated
    /// so a processor that mutates its buffer before returning an error or
    /// panicking can still be bypassed transparently for this block.
    fallback: Vec<f32>,
    meter: Arc<MeterCell>,
}

struct Route {
    id: RouteId,
    source: SourceId,
    gain: f32,
    branches: Vec<Branch>,
    format: AudioFormat,
    /// Source-rate, source-geometry audio for this block, shared by every
    /// branch. The source is pulled exactly once however many branches read
    /// it.
    input: Vec<f32>,
    /// The level the source itself produced, before this route's gain and
    /// before any branch's effects.
    ///
    /// A separate reading from the branch meters on purpose. PipeWire meters
    /// a port with the audio that port carries, so the level shown on a
    /// microphone is what the microphone produced — not what something
    /// downstream did to it. This is that reading; the branch meters are what
    /// each destination receives.
    source_meter: Arc<MeterCell>,
    diagnostics: Arc<RouteDiagnostics>,
}

/// Control identities associated with one output in the streaming matrix.
struct Mix {
    sink: SinkId,
    channels: u16,
    contributors: Vec<usize>,
}

/// The installed route table plus its accumulators. Replaced as a unit.
struct RouteTable {
    routes: Vec<Route>,
    mixes: Vec<Mix>,
    matrix: Matrix,
}

impl Default for RouteTable {
    fn default() -> Self {
        Self {
            routes: Vec::new(),
            mixes: Vec::new(),
            matrix: Matrix::new(1).expect("valid empty table"),
        }
    }
}

/// The engine.
///
/// Owns every source, sink, and effect, and the current route table. Single
/// threaded: see the module docs for why that is the whole design rather than
/// a limitation.
#[derive(Default)]
pub struct RouterCore {
    config: RouterConfig,
    sources: BTreeMap<SourceId, SourceSlot>,
    sinks: BTreeMap<SinkId, SinkSlot>,
    processors: BTreeMap<ProcessorId, ProcessorSlot>,
    table: RouteTable,
    report: ProcessReport,
    pending: BTreeMap<RouteId, bool>,
    pub(super) timing: qpw_runtime::Timing,
    /// One meter per branch: a route with an effect on one path and none on
    /// another has two different levels to report.
    meters: BTreeMap<(RouteId, usize), Arc<MeterCell>>,
    /// Per-route source levels: the audio each source produced, before the
    /// route touched it.
    source_meters: BTreeMap<RouteId, Arc<MeterCell>>,
    diagnostics: BTreeMap<RouteId, Arc<RouteDiagnostics>>,
    frame_clock: u64,
}

impl std::fmt::Debug for RouterCore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RouterCore")
            .field("block_frames", &self.config.block_frames)
            .field("sources", &self.sources.len())
            .field("sinks", &self.sinks.len())
            .field("processors", &self.processors.len())
            .field("routes", &self.table.routes.len())
            .field("frame_clock", &self.frame_clock)
            .finish()
    }
}

impl RouterCore {
    pub fn new(config: RouterConfig) -> Self {
        Self {
            config,
            ..Self::default()
        }
    }

    pub(super) fn take_losses(&mut self) -> Vec<RouteId> {
        let mut ids = Vec::new();
        for (&id, pending) in &mut self.pending {
            if std::mem::take(pending) {
                ids.push(id);
            }
        }
        ids
    }

    pub(super) fn retry_losses(&mut self, ids: Vec<RouteId>) {
        for id in ids {
            self.pending.insert(id, true);
        }
    }

    /// Timing of the most recent paced block. Empty for a manually stepped core.
    pub fn timing_snapshot(&self) -> qpw_runtime::Timing {
        self.timing
    }

    pub fn config(&self) -> RouterConfig {
        self.config
    }

    /// Frames of audio the router has processed. Meter ages are measured
    /// against this rather than wall time, which is what makes them
    /// reproducible in tests.
    pub fn frame_clock(&self) -> u64 {
        self.frame_clock
    }

    /// Register a source. The route table is unchanged until
    /// [`RouterCore::set_routes`] refers to it.
    pub fn add_source(
        &mut self,
        id: SourceId,
        source: Box<dyn AudioSource>,
    ) -> Result<(), RouterError> {
        if self.sources.contains_key(&id) {
            return Err(RouterError::DuplicateSource(id));
        }
        let format = source.format();
        validate_format(format)?;
        self.sources.insert(id, SourceSlot { source, format });
        Ok(())
    }

    /// Register a destination.
    pub fn add_sink(&mut self, id: SinkId, sink: Box<dyn AudioSink>) -> Result<(), RouterError> {
        if self.sinks.contains_key(&id) {
            return Err(RouterError::DuplicateSink(id));
        }
        let format = sink.format();
        validate_format(format)?;
        self.sinks.insert(id, SinkSlot { sink, format });
        Ok(())
    }

    /// Replace a stopped capture endpoint without rebuilding any other ring.
    /// A different geometry needs a new route table and an explicit reconnect.
    pub fn replace_source(
        &mut self,
        id: SourceId,
        source: Box<dyn AudioSource>,
    ) -> Result<(), RouterError> {
        let slot = self
            .sources
            .get_mut(&id)
            .ok_or(RouterError::UnknownSource(id))?;
        if slot.format != source.format() {
            return Err(RouterError::ChangedFormat);
        }
        slot.source = source;
        if let Some(id) = self
            .table
            .routes
            .iter()
            .find(|r| r.source == id)
            .map(|r| r.id)
        {
            self.reset_route(id)?;
        }
        Ok(())
    }

    /// Reconnect a stopped playback stream, preserving route identities.
    pub fn replace_sink(
        &mut self,
        id: SinkId,
        sink: Box<dyn AudioSink>,
    ) -> Result<(), RouterError> {
        let slot = self
            .sinks
            .get_mut(&id)
            .ok_or(RouterError::UnknownSink(id))?;
        if slot.format != sink.format() {
            return Err(RouterError::ChangedFormat);
        }
        slot.sink = sink;
        if let Some(mix) = self.table.mixes.iter().find(|m| m.sink == id) {
            let routes: Vec<_> = mix
                .contributors
                .iter()
                .map(|&i| self.table.routes[i].id)
                .collect();
            for route in routes {
                self.reset_route(route)?;
            }
        }
        Ok(())
    }

    /// Prepare and register an effect for the given stream geometry.
    pub fn add_processor(
        &mut self,
        id: ProcessorId,
        processor: Box<dyn EffectProcessor>,
        spec: AudioSpec,
    ) -> Result<(), RouterError> {
        self.register_processor(id, processor, spec, true)
    }

    /// Register a processor whose expensive preparation has already completed
    /// on a loader thread. The router thread only takes ownership of the
    /// prepared instance and validates its geometry; it never loads models or
    /// initializes plugin runtimes here.
    pub fn add_prepared_processor(
        &mut self,
        id: ProcessorId,
        processor: Box<dyn EffectProcessor>,
        spec: AudioSpec,
    ) -> Result<(), RouterError> {
        self.register_processor(id, processor, spec, false)
    }

    fn register_processor(
        &mut self,
        id: ProcessorId,
        mut processor: Box<dyn EffectProcessor>,
        spec: AudioSpec,
        prepare: bool,
    ) -> Result<(), RouterError> {
        if self.processors.contains_key(&id) {
            return Err(RouterError::DuplicateProcessor(id));
        }
        spec.validate()?;
        if prepare {
            processor.prepare(spec)?;
        }
        self.processors.insert(
            id,
            ProcessorSlot {
                processor,
                spec,
                bypassed: false,
            },
        );
        Ok(())
    }

    /// Control-thread diagnostics handle; audio callbacks only update atomics.
    pub fn fastenhancer_diagnostics(
        &self,
        id: ProcessorId,
    ) -> Option<Arc<pw_graph_effects::FastEnhancerDiagnostics>> {
        self.processors
            .get(&id)
            .and_then(|slot| slot.processor.fastenhancer_diagnostics())
    }

    /// Remove a source, handing it back so it is dropped on the caller's
    /// thread rather than the router's.
    pub fn remove_source(&mut self, id: SourceId) -> Result<Box<dyn AudioSource>, RouterError> {
        if let Some(route) = self.table.routes.iter().find(|route| route.source == id) {
            return Err(RouterError::StillRouted(route.id));
        }
        self.sources
            .remove(&id)
            .map(|slot| slot.source)
            .ok_or(RouterError::UnknownSource(id))
    }

    /// Remove a destination, handing it back for disposal.
    pub fn remove_sink(&mut self, id: SinkId) -> Result<Box<dyn AudioSink>, RouterError> {
        if let Some(mix) = self.table.mixes.iter().find(|mix| mix.sink == id) {
            let route = mix.contributors[0];
            return Err(RouterError::StillRouted(self.table.routes[route].id));
        }
        self.sinks
            .remove(&id)
            .map(|slot| slot.sink)
            .ok_or(RouterError::UnknownSink(id))
    }

    /// Remove an effect, handing it back for disposal.
    pub fn remove_processor(
        &mut self,
        id: ProcessorId,
    ) -> Result<Box<dyn EffectProcessor>, RouterError> {
        if let Some(route) = self.table.routes.iter().find(|route| {
            route
                .branches
                .iter()
                .any(|branch| branch.processors.contains(&id))
        }) {
            return Err(RouterError::StillRouted(route.id));
        }
        self.processors
            .remove(&id)
            .map(|slot| slot.processor)
            .ok_or(RouterError::UnknownProcessor(id))
    }

    /// Change one of an effect's parameters. Takes effect on the next block.
    pub fn set_processor_parameter(
        &mut self,
        id: ProcessorId,
        parameter: &str,
        value: f32,
    ) -> Result<(), RouterError> {
        let slot = self
            .processors
            .get_mut(&id)
            .ok_or(RouterError::UnknownProcessor(id))?;
        slot.processor.set_parameter(parameter, value)?;
        Ok(())
    }

    /// Bypass or re-enable an effect without disturbing its configuration or
    /// its position in the chain.
    pub fn set_processor_bypassed(
        &mut self,
        id: ProcessorId,
        bypassed: bool,
    ) -> Result<(), RouterError> {
        let slot = self
            .processors
            .get_mut(&id)
            .ok_or(RouterError::UnknownProcessor(id))?;
        if slot.bypassed != bypassed {
            slot.bypassed = bypassed;
            // Coming out of bypass with a tail from before the gap would play
            // audio that never went in.
            if !slot.processor.set_host_bypass(bypassed) {
                slot.processor.reset();
            }
        }
        Ok(())
    }

    pub fn is_processor_bypassed(&self, id: ProcessorId) -> Option<bool> {
        self.processors.get(&id).map(|slot| slot.bypassed)
    }

    /// Reset every device and conversion on a route after a discontinuity.
    ///
    /// Counted, so a route that keeps needing this is visible rather than
    /// merely quiet.
    pub fn reset_route(&mut self, id: RouteId) -> Result<(), RouterError> {
        let Some(route) = self.table.routes.iter_mut().find(|route| route.id == id) else {
            return Err(RouterError::UnknownRoute(id));
        };
        if let Some(slot) = self.sources.get_mut(&route.source) {
            slot.source.reset();
        }
        for branch in route.branches.iter_mut() {
            self.table.matrix.reset(branch.lane)?;
            for output in self.table.matrix.targets(branch.lane) {
                if let Some(slot) = self.sinks.get_mut(&self.table.mixes[output].sink) {
                    slot.sink.reset();
                }
            }
            for id in &branch.processors {
                if let Some(slot) = self.processors.get_mut(id) {
                    slot.processor.reset();
                }
            }
        }
        route.diagnostics.note_discontinuity();
        route.diagnostics.note_restart();
        Ok(())
    }
}

fn validate_format(format: AudioFormat) -> Result<(), RouterError> {
    if format.is_valid() {
        Ok(())
    } else {
        Err(RouterError::InvalidFormat {
            sample_rate: format.sample_rate,
            channels: format.channels,
        })
    }
}
