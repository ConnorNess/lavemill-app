use dioxus::{html::point_interaction::InteractionLocation, prelude::*};
use serde::{Deserialize, Serialize};
use web_time::Instant;

#[cfg(feature = "server")]
pub(crate) mod server;
mod uptime;

#[derive(Clone, Default, Deserialize, Serialize)]
pub(crate) struct Readings {
    cpu: Option<f64>,
    memory: Option<f64>,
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

#[derive(Clone, Deserialize, PartialEq, Serialize)]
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

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
pub(crate) struct HostAvailability {
    pub(crate) mint: bool,
    pub(crate) synology: bool,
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
async fn host_stats_visibility() -> Result<HostAvailability, ServerFnError> {
    let member = crate::auth::require_member()?;
    let enabled: bool = crate::auth::server::run_blocking(move || {
        crate::auth::server::connection()?
            .query_row(
                "SELECT show_host_stats FROM users WHERE id = ?1",
                [member.id],
                |row| row.get(0),
            )
            .map_err(crate::accounts::database_error)
    })
    .await
    .map_err(ServerFnError::new)?;
    Ok(if enabled {
        dioxus::fullstack::FullstackContext::current()
            .and_then(|context| context.extension::<HostAvailability>())
            .unwrap_or_default()
    } else {
        HostAvailability::default()
    })
}

#[component]
pub(super) fn HomeHostStats() -> Element {
    let visibility = use_resource(host_stats_visibility);
    let visibility = visibility.read();
    let Some(Ok(hosts)) = visibility.as_ref() else {
        return rsx! {};
    };
    rsx! {
        div { class: "home-host-stats",
            if hosts.mint {
                HostPanel { host: Host::Mint }
            }
            if hosts.synology {
                HostPanel { host: Host::Synology }
            }
        }
    }
}

#[component]
pub(super) fn HostPanel(host: Host) -> Element {
    let (heading, heading_id) = host.heading();
    let snapshot = use_signal(|| None::<(Snapshot, Instant)>);
    let refresh_failed = use_signal(|| false);
    let introducing = use_signal(|| false);
    let active_capacity = use_signal(|| None::<&'static str>);
    #[cfg(target_arch = "wasm32")]
    use_future(move || {
        let mut snapshot = snapshot;
        let mut refresh_failed = refresh_failed;
        let mut introducing = introducing;
        async move {
            // Start the spinner's minimum display time alongside the first request.
            let mut initial_loading = Some(gloo_timers::future::TimeoutFuture::new(2_000));
            loop {
                let result = host.stats().await;
                let received_at = Instant::now();
                if let Some(timer) = initial_loading.take() {
                    timer.await;
                }
                match result {
                    Ok(Some(current)) => {
                        let readings = &current.readings;
                        if snapshot.peek().is_none()
                            && !*refresh_failed.peek()
                            && !current.unreachable
                            && (readings.cpu.is_some()
                                || readings.memory.is_some()
                                || readings.volume.is_some())
                        {
                            introducing.set(true);
                        }
                        let received_at = snapshot
                            .peek()
                            .as_ref()
                            .filter(|(previous, _)| previous.refreshed == current.refreshed)
                            .map_or(received_at, |(_, received_at)| *received_at);
                        snapshot.set(Some((current, received_at)));
                        refresh_failed.set(false);
                    }
                    Ok(None) | Err(_) => refresh_failed.set(true),
                }
                gloo_timers::future::TimeoutFuture::new(30_000).await;
            }
        }
    });
    #[cfg(target_arch = "wasm32")]
    use_effect(move || {
        if introducing() {
            let mut introducing = introducing;
            spawn(async move {
                let mut animation = document::eval(
                    r#"
                    const heading = await dioxus.recv();
                    try {
                        await window.lavemillIntroduceHostStats?.(heading);
                    } finally {
                        dioxus.send(true);
                    }
                    "#,
                );
                if animation.send(heading_id).is_ok() {
                    let _ = animation.recv::<bool>().await;
                }
                introducing.set(false);
            });
        }
    });

    let snapshot = snapshot.read();
    let snapshot = snapshot.as_ref();
    let loading = snapshot.is_none() && !refresh_failed();
    let unreachable = snapshot.is_some_and(|(current, _)| current.unreachable);
    let refreshed = snapshot.and_then(|(current, _)| current.refreshed.as_ref());
    let status = (unreachable || refresh_failed()).then(|| {
        let error = if unreachable {
            "Glances unreachable"
        } else {
            host.refresh_error()
        };
        if refreshed.is_some() {
            format!("{error} · Showing stale readings")
        } else {
            error.to_owned()
        }
    });
    let empty = Readings::default();
    let readings = snapshot.map_or(&empty, |(current, _)| &current.readings);
    let uptime = readings.uptime.as_deref();
    let timed_uptime = uptime
        .and_then(uptime::parse)
        .zip(snapshot.map(|(_, received_at)| *received_at));

    rsx! {
        section {
            class: "host-stats-panel surface-panel",
            aria_labelledby: heading_id,
            aria_busy: loading,
            "data-host-intro": if introducing() { Some("pending") } else { None },
            tabindex: "0",
            div { class: "host-stats-summary",
                crate::ui::Heading { id: heading_id, "{heading}" }
                dl {
                    class: "host-stats-readings",
                    title: refreshed.map(|time| format!("Last refreshed {}", time.display)),
                    dt { "Uptime" }
                    dd {
                        if let Some((seconds, received_at)) = timed_uptime {
                            uptime::Ticker { seconds, received_at }
                        } else if loading {
                            "Loading…"
                        } else {
                            "{uptime.unwrap_or(\"Unavailable\")}"
                        }
                    }
                }
            }
            div { class: "host-usage",
                if loading || introducing() {
                    div { class: "host-loading", aria_hidden: "true",
                        span { class: "host-loader" }
                    }
                }
                if !loading {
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
                }
            }
            // Keep the footer row in place while loading and refreshing so the
            // gauge area does not resize when a timestamp or status appears.
            div { class: "host-stats-meta",
                if let Some(message) = &status {
                    p { class: "host-stats-status", role: "status", title: "{message}", "{message}" }
                }
                if let Some(refreshed) = refreshed {
                    p { class: "host-stats-refresh",
                        "Last refreshed "
                        time { datetime: "{refreshed.datetime}", "{refreshed.display}" }
                    }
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
                span { class: "host-capacity-visual host-capacity-unavailable", title: "Unavailable",
                    span { aria_hidden: "true", "—" }
                    span { class: "sr-only", "Unavailable" }
                }
                span { "{label}" }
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
