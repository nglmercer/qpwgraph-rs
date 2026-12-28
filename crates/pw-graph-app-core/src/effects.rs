//! Identity and defaults for asynchronous requests in either frontend.
use pw_graph_backend::{BackendError, BackendResult, EffectInstance};
use pw_graph_config::AppConfig;
use pw_graph_effects::EffectDescriptor;
use std::collections::BTreeMap;

pub fn default_parameters(descriptor: &EffectDescriptor) -> BTreeMap<String, f32> {
    descriptor
        .parameters
        .iter()
        .map(|p| (p.id.clone(), p.default))
        .collect()
}

/// Advance at submission time, including requests still queued for loading.
#[derive(Clone, Debug, Default)]
pub struct InstanceIds(u64);

impl InstanceIds {
    pub fn audio(
        &mut self,
        prefix: &str,
        instances: &[EffectInstance],
        config: &AppConfig,
    ) -> BackendResult<String> {
        self.allocate(prefix, |id| {
            instances.iter().any(|v| v.config.instance_id == id)
                || config.effects.iter().any(|v| v.instance.instance_id == id)
        })
    }

    pub(crate) fn allocate(
        &mut self,
        prefix: &str,
        occupied: impl Fn(&str) -> bool,
    ) -> BackendResult<String> {
        loop {
            self.0 = self.0.checked_add(1).ok_or_else(|| {
                BackendError::Unsupported("effect identifier space exhausted".into())
            })?;
            let id = format!("{prefix}-{}", self.0);
            if !occupied(&id) {
                return Ok(id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skip_restored_and_pending_ids_even_if_the_first_request_disappears() {
        let mut ids = InstanceIds::default();
        assert_eq!(ids.allocate("eq", |id| id == "eq-1").unwrap(), "eq-2");
        assert_eq!(ids.allocate("eq", |_| false).unwrap(), "eq-3");
        assert!(InstanceIds(u64::MAX).allocate("eq", |_| false).is_err());
    }
}
