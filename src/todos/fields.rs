use super::{Member, Repeat};
use dioxus::prelude::*;

#[component]
pub(super) fn MemberSelect(
    id: String,
    label: String,
    value: String,
    members: Vec<Member>,
    disabled: bool,
    on_change: EventHandler<Option<i64>>,
) -> Element {
    let options = std::iter::once((String::new(), "Unassigned".to_owned()))
        .chain(
            members
                .into_iter()
                .map(|member| (member.id.to_string(), member.name)),
        )
        .collect();
    rsx! {
        crate::ui::SelectField { id, label, value, options, disabled,
            on_change: move |value: String| on_change.call(value.parse().ok()),
        }
    }
}

#[component]
pub(super) fn RepeatSelect(
    id: String,
    value: Repeat,
    disabled: bool,
    include_once: bool,
    on_change: EventHandler<Repeat>,
) -> Element {
    let options = [Repeat::Once, Repeat::Daily, Repeat::Weekly, Repeat::Monthly]
        .into_iter()
        .filter(|repeat| include_once || *repeat != Repeat::Once)
        .map(|repeat| (repeat.value().to_owned(), repeat.label().to_owned()))
        .collect();
    rsx! {
        crate::ui::SelectField { id, label: "Repeat", value: value.value(), disabled, options,
            on_change: move |value: String| on_change.call(Repeat::from_frequency(&value)),
        }
    }
}
