use dioxus::prelude::*;

#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum PanelStyle {
    #[default]
    Standard,
    Dashboard,
    ScrollableDashboard,
}

#[component]
pub(crate) fn Panel(
    #[props(default)] style: PanelStyle,
    class: Option<String>,
    aria_label: Option<String>,
    aria_labelledby: Option<&'static str>,
    tabindex: Option<&'static str>,
    onpointerenter: Option<EventHandler<PointerEvent>>,
    onfocusin: Option<EventHandler<FocusEvent>>,
    children: Element,
) -> Element {
    let classes = match style {
        PanelStyle::Standard => "surface-panel",
        PanelStyle::Dashboard => "surface-panel dashboard-card",
        PanelStyle::ScrollableDashboard => "surface-panel dashboard-card dashboard-list-card",
    };
    let extra_class = class.as_deref().unwrap_or_default();
    let tabindex = tabindex.or((style == PanelStyle::ScrollableDashboard).then_some("0"));
    rsx! {
        section { class: "{classes} {extra_class}", tabindex, aria_label, aria_labelledby,
            onpointerenter: move |event| { if let Some(handler) = onpointerenter { handler.call(event); } },
            onfocusin: move |event| { if let Some(handler) = onfocusin { handler.call(event); } },
            {children}
        }
    }
}
