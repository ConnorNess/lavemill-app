use super::{has_calendar_scope, CalendarClient, CalendarClients, ProviderError, Url};
use crate::{
    accounts::database_error,
    auth::server::{connection, run_blocking},
    calendar::{
        Agenda, AgendaDay, AgendaEntry, CalendarDay, CalendarViewData, CalendarViewEvent, Provider,
    },
    household_time,
};
use chrono::{
    DateTime, Datelike, Days, Months, NaiveDate, NaiveTime, TimeDelta, TimeZone, Timelike, Utc,
};
use chrono_tz::Tz;
use rusqlite::Connection;
use serde::Deserialize;
use std::time::Duration;
use tokio::task::JoinSet;

mod outlook;

use outlook::OutlookEvent;

struct SharedCalendar {
    provider: Provider,
    user: i64,
    first_name: String,
    id: String,
    token: Vec<u8>,
    connection_id: Vec<u8>,
}

#[derive(Clone, Copy)]
struct DateRange {
    zone: Tz,
    today: NaiveDate,
    first: NaiveDate,
    until: NaiveDate,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EventPage {
    #[serde(default)]
    items: Vec<CalendarEvent>,
    next_page_token: Option<String>,
}

#[derive(Deserialize)]
struct CalendarEvent {
    #[serde(skip)]
    first_name: String,
    summary: Option<String>,
    description: Option<String>,
    visibility: Option<String>,
    status: Option<String>,
    start: Option<EventTime>,
    end: Option<EventTime>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EventTime {
    date: Option<String>,
    date_time: Option<String>,
}

struct DatedEntry {
    day: NaiveDate,
    start: Option<DateTime<Tz>>,
    entry: AgendaEntry,
}

impl SharedCalendar {
    fn same_share(&self, current: &Self) -> bool {
        self.provider == current.provider
            && self.user == current.user
            && self.id == current.id
            && self.connection_id == current.connection_id
    }
}

struct SharedEvents {
    has_shared_calendars: bool,
    incomplete: bool,
    events: Vec<CalendarEvent>,
}

impl CalendarClients {
    fn has_calendar_provider(&self) -> bool {
        self.google.is_some() || self.outlook.is_some()
    }

    pub async fn today_agenda(&self) -> Result<Option<Agenda>, &'static str> {
        if !self.has_calendar_provider() {
            return Ok(None);
        }
        let zone = household_time::time_zone()?;
        let today = DateRange::day(zone, Utc::now().with_timezone(&zone).date_naive());
        Ok(Some(self.shared_events(today, false).await?.agenda(today)))
    }

    pub async fn calendar_view(
        &self,
        month: bool,
        date: Option<&str>,
    ) -> Result<CalendarViewData, &'static str> {
        let zone = household_time::time_zone()?;
        let today = Utc::now().with_timezone(&zone).date_naive();
        let anchor = date
            .and_then(|value| value.parse::<NaiveDate>().ok())
            .filter(|value| (1..=9998).contains(&value.year()))
            .unwrap_or(today);
        let period = ViewPeriod::new(zone, today, anchor, month);
        let mut view = period.data;
        view.configured = self.has_calendar_provider();
        if view.configured {
            let events = self.shared_events(period.range, true).await?;
            view.has_shared_calendars = events.has_shared_calendars;
            view.incomplete = events.incomplete;
            fill_view_days(&mut view.days, period.range, events.events);
        }
        Ok(view)
    }

    async fn shared_events(
        &self,
        range: DateRange,
        include_descriptions: bool,
    ) -> Result<SharedEvents, &'static str> {
        let (start, end) = range
            .bounds()
            .ok_or("Could not determine the calendar date range.")?;
        // Google's all-day query boundaries use each source calendar's time zone.
        // Include the largest possible offset difference and filter by date below.
        let start = (start - TimeDelta::hours(26)).to_rfc3339();
        let end = (end + TimeDelta::hours(26)).to_rfc3339();
        let sources = run_blocking(|| list_shared(&connection()?)).await?;
        let mut requests = JoinSet::new();
        for source in sources {
            let Some(client) = self.get(source.provider).cloned() else {
                continue;
            };
            let (start, end) = (start.clone(), end.clone());
            requests.spawn(async move {
                let result = tokio::time::timeout(
                    Duration::from_secs(10),
                    client.events_in_range(&source, &start, &end, include_descriptions),
                )
                .await
                .unwrap_or(Err(ProviderError::Unavailable));
                (source, result)
            });
        }
        let mut results = Vec::new();
        let mut incomplete = false;
        while let Some(result) = requests.join_next().await {
            match result {
                Ok(result) => results.push(result),
                Err(_) => incomplete = true,
            }
        }
        // Check sharing again after the providers respond so an in-flight request can
        // drop results for connections that were changed or disconnected.
        let mut current = run_blocking(|| list_shared(&connection()?)).await?;
        current.retain(|source| self.get(source.provider).is_some());
        let mut shared = collect_shared_events(current, results);
        shared.incomplete |= incomplete && shared.has_shared_calendars;
        Ok(shared)
    }
}

impl SharedEvents {
    fn agenda(self, range: DateRange) -> Agenda {
        let entries = self
            .events
            .into_iter()
            .filter_map(|event| range.agenda_entry(event))
            .collect();
        Agenda {
            has_shared_calendars: self.has_shared_calendars,
            incomplete: self.incomplete,
            days: range.group_entries(entries),
        }
    }
}

fn collect_shared_events(
    current: Vec<SharedCalendar>,
    mut results: Vec<(SharedCalendar, Result<Vec<CalendarEvent>, ProviderError>)>,
) -> SharedEvents {
    let mut events = Vec::new();
    let mut incomplete = false;
    for source in &current {
        match results
            .iter_mut()
            .find(|(queried, _)| queried.same_share(source))
        {
            Some((_, Ok(found))) => events.extend(found.drain(..).map(|mut event| {
                event.first_name.clone_from(&source.first_name);
                event
            })),
            _ => incomplete = true,
        }
    }
    SharedEvents {
        has_shared_calendars: !current.is_empty(),
        incomplete,
        events,
    }
}

#[cfg(test)]
fn assemble_agenda(
    range: DateRange,
    current: Vec<SharedCalendar>,
    results: Vec<(SharedCalendar, Result<Vec<CalendarEvent>, ProviderError>)>,
) -> Agenda {
    collect_shared_events(current, results).agenda(range)
}

impl CalendarClient {
    async fn events_in_range(
        &self,
        source: &SharedCalendar,
        start: &str,
        end: &str,
        include_descriptions: bool,
    ) -> Result<Vec<CalendarEvent>, ProviderError> {
        let access_token = self
            .access_token(source.user, &source.connection_id, &source.token)
            .await?;
        if source.provider == Provider::Outlook {
            let mut url = Url::parse("https://graph.microsoft.com/v1.0/me/calendars/")
                .expect("Graph calendar URL is valid");
            url.path_segments_mut()
                .expect("Graph supports path segments")
                .pop_if_empty()
                .push(&source.id)
                .push("calendarView");
            url.query_pairs_mut()
                .extend_pairs([("startDateTime", start), ("endDateTime", end)]);
            const OUTLOOK_EVENT_FIELDS: &str =
                "subject,sensitivity,isCancelled,isAllDay,start,end,originalStartTimeZone,originalEndTimeZone";
            let load_events = |with_body| {
                let mut url = url.clone();
                let mut fields = OUTLOOK_EVENT_FIELDS.to_owned();
                if with_body {
                    fields.push_str(",body");
                }
                url.query_pairs_mut().append_pair("$select", &fields);
                self.graph_collection::<OutlookEvent>(url, &access_token.value, with_body)
            };
            let scope = access_token.scope.as_deref();
            let with_body = include_descriptions
                && scope.is_none_or(|scope| has_calendar_scope(Provider::Outlook, scope));
            let events = match load_events(with_body).await {
                // The scope field is optional in a Microsoft refresh response. Try basic
                // fields when an older grant cannot load the body and omitted its scope.
                Err(_) if with_body && scope.is_none() => load_events(false).await?,
                result => result?,
            };
            return Ok(events
                .into_iter()
                .filter_map(OutlookEvent::normalize)
                .collect());
        }

        let mut url = Url::parse("https://www.googleapis.com/calendar/v3/calendars/")
            .expect("Google Calendar API URL is valid");
        url.path_segments_mut()
            .expect("Google Calendar URL supports path segments")
            .pop_if_empty()
            .push(&source.id)
            .push("events");
        let mut events = Vec::new();
        let mut page_token = None;
        let fields = if include_descriptions {
            "items(summary,description,visibility,status,start,end),nextPageToken"
        } else {
            "items(summary,visibility,status,start,end),nextPageToken"
        };
        loop {
            let mut request = self
                .0
                .http
                .get(url.clone())
                .bearer_auth(&access_token.value)
                .query(&[
                    ("timeMin", start),
                    ("timeMax", end),
                    ("singleEvents", "true"),
                    ("showDeleted", "false"),
                    ("fields", fields),
                ]);
            if let Some(token) = page_token {
                request = request.query(&[("pageToken", token)]);
            }
            let page: EventPage = request
                .send()
                .await
                .and_then(reqwest::Response::error_for_status)
                .map_err(|_| ProviderError::Unavailable)?
                .json()
                .await
                .map_err(|_| ProviderError::Unavailable)?;
            events.extend(page.items.into_iter().map(|mut event| {
                event.description = if event.is_private() {
                    None
                } else {
                    event.description.as_deref().and_then(google_description)
                };
                event
            }));
            page_token = page.next_page_token;
            if page_token.is_none() {
                return Ok(events);
            }
        }
    }
}

fn list_shared(db: &Connection) -> Result<Vec<SharedCalendar>, &'static str> {
    let mut statement = db
        .prepare(
            "SELECT c.user_id, c.calendar_id, c.refresh_token, c.id, c.provider = 'outlook', u.first_name
             FROM calendar_connections c JOIN users u ON u.id = c.user_id
             WHERE c.shared = 1",
        )
        .map_err(database_error)?;
    let rows = statement
        .query_map([], |row| {
            Ok(SharedCalendar {
                user: row.get(0)?,
                first_name: row.get(5)?,
                id: row.get(1)?,
                token: row.get(2)?,
                connection_id: row.get(3)?,
                provider: if row.get::<_, bool>(4)? {
                    Provider::Outlook
                } else {
                    Provider::Google
                },
            })
        })
        .map_err(database_error)?;
    rows.collect::<rusqlite::Result<_>>()
        .map_err(database_error)
}

impl CalendarEvent {
    fn is_private(&self) -> bool {
        matches!(self.visibility.as_deref(), Some("private" | "confidential"))
    }

    fn visible_title(&self) -> Option<String> {
        if self.status.as_deref() == Some("cancelled") {
            return None;
        }
        let title = if self.is_private() {
            None
        } else {
            self.summary
                .as_ref()
                .filter(|title| !title.trim().is_empty())
        };
        Some(title.cloned().unwrap_or_else(|| "Busy".to_owned()))
    }

    fn visible_description(&self) -> Option<&str> {
        if self.is_private() {
            return None;
        }
        let text = self.description.as_deref()?.trim();
        (!text.is_empty()).then_some(text)
    }
}

fn google_description(description: &str) -> Option<String> {
    if (description.contains('<') && description.contains('>'))
        || (description.contains('&') && description.contains(';'))
    {
        description_from_html(description)
    } else {
        Some(description.to_owned())
    }
}

fn description_from_html(description: &str) -> Option<String> {
    html2text::config::plain_no_decorate()
        .string_from_read(description.as_bytes(), description.len().max(8))
        .ok()
}

struct ViewPeriod {
    range: DateRange,
    data: CalendarViewData,
}

impl ViewPeriod {
    fn new(zone: Tz, today: NaiveDate, anchor: NaiveDate, month: bool) -> Self {
        let monday =
            |date: NaiveDate| date - Days::new(date.weekday().num_days_from_monday().into());
        let (first, until, previous, next, label) = if month {
            let month_start = anchor.with_day(1).expect("Every month has a first day");
            let next_month = month_start + Months::new(1);
            let month_end = next_month - Days::new(1);
            (
                monday(month_start),
                monday(month_end) + Days::new(7),
                anchor - Months::new(1),
                anchor + Months::new(1),
                month_start.format("%B %Y").to_string(),
            )
        } else {
            let first = monday(anchor);
            let last = first + Days::new(6);
            (
                first,
                last + Days::new(1),
                anchor - Days::new(7),
                anchor + Days::new(7),
                format!("{} -> {}", first.format("%-d %b"), last.format("%-d %b %Y")),
            )
        };
        let days = first
            .iter_days()
            .take_while(|day| *day < until)
            .map(|day| CalendarDay {
                date: day.to_string(),
                weekday: day.format("%a").to_string(),
                number: day.day(),
                label: day.format("%A %-d %B %Y").to_string(),
                outside_month: month && day.month() != anchor.month(),
                events: Vec::new(),
            })
            .collect();
        Self {
            range: DateRange {
                zone,
                today,
                first,
                until,
            },
            data: CalendarViewData {
                month,
                date: anchor.to_string(),
                today: today.to_string(),
                previous: previous.to_string(),
                next: next.to_string(),
                label,
                configured: false,
                has_shared_calendars: false,
                incomplete: false,
                days,
            },
        }
    }
}

fn fill_view_days(days: &mut [CalendarDay], range: DateRange, events: Vec<CalendarEvent>) {
    let minute = |time: DateTime<Tz>| time.num_seconds_from_midnight() / 60;
    for event in events {
        let Some(title) = event.visible_title() else {
            continue;
        };
        let description = event.visible_description().map(str::to_owned);
        let (Some(start), Some(end)) = (event.start, event.end) else {
            continue;
        };
        if let (Some(start), Some(end)) = (start.date, end.date) {
            let (Ok(start), Ok(end)) = (start.parse::<NaiveDate>(), end.parse::<NaiveDate>())
            else {
                continue;
            };
            if start >= end {
                continue;
            }
            let last = end - Days::new(1);
            let date = start.format("%-d %b %Y");
            let date_range = if start == last {
                format!("{date} (all day)")
            } else {
                format!("{date} to {} (all day)", last.format("%-d %b %Y"))
            };
            for day in start
                .max(range.first)
                .iter_days()
                .take_while(|day| *day < end.min(range.until))
            {
                let index = (day - range.first).num_days() as usize;
                days[index].events.push(CalendarViewEvent {
                    title: title.clone(),
                    first_name: event.first_name.clone(),
                    description: description.clone(),
                    when: "All day".into(),
                    date_range: date_range.clone(),
                    minutes: None,
                });
            }
        } else if let (Some(start), Some(end)) = (start.date_time, end.date_time) {
            let (Ok(start), Ok(end)) = (
                DateTime::parse_from_rfc3339(&start),
                DateTime::parse_from_rfc3339(&end),
            ) else {
                continue;
            };
            if end < start {
                continue;
            }
            let (start, end) = (
                start.with_timezone(&range.zone),
                end.with_timezone(&range.zone),
            );
            let start_label = start.format("%-d %b %Y, %H:%M %Z");
            let date_range = if start == end {
                start_label.to_string()
            } else if start.date_naive() == end.date_naive() && start.offset() == end.offset() {
                format!("{start_label} to {}", end.format("%H:%M %Z"))
            } else {
                format!("{start_label} to {}", end.format("%-d %b %Y, %H:%M %Z"))
            };
            for day in start
                .date_naive()
                .max(range.first)
                .iter_days()
                .take_while(|day| *day <= end.date_naive() && *day < range.until)
            {
                let starts_today = start.date_naive() == day;
                let ends_today = end.date_naive() == day;
                if !starts_today && ends_today && end.time() == NaiveTime::MIN {
                    continue;
                }
                let first = if starts_today { minute(start) } else { 0 };
                let until = if ends_today { minute(end) } else { 1440 };
                let when = match (starts_today, ends_today) {
                    (true, true) if start == end => start.format("%H:%M").to_string(),
                    (true, true) => format!("{}–{}", start.format("%H:%M"), end.format("%H:%M")),
                    (true, false) => format!("{} onward", start.format("%H:%M")),
                    (false, true) => format!("Until {}", end.format("%H:%M")),
                    (false, false) => "Continues all day".into(),
                };
                let index = (day - range.first).num_days() as usize;
                days[index].events.push(CalendarViewEvent {
                    title: title.clone(),
                    first_name: event.first_name.clone(),
                    description: description.clone(),
                    when,
                    date_range: date_range.clone(),
                    minutes: Some((first, until.max(first + 1))),
                });
            }
        }
    }
    for day in days {
        day.events
            .sort_by(|a, b| (a.minutes, &a.title).cmp(&(b.minutes, &b.title)));
    }
}

impl DateRange {
    fn day(zone: Tz, today: NaiveDate) -> Self {
        Self {
            zone,
            today,
            first: today,
            until: today + Days::new(1),
        }
    }

    fn bounds(self) -> Option<(DateTime<Tz>, DateTime<Tz>)> {
        let start = |date: NaiveDate| {
            let midnight = date.and_hms_opt(0, 0, 0)?;
            (0..=24 * 60).find_map(|minute| {
                self.zone
                    .from_local_datetime(&(midnight + TimeDelta::minutes(minute)))
                    .earliest()
            })
        };
        Some((start(self.first)?, start(self.until)?))
    }

    fn agenda_entry(self, event: CalendarEvent) -> Option<DatedEntry> {
        let title = event.visible_title()?;
        let (start, end) = (event.start?, event.end?);
        if let (Some(start), Some(end)) = (start.date, end.date) {
            let (start, end): (NaiveDate, NaiveDate) = (start.parse().ok()?, end.parse().ok()?);
            if start >= self.until || end <= self.first || start >= end {
                return None;
            }
            let last = end.pred_opt()?;
            let when = if last > start {
                format!("All day through {}", last.format("%-d %b"))
            } else {
                "All day".to_owned()
            };
            return Some(DatedEntry {
                day: start.max(self.first),
                start: None,
                entry: AgendaEntry {
                    title,
                    first_name: event.first_name,
                    when,
                },
            });
        }

        let start = DateTime::parse_from_rfc3339(start.date_time.as_deref()?)
            .ok()?
            .with_timezone(&self.zone);
        let end = DateTime::parse_from_rfc3339(end.date_time.as_deref()?)
            .ok()?
            .with_timezone(&self.zone);
        let day = start.date_naive().max(self.first);
        if day >= self.until
            || end < start
            || end.date_naive() < self.first
            || (end.date_naive() == self.first
                && end.time() == chrono::NaiveTime::MIN
                && start.date_naive() < self.first)
        {
            return None;
        }
        let when = if start.date_naive() < day {
            format!("Ends {}", end.format("%-d %b at %H:%M"))
        } else if end.date_naive() != day {
            format!(
                "{} to {}",
                start.format("%H:%M"),
                end.format("%-d %b at %H:%M")
            )
        } else if end == start {
            start.format("%H:%M").to_string()
        } else {
            format!("{}–{}", start.format("%H:%M"), end.format("%H:%M"))
        };
        Some(DatedEntry {
            day,
            start: Some(start),
            entry: AgendaEntry {
                title,
                first_name: event.first_name,
                when,
            },
        })
    }

    fn group_entries(self, mut entries: Vec<DatedEntry>) -> Vec<AgendaDay> {
        entries.sort_by(|a, b| {
            (a.day, a.start, &a.entry.title).cmp(&(b.day, b.start, &b.entry.title))
        });
        let mut days: Vec<AgendaDay> = Vec::new();
        for item in entries {
            let date = item.day.format("%-d %b").to_string();
            if let Some(day) = days.last_mut().filter(|day| day.date == date) {
                day.entries.push(item.entry);
            } else {
                let label = if item.day == self.today {
                    "Today".to_owned()
                } else {
                    item.day.format("%A").to_string()
                };
                days.push(AgendaDay {
                    date,
                    label,
                    entries: vec![item.entry],
                });
            }
        }
        days
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(value: &str) -> NaiveDate {
        value.parse().unwrap()
    }

    fn event(start: &str, end: &str, all_day: bool) -> CalendarEvent {
        let time = |value: &str| EventTime {
            date: all_day.then(|| value.to_owned()),
            date_time: (!all_day).then(|| value.to_owned()),
        };
        CalendarEvent {
            first_name: "Connor".into(),
            summary: Some("Family event".into()),
            description: None,
            visibility: None,
            status: Some("confirmed".into()),
            start: Some(time(start)),
            end: Some(time(end)),
        }
    }

    #[test]
    fn calendar_month_includes_leap_day_and_full_monday_first_weeks() {
        let zone = chrono_tz::Europe::London;
        let period = ViewPeriod::new(zone, date("2024-02-15"), date("2024-02-15"), true);
        assert_eq!(period.data.days.first().unwrap().date, "2024-01-29");
        assert_eq!(period.data.days.last().unwrap().date, "2024-03-03");
        assert!(period.data.days[0].outside_month);
        assert!(period
            .data
            .days
            .iter()
            .any(|day| day.date == "2024-02-29" && !day.outside_month));
        let december = ViewPeriod::new(zone, date("2024-02-15"), date("2024-12-31"), true);
        assert_eq!(december.data.next, "2025-01-31");
    }

    #[test]
    fn calendar_view_segments_overnight_events_and_preserves_privacy_on_dst_week() {
        let mut period = ViewPeriod::new(
            chrono_tz::Europe::London,
            date("2026-03-29"),
            date("2026-03-29"),
            false,
        );
        assert_eq!(period.data.label, "23 Mar -> 29 Mar 2026");
        let mut private = event("2026-03-28T23:30:00Z", "2026-03-29T02:00:00Z", false);
        private.visibility = Some("private".into());
        private.description = Some("Private provider description".into());
        let mut all_day = event("2026-03-28", "2026-03-30", true);
        all_day.description = google_description("<p>Bring <b>tea</b> &amp; cake.</p>");
        fill_view_days(&mut period.data.days, period.range, vec![private, all_day]);
        let weekend = &period.data.days[5..];
        assert_eq!(weekend[0].events[0].minutes, None);
        assert_eq!(weekend[0].events[1].minutes, Some((1410, 1440)));
        assert_eq!(weekend[1].events[1].minutes, Some((0, 180)));
        assert_eq!(weekend[1].events[1].title, "Busy");
        assert_eq!(
            weekend[1].events[1].date_range,
            "28 Mar 2026, 23:30 GMT to 29 Mar 2026, 03:00 BST"
        );
        assert_eq!(
            weekend[0].events[0].date_range,
            "28 Mar 2026 to 29 Mar 2026 (all day)"
        );
        assert_eq!(weekend[1].events[1].description, None);
        assert_eq!(weekend[0].events[0].first_name, "Connor");
        assert_eq!(
            weekend[0].events[0].description.as_deref(),
            Some("Bring tea & cake.")
        );
        assert!(period.data.days[0].events.is_empty());
    }

    #[test]
    fn home_agenda_includes_events_overlapping_today_across_dst() {
        let today = DateRange::day(chrono_tz::Europe::London, date("2026-03-29"));
        let (start, end) = today.bounds().unwrap();
        assert_eq!(start.to_rfc3339(), "2026-03-29T00:00:00+00:00");
        assert_eq!(end.to_rfc3339(), "2026-03-30T00:00:00+01:00");

        let mut private = event("2026-03-29T10:30:00Z", "2026-03-29T11:30:00Z", false);
        private.visibility = Some("private".into());
        let mut cancelled = event("2026-03-29", "2026-03-30", true);
        cancelled.status = Some("cancelled".into());
        let agenda = SharedEvents {
            has_shared_calendars: true,
            incomplete: false,
            events: vec![
                private,
                cancelled,
                event("2026-03-28", "2026-03-31", true),
                event("2026-03-28T23:30:00Z", "2026-03-29T02:00:00Z", false),
                event("2026-03-28", "2026-03-29", true),
                event("2026-03-30", "2026-03-31", true),
                event("2026-03-28T23:30:00Z", "2026-03-29T00:00:00Z", false),
                event("2026-03-29T23:00:00Z", "2026-03-30T01:00:00Z", false),
            ],
        }
        .agenda(today);
        let [day] = agenda.days.as_slice() else {
            panic!("expected a single agenda day")
        };
        assert_eq!(day.label, "Today");
        assert_eq!(day.date, "29 Mar");
        let entries: Vec<_> = day
            .entries
            .iter()
            .map(|entry| {
                (
                    entry.title.as_str(),
                    entry.first_name.as_str(),
                    entry.when.as_str(),
                )
            })
            .collect();
        assert_eq!(
            entries,
            [
                ("Family event", "Connor", "All day through 30 Mar"),
                ("Family event", "Connor", "Ends 29 Mar at 03:00"),
                ("Busy", "Connor", "11:30–12:30"),
            ]
        );
    }

    #[test]
    fn household_agenda_reads_only_calendars_that_are_currently_shared() {
        use crate::database;
        use rusqlite::params;
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("calendar.sqlite3");
        database::initialize(&path).unwrap();
        let db = database::open(&path).unwrap();
        for (user, calendar, shared) in [(1, "family", true), (2, "personal", false)] {
            db.execute(
                "INSERT INTO users (id, username, first_name, last_name, password_hash)
                 VALUES (?1, 'user' || ?1, 'Household', 'Member', 'unused')",
                [user],
            )
            .unwrap();
            db.execute(
                "INSERT INTO calendar_connections (user_id, refresh_token, calendar_id, shared, provider)
                 VALUES (?1, X'0102', ?2, ?3, 'google')",
                params![user, calendar, shared],
            )
            .unwrap();
        }
        let shared = list_shared(&db).unwrap();
        assert_eq!(shared.len(), 1);
        assert_eq!(shared[0].id, "family");
        assert_eq!(shared[0].first_name, "Household");
        assert!(
            crate::calendar_server::storage::set_shared(&db, "google", 1, "family", false).unwrap()
        );
        assert!(list_shared(&db).unwrap().is_empty());
    }

    #[test]
    fn shared_agenda_keeps_healthy_results_and_drops_unshared_or_replaced_connections() {
        let today = DateRange::day(chrono_tz::Europe::London, date("2026-03-29"));
        let source = |provider, generation, token| SharedCalendar {
            provider,
            user: 1,
            first_name: match provider {
                Provider::Google => "Sam".into(),
                Provider::Outlook => "Alex".into(),
            },
            id: "family".into(),
            token: vec![token],
            connection_id: vec![generation],
        };
        let family_event = || vec![event("2026-03-29", "2026-03-30", true)];
        let google = || source(Provider::Google, 1, 1);
        let outlook = || source(Provider::Outlook, 2, 1);
        let results = || {
            vec![
                (google(), Ok(family_event())),
                (outlook(), Ok(family_event())),
            ]
        };

        let agenda = assemble_agenda(today, vec![google(), outlook()], results());
        let names: Vec<_> = agenda.days[0]
            .entries
            .iter()
            .map(|entry| entry.first_name.as_str())
            .collect();
        assert_eq!(names, ["Sam", "Alex"]);
        assert!(!agenda.incomplete);

        let agenda = assemble_agenda(today, vec![google()], results());
        assert_eq!(agenda.days[0].entries.len(), 1);
        assert!(!agenda.incomplete);

        let rotated = source(Provider::Outlook, 2, 9);
        let agenda = assemble_agenda(today, vec![rotated], results());
        assert_eq!(agenda.days[0].entries.len(), 1);
        assert!(!agenda.incomplete);

        let reconnected = source(Provider::Outlook, 3, 9);
        let agenda = assemble_agenda(today, vec![google(), reconnected], results());
        assert_eq!(agenda.days[0].entries.len(), 1);
        assert!(agenda.incomplete);

        let agenda = assemble_agenda(
            today,
            vec![google(), outlook()],
            vec![
                (google(), Ok(family_event())),
                (outlook(), Err(ProviderError::Unavailable)),
            ],
        );
        assert_eq!(agenda.days[0].entries.len(), 1);
        assert!(agenda.incomplete);
    }
}
