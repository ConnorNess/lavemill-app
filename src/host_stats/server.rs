use super::{Load, Readings, RefreshTime, Snapshot, VolumeUsage};
use dioxus::{fullstack::FullstackContext, prelude::ServerFnError};
use reqwest::{Client, Url};
use serde::{de::DeserializeOwned, Deserialize};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

const CACHE_TTL: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub(crate) enum Glances {
    Unconfigured,
    Invalid,
    Connected(Arc<Connection>),
}

pub(crate) struct Connection {
    http: Client,
    base: Url,
    volume_mount: Option<&'static str>,
    cache: Mutex<Option<(Instant, Snapshot)>>,
}

#[derive(Deserialize)]
struct Cpu {
    total: f64,
}

#[derive(Deserialize)]
struct Memory {
    percent: f64,
}

#[derive(Deserialize)]
struct Filesystem {
    mnt_point: String,
    #[serde(flatten)]
    usage: VolumeUsage,
}

pub(super) async fn member_snapshot() -> Result<Option<Snapshot>, ServerFnError> {
    crate::auth::require_member()?;
    let client = FullstackContext::current().and_then(|context| context.extension::<Glances>());
    match client {
        Some(client) => Ok(client.snapshot().await),
        None => Ok(None),
    }
}

impl Glances {
    pub(crate) fn configured(variable: &str, volume_mount: Option<&'static str>) -> Self {
        let setting = std::env::var(variable).unwrap_or_default();
        let base = setting.trim();
        if base.is_empty() {
            return Self::Unconfigured;
        }
        match Connection::new(base, volume_mount) {
            Some(connection) => Self::Connected(Arc::new(connection)),
            None => {
                eprintln!("Check the {variable} configuration.");
                Self::Invalid
            }
        }
    }

    async fn snapshot(&self) -> Option<Snapshot> {
        match self {
            Self::Unconfigured => None,
            Self::Invalid => Some(update_snapshot(Readings::default(), None)),
            Self::Connected(connection) => Some(connection.snapshot().await),
        }
    }
}

impl Connection {
    fn new(base: &str, volume_mount: Option<&'static str>) -> Option<Self> {
        let mut base = Url::parse(base).ok()?;
        if !matches!(base.scheme(), "http" | "https")
            || base.host().is_none()
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
        {
            return None;
        }
        base.path_segments_mut()
            .ok()?
            .pop_if_empty()
            .extend(["api", "4"]);
        let http = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(3))
            .build()
            .ok()?;
        Some(Self {
            http,
            base,
            volume_mount,
            cache: Mutex::new(None),
        })
    }

    async fn snapshot(&self) -> Snapshot {
        let mut cache = self.cache.lock().await;
        if let Some((checked, snapshot)) = cache.as_ref() {
            if checked.elapsed() < CACHE_TTL {
                return snapshot.clone();
            }
        }
        let (cpu, memory, load, uptime, volume) = tokio::join!(
            self.get::<Cpu>("cpu"),
            self.get::<Memory>("mem"),
            self.get::<Load>("load"),
            self.get::<String>("uptime"),
            self.volume_usage(),
        );
        let readings = Readings {
            cpu: cpu.map(|cpu| cpu.total).filter(valid_percent),
            memory: memory.map(|memory| memory.percent).filter(valid_percent),
            load: load.filter(|load| {
                [load.min1, load.min5, load.min15]
                    .into_iter()
                    .all(|value| value.is_finite() && value >= 0.0)
            }),
            uptime: uptime.filter(|uptime| !uptime.trim().is_empty()),
            volume,
        };
        let snapshot = update_snapshot(readings, cache.as_ref().map(|(_, snapshot)| snapshot));
        *cache = Some((Instant::now(), snapshot.clone()));
        snapshot
    }

    async fn volume_usage(&self) -> Option<VolumeUsage> {
        let mount = self.volume_mount?;
        let filesystems = self.get::<Vec<Filesystem>>("fs").await?;
        let usage = filesystems
            .into_iter()
            .find(|fs| fs.mnt_point == mount)?
            .usage;
        (usage.size > 0
            && usage.used <= usage.size
            && usage.free <= usage.size
            && valid_percent(&usage.percent))
        .then_some(usage)
    }

    async fn get<T: DeserializeOwned>(&self, plugin: &str) -> Option<T> {
        let mut url = self.base.clone();
        url.path_segments_mut().ok()?.push(plugin);
        let response = self.http.get(url).send().await.ok()?;
        if !response.status().is_success() {
            return None;
        }
        response.json().await.ok()
    }
}

fn valid_percent(value: &f64) -> bool {
    (0.0..=100.0).contains(value)
}

fn update_snapshot(readings: Readings, previous: Option<&Snapshot>) -> Snapshot {
    if readings.cpu.is_none()
        && readings.memory.is_none()
        && readings.load.is_none()
        && readings.uptime.is_none()
        && readings.volume.is_none()
    {
        return Snapshot {
            unreachable: true,
            ..previous.cloned().unwrap_or_default()
        };
    }
    let now = chrono::Utc::now();
    let zone = crate::household_time::time_zone().unwrap_or(chrono_tz::UTC);
    Snapshot {
        readings,
        refreshed: Some(RefreshTime {
            datetime: now.to_rfc3339(),
            display: now
                .with_timezone(&zone)
                .format("%d %b, %H:%M:%S %Z")
                .to_string(),
        }),
        unreachable: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };

    fn fixture(
        volume_mount: Option<&'static str>,
        responses: &'static [(&'static str, &'static str)],
    ) -> (Connection, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let mut connection = Connection::new(&format!("http://{address}"), volume_mount).unwrap();
        connection.http = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        let fixture = std::thread::spawn(move || {
            for stream in listener.incoming().take(responses.len()) {
                let mut stream = stream.unwrap();
                let mut reader = BufReader::new(&stream);
                let mut request = String::new();
                reader.read_line(&mut request).unwrap();
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).unwrap() == 0 || header == "\r\n" {
                        break;
                    }
                }
                let path = request.split_whitespace().nth(1).unwrap();
                let body = responses
                    .iter()
                    .find_map(|(plugin, body)| {
                        (path.strip_prefix("/api/4/") == Some(*plugin)).then_some(*body)
                    })
                    .unwrap_or_else(|| panic!("unexpected path {path}"));
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        (connection, fixture)
    }

    const HOST_RESPONSES: &[(&str, &str)] = &[
        ("cpu", r#"{"total":14.5,"cpucore":8}"#),
        ("mem", r#"{"percent":17.5}"#),
        (
            "load",
            r#"{"min1":0.11,"min5":1.25,"min15":9.0,"cpucore":8}"#,
        ),
        ("uptime", "invalid JSON"),
    ];

    #[tokio::test]
    async fn reads_plugins_independently_and_caches_a_stale_snapshot_on_outage() {
        let (connection, fixture) = fixture(None, HOST_RESPONSES);
        let current = connection.snapshot().await;
        fixture.join().unwrap();
        assert_eq!(current.readings.cpu, Some(14.5));
        assert_eq!(current.readings.memory, Some(17.5));
        let load = current.readings.load.as_ref().unwrap();
        assert_eq!(load.capacity(), Some(8));
        assert_eq!(load.display_average(load.min1), "0.11 (1.4%)");
        assert_eq!(load.display_average(load.min15), "9.00 (112.5%)");
        assert!(current.readings.uptime.is_none());
        assert!(!connection.snapshot().await.unreachable);
        connection.cache.lock().await.as_mut().unwrap().0 -= CACHE_TTL;
        let stale = connection.snapshot().await;
        assert!(stale.unreachable);
        assert_eq!(stale.readings.cpu, current.readings.cpu);
        assert_eq!(
            stale.refreshed.unwrap().datetime,
            current.refreshed.unwrap().datetime
        );
    }

    #[tokio::test]
    async fn synology_selects_the_exact_mount_and_an_outage_keeps_mint_available() {
        let (mint, mint_fixture) = fixture(None, HOST_RESPONSES);
        let (nas, nas_fixture) = fixture(
            Some("/mnt/volume1"),
            &[
                ("cpu", r#"{"total":25}"#),
                ("mem", r#"{"percent":50}"#),
                (
                    "load",
                    r#"{"min1":0.5,"min5":0.25,"min15":0.1,"cpucore":4}"#,
                ),
                ("uptime", r#""4 days, 8:00:00""#),
                (
                    "fs",
                    r#"[
                    {"mnt_point":"/","size":1000,"used":200,"free":800,"percent":20},
                    {"mnt_point":"/mnt/volume10","size":1000,"used":300,"free":700,"percent":30},
                    {"mnt_point":"/mnt/volume1","size":1000,"used":700,"free":300,"percent":70}
                ]"#,
                ),
            ],
        );
        let (original_mint, original_nas) = tokio::join!(mint.snapshot(), nas.snapshot());
        mint_fixture.join().unwrap();
        nas_fixture.join().unwrap();
        assert_eq!(original_mint.readings.cpu, Some(14.5));
        assert!(original_mint.readings.volume.is_none());
        assert_eq!(original_nas.readings.cpu, Some(25.0));
        let volume = original_nas.readings.volume.unwrap();
        assert_eq!(
            (volume.used, volume.free, volume.size, volume.percent),
            (700, 300, 1000, 70.0)
        );

        nas.cache.lock().await.as_mut().unwrap().0 -= CACHE_TTL;
        let (current_mint, stale_nas) = tokio::join!(mint.snapshot(), nas.snapshot());
        assert!(!current_mint.unreachable);
        assert_eq!(current_mint.readings.cpu, original_mint.readings.cpu);
        assert!(stale_nas.unreachable);
        assert_eq!(stale_nas.readings.volume.unwrap().used, volume.used);
        assert_eq!(
            stale_nas.refreshed.unwrap().datetime,
            original_nas.refreshed.unwrap().datetime
        );
    }

    #[tokio::test]
    async fn synology_keeps_host_readings_when_the_volume_is_missing() {
        let (nas, fixture) = fixture(
            Some("/mnt/volume1"),
            &[
                ("cpu", r#"{"total":25}"#),
                ("mem", r#"{"percent":50}"#),
                ("load", "null"),
                ("uptime", "null"),
                (
                    "fs",
                    r#"[{"mnt_point":"/mnt/volume10","size":1000,"used":300,"free":700,"percent":30}]"#,
                ),
            ],
        );
        let snapshot = nas.snapshot().await;
        fixture.join().unwrap();
        assert!(!snapshot.unreachable);
        assert_eq!(snapshot.readings.cpu, Some(25.0));
        assert!(snapshot.readings.volume.is_none());
    }
}
