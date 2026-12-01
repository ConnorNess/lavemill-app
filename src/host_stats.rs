use dioxus::{html::point_interaction::InteractionLocation, prelude::*};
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

#[derive(Clone, PartialEq)]
struct Capacity {
    free_percent: f64,
    used_percent: f64,
    detail: String,
}

impl Capacity {
    fn from_used(used_percent: f64) -> Self {
        let free_percent = 100.0 - used_percent;
        Self {
            free_percent,
            used_percent,
            detail: format!("{free_percent:.1}% free · {used_percent:.1}% used"),
        }
    }
}

impl VolumeUsage {
    fn capacity(&self) -> Capacity {
        let free_percent = 100.0 * self.free as f64 / self.size as f64;
        Capacity {
            free_percent,
            used_percent: 100.0 * self.used as f64 / self.size as f64,
            detail: format!(
                "{free_percent:.1}% free · {} free · {} used · {} total",
                tebibytes(self.free),
                tebibytes(self.used),
                tebibytes(self.size),
            ),
        }
    }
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
    let active_capacity = use_signal(|| None::<&'static str>);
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
            div { class: "host-capacities",
                CapacityRing {
                    host_id: heading_id,
                    label: "CPU",
                    capacity: readings.cpu.map(Capacity::from_used),
                    active: active_capacity,
                }
                CapacityRing {
                    host_id: heading_id,
                    label: "RAM",
                    capacity: readings.memory.map(Capacity::from_used),
                    active: active_capacity,
                }
                if host == Host::Synology {
                    CapacityRing {
                        host_id: heading_id,
                        label: "Volume 1",
                        capacity: readings.volume.as_ref().map(VolumeUsage::capacity),
                        active: active_capacity,
                    }
                }
            }
            dl { class: "host-stats-readings",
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

#[component]
fn CapacityRing(
    host_id: &'static str,
    label: &'static str,
    capacity: Option<Capacity>,
    mut active: Signal<Option<&'static str>>,
) -> Element {
    let mut cursor = use_signal(|| None);
    let Some(capacity) = capacity else {
        return rsx! {
            div { class: "host-capacity",
                span { class: "host-capacity-ring", aria_hidden: "true" }
                span { "{label}" }
                small { "Unavailable" }
            }
        };
    };

    let detail_id = format!("{host_id}-{}-capacity", label.replace(' ', "-"));
    let expanded = active() == Some(label);
    let cursor_style = cursor().map(|(x, y)| format!("--capacity-x: {x}px; --capacity-y: {y}px"));
    let placement = if cursor_style.is_some() {
        "cursor"
    } else {
        "ring"
    };
    let mut track_cursor = move |event: &PointerEvent| {
        let point = event.client_coordinates();
        cursor.set(Some((point.x, point.y)));
    };
    let mut close = move || {
        if active() == Some(label) {
            active.set(None);
        }
    };

    rsx! {
        div { class: "host-capacity",
            div {
                class: "host-capacity-visual",
                style: "--capacity-anchor: --{detail_id}",
                onpointerenter: move |event| {
                    if event.pointer_type() == "mouse" {
                        track_cursor(&event);
                        active.set(Some(label));
                    }
                },
                onpointermove: move |event| {
                    if event.pointer_type() == "mouse" && active() == Some(label) {
                        track_cursor(&event);
                    }
                },
                onpointerleave: move |event| {
                    if event.pointer_type() == "mouse" {
                        cursor.set(None);
                        close();
                    }
                },
                button {
                    r#type: "button",
                    class: "host-capacity-ring",
                    style: "--capacity-used: {capacity.used_percent}%; --capacity-free: {capacity.free_percent}%",
                    aria_label: label,
                    aria_controls: "{detail_id}",
                    aria_describedby: "{detail_id}",
                    aria_expanded: expanded,
                    onclick: move |_| active.set(Some(label)),
                    onfocus: move |_| active.set(Some(label)),
                    onblur: move |_| close(),
                    onkeydown: move |event| {
                        if event.key() == Key::Escape {
                            close();
                        }
                    },
                }
                div {
                    id: "{detail_id}",
                    class: "host-capacity-detail",
                    "data-placement": placement,
                    style: cursor_style,
                    hidden: !expanded,
                    "{label} · {capacity.detail}"
                }
            }
            span { "{label}" }
        }
    }
}
