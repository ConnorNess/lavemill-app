use crate::{
    auth::server::{connection, run_blocking},
    calendar::{CalendarChoice, CalendarChoices, ConnectionStatus, Provider},
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ring::aead::{self, Aad, LessSafeKey, Nonce, UnboundKey};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{sync::Arc, time::Duration};
use url::Url;

mod agenda;
mod routes;
mod storage;

pub use routes::{callback, connect, disconnect, select, share};
use storage::{linked_calendar, replace_outlook_token};

const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const CALENDAR_LIST_URL: &str = "https://www.googleapis.com/calendar/v3/users/me/calendarList";
const GOOGLE_SCOPES: &str = "https://www.googleapis.com/auth/calendar.calendarlist.readonly https://www.googleapis.com/auth/calendar.events.readonly";
const OUTLOOK_SCOPES: &str = "https://graph.microsoft.com/Calendars.Read offline_access";
const OUTLOOK_TOKEN_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
const NONCE_BYTES: usize = 12;
const CONNECTION_ERROR: &str = "Could not protect your calendar connection.";

#[derive(Clone)]
pub struct CalendarClient(Arc<Config>);

struct Config {
    provider: Provider,
    origin: String,
    client_id: String,
    client_secret: String,
    token_key: LessSafeKey,
    http: reqwest::Client,
}

struct LinkedCalendar {
    token: Vec<u8>,
    id: Vec<u8>,
    calendar_id: Option<String>,
    shared: bool,
}

enum ProviderError {
    Reconnect,
    Unavailable,
}

struct AccessToken {
    value: String,
    scope: Option<String>,
}

#[derive(Clone)]
pub struct CalendarClients {
    pub google: Option<CalendarClient>,
    pub outlook: Option<CalendarClient>,
}

impl CalendarClients {
    pub fn configured(origin: &str) -> Result<Self, &'static str> {
        let google = CalendarClient::configured(origin, Provider::Google)?;
        let outlook =
            CalendarClient::configured(origin, Provider::Outlook).unwrap_or_else(|error| {
                eprintln!("Outlook Calendar is unavailable: {error}");
                None
            });
        Ok(Self { google, outlook })
    }

    pub fn get(&self, provider: Provider) -> Option<&CalendarClient> {
        match provider {
            Provider::Google => self.google.as_ref(),
            Provider::Outlook => self.outlook.as_ref(),
        }
    }
}

impl CalendarClient {
    fn configured(origin: &str, provider: Provider) -> Result<Option<Self>, &'static str> {
        let prefix = match provider {
            Provider::Google => "LAVEMILL_GOOGLE",
            Provider::Outlook => "LAVEMILL_OUTLOOK",
        };
        let read = |suffix| {
            std::env::var(format!("{prefix}_{suffix}"))
                .ok()
                .filter(|value| !value.is_empty())
        };
        let settings = (read("CLIENT_ID"), read("CLIENT_SECRET"), read("TOKEN_KEY"));
        let (client_id, client_secret, token_key) = match settings {
            (Some(id), Some(secret), Some(key)) => (id, secret, key),
            (None, None, None) => return Ok(None),
            _ => return Err(
                "Set the client ID, client secret, and token key to enable this calendar provider.",
            ),
        };
        let key_error = "The calendar token key must be 32 bytes encoded as unpadded base64url.";
        let key = URL_SAFE_NO_PAD.decode(token_key).map_err(|_| key_error)?;
        let token_key = UnboundKey::new(&aead::AES_256_GCM, &key).map_err(|_| key_error)?;
        let http = reqwest::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(8))
            .build()
            .map_err(|_| "Could not initialize the Calendar HTTP client.")?;
        Ok(Some(Self(Arc::new(Config {
            provider,
            origin: origin.to_owned(),
            client_id,
            client_secret,
            token_key: LessSafeKey::new(token_key),
            http,
        }))))
    }

    pub async fn status(&self, user: i64) -> Result<ConnectionStatus, &'static str> {
        let Some(link) = linked_calendar(self.0.provider.key(), user).await? else {
            return Ok(ConnectionStatus::Disconnected);
        };
        let choices = match self.calendar_choices(user, &link).await {
            Ok(choices) => CalendarChoices::Available(choices),
            Err(ProviderError::Reconnect) => CalendarChoices::Reconnect,
            Err(ProviderError::Unavailable) => CalendarChoices::Unavailable,
        };
        Ok(ConnectionStatus::Connected {
            selected: link.calendar_id,
            shared: link.shared,
            choices,
        })
    }

    async fn access_token(
        &self,
        user: i64,
        connection_id: &[u8],
        sealed: &[u8],
    ) -> Result<AccessToken, ProviderError> {
        #[derive(Deserialize)]
        struct Token {
            access_token: String,
            refresh_token: Option<String>,
            scope: Option<String>,
        }
        #[derive(Deserialize)]
        struct TokenError {
            error: String,
        }

        let token = decrypt_token(&self.0.token_key, user, sealed)?;
        let response = self
            .0
            .http
            .post(self.token_url())
            .form(&[
                ("client_id", self.0.client_id.as_str()),
                ("client_secret", self.0.client_secret.as_str()),
                ("grant_type", "refresh_token"),
                ("refresh_token", token.as_str()),
            ])
            .send()
            .await
            .map_err(|_| ProviderError::Unavailable)?;
        if response.status() == reqwest::StatusCode::BAD_REQUEST {
            return Err(match response.json::<TokenError>().await {
                Ok(error) if error.error == "invalid_grant" => ProviderError::Reconnect,
                _ => ProviderError::Unavailable,
            });
        }
        let token: Token = response
            .error_for_status()
            .map_err(|_| ProviderError::Unavailable)?
            .json()
            .await
            .map_err(|_| ProviderError::Unavailable)?;
        if self.0.provider == Provider::Outlook {
            if let Some(replacement) = token.refresh_token.filter(|value| !value.is_empty()) {
                let replacement = encrypt_token(&self.0.token_key, user, &replacement)
                    .map_err(|_| ProviderError::Unavailable)?;
                let previous = sealed.to_vec();
                let connection_id = connection_id.to_vec();
                run_blocking(move || {
                    replace_outlook_token(
                        &connection()?,
                        user,
                        &connection_id,
                        &previous,
                        &replacement,
                    )
                })
                .await
                .map_err(|_| ProviderError::Unavailable)?;
            }
        }
        Ok(AccessToken {
            value: token.access_token,
            scope: token.scope,
        })
    }

    async fn calendar_choices(
        &self,
        user: i64,
        link: &LinkedCalendar,
    ) -> Result<Vec<CalendarChoice>, ProviderError> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Page {
            #[serde(default)]
            items: Vec<GoogleChoice>,
            next_page_token: Option<String>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct GoogleChoice {
            id: String,
            summary: String,
            summary_override: Option<String>,
            access_role: String,
        }

        let access_token = self.access_token(user, &link.id, &link.token).await?;
        if self.0.provider == Provider::Outlook {
            #[derive(Deserialize)]
            struct OutlookChoice {
                id: String,
                name: String,
            }

            let mut url = Url::parse("https://graph.microsoft.com/v1.0/me/calendars")
                .expect("Graph calendar URL is valid");
            url.query_pairs_mut().append_pair("$select", "id,name");
            let calendars = self
                .graph_collection::<OutlookChoice>(url, &access_token.value, false)
                .await?;
            return Ok(calendars
                .into_iter()
                .map(|choice| CalendarChoice {
                    id: choice.id,
                    name: choice.name,
                })
                .collect());
        }
        let mut choices = Vec::new();
        let mut page_token = None;
        loop {
            let mut request = self
                .0
                .http
                .get(CALENDAR_LIST_URL)
                .bearer_auth(&access_token.value)
                .query(&[(
                    "fields",
                    "items(id,summary,summaryOverride,accessRole),nextPageToken",
                )]);
            if let Some(token) = page_token {
                request = request.query(&[("pageToken", token)]);
            }
            let page: Page = request
                .send()
                .await
                .and_then(reqwest::Response::error_for_status)
                .map_err(|_| ProviderError::Unavailable)?
                .json()
                .await
                .map_err(|_| ProviderError::Unavailable)?;
            choices.extend(page.items.into_iter().filter_map(|choice| {
                matches!(
                    choice.access_role.as_str(),
                    "owner" | "writer" | "reader" | "writerWithoutPrivateAccess"
                )
                .then(|| CalendarChoice {
                    id: choice.id,
                    name: choice.summary_override.unwrap_or(choice.summary),
                })
            }));
            page_token = page.next_page_token;
            if page_token.is_none() {
                break;
            }
        }
        Ok(choices)
    }

    async fn graph_collection<T: serde::de::DeserializeOwned>(
        &self,
        mut url: Url,
        access_token: &str,
        prefer_text_body: bool,
    ) -> Result<Vec<T>, ProviderError> {
        #[derive(Deserialize)]
        struct Page<T> {
            value: Vec<T>,
            #[serde(rename = "@odata.nextLink")]
            next_link: Option<String>,
        }

        let mut values = Vec::new();
        loop {
            if !is_graph_url(&url) {
                return Err(ProviderError::Unavailable);
            }
            let mut request = self.0.http.get(url).bearer_auth(access_token);
            if prefer_text_body {
                request = request.header("Prefer", "outlook.body-content-type=\"text\"");
            }
            let page: Page<T> = request
                .send()
                .await
                .and_then(reqwest::Response::error_for_status)
                .map_err(|_| ProviderError::Unavailable)?
                .json()
                .await
                .map_err(|_| ProviderError::Unavailable)?;
            values.extend(page.value);
            let Some(next) = page.next_link else {
                return Ok(values);
            };
            url = Url::parse(&next).map_err(|_| ProviderError::Unavailable)?;
        }
    }

    fn token_url(&self) -> &'static str {
        match self.0.provider {
            Provider::Google => GOOGLE_TOKEN_URL,
            Provider::Outlook => OUTLOOK_TOKEN_URL,
        }
    }

    fn scopes(&self) -> &'static str {
        match self.0.provider {
            Provider::Google => GOOGLE_SCOPES,
            Provider::Outlook => OUTLOOK_SCOPES,
        }
    }

    fn authorization_url(&self, state: &str, verifier: &str) -> Url {
        let authorization_url = match self.0.provider {
            Provider::Google => "https://accounts.google.com/o/oauth2/v2/auth",
            Provider::Outlook => {
                "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize"
            }
        };
        let mut url = Url::parse(authorization_url).expect("Calendar authorization URL is valid");
        url.query_pairs_mut().extend_pairs([
            ("client_id", self.0.client_id.as_str()),
            ("redirect_uri", &self.callback_url()),
            ("response_type", "code"),
            ("scope", self.scopes()),
            ("state", state),
            ("code_challenge", &URL_SAFE_NO_PAD.encode(hash(verifier))),
            ("code_challenge_method", "S256"),
        ]);
        match self.0.provider {
            Provider::Google => url.query_pairs_mut().extend_pairs([
                ("access_type", "offline"),
                ("prompt", "consent select_account"),
            ]),
            Provider::Outlook => url
                .query_pairs_mut()
                .extend_pairs([("response_mode", "query"), ("prompt", "select_account")]),
        };
        url
    }

    fn callback_url(&self) -> String {
        format!(
            "{}/calendar/{}/callback",
            self.0.origin,
            self.0.provider.key()
        )
    }

    async fn exchange_code(&self, code: &str, verifier: &str) -> Result<String, &'static str> {
        #[derive(Deserialize)]
        struct Token {
            refresh_token: String,
            scope: Option<String>,
        }

        let error = "Could not authorize the calendar provider.";
        let token: Token = self
            .0
            .http
            .post(self.token_url())
            .form(&[
                ("client_id", self.0.client_id.as_str()),
                ("client_secret", self.0.client_secret.as_str()),
                ("redirect_uri", &self.callback_url()),
                ("grant_type", "authorization_code"),
                ("code", code),
                ("code_verifier", verifier),
            ])
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|_| error)?
            .json()
            .await
            .map_err(|_| error)?;
        let granted = token
            .scope
            .as_deref()
            .map_or(self.0.provider == Provider::Outlook, |scope| {
                has_calendar_scope(self.0.provider, scope)
            });
        if token.refresh_token.is_empty() || !granted {
            return Err(error);
        }
        Ok(token.refresh_token)
    }
}

fn encrypt_token(key: &LessSafeKey, user: i64, token: &str) -> Result<Vec<u8>, &'static str> {
    let nonce = random_bytes::<NONCE_BYTES>()?;
    let mut sealed = token.as_bytes().to_vec();
    key.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce),
        Aad::from(user.to_be_bytes()),
        &mut sealed,
    )
    .map_err(|_| CONNECTION_ERROR)?;
    let mut stored = nonce.to_vec();
    stored.extend(sealed);
    Ok(stored)
}

fn decrypt_token(key: &LessSafeKey, user: i64, stored: &[u8]) -> Result<String, ProviderError> {
    let (nonce, sealed) = stored
        .split_at_checked(NONCE_BYTES)
        .ok_or(ProviderError::Reconnect)?;
    let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| ProviderError::Reconnect)?;
    let mut sealed = sealed.to_vec();
    let plaintext = key
        .open_in_place(nonce, Aad::from(user.to_be_bytes()), &mut sealed)
        .map_err(|_| ProviderError::Reconnect)?;
    String::from_utf8(plaintext.to_vec()).map_err(|_| ProviderError::Reconnect)
}

fn random_bytes<const N: usize>() -> Result<[u8; N], &'static str> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| CONNECTION_ERROR)?;
    Ok(bytes)
}

fn hash(value: &str) -> [u8; 32] {
    Sha256::digest(value.as_bytes()).into()
}

fn is_graph_url(url: &Url) -> bool {
    url.scheme() == "https"
        && url.host_str() == Some("graph.microsoft.com")
        && url.port_or_known_default() == Some(443)
        && url.username().is_empty()
        && url.password().is_none()
}

fn has_calendar_scope(provider: Provider, granted: &str) -> bool {
    match provider {
        Provider::Google => GOOGLE_SCOPES
            .split_whitespace()
            .all(|scope| granted.split_whitespace().any(|value| scope == value)),
        Provider::Outlook => granted.split_whitespace().any(|value| {
            value
                .rsplit('/')
                .next()
                .is_some_and(|scope| scope.eq_ignore_ascii_case("Calendars.Read"))
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const GOOGLE: &str = "google";
    use super::storage::{
        claim_attempt, remove_connection, save_connection, save_selection, set_shared,
        start_attempt,
    };
    use crate::{
        auth::server::{now, SessionHash},
        database,
    };
    use rusqlite::{params, Connection};

    #[test]
    fn oauth_attempt_is_bound_to_member_and_session_and_can_only_be_used_once() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("calendar.sqlite3");
        database::initialize(&path).unwrap();
        let mut db = database::open(&path).unwrap();
        for user in [1i64, 2] {
            db.execute(
                "INSERT INTO users (id, username, first_name, last_name, password_hash)
                 VALUES (?1, 'test' || ?1, 'Test', 'Member', 'unused')",
                [user],
            )
            .unwrap();
        }
        let session = SessionHash([4; 32]);
        let state = hash("test state");
        db.execute(
            "INSERT INTO sessions (token_hash, user_id, expires_at) VALUES (?1, 1, ?2)",
            params![&session.0[..], now() + 120],
        )
        .unwrap();
        let start = |db: &Connection| {
            db.execute(
                "INSERT INTO calendar_attempts
                 (user_id, session_hash, state_hash, verifier, expires_at, provider)
                 VALUES (1, ?1, ?2, 'test verifier', ?3, 'google')",
                params![&session.0[..], &state[..], now() + 60],
            )
            .unwrap();
        };
        start(&db);
        assert_eq!(
            claim_attempt(&db, "outlook", 1, session, state).unwrap(),
            None
        );
        for (user, session, state) in [
            (2, session, state),
            (1, SessionHash([5; 32]), state),
            (1, session, hash("different state")),
        ] {
            assert_eq!(
                claim_attempt(&db, GOOGLE, user, session, state).unwrap(),
                None
            );
        }
        assert_eq!(
            claim_attempt(&db, GOOGLE, 1, session, state)
                .unwrap()
                .as_deref(),
            Some("test verifier")
        );
        assert_eq!(claim_attempt(&db, GOOGLE, 1, session, state).unwrap(), None);
        assert!(save_connection(&mut db, GOOGLE, 1, state, b"sealed token").unwrap());
        drop(db);
        let mut db = database::open(&path).unwrap();
        let token: Vec<u8> = db
            .query_row(
                "SELECT refresh_token FROM calendar_connections WHERE user_id = 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(token, b"sealed token");
        let id: Vec<u8> = db
            .query_row(
                "SELECT id FROM calendar_connections WHERE user_id = 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(!set_shared(&db, GOOGLE, 2, "family", true).unwrap());
        assert!(!set_shared(&db, GOOGLE, 1, "family", true).unwrap());
        assert!(!save_selection(&db, GOOGLE, 1, b"old token", "family").unwrap());
        assert!(save_selection(&db, GOOGLE, 1, &id, "family").unwrap());
        assert!(set_shared(&db, GOOGLE, 1, "family", true).unwrap());
        assert!(save_selection(&db, GOOGLE, 1, &id, "family").unwrap());
        let shared = || {
            db.query_row(
                "SELECT shared FROM calendar_connections WHERE user_id = 1",
                [],
                |row| row.get::<_, bool>(0),
            )
            .unwrap()
        };
        assert!(shared());
        assert!(save_selection(&db, GOOGLE, 1, &id, "personal").unwrap());
        assert!(!shared());
        assert!(!set_shared(&db, GOOGLE, 1, "family", true).unwrap());
        assert!(set_shared(&db, GOOGLE, 1, "personal", true).unwrap());
        assert!(set_shared(&db, GOOGLE, 1, "personal", false).unwrap());
        assert!(!shared());

        let outlook = Provider::Outlook.key();
        let cancelled = "cancelled outlook authorization";
        start_attempt(&db, outlook, 1, session, cancelled, "verifier").unwrap();
        assert!(claim_attempt(&db, outlook, 1, session, hash(cancelled))
            .unwrap()
            .is_some());
        assert!(claim_attempt(&db, outlook, 1, session, hash(cancelled))
            .unwrap()
            .is_none());
        let outlook_state = "outlook authorization";
        start_attempt(&db, outlook, 1, session, outlook_state, "verifier").unwrap();
        assert!(claim_attempt(&db, outlook, 1, session, hash(outlook_state))
            .unwrap()
            .is_some());
        assert!(save_connection(
            &mut db,
            outlook,
            1,
            hash(outlook_state),
            b"initial outlook token"
        )
        .unwrap());
        let outlook_id: Vec<u8> = db
            .query_row(
                "SELECT id FROM calendar_connections WHERE user_id = 1 AND provider = 'outlook'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(replace_outlook_token(
            &db,
            1,
            &outlook_id,
            b"initial outlook token",
            b"replacement"
        )
        .unwrap());
        assert!(!replace_outlook_token(
            &db,
            1,
            &outlook_id,
            b"initial outlook token",
            b"late replacement"
        )
        .unwrap());
        remove_connection(&mut db, outlook, 1).unwrap();
        assert!(
            !replace_outlook_token(&db, 1, &outlook_id, b"replacement", b"late replacement")
                .unwrap()
        );
        assert!(set_shared(&db, GOOGLE, 1, "personal", true).unwrap());

        start(&db);
        assert!(claim_attempt(&db, GOOGLE, 1, session, state)
            .unwrap()
            .is_some());
        remove_connection(&mut db, GOOGLE, 1).unwrap();
        assert!(!save_connection(&mut db, GOOGLE, 1, state, b"stale token").unwrap());
        let rows: i64 = db
            .query_row("SELECT COUNT(*) FROM calendar_connections", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(rows, 0);
    }

    #[test]
    fn outlook_accepts_only_the_calendar_grant_and_graph_origin() {
        assert!(has_calendar_scope(Provider::Outlook, "Calendars.Read"));
        assert!(has_calendar_scope(
            Provider::Outlook,
            "https://graph.microsoft.com/Calendars.Read"
        ));
        assert!(!has_calendar_scope(
            Provider::Outlook,
            "Calendars.ReadBasic"
        ));
        assert!(!has_calendar_scope(Provider::Outlook, "offline_access"));
        assert!(is_graph_url(
            &Url::parse("https://graph.microsoft.com/v1.0/me/calendars").unwrap()
        ));
        assert!(!is_graph_url(
            &Url::parse("https://graph.microsoft.com.evil.invalid/v1.0/me/calendars").unwrap()
        ));
    }

    #[test]
    fn refresh_token_is_encrypted_for_its_owner() {
        let key = LessSafeKey::new(UnboundKey::new(&aead::AES_256_GCM, &[8; 32]).unwrap());
        let stored = encrypt_token(&key, 42, "refresh token").unwrap();
        assert_ne!(stored, encrypt_token(&key, 42, "refresh token").unwrap());
        assert_eq!(
            decrypt_token(&key, 42, &stored).ok().as_deref(),
            Some("refresh token")
        );
        assert!(matches!(
            decrypt_token(&key, 43, &stored),
            Err(ProviderError::Reconnect)
        ));
    }
}
