use serde::{Deserialize, Serialize};

use crate::format::{VideoError, VideoSpec};
use crate::frame::VideoFrame;
use crate::processor::VideoProcessor;

/// Target size for [`Scale`]. Must be a valid, bounded dimension pair.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub struct ScaleSize {
    pub width: u32,
    pub height: u32,
}

impl ScaleSize {
    pub fn validate_for(&self, spec: &VideoSpec) -> Result<(), VideoError> {
        VideoSpec::new(
            self.width,
            self.height,
            spec.framerate_num,
            spec.framerate_den,
            spec.format,
        )?;
        if !spec.format.is_packed()
            && (!self.width.is_multiple_of(2) || !self.height.is_multiple_of(2))
        {
            return Err(VideoError::Unsupported(
                "planar scale targets must be even".into(),
            ));
        }
        Ok(())
    }
}

/// Nearest-neighbor resizer. Fast, deterministic, and dependency-free; quality
/// is acceptable for previews and filter chains in this phase.
pub struct Scale {
    size: ScaleSize,
}

impl Scale {
    pub fn new(size: ScaleSize) -> Result<Self, VideoError> {
        if size.width == 0 || size.height == 0 {
            return Err(VideoError::InvalidDimensions {
                width: size.width,
                height: size.height,
            });
        }
        if size.width > crate::format::MAX_VIDEO_WIDTH
            || size.height > crate::format::MAX_VIDEO_HEIGHT
        {
            return Err(VideoError::InvalidDimensions {
                width: size.width,
                height: size.height,
            });
        }
        Ok(Self { size })
    }

    pub fn size(&self) -> ScaleSize {
        self.size
    }
}

impl VideoProcessor for Scale {
    fn name(&self) -> &'static str {
        "scale"
    }

    fn prepare(&mut self, spec: &VideoSpec) -> Result<(), VideoError> {
        spec.validate()?;
        self.size.validate_for(spec)?;
        self.output_spec(spec)?.validate()
    }

    fn output_spec(&self, input: &VideoSpec) -> Result<VideoSpec, VideoError> {
        input.validate()?;
        self.size.validate_for(input)?;
        VideoSpec::new(
            self.size.width,
            self.size.height,
            input.framerate_num,
            input.framerate_den,
            input.format,
        )
    }

    fn process(&mut self, input: &VideoFrame, output: &mut VideoFrame) -> Result<(), VideoError> {
        let expected = self.output_spec(&input.spec())?;
        if output.spec() != expected {
            return Err(VideoError::SpecMismatch {
                expected: expected.to_string(),
                actual: output.spec().to_string(),
            });
        }
        super::apply_transform(input, output, qpw_video::Transform::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::VideoPixelFormat;

    #[test]
    fn scale_resamples_chroma_on_its_own_grid() {
        let mut scale = Scale::new(ScaleSize {
            width: 4,
            height: 2,
        })
        .unwrap();
        for (format, chroma) in [
            (VideoPixelFormat::I420, [24, 25, 30, 31]),
            (VideoPixelFormat::Nv12, [24, 25, 26, 27]),
        ] {
            let spec = VideoSpec::new(6, 4, 30, 1, format).unwrap();
            let input = VideoFrame::new(spec, (0..36).collect()).unwrap();
            let mut output = VideoFrame::allocate(scale.output_spec(&spec).unwrap()).unwrap();
            scale.process(&input, &mut output).unwrap();
            assert_eq!(&output.bytes()[..8], &[0, 1, 3, 4, 12, 13, 15, 16]);
            assert_eq!(&output.bytes()[8..], &chroma);
        }
    }

    #[test]
    fn scale_down_picks_nearest_samples() {
        let spec = VideoSpec::new(4, 4, 30, 1, VideoPixelFormat::Rgbx).unwrap();
        let mut input = VideoFrame::allocate(spec).unwrap();
        for (i, px) in input.bytes_mut().chunks_exact_mut(4).enumerate() {
            px[0] = i as u8;
            px[3] = 255;
        }
        let mut scale = Scale::new(ScaleSize {
            width: 2,
            height: 2,
        })
        .unwrap();
        scale.prepare(&spec).unwrap();
        let out_spec = scale.output_spec(&spec).unwrap();
        let mut output = VideoFrame::allocate(out_spec).unwrap();
        scale.process(&input, &mut output).unwrap();
        let reds: Vec<u8> = output.bytes().chunks_exact(4).map(|px| px[0]).collect();
        assert_eq!(reds, vec![0, 2, 8, 10]);
    }

    #[test]
    fn scale_rejects_zero_and_oversize_targets() {
        assert!(Scale::new(ScaleSize {
            width: 0,
            height: 64
        })
        .is_err());
        assert!(Scale::new(ScaleSize {
            width: 9000,
            height: 64
        })
        .is_err());
        let spec = VideoSpec::new(64, 64, 30, 1, VideoPixelFormat::Nv12).unwrap();
        let mut odd = Scale::new(ScaleSize {
            width: 63,
            height: 64,
        })
        .unwrap();
        assert!(odd.prepare(&spec).is_err());
    }
}
