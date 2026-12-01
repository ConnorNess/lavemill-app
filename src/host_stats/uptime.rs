use dioxus::prelude::*;
use web_time::Instant;

const SECONDS_PER_DAY: u64 = 86_400;

pub(super) fn parse(value: &str) -> Option<u64> {
    let value = value.trim();
    let (days, clock) = match value.split_once(", ") {
        Some((days, clock)) => {
            let days = days
                .strip_suffix(" days")
                .or_else(|| days.strip_suffix(" day"))?;
            (days.parse::<u64>().ok()?, clock)
        }
        None => (0, value),
    };
    let (hours, rest) = clock.split_once(':')?;
    let (minutes, seconds) = rest.split_once(':')?;
    let (seconds, fraction) = seconds.split_once('.').unwrap_or((seconds, "0"));
    if fraction.is_empty() || !fraction.bytes().all(|digit| digit.is_ascii_digit()) {
        return None;
    }
    let hours = hours.parse::<u64>().ok()?;
    let minutes = minutes.parse::<u64>().ok()?;
    let seconds = seconds.parse::<u64>().ok()?;
    if hours >= 24 || minutes >= 60 || seconds >= 60 {
        return None;
    }
    days.checked_mul(SECONDS_PER_DAY)?
        .checked_add(hours * 3_600 + minutes * 60 + seconds)
}

fn format(seconds: u64) -> String {
    let days = seconds / SECONDS_PER_DAY;
    let hours = seconds / 3_600 % 24;
    let minutes = seconds / 60 % 60;
    let seconds = seconds % 60;
    match days {
        0 => format!("{hours}:{minutes:02}:{seconds:02}"),
        1 => format!("1 day, {hours}:{minutes:02}:{seconds:02}"),
        _ => format!("{days} days, {hours}:{minutes:02}:{seconds:02}"),
    }
}

#[component]
pub(super) fn Ticker(seconds: u64, received_at: Instant) -> Element {
    let tick = use_signal(Instant::now);
    #[cfg(target_arch = "wasm32")]
    use_future(move || {
        let mut tick = tick;
        async move {
            loop {
                gloo_timers::future::TimeoutFuture::new(1_000).await;
                tick.set(Instant::now());
            }
        }
    });

    let elapsed = tick().saturating_duration_since(received_at).as_secs();
    let uptime = format(seconds.saturating_add(elapsed));
    rsx! { "{uptime}" }
}

#[cfg(test)]
mod tests {
    use super::{format, parse};

    #[test]
    fn reads_glances_uptime_with_optional_days_and_fractional_seconds() {
        assert_eq!(parse("0:00:42"), Some(42));
        assert_eq!(parse("1 day, 0:00:05"), Some(86_405));
        assert_eq!(parse("4 days, 8:00:00.500000"), Some(374_400));
    }

    #[test]
    fn rejects_readings_that_cannot_be_ticked() {
        for value in [
            "Three days",
            "0:00:60",
            "24:00:00",
            "0:00:01.invalid",
            "0:00:01.",
            "18446744073709551615 days, 0:00:00",
        ] {
            assert_eq!(parse(value), None, "{value}");
        }
    }

    #[test]
    fn formats_the_rollover_to_one_day_and_then_multiple_days() {
        assert_eq!(format(86_399), "23:59:59");
        assert_eq!(format(86_400), "1 day, 0:00:00");
        assert_eq!(format(172_801), "2 days, 0:00:01");
    }
}
