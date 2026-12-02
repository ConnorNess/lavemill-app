use crate::ui::{
    set_dialog_open, Button, ButtonStyle, CardHeading, Dialog, DialogActions, Heading,
    HeadingLevel, Notice, NoticeKind, Panel, PanelStyle,
};
use crate::AppView;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

mod grid;
mod settings;

use grid::{MonthGrid, WeekGrid};
use settings::CalendarConnection;

const EVENT_DETAILS_DIALOG: &str = "calendar-event-details";

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Google,
    Outlook,
}

impl Provider {
    pub(crate) fn notice(self, code: &str) -> String {
        match self {
            Self::Google => code.into(),
            Self::Outlook => format!("outlook_{code}"),
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::Outlook => "outlook",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Google => "Google Calendar",
            Self::Outlook => "Outlook",
        }
    }
}

#[derive(Deserialize, Serialize)]
pub(crate) enum CalendarAction {
    Notice(String),
    Authorize(String),
}

type CalendarCommand = (Provider, &'static str, Vec<(&'static str, String)>);

#[derive(Clone, Copy)]
struct CalendarCommands {
    submit: Callback<CalendarCommand>,
    pending: Signal<bool>,
}

#[derive(Clone, Deserialize, Serialize)]
pub enum ConnectionStatus {
    Unavailable,
    Disconnected,
    Connected {
        selected: Option<String>,
        shared: bool,
        choices: CalendarChoices,
    },
}

#[derive(Clone, Deserialize, PartialEq, Serialize)]
pub enum CalendarChoices {
    Available(Vec<CalendarChoice>),
    Reconnect,
    Unavailable,
}

#[derive(Clone, Deserialize, PartialEq, Serialize)]
pub struct CalendarChoice {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Agenda {
    pub has_shared_calendars: bool,
    pub incomplete: bool,
    pub days: Vec<AgendaDay>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct AgendaDay {
    pub date: String,
    pub label: String,
    pub entries: Vec<AgendaEntry>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct AgendaEntry {
    pub title: String,
    pub first_name: String,
    pub when: String,
}

#[derive(Clone, Deserialize, PartialEq, Serialize)]
pub struct CalendarViewData {
    pub month: bool,
    pub date: String,
    pub today: String,
    pub previous: String,
    pub next: String,
    pub label: String,
    pub configured: bool,
    pub has_shared_calendars: bool,
    pub incomplete: bool,
    pub days: Vec<CalendarDay>,
}

#[derive(Clone, Deserialize, PartialEq, Serialize)]
pub struct CalendarDay {
    pub date: String,
    pub weekday: String,
    pub number: u32,
    pub label: String,
    pub outside_month: bool,
    pub events: Vec<CalendarViewEvent>,
}

#[derive(Clone, Deserialize, PartialEq, Serialize)]
pub struct CalendarViewEvent {
    pub title: String,
    pub first_name: String,
    pub description: Option<String>,
    pub when: String,
    pub date_range: String,
    pub minutes: Option<(u32, u32)>,
}

#[derive(Clone, Deserialize, Serialize)]
struct CalendarViewQuery {
    view: Option<String>,
    date: Option<String>,
}

#[get("/api/calendar/view?:query")]
async fn calendar_view(query: CalendarViewQuery) -> Result<CalendarViewData, ServerFnError> {
    let (_, clients) = calendar_context()?;
    clients
        .calendar_view(
            query.view.as_deref() == Some("month"),
            query.date.as_deref(),
        )
        .await
        .map_err(ServerFnError::new)
}

#[get("/api/calendar/connection")]
async fn connection_status() -> Result<ConnectionStatus, ServerFnError> {
    provider_status(Provider::Google).await
}

#[get("/api/calendar/outlook/connection")]
async fn outlook_status() -> Result<ConnectionStatus, ServerFnError> {
    provider_status(Provider::Outlook).await
}

#[cfg(feature = "server")]
async fn provider_status(provider: Provider) -> Result<ConnectionStatus, ServerFnError> {
    let (viewer, clients) = calendar_context()?;
    let Some(client) = clients.get(provider) else {
        return Ok(ConnectionStatus::Unavailable);
    };
    client.status(viewer.id).await.map_err(ServerFnError::new)
}

#[get("/api/calendar/agenda")]
async fn shared_agenda() -> Result<Option<Agenda>, ServerFnError> {
    let (_, clients) = calendar_context()?;
    clients.today_agenda().await.map_err(ServerFnError::new)
}

#[cfg(feature = "server")]
fn calendar_context() -> Result<
    (
        crate::auth::MemberViewer,
        crate::calendar_server::CalendarClients,
    ),
    ServerFnError,
> {
    let viewer = crate::auth::require_member()?;
    let context = dioxus::fullstack::FullstackContext::current()
        .ok_or_else(|| ServerFnError::new("Sign in to use Calendar."))?;
    let clients = context
        .extension()
        .ok_or_else(|| ServerFnError::new("Calendar is unavailable."))?;
    Ok((viewer, clients))
}

#[component]
pub fn CalendarNoAccess(show_preview: bool) -> Element {
    let icon = if show_preview { "calendar" } else { "lock" };
    rsx! {
        Panel { style: PanelStyle::Dashboard, class: "calendar-no-access", aria_labelledby: "calendar-title",
            CardHeading {
                icon,
                title: "Shared Calendar", id: "calendar-title", count: String::new(),
            }
            if show_preview {
                div { class: "card-body",
                    span { class: "activity-empty", "NO ACCESS" }
                }
            } else {
                span { class: "sr-only", "Guests cannot open the shared calendar." }
            }
        }
    }
}

#[component]
pub fn CalendarCard(show_preview: bool) -> Element {
    rsx! {
        crate::card_navigation::HomeCard {
            to: AppView::Calendar { view: None, date: None, notice: None },
            label: "Open shared calendar", heading: "calendar-title",
            icon: "calendar", title: "Shared Calendar", show_preview,
            CalendarCardPreview {}
        }
    }
}

#[component]
fn CalendarCardPreview() -> Element {
    let agenda = use_resource(shared_agenda);
    let agenda = agenda.read();
    rsx! {
        CardHeading {
            icon: "calendar",
            title: "Shared Calendar",
            id: "calendar-title",
            count: if agenda.is_some() { "Today" } else { "" },
        }
        div { class: "card-body agenda",
            match agenda.as_ref() {
                Some(Ok(Some(agenda))) => rsx! {
                    if agenda.incomplete {
                        Notice { kind: NoticeKind::Status, "Some shared calendars could not be loaded." }
                    }
                    if !agenda.has_shared_calendars {
                        p { "Your household hasn’t shared a calendar yet." }
                        crate::card_navigation::NavigationLink {
                            to: AppView::Calendar {
                                view: None,
                                date: None,
                                notice: Some("manage".into()),
                            },
                            "Connect a calendar"
                        }
                    } else if agenda.days.is_empty() && !agenda.incomplete {
                        p { "No shared events today." }
                    }
                    for day in &agenda.days {
                        section { key: "{day.date}", class: "agenda-group",
                            Heading { level: HeadingLevel::Subsection, class: "agenda-date",
                                "{day.label}"
                                span { "{day.date}" }
                            }
                            ul { class: "item-list",
                                for (index , entry) in day.entries.iter().enumerate() {
                                    li { key: "{index}", class: "agenda-row",
                                        span { class: "agenda-marker", aria_hidden: "true" }
                                        div { class: "row-copy",
                                            span { class: "row-title", "{entry.title}" }
                                            span { class: "row-note", "{entry.first_name}" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                },
                Some(Ok(None)) => rsx! {
                    p { "Calendar linking is unavailable on this server." }
                },
                Some(Err(_)) => rsx! {
                    Notice { kind: NoticeKind::Alert, "Could not load the shared calendar. Reload to try again." }
                },
                None => rsx! {
                    Notice { kind: NoticeKind::Status, "Loading the shared calendar…" }
                },
            }
        }
    }
}

#[component]
pub fn Calendar(view: Option<String>, date: Option<String>, notice: Option<String>) -> Element {
    let mut manage_open = use_signal(|| notice.is_some());
    let mut manage_toggling = use_signal(|| false);
    let mut command_notice = use_signal(|| None::<String>);
    let mut revision = use_signal(|| 0_u64);
    let mut pending = use_signal(|| false);
    let submit = Callback::new(move |(provider, action, fields): CalendarCommand| {
        if pending() {
            return;
        }
        pending.set(true);
        command_notice.set(None);
        spawn(async move {
            let fields: Vec<_> = fields
                .iter()
                .map(|(name, value)| (*name, value.as_str()))
                .collect();
            let path = format!("/calendar/{}/{action}", provider.key());
            match crate::auth::post_form::<CalendarAction>(&path, &fields).await {
                Ok(CalendarAction::Authorize(url)) => {
                    let launch = document::eval("window.location.assign(await dioxus.recv());");
                    if launch.send(url).is_ok() {
                        return;
                    }
                    command_notice.set(Some(provider.notice("failed")));
                }
                Ok(CalendarAction::Notice(notice)) => {
                    command_notice.set(Some(notice));
                    revision += 1;
                }
                Err(()) => command_notice.set(Some(provider.notice("failed"))),
            }
            pending.set(false);
        });
    });
    use_context_provider(|| CalendarCommands { submit, pending });
    let notice = command_notice().or(notice);
    let (notice_provider, notice) = match notice.as_deref() {
        Some(notice) if notice.starts_with("outlook_") => {
            (Provider::Outlook, notice.strip_prefix("outlook_"))
        }
        notice => (Provider::Google, notice),
    };
    let provider = notice_provider.label();
    let message = match notice {
        Some("connected") => Some(format!("{provider} connected.")),
        Some("disconnected") => Some(format!("{provider} disconnected.")),
        Some("cancelled") => Some(format!("{provider} connection was cancelled.")),
        Some("origin") => Some("Open Lavemill at its configured address and try again.".into()),
        Some("failed") => Some(format!(
            "Could not update the {provider} connection. Try again."
        )),
        Some("reconnect") => Some(format!("Reconnect {provider} to continue.")),
        Some("selected") => Some("Calendar selection saved.".into()),
        Some("shared") => Some("Calendar sharing is on.".into()),
        Some("unshared") => Some("Calendar sharing is off.".into()),
        Some("selection_failed") => {
            Some("Could not update your calendar selection. Reload and try again.".into())
        }
        _ => None,
    };
    rsx! {
        main { id: "main", class: "dashboard interior-page calendar-page", tabindex: "-1", "data-navigation-page": "/calendar",
            document::Title { "Lavemill - Calendar" }
            div { class: "calendar-heading",
                Heading { level: HeadingLevel::Page, "Calendar" }
                Button {
                    style: ButtonStyle::Secondary,
                    aria_expanded: manage_open(),
                    aria_controls: "calendar-connections",
                    onclick: move |_| {
                        if manage_toggling() {
                            return;
                        }
                        let open = !manage_open();
                        manage_toggling.set(true);
                        spawn(async move {
                            prepare_management_transition(open).await;
                            manage_open.set(open);
                            manage_toggling.set(false);
                        });
                    },
                    "Manage calendars"
                }
            }
            section {
                id: "calendar-connections",
                hidden: !manage_open(),
                aria_label: "Calendar connections",
                if manage_open() {
                    if let Some(message) = message {
                        Notice { kind: NoticeKind::Status, "{message}" }
                    }
                    div { class: "calendar-connections",
                        CalendarConnection { provider: Provider::Google, revision: revision() }
                        CalendarConnection { provider: Provider::Outlook, revision: revision() }
                    }
                    p { a { href: "/privacy", "Calendar privacy policy" } }
                }
            }
            div { id: "calendar-period-content",
                CalendarPeriod { view, date, revision: revision() }
            }
        }
    }
}

async fn prepare_management_transition(open: bool) {
    let mut browser = document::eval(
        r#"
        const open = await dioxus.recv();
        try { await window.lavemillPrepareCalendarManagement?.(open); }
        finally { dioxus.send(true); }
        "#,
    );
    if browser.send(open).is_ok() {
        let _ = browser.recv::<bool>().await;
    }
}

fn period_route(view: Option<String>, date: String) -> AppView {
    AppView::Calendar {
        view,
        date: Some(date),
        notice: None,
    }
}

impl CalendarViewData {
    fn mode(&self) -> &'static str {
        if self.month {
            "month"
        } else {
            "week"
        }
    }

    fn period_start(&self) -> &str {
        if self.month {
            self.date
                .rsplit_once('-')
                .map_or(&self.date, |(month, _)| month)
        } else {
            self.days.first().map_or(&self.date, |day| &day.date)
        }
    }
}

#[cfg(target_arch = "wasm32")]
async fn prepare_grid_transition(period: &CalendarViewData) {
    let mut browser = document::eval(
        r#"
        const [mode, period, dates] = await dioxus.recv();
        try { await window.lavemillPrepareCalendarGrid?.(mode, period, dates); }
        finally { dioxus.send(true); }
        "#,
    );
    let dates: Vec<_> = period.days.iter().map(|day| &day.date).collect();
    if browser
        .send((period.mode(), period.period_start(), dates))
        .is_ok()
    {
        let _ = browser.recv::<bool>().await;
    }
}

#[component]
fn CalendarPeriod(view: Option<String>, date: Option<String>, revision: u64) -> Element {
    let mut selected_day = use_signal(|| None::<String>);
    let mut selected_event = use_signal(|| None::<CalendarViewEvent>);
    let mut last_period = use_signal(|| (view.clone(), date.clone()));
    // Keep the displayed grid mounted while a new period loads so it can animate into place.
    let data = use_resource(use_reactive!(|(view, date, revision)| {
        let _ = revision;
        let period = (view.clone(), date.clone());
        if *last_period.peek() != period {
            selected_day.set(None);
            selected_event.set(None);
            last_period.set(period);
        }
        async move {
            let result = calendar_view(CalendarViewQuery { view, date }).await;
            #[cfg(target_arch = "wasm32")]
            if let Ok(period) = &result {
                prepare_grid_transition(period).await;
            }
            result
        }
    }));
    use_effect(move || {
        set_dialog_open(EVENT_DETAILS_DIALOG, selected_event.read().is_some());
    });
    let data = data.read();
    let Some(result) = data.as_ref() else {
        return rsx! {
            p { "Loading the shared calendar…" }
        };
    };
    let Ok(data) = result else {
        return rsx! {
            Notice { kind: NoticeKind::Alert, "Could not load the shared calendar. Reload to try again." }
        };
    };
    let selected = selected_day().unwrap_or_else(|| data.date.clone());
    let view = data.mode();
    rsx! {
        div { class: "calendar-toolbar",
            Heading { "{data.label}" }
            div { class: "calendar-toolbar-actions",
                nav { class: "calendar-nav", aria_label: "Calendar view",
                    crate::card_navigation::NavigationLink {
                        to: period_route(Some("week".into()), selected.clone()),
                        class: (!data.month).then_some("calendar-view-active"),
                        aria_label: Some(if data.month { "Week" } else { "Week (current view)" }),
                        "Week"
                    }
                    crate::card_navigation::NavigationLink {
                        to: period_route(Some("month".into()), selected.clone()),
                        class: data.month.then_some("calendar-view-active"),
                        aria_label: Some(if data.month { "Month (current view)" } else { "Month" }),
                        "Month"
                    }
                }
                nav { class: "calendar-nav", aria_label: "Calendar dates",
                    crate::card_navigation::NavigationLink { to: period_route(Some(view.into()), data.previous.clone()),
                        "Previous"
                    }
                    crate::card_navigation::NavigationLink { to: period_route(Some(view.into()), data.today.clone()),
                        "Today"
                    }
                    crate::card_navigation::NavigationLink { to: period_route(Some(view.into()), data.next.clone()),
                        "Next"
                    }
                }
            }
        }
        if data.incomplete {
            Notice { kind: NoticeKind::Status, "Some shared calendars could not be loaded." }
        }
        if !data.configured {
            p { class: "row-note", "Calendar linking is unavailable on this server." }
        } else if !data.has_shared_calendars {
            p { class: "row-note", "Your household hasn’t shared a calendar yet." }
        }
        div { id: "calendar-period-grid", "data-calendar-mode": view, "data-calendar-period": data.period_start(),
            if data.month {
                MonthGrid {
                    days: data.days.clone(),
                    today: data.today.clone(),
                    selected,
                    on_select: move |day| selected_day.set(Some(day)),
                    on_event: move |event| selected_event.set(Some(event)),
                }
            } else {
                WeekGrid {
                    days: data.days.clone(), today: data.today.clone(),
                    on_event: move |event| selected_event.set(Some(event)),
                }
            }
        }
        CalendarEventDetails { event: selected_event() }
    }
}

#[component]
fn CalendarEventDetails(event: Option<CalendarViewEvent>) -> Element {
    let title = event
        .as_ref()
        .map_or_else(String::new, |event| event.title.clone());
    rsx! {
        Dialog { id: EVENT_DETAILS_DIALOG, title, class: "calendar-event-dialog",
            if let Some(event) = event {
                p { class: "calendar-event-byline", "{event.first_name} · {event.date_range}" }
                if let Some(description) = event.description {
                    p { class: "calendar-event-description", "{description}" }
                }
            }
            DialogActions {
                Button { style: ButtonStyle::Secondary,
                    onclick: move |_| set_dialog_open(EVENT_DETAILS_DIALOG, false),
                    "Close"
                }
            }
        }
    }
}
