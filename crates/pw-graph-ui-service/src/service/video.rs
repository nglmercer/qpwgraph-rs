use crate::service::ServiceState;
use pw_graph_app_core::video::PreviewTarget;
use pw_graph_backend::video::{
    ScreenCastRequest, ScreenCastSource, VideoDriver, VirtualDisplayRequest,
};

pub(super) fn preview_response(
    driver: &dyn VideoDriver,
    target: &str,
) -> Result<(Option<String>, String), String> {
    let preview = PreviewTarget::from_key(target).and_then(|target| target.preview(driver));
    let Some(preview) = preview else {
        return Err("video preview is not available".to_owned());
    };
    let status = match preview.state() {
        pw_graph_video::preview::PreviewState::Idle => "idle".to_owned(),
        pw_graph_video::preview::PreviewState::Live => preview
            .spec()
            .map(|spec| {
                format!(
                    "{}x{}@{:.0} {}",
                    spec.width,
                    spec.height,
                    spec.fps_f64(),
                    spec.format.as_str()
                )
            })
            .unwrap_or_else(|| "live".to_owned()),
        pw_graph_video::preview::PreviewState::Ended => "ended".to_owned(),
        pw_graph_video::preview::PreviewState::Error(error) => format!("error: {error}"),
    };
    let image = preview.latest().and_then(|frame| bmp_data_url(&frame));
    Ok((image, status))
}

fn bmp_data_url(frame: &pw_graph_video::VideoFrame) -> Option<String> {
    let preview = pw_graph_video::preview::RgbaPreview::thumbnail(frame)?;
    let rgba = preview.to_bytes()?;
    let out_width = preview.width() as usize;
    let out_height = preview.height() as usize;
    let row_size = out_width.checked_mul(3)?.checked_add(3)? & !3;
    let pixel_bytes = row_size.checked_mul(out_height)?;
    let file_size = 54usize.checked_add(pixel_bytes)?;
    let mut bytes = vec![0u8; file_size];
    bytes[0..2].copy_from_slice(b"BM");
    bytes[2..6].copy_from_slice(&(file_size as u32).to_le_bytes());
    bytes[10..14].copy_from_slice(&54u32.to_le_bytes());
    bytes[14..18].copy_from_slice(&40u32.to_le_bytes());
    bytes[18..22].copy_from_slice(&(out_width as i32).to_le_bytes());
    bytes[22..26].copy_from_slice(&(out_height as i32).to_le_bytes());
    bytes[26..28].copy_from_slice(&1u16.to_le_bytes());
    bytes[28..30].copy_from_slice(&24u16.to_le_bytes());
    // Positive-height BMP stores BGR rows bottom-up with zero padding.
    let rows = bytes[54..].chunks_exact_mut(row_size);
    for (src, dst) in rgba.chunks_exact(out_width * 4).rev().zip(rows) {
        for (pixel, bgr) in src
            .as_chunks::<4>()
            .0
            .iter()
            .zip(dst.as_chunks_mut::<3>().0)
        {
            *bgr = [pixel[2], pixel[1], pixel[0]];
        }
    }
    Some(format!(
        "data:image/bmp;base64,{}",
        base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes)
    ))
}

pub(super) fn create_filter(
    state: &mut ServiceState,
    filter_id: String,
    crop: Option<[u32; 4]>,
    scale: Option<[u32; 2]>,
    x: Option<f32>,
    y: Option<f32>,
) -> Result<(), String> {
    let params = pw_graph_video::filters::FilterParams {
        crop: crop.map(|[x, y, width, height]| pw_graph_video::filters::CropRect {
            x,
            y,
            width,
            height,
        }),
        scale: scale.map(|[width, height]| pw_graph_video::filters::ScaleSize { width, height }),
    };

    state
        .video_filters
        .create(state.backend.driver_mut(), filter_id, params, [x, y])
        .map(|_| ())
        .map_err(|error| error.to_string())
}

pub(super) fn start_capture(state: &mut ServiceState, source: &str) -> Result<(), String> {
    let source = match source {
        "window" => ScreenCastSource::Window,
        "virtual" => ScreenCastSource::Virtual,
        _ => ScreenCastSource::Monitor,
    };
    state
        .backend
        .driver_mut()
        .start_screen_cast(ScreenCastRequest {
            source,
            show_cursor: true,
            multiple: false,
        })
        .map(|_| ())
        .map_err(|error| error.to_string())
}

pub(super) fn create_display(
    state: &mut ServiceState,
    width: Option<u32>,
    height: Option<u32>,
    refresh_hz: Option<u32>,
) -> Result<(), String> {
    let default = VirtualDisplayRequest::default();
    state
        .backend
        .driver_mut()
        .create_virtual_display(VirtualDisplayRequest {
            width: width.unwrap_or(default.width),
            height: height.unwrap_or(default.height),
            refresh_hz: refresh_hz.unwrap_or(default.refresh_hz),
        })
        .map(|_| ())
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_target_uses_shared_frame_and_rejects_other_nodes() {
        use pw_graph_backend::video::VideoPreviewHandle;
        use pw_graph_core::NodeId;
        use pw_graph_video::{VideoFrame, VideoPixelFormat, VideoSpec};
        use std::sync::Arc;

        struct Camera(VideoPreviewHandle);
        impl VideoDriver for Camera {
            fn camera_preview(&self, node: NodeId) -> Option<VideoPreviewHandle> {
                (node.0 == u64::MAX).then(|| self.0.clone())
            }
        }

        let driver = Camera(VideoPreviewHandle::new());
        let key = PreviewTarget::Camera(NodeId(u64::MAX)).key();
        assert_eq!(
            preview_response(&driver, &key).unwrap(),
            (None, "idle".into())
        );
        let spec = VideoSpec::new(1, 1, 30, 1, VideoPixelFormat::Rgba).unwrap();
        let frame = Arc::new(VideoFrame::new(spec, vec![9, 2, 3, 255]).unwrap());
        driver.0.publish_shared(frame.clone());
        let (image, status) = preview_response(&driver, &key).unwrap();
        assert_eq!(image.unwrap(), bmp_data_url(&frame).unwrap());
        assert!(status.starts_with("1x1@30"));
        assert!(Arc::ptr_eq(&frame, &driver.0.latest().unwrap()));
        for invalid in ["camera:42", "camera:/dev/video0", "capture", "grayscale-1"] {
            assert!(preview_response(&driver, invalid).is_err());
        }
    }

    #[test]
    fn adding_a_filter_after_removal_keeps_snapshot_targets_unique() {
        let (mut state, _) = ServiceState::open(pw_graph_app_core::BackendOptions {
            demo: true,
            ..Default::default()
        });
        let add = |state: &mut ServiceState| {
            create_filter(state, "grayscale".into(), None, None, None, None).unwrap();
        };
        add(&mut state);
        add(&mut state);
        state
            .backend
            .driver_mut()
            .remove_video_filter("grayscale-1")
            .unwrap();
        add(&mut state);
        let snapshot = state.snapshot();
        assert_eq!(snapshot.video_filters.len(), 2);
        for filter in snapshot.video_filters {
            let node = snapshot
                .nodes
                .iter()
                .find(|node| node.id == filter.node_id)
                .unwrap();
            assert_eq!(
                node.video_preview_target.as_ref(),
                Some(&filter.instance_id)
            );
        }
    }

    #[test]
    fn preview_bmp_uses_thumbnail_size_and_padded_bottom_up_rows() {
        use pw_graph_video::{VideoFrame, VideoPixelFormat, VideoSpec};
        let spec = VideoSpec::new(643, 5, 30, 1, VideoPixelFormat::Rgba).unwrap();
        let mut frame = VideoFrame::allocate(spec).unwrap();
        frame.bytes_mut()[..4].copy_from_slice(&[10, 20, 30, 40]);
        let bottom = 2 * 643 * 4;
        frame.bytes_mut()[bottom..bottom + 4].copy_from_slice(&[24, 42, 125, 55]);
        let data = bmp_data_url(&frame).unwrap();
        let image = base64::Engine::decode(
            &base64::engine::general_purpose::STANDARD,
            data.strip_prefix("data:image/bmp;base64,").unwrap(),
        )
        .unwrap();
        assert_eq!(&image[..2], b"BM");
        assert_eq!(&image[18..22], &321u32.to_le_bytes());
        assert_eq!(&image[22..26], &2u32.to_le_bytes());
        assert_eq!(image.len(), 54 + 2 * 964);
        assert_eq!(&image[54..57], &[125, 42, 24]);
        assert_eq!(image[54 + 963], 0);
        assert_eq!(&image[54 + 964..57 + 964], &[30, 20, 10]);
    }
}
