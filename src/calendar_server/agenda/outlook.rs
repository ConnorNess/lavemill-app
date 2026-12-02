use super::{description_from_html, CalendarEvent, EventTime};
use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use chrono_tz::Tz;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct OutlookEvent {
    subject: Option<String>,
    body: Option<OutlookBody>,
    sensitivity: Option<String>,
    is_cancelled: bool,
    is_all_day: bool,
    start: Option<OutlookTime>,
    end: Option<OutlookTime>,
    original_start_time_zone: Option<String>,
    original_end_time_zone: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OutlookBody {
    content_type: String,
    content: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OutlookTime {
    date_time: String,
    time_zone: String,
}

impl OutlookEvent {
    pub(super) fn normalize(self) -> Option<CalendarEvent> {
        if self.is_cancelled {
            return None;
        }
        let start = self.start?.utc()?;
        let end = self.end?.utc()?;
        let normalize_time = |time: DateTime<Utc>, original_zone: Option<&str>| {
            if self.is_all_day {
                Some(EventTime {
                    date: Some(outlook_date(time, original_zone)?.to_string()),
                    date_time: None,
                })
            } else {
                Some(EventTime {
                    date: None,
                    date_time: Some(time.to_rfc3339()),
                })
            }
        };
        let private = self.sensitivity.as_deref() != Some("normal");
        let description = if private {
            None
        } else {
            self.body.and_then(|body| match body.content_type.as_str() {
                "text" => Some(body.content),
                "html" => description_from_html(&body.content),
                _ => None,
            })
        };
        Some(CalendarEvent {
            first_name: String::new(),
            summary: self.subject,
            description,
            visibility: private.then(|| "private".into()),
            status: None,
            start: Some(normalize_time(
                start,
                self.original_start_time_zone.as_deref(),
            )?),
            end: Some(normalize_time(
                end,
                self.original_end_time_zone
                    .as_deref()
                    .or(self.original_start_time_zone.as_deref()),
            )?),
        })
    }
}

impl OutlookTime {
    fn utc(self) -> Option<DateTime<Utc>> {
        if let Ok(with_offset) = DateTime::parse_from_rfc3339(&self.date_time) {
            return Some(with_offset.with_timezone(&Utc));
        }
        if !self.time_zone.eq_ignore_ascii_case("UTC") {
            return None;
        }
        NaiveDateTime::parse_from_str(&self.date_time, "%Y-%m-%dT%H:%M:%S%.f")
            .ok()
            .map(|time| time.and_utc())
    }
}

fn outlook_date(utc: DateTime<Utc>, original_zone: Option<&str>) -> Option<NaiveDate> {
    if utc.time() == NaiveTime::MIN {
        return Some(utc.date_naive());
    }
    let zone = original_zone?;
    let zone = zone.parse::<Tz>().ok().or_else(|| {
        include_str!("../windows_zones.tsv")
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .find(|(name, _)| name.eq_ignore_ascii_case(zone))
            .and_then(|(_, iana)| iana.parse().ok())
    })?;
    Some(utc.with_timezone(&zone).date_naive())
}

#[cfg(test)]
mod tests {
    use super::super::DateRange;
    use super::*;

    fn date(value: &str) -> NaiveDate {
        value.parse().unwrap()
    }

    #[test]
    fn outlook_events_preserve_all_day_dates_and_redact_sensitive_subjects() {
        let today = DateRange::day(chrono_tz::Europe::London, date("2026-03-29"));
        let outlook_time = |date_time: &str| OutlookTime {
            date_time: date_time.to_owned(),
            time_zone: "UTC".into(),
        };
        let mut event = OutlookEvent {
            subject: Some("Personal plans".into()),
            body: Some(OutlookBody {
                content_type: "text".into(),
                content: "Sensitive description".into(),
            }),
            sensitivity: Some("personal".into()),
            is_cancelled: false,
            is_all_day: true,
            start: Some(outlook_time("2026-03-28T23:00:00.0000000")),
            end: Some(outlook_time("2026-03-29T22:00:00.0000000")),
            original_start_time_zone: Some("W. Europe Standard Time".into()),
            original_end_time_zone: Some("W. Europe Standard Time".into()),
        };
        let normalized = event.normalize().unwrap();
        assert_eq!(normalized.description, None);
        let entry = today.agenda_entry(normalized).unwrap();
        assert_eq!(entry.day, date("2026-03-29"));
        assert_eq!(entry.entry.title, "Busy");
        assert_eq!(entry.entry.when, "All day");

        event = OutlookEvent {
            subject: Some("Recurring appointment".into()),
            body: Some(OutlookBody {
                content_type: "text".into(),
                content: "First line\nSecond line with literal <text>".into(),
            }),
            sensitivity: Some("normal".into()),
            is_cancelled: false,
            is_all_day: false,
            start: Some(outlook_time("2026-03-29T10:00:00.0000000")),
            end: Some(outlook_time("2026-03-29T11:00:00.0000000")),
            original_start_time_zone: None,
            original_end_time_zone: None,
        };
        let normalized = event.normalize().unwrap();
        assert_eq!(
            normalized.visible_description(),
            Some("First line\nSecond line with literal <text>")
        );
        let entry = today.agenda_entry(normalized).unwrap();
        assert_eq!(entry.entry.title, "Recurring appointment");
        assert_eq!(entry.entry.when, "11:00–12:00");
    }
}
