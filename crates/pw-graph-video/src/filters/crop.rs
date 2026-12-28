use qpw_video::{Rect, Transform};
use serde::{Deserialize, Serialize};

use crate::format::{VideoError, VideoSpec};
use crate::frame::VideoFrame;
use crate::processor::VideoProcessor;

/// Crop rectangle in input pixels. For planar formats x/y/width/height must
/// be even (chroma subsampling).
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub struct CropRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl CropRect {
    pub fn validate_for(&self, spec: &VideoSpec) -> Result<(), VideoError> {
        if self.width == 0 || self.height == 0 {
            return Err(VideoError::InvalidDimensions {
                width: self.width,
                height: self.height,
            });
        }
        let right = self
            .x
            .checked_add(self.width)
            .ok_or(VideoError::FrameSizeOverflow)?;
        let bottom = self
            .y
            .checked_add(self.height)
            .ok_or(VideoError::FrameSizeOverflow)?;
        if right > spec.width || bottom > spec.height {
            return Err(VideoError::Unsupported(format!(
                "crop {self:?} exceeds input {}x{}",
                spec.width, spec.height
            )));
        }
        if !spec.format.is_packed()
            && (!self.x.is_multiple_of(2)
                || !self.y.is_multiple_of(2)
                || !self.width.is_multiple_of(2)
                || !self.height.is_multiple_of(2))
        {
            return Err(VideoError::Unsupported(
                "planar crop coordinates must be even".into(),
            ));
        }
        Ok(())
    }
}

pub struct Crop {
    rect: CropRect,
}

impl Crop {
    pub fn new(rect: CropRect) -> Result<Self, VideoError> {
        if rect.width == 0 || rect.height == 0 {
            return Err(VideoError::InvalidDimensions {
                width: rect.width,
                height: rect.height,
            });
        }
        Ok(Self { rect })
    }

    pub fn rect(&self) -> CropRect {
        self.rect
    }
}

impl VideoProcessor for Crop {
    fn name(&self) -> &'static str {
        "crop"
    }

    fn prepare(&mut self, spec: &VideoSpec) -> Result<(), VideoError> {
        spec.validate()?;
        self.rect.validate_for(spec)?;
        self.output_spec(spec)?.validate()
    }

    fn output_spec(&self, input: &VideoSpec) -> Result<VideoSpec, VideoError> {
        input.validate()?;
        self.rect.validate_for(input)?;
        VideoSpec::new(
            self.rect.width,
            self.rect.height,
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
        super::apply_transform(
            input,
            output,
            Transform {
                crop: Some(Rect {
                    x: self.rect.x,
                    y: self.rect.y,
                    width: self.rect.width,
                    height: self.rect.height,
                }),
                ..Transform::default()
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::VideoPixelFormat;

    #[test]
    fn packed_crop_preserves_fourth_byte_and_output_metadata() {
        let mut crop = Crop::new(CropRect {
            x: 1,
            y: 0,
            width: 1,
            height: 2,
        })
        .unwrap();
        for format in [
            VideoPixelFormat::Rgbx,
            VideoPixelFormat::Bgrx,
            VideoPixelFormat::Rgba,
        ] {
            // The graph accepts rates whose integer part is at most 240.
            let spec = VideoSpec::new(3, 2, 481, 2, format).unwrap();
            let input = VideoFrame::new(spec, (0..24).collect()).unwrap();
            let target = VideoSpec::new(1, 2, 481, 2, format).unwrap();
            let mut output = VideoFrame::allocate(target).unwrap();
            let captured = std::time::Instant::now();
            output.set_captured_at(captured);
            output.set_sequence(71);
            crop.process(&input, &mut output).unwrap();
            assert_eq!(output.bytes(), &[4, 5, 6, 7, 16, 17, 18, 19]);
            assert_eq!(output.spec(), target);
            assert_eq!(output.sequence(), 71);
            assert_eq!(output.captured_at(), Some(captured));
        }
    }

    #[test]
    fn planar_crop_selects_the_corresponding_chroma_sample() {
        let mut crop = Crop::new(CropRect {
            x: 2,
            y: 2,
            width: 2,
            height: 2,
        })
        .unwrap();
        for (format, uv) in [
            (VideoPixelFormat::I420, [19, 23]),
            (VideoPixelFormat::Nv12, [22, 23]),
        ] {
            let spec = VideoSpec::new(4, 4, 30_000, 1_001, format).unwrap();
            let input = VideoFrame::new(spec, (0..24).collect()).unwrap();
            let mut output = VideoFrame::allocate(crop.output_spec(&spec).unwrap()).unwrap();
            crop.process(&input, &mut output).unwrap();
            assert_eq!(&output.bytes()[..4], &[10, 11, 14, 15]);
            assert_eq!(&output.bytes()[4..], &uv);
        }
    }

    #[test]
    fn crop_extracts_packed_region() {
        let spec = VideoSpec::new(8, 8, 30, 1, VideoPixelFormat::Rgbx).unwrap();
        let mut input = VideoFrame::allocate(spec).unwrap();
        for (i, px) in input.bytes_mut().chunks_exact_mut(4).enumerate() {
            px[0] = i as u8;
            px[3] = 255;
        }
        let mut crop = Crop::new(CropRect {
            x: 2,
            y: 1,
            width: 4,
            height: 2,
        })
        .unwrap();
        crop.prepare(&spec).unwrap();
        let out_spec = crop.output_spec(&spec).unwrap();
        assert_eq!((out_spec.width, out_spec.height), (4, 2));
        let mut output = VideoFrame::allocate(out_spec).unwrap();
        crop.process(&input, &mut output).unwrap();
        // Top-left of crop is input pixel (2,1) = index 10.
        assert_eq!(output.bytes()[0], 10);
        assert_eq!(output.bytes()[4 * 4], 18);
    }

    #[test]
    fn crop_rejects_out_of_bounds_and_odd_planar() {
        let spec = VideoSpec::new(8, 8, 30, 1, VideoPixelFormat::Rgbx).unwrap();
        let mut crop = Crop::new(CropRect {
            x: 6,
            y: 0,
            width: 4,
            height: 4,
        })
        .unwrap();
        assert!(crop.prepare(&spec).is_err());
        let planar = VideoSpec::new(8, 8, 30, 1, VideoPixelFormat::Nv12).unwrap();
        let mut odd = Crop::new(CropRect {
            x: 1,
            y: 0,
            width: 4,
            height: 4,
        })
        .unwrap();
        assert!(odd.prepare(&planar).is_err());
        assert!(Crop::new(CropRect {
            x: 0,
            y: 0,
            width: 0,
            height: 4
        })
        .is_err());
    }
}
