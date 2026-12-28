//! Video topology, preview and screen-capture state without hardware or workers.

use super::DemoDriver;
use crate::api::{BackendError, BackendResult};
use pw_graph_core::{Direction, Node, NodeId, NodeType, Port, PortId, PortType};

/// In-memory video filter: graph node plus idle diagnostics and preview.
/// No worker threads or streams; the deterministic driver models topology
/// and link validation, not frame flow.
pub(super) struct DemoVideoFilter {
    instance: crate::video::VideoFilterInstance,
    diagnostics: pw_graph_video::VideoDiagnostics,
    preview: pw_graph_video::preview::VideoPreview,
    enabled: bool,
}

/// In-memory screen capture: a fake external stream node so the UI can
/// exercise capture rendering, node actions, and status with no portal.
pub(super) struct DemoScreenCast {
    node_id: NodeId,
    serial: u64,
    source: crate::video::ScreenCastSource,
}

impl crate::video::VideoDriver for DemoDriver {
    fn video_supported(&self) -> bool {
        true
    }

    fn create_video_filter(
        &mut self,
        request: crate::video::VideoFilterRequest,
    ) -> BackendResult<crate::video::VideoFilterInstance> {
        if request.instance_id.trim().is_empty() {
            return Err(BackendError::Native(
                "video filter instance id is empty".into(),
            ));
        }
        if self.video_filters.contains_key(&request.instance_id) {
            return Err(BackendError::Native(format!(
                "video filter instance {} already exists",
                request.instance_id
            )));
        }
        pw_graph_video::filters::create_filter(&request.filter_id, &request.params).map_err(
            |error| {
                BackendError::Native(format!(
                    "unknown video filter {}: {error}",
                    request.filter_id
                ))
            },
        )?;

        let node_id = self.available_node_id();
        let input_port = PortId(self.resource_id());
        let output_port = PortId(self.resource_id());
        let mut node = Node::new(
            node_id,
            format!("Video {} ({})", request.filter_id, request.instance_id),
            NodeType::Effect,
        );
        node.position = request.position;

        self.add_media_node(
            node,
            [
                Port::new(
                    input_port,
                    node_id,
                    "video_in",
                    Direction::Sink,
                    PortType::Video,
                ),
                Port::new(
                    output_port,
                    node_id,
                    "video_out",
                    Direction::Source,
                    PortType::Video,
                ),
            ],
        )?;
        let instance = crate::video::VideoFilterInstance {
            instance_id: request.instance_id.clone(),
            node_id,
            input_port,
            output_port,
            filter_id: request.filter_id,
        };
        self.video_filters.insert(
            request.instance_id,
            DemoVideoFilter {
                instance: instance.clone(),
                diagnostics: pw_graph_video::VideoDiagnostics::new(),
                preview: pw_graph_video::preview::VideoPreview::new(),
                enabled: true,
            },
        );
        Ok(instance)
    }

    fn remove_video_filter(&mut self, instance_id: &str) -> BackendResult<()> {
        let filter = self.video_filters.remove(instance_id).ok_or_else(|| {
            BackendError::Native(format!("unknown video filter instance {instance_id}"))
        })?;

        self.remove_media_node(filter.instance.node_id);
        Ok(())
    }

    fn set_video_filter_enabled(&mut self, instance_id: &str, enabled: bool) -> BackendResult<()> {
        self.video_filters
            .get_mut(instance_id)
            .map(|filter| filter.enabled = enabled)
            .ok_or_else(|| {
                BackendError::Native(format!("unknown video filter instance {instance_id}"))
            })
    }

    fn video_filters(&self) -> Vec<crate::video::VideoFilterInstance> {
        self.video_filters
            .values()
            .map(|filter| filter.instance.clone())
            .collect()
    }

    fn video_node_info(&self, node: NodeId) -> Option<crate::video::VideoNodeInfo> {
        if let Some(filter) = self
            .video_filters
            .values()
            .find(|filter| filter.instance.node_id == node)
        {
            return Some(crate::video::VideoNodeInfo {
                node_id: node,
                instance_id: Some(filter.instance.instance_id.clone()),
                spec: None,
                state: if filter.enabled {
                    crate::video::VideoNodeState::Idle
                } else {
                    crate::video::VideoNodeState::Bypassed
                },
                counters: Some(filter.diagnostics.snapshot()),
                preview_state: filter.preview.state(),
            });
        }
        if self
            .screen_cast
            .as_ref()
            .is_some_and(|capture| capture.node_id == node)
        {
            return Some(crate::video::VideoNodeInfo {
                node_id: node,
                instance_id: None,
                spec: None,
                state: crate::video::VideoNodeState::Live,
                counters: None,
                preview_state: pw_graph_video::preview::PreviewState::Idle,
            });
        }
        None
    }

    fn video_preview(&self, instance_id: &str) -> Option<pw_graph_video::preview::VideoPreview> {
        self.video_filters
            .get(instance_id)
            .map(|filter| filter.preview.clone())
    }

    fn screen_cast_node(&self) -> Option<NodeId> {
        self.screen_cast.as_ref().map(|capture| capture.node_id)
    }

    fn start_screen_cast(
        &mut self,
        request: crate::video::ScreenCastRequest,
    ) -> BackendResult<crate::video::ScreenCastStatus> {
        if let Some(capture) = &self.screen_cast {
            return Ok(capture.status());
        }

        let node_id = self.available_node_id();
        let port = PortId(self.resource_id());
        let serial = self.resource_id();
        let mut node = Node::new(node_id, "Demo Screen Capture", NodeType::PipeWire);
        node.position = [520.0, 620.0];
        node.serial = Some(serial);

        self.add_media_node(
            node,
            [Port::new(
                port,
                node_id,
                "capture",
                Direction::Source,
                PortType::Video,
            )],
        )?;
        let capture = DemoScreenCast {
            node_id,
            serial,
            source: request.source,
        };
        let status = capture.status();
        self.screen_cast = Some(capture);
        Ok(status)
    }

    fn stop_screen_cast(&mut self) -> BackendResult<()> {
        let Some(capture) = self.screen_cast.take() else {
            return Ok(());
        };

        self.remove_media_node(capture.node_id);
        Ok(())
    }

    fn screen_cast_status(&self) -> crate::video::ScreenCastStatus {
        self.screen_cast
            .as_ref()
            .map(DemoScreenCast::status)
            .unwrap_or_default()
    }

    fn create_virtual_display(
        &mut self,
        request: crate::video::VirtualDisplayRequest,
    ) -> BackendResult<crate::video::VirtualDisplayStatus> {
        crate::video::validate_virtual_display(&request)?;
        self.virtual_display = Some(request);
        Ok(self.virtual_display_status())
    }

    fn stop_virtual_display(&mut self) -> BackendResult<()> {
        self.virtual_display = None;
        Ok(())
    }

    fn virtual_display_status(&self) -> crate::video::VirtualDisplayStatus {
        crate::video::VirtualDisplayStatus {
            supported: Some(true),
            active: self.virtual_display.is_some(),
            error: None,
        }
    }
}

impl DemoScreenCast {
    fn status(&self) -> crate::video::ScreenCastStatus {
        crate::video::ScreenCastStatus {
            state: crate::video::ScreenCastState::Active,
            source: Some(self.source),
            pipewire_node_id: None,
            object_serial: Some(self.serial),
            error: None,
        }
    }
}
