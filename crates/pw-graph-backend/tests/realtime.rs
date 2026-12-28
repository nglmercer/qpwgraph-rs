//! Only this integration test binary wraps the system allocator. Count calls
//! on the thread running the audio cycle, excluding the parallel test harness.

use pw_graph_backend::router::{
    engine::BranchSpec, ring_sink, ring_source, AudioFormat, BufferSource, DestinationSpec,
    ProcessorId, RouteId, RouteSpec, RouterConfig, RouterCore, SinkId, SourceId,
};
use pw_graph_effects::{AudioSpec, NoiseGate};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

#[global_allocator]
static ALLOCATOR: CountingSystem = CountingSystem;

struct CountingSystem;

thread_local! {
    // Const initialization and no destructor keep allocator callbacks free
    // of recursive allocations. Count reallocations even if they stay in place.
    static CALLS: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
}

fn record(allocations: usize, frees: usize) {
    let _ = CALLS.try_with(|cell| {
        let (a, f) = cell.get();
        cell.set((a.wrapping_add(allocations), f.wrapping_add(frees)));
    });
}

// SAFETY: All allocation operations forward their original arguments and
// results to System. The thread-local counters cannot allocate or unwind.
unsafe impl GlobalAlloc for CountingSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(1, 0);
        // SAFETY: The caller supplies a valid, nonzero allocation layout.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record(1, 0);
        // SAFETY: The caller supplies a valid, nonzero allocation layout.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record(1, 0);
        // SAFETY: System owns the original block, and the caller guarantees
        // the original layout and a valid new size for its alignment.
        unsafe { System.realloc(ptr, layout, size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        record(0, 1);
        // SAFETY: The caller returns a live System block with its exact layout.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[test]
fn prepared_graph_never_allocates_or_frees_during_process() {
    const BLOCK: usize = 64;
    const INPUT: AudioFormat = AudioFormat::new(44_100, 1);
    const OUTPUT: AudioFormat = AudioFormat::new(48_000, 2);
    const ROUTES: u64 = 8;
    const CYCLES: usize = 2048;

    let mut core = RouterCore::new(RouterConfig {
        block_frames: BLOCK,
        clock_rate: OUTPUT.sample_rate,
    });
    let (source, mut feed) = ring_source(INPUT, BLOCK);
    let (monitor, mut tap) = ring_sink(INPUT, 4 * BLOCK);
    let (sink, mut drain) = ring_sink(OUTPUT, 4 * BLOCK);
    core.add_source(SourceId(0), Box::new(source)).unwrap();
    core.add_sink(SinkId(0), Box::new(monitor)).unwrap();
    core.add_sink(SinkId(1), Box::new(sink)).unwrap();

    let mut routes = vec![RouteSpec::direct(RouteId(0), SourceId(0), SinkId(0))];
    for id in 1..ROUTES {
        let signal = BufferSource::looping(INPUT, vec![0.125; BLOCK]);
        core.add_source(SourceId(id), Box::new(signal)).unwrap();
        routes.push(RouteSpec::direct(RouteId(id), SourceId(id), SinkId(1)));
    }
    // Tap one dry branch while the main mix passes through two real gates.
    routes[1]
        .branches
        .push(BranchSpec::to(vec![DestinationSpec::new(SinkId(0))]));
    for route in &mut routes[1..=2] {
        let processor = ProcessorId(route.id.0);
        let spec = AudioSpec {
            sample_rate: INPUT.sample_rate,
            channels: INPUT.channels,
            max_frames: BLOCK as u32,
        };
        core.add_processor(processor, Box::<NoiseGate>::default(), spec)
            .unwrap();
        route.branches[0].processors.push(processor);
    }
    core.set_routes(&routes).unwrap();

    // Verify instrumentation before measuring, without warming up the router.
    let before = CALLS.get();
    drop(std::hint::black_box(Box::new(42_u64)));
    assert_ne!(CALLS.get().0, before.0);
    assert_ne!(CALLS.get().1, before.1);

    let mut output = [0.0; BLOCK * 8];
    let mut peak = 0.0_f32;
    let (mut low, mut high) = (false, false);
    for cycle in 0..CYCLES {
        if cycle == CYCLES / 2 {
            // One missing source plus a failed shared sink in the same block
            // must fit the entire loss report, including on the first failure.
            feed.mark_lost();
            drain.mark_lost();
        } else if cycle < CYCLES / 2 {
            let frames = if cycle.is_multiple_of(13) {
                BLOCK / 2
            } else {
                BLOCK
            };
            feed.push(&[0.25; BLOCK][..frames]);
        }

        let before = CALLS.get();
        let report = core.process();
        assert_eq!(CALLS.get(), before, "heap traffic during cycle {cycle}");

        if cycle < CYCLES / 2 {
            assert!(report.lost.is_empty());
        } else {
            assert_eq!(report.lost.len(), routes.len());
            assert!(routes.iter().all(|route| report.lost.contains(&route.id)));
        }
        tap.pull(&mut output);
        // Alternate between draining every block and letting the sink fill.
        if cycle % 16 < 8 {
            let read = drain.pull(&mut output);
            peak = output[..read].iter().copied().fold(peak, f32::max);
        }
        let drift = core.metrics(RouteId(2)).unwrap().clock_drift_ppm;
        low |= drift < 0.0;
        high |= drift > 0.0;
    }
    assert!(low && high);
    assert!(peak > 0.8, "expected the seven-source mix, got {peak}");
    assert!(core.metrics(RouteId(0)).unwrap().source_underruns > 0);
    assert!(core.metrics(RouteId(2)).unwrap().sink_overruns > 0);
    assert_eq!(core.frame_clock(), (CYCLES * BLOCK) as u64);
}
