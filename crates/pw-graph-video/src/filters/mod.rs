//! Deterministic CPU video filters.
//!
//! No GPU dependencies. Every filter is a pure function of its input frame
//! plus construction parameters, which makes them unit-testable without a
//! compositor or PipeWire daemon.

mod crop;
mod flip;
mod grayscale;
mod passthrough;
mod scale;

pub use crop::{Crop, CropRect};
pub use flip::{HorizontalFlip, VerticalFlip};
pub use grayscale::Grayscale;
pub use passthrough::Passthrough;
pub use scale::{Scale, ScaleSize};

use crate::format::{VideoError, VideoPixelFormat};
use crate::frame::VideoFrame;
use crate::processor::VideoProcessor;
use qpw_video::{Frame, FrameRate, PixelFormat, Transform};
use serde::{Deserialize, Serialize};

/// Borrow the existing buffers after each filter checks the negotiated specs.
/// The pipeline owns timing, sequence numbers and capture timestamps.
fn apply_geometry(
    input: &VideoFrame,
    output: &mut VideoFrame,
    transform: Transform,
) -> Result<(), VideoError> {
    let format = match input.format() {
        VideoPixelFormat::Rgbx => PixelFormat::Rgbx,
        VideoPixelFormat::Rgba => PixelFormat::Rgba,
        VideoPixelFormat::Bgrx => PixelFormat::Bgrx,
        VideoPixelFormat::Nv12 => PixelFormat::Nv12,
        VideoPixelFormat::I420 => PixelFormat::I420,
    };
    let failed = |error: qpw_video::VideoError| VideoError::ProcessorFailed(error.to_string());
    // The graph accepts fractional rates just above 240 by truncation.
    // Limit only the temporary geometry views. Keep the graph timestamps intact.
    let timing = input.spec();
    let rate = FrameRate::new(timing.framerate_num, timing.framerate_den)
        .or_else(|_| FrameRate::new(crate::format::MAX_VIDEO_FPS, 1))
        .map_err(failed)?;
    let spec = |frame: &VideoFrame| {
        qpw_video::VideoSpec::new(frame.width(), frame.height(), format, rate).map_err(failed)
    };
    let source = Frame::new(spec(input)?, input.bytes()).map_err(failed)?;
    transform
        .apply(source, spec(output)?, output.bytes_mut())
        .map_err(failed)
}

pub const FILTER_PASSTHROUGH: &str = "passthrough";
pub const FILTER_GRAYSCALE: &str = "grayscale";
pub const FILTER_HFLIP: &str = "hflip";
pub const FILTER_VFLIP: &str = "vflip";
pub const FILTER_CROP: &str = "crop";
pub const FILTER_SCALE: &str = "scale";

pub const ALL_FILTERS: [&str; 6] = [
    FILTER_PASSTHROUGH,
    FILTER_GRAYSCALE,
    FILTER_HFLIP,
    FILTER_VFLIP,
    FILTER_CROP,
    FILTER_SCALE,
];

/// Construction parameters for geometry-changing filters.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
pub struct FilterParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop: Option<CropRect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<ScaleSize>,
}

/// Create a filter by id. Unknown ids and invalid parameters are errors, not
/// panics, so UI input can never crash the graph.
pub fn create_filter(
    id: &str,
    params: &FilterParams,
) -> Result<Box<dyn VideoProcessor>, VideoError> {
    match id {
        FILTER_PASSTHROUGH => Ok(Box::new(Passthrough)),
        FILTER_GRAYSCALE => Ok(Box::new(Grayscale)),
        FILTER_HFLIP => Ok(Box::new(HorizontalFlip)),
        FILTER_VFLIP => Ok(Box::new(VerticalFlip)),
        FILTER_CROP => {
            let rect = params.crop.ok_or_else(|| {
                VideoError::Unsupported("crop filter needs a crop rectangle".into())
            })?;
            Ok(Box::new(Crop::new(rect)?))
        }
        FILTER_SCALE => {
            let size = params.scale.ok_or_else(|| {
                VideoError::Unsupported("scale filter needs a target size".into())
            })?;
            Ok(Box::new(Scale::new(size)?))
        }
        _ => Err(VideoError::Unsupported(format!(
            "unknown video filter {id}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::VideoSpec;

    #[test]
    fn geometry_filters_keep_original_spec_checks_before_writing_pixels() {
        let spec = VideoSpec::new(2, 2, 30, 1, VideoPixelFormat::Rgbx).unwrap();
        let other = VideoSpec::new(2, 2, 60, 2, VideoPixelFormat::Rgbx).unwrap();
        let input = VideoFrame::allocate(spec).unwrap();
        let mut output = VideoFrame::new(other, vec![42; 16]).unwrap();
        let params = FilterParams {
            crop: Some(CropRect {
                x: 0,
                y: 0,
                width: 2,
                height: 2,
            }),
            scale: None,
        };
        for id in [FILTER_HFLIP, FILTER_VFLIP, FILTER_CROP] {
            let mut filter = create_filter(id, &params).unwrap();
            assert!(matches!(
                filter.process(&input, &mut output),
                Err(VideoError::SpecMismatch { .. })
            ));
            assert_eq!(output.bytes(), &[42; 16]);
        }
    }

    #[test]
    fn unknown_filter_is_an_error() {
        assert!(create_filter("bloom", &FilterParams::default()).is_err());
        assert!(create_filter(FILTER_CROP, &FilterParams::default()).is_err());
    }

    #[test]
    fn all_filters_construct_with_valid_params() {
        let params = FilterParams {
            crop: Some(CropRect {
                x: 0,
                y: 0,
                width: 64,
                height: 64,
            }),
            scale: Some(ScaleSize {
                width: 32,
                height: 32,
            }),
        };
        for id in ALL_FILTERS {
            create_filter(id, &params).expect("filter should construct");
        }
    }
}
