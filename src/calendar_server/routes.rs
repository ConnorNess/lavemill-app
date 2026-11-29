use super::{
    encrypt_token, hash, random_bytes,
    storage::{
        claim_attempt, linked_calendar, remove_connection, save_connection, save_selection,
        set_shared, start_attempt,
    },
    CalendarClients, ProviderError,
};
use crate::{
    auth::{
        server::{connection, run_blocking, SessionHash},
        MemberViewer,
    },
    calendar::Provider,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use dioxus::server::axum::{
    extract::{Extension, Path, Query},
    http::{header, HeaderMap},
    response::Html,
    Form, Json,
};
use serde::Deserialize;

pub async fn connect(
    Path(provider): Path<Provider>,
    Extension(viewer): Extension<MemberViewer>,
    Extension(session): Extension<SessionHash>,
    Extension(clients): Extension<CalendarClients>,
    headers: HeaderMap,
) -> Json<crate::calendar::CalendarAction> {
    let Some(client) = clients.get(provider) else {
        return command_notice(provider, "failed");
    };
    if headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        != Some(client.0.origin.as_str())
    {
        return command_notice(provider, "origin");
    }
    let Ok((state, verifier)) = random_bytes::<32>().and_then(|state| {
        Ok((
            URL_SAFE_NO_PAD.encode(state),
            URL_SAFE_NO_PAD.encode(random_bytes::<32>()?),
        ))
    }) else {
        return command_notice(provider, "failed");
    };
    let url = client.authorization_url(&state, &verifier);
    let saved = run_blocking(move || {
        start_attempt(
            &connection()?,
            provider.key(),
            viewer.id,
            session,
            &state,
            &verifier,
        )
    })
    .await;
    match saved {
        Ok(_) => Json(crate::calendar::CalendarAction::Authorize(url.to_string())),
        Err(_) => command_notice(provider, "failed"),
    }
}

#[derive(Deserialize)]
pub struct Callback {
    state: Option<String>,
    code: Option<String>,
    error: Option<String>,
}

pub async fn callback(
    Path(provider): Path<Provider>,
    Extension(viewer): Extension<MemberViewer>,
    Extension(session): Extension<SessionHash>,
    Extension(clients): Extension<CalendarClients>,
    Query(query): Query<Callback>,
) -> Html<String> {
    let (Some(client), Some(state)) = (clients.get(provider), query.state) else {
        return calendar(provider, "failed");
    };
    let user = viewer.id;
    let state = hash(&state);
    let Ok(Some(verifier)) =
        run_blocking(move || claim_attempt(&connection()?, provider.key(), user, session, state))
            .await
    else {
        return calendar(provider, "failed");
    };
    if query.error.as_deref() == Some("access_denied") {
        return calendar(provider, "cancelled");
    }
    let Some(code) = query.code else {
        return calendar(provider, "failed");
    };
    let Ok(token) = client
        .exchange_code(&code, &verifier)
        .await
        .and_then(|token| encrypt_token(&client.0.token_key, user, &token))
    else {
        return calendar(provider, "failed");
    };
    match run_blocking(move || {
        save_connection(&mut connection()?, provider.key(), user, state, &token)
    })
    .await
    {
        Ok(true) => calendar(provider, "connected"),
        _ => calendar(provider, "failed"),
    }
}

pub async fn disconnect(
    Path(provider): Path<Provider>,
    Extension(viewer): Extension<MemberViewer>,
) -> Json<crate::calendar::CalendarAction> {
    match run_blocking(move || remove_connection(&mut connection()?, provider.key(), viewer.id))
        .await
    {
        Ok(()) => command_notice(provider, "disconnected"),
        Err(_) => command_notice(provider, "failed"),
    }
}

#[derive(Deserialize)]
pub struct CalendarSelection {
    calendar_id: String,
}

pub async fn select(
    Path(provider): Path<Provider>,
    Extension(viewer): Extension<MemberViewer>,
    Extension(clients): Extension<CalendarClients>,
    Form(selection): Form<CalendarSelection>,
) -> Json<crate::calendar::CalendarAction> {
    let (Some(client), Ok(Some(link))) = (
        clients.get(provider),
        linked_calendar(provider.key(), viewer.id).await,
    ) else {
        return command_notice(provider, "failed");
    };
    let id = selection.calendar_id;
    match client.calendar_choices(viewer.id, &link).await {
        Ok(choices) if choices.iter().any(|choice| choice.id == id) => {}
        Err(ProviderError::Reconnect) => return command_notice(provider, "reconnect"),
        _ => return command_notice(provider, "selection_failed"),
    }
    let user = viewer.id;
    let changed =
        run_blocking(move || save_selection(&connection()?, provider.key(), user, &link.id, &id))
            .await;
    match changed {
        Ok(true) => command_notice(provider, "selected"),
        _ => command_notice(provider, "selection_failed"),
    }
}

#[derive(Deserialize)]
pub struct CalendarSharing {
    calendar_id: String,
    shared: bool,
}

pub async fn share(
    Path(provider): Path<Provider>,
    Extension(viewer): Extension<MemberViewer>,
    Extension(clients): Extension<CalendarClients>,
    Form(sharing): Form<CalendarSharing>,
) -> Json<crate::calendar::CalendarAction> {
    if sharing.shared && clients.get(provider).is_none() {
        return command_notice(provider, "failed");
    }
    let user = viewer.id;
    let shared = sharing.shared;
    let saved = run_blocking(move || {
        set_shared(
            &connection()?,
            provider.key(),
            user,
            &sharing.calendar_id,
            shared,
        )
    })
    .await;
    match saved {
        Ok(true) if shared => command_notice(provider, "shared"),
        Ok(true) => command_notice(provider, "unshared"),
        _ => command_notice(provider, "selection_failed"),
    }
}

fn command_notice(provider: Provider, code: &str) -> Json<crate::calendar::CalendarAction> {
    Json(crate::calendar::CalendarAction::Notice(
        provider.notice(code),
    ))
}

fn calendar(provider: Provider, code: &'static str) -> Html<String> {
    // All callers supply fixed notice codes. The callback hands off to the same tab.
    let notice = provider.notice(code);
    Html(format!(
        r#"<!doctype html>
<meta charset="utf-8">
<meta name="referrer" content="no-referrer">
<title>Return to Lavemill</title>
<a href="/">Return to Lavemill</a>
<script>
try {{
    sessionStorage.setItem("lavemill-calendar-return", JSON.stringify({{ notice: "{notice}", time: Date.now() }}));
}} finally {{
    location.replace("/");
}}
</script>"#
    ))
}
