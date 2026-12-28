//! Public backend contracts shared by session, direct and demo drivers.
mod audio;
mod effects;
mod graph;
mod recorder;
#[cfg(feature = "relay")]
mod relay;

pub use crate::router::AudioFormat;
pub use audio::*;
pub use effects::*;
pub use graph::*;
pub use recorder::*;
#[cfg(feature = "relay")]
pub use relay::*;

use pw_graph_core::GraphError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum BackendError {
    #[error(transparent)]
    Graph(#[from] GraphError),
    #[error("backend operation is not available: {0}")]
    Unsupported(String),
    #[error("native backend error: {0}")]
    Native(String),
}

impl BackendError {
    pub(crate) fn native(message: impl std::fmt::Display) -> Self {
        Self::Native(message.to_string())
    }

    pub(crate) fn unsupported(message: impl std::fmt::Display) -> Self {
        Self::Unsupported(message.to_string())
    }
}

macro_rules! backend_error_constructors {
    ($($name:ident => $message:expr),+ $(,)?) => {
        impl BackendError {
            $(
                pub(crate) fn $name() -> Self {
                    Self::native($message)
                }
            )+
        }
    };
    ($($name:ident($($arg:ident: $ty:ty),*) => $message:expr),+ $(,)?) => {
        impl BackendError {
            $(
                pub(crate) fn $name($($arg: $ty),*) -> Self {
                    Self::native($message)
                }
            )+
        }
    };
}

backend_error_constructors! {
    effect_source_unavailable => "effect source port is unavailable",
    effect_destination_unavailable => "effect destination port is unavailable",
    effect_not_linked => "effect source and destination are not linked",
    effect_source_disappeared => "effect source disappeared while removing effect",
    effect_destination_disappeared => "effect destination disappeared while removing effect",
    effect_routing_incomplete => "effect routing is incomplete and cannot be restored",
}

backend_error_constructors! {
    unknown_effect_instance(instance_id: &str) => format!("unknown effect instance {instance_id}"),
    effect_already_exists(instance_id: &str) => format!("effect instance {instance_id} already exists"),
}

pub type BackendResult<T> = Result<T, BackendError>;
