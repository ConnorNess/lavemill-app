use super::{lookup_session, run_blocking, AuthState, SessionHash};
use crate::auth::Viewer;
use dioxus::server::axum::{
    extract::{Request, State},
    http::{header, HeaderValue, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RequestKind {
    AppDocument,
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
        if path == "/" {
            Self::AppDocument
        } else if path.starts_with("/api/users") {
            Self::AdminApi
        } else if path == "/api/session" {
            Self::Session
        } else if path == "/api/activity" {
            Self::ActivityApi
        } else if path
            .strip_prefix("/calendar/")
            .is_some_and(|suffix| !suffix.is_empty())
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
        } else if path.starts_with("/auth/") {
            Self::PublicAuth
        } else {
            Self::Other
        }
    }

    fn guest_denial(self, path: &str, method: &Method) -> Option<Response> {
        match self {
            Self::AppDocument | Self::HouseholdApi | Self::ActivityApi | Self::Session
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

pub(super) async fn guard(
    State(state): State<AuthState>,
    mut request: Request,
    next: Next,
) -> Response {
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
                if kind == RequestKind::AdminApi && !viewer.is_admin() {
                    return private(StatusCode::FORBIDDEN.into_response());
                }
                if let Viewer::Member(member) = &viewer {
                    request.extensions_mut().insert(member.clone());
                    if let Some(token) = token {
                        request.extensions_mut().insert(SessionHash(token));
                    }
                    request.extensions_mut().insert(state.calendars.clone());
                    let glances = match request.uri().path() {
                        "/api/homelab/mint" => Some(&state.mint),
                        "/api/homelab/synology" => Some(&state.synology),
                        _ => None,
                    };
                    if let Some(glances) = glances {
                        request.extensions_mut().insert(glances.clone());
                    }
                    if matches!(
                        request.uri().path(),
                        "/" | "/api/homelab/host-stats-visibility"
                    ) {
                        request
                            .extensions_mut()
                            .insert(crate::host_stats::HostAvailability {
                                mint: state.mint.is_configured(),
                                synology: state.synology.is_configured(),
                            });
                    }
                }
                request.extensions_mut().insert(viewer);
                request.extensions_mut().insert(state.tautulli.clone());
                // Home also loads activity during its initial server render.
                if kind == RequestKind::ActivityApi || request.uri().path() == "/" {
                    request.extensions_mut().insert(state.steam.clone());
                }
            }
            None if !matches!(kind, RequestKind::Session | RequestKind::AppDocument) => {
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
        ("/", AppDocument),
        ("/login", Other),
        ("/todos/", Other),
        ("/shopping", Other),
        ("/recipes/42/edit", Other),
        ("/recipes/new", Other),
        ("/calendar/", Other),
        ("/users/", Other),
        ("/api/users/create", AdminApi),
        ("/api/users-extra", AdminApi),
        ("/api/todos", HouseholdApi),
        ("/api/shopping/change", HouseholdApi),
        ("/api/recipes/42", HouseholdApi),
        ("/api/homelab/shortcuts", HouseholdApi),
        ("/api/homelab/mint", HouseholdApi),
        ("/api/homelab/synology", HouseholdApi),
        ("/api/homelab/host-stats-visibility", HouseholdApi),
        ("/api/homelab-extra/shortcuts", Other),
        ("/api/todos-extra", Other),
        ("/api/calendar/view", Calendar),
        ("/calendar/google/callback", Calendar),
        ("/calendar/outlook/share", Calendar),
        ("/api/activity", ActivityApi),
        ("/api/session", Session),
        ("/api/session/", Other),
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
        (Method::GET, "/api/homelab/mint"),
        (Method::GET, "/api/homelab/synology"),
        (Method::GET, "/api/homelab/host-stats-visibility"),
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
