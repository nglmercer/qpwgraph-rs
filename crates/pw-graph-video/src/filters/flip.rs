use crate::format::{VideoError, VideoSpec};
use crate::frame::VideoFrame;
use crate::processor::VideoProcessor;
use qpw_video::Transform;

/// Mirror left-right.
pub struct HorizontalFlip;
/// Mirror top-bottom.
pub struct VerticalFlip;

impl VideoProcessor for HorizontalFlip {
    fn name(&self) -> &'static str {
        "hflip"
    }

    fn prepare(&mut self, spec: &VideoSpec) -> Result<(), VideoError> {
        spec.validate()
    }

    fn process(&mut self, input: &VideoFrame, output: &mut VideoFrame) -> Result<(), VideoError> {
        check_specs(input, output)?;
        super::apply_transform(
            input,
            output,
            Transform {
                flip_x: true,
                ..Transform::default()
            },
        )
    }
}

impl VideoProcessor for VerticalFlip {
    fn name(&self) -> &'static str {
        "vflip"
    }

    fn prepare(&mut self, spec: &VideoSpec) -> Result<(), VideoError> {
        spec.validate()
    }

    fn process(&mut self, input: &VideoFrame, output: &mut VideoFrame) -> Result<(), VideoError> {
        check_specs(input, output)?;
        super::apply_transform(
            input,
            output,
            Transform {
                flip_y: true,
                ..Transform::default()
            },
        )
    }
}

fn check_specs(input: &VideoFrame, output: &VideoFrame) -> Result<(), VideoError> {
    if input.spec() != output.spec() {
        return Err(VideoError::SpecMismatch {
            expected: output.spec().to_string(),
            actual: input.spec().to_string(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::VideoPixelFormat;

    #[test]
    fn planar_flips_move_chroma_with_its_luma_block() {
        for (format, horizontal, vertical) in [
            (
                VideoPixelFormat::I420,
                [17, 16, 19, 18, 21, 20, 23, 22],
                [18, 19, 16, 17, 22, 23, 20, 21],
            ),
            (
                VideoPixelFormat::Nv12,
                [18, 19, 16, 17, 22, 23, 20, 21],
                [20, 21, 22, 23, 16, 17, 18, 19],
            ),
        ] {
            let spec = VideoSpec::new(4, 4, 30_000, 1_001, format).unwrap();
            let input = VideoFrame::new(spec, (0..24).collect()).unwrap();
            let mut output = VideoFrame::allocate(spec).unwrap();
            HorizontalFlip.process(&input, &mut output).unwrap();
            assert_eq!(&output.bytes()[..4], &[3, 2, 1, 0]);
            assert_eq!(&output.bytes()[16..], &horizontal);
            VerticalFlip.process(&input, &mut output).unwrap();
            assert_eq!(&output.bytes()[..4], &[12, 13, 14, 15]);
            assert_eq!(&output.bytes()[16..], &vertical);
        }
    }

    fn numbered_frame(width: u32, height: u32) -> VideoFrame {
        let spec = VideoSpec::new(width, height, 30, 1, VideoPixelFormat::Rgbx).unwrap();
        let mut frame = VideoFrame::allocate(spec).unwrap();
        for (i, px) in frame.bytes_mut().chunks_exact_mut(4).enumerate() {
            px[0] = i as u8;
            px[1] = 0;
            px[2] = 0;
            px[3] = 255;
        }
        frame
    }

    #[test]
    fn hflip_mirrors_columns() {
        let input = numbered_frame(4, 1);
        let spec = input.spec();
        let mut output = VideoFrame::allocate(spec).unwrap();
        HorizontalFlip.process(&input, &mut output).unwrap();
        let reds: Vec<u8> = output.bytes().chunks_exact(4).map(|px| px[0]).collect();
        assert_eq!(reds, vec![3, 2, 1, 0]);
    }

    #[test]
    fn vflip_mirrors_rows() {
        let input = numbered_frame(1, 4);
        let spec = input.spec();
        let mut output = VideoFrame::allocate(spec).unwrap();
        VerticalFlip.process(&input, &mut output).unwrap();
        let reds: Vec<u8> = output.bytes().chunks_exact(4).map(|px| px[0]).collect();
        assert_eq!(reds, vec![3, 2, 1, 0]);
    }

    #[test]
    fn double_flip_is_identity_for_packed_and_planar() {
        for format in VideoPixelFormat::ALL {
            let spec = VideoSpec::new(8, 8, 30, 1, format).unwrap();
            let mut input = VideoFrame::allocate(spec).unwrap();
            for (i, b) in input.bytes_mut().iter_mut().enumerate() {
                *b = (i % 251) as u8;
            }
            let mut mid = VideoFrame::allocate(spec).unwrap();
            let mut back = VideoFrame::allocate(spec).unwrap();
            HorizontalFlip.process(&input, &mut mid).unwrap();
            HorizontalFlip.process(&mid, &mut back).unwrap();
            assert_eq!(input.bytes(), back.bytes(), "hflip x2 {format}");
            VerticalFlip.process(&input, &mut mid).unwrap();
            VerticalFlip.process(&mid, &mut back).unwrap();
            assert_eq!(input.bytes(), back.bytes(), "vflip x2 {format}");
        }
    }
}
