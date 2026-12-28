//! Linux video is hosted by the PipeWire child backend only.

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
        self.session()
            .and_then(|driver| driver.video_node_info(node))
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
