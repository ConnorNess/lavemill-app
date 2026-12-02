use crate::ui::{Button, Heading, HeadingLevel, Notice, NoticeKind};
use dioxus::prelude::*;
#[cfg(feature = "server")]
mod accounts;
mod auth;
use auth::Login;
mod activity;
mod calendar;
use calendar::{Calendar, CalendarCard};
#[cfg(feature = "server")]
mod calendar_server;
mod card_navigation;
mod homelab;
mod host_stats;
#[cfg(feature = "server")]
mod household_time;
mod theme;
mod ui;
mod users;
use users::Users;
#[cfg(feature = "server")]
mod database;
#[cfg(feature = "server")]
mod steam;
#[cfg(feature = "server")]
mod tautulli;

#[cfg(feature = "server")]
mod todo_storage;
mod todos;
use todos::{TasksCard, Todos};
mod recipes;
mod shopping;
use recipes::{EditRecipe, NewRecipe, RecipeDetail, Recipes};
mod shopping_data;
#[cfg(feature = "server")]
mod shopping_storage;
use shopping::{Shopping, ShoppingCard};

#[derive(Debug, Clone, PartialEq, serde::Deserialize, serde::Serialize)]
enum AppView {
    Login {},
    Home {},
    Todos {},
    Shopping {},
    Recipes {},
    NewRecipe {},
    EditRecipe {
        id: i64,
    },
    RecipeDetail {
        id: i64,
    },
    Calendar {
        view: Option<String>,
        date: Option<String>,
        #[serde(skip)]
        notice: Option<String>,
    },
    Users {},
}

impl AppView {
    fn allowed(&self, viewer: &auth::Viewer) -> bool {
        match self {
            Self::Users {} => viewer.is_admin(),
            Self::Calendar { .. } | Self::NewRecipe {} | Self::EditRecipe { .. } => {
                !matches!(viewer, auth::Viewer::Guest)
            }
            _ => true,
        }
    }

    fn panel(&self) -> String {
        match self {
            Self::Calendar { .. } => "/calendar".into(),
            Self::Login { .. } => "/login".into(),
            Self::Home {} => "/".into(),
            Self::Todos {} => "/todos".into(),
            Self::Shopping {} => "/shopping".into(),
            Self::Users {} => "/users".into(),
            Self::Recipes {} => "/recipes".into(),
            Self::NewRecipe {} => "/recipes/new".into(),
            Self::RecipeDetail { id } => format!("/recipes/{id}"),
            Self::EditRecipe { id } => format!("/recipes/{id}/edit"),
        }
    }
}

const MAIN_CSS: Asset = asset!("/assets/main.css");
const LAYOUT_CSS: Asset = asset!("/assets/styles/layout.css");
const LOGIN_CSS: Asset = asset!("/assets/styles/login.css");
const USERS_CSS: Asset = asset!("/assets/styles/users.css");
const DASHBOARD_CSS: Asset = asset!("/assets/styles/dashboard.css");
const TODOS_CSS: Asset = asset!("/assets/styles/todos.css");
const CALENDAR_CSS: Asset = asset!("/assets/styles/calendar.css");
const FORM_FEEDBACK_CSS: Asset = asset!("/assets/styles/form-feedback.css");
const RECIPES_CSS: Asset = asset!("/assets/styles/recipes.css");
const SHOPPING_CSS: Asset = asset!("/assets/styles/shopping.css");
const RESPONSIVE_CSS: Asset = asset!("/assets/styles/responsive.css");
const FONT_ASSETS: Asset = asset!("/assets/fonts", AssetOptions::folder());
const CARD_NAVIGATION: Asset = asset!("/assets/card-navigation.js");
const HOST_STATS_INTRO: Asset = asset!("/assets/host-stats-intro.js");
const HOME_FOCUS: Asset = asset!("/assets/home-focus.js");

fn main() {
    #[cfg(feature = "server")]
    {
        let path = database::configured_path();
        if let Err(error) = database::initialize(&path) {
            eprintln!(
                "Failed to initialize database at {}: {error}",
                path.display()
            );
            std::process::exit(1);
        }
        let args: Vec<_> = std::env::args().skip(1).collect();
        if args.first().is_some_and(|arg| arg == "admin") {
            if let Err(error) = accounts::admin_command(&args[1..]) {
                eprintln!("{error}");
                std::process::exit(1);
            }
            return;
        }
        let origin = std::env::var("LAVEMILL_ORIGIN").unwrap_or_default();
        let router = auth::server::router(&origin).unwrap_or_else(|error| {
            eprintln!("{error}");
            std::process::exit(1);
        });
        dioxus::serve(move || {
            let router = router.clone();
            async move { Ok(router) }
        });
    }
    #[cfg(not(feature = "server"))]
    dioxus::launch(App);
}

#[component]
fn App() -> Element {
    let session = auth::Session::provide(use_server_future(auth::current_viewer)?);
    card_navigation::provide(session);
    let mobile_viewport = use_signal(|| None::<bool>);
    #[cfg(target_arch = "wasm32")]
    use_future(move || {
        let mut mobile_viewport = mobile_viewport;
        async move {
            let mut viewport = document::eval(
                r#"
                const mobile = matchMedia("(max-width: 899px)");
                const update = () => dioxus.send(mobile.matches);
                mobile.addEventListener("change", update);
                update();
                "#,
            );
            while let Ok(mobile) = viewport.recv::<bool>().await {
                mobile_viewport.set(Some(mobile));
            }
        }
    });
    let view = match session.viewer() {
        Some(Ok(Some(_))) => rsx! { HouseholdLayout { mobile_viewport: mobile_viewport() } },
        Some(Ok(None)) => rsx! { Login {} },
        Some(Err(_)) => {
            rsx! { main { class: "dashboard", Notice { kind: NoticeKind::Alert, "Could not check your session. Reload to try again." } } }
        }
        None => rsx! { main { class: "dashboard", p { "Checking your session…" } } },
    };
    rsx! {
        document::Link { rel: "stylesheet", href: "{FONT_ASSETS}/fonts.css" }
        // Keep the stylesheets in cascade order.
        document::Link { rel: "stylesheet", href: MAIN_CSS }
        document::Link { rel: "stylesheet", href: LAYOUT_CSS }
        document::Link { rel: "stylesheet", href: LOGIN_CSS }
        document::Link { rel: "stylesheet", href: USERS_CSS }
        document::Link { rel: "stylesheet", href: DASHBOARD_CSS }
        document::Link { rel: "stylesheet", href: TODOS_CSS }
        document::Link { rel: "stylesheet", href: CALENDAR_CSS }
        document::Link { rel: "stylesheet", href: FORM_FEEDBACK_CSS }
        document::Link { rel: "stylesheet", href: RECIPES_CSS }
        document::Link { rel: "stylesheet", href: SHOPPING_CSS }
        document::Link { rel: "stylesheet", href: RESPONSIVE_CSS }
        document::Script { src: CARD_NAVIGATION, defer: true }
        document::Script { src: HOST_STATS_INTRO, defer: true }
        document::Script { src: HOME_FOCUS, defer: true }
        {view}
    }
}

#[component]
fn HouseholdLayout(mobile_viewport: Option<bool>) -> Element {
    use_context_provider(|| Signal::new(None::<shopping::RemovedItem>));
    let theme = theme::use_household_theme();
    let mut account_open = use_signal(|| false);
    let session = use_context::<auth::Session>();
    let home_focus = use_signal(|| None::<HomeFocus>);
    let activity_focus = activity::use_activity_focus();
    #[cfg(target_arch = "wasm32")]
    use_future(move || {
        let mut home_focus = home_focus;
        async move {
            let Some(key) = home_focus_storage_key(session) else {
                return;
            };
            let mut storage = document::eval(
                r#"
                const key = await dioxus.recv();
                let saved = null;
                try { saved = localStorage.getItem(key); } catch {}
                dioxus.send(saved);
                "#,
            );
            if storage.send(key).is_ok() {
                if let Ok(Some(saved)) = storage.recv::<Option<HomeFocus>>().await {
                    if home_focus.peek().is_none() {
                        home_focus.set(Some(saved));
                    }
                }
            }
        }
    });
    let mut signing_out = use_signal(|| false);
    let mut sign_out_failed = use_signal(|| false);
    let navigator = card_navigation::use_navigation();
    let current_view = card_navigation::use_view();
    let is_admin = matches!(session.viewer(), Some(Ok(Some(viewer))) if viewer.is_admin());
    // Mount the selected view after browser history has been restored.
    let view = if navigator.is_ready() {
        match current_view {
            AppView::Login {} | AppView::Home {} => {
                rsx! { Home { mobile_viewport, focus: home_focus, activity_focus } }
            }
            AppView::Todos {} => rsx! { Todos {} },
            AppView::Shopping {} => rsx! { Shopping {} },
            AppView::Recipes {} => rsx! { Recipes {} },
            AppView::NewRecipe {} => rsx! { NewRecipe {} },
            AppView::EditRecipe { id } => rsx! { EditRecipe { id } },
            AppView::RecipeDetail { id } => rsx! { RecipeDetail { id } },
            AppView::Calendar { view, date, notice } => rsx! { Calendar { view, date, notice } },
            AppView::Users {} => rsx! { Users {} },
        }
    } else {
        rsx! { main { id: "main", class: "dashboard", tabindex: "-1", aria_busy: true } }
    };
    rsx! {
        Button {
            class: "skip-link app-navigation-control",
            onclick: move |_| {
                let _ = document::eval("document.getElementById('main')?.focus();");
            },
            "Skip to content"
        }
        header { class: "site-header", "data-theme": theme.name(),
            div { class: "header-inner",
                card_navigation::HomeLink {}
                card_navigation::RecipesLink {}
                div { class: if account_open() { "account-menu is-open" } else { "account-menu" },
                    onkeydown: move |event| {
                        if event.key() == Key::Escape {
                            account_open.set(false);
                        }
                    },
                    if is_admin {
                        Button { class: "account-disclosure",
                            aria_label: "Account options", aria_expanded: account_open(),
                            onclick: move |_| account_open.toggle(),
                        }
                        card_navigation::UsersLink {}
                    } else {
                        Button { class: "account-icon",
                            aria_label: "Account options", aria_expanded: account_open(),
                            onclick: move |_| account_open.toggle(),
                            Icon { kind: "users" }
                        }
                    }
                    form { class: "account-signout", method: "post", onsubmit: move |event| {
                        event.prevent_default();
                        if signing_out() { return; }
                        signing_out.set(true);
                        sign_out_failed.set(false);
                        spawn(async move {
                            if matches!(auth::post_form::<String>("/auth/logout", &[]).await.as_deref(), Ok("ok")) {
                                navigator.reset(AppView::Login {}, None).await;
                            } else {
                                sign_out_failed.set(true);
                            }
                            signing_out.set(false);
                        });
                    },
                        Button { submit: true, disabled: signing_out(), "Sign out" }
                    }
                }
            }
        }
        {view}
        if sign_out_failed() {
            Notice { kind: NoticeKind::Error, "Could not sign out. Please try again." }
        }
    }
}

#[component]
fn Home(
    mobile_viewport: Option<bool>,
    focus: Signal<Option<HomeFocus>>,
    activity_focus: Signal<Option<activity::ActivityFocus>>,
) -> Element {
    let guest = auth::use_is_guest();
    let show_previews = mobile_viewport == Some(false);
    let default_focus = if mobile_viewport == Some(true) && !guest {
        HomeFocus::Activity
    } else {
        HomeFocus::default()
    };
    rsx! {
        main { id: "main", class: "dashboard home-dashboard", tabindex: "-1", "data-navigation-page": "/",
            document::Title { "Lavemill · Home" }
            Heading { level: HeadingLevel::Page, class: "sr-only", "Home" }
            div { class: "home-dashboard-layout",
                div { class: "home-dashboard-content",
                    HomeOverview { guest, focus, default_focus, activity_focus }
                    div { class: "dashboard-grid",
                        TasksCard { show_preview: show_previews }
                        ShoppingCard { show_preview: show_previews }
                        if guest {
                            calendar::CalendarNoAccess { show_preview: show_previews }
                        } else {
                            CalendarCard { show_preview: show_previews }
                        }
                    }
                }
                if !guest {
                    homelab::Shortcuts {}
                }
            }
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
enum HomeFocus {
    Glances,
    #[default]
    Equal,
    Activity,
}

impl HomeFocus {
    fn name(self) -> &'static str {
        match self {
            Self::Glances => "glances",
            Self::Equal => "equal",
            Self::Activity => "activity",
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn home_focus_storage_key(session: auth::Session) -> Option<String> {
    let Some(Ok(Some(auth::Viewer::Member(member)))) = session.viewer() else {
        return None;
    };
    Some(format!("lavemill:home-focus:{}", member.id))
}

#[component]
fn HomeOverview(
    guest: bool,
    mut focus: Signal<Option<HomeFocus>>,
    default_focus: HomeFocus,
    activity_focus: Signal<Option<activity::ActivityFocus>>,
) -> Element {
    #[cfg(target_arch = "wasm32")]
    let session = use_context::<auth::Session>();
    #[cfg(target_arch = "wasm32")]
    use_effect(|| {
        document::eval(
            r#"
            document.documentElement.dataset.homeFocusReady = "";
            window.lavemillApplyPendingHomeFocus?.();
            "#,
        );
    });
    let selected = focus().unwrap_or(default_focus);
    let activity = (
        "activity",
        rsx! { activity::ActivitySection { focus: activity_focus } },
    );
    let glances = (
        "glances",
        rsx! {
            if !guest {
                host_stats::HomeHostStats {}
            }
        },
    );
    let panels = if selected == HomeFocus::Equal {
        [activity, glances]
    } else {
        [glances, activity]
    };

    rsx! {
        div { class: "home-overview", "data-focus": selected.name(),
            div { class: "home-overview-controls",
                div { class: "home-focus-controls", role: "group", aria_label: "Home overview focus",
                    for (mode, label) in [
                        (HomeFocus::Glances, "Focus Glances"),
                        (HomeFocus::Equal, "Equal focus"),
                        (HomeFocus::Activity, "Focus activity"),
                    ] {
                        Button {
                            class: "home-focus-button",
                            value: mode.name(),
                            aria_label: label,
                            title: label,
                            aria_pressed: selected == mode,
                            onclick: move |_| {
                                focus.set(Some(mode));
                                #[cfg(target_arch = "wasm32")]
                                if let Some(key) = home_focus_storage_key(session) {
                                    spawn(async move {
                                        let mut storage = document::eval(
                                            r#"
                                            const [key, mode] = await dioxus.recv();
                                            try { localStorage.setItem(key, mode); } catch {}
                                            dioxus.send(true);
                                            "#,
                                        );
                                        if storage.send((key, mode.name())).is_ok() {
                                            let _ = storage.recv::<bool>().await;
                                        }
                                    });
                                }
                            },
                            HomeFocusIcon { mode }
                        }
                    }
                }
                activity::ActivityFocusControls { focus: activity_focus }
            }
            for (name, panel) in panels {
                div { key: "{name}", class: "home-overview-{name}", {panel} }
            }
        }
    }
}

#[component]
fn HomeFocusIcon(mode: HomeFocus) -> Element {
    let panes = match mode {
        HomeFocus::Glances => [(2, 2, 16, 7), (2, 11, 16, 3)],
        HomeFocus::Equal => [(2, 2, 7, 12), (11, 2, 7, 12)],
        HomeFocus::Activity => [(2, 2, 16, 3), (2, 7, 16, 7)],
    };
    rsx! {
        svg {
            width: "18", height: "15", view_box: "0 0 20 16",
            fill: "none", stroke: "currentColor", stroke_width: "1.25",
            "aria-hidden": "true", "focusable": "false",
            for (x, y, width, height) in panes {
                rect { x: "{x}", y: "{y}", width: "{width}", height: "{height}", rx: "1" }
            }
        }
    }
}

#[component]
fn Icon(kind: &'static str) -> Element {
    let path = match kind {
        "home" => "M3 10 12 3l9 7M5 9v11h14V9M9 20v-7h6v7",
        "tasks" => "m3 6 2 2 3-4M11 6h10M3 13l2 2 3-4M11 13h10M4 20h3M11 20h10",
        "description" => "M4 5h16M4 10h16M4 15h16M4 20h10",
        "chevron-down" => "m6 9 6 6 6-6",
        "pencil" => "m14 6 4 4M4 20l5-1 11-11a2.8 2.8 0 0 0-4-4L5 15l-1 5Z",
        "trash" => "M3 6h18M9 6V3h6v3M5 6l1 15h12l1-15M10 10v7m4-7v7",
        "check" => "m5 12 4 4L19 6",
        "close" => "m6 6 12 12M18 6 6 18",
        "shopping" => "M3 3h2l3 12h11l2-8H6M9 20h.01M18 20h.01",
        "calendar" => {
            "M8 2v4M16 2v4M3 10h18M5 4h14a2 2 0 0 1 2 2v14H3V6a2 2 0 0 1 2-2M7 14h2M13 14h2M7 18h2"
        }
        "users" => "M20 21a8 8 0 0 0-16 0M12 13a4 4 0 1 0 0-8 4 4 0 0 0 0 8Z",
        "lock" => "M7 10V7a5 5 0 0 1 10 0v3M5 10h14v11H5zM12 14v3",
        "recipes" => "M12 7c-3-2-6-2-9-1v13c3-1 6-1 9 1 3-2 6-2 9-1V6c-3-1-6-1-9 1Zm0 0v13",
        "Seerr" => {
            "M21 12s-3.5 6-9 6-9-6-9-6 3.5-6 9-6 9 6 9 6ZM15 12a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z"
        }
        "Plex" => "m9 5 6 7-6 7",
        "Komga" => "M12 6c-3-2-6-2-9-1v13c3-1 6-1 9 1 3-2 6-2 9-1V5c-3-1-6-1-9 1Zm0 0v13",
        "Foundry" => "m12 3 8 5v8l-8 5-8-5V8l8-5Zm0 0 5 13H7l5-13ZM4 8l3 8 5 5 5-5 3-8",
        "BookStack" => "M4 5h14v4H4zM6 9h14v5H6zM4 14h14v5H4z",
        "GitHub" => {
            "M9 21v-3c0-1 .3-1.6 1-2-4-.5-6-2.5-6-6 0-1.5.5-2.5 1.5-3.5-.5-1.5-.5-2.5 0-4 2 0 3.5 1 4.5 2 1.4-.4 3.6-.4 5 0 1-1 2.5-2 4.5-2 .5 1.5.5 2.5 0 4 1 1 1.5 2 1.5 3.5 0 3.5-2 5.5-6 6 .7.4 1 1 1 2v3M9 19c-4 1-4-3-6-3"
        }
        _ => "",
    };
    rsx! {
        svg { width: "24", height: "24", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.7", stroke_linecap: "round", stroke_linejoin: "round", "aria-hidden": "true", "focusable": "false",
            path { d: path }
        }
    }
}
