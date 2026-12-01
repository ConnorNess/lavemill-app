use super::AppView;
use crate::ui::{
    Button, ButtonStyle, CardHeading, Checkbox, CountBadge, FieldStyle, Heading, HeadingLevel,
    InputKind, Notice, NoticeKind, Panel, TextArea, TextField,
};
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

mod editor;
mod fields;

use editor::EditableTaskRow;
use fields::{MemberSelect, RepeatSelect};

#[derive(Clone, Deserialize, PartialEq, Serialize)]
pub(crate) struct Task {
    pub id: i64,
    pub title: String,
    pub description: Option<String>,
    pub due: String,
    pub reporter: String,
    pub assignee_id: Option<i64>,
    pub assignee: Option<String>,
    pub assignee_first_name: Option<String>,
    pub status: String,
    pub can_reopen: bool,
    pub recurrence: Option<Recurrence>,
}

#[derive(Clone, Deserialize, PartialEq, Serialize)]
pub(crate) struct Recurrence {
    pub frequency: Repeat,
    pub usual_assignee_id: Option<i64>,
}

#[derive(Clone, Deserialize, PartialEq, Serialize)]
pub(crate) struct Member {
    pub id: i64,
    pub name: String,
}

#[derive(Clone, Deserialize, PartialEq, Serialize)]
pub(crate) struct Tasks {
    pub today: String,
    pub tasks: Vec<Task>,
    pub members: Vec<Member>,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Serialize)]
pub(crate) enum Repeat {
    Once,
    Daily,
    Weekly,
    Monthly,
}

impl Repeat {
    pub(crate) fn value(self) -> &'static str {
        match self {
            Self::Once => "once",
            Self::Daily => "daily",
            Self::Weekly => "weekly",
            Self::Monthly => "monthly",
        }
    }

    pub(crate) fn from_frequency(value: &str) -> Self {
        match value {
            "daily" => Self::Daily,
            "weekly" => Self::Weekly,
            "monthly" => Self::Monthly,
            _ => Self::Once,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Once => "Once",
            Self::Daily => "Daily",
            Self::Weekly => "Weekly",
            Self::Monthly => "Monthly",
        }
    }
}

#[derive(Deserialize, Serialize)]
pub(crate) enum Change {
    Create {
        title: String,
        description: String,
        due: String,
        assignee: Option<i64>,
        repeat: Repeat,
    },
    EditRepeat {
        id: i64,
        title: String,
        description: String,
        due: String,
        assignee: Option<i64>,
        repeat: Repeat,
    },
    DeleteRepeat {
        id: i64,
    },
    Rename {
        id: i64,
        title: String,
    },
    Describe {
        id: i64,
        description: String,
    },
    Assign {
        id: i64,
        assignee: Option<i64>,
    },
    Complete {
        id: i64,
    },
    Reopen {
        id: i64,
    },
}

#[get("/api/todos")]
async fn list_tasks() -> Result<Tasks, ServerFnError> {
    let viewer = crate::auth::require_viewer()?;
    crate::auth::server::run_blocking(move || {
        let today = crate::todo_storage::household_date()?;
        let mut db = crate::auth::server::connection()?;
        match viewer {
            crate::auth::Viewer::Member(_) => crate::todo_storage::list(&mut db, today),
            crate::auth::Viewer::Guest => crate::todo_storage::snapshot(&db, today),
        }
    })
    .await
    .map_err(ServerFnError::new)
}

#[post("/api/todos/change")]
async fn change_task(change: Change) -> Result<Option<String>, ServerFnError> {
    let actor = crate::auth::require_member()?.id;
    let result = crate::auth::server::run_blocking(move || {
        let today = crate::todo_storage::household_date()?;
        crate::todo_storage::apply(
            &mut crate::auth::server::connection()?,
            today,
            actor,
            change,
        )
    })
    .await;
    Ok(result.err().map(str::to_owned))
}

async fn save(change: Change) -> Result<(), String> {
    match change_task(change).await {
        Ok(None) => Ok(()),
        Ok(Some(message)) => Err(message),
        Err(_) => Err("Could not save the task. Try again.".into()),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Group {
    Overdue,
    Today,
    Upcoming,
    Completed,
    Failed,
}

impl Group {
    fn title(self) -> &'static str {
        match self {
            Self::Overdue => "Overdue",
            Self::Today => "Today",
            Self::Upcoming => "Upcoming",
            Self::Completed => "Completed",
            Self::Failed => "Failed",
        }
    }

    fn contains(self, task: &Task, today: &str) -> bool {
        match self {
            Self::Completed => task.status == "completed",
            Self::Failed => task.status == "failed",
            Self::Overdue => task.status == "open" && task.due.as_str() < today,
            Self::Today => task.status == "open" && task.due == today,
            Self::Upcoming => task.status == "open" && task.due.as_str() > today,
        }
    }
}

fn home_tasks(data: &Tasks) -> Vec<&Task> {
    let mut tasks: Vec<_> = data
        .tasks
        .iter()
        .filter(|task| {
            Group::Overdue.contains(task, &data.today)
                || (task.due == data.today && matches!(task.status.as_str(), "open" | "completed"))
        })
        .collect();
    tasks.sort_by_key(|task| task.status == "completed");
    tasks
}

#[cfg(test)]
#[test]
fn home_tasks_show_today_and_open_overdue_items() {
    let task = |id, due: &str, status: &str| Task {
        id,
        title: String::new(),
        description: None,
        due: due.into(),
        reporter: String::new(),
        assignee_id: None,
        assignee: None,
        assignee_first_name: None,
        status: status.into(),
        can_reopen: false,
        recurrence: None,
    };
    let mut data = Tasks {
        today: "2026-12-01".into(),
        tasks: vec![
            task(1, "2026-11-30", "open"),
            task(2, "2026-11-30", "completed"),
            task(3, "2026-11-30", "failed"),
            task(4, "2026-12-01", "completed"),
            task(5, "2026-12-01", "open"),
            task(6, "2026-12-02", "open"),
        ],
        members: Vec::new(),
    };
    let visible_ids = |data: &Tasks| {
        home_tasks(data)
            .iter()
            .map(|task| task.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(visible_ids(&data), [1, 5, 4]);
    data.tasks[0].status = "completed".into();
    assert_eq!(visible_ids(&data), [5, 4]);
}

#[component]
pub(super) fn TasksCard(show_preview: bool) -> Element {
    rsx! {
        crate::card_navigation::HomeCard {
            to: AppView::Todos {}, label: "Open to-dos", heading: "tasks-title",
            icon: "tasks", title: "To-dos", show_preview, scrollable: show_preview,
            TasksCardPreview {}
        }
    }
}

#[component]
fn TasksCardPreview() -> Element {
    let data = use_resource(list_tasks);
    let mut refreshed = use_signal(|| None::<Tasks>);
    let mut pending = use_signal(|| false);
    let mut refresh_failed = use_signal(|| false);
    let mut error = use_signal(String::new);
    let mut failed_checkbox = use_signal(|| (None::<i64>, 0));
    let result = data.read();
    let refreshed_data = refreshed.read();
    let current = refreshed_data
        .as_ref()
        .or_else(|| result.as_ref()?.as_ref().ok());
    let tasks = current.map(home_tasks).unwrap_or_default();
    let open = tasks.iter().filter(|task| task.status == "open").count();
    let toggle = Callback::new(move |(id, checked): (i64, bool)| {
        if pending() || refresh_failed() {
            return;
        }
        pending.set(true);
        error.set(String::new());
        spawn(async move {
            let change = if checked {
                Change::Complete { id }
            } else {
                Change::Reopen { id }
            };
            let reset_checkbox = match save(change).await {
                Ok(()) => match list_tasks().await {
                    Ok(tasks) => {
                        refreshed.set(Some(tasks));
                        false
                    }
                    Err(_) => {
                        refresh_failed.set(true);
                        true
                    }
                },
                Err(message) => {
                    error.set(message);
                    true
                }
            };
            if reset_checkbox {
                let (_, revision) = failed_checkbox();
                failed_checkbox.set((Some(id), revision + 1));
            }
            pending.set(false);
        });
    });
    rsx! {
        CardHeading { icon: "tasks", title: "To-dos", id: "tasks-title",
            count: current.map(|_| format!("{open} open")).unwrap_or_default(),
        }
        div { class: "card-body",
            if refresh_failed() {
                Notice { kind: NoticeKind::Error, "Your change was saved, but the to-dos could not refresh. Reload the page to try again." }
            } else if !error().is_empty() {
                Notice { kind: NoticeKind::Error, "{error}" }
            }
            if let Some(data) = current {
                if tasks.is_empty() { Notice { kind: NoticeKind::Empty, class: "empty-tasks", "No to-dos due today or overdue." } }
                ul { class: "item-list task-list",
                    for task in tasks {
                        TaskPreviewRow { key: "{task.id}", task: task.clone(),
                            today: data.today.clone(), disabled: pending() || refresh_failed(),
                            failed_checkbox: failed_checkbox(), on_toggle: toggle,
                        }
                    }
                }
            } else if matches!(result.as_ref(), Some(Err(_))) {
                Notice { kind: NoticeKind::Alert, "Could not load tasks. Reload to try again." }
            } else {
                Notice { kind: NoticeKind::Status, "Loading tasks…" }
            }
        }
    }
}

#[component]
fn TaskPreviewRow(
    task: Task,
    today: String,
    disabled: bool,
    failed_checkbox: (Option<i64>, usize),
    on_toggle: EventHandler<(i64, bool)>,
) -> Element {
    let guest = crate::auth::use_is_guest();
    let id = task.id;
    let completed = task.status == "completed";
    let (failed_id, revision) = failed_checkbox;
    let revision = if failed_id == Some(id) { revision } else { 0 };
    rsx! {
        li { class: if completed { "list-row is-done" } else { "list-row" },
            if !guest && (task.status == "open" || completed) {
                Checkbox {
                    revision, checked: completed,
                    disabled: disabled || (completed && !task.can_reopen),
                    aria_label: if completed { format!("Reopen {}", task.title) } else { format!("Complete {}", task.title) },
                    on_change: move |checked| on_toggle.call((id, checked)),
                }
            }
            div { class: "row-copy",
                span { class: "row-title", "{task.title}" }
                span { class: "row-note",
                    if completed { "Completed" }
                    else if task.due < today { "Overdue · {task.due}" }
                    else { "Today" }
                }
            }
            span { class: "task-preview-assignee", {task.assignee_first_name.as_deref().unwrap_or("Unassigned")} }
        }
    }
}

#[component]
pub(super) fn Todos() -> Element {
    let guest = crate::auth::use_is_guest();
    let data = use_server_future(list_tasks)?;
    use_context_provider(|| data);
    let result = data.read();
    rsx! {
        document::Title { "Lavemill · To-dos" }
        main { id: "main", class: "dashboard interior-page todos-page", tabindex: "-1", "data-navigation-page": "/todos",
            div { class: "todos-heading", Heading { level: HeadingLevel::Page, "To-dos" } }
            match result.as_ref() {
                Some(Ok(data)) => rsx! {
                    div { class: if guest { "todos-layout guest-list" } else { "todos-layout" },
                        div { class: "task-groups", role: "region", aria_label: "Task list", tabindex: "0",
                            for group in [Group::Overdue, Group::Today, Group::Upcoming, Group::Completed, Group::Failed] {
                                TaskGroup {
                                    key: "{group.title()}",
                                    group,
                                    tasks: data.tasks.iter().filter(|task| group.contains(task, &data.today)).cloned().collect::<Vec<_>>(),
                                    members: data.members.clone(),
                                }
                            }
                        }
                        if !guest {
                            AddTaskForm { today: data.today.clone(), members: data.members.clone() }
                        }
                    }
                },
                Some(Err(_)) => rsx! { Notice { kind: NoticeKind::Alert, "Could not load tasks. Reload to try again." } },
                None => rsx! { p { "Loading tasks…" } },
            }
        }
    }
}

#[component]
fn TaskGroup(group: Group, tasks: Vec<Task>, members: Vec<Member>) -> Element {
    let guest = crate::auth::use_is_guest();
    rsx! {
        Panel { class: "task-group", aria_label: group.title(),
            div { class: "task-group-heading",
                Heading { class: if group == Group::Overdue { "overdue" } else { "" }, "{group.title()}" }
                CountBadge { "{tasks.len()}" }
            }
            if tasks.is_empty() {
                Notice { kind: NoticeKind::Empty, class: "empty-tasks", "No {group.title().to_lowercase()} tasks." }
            } else {
                ul { class: "item-list",
                    for task in tasks {
                        if guest {
                            ReadOnlyTaskRow { key: "{task.id}", task }
                        } else {
                            EditableTaskRow { key: "{task.id}", task, members: members.clone() }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn ReadOnlyTaskRow(task: Task) -> Element {
    rsx! {
        li { class: if task.status == "completed" { "list-row is-done" } else { "list-row" },
            div { class: "row-copy",
                span { class: "row-title", "{task.title}" }
                if let Some(description) = &task.description {
                    p { class: "task-description", "{description}" }
                }
                time { class: "row-note", datetime: "{task.due}", "Due {task.due}" }
                span { class: "row-note", "Reported by {task.reporter}" }
                if let Some(recurrence) = task.recurrence.as_ref().filter(|_| task.status == "open") {
                    span { class: "row-note", "Repeats {recurrence.frequency.label().to_lowercase()}" }
                }
            }
            span { class: "completed-assignee", {task.assignee.as_deref().unwrap_or("Unassigned")} }
        }
    }
}

#[component]
fn AddTaskForm(today: String, members: Vec<Member>) -> Element {
    let mut data = use_context::<Resource<Result<Tasks, ServerFnError>>>();
    let mut title = use_signal(String::new);
    let mut due = use_signal(|| today);
    let mut description = use_signal(String::new);
    let mut assignee = use_signal(|| None::<i64>);
    let mut repeat = use_signal(|| Repeat::Once);
    let mut error = use_signal(String::new);
    let mut pending = use_signal(|| false);
    let mut feedback = use_signal(String::new);
    let selected_assignee = assignee().map(|id| id.to_string()).unwrap_or_default();
    rsx! {
        Panel { class: "add-task-panel", aria_labelledby: "add-task-heading", tabindex: "0",
            Heading { id: "add-task-heading", "Add a task" }
            form { onsubmit: move |event| {
                event.prevent_default();
                if pending() {
                    return;
                }
                pending.set(true);
                spawn(async move {
                error.set(String::new());
                feedback.set(String::new());
                let task_title = title();
                match save(Change::Create { title: task_title.clone(), description: description(), due: due(), assignee: assignee(), repeat: repeat() }).await {
                    Ok(()) => {
                        feedback.set(format!("Added: {}", task_title.trim()));
                        title.set(String::new());
                        description.set(String::new());
                        data.restart();
                    }
                    Err(message) => error.set(message),
                }
                pending.set(false);
                });
            },
                TextField { style: FieldStyle::Task, id: "new-task-title", label: "Task", icon: "tasks", name: "title", required: true, value: "{title}", disabled: pending(),
                        oninput: move |event: FormEvent| title.set(event.value()) }
                TextArea { style: FieldStyle::Task, id: "new-task-description", label: "Description (optional)", icon: "description", value: "{description}", disabled: pending(), oninput: move |event: FormEvent| description.set(event.value()) }
                TextField { style: FieldStyle::Task, id: "new-task-date", label: "Due date", name: "due", kind: InputKind::Date, required: true, min: "0001-01-01", max: "9999-12-31", value: "{due}", disabled: pending(), oninput: move |event: FormEvent| due.set(event.value()) }
                label { r#for: "new-task-repeat", "Repeat" }
                RepeatSelect { id: "new-task-repeat", value: repeat(), disabled: pending(),
                    include_once: true, on_change: move |value| repeat.set(value) }
                label { r#for: "new-task-assignee", "Assigned to" }
                MemberSelect { id: "new-task-assignee", label: "Assigned to", value: selected_assignee, members,
                    disabled: pending(), on_change: move |value| assignee.set(value) }
                if !error().is_empty() { Notice { kind: NoticeKind::Error, "{error}" } }
                Button { style: ButtonStyle::Primary, submit: true, disabled: pending(), "Add task" }
                Notice { kind: NoticeKind::Success, "{feedback}" }
            }
        }
    }
}
