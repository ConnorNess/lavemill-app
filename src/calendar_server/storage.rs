use super::{hash, LinkedCalendar};
use crate::{
    accounts::database_error,
    auth::server::{connection, now, run_blocking, SessionHash},
};
use rusqlite::{params, Connection, OptionalExtension};

const ATTEMPT_SECONDS: i64 = 10 * 60;

pub(super) async fn linked_calendar(
    provider: &'static str,
    user: i64,
) -> Result<Option<LinkedCalendar>, &'static str> {
    run_blocking(move || {
        connection()?.query_row(
            "SELECT refresh_token, calendar_id, shared, id FROM calendar_connections WHERE user_id = ?1 AND provider = ?2",
            params![user, provider],
            |row| Ok(LinkedCalendar { token: row.get(0)?, calendar_id: row.get(1)?, shared: row.get(2)?, id: row.get(3)? }),
        ).optional().map_err(database_error)
    }).await
}

pub(super) fn save_selection(
    db: &Connection,
    provider: &str,
    user: i64,
    connection_id: &[u8],
    id: &str,
) -> Result<bool, &'static str> {
    db.execute(
        "UPDATE calendar_connections
         SET calendar_id = ?3, shared = CASE WHEN calendar_id = ?3 THEN shared ELSE 0 END
         WHERE user_id = ?1 AND id = ?2 AND provider = ?4",
        params![user, connection_id, id, provider],
    )
    .map(|rows| rows == 1)
    .map_err(database_error)
}

pub(super) fn set_shared(
    db: &Connection,
    provider: &str,
    user: i64,
    id: &str,
    shared: bool,
) -> Result<bool, &'static str> {
    db.execute(
        "UPDATE calendar_connections SET shared = ?3 WHERE user_id = ?1 AND calendar_id = ?2 AND provider = ?4",
        params![user, id, shared, provider],
    ).map(|rows| rows == 1).map_err(database_error)
}

pub(super) fn start_attempt(
    db: &Connection,
    provider: &str,
    user: i64,
    session: SessionHash,
    state: &str,
    verifier: &str,
) -> Result<usize, &'static str> {
    db.execute(
        "INSERT INTO calendar_attempts (user_id, session_hash, state_hash, verifier, expires_at, provider)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(user_id, provider) DO UPDATE SET session_hash = excluded.session_hash,
           state_hash = excluded.state_hash, verifier = excluded.verifier,
           expires_at = excluded.expires_at, claimed = 0",
        params![user, &session.0[..], &hash(state)[..], verifier, now() + ATTEMPT_SECONDS, provider],
    ).map_err(database_error)
}

pub(super) fn claim_attempt(
    db: &Connection,
    provider: &str,
    user: i64,
    session: SessionHash,
    state: [u8; 32],
) -> Result<Option<String>, &'static str> {
    db.query_row(
        "UPDATE calendar_attempts SET claimed = 1
         WHERE user_id = ?1 AND session_hash = ?2 AND state_hash = ?3
           AND expires_at > ?4 AND claimed = 0 AND provider = ?5 RETURNING verifier",
        params![user, &session.0[..], &state[..], now(), provider],
        |row| row.get(0),
    )
    .optional()
    .map_err(database_error)
}

pub(super) fn save_connection(
    db: &mut Connection,
    provider: &str,
    user: i64,
    state: [u8; 32],
    token: &[u8],
) -> Result<bool, &'static str> {
    let tx = db.transaction().map_err(database_error)?;
    let claimed = tx
        .execute(
            "DELETE FROM calendar_attempts
         WHERE user_id = ?1 AND state_hash = ?2 AND expires_at > ?3 AND claimed = 1 AND provider = ?4
           AND EXISTS (SELECT 1 FROM sessions WHERE token_hash = session_hash AND expires_at > ?3)",
            params![user, &state[..], now(), provider],
        )
        .map_err(database_error)?;
    if claimed == 0 {
        return Ok(false);
    }
    tx.execute(
        "INSERT INTO calendar_connections (user_id, refresh_token, provider) VALUES (?1, ?2, ?3)
         ON CONFLICT(user_id, provider) DO UPDATE SET refresh_token = excluded.refresh_token, id = excluded.id,
           calendar_id = NULL, shared = 0",
        params![user, token, provider],
    )
    .map_err(database_error)?;
    tx.commit().map_err(database_error)?;
    Ok(true)
}

pub(super) fn remove_connection(
    db: &mut Connection,
    provider: &str,
    user: i64,
) -> Result<(), &'static str> {
    let tx = db.transaction().map_err(database_error)?;
    tx.execute(
        "DELETE FROM calendar_attempts WHERE user_id = ?1 AND provider = ?2",
        params![user, provider],
    )
    .map_err(database_error)?;
    tx.execute(
        "DELETE FROM calendar_connections WHERE user_id = ?1 AND provider = ?2",
        params![user, provider],
    )
    .map_err(database_error)?;
    tx.commit().map_err(database_error)
}

pub(super) fn replace_outlook_token(
    db: &Connection,
    user: i64,
    id: &[u8],
    previous: &[u8],
    replacement: &[u8],
) -> Result<bool, &'static str> {
    db.execute(
        "UPDATE calendar_connections SET refresh_token = ?4
         WHERE user_id = ?1 AND provider = 'outlook' AND id = ?2 AND refresh_token = ?3",
        params![user, id, previous, replacement],
    )
    .map(|rows| rows == 1)
    .map_err(database_error)
}
