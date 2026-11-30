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

#[component]
pub(super) fn MintPanel() -> Element {
    let snapshot = use_signal(|| None::<Snapshot>);
    let refresh_failed = use_signal(|| false);
    #[cfg(target_arch = "wasm32")]
    use_future(move || {
        let mut snapshot = snapshot;
        let mut refresh_failed = refresh_failed;
        async move {
            loop {
                match mint_stats().await {
                    Ok(Some(current)) => {
                        snapshot.set(Some(current));
                        refresh_failed.set(false);
                    }
                    Ok(None) => {
                        snapshot.set(None);
                        break;
                    }
                    Err(_) => refresh_failed.set(true),
                }
                gloo_timers::future::TimeoutFuture::new(30_000).await;
            }
        }
    });

    let snapshot = snapshot.read();
    let Some(snapshot) = snapshot.as_ref() else {
        return rsx! {};
    };
    let stale = snapshot.unreachable || refresh_failed();
    let readings = &snapshot.readings;
    let percentage = |value: Option<f64>| {
        value.map_or_else(|| "Unavailable".into(), |value| format!("{value:.1}%"))
    };

    rsx! {
        section {
            class: "mint-panel surface-panel",
            aria_labelledby: "mint-stats-heading",
            crate::ui::Heading { id: "mint-stats-heading", "Linux Mint" }
            if stale {
                p { class: "mint-status", role: "status",
                    if snapshot.unreachable { "Glances unreachable" } else { "Could not refresh Mint stats" }
                    if snapshot.refreshed.is_some() { " · Showing stale readings" }
                }
            }
            dl { class: "mint-readings",
                div {
                    dt { "CPU usage" }
                    dd { "{percentage(readings.cpu)}" }
                }
                div {
                    dt { "RAM usage" }
                    dd { "{percentage(readings.memory)}" }
                }
                div {
                    dt { "Load (1 / 5 / 15 min)" }
                    dd {
                        if let Some(load) = &readings.load {
                            "{load.min1:.2} / {load.min5:.2} / {load.min15:.2}"
                        } else {
                            "Unavailable"
                        }
                    }
                }
                div {
                    dt { "Uptime" }
                    dd { "{readings.uptime.as_deref().unwrap_or(\"Unavailable\")}" }
                }
            }
            if let Some(refreshed) = &snapshot.refreshed {
                p { class: "mint-refresh",
                    "Last refreshed "
                    time { datetime: "{refreshed.datetime}", "{refreshed.display}" }
                }
            }
        }
    }
}
