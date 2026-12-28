//! Video commands and preview identities shared by the desktop and service.

use crate::ApplicationDriver;
use pw_graph_backend::{
    video::{VideoDriver, VideoFilterInstance, VideoFilterRequest, VideoPreviewHandle},
    BackendResult,
};
use pw_graph_core::{NodeId, NodeType};
use pw_graph_video::filters::FilterParams;
use std::collections::BTreeMap;

/// Each graph owner keeps its sequence across removals. Restored filters may
/// already occupy an ID even when the owner has just started.
#[derive(Clone, Debug, Default)]
pub struct VideoFilters {
    sequence: crate::effects::InstanceIds,
}

impl VideoFilters {
    pub fn create(
        &mut self,
        driver: &mut dyn VideoDriver,
        filter_id: String,
        params: FilterParams,
        [x, y]: [Option<f32>; 2],
    ) -> BackendResult<VideoFilterInstance> {
        let existing = driver.video_filters();
        let instance_id = self.sequence.allocate(&filter_id, |id| {
            existing.iter().any(|filter| filter.instance_id == id)
        })?;
        driver.create_video_filter(VideoFilterRequest {
            instance_id,
            filter_id,
            params,
            position: [x.unwrap_or(260.0), y.unwrap_or(180.0)],
        })
    }
}

/// A preview observes an existing stream. Cameras are identified by graph
/// node, never by a path supplied by the UI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewTarget {
    Filter(String),
    Capture,
    Camera(NodeId),
}

impl PreviewTarget {
    /// Preserve the original filter and screen capture request names.
    pub fn from_key(key: &str) -> Option<Self> {
        if key == "capture" {
            Some(Self::Capture)
        } else if let Some(id) = key.strip_prefix("camera:") {
            Some(Self::Camera(NodeId(id.parse().ok()?)))
        } else {
            Some(Self::Filter(key.to_owned()))
        }
    }

    pub fn key(&self) -> String {
        match self {
            Self::Filter(id) => id.clone(),
            Self::Capture => "capture".into(),
            Self::Camera(node) => format!("camera:{}", node.0),
        }
    }

    pub fn preview(&self, driver: &dyn VideoDriver) -> Option<VideoPreviewHandle> {
        match self {
            Self::Filter(id) => driver.video_preview(id),
            Self::Capture => driver.screen_cast_preview(),
            Self::Camera(node) => driver.camera_preview(*node),
        }
    }
}

/// Actionable preview buttons for each node in a graph snapshot.
pub fn preview_targets(driver: &dyn ApplicationDriver) -> BTreeMap<NodeId, PreviewTarget> {
    let mut targets = BTreeMap::new();
    for filter in driver.video_filters() {
        targets.insert(filter.node_id, PreviewTarget::Filter(filter.instance_id));
    }
    if let Some(node) = driver.screen_cast_node() {
        targets.insert(node, PreviewTarget::Capture);
    }
    for node in driver.graph().nodes.values() {
        if node.node_type == NodeType::NativeMedia && driver.camera_preview(node.id).is_some() {
            targets.insert(node.id, PreviewTarget::Camera(node.id));
        }
    }
    targets
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw_graph_backend::{DemoDriver, GraphDriver};

    #[test]
    fn removals_and_restored_ids_do_not_collide() {
        let mut driver = DemoDriver::demo();
        let mut filters = VideoFilters::default();
        let create = |filters: &mut VideoFilters, driver: &mut DemoDriver| {
            filters
                .create(
                    driver,
                    "grayscale".into(),
                    FilterParams::default(),
                    [None, None],
                )
                .unwrap()
        };
        let a = create(&mut filters, &mut driver);
        let mut restored = filters.clone();
        let b = create(&mut filters, &mut driver);
        driver.remove_video_filter(&a.instance_id).unwrap();
        let c = create(&mut filters, &mut driver);
        assert_eq!(c.instance_id, "grayscale-3");
        assert_eq!(
            driver.graph().node(c.node_id).unwrap().position,
            [260., 180.]
        );
        let d = restored
            .create(
                &mut driver,
                "grayscale".into(),
                FilterParams::default(),
                [Some(12.), None],
            )
            .unwrap();
        assert_eq!(d.instance_id, "grayscale-4");
        assert_eq!(
            driver.graph().node(d.node_id).unwrap().position,
            [12., 180.]
        );
        assert_eq!(
            preview_targets(&driver).get(&b.node_id),
            Some(&PreviewTarget::Filter(b.instance_id))
        );
    }

    #[test]
    fn camera_keys_preserve_full_node_ids_and_reject_paths() {
        for target in [
            PreviewTarget::Camera(NodeId(u64::MAX)),
            PreviewTarget::Capture,
            PreviewTarget::Filter("grayscale-2".into()),
        ] {
            assert_eq!(PreviewTarget::from_key(&target.key()), Some(target));
        }
        assert_eq!(PreviewTarget::from_key("camera:/dev/video0"), None);
        assert_eq!(PreviewTarget::from_key("camera:"), None);
    }
}
