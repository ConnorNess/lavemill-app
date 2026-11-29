use crate::ui::{
    Button, ButtonStyle, FieldStyle, Heading, HeadingLevel, InputKind, Notice, NoticeKind, Panel,
    TextField,
};
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub enum Viewer {
    Member(MemberViewer),
    Guest,
}

impl Viewer {
    pub fn is_admin(&self) -> bool {
        matches!(self, Self::Member(member) if member.is_admin)
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct MemberViewer {
    pub id: i64,
    pub first_name: String,
    pub is_admin: bool,
}

#[get("/api/session")]
pub async fn current_viewer() -> Result<Option<Viewer>, ServerFnError> {
    Ok(request_viewer())
}

#[derive(Clone, Copy)]
pub(crate) struct Session {
    initial: Resource<Result<Option<Viewer>, ServerFnError>>,
    changed: Signal<Option<Option<Viewer>>>,
}

impl Session {
    pub(crate) fn provide(initial: Resource<Result<Option<Viewer>, ServerFnError>>) -> Self {
        use_context_provider(|| Self {
            initial,
            changed: Signal::new(None),
        })
    }

    pub(crate) fn viewer(self) -> Option<Result<Option<Viewer>, ServerFnError>> {
        if let Some(viewer) = (self.changed)() {
            return Some(Ok(viewer));
        }
        self.initial.read().clone()
    }

    pub(crate) fn set(mut self, viewer: Option<Viewer>) {
        self.changed.set(Some(viewer));
    }
}

pub(crate) async fn post_form<T: serde::de::DeserializeOwned>(
    path: &str,
    fields: &[(&str, &str)],
) -> Result<T, ()> {
    let mut request = document::eval(
        r#"
        const [path, fields] = await dioxus.recv();
        try {
            const response = await fetch(path, {
                method: "POST",
                body: new URLSearchParams(fields),
                credentials: "same-origin",
                redirect: "error",
            });
            dioxus.send({ value: await response.json() });
        } catch {
            dioxus.send({});
        }
        "#,
    );
    #[derive(Deserialize)]
    struct Response<T> {
        value: Option<T>,
    }
    request.send((path, fields)).map_err(|_| ())?;
    request
        .recv::<Response<T>>()
        .await
        .map_err(|_| ())?
        .value
        .ok_or(())
}

pub(crate) fn use_is_guest() -> bool {
    matches!(
        use_context::<Session>().viewer(),
        Some(Ok(Some(Viewer::Guest)))
    )
}

#[cfg(feature = "server")]
pub(crate) fn request_viewer() -> Option<Viewer> {
    dioxus::fullstack::FullstackContext::current().and_then(|context| context.extension())
}

#[cfg(feature = "server")]
pub(crate) fn require_viewer() -> Result<Viewer, ServerFnError> {
    request_viewer().ok_or_else(|| ServerFnError::new("Sign in to continue."))
}

#[cfg(feature = "server")]
pub(crate) fn require_member() -> Result<MemberViewer, ServerFnError> {
    match require_viewer()? {
        Viewer::Member(member) => Ok(member),
        Viewer::Guest => Err(ServerFnError::new("Household member access required.")),
    }
}

#[component]
pub fn Login() -> Element {
    let mut error = use_signal(|| None::<String>);
    let mut pending = use_signal(|| false);
    let navigator = crate::card_navigation::use_navigation();
    let sign_in = Callback::new(move |(guest, username, password): (bool, String, String)| {
        if pending() {
            return;
        }
        pending.set(true);
        error.set(None);
        spawn(async move {
            let result = if guest {
                post_form::<String>("/auth/guest", &[]).await
            } else {
                post_form::<String>(
                    "/auth/login",
                    &[("username", &username), ("password", &password)],
                )
                .await
            };
            match result.as_deref() {
                Ok("ok") => match current_viewer().await {
                    Ok(Some(viewer)) => {
                        navigator.reset(crate::AppView::Home {}, Some(viewer)).await;
                    }
                    _ => error.set(Some("unavailable".into())),
                },
                Ok(code) => error.set(Some(code.into())),
                Err(()) => error.set(Some("unavailable".into())),
            }
            pending.set(false);
        });
    });
    let error = error();
    let message = match error.as_deref() {
        Some("credentials") => Some("The username or password is incorrect."),
        Some("retry") => Some("Too many attempts. Try again in a minute."),
        Some("unavailable") => Some("Sign-in is temporarily unavailable. Try again."),
        _ => None,
    };
    rsx! {
        main { id: "main", class: "dashboard interior-page login-page", tabindex: "-1", "data-navigation-page": "/login",
            document::Title { "Lavemill · Sign in" }
            div { class: "brand login-brand",
                crate::Icon { kind: "home" }
                span { "lavemill" }
            }
            Panel { class: "add-task-panel", aria_labelledby: "sign-in-heading",
                Heading { level: HeadingLevel::Page, id: "sign-in-heading", "Sign in" }
                form { method: "post", onsubmit: move |event| {
                    event.prevent_default();
                    sign_in.call((false, form_field(&event, "username"), form_field(&event, "password")));
                },
                    TextField { style: FieldStyle::Login, id: "login-username", label: "Username", icon: "users",
                        name: "username", autocomplete: "username", maxlength: "40", required: true }
                    TextField { style: FieldStyle::Login, id: "login-password", label: "Password", icon: "lock",
                        name: "password", kind: InputKind::Password, autocomplete: "current-password", required: true }
                    if let Some(message) = message {
                        Notice { kind: NoticeKind::Error, "{message}" }
                    }
                    Button { style: ButtonStyle::Primary, submit: true, disabled: pending(), "Sign in" }
                }
                form { class: "guest-signin", method: "post", onsubmit: move |event| {
                    event.prevent_default();
                    sign_in.call((true, String::new(), String::new()));
                },
                    Button { style: ButtonStyle::Secondary, submit: true, disabled: pending(), "Continue as guest" }
                }
            }
        }
    }
}

pub(crate) fn form_field(form: &FormData, name: &str) -> String {
    form.values()
        .into_iter()
        .find_map(|(key, value)| match value {
            FormValue::Text(text) if key == name => Some(text),
            _ => None,
        })
        .unwrap_or_default()
}

#[cfg(feature = "server")]
pub mod server;
