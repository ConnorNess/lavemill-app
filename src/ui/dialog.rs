use super::Heading;
use dioxus::prelude::*;

#[component]
pub(crate) fn Dialog(
    id: &'static str,
    title: &'static str,
    class: &'static str,
    children: Element,
) -> Element {
    let heading_id = format!("{id}-title");
    rsx! {
        dialog { id, class: "modal-dialog surface-panel {class}", aria_labelledby: heading_id.clone(),
            Heading { id: heading_id.clone(), "{title}" }
            {children}
        }
    }
}

#[component]
pub(crate) fn DialogActions(children: Element) -> Element {
    rsx! { div { class: "dialog-actions", {children} } }
}

pub(crate) fn set_dialog_open(id: &'static str, open: bool) {
    let dialog = document::eval(
        r#"
        const [id, open] = await dioxus.recv();
        const dialog = document.getElementById(id);
        if (!dialog) return;
        if (open) {
            dialog.oncancel = event => {
                if (dialog.querySelector("fieldset:disabled")) event.preventDefault();
            };
            dialog.showModal();
        } else {
            dialog.close();
        }
        "#,
    );
    let _ = dialog.send((id, open));
}
