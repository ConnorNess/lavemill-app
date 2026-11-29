use super::{
    save_plex_profile, save_steam_profile, use_form_submission, FormNotice, PlexProfile,
    UserDirectory,
};
use crate::ui::{Button, ButtonStyle, TextField};
use dioxus::prelude::*;

#[component]
pub(super) fn PlexProfileForm(
    id: i64,
    initial: Option<i64>,
    profiles: Resource<Result<Option<Vec<PlexProfile>>, ServerFnError>>,
) -> Element {
    let mut saved = use_signal(|| initial);
    let mut selected = use_signal(|| initial);
    let submission = use_form_submission();
    let directory = use_context::<UserDirectory>();
    let profiles = profiles.read();
    let (choices, hint) = match profiles.as_ref() {
        Some(Ok(Some(choices))) => (choices.as_slice(), None),
        Some(Ok(None)) => (&[][..], Some("Tautulli is not configured.")),
        Some(Err(_)) => (&[][..], Some("Could not load Plex profiles.")),
        None => (&[][..], Some("Loading Plex profiles…")),
    };
    let missing = saved().filter(|id| !choices.iter().any(|profile| profile.id == *id));
    let value = selected().map(|id| id.to_string()).unwrap_or_default();
    let can_save = selected() != saved();
    let mut options = vec![(String::new(), "No Plex profile".to_owned())];
    if let Some(id) = missing {
        options.push((id.to_string(), format!("Linked profile ({id})")));
    }
    options.extend(choices.iter().map(|profile| {
        let name = if choices
            .iter()
            .filter(|other| other.name.eq_ignore_ascii_case(&profile.name))
            .count()
            > 1
        {
            format!("{} ({})", profile.name, profile.id)
        } else {
            profile.name.clone()
        };
        (profile.id.to_string(), name)
    }));

    rsx! {
        form { class: "reset-form", method: "post", onmounted: move |_| submission.mounted(), onsubmit: move |event| {
            event.prevent_default();
            async move {
                let profile_id = selected();
                if profile_id == saved() || !submission.begin() { return; }
                let result = save_plex_profile(id, profile_id).await;
                submission.finish();
                if matches!(result, Ok(None)) {
                    saved.set(profile_id);
                    directory.update(id, |user| user.plex_profile_id = profile_id);
                }
                submission.report(result, "Plex profile saved.");
            }
        },
            label { r#for: "plex-profile-{id}", "Plex profile" }
            crate::ui::SelectField { id: format!("plex-profile-{id}"), label: "Plex profile", value, options,
                disabled: submission.disabled() || (choices.is_empty() && saved().is_none()),
                on_change: move |value: String| selected.set(value.parse().ok()),
            }
            if let Some(hint) = hint {
                p { "{hint}" }
            }
            Button { style: ButtonStyle::Quiet, submit: true, disabled: submission.disabled() || !can_save, "Save Plex profile" }
            FormNotice { notice: (submission.notice)() }
        }
    }
}

#[component]
pub(super) fn SteamProfileForm(id: i64, initial: Option<String>) -> Element {
    let mut saved = use_signal(|| initial.unwrap_or_default());
    let mut input = use_signal(|| saved());
    let submission = use_form_submission();
    let directory = use_context::<UserDirectory>();

    rsx! {
        form { class: "reset-form", method: "post", onmounted: move |_| submission.mounted(), onsubmit: move |event| {
            event.prevent_default();
            async move {
                let steam_id = input().trim().to_owned();
                if steam_id == saved() || !submission.begin() { return; }
                let result = save_steam_profile(id, steam_id.clone()).await;
                submission.finish();
                if matches!(result, Ok(None)) {
                    directory.update(id, |user| user.steam_id = (!steam_id.is_empty()).then(|| steam_id.clone()));
                    input.set(steam_id.clone());
                    saved.set(steam_id);
                }
                submission.report(result, "Steam profile saved.");
            }
        },
            TextField { id: "steam-id-{id}", label: "SteamID64", inputmode: "numeric", value: "{input}",
                description: "Link at the member’s request to share their visible playing activity with the household. Clear the field and save to unlink.", disabled: submission.disabled(),
                oninput: move |event: FormEvent| input.set(event.value()),
            }
            Button { style: ButtonStyle::Quiet, submit: true,
                disabled: submission.disabled() || input().trim() == saved(), "Save Steam profile"
            }
            FormNotice { notice: (submission.notice)() }
        }
    }
}

#[cfg(feature = "server")]
pub(super) fn tautulli() -> Result<crate::tautulli::Tautulli, ServerFnError> {
    dioxus::fullstack::FullstackContext::current()
        .and_then(|context| context.extension())
        .ok_or_else(|| ServerFnError::new("Tautulli configuration is unavailable."))
}

#[cfg(feature = "server")]
pub(super) fn write_plex_profile(
    db: &rusqlite::Connection,
    id: i64,
    profile_id: Option<i64>,
) -> Result<(), &'static str> {
    write_activity_profile(db, id, "plex", profile_id)
}

#[cfg(feature = "server")]
pub(super) fn write_steam_profile(
    db: &rusqlite::Connection,
    id: i64,
    steam_id: &str,
) -> Result<(), &'static str> {
    let steam_id = steam_id.trim();
    let profile_id = if steam_id.is_empty() {
        None
    } else if steam_id.len() == 17
        && !steam_id.starts_with('0')
        && steam_id.bytes().all(|byte| byte.is_ascii_digit())
    {
        steam_id.parse().ok()
    } else {
        return Err("Enter a 17-digit SteamID64.");
    };
    write_activity_profile(db, id, "steam", profile_id)
}

#[cfg(feature = "server")]
fn write_activity_profile(
    db: &rusqlite::Connection,
    id: i64,
    provider: &str,
    profile_id: Option<i64>,
) -> Result<(), &'static str> {
    if let Some(profile_id) = profile_id {
        db.execute(
            "INSERT INTO activity_profile_links (user_id, provider, external_profile_id)
             VALUES (?1, ?2, ?3)
             ON CONFLICT (user_id, provider)
             DO UPDATE SET external_profile_id = excluded.external_profile_id",
            rusqlite::params![id, provider, profile_id],
        )
        .map_err(|error| match error {
            rusqlite::Error::SqliteFailure(code, _)
                if code.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE =>
            {
                if provider == "steam" {
                    "That Steam account is already linked to another user."
                } else {
                    "That Plex profile is already linked to another user."
                }
            }
            rusqlite::Error::SqliteFailure(code, _)
                if code.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY =>
            {
                "User not found."
            }
            _ => crate::accounts::database_error(error),
        })?;
    } else {
        db.execute(
            "DELETE FROM activity_profile_links WHERE user_id = ?1 AND provider = ?2",
            rusqlite::params![id, provider],
        )
        .map_err(crate::accounts::database_error)?;
    }
    Ok(())
}

#[cfg(all(test, feature = "server"))]
mod tests {
    use super::{write_plex_profile, write_steam_profile};

    #[test]
    fn steam_links_validate_and_leave_plex_links_intact() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("household.sqlite");
        crate::database::initialize(&path).unwrap();
        let db = crate::database::open(&path).unwrap();
        db.execute_batch(
            "INSERT INTO users (id, username, first_name, last_name, password_hash)
             VALUES (1, 'admin', 'Admin', 'Example', 'unused'),
                    (2, 'member', 'Household', 'Member', 'unused');",
        )
        .unwrap();
        let profile = |provider: &str| {
            db.query_row(
                "SELECT external_profile_id FROM activity_profile_links WHERE user_id = 1 AND provider = ?1",
                [provider],
                |row| row.get::<_, i64>(0),
            )
        };
        write_plex_profile(&db, 1, Some(100)).unwrap();
        write_steam_profile(&db, 1, " 76561198000000001 ").unwrap();
        assert_eq!(profile("steam").unwrap(), 76561198000000001);
        assert!(write_steam_profile(&db, 2, "76561198000000001").is_err());
        assert!(write_steam_profile(&db, 1, "not-a-steam-id").is_err());
        write_steam_profile(&db, 1, "76561198000000002").unwrap();
        assert_eq!(profile("steam").unwrap(), 76561198000000002);
        write_steam_profile(&db, 1, " ").unwrap();
        assert!(profile("steam").is_err());
        assert_eq!(profile("plex").unwrap(), 100);
    }

    #[test]
    fn plex_links_persist_and_reject_duplicate_profiles() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("household.sqlite");
        crate::database::initialize(&path).unwrap();
        let db = crate::database::open(&path).unwrap();
        db.execute_batch(
            "INSERT INTO users (id, username, first_name, last_name, password_hash)
             VALUES (1, 'connor', 'Connor', 'Example', 'unused'),
                    (2, 'member', 'Household', 'Member', 'unused');",
        )
        .unwrap();
        write_plex_profile(&db, 1, Some(100)).unwrap();
        write_plex_profile(&db, 2, Some(200)).unwrap();
        assert!(write_plex_profile(&db, 2, Some(100)).is_err());
        drop(db);

        let db = crate::database::open(&path).unwrap();
        let profile = |id| {
            db.query_row(
                "SELECT external_profile_id FROM activity_profile_links WHERE user_id = ?1",
                [id],
                |row| row.get::<_, i64>(0),
            )
        };
        assert_eq!(profile(1).unwrap(), 100);
        assert_eq!(profile(2).unwrap(), 200);
        write_plex_profile(&db, 1, Some(300)).unwrap();
        assert_eq!(profile(1).unwrap(), 300);
        write_plex_profile(&db, 1, None).unwrap();
        db.execute("DELETE FROM users WHERE id = 2", []).unwrap();
        assert!(profile(1).is_err() && profile(2).is_err());
    }
}
