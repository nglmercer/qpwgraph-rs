//! Direct cameras expose previews independently of session video features.

use super::*;

impl pw_graph_backend::video::VideoDriver for CompositeDriver {
    fn video_supported(&self) -> bool {
        self.session()
            .is_some_and(|driver| driver.video_supported())
    }

    fn create_video_filter(
        &mut self,
        request: pw_graph_backend::video::VideoFilterRequest,
    ) -> BackendResult<pw_graph_backend::video::VideoFilterInstance> {
        self.mutate_session(|driver| driver.create_video_filter(request))
    }

    fn remove_video_filter(&mut self, instance_id: &str) -> BackendResult<()> {
        self.mutate_session(|driver| driver.remove_video_filter(instance_id))
    }

    fn set_video_filter_enabled(&mut self, instance_id: &str, enabled: bool) -> BackendResult<()> {
        self.require_session()?
            .set_video_filter_enabled(instance_id, enabled)
    }

    fn video_filters(&self) -> Vec<pw_graph_backend::video::VideoFilterInstance> {
        self.session()
            .map(|driver| driver.video_filters())
            .unwrap_or_default()
    }

    fn screen_cast_node(&self) -> Option<NodeId> {
        self.session().and_then(|driver| driver.screen_cast_node())
    }

    fn video_node_info(&self, node: NodeId) -> Option<pw_graph_backend::video::VideoNodeInfo> {
        if let Some(media) = &self.media {
            return media.video_node_info(node);
        }
        self.session()
            .and_then(|driver| driver.video_node_info(node))
    }

    fn camera_preview(&self, node: NodeId) -> Option<pw_graph_backend::video::VideoPreviewHandle> {
        self.media.as_ref()?.camera_preview(node)
    }

    fn video_preview(
        &self,
        instance_id: &str,
    ) -> Option<pw_graph_backend::video::VideoPreviewHandle> {
        self.session()
            .and_then(|driver| driver.video_preview(instance_id))
    }

    fn screen_cast_preview(&self) -> Option<pw_graph_backend::video::VideoPreviewHandle> {
        self.session()
            .and_then(|driver| driver.screen_cast_preview())
    }

    fn start_screen_cast(
        &mut self,
        request: pw_graph_backend::video::ScreenCastRequest,
    ) -> BackendResult<pw_graph_backend::video::ScreenCastStatus> {
        self.mutate_session(|driver| driver.start_screen_cast(request))
    }

    fn stop_screen_cast(&mut self) -> BackendResult<()> {
        self.mutate_session(|driver| driver.stop_screen_cast())
    }

    fn screen_cast_status(&self) -> pw_graph_backend::video::ScreenCastStatus {
        self.session()
            .map(|driver| driver.screen_cast_status())
            .unwrap_or_default()
    }

    fn create_virtual_display(
        &mut self,
        request: pw_graph_backend::video::VirtualDisplayRequest,
    ) -> BackendResult<pw_graph_backend::video::VirtualDisplayStatus> {
        self.mutate_session(|driver| driver.create_virtual_display(request))
    }

    fn stop_virtual_display(&mut self) -> BackendResult<()> {
        self.mutate_session(|driver| driver.stop_virtual_display())
    }

    fn virtual_display_status(&self) -> pw_graph_backend::video::VirtualDisplayStatus {
        self.session()
            .map(|driver| driver.virtual_display_status())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video::{preview_targets, PreviewTarget};
    use pw_graph_backend::{
        video::{VideoDriver, VideoPreviewHandle},
        EffectDriver,
    };
    use pw_graph_video::{VideoFrame, VideoPixelFormat, VideoSpec};
    use std::sync::Arc;

    struct Camera(Graph, NodeId, VideoPreviewHandle);

    impl EffectDriver for Camera {}
    impl VideoDriver for Camera {
        fn camera_preview(&self, node: NodeId) -> Option<VideoPreviewHandle> {
            (node == self.1).then(|| self.2.clone())
        }
    }
    impl GraphDriver for Camera {
        fn graph(&self) -> &Graph {
            &self.0
        }
        fn refresh(&mut self) -> BackendResult<Vec<Node>> {
            Ok(self.0.nodes.values().cloned().collect())
        }
        fn connect(&mut self, _: PortId, _: PortId) -> BackendResult<Link> {
            unreachable!("observing a camera never connects a device")
        }
        fn disconnect(&mut self, _: LinkId) -> BackendResult<Link> {
            unreachable!("observing a camera never disconnects a device")
        }
    }

    #[test]
    fn camera_preview_reaches_both_frontends_without_a_session_backend() {
        let node = NodeId(pw_graph_core::encode_backend_id(
            pw_graph_core::BackendNamespace::NativeMedia,
            2,
        ));
        let mut graph = Graph::default();
        graph
            .add_node(Node::new(node, "Lens", NodeType::NativeMedia))
            .unwrap();
        let preview = VideoPreviewHandle::new();
        let mut driver = CompositeDriver {
            media: Some(Box::new(Camera(graph, node, preview.clone()))),
            ..Default::default()
        };
        driver.refresh().unwrap();
        assert!(!driver.video_supported());
        let targets = preview_targets(&driver);
        let button = &targets[&node];
        assert_eq!(button, &PreviewTarget::Camera(node));
        let websocket = PreviewTarget::from_key(&button.key()).unwrap();
        let spec = VideoSpec::new(2, 1, 30, 1, VideoPixelFormat::Rgba).unwrap();
        let frame = Arc::new(VideoFrame::allocate(spec).unwrap());
        preview.publish_shared(frame.clone());
        for target in [button, &websocket] {
            let snapshot = target.preview(&driver).unwrap().latest().unwrap();
            assert!(Arc::ptr_eq(&frame, &snapshot));
        }
    }
}
