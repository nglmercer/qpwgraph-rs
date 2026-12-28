//! Explicit, synchronous camera and window adapters. Create, use and drop
//! each adapter on its worker thread. The caller controls the frame loop.

use pw_graph_video::{VideoFrame, VideoPixelFormat, VideoSpec};
use qpw_native::{camera::Camera, display::Display};
use qpw_video::{Frame, FrameRate, PixelFormat, Transform, VideoSpec as NativeSpec};
use std::{ffi::OsStr, io, time::Instant};

fn invalid(error: qpw_video::VideoError) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, error)
}

fn native_spec(spec: VideoSpec) -> io::Result<NativeSpec> {
    let format = match spec.format {
        VideoPixelFormat::Rgbx => PixelFormat::Rgbx,
        VideoPixelFormat::Bgrx => PixelFormat::Bgrx,
        VideoPixelFormat::Rgba => PixelFormat::Rgba,
        VideoPixelFormat::Nv12 => PixelFormat::Nv12,
        VideoPixelFormat::I420 => PixelFormat::I420,
    };
    let fps = FrameRate::new(spec.framerate_num, spec.framerate_den).map_err(invalid)?;
    NativeSpec::new(spec.width, spec.height, format, fps).map_err(invalid)
}

struct CaptureBuffer {
    source: NativeSpec,
    raw: Vec<u8>,
    target: NativeSpec,
    frame: VideoFrame,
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
            source,
            raw: vec![0; source.frame_bytes()],
            target: native_spec(spec)?,
            frame: VideoFrame::allocate(spec).map_err(io::Error::other)?,
            next_sequence: 0,
        })
    }

    fn convert(&mut self, captured_at: Instant) -> io::Result<&VideoFrame> {
        let source = Frame::new(self.source, &self.raw).map_err(invalid)?;
        Transform::default()
            .apply(source, self.target, self.frame.bytes_mut())
            .map_err(invalid)?;
        self.frame.set_sequence(self.next_sequence);
        self.next_sequence = self.next_sequence.wrapping_add(1);
        self.frame.set_captured_at(captured_at);
        Ok(&self.frame)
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
        self.camera.read(&mut self.buffer.raw)?;
        self.buffer.convert(Instant::now())
    }
}

/// A native preview window. Presentation borrows the graph's existing pixels.
pub struct DisplaySink(Display);

impl DisplaySink {
    pub fn open(spec: VideoSpec) -> io::Result<Self> {
        Display::open(native_spec(spec)?).map(Self)
    }

    /// Present immediately. Returns false when the window has closed.
    pub fn show(&mut self, frame: &VideoFrame) -> io::Result<bool> {
        let view = Frame::new(native_spec(frame.spec())?, frame.bytes()).map_err(invalid)?;
        self.0.show(view)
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
        buffer.raw.copy_from_slice(&[16, 128, 235, 128]);
        let frame = buffer.convert(at).unwrap();
        assert_eq!(
            frame.spec(),
            VideoSpec::new(2, 1, 30_000, 1_001, VideoPixelFormat::Rgba).unwrap()
        );
        assert_eq!(frame.bytes(), &[0, 0, 0, 255, 255, 255, 255, 255]);
        assert_eq!((frame.sequence(), frame.captured_at()), (0, Some(at)));
        let pixels = frame.bytes().as_ptr();

        let later = at + std::time::Duration::from_millis(34);
        buffer.raw.copy_from_slice(&[235, 128, 16, 128]);
        let frame = buffer.convert(later).unwrap();
        assert_eq!(frame.bytes().as_ptr(), pixels);
        assert_eq!(frame.bytes(), &[255, 255, 255, 255, 0, 0, 0, 255]);
        assert_eq!((frame.sequence(), frame.captured_at()), (1, Some(later)));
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
            let native = native_spec(graph).unwrap();
            assert_eq!(native.format(), expected);
            assert_eq!(native.fps(), FrameRate::new(60_000, 1_001).unwrap());
            assert_eq!(native.frame_bytes(), graph.frame_bytes().unwrap());
        }
    }
}
