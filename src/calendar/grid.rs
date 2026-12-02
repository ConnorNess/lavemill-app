use super::{CalendarDay, CalendarViewEvent};
use crate::ui::{Button, Heading, HeadingLevel};
use dioxus::prelude::*;

#[component]
pub(super) fn MonthGrid(
    days: Vec<CalendarDay>,
    today: String,
    selected: String,
    on_select: EventHandler<String>,
    on_event: EventHandler<CalendarViewEvent>,
) -> Element {
    let selected_day = days.iter().find(|day| day.date == selected);
    rsx! {
        div { class: "calendar-month-frame surface-panel",
            role: "group",
            aria_label: "Month calendar",
            div { class: "calendar-month",
                for day in days.iter().take(7) {
                    div {
                        key: "heading-{day.weekday}",
                        class: "calendar-month-weekday",
                        "{day.weekday}"
                    }
                }
                for day in &days {
                    div {
                        key: "{day.date}",
                        class: if day.outside_month { "calendar-month-day calendar-outside-month" } else { "calendar-month-day" },
                        Button {
                            class: "calendar-month-day-select",
                            aria_current: if day.date == today { "date" } else { "false" },
                            aria_pressed: day.date == selected,
                            aria_controls: "calendar-day-events",
                            aria_label: "{day.label}, {day.events.len()} events",
                            onclick: {
                                let date = day.date.clone();
                                move |_| on_select.call(date.clone())
                            },
                            span { class: "calendar-month-number", "data-calendar-date": "{day.date}", "{day.number}" }
                        }
                        for (index , event) in day.events.iter().take(3).enumerate() {
                            EventButton { key: "{index}", class: "calendar-month-event",
                                event: event.clone(), on_event,
                            }
                        }
                        if day.events.len() > 3 {
                            span { class: "calendar-month-more", "+{day.events.len() - 3} more" }
                        }
                    }
                }
            }
        }
        if let Some(day) = selected_day {
            section {
                key: "{day.date}",
                id: "calendar-day-events",
                class: "calendar-day-details surface-panel",
                aria_labelledby: "calendar-day-title",
                Heading { level: HeadingLevel::Subsection, id: "calendar-day-title", "{day.label}" }
                if day.events.is_empty() {
                    p { class: "row-note", "No shared events on this day." }
                } else {
                    ul { class: "item-list",
                        for (index , event) in day.events.iter().enumerate() {
                            li { key: "{index}", class: "calendar-day-event",
                                EventButton { class: "calendar-day-event-button", event: event.clone(), on_event }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub(super) fn WeekGrid(
    days: Vec<CalendarDay>,
    today: String,
    on_event: EventHandler<CalendarViewEvent>,
) -> Element {
    rsx! {
        div {
            class: "calendar-week-scroll surface-panel",
            role: "region",
            aria_label: "Hourly week calendar",
            tabindex: "0",
            div { class: "calendar-week",
                div { class: "calendar-week-row calendar-week-head",
                    span {}
                    for day in &days {
                        Heading { level: HeadingLevel::Subsection,
                            key: "{day.date}",
                            aria_label: "{day.label}",
                            class: if day.date == today { "calendar-today" },
                            span { class: "calendar-date-label", "data-calendar-date": "{day.date}", "{day.weekday} {day.number}" }
                        }
                    }
                }
                div { class: "calendar-week-row calendar-all-day",
                    span { class: "calendar-all-day-label", "All day" }
                    for day in &days {
                        ul {
                            key: "{day.date}",
                            class: "item-list",
                            aria_label: "All-day events on {day.label}",
                            for (index , event) in day.events.iter().filter(|event| event.minutes.is_none()).enumerate() {
                                li { key: "{index}",
                                    EventButton { class: "calendar-all-day-event", event: event.clone(), on_event }
                                }
                            }
                        }
                    }
                }
                div { class: "calendar-week-row calendar-hours",
                    div { class: "calendar-hour-labels", aria_hidden: "true",
                        for hour in 0..24 {
                            div { key: "{hour}", "{hour:02}:00" }
                        }
                    }
                    for day in &days {
                        section {
                            key: "{day.date}",
                            class: "calendar-hour-column",
                            aria_label: "Timed events on {day.label}",
                            for (index , block) in scheduled_blocks(&day.events).into_iter().enumerate() {
                                EventButton {
                                    key: "{index}",
                                    class: "calendar-timed-event",
                                    style: block.style(),
                                    event: block.event.clone(), on_event,
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn EventButton(
    class: &'static str,
    style: Option<String>,
    event: CalendarViewEvent,
    on_event: EventHandler<CalendarViewEvent>,
) -> Element {
    rsx! {
        button {
            r#type: "button", class: "calendar-event-button {class}", style,
            aria_haspopup: "dialog",
            aria_label: "{event.title}, {event.first_name}, {event.when}",
            onclick: {
                let event = event.clone();
                move |_| on_event.call(event.clone())
            },
            span { class: "calendar-event-summary",
                strong { "{event.title}" }
                span { "· {event.first_name}" }
            }
            if let Some(description) = &event.description {
                span { class: "calendar-event-preview", "{description}" }
            }
        }
    }
}

struct ScheduledBlock<'a> {
    event: &'a CalendarViewEvent,
    start: u32,
    end: u32,
    lane: usize,
    lanes: usize,
}

impl ScheduledBlock<'_> {
    fn style(&self) -> String {
        let top = f64::from(self.start) / 14.4;
        let height = f64::from(self.end - self.start) / 14.4;
        let width = 100.0 / self.lanes as f64;
        let left = width * self.lane as f64;
        format!("top:{top:.3}%;height:{height:.3}%;left:{left:.3}%;width:{width:.3}%")
    }
}

fn scheduled_blocks(events: &[CalendarViewEvent]) -> Vec<ScheduledBlock<'_>> {
    let mut blocks: Vec<ScheduledBlock<'_>> = Vec::new();
    let mut lane_ends = Vec::new();
    let mut group_start = 0;
    let mut group_end = 0;
    for (event, (start, end)) in events
        .iter()
        .filter_map(|event| Some((event, event.minutes?)))
    {
        // Leave room for the summary and one line of description at the week grid's hour height.
        let end = end.max(start + 42).min(1440);
        if start >= group_end {
            for block in &mut blocks[group_start..] {
                block.lanes = lane_ends.len();
            }
            group_start = blocks.len();
            lane_ends.clear();
        }
        let lane = lane_ends
            .iter()
            .position(|until| *until <= start)
            .unwrap_or(lane_ends.len());
        if lane == lane_ends.len() {
            lane_ends.push(end);
        } else {
            lane_ends[lane] = end;
        }
        group_end = group_end.max(end);
        blocks.push(ScheduledBlock {
            event,
            start,
            end,
            lane,
            lanes: 1,
        });
    }
    for block in &mut blocks[group_start..] {
        block.lanes = lane_ends.len();
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn week_grid_gives_overlapping_events_separate_lanes() {
        let event = |start, end| CalendarViewEvent {
            minutes: Some((start, end)),
            title: "Event".into(),
            first_name: "Sam".into(),
            description: None,
            when: String::new(),
            date_range: String::new(),
        };
        let events = [
            event(540, 630),
            event(570, 600),
            event(600, 660),
            event(720, 750),
        ];
        let placement: Vec<_> = scheduled_blocks(&events)
            .iter()
            .map(|block| (block.lane, block.lanes))
            .collect();
        assert_eq!(placement, [(0, 3), (1, 3), (2, 3), (0, 1)]);
    }
}
