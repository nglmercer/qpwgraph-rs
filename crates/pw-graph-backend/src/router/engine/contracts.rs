//! Public endpoint contracts, route descriptions and control errors.

use super::AudioFormat;
use pw_graph_effects::EffectError;

/// Identifies a source registered with the router.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SourceId(pub u64);

/// Identifies a sink registered with the router.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SinkId(pub u64);

/// Identifies an effect instance registered with the router.
///
/// Stable across route changes, which is what §12.1 means by "persistent
/// instance identity": moving an effect between links must not reset its
/// parameters.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ProcessorId(pub u64);

/// Identifies a route. Maps to one qpwgraph link, or to the one link a chain
/// of effects was inserted into.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct RouteId(pub u64);

/// How healthy a device is, as its adapter sees it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum StreamHealth {
    /// Audio is flowing.
    #[default]
    Ok,
    /// Nothing available this block, but the device is fine. A capture ring
    /// that has not filled yet is here, not in `Lost`.
    Starved,
    /// The device is gone: unplugged, disabled, or invalidated. The route
    /// stops rather than spinning on a dead handle.
    Lost,
}

/// The result of pulling from a source.
#[derive(Clone, Copy, Debug, Default)]
pub struct SourceRead {
    pub frames: usize,
    pub health: StreamHealth,
}

impl SourceRead {
    pub fn ok(frames: usize) -> Self {
        Self {
            frames,
            health: StreamHealth::Ok,
        }
    }

    pub fn lost() -> Self {
        Self {
            frames: 0,
            health: StreamHealth::Lost,
        }
    }
}

/// The result of pushing to a sink.
#[derive(Clone, Copy, Debug, Default)]
pub struct SinkWrite {
    pub frames: usize,
    pub health: StreamHealth,
}

impl SinkWrite {
    pub fn ok(frames: usize) -> Self {
        Self {
            frames,
            health: StreamHealth::Ok,
        }
    }

    pub fn lost() -> Self {
        Self {
            frames: 0,
            health: StreamHealth::Lost,
        }
    }
}

/// How full a device's own buffer is running.
///
/// Reported so the router can steer its resampler against clock drift. Two
/// endpoints nominally at 48 kHz drift apart over minutes; without this the
/// buffer between them slowly fills or empties until it breaks.
#[derive(Clone, Copy, Debug)]
pub struct Backlog {
    pub frames: usize,
    pub capacity: usize,
}

impl Backlog {
    /// Fill level as 0..=1.
    pub(super) fn fill(self) -> f64 {
        if self.capacity == 0 {
            0.5
        } else {
            (self.frames as f64 / self.capacity as f64).clamp(0.0, 1.0)
        }
    }
}

/// Anything the router can pull interleaved `f32` from.
pub trait AudioSource: Send {
    /// The geometry of the audio this source produces. The router builds its
    /// buffers from this, so it must not change without a restart.
    fn format(&self) -> AudioFormat;

    /// Fill as much of `dst` as is available right now.
    ///
    /// Must not block: a source with nothing to give returns
    /// [`StreamHealth::Starved`] and zero frames rather than waiting.
    fn read(&mut self, dst: &mut [f32]) -> SourceRead;

    /// Drop anything buffered. Called after a discontinuity, where replaying
    /// pre-gap audio would place the stream's past at the wrong time.
    fn reset(&mut self) {}
}

/// Anything the router can push interleaved `f32` to.
pub trait AudioSink: Send {
    fn format(&self) -> AudioFormat;

    /// Accept as much of `src` as fits right now.
    ///
    /// Must not block. A short write is an overrun, counted by the router.
    fn write(&mut self, src: &[f32]) -> SinkWrite;

    /// How full this sink's own buffer is, if it can say. `None` disables
    /// drift correction for routes feeding it.
    fn backlog(&self) -> Option<Backlog> {
        None
    }

    fn reset(&mut self) {}
}

/// Something the router cannot do, explained rather than silently ignored.
///
/// §21.1 of the parity roadmap: never fake success. Every one of these is
/// returned before anything is mutated.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum RouterError {
    #[error("a reconnected endpoint changed format")]
    ChangedFormat,
    #[error("invalid audio matrix: {0}")]
    Matrix(#[from] qpw_audio::AudioError),
    #[error("no audio source is registered as {0:?}")]
    UnknownSource(SourceId),
    #[error("no audio destination is registered as {0:?}")]
    UnknownSink(SinkId),
    #[error("no effect is registered as {0:?}")]
    UnknownProcessor(ProcessorId),
    #[error("an audio source is already registered as {0:?}")]
    DuplicateSource(SourceId),
    #[error("an audio destination is already registered as {0:?}")]
    DuplicateSink(SinkId),
    #[error("an effect is already registered as {0:?}")]
    DuplicateProcessor(ProcessorId),
    #[error("two routes claim the identity {0:?}")]
    DuplicateRoute(RouteId),
    #[error("{0:?} already feeds another route")]
    SourceInUse(SourceId),
    #[error("{0:?} is used twice by the same route")]
    DuplicateDestination(SinkId),
    #[error("{0:?} carries no destination")]
    RouteWithoutDestination(RouteId),
    #[error("{0:?} is still used by a route")]
    StillRouted(RouteId),
    #[error("no route is installed as {0:?}")]
    UnknownRoute(RouteId),
    #[error("sample rate {sample_rate} with {channels} channels is not a usable audio format")]
    InvalidFormat { sample_rate: u32, channels: u16 },
    #[error(
        "{processor:?} was prepared for {prepared_rate} Hz / {prepared_channels} ch but the route \
         runs at {route_rate} Hz / {route_channels} ch"
    )]
    ProcessorFormatMismatch {
        processor: ProcessorId,
        prepared_rate: u32,
        prepared_channels: u16,
        route_rate: u32,
        route_channels: u16,
    },
    #[error(
        "{processor:?} was prepared for at most {prepared_frames} frames but the router uses \
         blocks of {block_frames}"
    )]
    ProcessorBlockTooSmall {
        processor: ProcessorId,
        prepared_frames: u32,
        block_frames: u32,
    },
    #[error("{0:?} is used twice by the same route")]
    DuplicateProcessorUse(ProcessorId),
    #[error("{0:?} is already used by another route")]
    ProcessorInUse(ProcessorId),
    #[error("effect setup failed: {0}")]
    Effect(#[from] EffectError),
}

/// One destination of a route, as the caller describes it.
#[derive(Clone, Copy, Debug)]
pub struct DestinationSpec {
    pub sink: SinkId,
    /// Linear gain applied to this destination only.
    pub gain: f32,
}

impl DestinationSpec {
    pub fn new(sink: SinkId) -> Self {
        Self { sink, gain: 1.0 }
    }
}

/// One processed path out of a route, as the caller describes it.
///
/// A branch is what makes "insert an effect into *this* link" mean what it
/// says. A source feeding both a plain destination and an effect-processed
/// one has two branches: the source is still pulled once per block, but each
/// branch gets its own copy of the audio and its own chain, so the effect
/// cannot leak into the sibling path.
#[derive(Clone, Debug)]
pub struct BranchSpec {
    /// Effects in order. Each may appear on exactly one branch, of one route.
    pub processors: Vec<ProcessorId>,
    /// Linear gain applied after this branch's effects.
    pub gain: f32,
    pub destinations: Vec<DestinationSpec>,
}

impl BranchSpec {
    pub fn to(destinations: Vec<DestinationSpec>) -> Self {
        Self {
            processors: Vec::new(),
            gain: 1.0,
            destinations,
        }
    }
}

/// A route, as the caller describes it.
///
/// The graph layer builds these from qpwgraph links; the router does not know
/// what a node is.
#[derive(Clone, Debug)]
pub struct RouteSpec {
    pub id: RouteId,
    pub source: SourceId,
    /// Linear gain applied to everything this source feeds, before any branch.
    ///
    /// Not clamped to 1.0. This is where Windows gets the >100% boost §13
    /// calls for: the endpoint's own volume control still tops out at unity,
    /// and software gain in a route qpwgraph owns is a separate, honest
    /// capability rather than a lie about the hardware.
    pub gain: f32,
    pub branches: Vec<BranchSpec>,
}

impl RouteSpec {
    /// The common case: one source, one destination, unity gain, no effects.
    pub fn direct(id: RouteId, source: SourceId, sink: SinkId) -> Self {
        Self {
            id,
            source,
            gain: 1.0,
            branches: vec![BranchSpec::to(vec![DestinationSpec::new(sink)])],
        }
    }

    /// Every destination this route reaches, across all its branches.
    pub fn destinations(&self) -> impl Iterator<Item = &DestinationSpec> {
        self.branches
            .iter()
            .flat_map(|branch| branch.destinations.iter())
    }
}

/// What one [`super::RouterCore::process`] call did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProcessReport {
    /// Frames of the router's clock this call advanced.
    pub frames: usize,
    /// Routes whose source or destination reported that its device is gone.
    /// The control layer reconciles these; the router does not reopen devices.
    pub lost: Vec<RouteId>,
}

/// How the router is configured. Fixed for the router's lifetime, because
/// every buffer is sized from it.
#[derive(Clone, Copy, Debug)]
pub struct RouterConfig {
    /// Frames each route pulls per cycle, at the source's own rate.
    pub block_frames: usize,
    /// Rate the router's frame clock runs at, used for meter ages. Not a
    /// resampling target; routes keep their own rates.
    pub clock_rate: u32,
}

impl Default for RouterConfig {
    fn default() -> Self {
        Self {
            // 480 frames is 10 ms at 48 kHz, comfortably inside a WASAPI
            // shared-mode period and coarse enough that per-block overhead
            // stays negligible.
            block_frames: 480,
            clock_rate: 48_000,
        }
    }
}
