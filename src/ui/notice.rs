use dioxus::prelude::*;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum NoticeKind {
    Alert,
    Error,
    Status,
    Success,
    Empty,
}

#[component]
pub(crate) fn Notice(
    kind: NoticeKind,
    id: Option<String>,
    class: Option<&'static str>,
    children: Element,
) -> Element {
    let (role, style) = match kind {
        NoticeKind::Alert => (Some("alert"), ""),
        NoticeKind::Error => (Some("alert"), "form-error"),
        NoticeKind::Status => (Some("status"), ""),
        NoticeKind::Success => (Some("status"), "form-feedback"),
        NoticeKind::Empty => (None, "empty-message"),
    };
    let extra_class = class.unwrap_or_default();
    rsx! { p { id, class: "notice {style} {extra_class}", role, {children} } }
}
