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
    volume: Option<VolumeUsage>,
}

#[derive(Clone, Deserialize, Serialize)]
struct VolumeUsage {
    size: u64,
    used: u64,
    free: u64,
    percent: f64,
}

#[derive(Clone, Deserialize, Serialize)]
struct Load {
    min1: f64,
    min5: f64,
    min15: f64,
    #[serde(rename = "cpucore")]
    logical_cpus: Option<u32>,
}

impl Load {
    fn capacity(&self) -> Option<u32> {
        self.logical_cpus.filter(|&count| count > 0)
    }

    fn display_average(&self, average: f64) -> String {
        match self.capacity() {
            Some(cpus) => {
                let percent = average / f64::from(cpus) * 100.0;
                format!("{average:.2} ({percent:.1}%)")
            }
            None => format!("{average:.2}"),
        }
    }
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

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Host {
    Mint,
}

impl Host {
    fn heading(self) -> (&'static str, &'static str) {
        match self {
            Self::Mint => ("Linux Mint", "mint-stats-heading"),
        }
    }

    fn refresh_error(self) -> &'static str {
        match self {
            Self::Mint => "Could not refresh Mint stats",
        }
    }

    #[cfg(target_arch = "wasm32")]
    async fn stats(self) -> Result<Option<Snapshot>, ServerFnError> {
        match self {
            Self::Mint => mint_stats().await,
        }
    }
}

#[get("/api/homelab/mint")]
async fn mint_stats() -> Result<Option<Snapshot>, ServerFnError> {
    server::member_snapshot().await
}

#[get("/api/homelab/synology")]
async fn synology_stats() -> Result<Option<Snapshot>, ServerFnError> {
    server::member_snapshot().await
}

#[component]
pub(super) fn HostPanel(host: Host) -> Element {
    let snapshot = use_signal(|| None::<Snapshot>);
    let refresh_failed = use_signal(|| false);
    #[cfg(target_arch = "wasm32")]
    use_future(move || {
        let mut snapshot = snapshot;
        let mut refresh_failed = refresh_failed;
        async move {
            loop {
                match host.stats().await {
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
    let (heading, heading_id) = host.heading();
    let percentage = |value: Option<f64>| {
        value.map_or_else(|| "Unavailable".into(), |value| format!("{value:.1}%"))
    };

    rsx! {
        section {
            class: "mint-panel surface-panel",
            aria_labelledby: heading_id,
            crate::ui::Heading { id: heading_id, "{heading}" }
            if stale {
                p { class: "mint-status", role: "status",
                    if snapshot.unreachable { "Glances unreachable" } else { "{host.refresh_error()}" }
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
                    if let Some(load) = &readings.load {
                        dt {
                            "Load"
                            if let Some(cpus) = load.capacity() {
                                " (out of {cpus})"
                            }
                        }
                        dd {
                            ul { class: "mint-load-averages",
                                for (window, average) in [("1 min", load.min1), ("5 min", load.min5), ("15 min", load.min15)] {
                                    li {
                                        span { "{window}" }
                                        span { "{load.display_average(average)}" }
                                    }
                                }
                            }
                        }
                    } else {
                        dt { "Load" }
                        dd { "Unavailable" }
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
