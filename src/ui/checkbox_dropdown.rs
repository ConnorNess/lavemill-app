use super::{Button, ButtonStyle, Checkbox, CheckboxStyle};
use dioxus::prelude::*;
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, PartialEq)]
pub(crate) struct CheckboxOption {
    pub(crate) key: String,
    pub(crate) label: String,
    pub(crate) checked: bool,
    pub(crate) detail: Option<String>,
}

#[component]
pub(crate) fn CheckboxDropdown(
    id: &'static str,
    class: Option<&'static str>,
    label: &'static str,
    group_label: &'static str,
    clear_label: &'static str,
    clear_class: Option<&'static str>,
    options: Vec<CheckboxOption>,
    on_change: EventHandler<(String, bool)>,
    on_clear: EventHandler<()>,
) -> Element {
    let mut trigger = use_signal(|| None::<Rc<MountedData>>);
    let listeners = use_hook(|| Rc::new(RefCell::new(None::<document::Eval>)));
    let cleanup = listeners.clone();
    use_drop(move || {
        if let Some(listeners) = cleanup.borrow_mut().take() {
            let _ = listeners.send(());
        }
    });
    let selected_count = options.iter().filter(|option| option.checked).count();
    let extra_class = class.unwrap_or_default();
    let clear_class = clear_class.unwrap_or_default();

    rsx! {
        details { id, class: "select-field checkbox-dropdown {extra_class}",
            onmounted: move |_| {
                let session = document::eval(r#"
                    const dropdown = document.getElementById(await dioxus.recv());
                    if (!dropdown) return;
                    const controller = new AbortController();
                    const listenerOptions = { capture: true, signal: controller.signal };
                    const dismissOutside = (event) => {
                        if (dropdown.open && !dropdown.contains(event.target)) dropdown.open = false;
                    };
                    document.addEventListener('pointerdown', dismissOutside, listenerOptions);
                    document.addEventListener('focusin', dismissOutside, listenerOptions);
                    dropdown.addEventListener('keydown', (event) => {
                        if (!dropdown.open || event.isComposing || event.key !== 'Escape') return;
                        event.preventDefault();
                        event.stopPropagation();
                        dropdown.querySelector('summary')?.focus();
                        dropdown.open = false;
                    }, listenerOptions);
                    try {
                        await dioxus.recv();
                    } finally {
                        controller.abort();
                    }
                "#);
                let _ = session.send(id);
                listeners.replace(Some(session));
            },
            summary { class: "select-trigger",
                onmounted: move |event: MountedEvent| trigger.set(Some(event.data())),
                span { class: "select-label",
                    "{label}"
                    if selected_count > 0 { " ({selected_count} selected)" }
                }
                span { class: "select-chevron", aria_hidden: "true", crate::Icon { kind: "chevron-down" } }
            }
            div { class: "select-options checkbox-dropdown-panel",
                div { class: "checkbox-dropdown-rows",
                    fieldset {
                        legend { class: "sr-only", "{group_label}" }
                        for CheckboxOption { key, label, checked, detail } in options {
                            Checkbox { key: "{key}", style: CheckboxStyle::Labelled, checked,
                                on_change: move |checked| on_change.call((key.clone(), checked)),
                                span { class: "checkbox-dropdown-label", "{label}" }
                                if let Some(detail) = detail {
                                    span { class: "checkbox-dropdown-detail", "{detail}" }
                                }
                            }
                        }
                    }
                }
                Button { class: "checkbox-dropdown-clear {clear_class}", style: ButtonStyle::Secondary,
                    disabled: selected_count == 0,
                    onclick: move |_| {
                        let element = trigger();
                        spawn(async move {
                            if let Some(element) = element {
                                let _ = element.set_focus(true).await;
                            }
                            on_clear.call(());
                        });
                    },
                    "{clear_label}"
                }
            }
        }
    }
}
