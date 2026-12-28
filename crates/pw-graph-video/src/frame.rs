//! Bounded frame representations.
//!
//! A [`VideoFrame`] is a validated spec plus an exactly-sized payload. Length
//! is checked at construction so every consumer can index planes without
//! further validation.

use serde::{Deserialize, Serialize};
use std::time::Instant;

use crate::format::{VideoError, VideoPixelFormat, VideoSpec};

/// One decoded video frame. Payload length always equals the spec's exact
/// frame size.
#[derive(Clone, Debug)]
pub struct VideoFrame {
    spec: VideoSpec,
    data: qpw_video::FrameBuffer,
    sequence: u64,
    captured_at: Option<Instant>,
}

impl VideoFrame {
    /// Build a frame, validating the spec and exact payload length.
    pub fn new(spec: VideoSpec, data: Vec<u8>) -> Result<Self, VideoError> {
        let pixels = qpw_video::FrameBuffer::new(spec.media_spec()?, data);
        Self::from_pixels(spec, pixels, 0)
    }

    /// Allocate a zeroed frame for `spec`.
    pub fn allocate(spec: VideoSpec) -> Result<Self, VideoError> {
        let pixels = qpw_video::FrameBuffer::allocate(spec.media_spec()?);
        Self::from_pixels(spec, pixels, 0)
    }

    /// Adopt a reused buffer, checking spec and length.
    pub fn from_reused_buffer(
        spec: VideoSpec,
        buffer: Vec<u8>,
        filled: usize,
        sequence: u64,
    ) -> Result<Self, VideoError> {
        let pixels = qpw_video::FrameBuffer::from_prefix(spec.media_spec()?, buffer, filled);
        Self::from_pixels(spec, pixels, sequence)
    }

    fn from_pixels(
        spec: VideoSpec,
        pixels: Result<qpw_video::FrameBuffer, qpw_video::VideoError>,
        sequence: u64,
    ) -> Result<Self, VideoError> {
        let data = pixels.map_err(|err| match err {
            qpw_video::VideoError::LengthMismatch { expected, actual } => {
                VideoError::LengthMismatch { expected, actual }
            }
            _ => VideoError::ProcessorFailed(err.to_string()),
        })?;
        Ok(Self {
            spec,
            data,
            sequence,
            captured_at: None,
        })
    }

    /// Borrow the underlying pixel buffer without cloning its graph metadata.
    pub fn media_frame(&self) -> qpw_video::Frame<'_> {
        self.data.frame()
    }

    pub fn spec(&self) -> VideoSpec {
        self.spec
    }

    pub fn format(&self) -> VideoPixelFormat {
        self.spec.format
    }

    pub fn width(&self) -> u32 {
        self.spec.width
    }

    pub fn height(&self) -> u32 {
        self.spec.height
    }

    pub fn bytes(&self) -> &[u8] {
        self.data.bytes()
    }

    pub fn bytes_mut(&mut self) -> &mut [u8] {
        self.data.bytes_mut()
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.data.into_bytes()
    }

    pub fn len(&self) -> usize {
        self.data.bytes().len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.bytes().is_empty()
    }

    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    pub fn set_sequence(&mut self, sequence: u64) {
        self.sequence = sequence;
    }

    pub fn captured_at(&self) -> Option<Instant> {
        self.captured_at
    }

    pub fn set_captured_at(&mut self, at: Instant) {
        self.captured_at = Some(at);
    }

    /// Split a packed frame into rows. Returns `None` for planar formats.
    pub fn packed_rows(&self) -> Option<PackedRows<'_>> {
        let bpp = self.format().packed_bpp()?;
        let stride = self.width() as usize * bpp;
        Some(PackedRows {
            data: self.data.bytes(),
            stride,
            height: self.height() as usize,
        })
    }

    pub fn packed_rows_mut(&mut self) -> Option<PackedRowsMut<'_>> {
        let bpp = self.format().packed_bpp()?;
        let stride = self.width() as usize * bpp;
        let height = self.height() as usize;
        Some(PackedRowsMut {
            data: self.data.bytes_mut(),
            stride,
            height,
        })
    }

    /// Split planar frames into their planes (Y, U, V) or (Y, UV).
    /// Returns `None` for packed formats.
    pub fn planar_layout(&self) -> Option<PlanarLayout> {
        let spec = self.data.spec();
        let (width, height) = (self.width() as usize, self.height() as usize);
        match self.format() {
            VideoPixelFormat::I420 => Some(PlanarLayout::I420 {
                y: spec.plane_range(0)?,
                u: spec.plane_range(1)?,
                v: spec.plane_range(2)?,
                width,
                height,
            }),
            VideoPixelFormat::Nv12 => Some(PlanarLayout::Nv12 {
                y: spec.plane_range(0)?,
                uv: spec.plane_range(1)?,
                width,
                height,
            }),
            _ => None,
        }
    }
}

/// Row view over a packed frame.
pub struct PackedRows<'a> {
    data: &'a [u8],
    stride: usize,
    height: usize,
}

impl<'a> PackedRows<'a> {
    pub fn row(&self, y: usize) -> Option<&'a [u8]> {
        if y >= self.height {
            return None;
        }
        self.data.get(y * self.stride..(y + 1) * self.stride)
    }
}

pub struct PackedRowsMut<'a> {
    data: &'a mut [u8],
    stride: usize,
    height: usize,
}

impl<'a> PackedRowsMut<'a> {
    pub fn row_mut(&mut self, y: usize) -> Option<&mut [u8]> {
        if y >= self.height {
            return None;
        }
        // Borrow disjoint rows through raw slicing to satisfy the borrow
        // checker without per-row RefCell overhead.
        let stride = self.stride;
        self.data.get_mut(y * stride..(y + 1) * stride)
    }
}

/// Byte ranges of planar frames. All ranges are validated against the frame
/// length at construction time.
#[derive(Clone, Debug)]
pub enum PlanarLayout {
    I420 {
        y: std::ops::Range<usize>,
        u: std::ops::Range<usize>,
        v: std::ops::Range<usize>,
        width: usize,
        height: usize,
    },
    Nv12 {
        y: std::ops::Range<usize>,
        uv: std::ops::Range<usize>,
        width: usize,
        height: usize,
    },
}

/// Encoded frame placeholder for future relay transport (protocol v4).
///
/// No encoder ships in this phase; the type exists so the relay layer can
/// later consume encoded output without changing the graph architecture.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct EncodedVideoFrame {
    pub codec: VideoCodec,
    pub width: u32,
    pub height: u32,
    pub keyframe: bool,
    pub presentation_timestamp_ms: u64,
    pub data: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum VideoCodec {
    #[default]
    H264,
    Vp9,
    Av1,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn borrowed_media_pixels_retain_reused_storage_and_graph_timing() {
        let spec = VideoSpec::new(2, 2, 481, 2, VideoPixelFormat::Nv12).unwrap();
        let bytes = vec![16; 32];
        let addr = bytes.as_ptr();
        let mut frame = VideoFrame::from_reused_buffer(spec, bytes, 6, 93).unwrap();
        let at = Instant::now();
        frame.set_captured_at(at);
        assert_eq!(frame.spec(), spec);
        assert_eq!(frame.media_frame().spec().fps().numerator(), 240);
        assert_eq!(frame.media_frame().bytes().as_ptr(), addr);
        assert_eq!((frame.sequence(), frame.captured_at()), (93, Some(at)));
        assert_eq!(frame.into_bytes(), [16; 6]);
        assert!(matches!(
            VideoFrame::from_reused_buffer(spec, vec![0; 5], 6, 2),
            Err(VideoError::LengthMismatch {
                expected: 6,
                actual: 5
            })
        ));
    }

    #[test]
    fn frame_rejects_wrong_length() {
        let spec = VideoSpec::new(64, 64, 30, 1, VideoPixelFormat::Rgbx).unwrap();
        assert!(VideoFrame::new(spec, vec![0; 10]).is_err());
        assert!(VideoFrame::new(spec, vec![0; 64 * 64 * 4]).is_ok());
    }

    #[test]
    fn frame_rejects_huge_dimensions_without_allocating() {
        // u32::MAX dimensions must fail in validation, never in `vec!`.
        let spec = VideoSpec {
            width: u32::MAX,
            height: u32::MAX,
            framerate_num: 30,
            framerate_den: 1,
            format: VideoPixelFormat::Rgba,
        };
        assert!(VideoFrame::allocate(spec).is_err());
    }

    #[test]
    fn planar_layout_ranges_cover_payload() {
        for format in [VideoPixelFormat::Nv12, VideoPixelFormat::I420] {
            let spec = VideoSpec::new(64, 64, 30, 1, format).unwrap();
            let frame = VideoFrame::allocate(spec).unwrap();
            let end = match frame.planar_layout().unwrap() {
                PlanarLayout::I420 { v, .. } => v.end,
                PlanarLayout::Nv12 { uv, .. } => uv.end,
            };
            assert_eq!(end, frame.len());
            assert_eq!(frame.len(), 64 * 64 * 3 / 2);
        }
    }
}
