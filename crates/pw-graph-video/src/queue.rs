//! Bounded realtime queues.
//!
//! The PipeWire data thread must never block, allocate unboundedly, or wait
//! on a worker. [`VideoQueue`] is the only handoff between the callback and
//! the processing thread: fixed capacity, overwrite-oldest on overflow, and
//! `try_lock` ingestion so a contended lock drops a frame instead of stalling
//! the graph.

use crate::frame::VideoFrame;

/// Transfer ownership across the callback/worker boundary without copying pixels.
pub type VideoQueue = qpw_video::FrameChannel<VideoFrame>;

/// Shared slot for the latest graph frame, including timestamps and sequence.
pub type LatestFrame = qpw_video::Latest<VideoFrame>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{VideoPixelFormat, VideoSpec, MAX_QUEUE_DEPTH};

    fn frame_64() -> VideoFrame {
        let spec = VideoSpec::new(64, 64, 30, 1, VideoPixelFormat::Rgbx).unwrap();
        VideoFrame::allocate(spec).unwrap()
    }

    #[test]
    fn full_queue_drops_oldest_and_keeps_newest() {
        let queue = VideoQueue::new(2);
        let mut a = frame_64();
        a.set_sequence(1);
        let mut b = frame_64();
        b.set_sequence(2);
        let mut c = frame_64();
        c.set_sequence(3);
        assert_eq!(queue.push_overwrite(a), 0);
        assert_eq!(queue.push_overwrite(b), 0);
        assert_eq!(queue.push_overwrite(c), 1);
        assert_eq!(queue.len(), 2);
        assert_eq!(queue.dropped(), 1);
        assert_eq!(queue.pop().unwrap().sequence(), 2);
        assert_eq!(queue.pop().unwrap().sequence(), 3);
        assert!(queue.pop().is_none());
    }

    #[test]
    fn pop_latest_discards_stale_frames() {
        let queue = VideoQueue::new(4);
        for sequence in 1..=4 {
            let mut frame = frame_64();
            frame.set_sequence(sequence);
            queue.push_overwrite(frame);
        }
        let latest = queue.pop_latest().unwrap();
        assert_eq!(latest.sequence(), 4);
        // Three stale frames were skipped and must be visible as drops.
        assert_eq!(queue.dropped(), 3);
        assert!(queue.pop().is_none());
    }

    #[test]
    fn capacity_is_clamped_to_bounds() {
        assert_eq!(VideoQueue::new(0).capacity(), 1);
        assert_eq!(VideoQueue::new(100).capacity(), MAX_QUEUE_DEPTH);
    }

    #[test]
    fn latest_frame_slot_keeps_newest() {
        let slot = LatestFrame::new();
        assert!(slot.latest().is_none());
        let mut a = frame_64();
        a.set_sequence(1);
        slot.publish(a);
        let mut b = frame_64();
        b.set_sequence(2);
        slot.publish(b);
        assert_eq!(slot.latest().unwrap().sequence(), 2);
        assert_eq!(slot.updates(), 2);
    }
}
