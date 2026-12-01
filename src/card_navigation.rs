use crate::ui::{Button, CardHeading, Notice, NoticeKind, Panel, PanelStyle};
use crate::{
    auth::{Session, Viewer},
    theme::{use_header_theme_preview, use_theme_preview, PreviewSource},
    AppView,
};
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

pub(crate) fn use_view() -> AppView {
    use_navigation().current()
}

pub(crate) fn use_navigation() -> Navigation {
    use_context()
}

#[derive(Clone, Copy)]
pub(crate) struct Navigation {
    view: Signal<AppView>,
    pending: Signal<bool>,
    session: Session,
}

#[derive(Deserialize, Serialize)]
struct Entry {
    view: AppView,
    viewer: String,
}

type HistoryEvent = (
    String,
    Option<Entry>,
    Option<[f64; 2]>,
    Option<String>,
    bool,
);

fn viewer_key(viewer: Option<&Viewer>) -> String {
    match viewer {
        Some(Viewer::Member(member)) => format!("member:{}", member.id),
        Some(Viewer::Guest) => "guest".into(),
        None => "signed-out".into(),
    }
}

fn allowed(view: &AppView, viewer: Option<&Viewer>) -> bool {
    match viewer {
        Some(viewer) => !matches!(view, AppView::Login {}) && view.allowed(viewer),
        None => matches!(view, AppView::Login {}),
    }
}

fn default_view(viewer: Option<&Viewer>) -> AppView {
    if viewer.is_some() {
        AppView::Home {}
    } else {
        AppView::Login {}
    }
}

pub(crate) fn provide(session: Session) {
    let mut navigation = use_context_provider(|| Navigation {
        view: Signal::new(AppView::Home {}),
        pending: Signal::new(false),
        session,
    });
    use_future(move || async move {
        let mut browser = document::eval(include_str!("../assets/app-history.js"));
        while let Ok((kind, entry, scroll, notice, skip)) = browser.recv::<HistoryEvent>().await {
            if kind == "traverse" {
                navigation.pending.set(false);
            }
            let viewer = navigation.viewer();
            let key = viewer_key(viewer.as_ref());
            let restored =
                entry.filter(|entry| entry.viewer == key && allowed(&entry.view, viewer.as_ref()));
            let saved_scroll = restored.as_ref().and(scroll);
            let return_to_calendar = notice.filter(|_| matches!(viewer, Some(Viewer::Member(_))));
            let oauth_return = return_to_calendar.is_some();
            let valid_entry = restored.is_some();
            let destination = if let Some(notice) = return_to_calendar {
                AppView::Calendar {
                    view: None,
                    date: None,
                    notice: Some(notice),
                }
            } else {
                restored
                    .map(|entry| entry.view)
                    .unwrap_or_else(|| default_view(viewer.as_ref()))
            };
            if kind == "start" {
                let mode = if valid_entry && !oauth_return {
                    "restore"
                } else {
                    "replace"
                };
                write_history(&destination, key, mode).await;
            }
            if navigation.current() != destination {
                if begin_transition(&destination, true, saved_scroll, skip).await {
                    navigation.view.set(destination);
                }
            } else if let Some([left, top]) = saved_scroll {
                let scroll = document::eval("const [left, top] = await dioxus.recv(); window.scrollTo({ left, top, behavior: 'instant' });");
                let _ = scroll.send([left, top]);
            }
        }
    });
}

#[cfg(test)]
#[test]
fn view_permissions_also_apply_to_browser_history() {
    let member = Viewer::Member(crate::auth::MemberViewer {
        id: 1,
        first_name: "Member".into(),
        is_admin: false,
    });
    let admin = Viewer::Member(crate::auth::MemberViewer {
        id: 2,
        first_name: "Admin".into(),
        is_admin: true,
    });
    assert!(allowed(&AppView::Login {}, None));
    assert!(!allowed(&AppView::Home {}, None));
    assert!(allowed(
        &AppView::RecipeDetail { id: 1 },
        Some(&Viewer::Guest)
    ));
    assert!(!allowed(
        &AppView::EditRecipe { id: 1 },
        Some(&Viewer::Guest)
    ));
    assert!(!allowed(&AppView::Users {}, Some(&member)));
    assert!(allowed(&AppView::Users {}, Some(&admin)));
}

impl Navigation {
    fn viewer(self) -> Option<Viewer> {
        self.session.viewer().and_then(Result::ok).flatten()
    }

    fn current(self) -> AppView {
        let view = (self.view)();
        let viewer = self.viewer();
        if allowed(&view, viewer.as_ref()) {
            view
        } else {
            default_view(viewer.as_ref())
        }
    }

    async fn navigate(mut self, destination: AppView, replacing: bool) {
        let viewer = self.viewer();
        if *self.pending.peek()
            || !allowed(&destination, viewer.as_ref())
            || self.current() == destination
        {
            return;
        }
        self.pending.set(true);
        if begin_transition(&destination, replacing, None, false).await {
            let mode = if replacing { "replace" } else { "push" };
            write_history(&destination, viewer_key(viewer.as_ref()), mode).await;
            self.view.set(destination);
        }
        self.pending.set(false);
    }

    pub(crate) async fn reset(mut self, destination: AppView, viewer: Option<Viewer>) {
        write_history(&destination, viewer_key(viewer.as_ref()), "reset").await;
        self.pending.set(false);
        self.view.set(destination);
        self.session.set(viewer);
        let _ = document::eval("window.scrollTo({ top: 0, left: 0, behavior: 'instant' });");
    }
}

async fn write_history(view: &AppView, viewer: String, mode: &str) {
    let mut browser = document::eval(
        r#"
        const [entry, mode] = await dioxus.recv();
        try { window.lavemillHistory?.write(entry, mode); }
        catch { /* Navigation still works in the current document. */ }
        dioxus.send(true);
        "#,
    );
    if browser
        .send((
            Entry {
                view: view.clone(),
                viewer,
            },
            mode,
        ))
        .is_ok()
    {
        let _ = browser.recv::<bool>().await;
    }
}

#[component]
pub(crate) fn HomeCard(
    to: AppView,
    label: &'static str,
    heading: &'static str,
    title: &'static str,
    icon: &'static str,
    show_preview: bool,
    #[props(default)] scrollable: bool,
    children: Element,
) -> Element {
    let preview = use_theme_preview(&to);
    rsx! {
        Panel {
            style: if scrollable { PanelStyle::ScrollableDashboard } else { PanelStyle::Dashboard },
            aria_labelledby: heading,
            onpointerenter: move |event: PointerEvent| {
                if event.pointer_type() != "touch" {
                    preview();
                }
            },
            onfocusin: move |_| preview(),
            div { class: "home-card-content",
                NavigationLink {
                    class: "card-hit-area",
                    to,
                    aria_label: label,
                    anchor: true,
                }
                if show_preview {
                    SuspenseBoundary {
                        fallback: move |_| rsx! {
                            CardHeading { icon, title, id: heading, count: String::new() }
                            div { class: "card-body",
                                Notice { kind: NoticeKind::Status, "Loading…" }
                            }
                        },
                        {children}
                    }
                } else {
                    CardHeading { icon, title, id: heading, count: String::new() }
                }
            }
        }
    }
}

#[component]
pub(crate) fn ThemePreviewTile(to: AppView, children: Element) -> Element {
    let preview = use_header_theme_preview(&to);
    rsx! {
        span {
            class: "theme-preview-tile",
            onpointerenter: move |event| {
                if event.pointer_type() != "touch" {
                    preview.call((PreviewSource::Pointer, true));
                }
            },
            onpointerleave: move |event| {
                if event.pointer_type() != "touch" {
                    preview.call((PreviewSource::Pointer, false));
                }
            },
            onfocusin: move |_| preview.call((PreviewSource::Focus, true)),
            onfocusout: move |_| preview.call((PreviewSource::Focus, false)),
            {children}
        }
    }
}

#[component]
pub(crate) fn UsersLink() -> Element {
    rsx! {
        ThemePreviewTile { to: AppView::Users {},
            NavigationLink {
                class: "account-icon",
                to: AppView::Users {},
                aria_label: "Users",
                title: "Users",
                anchor: true,
                crate::Icon { kind: "users" }
            }
        }
    }
}

#[component]
pub(crate) fn RecipesLink() -> Element {
    rsx! {
        ThemePreviewTile { to: AppView::Recipes {},
            NavigationLink {
                class: "header-tile recipes-link",
                to: AppView::Recipes {},
                anchor: true,
                crate::Icon { kind: "recipes" }
                span { "Recipes" }
            }
        }
    }
}

#[component]
pub(crate) fn HomeLink() -> Element {
    rsx! {
        NavigationLink {
            class: "header-tile brand",
            to: AppView::Home {},
            crate::Icon { kind: "home" }
            span { "lavemill" }
        }
    }
}

#[component]
pub(crate) fn NavigationLink(
    to: AppView,
    class: Option<&'static str>,
    aria_label: Option<&'static str>,
    title: Option<&'static str>,
    #[props(default)] anchor: bool,
    #[props(default)] surface: bool,
    children: Element,
) -> Element {
    let navigator = use_navigation();
    let current = use_view() == to;
    let destination = to.clone();
    let panel = to.panel();
    let anchor_path = anchor.then_some(panel);
    let surface_class = if surface { "surface-panel" } else { "" };
    rsx! {
        Button {
            class: "app-navigation-control {surface_class} {class.unwrap_or_default()}",
            aria_label: aria_label.map(str::to_owned),
            title: title.map(str::to_owned),
            navigation_anchor: anchor_path,
            onclick: move |_| {
                if !current {
                    let destination = destination.clone();
                    spawn(navigator.navigate(destination, false));
                }
            },
            {children}
        }
    }
}

pub(crate) async fn replace_page(navigator: Navigation, to: AppView) {
    navigator.navigate(to, true).await;
}

async fn begin_transition(
    destination: &AppView,
    replacing: bool,
    saved_scroll: Option<[f64; 2]>,
    skip: bool,
) -> bool {
    let mut transition = document::eval(
        r#"
        const [panel, replacing, savedScroll, skip] = await dioxus.recv();
        if (window.lavemillNavigate) {
            window.lavemillNavigate(panel, () => dioxus.send(true), { replacing, savedScroll, skip, blocked: () => dioxus.send(false) });
        } else {
            dioxus.send(true);
        }
        "#,
    );
    if transition
        .send((destination.panel(), replacing, saved_scroll, skip))
        .is_err()
    {
        return true;
    }
    transition.recv::<bool>().await.unwrap_or(true)
}
