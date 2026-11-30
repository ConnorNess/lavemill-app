use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

#[cfg(feature = "server")]
pub(crate) mod server;

#[derive(Clone, Default, Deserialize, Serialize)]
pub(crate) struct Readings {
    cpu: Option<f64>,
    memory: Option<f64>,
    load: Option<Load>,
    uptime: Option<String>,
}

#[derive(Clone, Deserialize, Serialize)]
struct Load {
    min1: f64,
    min5: f64,
    min15: f64,
}

#[derive(Clone, Deserialize, Serialize)]
struct RefreshTime {
    datetime: String,
    display: String,
}

#[derive(Clone, Default, Deserialize, Serialize)]
pub(crate) struct Snapshot {
    readings: Readings,
    refreshed: Option<RefreshTime>,
    unreachable: bool,
}

#[get("/api/homelab/mint")]
async fn mint_stats() -> Result<Option<Snapshot>, ServerFnError> {
    crate::auth::require_member()?;
    let client = dioxus::fullstack::FullstackContext::current()
        .and_then(|context| context.extension::<server::Glances>());
    match client {
        Some(client) => Ok(client.snapshot().await),
        None => Ok(None),
    }
}
