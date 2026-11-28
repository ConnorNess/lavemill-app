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
    pub(crate) fn provide(initial: Resource<Result<Option<Viewer>, ServerFnError>>) {
        use_context_provider(|| Self {
            initial,
            changed: Signal::new(None),
        });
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
pub fn Login(error: Option<String>) -> Element {
    let mut error = use_signal(move || error);
    let mut pending = use_signal(|| false);
    let session = use_context::<Session>();
    let navigator = use_navigator();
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
                        session.set(Some(viewer));
                        navigator.replace(crate::AppView::Home {});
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
        main { id: "main", class: "dashboard interior-page login-page",
            document::Title { "Lavemill · Sign in" }
            div { class: "brand login-brand",
                crate::Icon { kind: "home" }
                span { "lavemill" }
            }
            section { class: "add-task-panel surface-panel", aria_labelledby: "sign-in-heading",
                h1 { id: "sign-in-heading", "Sign in" }
                form { method: "post", onsubmit: move |event| {
                    event.prevent_default();
                    sign_in.call((false, form_field(&event, "username"), form_field(&event, "password")));
                },
                    label { class: "login-field", r#for: "login-username",
                        span { class: "login-field-icon", crate::Icon { kind: "users" } }
                        span { class: "sr-only", "Username" }
                        input { id: "login-username", name: "username", autocomplete: "username", maxlength: "40", required: true }
                    }
                    label { class: "login-field", r#for: "login-password",
                        span { class: "login-field-icon", crate::Icon { kind: "lock" } }
                        span { class: "sr-only", "Password" }
                        input { id: "login-password", name: "password", r#type: "password", autocomplete: "current-password", required: true }
                    }
                    if let Some(message) = message {
                        p { class: "form-error", role: "alert", "{message}" }
                    }
                    button { class: "primary-button", r#type: "submit", disabled: pending(), "Sign in" }
                }
                form { class: "guest-signin", method: "post", onsubmit: move |event| {
                    event.prevent_default();
                    sign_in.call((true, String::new(), String::new()));
                },
                    button { class: "secondary-button", r#type: "submit", disabled: pending(), "Continue as guest" }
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
pub mod server {
    use super::{MemberViewer, Viewer};
    use crate::{accounts, database, App};
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use dioxus::server::{
        axum::{
            extract::{DefaultBodyLimit, Request, State},
            http::{header, HeaderMap, HeaderValue, Method, StatusCode},
            middleware::{self, Next},
            response::{IntoResponse, Redirect, Response},
            routing::{get, post},
            Form, Json, Router,
        },
        DioxusRouterExt, ServeConfig,
    };
    use rusqlite::{params, OptionalExtension};
    use serde::Deserialize;
    use sha2::{Digest, Sha256};
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex},
        time::{Duration, Instant, SystemTime, UNIX_EPOCH},
    };
    use tokio::sync::Semaphore;
    use url::Url;

    const SESSION_SECONDS: i64 = 7 * 24 * 60 * 60;
    const GUEST_SESSION_SECONDS: i64 = 24 * 60 * 60;

    #[derive(Clone)]
    struct AuthState {
        origin: String,
        dev_port: Option<u16>,
        secure: bool,
        dummy_hash: Arc<str>,
        attempts: Arc<Mutex<Attempts>>,
        guest_attempts: Arc<Mutex<GuestAttempts>>,
        verification_slots: Arc<Semaphore>,
        calendars: crate::calendar_server::CalendarClients,
        tautulli: crate::tautulli::Tautulli,
        steam: crate::steam::Steam,
    }

    #[derive(Clone, Copy)]
    pub struct SessionHash(pub [u8; 32]);

    struct Attempts {
        since: Instant,
        total: u32,
        by_username: HashMap<String, u32>,
    }

    struct GuestAttempts {
        since: Instant,
        total: u32,
    }

    impl GuestAttempts {
        fn allow(&mut self) -> bool {
            if self.since.elapsed() >= Duration::from_secs(60) {
                self.since = Instant::now();
                self.total = 0;
            }
            if self.total >= 120 {
                return false;
            }
            self.total += 1;
            true
        }
    }

    impl Attempts {
        fn allow(&mut self, username: &str) -> bool {
            if self.since.elapsed() >= Duration::from_secs(60) {
                self.since = Instant::now();
                self.total = 0;
                self.by_username.clear();
            }
            if self.total >= 90 {
                return false;
            }
            let count = self.by_username.entry(username.to_owned()).or_default();
            if *count >= 8 {
                return false;
            }
            *count += 1;
            self.total += 1;
            true
        }
    }

    impl AuthState {
        fn new(origin: &str) -> Result<Self, &'static str> {
            let url = Url::parse(origin)
                .map_err(|_| "Set LAVEMILL_ORIGIN to the browser-facing origin.")?;
            let secure = url.scheme() == "https";
            if url.host().is_none()
                || (!secure
                    && (url.scheme() != "http"
                        || !matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))))
                || !url.username().is_empty()
                || url.password().is_some()
                || url.path() != "/"
                || url.query().is_some()
                || url.fragment().is_some()
            {
                return Err(
                    "LAVEMILL_ORIGIN must be an HTTPS origin or an explicit loopback HTTP origin.",
                );
            }
            let dummy_hash = accounts::hash_password("unused dummy credential")?;
            let origin = url.origin().ascii_serialization();
            Ok(Self {
                calendars: crate::calendar_server::CalendarClients::configured(&origin)?,
                tautulli: crate::tautulli::Tautulli::configured(),
                steam: crate::steam::Steam::configured(),
                origin,
                dev_port: url.port_or_known_default().filter(|_| !secure),
                secure,
                dummy_hash: dummy_hash.into(),
                attempts: Arc::new(Mutex::new(Attempts {
                    since: Instant::now(),
                    total: 0,
                    by_username: HashMap::new(),
                })),
                guest_attempts: Arc::new(Mutex::new(GuestAttempts {
                    since: Instant::now(),
                    total: 0,
                })),
                verification_slots: Arc::new(Semaphore::new(2)),
            })
        }

        fn accepts_origin(&self, headers: &HeaderMap) -> bool {
            let Some(origin) = headers
                .get(header::ORIGIN)
                .and_then(|value| value.to_str().ok())
            else {
                return false;
            };
            if origin == self.origin {
                return true;
            }
            let (Some(port), Some(authority)) = (self.dev_port, origin.strip_prefix("http://"))
            else {
                return false;
            };
            if !headers
                .get(header::HOST)
                .is_some_and(|host| host == authority)
            {
                return false;
            }
            Url::parse(origin).is_ok_and(|url| {
                matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
                    && url.port_or_known_default() == Some(port)
                    && url.origin().ascii_serialization() == origin
            })
        }

        fn cookie_name(&self) -> &'static str {
            if self.secure {
                "__Host-lavemill_session"
            } else {
                "lavemill_dev_session"
            }
        }

        fn cookie(&self, value: &str, max_age: i64) -> HeaderValue {
            let secure = if self.secure { "; Secure" } else { "" };
            HeaderValue::from_str(&format!(
                "{}={value}; Path=/; Max-Age={max_age}; HttpOnly; SameSite=Lax{secure}",
                self.cookie_name()
            ))
            .expect("session cookie only contains safe ASCII")
        }

        fn token(&self, headers: &HeaderMap) -> Option<[u8; 32]> {
            let token = headers
                .get_all(header::COOKIE)
                .iter()
                .filter_map(|value| value.to_str().ok())
                .flat_map(|value| value.split(';'))
                .filter_map(|value| value.trim().split_once('='))
                .find_map(|(name, value)| (name == self.cookie_name()).then_some(value))?;
            if token.len() != 43 {
                return None;
            }
            let mut bytes = [0; 32];
            if URL_SAFE_NO_PAD.decode_slice(token, &mut bytes).ok()? != bytes.len() {
                return None;
            }
            Some(Sha256::digest(bytes).into())
        }
    }

    pub fn router(origin: &str) -> Result<Router, &'static str> {
        let state = AuthState::new(origin)?;
        Ok(Router::new()
            .route("/healthz", get(|| async { StatusCode::NO_CONTENT }))
            .route("/auth/login", post(sign_in))
            .route("/auth/guest", post(sign_in_as_guest))
            .route("/auth/logout", post(sign_out))
            .route(
                "/calendar/{provider}/connect",
                post(crate::calendar_server::connect),
            )
            .route(
                "/calendar/{provider}/callback",
                get(crate::calendar_server::callback),
            )
            .route(
                "/calendar/{provider}/disconnect",
                post(crate::calendar_server::disconnect),
            )
            .route(
                "/calendar/{provider}/select",
                post(crate::calendar_server::select),
            )
            .route(
                "/calendar/{provider}/share",
                post(crate::calendar_server::share),
            )
            .layer(DefaultBodyLimit::max(8 * 1024))
            .with_state(state.clone())
            .serve_dioxus_application(ServeConfig::new(), App)
            .layer(middleware::from_fn_with_state(state, guard)))
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum RequestKind {
        HouseholdPage,
        MemberPage,
        AdminPage,
        HouseholdApi,
        AdminApi,
        ActivityApi,
        Calendar,
        Session,
        PublicAuth,
        Other,
    }

    impl RequestKind {
        fn classify(path: &str) -> Self {
            let page = path.trim_end_matches('/');
            match page {
                "/users" => return Self::AdminPage,
                "/calendar" | "/recipes/new" => return Self::MemberPage,
                "" | "/todos" | "/shopping" => return Self::HouseholdPage,
                _ => {}
            }
            if page.starts_with("/recipes/") && page.ends_with("/edit") {
                Self::MemberPage
            } else if page == "/recipes" || page.starts_with("/recipes/") {
                Self::HouseholdPage
            } else if path.starts_with("/api/users") {
                Self::AdminApi
            } else if path == "/api/session" {
                Self::Session
            } else if path == "/api/activity" {
                Self::ActivityApi
            } else if path.starts_with("/calendar/")
                || path == "/api/calendar"
                || path.starts_with("/api/calendar/")
            {
                Self::Calendar
            } else if [
                "/api/todos",
                "/api/shopping",
                "/api/recipes",
                "/api/homelab",
            ]
            .iter()
            .any(|prefix| {
                path.strip_prefix(prefix)
                    .is_some_and(|suffix| suffix.is_empty() || suffix.starts_with('/'))
            }) {
                Self::HouseholdApi
            } else if path == "/login" || path.starts_with("/auth/") {
                Self::PublicAuth
            } else {
                Self::Other
            }
        }

        fn guest_denial(self, path: &str, method: &Method) -> Option<Response> {
            match self {
                Self::MemberPage | Self::AdminPage => Some(Redirect::to("/").into_response()),
                Self::HouseholdPage | Self::HouseholdApi | Self::ActivityApi | Self::Session
                    if matches!(*method, Method::GET | Method::HEAD)
                        && (self != Self::HouseholdApi || is_guest_read(path)) =>
                {
                    None
                }
                _ => Some(StatusCode::FORBIDDEN.into_response()),
            }
        }
    }

    fn is_guest_read(path: &str) -> bool {
        matches!(path, "/api/todos" | "/api/shopping" | "/api/recipes")
            || path
                .strip_prefix("/api/recipes/")
                .is_some_and(|id| id.parse::<i64>().is_ok())
    }

    async fn guard(State(state): State<AuthState>, mut request: Request, next: Next) -> Response {
        let kind = RequestKind::classify(request.uri().path());
        let account_request = kind != RequestKind::Other;
        if account_request
            && request.method() != Method::GET
            && request.method() != Method::HEAD
            && !state.accepts_origin(request.headers())
        {
            return private((
                StatusCode::FORBIDDEN,
                format!("This request came from an unexpected address. Open Lavemill at {} and try again.", state.origin),
            ).into_response());
        }

        if account_request && kind != RequestKind::PublicAuth {
            let token = state.token(request.headers());
            let viewer = match token {
                Some(token) => match run_blocking(move || lookup_session(&token)).await {
                    Ok(viewer) => viewer,
                    Err(_) => return private(StatusCode::SERVICE_UNAVAILABLE.into_response()),
                },
                None => None,
            };
            match viewer {
                Some(viewer) => {
                    if matches!(viewer, Viewer::Guest) {
                        if let Some(response) =
                            kind.guest_denial(request.uri().path(), request.method())
                        {
                            return private(response);
                        }
                    }
                    if matches!(kind, RequestKind::AdminPage | RequestKind::AdminApi)
                        && !viewer.is_admin()
                    {
                        return private(StatusCode::FORBIDDEN.into_response());
                    }
                    if let Viewer::Member(member) = &viewer {
                        request.extensions_mut().insert(member.clone());
                        if let Some(token) = token {
                            request.extensions_mut().insert(SessionHash(token));
                        }
                        request.extensions_mut().insert(state.calendars.clone());
                    }
                    request.extensions_mut().insert(viewer);
                    request.extensions_mut().insert(state.tautulli.clone());
                    // Home also loads activity during its initial server render.
                    if kind == RequestKind::ActivityApi || request.uri().path() == "/" {
                        request.extensions_mut().insert(state.steam.clone());
                    }
                }
                None if matches!(
                    kind,
                    RequestKind::HouseholdPage | RequestKind::MemberPage | RequestKind::AdminPage
                ) =>
                {
                    return private(Redirect::to("/login").into_response());
                }
                None if kind != RequestKind::Session => {
                    return private(StatusCode::UNAUTHORIZED.into_response());
                }
                None => {}
            }
        }
        let response = next.run(request).await;
        if account_request {
            private(response)
        } else {
            response
        }
    }

    #[cfg(test)]
    #[test]
    fn classifies_request_paths() {
        use RequestKind::*;
        for (path, expected) in [
            ("/", HouseholdPage),
            ("/todos/", HouseholdPage),
            ("/shopping", HouseholdPage),
            ("/recipes/42/edit", MemberPage),
            ("/recipes/new", MemberPage),
            ("/calendar/", MemberPage),
            ("/users/", AdminPage),
            ("/api/users/create", AdminApi),
            ("/api/users-extra", AdminApi),
            ("/api/todos", HouseholdApi),
            ("/api/shopping/change", HouseholdApi),
            ("/api/recipes/42", HouseholdApi),
            ("/api/homelab/shortcuts", HouseholdApi),
            ("/api/homelab-extra/shortcuts", Other),
            ("/api/todos-extra", Other),
            ("/api/calendar/view", Calendar),
            ("/calendar/google/callback", Calendar),
            ("/calendar/outlook/share", Calendar),
            ("/api/activity", ActivityApi),
            ("/api/session", Session),
            ("/api/session/", Other),
            ("/login", PublicAuth),
            ("/auth/guest", PublicAuth),
            ("/auth/logout", PublicAuth),
            ("/healthz", Other),
        ] {
            assert_eq!(RequestKind::classify(path), expected, "{path}");
        }
    }

    #[cfg(test)]
    #[test]
    fn guests_can_only_read_allowed_pages_and_apis() {
        for path in [
            "/",
            "/todos",
            "/shopping",
            "/recipes",
            "/recipes/42",
            "/api/session",
            "/api/todos",
            "/api/shopping",
            "/api/recipes",
            "/api/recipes/42",
            "/api/activity",
        ] {
            assert!(
                RequestKind::classify(path)
                    .guest_denial(path, &Method::GET)
                    .is_none(),
                "{path}"
            );
        }
        for path in ["/calendar", "/users", "/recipes/new", "/recipes/42/edit"] {
            let denied = RequestKind::classify(path)
                .guest_denial(path, &Method::GET)
                .unwrap();
            assert_eq!(denied.headers()[header::LOCATION], "/", "{path}");
        }
        for (method, path) in [
            (Method::POST, "/api/todos/change"),
            (Method::POST, "/api/shopping/change"),
            (Method::POST, "/api/recipes/create"),
            (Method::POST, "/api/recipes/42/edit"),
            (Method::POST, "/api/recipes/42/delete"),
            (Method::POST, "/api/recipes/42/shopping"),
            (Method::GET, "/api/calendar/agenda"),
            (Method::GET, "/api/calendar/view"),
            (Method::GET, "/api/calendar/connection"),
            (Method::GET, "/api/calendar/outlook/connection"),
            (Method::GET, "/calendar/google/callback"),
            (Method::POST, "/calendar/outlook/share"),
            (Method::GET, "/api/users"),
            (Method::GET, "/api/homelab/shortcuts"),
        ] {
            let denied = RequestKind::classify(path)
                .guest_denial(path, &method)
                .unwrap();
            assert_eq!(denied.status(), StatusCode::FORBIDDEN, "{path}");
        }
    }

    fn private(mut response: Response) -> Response {
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        response
    }

    #[derive(Deserialize)]
    struct Credentials {
        username: String,
        password: String,
    }

    async fn sign_in(
        State(state): State<AuthState>,
        headers: HeaderMap,
        Form(credentials): Form<Credentials>,
    ) -> Response {
        let username = accounts::username(&credentials.username).unwrap_or_default();
        if !state.attempts.lock().unwrap().allow(&username) {
            return (StatusCode::TOO_MANY_REQUESTS, Json("retry")).into_response();
        }
        let Ok(slot) = state.verification_slots.clone().try_acquire_owned() else {
            return (StatusCode::TOO_MANY_REQUESTS, Json("retry")).into_response();
        };
        let previous = state.token(&headers);
        let dummy_hash = state.dummy_hash.clone();
        let result = run_blocking(move || {
            let _slot = slot;
            issue_session(&username, &credentials.password, &dummy_hash, previous)
        })
        .await;
        match result {
            Ok(Some(token)) => (
                [(header::SET_COOKIE, state.cookie(&token, SESSION_SECONDS))],
                Json("ok"),
            )
                .into_response(),
            Ok(None) => (StatusCode::UNAUTHORIZED, Json("credentials")).into_response(),
            Err(_) => (StatusCode::SERVICE_UNAVAILABLE, Json("unavailable")).into_response(),
        }
    }

    async fn sign_out(State(state): State<AuthState>, headers: HeaderMap) -> Response {
        if let Some(token) = state.token(&headers) {
            let result = run_blocking(move || {
                let mut db = connection()?;
                let transaction = db
                    .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                    .map_err(accounts::database_error)?;
                revoke_session(&transaction, &token)?;
                transaction.commit().map_err(accounts::database_error)
            })
            .await;
            if result.is_err() {
                return (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "Could not sign out. Please try again.",
                )
                    .into_response();
            }
        }
        ([(header::SET_COOKIE, state.cookie("", 0))], Json("ok")).into_response()
    }

    async fn sign_in_as_guest(State(state): State<AuthState>, headers: HeaderMap) -> Response {
        if !state.guest_attempts.lock().unwrap().allow() {
            return (StatusCode::TOO_MANY_REQUESTS, Json("retry")).into_response();
        }
        let previous = state.token(&headers);
        match run_blocking(move || issue_guest_session(&mut connection()?, previous)).await {
            Ok(token) => (
                [(
                    header::SET_COOKIE,
                    state.cookie(&token, GUEST_SESSION_SECONDS),
                )],
                Json("ok"),
            )
                .into_response(),
            Err(_) => (StatusCode::SERVICE_UNAVAILABLE, Json("unavailable")).into_response(),
        }
    }

    pub async fn run_blocking<T: Send + 'static>(
        operation: impl FnOnce() -> Result<T, &'static str> + Send + 'static,
    ) -> Result<T, &'static str> {
        tokio::task::spawn_blocking(operation)
            .await
            .map_err(|_| "The account operation could not finish.")?
    }

    pub fn connection() -> Result<rusqlite::Connection, &'static str> {
        database::open(&database::configured_path()).map_err(|error| {
            eprintln!("Unable to open account database: {error}");
            "The account database is unavailable. Try again."
        })
    }

    pub fn now() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64
    }

    fn lookup_session(token: &[u8; 32]) -> Result<Option<Viewer>, &'static str> {
        read_session(&connection()?, token, now())
    }

    fn read_session(
        db: &rusqlite::Connection,
        token: &[u8; 32],
        now: i64,
    ) -> Result<Option<Viewer>, &'static str> {
        let member = db.query_row(
            "SELECT users.id, first_name, is_admin FROM sessions JOIN users ON users.id = user_id WHERE token_hash = ?1 AND expires_at > ?2",
            params![&token[..], now],
            |row| Ok(MemberViewer { id: row.get(0)?, first_name: row.get(1)?, is_admin: row.get(2)? }),
        ).optional().map_err(accounts::database_error)?;
        if let Some(member) = member {
            return Ok(Some(Viewer::Member(member)));
        }
        db.query_row(
            "SELECT EXISTS (SELECT 1 FROM guest_sessions WHERE token_hash = ?1 AND expires_at > ?2)",
            params![&token[..], now],
            |row| Ok(row.get::<_, bool>(0)?.then_some(Viewer::Guest)),
        )
        .map_err(accounts::database_error)
    }

    fn new_session_token() -> Result<([u8; 32], String), &'static str> {
        let mut secret = [0; 32];
        getrandom::fill(&mut secret).map_err(|_| "Could not generate a session token.")?;
        Ok((
            Sha256::digest(secret).into(),
            URL_SAFE_NO_PAD.encode(secret),
        ))
    }

    fn revoke_session(db: &rusqlite::Connection, token: &[u8; 32]) -> Result<(), &'static str> {
        db.execute("DELETE FROM sessions WHERE token_hash = ?1", [&token[..]])
            .map_err(accounts::database_error)?;
        db.execute(
            "DELETE FROM guest_sessions WHERE token_hash = ?1",
            [&token[..]],
        )
        .map_err(accounts::database_error)?;
        Ok(())
    }

    fn issue_guest_session(
        db: &mut rusqlite::Connection,
        previous: Option<[u8; 32]>,
    ) -> Result<String, &'static str> {
        let (token_hash, token) = new_session_token()?;
        let transaction = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(accounts::database_error)?;
        let issued_at = now();
        transaction
            .execute(
                "DELETE FROM guest_sessions WHERE expires_at <= ?1",
                [issued_at],
            )
            .map_err(accounts::database_error)?;
        if let Some(previous) = previous {
            revoke_session(&transaction, &previous)?;
        }
        transaction
            .execute(
                "INSERT INTO guest_sessions (token_hash, expires_at) VALUES (?1, ?2)",
                params![&token_hash[..], issued_at + GUEST_SESSION_SECONDS],
            )
            .map_err(accounts::database_error)?;
        transaction.commit().map_err(accounts::database_error)?;
        Ok(token)
    }

    fn issue_session(
        username: &str,
        password: &str,
        dummy_hash: &str,
        previous: Option<[u8; 32]>,
    ) -> Result<Option<String>, &'static str> {
        let mut db = connection()?;
        let account: Option<(i64, String)> = db
            .query_row(
                "SELECT id, password_hash FROM users WHERE username = ?1",
                [username],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(accounts::database_error)?;
        let hash = account
            .as_ref()
            .map_or(dummy_hash, |(_, hash)| hash.as_str());
        if !accounts::verify_password(password, hash) {
            return Ok(None);
        }
        let Some((id, hash)) = account else {
            return Ok(None);
        };

        let (token_hash, token) = new_session_token()?;
        let transaction = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(accounts::database_error)?;
        let issued_at = now();
        let added = transaction
            .execute(
                "INSERT INTO sessions (token_hash, user_id, expires_at)
             SELECT ?1, id, ?2 FROM users WHERE id = ?3 AND password_hash = ?4 AND username = ?5",
                params![
                    &token_hash[..],
                    issued_at + SESSION_SECONDS,
                    id,
                    hash,
                    username
                ],
            )
            .map_err(accounts::database_error)?;
        if added == 0 {
            return Ok(None);
        }
        transaction
            .execute("DELETE FROM sessions WHERE expires_at <= ?1", [issued_at])
            .map_err(accounts::database_error)?;
        if let Some(previous) = previous {
            revoke_session(&transaction, &previous)?;
        }
        transaction.commit().map_err(accounts::database_error)?;
        Ok(Some(token))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn guest_sessions_expire_and_rotate_without_creating_users() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("guest.sqlite");
            database::initialize(&path).unwrap();
            let mut db = database::open(&path).unwrap();
            let state = AuthState::new("https://lavemill.example.com").unwrap();
            let token_hash = |token: &str| {
                let cookie =
                    HeaderValue::from_str(&format!("{}={token}", state.cookie_name())).unwrap();
                let mut headers = HeaderMap::new();
                headers.insert(header::COOKIE, cookie);
                state.token(&headers).unwrap()
            };
            let token = issue_guest_session(&mut db, None).unwrap();
            let first = token_hash(&token);
            let expiry: i64 = db
                .query_row("SELECT expires_at FROM guest_sessions", [], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(
                read_session(&db, &first, expiry - 1).unwrap(),
                Some(Viewer::Guest)
            );
            assert_eq!(read_session(&db, &first, expiry).unwrap(), None);

            let token = issue_guest_session(&mut db, Some(first)).unwrap();
            let second = token_hash(&token);
            assert_ne!(first, second);
            assert_eq!(read_session(&db, &first, now()).unwrap(), None);
            assert_eq!(
                read_session(&db, &second, now()).unwrap(),
                Some(Viewer::Guest)
            );
            revoke_session(&db, &second).unwrap();
            assert_eq!(read_session(&db, &second, now()).unwrap(), None);
            let users: i64 = db
                .query_row("SELECT COUNT(*) FROM users", [], |row| row.get(0))
                .unwrap();
            assert_eq!(users, 0);
        }

        #[test]
        fn loopback_alias_requires_matching_host_and_port() {
            let state = AuthState::new("http://127.0.0.1:8080").unwrap();
            let mut headers = HeaderMap::new();
            assert!(!state.accepts_origin(&headers));
            headers.insert(header::HOST, HeaderValue::from_static("localhost:8080"));
            headers.insert(
                header::ORIGIN,
                HeaderValue::from_static("http://localhost:8080"),
            );
            assert!(state.accepts_origin(&headers));

            headers.insert(header::HOST, HeaderValue::from_static("127.0.0.1:8080"));
            assert!(!state.accepts_origin(&headers));
            headers.insert(header::HOST, HeaderValue::from_static("localhost:8081"));
            headers.insert(
                header::ORIGIN,
                HeaderValue::from_static("http://localhost:8081"),
            );
            assert!(!state.accepts_origin(&headers));
            headers.insert(header::HOST, HeaderValue::from_static("example.com:8080"));
            headers.insert(
                header::ORIGIN,
                HeaderValue::from_static("http://example.com:8080"),
            );
            assert!(!state.accepts_origin(&headers));
        }

        #[test]
        fn https_only_accepts_its_configured_origin() {
            let state = AuthState::new("https://lavemill.example.com").unwrap();
            let mut headers = HeaderMap::new();
            headers.insert(header::HOST, HeaderValue::from_static("localhost:8080"));
            headers.insert(
                header::ORIGIN,
                HeaderValue::from_static("http://localhost:8080"),
            );
            assert!(!state.accepts_origin(&headers));
            headers.insert(
                header::ORIGIN,
                HeaderValue::from_static("https://example.com"),
            );
            assert!(!state.accepts_origin(&headers));
            headers.insert(
                header::ORIGIN,
                HeaderValue::from_static("https://lavemill.example.com"),
            );
            assert!(state.accepts_origin(&headers));
        }
    }
}
