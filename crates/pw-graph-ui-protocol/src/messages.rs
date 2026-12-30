use crate::{UiSnapshot, UI_PROTOCOL_VERSION};
use serde::Serialize;

/// Outbound wire messages borrow snapshots so a reply can also be broadcast.
#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ServerMessage<'a> {
    Hello {
        #[serde(rename = "protocolVersion")]
        protocol_version: u32,
        backend: &'a str,
    },
    #[serde(rename = "event")]
    SnapshotEvent {
        event: Event,
        snapshot: &'a UiSnapshot,
    },
    Response(Response<'a>),
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Event {
    Snapshot,
}

#[derive(Debug, Serialize)]
pub struct Response<'a> {
    id: u64,
    ok: bool,
    #[serde(flatten)]
    body: Body<'a>,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
enum Body<'a> {
    Success(Success<'a>),
    Failure { error: RequestError<'a> },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Success<'a> {
    Snapshot(&'a UiSnapshot),
    Diagnostics(&'a str),
    Preview {
        image: Option<&'a str>,
        status: &'a str,
    },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RequestError<'a> {
    code: ErrorCode,
    message: &'a str,
    request_id: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidRequest,
    Backend,
    ServiceStopped,
}

impl<'a> ServerMessage<'a> {
    pub fn hello(backend: &'a str) -> Self {
        Self::Hello {
            protocol_version: UI_PROTOCOL_VERSION,
            backend,
        }
    }

    pub fn snapshot_event(snapshot: &'a UiSnapshot) -> Self {
        Self::SnapshotEvent {
            event: Event::Snapshot,
            snapshot,
        }
    }

    pub fn success(id: u64, payload: Success<'a>) -> Self {
        Self::Response(Response {
            id,
            ok: true,
            body: Body::Success(payload),
        })
    }

    pub fn failure(id: u64, code: ErrorCode, message: &'a str) -> Self {
        Self::Response(Response {
            id,
            ok: false,
            body: Body::Failure {
                error: RequestError {
                    code,
                    message,
                    request_id: id,
                },
            },
        })
    }
}
