//! Preview slots: newest-frame display without blocking capture.
//!
//! Rendering stays isolated from capture and processing. The UI polls
//! [`VideoPreview`] on its own cadence, receives the newest frame (or the
//! current error state), and never touches the PipeWire thread.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::format::VideoSpec;
use crate::frame::VideoFrame;
use crate::queue::LatestFrame;
use qpw_video::{Frame, FrameBuffer, PixelFormat, Rect, Transform, VideoSpec as MediaSpec};

/// State shown by a preview surface.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PreviewState {
    /// No stream attached yet.
    #[default]
    Idle,
    /// Actively receiving frames.
    Live,
    /// Stream ended or was detached; the last good frame (if any) is kept.
    Ended,
    /// An error occurred; the message is displayable.
    Error(String),
}

/// Newest-frame preview fed by a capture or filter pipeline.
///
/// Cheap to clone; all clones observe the same stream. Survives stream
/// restart: a new spec replaces the old one and stale frames are discarded.
#[derive(Clone, Debug)]
pub struct VideoPreview {
    slot: LatestFrame,
    state: Arc<Mutex<PreviewState>>,
    frames_shown: Arc<AtomicU64>,
    spec: Arc<Mutex<Option<VideoSpec>>>,
}

impl Default for VideoPreview {
    fn default() -> Self {
        Self {
            slot: LatestFrame::new(),
            state: Arc::new(Mutex::new(PreviewState::Idle)),
            frames_shown: Arc::new(AtomicU64::new(0)),
            spec: Arc::new(Mutex::new(None)),
        }
    }
}

impl VideoPreview {
    pub fn new() -> Self {
        Self::default()
    }

    /// Publish a frame from a worker thread. Never blocks the caller for
    /// longer than a short mutex acquisition; on contention the frame is
    /// dropped in favor of staying realtime-safe.
    pub fn publish(&self, frame: &VideoFrame) {
        if self.slot.try_publish(frame.clone()) {
            self.record_spec(frame.spec());
        }
    }

    /// Publish the window's exact frame without copying its pixels. The
    /// producer may recycle the previous frame once no reader holds it.
    pub fn publish_shared(&self, frame: Arc<VideoFrame>) -> Option<Arc<VideoFrame>> {
        let spec = frame.spec();
        let previous = self.slot.publish_shared(frame);
        self.record_spec(spec);
        previous
    }

    fn record_spec(&self, spec: VideoSpec) {
        if let Ok(mut current) = self.spec.lock() {
            *current = Some(spec);
        }
        self.set_state(PreviewState::Live);
    }

    /// Poll the newest frame. Returns `None` when no frame is available yet.
    pub fn latest(&self) -> Option<Arc<VideoFrame>> {
        let frame = self.slot.latest()?;
        self.frames_shown.fetch_add(1, Ordering::Relaxed);
        Some(frame)
    }

    /// Raw newest-frame slot shared with output streams. A filter's output
    /// stream and its preview consume the same slot, so preview and sink
    /// never diverge.
    pub fn frame_slot(&self) -> LatestFrame {
        self.slot.clone()
    }

    pub fn state(&self) -> PreviewState {
        self.state.lock().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn spec(&self) -> Option<VideoSpec> {
        self.spec.lock().ok().and_then(|s| *s)
    }

    pub fn frames_shown(&self) -> u64 {
        self.frames_shown.load(Ordering::Relaxed)
    }

    pub fn set_state(&self, state: PreviewState) {
        if let Ok(mut current) = self.state.lock() {
            *current = state;
        }
    }

    /// Mark the stream ended, keeping the last frame for display.
    pub fn mark_ended(&self) {
        self.set_state(PreviewState::Ended);
    }

    /// Record a displayable error. The last good frame is kept.
    pub fn mark_error(&self, message: impl Into<String>) {
        self.set_state(PreviewState::Error(message.into()));
    }

    /// Restart with a fresh stream: discard stale frames and error state.
    pub fn restart(&self) {
        self.slot.clear();
        if let Ok(mut spec) = self.spec.lock() {
            *spec = None;
        }
        self.set_state(PreviewState::Idle);
    }
}

/// An RGBA view rendered directly at the preview size. Creating the view
/// borrows the graph frame and does not allocate an intermediate image.
pub struct RgbaPreview<'a> {
    source: Frame<'a>,
    target: MediaSpec,
    transform: Transform,
}

impl<'a> RgbaPreview<'a> {
    /// Sample every Nth source pixel along both axes, keeping the longest
    /// edge at most 640 pixels. The final incomplete group is omitted.
    pub fn thumbnail(frame: &'a VideoFrame) -> Option<Self> {
        let step = frame.width().max(frame.height()).div_ceil(640);
        Self::with_step(frame, step)
    }

    fn with_step(frame: &'a VideoFrame, step: u32) -> Option<Self> {
        let source = frame.media_frame();
        let width = (frame.width() / step).max(1);
        let height = (frame.height() / step).max(1);
        let target = MediaSpec::new(width, height, PixelFormat::Rgba, source.spec().fps()).ok()?;
        // Crop the remainder so the sampler always lands on x*N, y*N,
        // even for non-divisible dimensions and subsampled source planes.
        let crop = (step > 1).then_some(Rect {
            x: 0,
            y: 0,
            width: (width * step).min(frame.width()),
            height: (height * step).min(frame.height()),
        });
        Some(Self {
            source,
            target,
            transform: Transform {
                crop,
                ..Transform::default()
            },
        })
    }

    pub fn width(&self) -> u32 {
        self.target.width()
    }
    pub fn height(&self) -> u32 {
        self.target.height()
    }

    /// Render into exactly width × height × 4 caller-owned bytes.
    pub fn render_into(&self, output: &mut [u8]) -> Result<(), qpw_video::VideoError> {
        self.transform.apply_with(
            self.source,
            self.target,
            output,
            crate::filters::GRAPH_PIXELS,
        )
    }

    pub fn to_bytes(&self) -> Option<Vec<u8>> {
        let mut pixels = FrameBuffer::allocate(self.target).ok()?;
        self.render_into(pixels.bytes_mut()).ok()?;
        Some(pixels.into_bytes())
    }
}

/// Convert a full-size frame to RGBA8. Graph previews use full-range BT.601
/// for planar input and ignore X bytes.
pub fn video_frame_to_rgba_bytes(frame: &VideoFrame) -> Option<Vec<u8>> {
    RgbaPreview::with_step(frame, 1)?.to_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::VideoPixelFormat;

    #[test]
    fn thumbnail_matches_integer_steps_on_packed_and_subsampled_frames() {
        for format in VideoPixelFormat::ALL {
            let spec = VideoSpec::new(1282, 8, 30, 1, format).unwrap();
            let mut frame = VideoFrame::allocate(spec).unwrap();
            for (i, byte) in frame.bytes_mut().iter_mut().enumerate() {
                *byte = (i % 251) as u8;
            }
            let full = video_frame_to_rgba_bytes(&frame).unwrap();
            let preview = RgbaPreview::thumbnail(&frame).unwrap();
            assert_eq!((preview.width(), preview.height()), (427, 2));
            let pixels = preview.to_bytes().unwrap();
            for (i, pixel) in pixels.chunks_exact(4).enumerate() {
                let src = ((i / 427) * 3 * 1282 + (i % 427) * 3) * 4;
                assert_eq!(pixel, &full[src..src + 4], "{format} at {i}");
            }
        }
    }

    #[test]
    fn thumbnail_handles_a_single_column_and_rejects_short_storage() {
        let spec = VideoSpec::new(1, 641, 30, 1, VideoPixelFormat::Rgba).unwrap();
        let frame = VideoFrame::allocate(spec).unwrap();
        let preview = RgbaPreview::thumbnail(&frame).unwrap();
        assert_eq!((preview.width(), preview.height()), (1, 320));
        let mut short = [9; 8];
        assert!(preview.render_into(&mut short).is_err());
        assert_eq!(short, [9; 8]);
    }

    #[test]
    fn preview_preserves_full_range_levels_and_signed_color_rounding() {
        for format in [VideoPixelFormat::I420, VideoPixelFormat::Nv12] {
            let spec = VideoSpec::new(2, 2, 30, 1, format).unwrap();
            let input = VideoFrame::new(spec, vec![0, 16, 235, 255, 120, 150]).unwrap();
            assert_eq!(
                video_frame_to_rgba_bytes(&input).unwrap(),
                [30, 0, 0, 255, 46, 4, 1, 255, 255, 223, 220, 255, 255, 243, 240, 255],
            );
        }
    }

    #[test]
    fn preview_serves_newest_frame_and_survives_restart() {
        let preview = VideoPreview::new();
        assert_eq!(preview.state(), PreviewState::Idle);
        assert!(preview.latest().is_none());

        let spec = VideoSpec::new(32, 32, 30, 1, VideoPixelFormat::Rgbx).unwrap();
        let mut a = VideoFrame::allocate(spec).unwrap();
        a.set_sequence(1);
        preview.publish(&a);
        let mut b = VideoFrame::allocate(spec).unwrap();
        b.set_sequence(2);
        preview.publish(&b);
        assert_eq!(preview.state(), PreviewState::Live);
        assert_eq!(preview.latest().unwrap().sequence(), 2);
        assert_eq!(preview.spec(), Some(spec));

        preview.mark_error("stream lost");
        assert!(matches!(preview.state(), PreviewState::Error(_)));
        // Last good frame is retained through errors.
        assert!(preview.latest().is_some());

        preview.restart();
        assert_eq!(preview.state(), PreviewState::Idle);
        assert!(preview.latest().is_none());
    }

    #[test]
    fn rgba_conversion_covers_all_formats() {
        use crate::format::VideoPixelFormat;
        use crate::frame::VideoFrame;

        for format in VideoPixelFormat::ALL {
            let spec = VideoSpec::new(8, 8, 30, 1, format).unwrap();
            let mut frame = VideoFrame::allocate(spec).unwrap();
            // Neutral content: mid gray everywhere.
            match format {
                VideoPixelFormat::Rgbx => frame.bytes_mut().chunks_exact_mut(4).for_each(|px| {
                    px[0] = 128;
                    px[1] = 128;
                    px[2] = 128;
                    px[3] = 255;
                }),
                VideoPixelFormat::Bgrx => frame.bytes_mut().chunks_exact_mut(4).for_each(|px| {
                    px[0] = 128;
                    px[1] = 128;
                    px[2] = 128;
                    px[3] = 255;
                }),
                VideoPixelFormat::Rgba => frame.bytes_mut().chunks_exact_mut(4).for_each(|px| {
                    px[0] = 128;
                    px[1] = 128;
                    px[2] = 128;
                    px[3] = 255;
                }),
                VideoPixelFormat::Nv12 | VideoPixelFormat::I420 => {
                    frame.bytes_mut()[..64].fill(128);
                    frame.bytes_mut()[64..].fill(128);
                }
            }
            let rgba = video_frame_to_rgba_bytes(&frame).expect("conversion should succeed");
            assert_eq!(rgba.len(), 8 * 8 * 4);
            // Neutral gray stays gray (planar rounds within 1).
            assert!((rgba[0] as i32 - 128).abs() <= 1, "{format}: {}", rgba[0]);
            assert_eq!(rgba[3], 255);
        }
    }

    #[test]
    fn bgrx_swizzles_to_rgba() {
        use crate::format::VideoPixelFormat;
        use crate::frame::VideoFrame;

        let spec = VideoSpec::new(1, 1, 30, 1, VideoPixelFormat::Bgrx).unwrap();
        let frame = VideoFrame::new(spec, vec![10, 20, 30, 255]).unwrap();
        assert_eq!(
            video_frame_to_rgba_bytes(&frame).unwrap(),
            vec![30, 20, 10, 255]
        );
    }
}
