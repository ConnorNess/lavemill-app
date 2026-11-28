use dioxus::prelude::*;

#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum HeadingLevel {
    Page,
    #[default]
    Section,
    Subsection,
}

#[component]
pub(crate) fn Heading(
    #[props(default)] level: HeadingLevel,
    id: Option<String>,
    class: Option<String>,
    aria_label: Option<String>,
    children: Element,
) -> Element {
    let extra_class = class.as_deref().unwrap_or_default();
    match level {
        HeadingLevel::Page => {
            rsx! { h1 { id, aria_label, class: "heading heading-page {extra_class}", {children} } }
        }
        HeadingLevel::Section => {
            rsx! { h2 { id, aria_label, class: "heading heading-section {extra_class}", {children} } }
        }
        HeadingLevel::Subsection => {
            rsx! { h3 { id, aria_label, class: "heading heading-subsection {extra_class}", {children} } }
        }
    }
}

#[component]
pub(crate) fn CountBadge(children: Element) -> Element {
    rsx! { span { class: "count-badge", {children} } }
}

#[component]
pub(crate) fn CardHeading(
    icon: &'static str,
    title: &'static str,
    id: &'static str,
    count: String,
) -> Element {
    rsx! {
        div { class: "card-heading",
            span { class: "card-icon", crate::Icon { kind: icon } }
            div { class: "card-heading-copy",
                Heading { id: "{id}", "{title}" }
            }
            if !count.is_empty() {
                CountBadge { "{count}" }
            }
        }
    }
}
