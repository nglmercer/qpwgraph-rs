//! A fixed-capacity device handoff in samples. The router counts rejected
//! samples as drops and supplies its own underflow policy. Windows loopback
//! can lend the shared read cursor to one active route at a time.

pub use qpw_audio::{
    sample_ring as ring, SampleReader as RingConsumer, SampleWriter as RingProducer,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_ring_is_empty_and_offers_its_full_capacity() {
        let (producer, consumer) = ring(8);
        assert_eq!(consumer.available(), 0);
        assert_eq!(producer.space(), 8);
    }

    #[test]
    fn samples_come_back_out_in_the_order_they_went_in() {
        let (mut producer, mut consumer) = ring(8);
        assert_eq!(producer.write(&[1.0, 2.0, 3.0]), 3);
        let mut out = [0.0; 3];
        assert_eq!(consumer.read(&mut out), 3);
        assert_eq!(out, [1.0, 2.0, 3.0]);
    }

    #[test]
    fn writing_past_capacity_drops_the_tail_rather_than_blocking() {
        let (mut producer, mut consumer) = ring(4);
        // Six samples into a four-sample ring: the device thread must return
        // immediately, having placed what fit.
        assert_eq!(producer.write(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]), 4);
        let mut out = [0.0; 6];
        assert_eq!(consumer.read(&mut out), 4);
        assert_eq!(out[..4], [1.0, 2.0, 3.0, 4.0]);
    }

    #[test]
    fn reading_an_empty_ring_reports_a_short_read_instead_of_inventing_samples() {
        let (mut producer, mut consumer) = ring(8);
        producer.write(&[1.0, 2.0]);
        let mut out = [9.0; 4];
        assert_eq!(consumer.read(&mut out), 2);
        // The untouched tail still holds the caller's own bytes, so the
        // caller -- not the ring -- decides what silence means.
        assert_eq!(out, [1.0, 2.0, 9.0, 9.0]);
    }

    #[test]
    fn the_ring_wraps_without_losing_or_reordering_samples() {
        let (mut producer, mut consumer) = ring(4);
        let mut out = [0.0; 3];
        // Three passes of three samples through a four-sample ring forces the
        // write index to wrap twice at a different offset each time.
        for pass in 0..3u32 {
            let base = pass as f32 * 3.0;
            assert_eq!(producer.write(&[base + 1.0, base + 2.0, base + 3.0]), 3);
            assert_eq!(consumer.read(&mut out), 3);
            assert_eq!(out, [base + 1.0, base + 2.0, base + 3.0]);
        }
    }

    #[test]
    fn clearing_drops_buffered_audio_so_a_reset_device_does_not_replay_its_past() {
        let (mut producer, mut consumer) = ring(8);
        producer.write(&[1.0, 2.0, 3.0]);
        consumer.clear();
        assert_eq!(consumer.available(), 0);
        producer.write(&[4.0]);
        let mut out = [0.0; 1];
        assert_eq!(consumer.read(&mut out), 1);
        assert_eq!(out, [4.0]);
    }

    #[test]
    fn the_two_halves_can_be_driven_from_different_threads() {
        const TOTAL: usize = 10_000;
        let (mut producer, mut consumer) = ring(64);
        let writer = std::thread::spawn(move || {
            let mut written = 0usize;
            while written < TOTAL {
                let sample = [written as f32];
                if producer.write(&sample) == 1 {
                    written += 1;
                } else {
                    std::thread::yield_now();
                }
            }
        });
        let mut read = 0usize;
        let mut slot = [0.0f32; 1];
        while read < TOTAL {
            if consumer.read(&mut slot) == 1 {
                // Every sample arrives exactly once and in order; a torn index
                // would show up here as a gap or a repeat.
                assert_eq!(slot[0], read as f32);
                read += 1;
            } else {
                std::thread::yield_now();
            }
        }
        writer.join().expect("writer thread panicked");
    }
}
