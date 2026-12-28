//! Lease one process-loopback source per output port, shared by all branches.

use super::*;
use crate::router::RingSource;

impl WindowsAudioDriver {
    pub(super) fn process_route_request_for_link_with_ports(
        &self,
        link: &Link,
        endpoint_ports: &BTreeMap<PortId, EndpointPort>,
    ) -> Option<(PortId, ProcessCaptureRequest)> {
        let EndpointPortRole::Process { pid, selector } =
            &endpoint_ports.get(&link.output_port)?.role
        else {
            return None;
        };
        Some((
            link.output_port,
            ProcessCaptureRequest {
                selector: selector.clone(),
                pid: *pid,
                mode: ProcessLoopbackMode::IncludeProcessTree,
            },
        ))
    }

    pub(super) fn acquire_process_route_source(
        &mut self,
        port: PortId,
        request: ProcessCaptureRequest,
    ) -> BackendResult<RingSource> {
        let (source, statuses) = self.worker_request(|reply| {
            WorkerCommand::AcquireProcessGraphRoute(request, port, WINDOWS_RECORDER_FORMAT, reply)
        })?;
        self.process_captures = statuses;
        Ok(source)
    }

    pub(super) fn release_process_route(&mut self, port: PortId, request: ProcessCaptureRequest) {
        if let Ok(statuses) = self.worker_request(|reply| {
            WorkerCommand::ReleaseProcessGraphRoute(port, request, WINDOWS_RECORDER_FORMAT, reply)
        }) {
            self.process_captures = statuses;
        }
    }

    pub(super) fn shared_process_sources_for_recovery(
        &mut self,
    ) -> BackendResult<BTreeMap<PortId, RingSource>> {
        let candidates: Vec<_> = self
            .routing
            .as_ref()
            .map(|routing| {
                routing
                    .links()
                    .filter(|link| routing.uses_shared_process_source(link.output_port))
                    .filter_map(|link| {
                        self.process_route_request_for_link_with_ports(link, &self.endpoint_ports)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut sources = BTreeMap::new();
        for (port, request) in candidates {
            // Fan-out creates several links for one lease. Reacquiring each
            // would reconcile the same capture on the COM thread repeatedly.
            if let std::collections::btree_map::Entry::Vacant(entry) = sources.entry(port) {
                entry.insert(self.acquire_process_route_source(port, request)?);
            }
        }
        Ok(sources)
    }
}
