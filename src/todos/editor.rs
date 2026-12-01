use super::fields::{MemberSelect, RepeatSelect};
use super::{save, Change, Member, Recurrence, Task, Tasks};
use crate::ui::{
    Button, ButtonStyle, Checkbox, FieldStyle, InputKind, Notice, NoticeKind, TextArea, TextField,
};
use dioxus::prelude::*;

#[derive(Clone, Copy, PartialEq)]
enum TaskField {
    Title,
    Description,
}

#[derive(Clone)]
struct TaskDraft {
    field: TaskField,
    value: String,
}

#[component]
pub(super) fn EditableTaskRow(task: Task, members: Vec<Member>) -> Element {
    let mut data = use_context::<Resource<Result<Tasks, ServerFnError>>>();
    let mut error = use_signal(String::new);
    let mut pending = use_signal(|| false);
    let mut draft = use_signal(|| None::<TaskDraft>);
    let mut editing_repeat = use_signal(|| false);
    let mut confirming_delete = use_signal(|| false);
    let mut restore_delete_focus = use_signal(|| false);
    let mut focus_after_edit = use_signal(|| None::<TaskField>);
    let id = task.id;
    let initial_title = task.title.clone();
    let initial_description = task.description.clone().unwrap_or_default();
    let completed = task.status == "completed";
    let open = task.status == "open";
    let active_draft = draft();
    let finish_edit = Callback::new(move |()| {
        focus_after_edit.set(draft.peek().as_ref().map(|edit| edit.field));
        draft.set(None);
        error.set(String::new());
    });
    let submit = Callback::new(move |change: Change| {
        if pending() {
            return;
        }
        pending.set(true);
        spawn(async move {
            error.set(String::new());
            let editing = matches!(&change, Change::Rename { .. } | Change::Describe { .. });
            match save(change).await {
                Ok(()) => {
                    if editing {
                        finish_edit.call(());
                    }
                    editing_repeat.set(false);
                    data.restart();
                }
                Err(message) => error.set(message),
            }
            pending.set(false);
        });
    });
    let save_edit = Callback::new(move |()| {
        if pending() {
            return;
        }
        let Some(TaskDraft { field, value }) = draft() else {
            return;
        };
        let change = match field {
            TaskField::Title if value.trim().is_empty() => {
                error.set("Enter a task title.".into());
                return;
            }
            TaskField::Title => Change::Rename { id, title: value },
            TaskField::Description => Change::Describe {
                id,
                description: value,
            },
        };
        submit.call(change);
    });
    let cancel_edit = Callback::new(move |()| {
        if !pending() {
            finish_edit.call(());
        }
    });
    let begin_edit = Callback::new(move |edit: TaskDraft| {
        focus_after_edit.set(None);
        error.set(String::new());
        draft.set(Some(edit));
    });
    let assignee = task
        .assignee_id
        .map(|id| id.to_string())
        .unwrap_or_default();
    rsx! {
        li { class: if completed { "editable-task is-done" } else { "editable-task" },
            if open || completed {
                Checkbox { checked: completed,
                    disabled: pending() || editing_repeat() || confirming_delete() || (completed && !task.can_reopen),
                    aria_label: if completed { format!("Reopen {}", task.title) } else { format!("Complete {}", task.title) },
                    on_change: move |checked| {
                        submit.call(if checked { Change::Complete { id } } else { Change::Reopen { id } });
                    }
                }
            }
            div { class: "row-copy",
                if let Some(TaskDraft { field: TaskField::Title, value }) = active_draft.as_ref() {
                    TaskInlineEditor { field: TaskField::Title, value: value.clone(), pending: pending(),
                        on_change: move |value| draft.set(Some(TaskDraft { field: TaskField::Title, value })),
                        on_save: save_edit, on_cancel: cancel_edit,
                    }
                } else {
                    div { class: "task-edit-line",
                        if open && task.recurrence.is_none() {
                            TaskPencil { label: format!("Edit title of {}", task.title),
                                disabled: pending() || active_draft.is_some(),
                                restore_focus: focus_after_edit() == Some(TaskField::Title),
                                on_edit: move |_| begin_edit.call(TaskDraft { field: TaskField::Title, value: initial_title.clone() }),
                            }
                        }
                        span { class: "row-title", "{task.title}" }
                    }
                }
                if let Some(TaskDraft { field: TaskField::Description, value }) = active_draft.as_ref() {
                    TaskInlineEditor { field: TaskField::Description, value: value.clone(), pending: pending(),
                        on_change: move |value| draft.set(Some(TaskDraft { field: TaskField::Description, value })),
                        on_save: save_edit, on_cancel: cancel_edit,
                    }
                } else if (open && task.recurrence.is_none()) || task.description.is_some() {
                    div { class: "task-edit-line task-description-line",
                        if open && task.recurrence.is_none() {
                            TaskPencil { label: format!("Edit description of {}", task.title),
                                disabled: pending() || active_draft.is_some(),
                                restore_focus: focus_after_edit() == Some(TaskField::Description),
                                on_edit: move |_| begin_edit.call(TaskDraft { field: TaskField::Description, value: initial_description.clone() }),
                            }
                        }
                        if let Some(description) = task.description.as_ref() {
                            p { class: "task-description", "{description}" }
                        } else {
                            span { class: "row-note", "No description" }
                        }
                    }
                }
                time { class: "row-note", datetime: "{task.due}", "Due {task.due}" }
                span { class: "row-note", "Reported by {task.reporter}" }
                if let Some(recurrence) = task.recurrence.as_ref().filter(|_| open) {
                    span { class: "row-note", "Repeats {recurrence.frequency.label().to_lowercase()}" }
                    if editing_repeat() {
                        EditRepeatForm {
                            task: task.clone(), recurrence: recurrence.clone(), members: members.clone(),
                            pending: pending(), on_save: submit,
                            on_cancel: move |_| {
                                error.set(String::new());
                                editing_repeat.set(false);
                            },
                        }
                    } else if confirming_delete() {
                        div { class: "repeat-delete-confirmation", role: "group", aria_label: "Confirm repeat deletion",
                            p { "Delete the repeat for “{task.title}”? This removes its open tasks and stops future occurrences." }
                            div { class: "repeat-actions",
                                Button { style: ButtonStyle::Secondary, disabled: pending(),
                                    onmounted: focus_task_control,
                                    onclick: move |_| {
                                        error.set(String::new());
                                        restore_delete_focus.set(true);
                                        confirming_delete.set(false);
                                    },
                                    "Cancel"
                                }
                                Button { style: ButtonStyle::Destructive, disabled: pending(),
                                    onclick: move |_| submit.call(Change::DeleteRepeat { id }), "Delete repeat"
                                }
                            }
                        }
                    } else {
                        div { class: "repeat-actions",
                            Button { style: ButtonStyle::Icon, class: "task-icon-button", disabled: pending(),
                                aria_label: "Edit repeat for {task.title}",
                                title: "Edit repeat",
                                onclick: move |_| {
                                    error.set(String::new());
                                    editing_repeat.set(true);
                                },
                                crate::Icon { kind: "pencil" }
                            }
                            Button { style: ButtonStyle::Icon, class: "task-icon-button", disabled: pending(),
                                aria_label: "Delete repeat for {task.title}",
                                title: "Delete repeat",
                                onmounted: move |event: MountedEvent| async move {
                                    if restore_delete_focus() {
                                        restore_delete_focus.set(false);
                                        focus_task_control(event).await;
                                    }
                                },
                                onclick: move |_| {
                                    error.set(String::new());
                                    confirming_delete.set(true);
                                },
                                crate::Icon { kind: "trash" }
                            }
                        }
                    }
                }
                if !error().is_empty() { Notice { kind: NoticeKind::Error, "{error}" } }
            }
            if !open {
                span { class: "completed-assignee", {task.assignee.as_deref().unwrap_or("Unassigned")} }
                if task.can_reopen {
                    Button { style: ButtonStyle::Quiet, disabled: pending(), aria_label: "Undo completion of {task.title}",
                        onclick: move |_| submit.call(Change::Reopen { id }), "Undo" }
                }
            } else if task.recurrence.is_some() {
                span { class: "completed-assignee", {task.assignee.as_deref().unwrap_or("Unassigned")} }
            } else {
                div { class: "task-assignee-field",
                    MemberSelect { id: format!("task-assignee-{id}"), label: format!("Assign {} to", task.title),
                        value: assignee, members, disabled: pending(),
                        on_change: move |assignee| submit.call(Change::Assign { id, assignee }) }
                }
            }
        }
    }
}

#[component]
fn EditRepeatForm(
    task: Task,
    recurrence: Recurrence,
    members: Vec<Member>,
    pending: bool,
    on_save: EventHandler<Change>,
    on_cancel: EventHandler<MouseEvent>,
) -> Element {
    let id = task.id;
    let mut title = use_signal(|| task.title);
    let mut description = use_signal(|| task.description.unwrap_or_default());
    let mut due = use_signal(|| task.due);
    let mut repeat = use_signal(|| recurrence.frequency);
    let mut assignee = use_signal(|| recurrence.usual_assignee_id);
    let selected_assignee = assignee().map(|id| id.to_string()).unwrap_or_default();
    rsx! {
        form { class: "repeat-edit-form", aria_label: "Edit repeat",
            onsubmit: move |event| {
                event.prevent_default();
                on_save.call(Change::EditRepeat {
                    id, title: title(), description: description(), due: due(),
                    assignee: assignee(), repeat: repeat(),
                });
            },
            p { class: "row-note", "Changes apply to open and future occurrences. Changing the schedule starts it from the date below." }
            TextField { style: FieldStyle::Task, id: "repeat-title-{id}", label: "Task", icon: "tasks", required: true, value: "{title}", disabled: pending,
                    onmounted: focus_task_control, oninput: move |event: FormEvent| title.set(event.value()) }
            TextArea { style: FieldStyle::Task, id: "repeat-description-{id}", label: "Description (optional)", icon: "description", value: "{description}", disabled: pending,
                    oninput: move |event: FormEvent| description.set(event.value()) }
            TextField { style: FieldStyle::Task, id: "repeat-date-{id}", label: "Next due date", kind: InputKind::Date, required: true, min: "0001-01-01",
                    max: "9999-12-31", value: "{due}", disabled: pending,
                    oninput: move |event: FormEvent| due.set(event.value()) }
            label { r#for: "repeat-frequency-{id}", "Repeat" }
            RepeatSelect { id: format!("repeat-frequency-{id}"), value: repeat(), disabled: pending,
                include_once: false, on_change: move |value| repeat.set(value) }
            label { r#for: "repeat-assignee-{id}", "Usual assignee" }
            MemberSelect { id: format!("repeat-assignee-{id}"), label: "Usual assignee",
                value: selected_assignee, members, disabled: pending, on_change: move |value| assignee.set(value) }
            div { class: "repeat-actions",
                Button { style: ButtonStyle::Primary, submit: true, disabled: pending, "Save repeat" }
                Button { style: ButtonStyle::Secondary, disabled: pending,
                    onclick: move |event: MouseEvent| on_cancel.call(event), "Cancel" }
            }
        }
    }
}

#[component]
fn TaskPencil(
    label: String,
    disabled: bool,
    restore_focus: bool,
    on_edit: EventHandler<MouseEvent>,
) -> Element {
    rsx! {
        Button { style: ButtonStyle::Icon, class: "task-icon-button", aria_label: "{label}", disabled,
            onclick: on_edit,
            onmounted: move |event: MountedEvent| async move {
                if restore_focus {
                    focus_task_control(event).await;
                }
            },
            crate::Icon { kind: "pencil" }
        }
    }
}

async fn focus_task_control(event: MountedEvent) {
    let _ = event.set_focus(true).await;
}

#[component]
fn TaskInlineEditor(
    field: TaskField,
    value: String,
    pending: bool,
    on_change: EventHandler<String>,
    on_save: EventHandler<()>,
    on_cancel: EventHandler<()>,
) -> Element {
    use dioxus::html::input_data::keyboard_types::Modifiers;

    let (icon, label, save_label, cancel_label) = match field {
        TaskField::Title => ("tasks", "Task title", "Save title", "Cancel title edit"),
        TaskField::Description => (
            "description",
            "Task description",
            "Save description",
            "Cancel description edit",
        ),
    };
    rsx! {
        form { class: "task-edit-form",
            onsubmit: move |event| {
                event.prevent_default();
                on_save.call(());
            },
            onkeydown: move |event| {
                if event.key() == Key::Escape && !event.is_composing() {
                    event.prevent_default();
                    event.stop_propagation();
                    on_cancel.call(());
                }
            },
            if field == TaskField::Title {
                TextField { style: FieldStyle::Task, icon, aria_label: "{label}", aria_required: true, value: "{value}", readonly: pending,
                    onmounted: focus_task_control,
                    oninput: move |event: FormEvent| on_change.call(event.value()),
                }
            } else {
                TextArea { style: FieldStyle::Task, icon, aria_label: "{label}", value: "{value}", readonly: pending,
                    onmounted: focus_task_control,
                    oninput: move |event: FormEvent| on_change.call(event.value()),
                    onkeydown: move |event: KeyboardEvent| {
                        if event.key() == Key::Enter && !event.is_composing()
                            && !event.modifiers().contains(Modifiers::SHIFT)
                        {
                            event.prevent_default();
                            on_save.call(());
                        }
                    },
                }
            }
            div { class: "task-edit-actions",
                Button { style: ButtonStyle::Icon, class: "task-icon-button task-save-edit", submit: true, aria_label: "{save_label}", disabled: pending,
                    crate::Icon { kind: "check" }
                }
                Button { style: ButtonStyle::Icon, class: "task-icon-button", aria_label: "{cancel_label}", disabled: pending,
                    onclick: move |_| on_cancel.call(()), crate::Icon { kind: "close" }
                }
            }
        }
    }
}
