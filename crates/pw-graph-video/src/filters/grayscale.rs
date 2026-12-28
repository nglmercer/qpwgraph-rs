use crate::format::{VideoError, VideoSpec};
use crate::frame::VideoFrame;
use crate::processor::VideoProcessor;

/// Luminance conversion. Packed formats use integer BT.601 luma
/// (`(77R + 150G + 29B) >> 8`); planar formats keep Y and neutralize chroma,
/// which is exactly desaturation in YUV.
pub struct Grayscale;

impl VideoProcessor for Grayscale {
    fn name(&self) -> &'static str {
        "grayscale"
    }

    fn prepare(&mut self, spec: &VideoSpec) -> Result<(), VideoError> {
        spec.validate()
    }

    fn process(&mut self, input: &VideoFrame, output: &mut VideoFrame) -> Result<(), VideoError> {
        if input.spec() != output.spec() {
            return Err(VideoError::SpecMismatch {
                expected: output.spec().to_string(),
                actual: input.spec().to_string(),
            });
        }
        super::apply_transform(
            input,
            output,
            qpw_video::Transform {
                grayscale: true,
                ..qpw_video::Transform::default()
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::VideoPixelFormat;

    #[test]
    fn grayscale_truncates_luma_and_keeps_unused_bytes() {
        let spec = VideoSpec::new(2, 1, 30, 1, VideoPixelFormat::Bgrx).unwrap();
        let input = VideoFrame::new(spec, vec![255, 0, 0, 29, 0, 0, 255, 77]).unwrap();
        let mut output = VideoFrame::allocate(spec).unwrap();
        Grayscale.process(&input, &mut output).unwrap();
        assert_eq!(output.bytes(), &[28, 28, 28, 29, 76, 76, 76, 77]);
    }

    #[test]
    fn grayscale_uses_bt601_luma() {
        let spec = VideoSpec::new(2, 1, 30, 1, VideoPixelFormat::Rgbx).unwrap();
        // Pure red and pure green pixels.
        let mut input = VideoFrame::allocate(spec).unwrap();
        input
            .bytes_mut()
            .copy_from_slice(&[255, 0, 0, 255, 0, 255, 0, 255]);
        let mut filter = Grayscale;
        filter.prepare(&spec).unwrap();
        let mut output = VideoFrame::allocate(spec).unwrap();
        filter.process(&input, &mut output).unwrap();
        let out = output.bytes();
        assert_eq!(out[0], out[1]);
        assert_eq!(out[1], out[2]);
        assert_eq!(out[0], ((77 * 255) >> 8) as u8);
        assert_eq!(out[4], ((150 * 255) >> 8) as u8);
    }

    #[test]
    fn grayscale_neutralizes_planar_chroma() {
        for format in [VideoPixelFormat::Nv12, VideoPixelFormat::I420] {
            let spec = VideoSpec::new(4, 4, 30, 1, format).unwrap();
            let mut input = VideoFrame::allocate(spec).unwrap();
            input.bytes_mut().fill(200);
            let mut filter = Grayscale;
            filter.prepare(&spec).unwrap();
            let mut output = VideoFrame::allocate(spec).unwrap();
            filter.process(&input, &mut output).unwrap();
            // Luma preserved, chroma neutralized to 128.
            assert!(output.bytes()[..16].iter().all(|b| *b == 200));
            assert!(output.bytes()[16..].iter().all(|b| *b == 128));
        }
    }
}
