use super::{Notice, NoticeKind};
use dioxus::prelude::*;

#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum FieldStyle {
    #[default]
    Standard,
    Login,
    Task,
    Shopping,
    Recipe,
    RecipeTitle,
    RecipeConfirmation,
}

#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum InputKind {
    #[default]
    Text,
    Password,
    Date,
}

impl InputKind {
    fn attribute(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Password => "password",
            Self::Date => "date",
        }
    }
}

impl FieldStyle {
    fn control_class(self) -> &'static str {
        match self {
            Self::Recipe | Self::RecipeTitle | Self::RecipeConfirmation => {
                "text-control recipe-field"
            }
            _ => "text-control",
        }
    }
}

#[component]
fn FieldFrame(
    id: Option<String>,
    label: Option<String>,
    description: Option<String>,
    error: Option<String>,
    style: FieldStyle,
    icon: Option<&'static str>,
    children: Element,
) -> Element {
    let description_id = id.as_ref().map(|id| format!("{id}-help"));
    let error_id = id.as_ref().map(|id| format!("{id}-error"));
    let class = match style {
        FieldStyle::Shopping => "shopping-form-field",
        FieldStyle::RecipeTitle => "recipe-title-field surface-panel field-stack",
        FieldStyle::RecipeConfirmation => "field-stack",
        _ => "field-contents",
    };
    rsx! {
        div { class,
            if style != FieldStyle::Login {
                if let Some(label) = &label {
                    label { r#for: id.clone(), "{label}" }
                }
            }
            match style {
                FieldStyle::Login => rsx! {
                    label { class: "login-field", r#for: id,
                        if let Some(kind) = icon {
                            span { class: "login-field-icon", aria_hidden: "true", crate::Icon { kind } }
                        }
                        if let Some(label) = label {
                            span { class: "sr-only", "{label}" }
                        }
                        {children}
                    }
                },
                FieldStyle::Task => rsx! {
                    span { class: if icon.is_some() { "todo-field todo-text-field" } else { "todo-field" },
                        if let Some(kind) = icon {
                            span { class: "todo-field-icon", aria_hidden: "true", crate::Icon { kind } }
                        }
                        {children}
                    }
                },
                _ => children,
            }
            if let Some(description) = description {
                p { id: description_id, "{description}" }
            }
            if let Some(error) = error {
                Notice { kind: NoticeKind::Error, id: error_id, "{error}" }
            }
        }
    }
}

fn details_id(id: &Option<String>, description: bool, error: bool) -> Option<String> {
    let id = id.as_ref()?;
    match (description, error) {
        (true, true) => Some(format!("{id}-help {id}-error")),
        (true, false) => Some(format!("{id}-help")),
        (false, true) => Some(format!("{id}-error")),
        (false, false) => None,
    }
}

#[component]
pub(crate) fn TextField(
    id: Option<String>,
    label: Option<String>,
    aria_label: Option<String>,
    description: Option<String>,
    error: Option<String>,
    icon: Option<&'static str>,
    name: Option<&'static str>,
    value: Option<String>,
    placeholder: Option<&'static str>,
    autocomplete: Option<&'static str>,
    maxlength: Option<&'static str>,
    inputmode: Option<&'static str>,
    autocapitalize: Option<&'static str>,
    spellcheck: Option<bool>,
    min: Option<&'static str>,
    max: Option<&'static str>,
    #[props(default)] kind: InputKind,
    #[props(default)] style: FieldStyle,
    #[props(default)] required: bool,
    #[props(default)] aria_required: bool,
    #[props(default)] readonly: bool,
    #[props(default)] disabled: bool,
    oninput: Option<EventHandler<FormEvent>>,
    onmounted: Option<EventHandler<MountedEvent>>,
) -> Element {
    let describedby = details_id(&id, description.is_some(), error.is_some());
    rsx! {
        FieldFrame { id: id.clone(), label, description, error: error.clone(), style, icon,
            input {
                id, class: style.control_class(), r#type: kind.attribute(), name, value, placeholder,
                autocomplete, maxlength, inputmode, autocapitalize, spellcheck, min, max,
                required, readonly, disabled, aria_label, aria_describedby: describedby,
                aria_invalid: error.is_some().then_some("true"),
                aria_required: aria_required.then_some("true"),
                oninput: move |event| { if let Some(handler) = oninput { handler.call(event); } },
                onmounted: move |event| { if let Some(handler) = onmounted { handler.call(event); } },
            }
        }
    }
}

#[component]
pub(crate) fn TextArea(
    id: Option<String>,
    label: Option<String>,
    aria_label: Option<String>,
    description: Option<String>,
    error: Option<String>,
    icon: Option<&'static str>,
    value: String,
    placeholder: Option<&'static str>,
    rows: Option<i32>,
    #[props(default)] style: FieldStyle,
    #[props(default)] required: bool,
    #[props(default)] readonly: bool,
    #[props(default)] disabled: bool,
    oninput: EventHandler<FormEvent>,
    onmounted: Option<EventHandler<MountedEvent>>,
    onkeydown: Option<EventHandler<KeyboardEvent>>,
) -> Element {
    let describedby = details_id(&id, description.is_some(), error.is_some());
    rsx! {
        FieldFrame { id: id.clone(), label, description, error: error.clone(), style, icon,
            textarea {
                id, class: style.control_class(), value, placeholder, rows, required, readonly, disabled,
                aria_label, aria_describedby: describedby, aria_invalid: error.is_some().then_some("true"),
                oninput: move |event| oninput.call(event),
                onmounted: move |event| { if let Some(handler) = onmounted { handler.call(event); } },
                onkeydown: move |event| { if let Some(handler) = onkeydown { handler.call(event); } },
            }
        }
    }
}
