use dioxus::prelude::*;

#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum CheckboxStyle {
    #[default]
    Icon,
    Labelled,
}

#[component]
pub(crate) fn Checkbox(
    checked: bool,
    #[props(default)] disabled: bool,
    #[props(default)] revision: usize,
    #[props(default)] style: CheckboxStyle,
    aria_label: Option<String>,
    on_change: EventHandler<bool>,
    #[props(default)] children: Element,
) -> Element {
    let class = match style {
        CheckboxStyle::Icon => "checkbox checkbox-icon",
        CheckboxStyle::Labelled => "checkbox checkbox-labelled",
    };
    rsx! {
        label { class,
            // Remount the native input when a rejected update must reset its checked state.
            for revision in [revision] {
                input { key: "{revision}", r#type: "checkbox", checked, disabled,
                    aria_label: aria_label.clone(),
                    onchange: move |event| on_change.call(event.checked()),
                }
            }
            if style == CheckboxStyle::Labelled {
                span { class: "checkbox-mark", aria_hidden: "true" }
            }
            {children}
        }
    }
}
