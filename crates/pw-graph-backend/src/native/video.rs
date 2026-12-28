//! Explicit, synchronous camera and window adapters. Create, use and drop
//! each adapter on its worker thread. The caller controls the frame loop.

use pw_graph_video::{preview::VideoPreview, VideoFrame, VideoPixelFormat, VideoSpec};
use qpw_native::{camera::Camera, display::Display};
use qpw_video::{FrameBuffer, FrameRate, PixelFormat, Transform, VideoSpec as NativeSpec};
use std::{ffi::OsStr, io, sync::Arc, time::Instant};

fn invalid(error: qpw_video::VideoError) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, error)
}

struct CaptureBuffer {
    raw: FrameBuffer,
    frame: Arc<VideoFrame>,
    next_sequence: u64,
}

impl CaptureBuffer {
    fn new(source: NativeSpec) -> io::Result<Self> {
        let fps = source.fps();
        let spec = VideoSpec::new(
            source.width(),
            source.height(),
            fps.numerator(),
            fps.denominator(),
            VideoPixelFormat::Rgba,
        )
        .map_err(io::Error::other)?;
        Ok(Self {
            raw: FrameBuffer::allocate(source).map_err(io::Error::other)?,
            frame: Arc::new(VideoFrame::allocate(spec).map_err(io::Error::other)?),
            next_sequence: 0,
        })
    }

    fn convert(&mut self, captured_at: Instant) -> io::Result<&VideoFrame> {
        // A slow reader can keep an old allocation alive. Never overwrite its
        // snapshot or clone its contents just to replace them with new pixels.
        if Arc::get_mut(&mut self.frame).is_none() {
            self.frame =
                Arc::new(VideoFrame::allocate(self.frame.spec()).map_err(io::Error::other)?);
        }
        let frame = Arc::get_mut(&mut self.frame).expect("exclusive capture buffer");
        let target = frame.media_frame().spec();
        Transform::default()
            .apply(self.raw.frame(), target, frame.bytes_mut())
            .map_err(invalid)?;
        frame.set_sequence(self.next_sequence);
        self.next_sequence = self.next_sequence.wrapping_add(1);
        frame.set_captured_at(captured_at);
        Ok(frame)
    }

    fn share(&mut self, preview: &VideoPreview) {
        if let Some(previous) = preview.publish_shared(self.frame.clone()) {
            self.frame = previous;
        }
    }
}

/// Converts the negotiated camera format to reusable RGBA graph frames.
pub struct CameraSource {
    camera: Camera,
    buffer: CaptureBuffer,
}

impl CameraSource {
    /// Request 640×480 YUYV at 30 fps. Use [Self::from_camera] for other modes.
    pub fn open(device: Option<&OsStr>) -> io::Result<Self> {
        let fps = FrameRate::new(30, 1).map_err(invalid)?;
        let request = NativeSpec::new(640, 480, PixelFormat::Yuyv, fps).map_err(invalid)?;
        Self::from_camera(Camera::open(device, request)?)
    }

    pub fn from_camera(camera: Camera) -> io::Result<Self> {
        let buffer = CaptureBuffer::new(camera.spec())?;
        Ok(Self { camera, buffer })
    }

    /// The graph sees the actual camera geometry and rate.
    pub fn spec(&self) -> VideoSpec {
        self.buffer.frame.spec()
    }

    /// Wait for one frame and timestamp it on receipt, before conversion.
    /// The borrowed pixels remain valid until the next read.
    pub fn read(&mut self) -> io::Result<&VideoFrame> {
        self.camera.read(self.buffer.raw.bytes_mut())?;
        self.buffer.convert(Instant::now())
    }

    /// One capture and one RGBA conversion for the window and all UI readers.
    pub(super) fn present(
        &mut self,
        window: &mut DisplaySink,
        preview: &VideoPreview,
    ) -> io::Result<bool> {
        let open = window.show(self.read()?)?;
        if open {
            self.buffer.share(preview);
        }
        Ok(open)
    }
}

/// A native preview window. Presentation borrows the graph's existing pixels.
pub struct DisplaySink(Display);

impl DisplaySink {
    pub fn open(spec: VideoSpec) -> io::Result<Self> {
        let target = spec
            .media_spec()
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
        Display::open(target).map(Self)
    }

    /// Present immediately. Returns false when the window has closed.
    pub fn show(&mut self, frame: &VideoFrame) -> io::Result<bool> {
        self.0.show(frame.media_frame())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yuyv_capture_reuses_pixels_and_updates_metadata() {
        let fps = FrameRate::new(30_000, 1_001).unwrap();
        let source = NativeSpec::new(2, 1, PixelFormat::Yuyv, fps).unwrap();
        let mut buffer = CaptureBuffer::new(source).unwrap();
        let at = Instant::now();
        buffer.raw.bytes_mut().copy_from_slice(&[16, 128, 235, 128]);
        let frame = buffer.convert(at).unwrap();
        assert_eq!(
            frame.spec(),
            VideoSpec::new(2, 1, 30_000, 1_001, VideoPixelFormat::Rgba).unwrap()
        );
        assert_eq!(frame.bytes(), &[0, 0, 0, 255, 255, 255, 255, 255]);
        assert_eq!((frame.sequence(), frame.captured_at()), (0, Some(at)));
        let pixels = frame.bytes().as_ptr();

        let later = at + std::time::Duration::from_millis(34);
        buffer.raw.bytes_mut().copy_from_slice(&[235, 128, 16, 128]);
        let frame = buffer.convert(later).unwrap();
        assert_eq!(frame.bytes().as_ptr(), pixels);
        assert_eq!(frame.bytes(), &[255, 255, 255, 255, 0, 0, 0, 255]);
        assert_eq!((frame.sequence(), frame.captured_at()), (1, Some(later)));
    }

    #[test]
    fn camera_shares_exact_window_pixels_and_recycles_unobserved_buffers() {
        let fps = FrameRate::new(30, 1).unwrap();
        let source = NativeSpec::new(2, 1, PixelFormat::Yuyv, fps).unwrap();
        let mut buffer = CaptureBuffer::new(source).unwrap();
        let preview = VideoPreview::new();
        let at = Instant::now();
        buffer.raw.bytes_mut().copy_from_slice(&[16, 128, 235, 128]);
        let first = buffer.convert(at).unwrap().bytes().as_ptr();
        buffer.share(&preview);
        let slow = preview.latest().unwrap();
        assert_eq!(slow.bytes().as_ptr(), first);
        assert_eq!((slow.sequence(), slow.captured_at()), (0, Some(at)));
        buffer.raw.bytes_mut().copy_from_slice(&[235, 128, 16, 128]);
        let second = buffer.convert(at).unwrap().bytes().as_ptr();
        buffer.share(&preview);
        assert_eq!(preview.latest().unwrap().bytes().as_ptr(), second);
        let third = buffer.convert(at).unwrap().bytes().as_ptr();
        assert_ne!(third, first);
        buffer.share(&preview);
        assert_eq!(buffer.convert(at).unwrap().bytes().as_ptr(), second);
        assert_eq!(slow.bytes(), &[0, 0, 0, 255, 255, 255, 255, 255]);
        assert_eq!(preview.latest().unwrap().sequence(), 2);
    }

    #[test]
    fn display_preserves_graph_formats_and_fractional_rates() {
        for (format, expected) in [
            (VideoPixelFormat::Rgbx, PixelFormat::Rgbx),
            (VideoPixelFormat::Bgrx, PixelFormat::Bgrx),
            (VideoPixelFormat::Rgba, PixelFormat::Rgba),
            (VideoPixelFormat::Nv12, PixelFormat::Nv12),
            (VideoPixelFormat::I420, PixelFormat::I420),
        ] {
            let graph = VideoSpec::new(4, 2, 60_000, 1_001, format).unwrap();
            let frame = VideoFrame::allocate(graph).unwrap();
            let view = frame.media_frame();
            let native = graph.media_spec().unwrap();
            assert_eq!(native, view.spec());
            assert_eq!(frame.bytes().as_ptr(), view.bytes().as_ptr());
            assert_eq!(native.format(), expected);
            assert_eq!(native.fps(), FrameRate::new(60_000, 1_001).unwrap());
            assert_eq!(native.frame_bytes(), graph.frame_bytes().unwrap());
        }
    }
}
