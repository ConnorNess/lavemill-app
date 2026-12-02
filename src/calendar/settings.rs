use super::{
    connection_status, outlook_status, CalendarChoices, CalendarCommands, ConnectionStatus,
    Provider,
};
use crate::ui::{Button, ButtonStyle, Heading, Notice, NoticeKind, Panel};
use dioxus::prelude::*;

#[component]
pub(super) fn CalendarConnection(provider: Provider, revision: u64) -> Element {
    let commands = use_context::<CalendarCommands>();
    let status = use_resource(use_reactive!(|(revision,)| async move {
        let _ = revision;
        match provider {
            Provider::Google => connection_status().await,
            Provider::Outlook => outlook_status().await,
        }
    }));
    let status = status.read();
    let name = provider.label();
    rsx! {
        Panel { class: "add-task-panel calendar-settings",
            Heading { "{name}" }
            match status.as_ref() {
                Some(Ok(ConnectionStatus::Connected { selected, shared, choices })) => {
                    rsx! {
                        CalendarSharing {
                            provider,
                            selected: selected.clone(),
                            shared: *shared,
                            choices: choices.clone(),
                        }
                        ConnectButton { provider, reconnect: true }
                        form { method: "post", onsubmit: move |event| {
                            event.prevent_default();
                            commands.submit.call((provider, "disconnect", Vec::new()));
                        },
                            Button { style: ButtonStyle::Quiet, submit: true, disabled: (commands.pending)(), "Disconnect {name}" }
                        }
                    }
                }
                Some(Ok(ConnectionStatus::Disconnected)) => rsx! {
                    ConnectButton { provider, reconnect: false }
                },
                Some(Ok(ConnectionStatus::Unavailable)) => rsx! {
                    p { "{name} linking is unavailable on this server." }
                },
                Some(Err(_)) => rsx! {
                    Notice { kind: NoticeKind::Alert, "Could not check your calendar connection. Reload to try again." }
                },
                None => rsx! {
                    p { "Checking your calendar connection…" }
                },
            }
        }
    }
}

#[component]
fn CalendarSharing(
    provider: Provider,
    selected: Option<String>,
    shared: bool,
    choices: CalendarChoices,
) -> Element {
    let commands = use_context::<CalendarCommands>();
    let name = provider.label();
    let key = provider.key();
    let (selected_is_available, share_status) = match &choices {
        CalendarChoices::Available(calendars) => {
            let exists = calendars
                .iter()
                .any(|calendar| Some(&calendar.id) == selected.as_ref());
            (
                exists,
                if selected.is_some() && !exists {
                    Some("Your selected calendar is no longer available.".to_owned())
                } else {
                    None
                },
            )
        }
        CalendarChoices::Reconnect => (
            false,
            Some(format!("Reconnect {name} to access your calendars.")),
        ),
        CalendarChoices::Unavailable => (
            false,
            Some(format!(
                "Could not load your calendars from {name}. Reload to try again."
            )),
        ),
    };
    rsx! {
        if let Some(message) = share_status {
            Notice { kind: NoticeKind::Status, "{message}" }
        }
        if let CalendarChoices::Available(calendars) = choices {
            if calendars.is_empty() {
                p { "There are no readable calendars on this account." }
            } else {
                form { method: "post", onsubmit: move |event| {
                    event.prevent_default();
                    commands.submit.call((provider, "select", vec![("calendar_id", crate::auth::form_field(&event, "calendar_id"))]));
                },
                    crate::ui::NativeSelectField {
                        id: "selected-calendar-{key}", label: "Calendar", name: "calendar_id",
                        value: selected.clone().filter(|_| selected_is_available),
                        options: calendars.into_iter().map(|calendar| (calendar.id, calendar.name)).collect(),
                        placeholder: "Choose a calendar", required: true,
                    }
                    Button { style: ButtonStyle::Primary, submit: true, disabled: (commands.pending)(), "Save calendar selection" }
                }
            }
        }
        if let Some(id) = selected.filter(|_| shared || selected_is_available) {
            form { method: "post", onsubmit: move |event| {
                event.prevent_default();
                commands.submit.call((provider, "share", vec![
                    ("calendar_id", crate::auth::form_field(&event, "calendar_id")),
                    ("shared", (!shared).to_string()),
                ]));
            },
                input { r#type: "hidden", name: "calendar_id", value: "{id}" }
                if shared {
                    p { "This calendar is shared with your household." }
                    Button {
                        style: ButtonStyle::Quiet,
                        submit: true,
                        name: "shared",
                        value: "false",
                        disabled: (commands.pending)(),
                        "Stop sharing"
                    }
                } else {
                    p {
                        "Share this calendar to show event titles, times, and available descriptions to signed-in household members. Events marked private appear as Busy."
                    }
                    Button {
                        style: ButtonStyle::Primary,
                        submit: true,
                        name: "shared",
                        value: "true",
                        disabled: (commands.pending)(),
                        "Share with household"
                    }
                }
            }
        }
    }
}

#[component]
fn ConnectButton(provider: Provider, reconnect: bool) -> Element {
    let commands = use_context::<CalendarCommands>();
    let action = if reconnect { "Reconnect" } else { "Connect" };
    let name = provider.label();
    rsx! {
        form { method: "post", onsubmit: move |event| {
            event.prevent_default();
            commands.submit.call((provider, "connect", Vec::new()));
        },
            Button { style: ButtonStyle::Primary, submit: true, disabled: (commands.pending)(), "{action} {name}" }
        }
    }
}
