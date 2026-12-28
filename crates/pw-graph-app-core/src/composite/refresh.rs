//! The merged graph and the per-child refresh clocks.
//!
//! Each child keeps its own deadline: an event-driven backend still gets an
//! infrequent safety reconciliation, while a polling-only one is checked on
//! its own cadence instead of forcing every native backend to rebuild on
//! every UI tick.

use super::*;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct RefreshSchedule {
    deadlines: std::collections::HashMap<BackendKind, Instant>,
}

fn interval(kind: BackendKind) -> Duration {
    Duration::from_secs(match kind {
        BackendKind::NativeMedia | BackendKind::WindowsMidi => 2,
        BackendKind::AlsaMidi => 3,
        // Event-driven drivers have a slower safety refresh.
        _ => 5,
    })
}

pub(crate) fn refresh_due(deadline: Option<Instant>, dirty: bool, now: Instant) -> bool {
    dirty || deadline.is_none_or(|deadline| now >= deadline)
}

pub(crate) fn merge_graph_into(destination: &mut Graph, source: &Graph) -> Result<(), GraphError> {
    for node in source.nodes.values().cloned() {
        destination.add_node(node)?;
    }
    for port in source.ports.values().cloned() {
        destination.add_port(port)?;
    }
    for link in source.links.values().cloned() {
        destination.insert_existing_link(link)?;
    }
    Ok(())
}

impl CompositeDriver {
    pub(super) fn rebuild_merged_graph(&mut self) -> Result<(), GraphError> {
        let mut graph = Graph::default();
        for driver in self.children() {
            merge_graph_into(&mut graph, driver.graph())?;
        }
        self.graph = graph;
        Ok(())
    }

    pub(super) fn refresh_children(&mut self, force: bool) -> BackendResult<Vec<Node>> {
        let now = Instant::now();
        let mut changed = false;
        for kind in BACKENDS {
            let deadline = self.refresh_schedule.deadlines.get(&kind).copied();
            let Some(driver) = self.child_mut(kind) else {
                continue;
            };
            if force {
                driver.refresh()?;
            } else if refresh_due(deadline, driver.graph_dirty(), now) {
                driver.refresh_if_needed()?;
            } else {
                continue;
            }
            self.refresh_schedule
                .deadlines
                .insert(kind, now + interval(kind));
            changed = true;
        }
        if changed || force {
            self.rebuild_merged_graph()?;
        }
        Ok(self.graph.nodes.values().cloned().collect())
    }
}
