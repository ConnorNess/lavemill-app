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

fn tebibytes(bytes: u64) -> String {
    format!("{:.2} TiB", bytes as f64 / (1_u64 << 40) as f64)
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
    Synology,
}

impl Host {
    fn heading(self) -> (&'static str, &'static str) {
        match self {
            Self::Mint => ("Linux Mint", "mint-stats-heading"),
            Self::Synology => ("Synology NAS", "synology-stats-heading"),
        }
    }

    fn refresh_error(self) -> &'static str {
        match self {
            Self::Mint => "Could not refresh Mint stats",
            Self::Synology => "Could not refresh NAS stats",
        }
    }

    #[cfg(target_arch = "wasm32")]
    async fn stats(self) -> Result<Option<Snapshot>, ServerFnError> {
        match self {
            Self::Mint => mint_stats().await,
            Self::Synology => synology_stats().await,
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

#[get("/api/homelab/host-stats-visibility")]
async fn host_stats_visibility() -> Result<bool, ServerFnError> {
    let member = crate::auth::require_member()?;
    crate::auth::server::run_blocking(move || {
        crate::auth::server::connection()?
            .query_row(
                "SELECT show_host_stats FROM users WHERE id = ?1",
                [member.id],
                |row| row.get(0),
            )
            .map_err(crate::accounts::database_error)
    })
    .await
    .map_err(ServerFnError::new)
}

#[component]
pub(super) fn HomeHostStats() -> Element {
    let visibility = use_server_future(host_stats_visibility)?;
    if !matches!(visibility.read().as_ref(), Some(Ok(true))) {
        return rsx! {};
    }
    rsx! {
        div { class: "home-host-stats",
            HostPanel { host: Host::Mint }
            HostPanel { host: Host::Synology }
        }
    }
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
            class: "host-stats-panel surface-panel",
            aria_labelledby: heading_id,
            crate::ui::Heading { id: heading_id, "{heading}" }
            if stale {
                p { class: "host-stats-status", role: "status",
                    if snapshot.unreachable { "Glances unreachable" } else { "{host.refresh_error()}" }
                    if snapshot.refreshed.is_some() { " · Showing stale readings" }
                }
            }
            dl { class: "host-stats-readings",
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
                            ul { class: "host-load-averages",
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
                if host == Host::Synology {
                    div { class: "host-stats-volume",
                        dt { "Volume 1" }
                        if let Some(volume) = &readings.volume {
                            dd { "{tebibytes(volume.used)} used of {tebibytes(volume.size)} ({volume.percent:.1}%)" }
                            dd { class: "host-volume-free", "{tebibytes(volume.free)} free" }
                        } else {
                            dd { "Unavailable" }
                        }
                    }
                }
            }
            if let Some(refreshed) = &snapshot.refreshed {
                p { class: "host-stats-refresh",
                    "Last refreshed "
                    time { datetime: "{refreshed.datetime}", "{refreshed.display}" }
                }
            }
        }
    }
}
