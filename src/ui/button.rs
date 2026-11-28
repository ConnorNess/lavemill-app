use dioxus::prelude::*;

#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum ButtonStyle {
    #[default]
    Plain,
    Primary,
    Secondary,
    Quiet,
    Icon,
    Destructive,
}

impl ButtonStyle {
    fn class(self) -> &'static str {
        match self {
            Self::Plain => "",
            Self::Primary => "primary-button",
            Self::Secondary => "secondary-button",
            Self::Quiet => "undo-button",
            Self::Icon => "icon-button",
            Self::Destructive => "primary-button destructive-button",
        }
    }
}

#[component]
pub(crate) fn Button(
    #[props(default)] style: ButtonStyle,
    #[props(default)] submit: bool,
    #[props(default)] disabled: bool,
    id: Option<&'static str>,
    class: Option<String>,
    name: Option<&'static str>,
    value: Option<&'static str>,
    aria_label: Option<String>,
    title: Option<String>,
    aria_controls: Option<&'static str>,
    aria_expanded: Option<bool>,
    aria_current: Option<String>,
    aria_pressed: Option<bool>,
    navigation_anchor: Option<String>,
    onclick: Option<EventHandler<MouseEvent>>,
    onmounted: Option<EventHandler<MountedEvent>>,
    #[props(default)] children: Element,
) -> Element {
    let style_class = style.class();
    let extra_class = class.as_deref().unwrap_or_default();
    rsx! {
        button {
            id, class: "ui-button {style_class} {extra_class}", r#type: if submit { "submit" } else { "button" },
            name, value, disabled, title, aria_label, aria_controls, aria_expanded, aria_current, aria_pressed,
            "data-navigation-anchor": navigation_anchor,
            onclick: move |event| { if let Some(handler) = onclick { handler.call(event); } },
            onmounted: move |event| { if let Some(handler) = onmounted { handler.call(event); } },
            {children}
        }
    }
}
