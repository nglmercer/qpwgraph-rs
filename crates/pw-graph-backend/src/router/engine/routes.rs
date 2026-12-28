//! Validate a complete route table, then allocate its conversion and mix buffers.

use super::{
    Branch, ChannelMap, Destination, Mix, Route, RouteId, RouteSpec, RouteTable, RouterCore,
    RouterError, SinkId, VariableResampler,
};
use crate::router::{MeterReading, RouteMetrics};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

impl RouterCore {
    // Validate first so even a failure on the final link cannot publish
    // meters or counters for any route that never went live.
    fn validate_routes(&self, specs: &[RouteSpec]) -> Result<(), RouterError> {
        let mut seen_routes = BTreeSet::new();
        let mut claimed_sources = BTreeSet::new();
        let mut claimed_processors = BTreeSet::new();
        for spec in specs {
            if !seen_routes.insert(spec.id) {
                return Err(RouterError::DuplicateRoute(spec.id));
            }
            if !claimed_sources.insert(spec.source) {
                return Err(RouterError::SourceInUse(spec.source));
            }
            let source_format = self
                .sources
                .get(&spec.source)
                .ok_or(RouterError::UnknownSource(spec.source))?
                .format;
            if spec.branches.is_empty() {
                return Err(RouterError::RouteWithoutDestination(spec.id));
            }
            // A sink may be fed by several routes -- that is a mix -- but not
            // twice by one source, which would simply double it.
            let mut seen_sinks = BTreeSet::new();

            for branch in &spec.branches {
                if branch.destinations.is_empty() {
                    return Err(RouterError::RouteWithoutDestination(spec.id));
                }

                let mut seen_processors = BTreeSet::new();
                for &processor in &branch.processors {
                    let slot = self
                        .processors
                        .get(&processor)
                        .ok_or(RouterError::UnknownProcessor(processor))?;
                    if !seen_processors.insert(processor) {
                        return Err(RouterError::DuplicateProcessorUse(processor));
                    }
                    if !claimed_processors.insert(processor) {
                        return Err(RouterError::ProcessorInUse(processor));
                    }
                    if slot.spec.sample_rate != source_format.sample_rate
                        || slot.spec.channels != source_format.channels
                    {
                        return Err(RouterError::ProcessorFormatMismatch {
                            processor,
                            prepared_rate: slot.spec.sample_rate,
                            prepared_channels: slot.spec.channels,
                            route_rate: source_format.sample_rate,
                            route_channels: source_format.channels,
                        });
                    }
                    if (slot.spec.max_frames as usize) < self.config.block_frames {
                        return Err(RouterError::ProcessorBlockTooSmall {
                            processor,
                            prepared_frames: slot.spec.max_frames,
                            block_frames: self.config.block_frames as u32,
                        });
                    }
                }

                for destination in &branch.destinations {
                    if !self.sinks.contains_key(&destination.sink) {
                        return Err(RouterError::UnknownSink(destination.sink));
                    }
                    if !seen_sinks.insert(destination.sink) {
                        return Err(RouterError::DuplicateDestination(destination.sink));
                    }
                }
            }
        }
        Ok(())
    }

    /// Replace the whole route table, atomically.
    ///
    /// Every route is validated and every buffer allocated before the live
    /// table is touched, so a rejected table leaves the previous one running
    /// untouched. That is the rollback guarantee the shared command layer
    /// depends on for reroute.
    pub fn set_routes(&mut self, specs: &[RouteSpec]) -> Result<(), RouterError> {
        self.validate_routes(specs)?;
        // Mix accumulators are keyed by sink and shared by every route that
        // feeds it, which is what makes several sources into one destination
        // a mix instead of a race.
        let mut mix_index: BTreeMap<SinkId, usize> = BTreeMap::new();
        let mut mixes: Vec<Mix> = Vec::new();
        let mut routes = Vec::with_capacity(specs.len());

        for spec in specs {
            let source_format = self.sources[&spec.source].format;
            let block_samples = source_format.samples(self.config.block_frames);
            let mut branches = Vec::with_capacity(spec.branches.len());
            for (index, branch) in spec.branches.iter().enumerate() {
                let mut destinations = Vec::with_capacity(branch.destinations.len());
                for destination in &branch.destinations {
                    let sink_format = self.sinks[&destination.sink].format;
                    let max_out_frames =
                        source_format.resampled_capacity(sink_format, self.config.block_frames);
                    let mix = *mix_index.entry(destination.sink).or_insert_with(|| {
                        mixes.push(Mix {
                            sink: destination.sink,
                            buffer: Vec::new(),
                            frames: 0,
                            channels: sink_format.channels,
                            contributors: Vec::new(),
                        });
                        mixes.len() - 1
                    });
                    // The accumulator has to hold the loudest demand of any
                    // route feeding it, not just this one.
                    let wanted = sink_format.samples(max_out_frames);
                    if mixes[mix].buffer.len() < wanted {
                        mixes[mix].buffer.resize(wanted, 0.0);
                    }
                    mixes[mix]
                        .contributors
                        .push((routes.len(), index, destinations.len()));
                    destinations.push(Destination {
                        mix,
                        gain: destination.gain,
                        map: ChannelMap::between(source_format.channels, sink_format.channels),
                        // Keep unused interpolation input ahead of the next block.
                        staging: vec![0.0; sink_format.samples(self.config.block_frames * 2)],
                        staged_frames: 0,
                        converted: vec![0.0; wanted],
                        resampler: VariableResampler::new(
                            source_format.sample_rate,
                            sink_format.sample_rate,
                            sink_format.channels,
                        ),
                    });
                }

                // Meters survive a route table replacement, so a reroute does
                // not blank the UI's level bars.
                let meter = Arc::clone(self.meters.entry((spec.id, index)).or_default());
                branches.push(Branch {
                    processors: branch.processors.clone(),
                    gain: branch.gain,
                    destinations,
                    block: vec![0.0; block_samples],
                    fallback: if branch.processors.is_empty() {
                        Vec::new()
                    } else {
                        vec![0.0; block_samples]
                    },
                    meter,
                });
            }

            // Counters survive too: the dropout history was about to explain
            // why the user rerouted.
            let diagnostics = Arc::clone(self.diagnostics.entry(spec.id).or_default());
            let source_meter = Arc::clone(self.source_meters.entry(spec.id).or_default());

            routes.push(Route {
                id: spec.id,
                source: spec.source,
                gain: spec.gain,
                branches,
                format: source_format,
                input: vec![0.0; block_samples],
                source_meter,
                diagnostics,
            });
        }

        self.table = RouteTable { routes, mixes };
        // Meters for branches that no longer exist would otherwise keep
        // reporting the last level they saw.
        let live_branches = self.live_branches();
        for (key, meter) in &self.meters {
            if !live_branches.contains(key) {
                meter.clear();
            }
        }
        let live: BTreeSet<RouteId> = self.table.routes.iter().map(|route| route.id).collect();
        for (id, meter) in &self.source_meters {
            if !live.contains(id) {
                meter.clear();
            }
        }
        Ok(())
    }

    fn live_branches(&self) -> BTreeSet<(RouteId, usize)> {
        self.table
            .routes
            .iter()
            .flat_map(|route| (0..route.branches.len()).map(move |branch| (route.id, branch)))
            .collect()
    }

    /// Ids of the routes currently installed, in table order.
    pub fn route_ids(&self) -> Vec<RouteId> {
        self.table.routes.iter().map(|route| route.id).collect()
    }

    /// The current level at a route's output, or `None` if that route has
    /// never existed.
    ///
    /// A route with several branches reports its first; the others are
    /// reachable through [`RouterCore::branch_meter`]. Most routes have
    /// exactly one, so this is the level after that branch's effects — the
    /// post-effect reading the parity contract asks for.
    pub fn meter(&self, route: RouteId) -> Option<MeterReading> {
        self.branch_meter(route, 0)
    }

    /// The level the route's source produced, before the route touched it.
    ///
    /// This is the reading that belongs on the device's own node: what the
    /// microphone captured, not what an effect downstream made of it. Peak
    /// *and* RMS, which is the whole point — Core Audio's endpoint meter has
    /// no RMS to give.
    pub fn source_meter(&self, route: RouteId) -> Option<MeterReading> {
        self.source_meters
            .get(&route)
            .map(|meter| meter.read(self.frame_clock, self.config.clock_rate))
    }

    /// The level leaving one branch of a route, after its effects.
    pub fn branch_meter(&self, route: RouteId, branch: usize) -> Option<MeterReading> {
        self.meters
            .get(&(route, branch))
            .map(|meter| meter.read(self.frame_clock, self.config.clock_rate))
    }

    /// A route's counters.
    pub fn metrics(&self, route: RouteId) -> Option<RouteMetrics> {
        self.diagnostics
            .get(&route)
            .map(|diagnostics| diagnostics.snapshot())
    }

    /// Forget meters and counters for routes that are no longer installed.
    ///
    /// Kept separate from [`RouterCore::set_routes`] so that a reroute --
    /// remove then re-add within one transaction -- does not lose the history
    /// that explains what went wrong.
    pub fn forget_retired_routes(&mut self) {
        let live_branches = self.live_branches();
        let live: BTreeSet<RouteId> = self.table.routes.iter().map(|route| route.id).collect();
        self.meters.retain(|key, _| live_branches.contains(key));
        self.source_meters.retain(|id, _| live.contains(id));
        self.diagnostics.retain(|id, _| live.contains(id));
    }
}
