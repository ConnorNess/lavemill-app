use crate::ui::{
    Button, ButtonStyle, Checkbox, CheckboxStyle, Heading, HeadingLevel, InputKind, Notice,
    NoticeKind, Panel, TextField,
};
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

mod profiles;

#[cfg(feature = "server")]
use profiles::{tautulli, write_plex_profile, write_steam_profile};
use profiles::{PlexProfileForm, SteamProfileForm};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
struct User {
    id: i64,
    username: String,
    first_name: String,
    last_name: String,
    is_admin: bool,
    show_host_stats: bool,
    plex_profile_id: Option<i64>,
    steam_id: Option<String>,
}

#[get("/api/users")]
async fn list_users() -> Result<Vec<User>, ServerFnError> {
    require_admin()?;
    crate::auth::server::run_blocking(|| {
        let db = crate::auth::server::connection()?;
        let mut query = db
            .prepare(
                "SELECT users.id, username, first_name, last_name, is_admin, show_host_stats,
                        plex.external_profile_id, CAST(steam.external_profile_id AS TEXT)
                 FROM users
                 LEFT JOIN activity_profile_links AS plex
                   ON plex.user_id = users.id AND plex.provider = 'plex'
                 LEFT JOIN activity_profile_links AS steam
                   ON steam.user_id = users.id AND steam.provider = 'steam'
                 ORDER BY is_admin DESC, username",
            )
            .map_err(crate::accounts::database_error)?;
        let rows = query
            .query_map([], |row| {
                Ok(User {
                    id: row.get(0)?,
                    username: row.get(1)?,
                    first_name: row.get(2)?,
                    last_name: row.get(3)?,
                    is_admin: row.get(4)?,
                    show_host_stats: row.get(5)?,
                    plex_profile_id: row.get(6)?,
                    steam_id: row.get(7)?,
                })
            })
            .map_err(crate::accounts::database_error)?;
        rows.collect::<Result<_, _>>()
            .map_err(crate::accounts::database_error)
    })
    .await
    .map_err(ServerFnError::new)
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
struct PlexProfile {
    id: i64,
    name: String,
}

#[get("/api/users/plex-profiles")]
async fn plex_profiles() -> Result<Option<Vec<PlexProfile>>, ServerFnError> {
    require_admin()?;
    let profiles = tautulli()?.profiles().await.map_err(ServerFnError::new)?;
    Ok(profiles.map(|profiles| {
        let mut profiles: Vec<_> = profiles
            .into_iter()
            .map(|profile| PlexProfile {
                id: profile.user_id,
                name: profile.friendly_name,
            })
            .collect();
        profiles.sort_by_cached_key(|profile| (profile.name.to_lowercase(), profile.id));
        profiles
    }))
}

#[post("/api/users/plex-profile")]
async fn save_plex_profile(
    id: i64,
    profile_id: Option<i64>,
) -> Result<Option<String>, ServerFnError> {
    require_admin()?;
    if let Some(profile_id) = profile_id {
        match tautulli()?.profiles().await {
            Ok(Some(profiles)) if profiles.iter().any(|profile| profile.user_id == profile_id) => {}
            Ok(Some(_)) => return Ok(Some("That Plex profile is no longer available.".into())),
            Ok(None) => return Ok(Some("Tautulli is not configured.".into())),
            Err(error) => return Ok(Some(error.into())),
        }
    }
    let result = crate::auth::server::run_blocking(move || {
        write_plex_profile(&crate::auth::server::connection()?, id, profile_id)
    })
    .await;
    Ok(result.err().map(str::to_owned))
}

#[post("/api/users/steam-profile")]
async fn save_steam_profile(id: i64, steam_id: String) -> Result<Option<String>, ServerFnError> {
    require_admin()?;
    let result = crate::auth::server::run_blocking(move || {
        write_steam_profile(&crate::auth::server::connection()?, id, &steam_id)
    })
    .await;
    Ok(result.err().map(str::to_owned))
}

#[derive(Deserialize, Serialize)]
enum CreateUser {
    Created(User),
    Invalid(String),
}

#[post("/api/users/home-host-stats")]
async fn save_host_stats_visibility(
    id: i64,
    visible: bool,
) -> Result<Option<String>, ServerFnError> {
    require_admin()?;
    let result = crate::auth::server::run_blocking(move || {
        let changed = crate::auth::server::connection()?
            .execute(
                "UPDATE users SET show_host_stats = ?1 WHERE id = ?2",
                rusqlite::params![visible, id],
            )
            .map_err(crate::accounts::database_error)?;
        if changed == 0 {
            return Err("User not found.");
        }
        Ok(())
    })
    .await;
    Ok(result.err().map(str::to_owned))
}

#[post("/api/users/create")]
async fn create_user(
    username: String,
    first: String,
    last: String,
    password: String,
) -> Result<CreateUser, ServerFnError> {
    require_admin()?;
    let result = crate::auth::server::run_blocking(move || {
        let (username, first, last) = crate::accounts::details(&username, &first, &last)?;
        let hash = crate::accounts::hash_password(&password)?;
        let (id, show_host_stats) = crate::auth::server::connection()?.query_row(
            "INSERT INTO users (username, first_name, last_name, password_hash) VALUES (?1, ?2, ?3, ?4) RETURNING id, show_host_stats",
            rusqlite::params![username, first, last, hash],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).map_err(crate::accounts::save_error)?;
        Ok(User { id, username, first_name: first, last_name: last, is_admin: false, show_host_stats, plex_profile_id: None, steam_id: None })
    }).await;
    Ok(match result {
        Ok(user) => CreateUser::Created(user),
        Err(error) => CreateUser::Invalid(error.into()),
    })
}

#[post("/api/users/edit")]
async fn edit_user(
    id: i64,
    username: String,
    first: String,
    last: String,
) -> Result<Option<String>, ServerFnError> {
    require_admin()?;
    let result = crate::auth::server::run_blocking(move || {
        let (username, first, last) = crate::accounts::details(&username, &first, &last)?;
        let changed = crate::auth::server::connection()?
            .execute(
                "UPDATE users SET username = ?1, first_name = ?2, last_name = ?3 WHERE id = ?4",
                rusqlite::params![username, first, last, id],
            )
            .map_err(crate::accounts::save_error)?;
        if changed == 0 {
            return Err("User not found.");
        }
        Ok(())
    })
    .await;
    Ok(result.err().map(str::to_owned))
}

#[post("/api/users/reset-password")]
async fn reset_password(id: i64, password: String) -> Result<Option<String>, ServerFnError> {
    require_admin()?;
    let result = crate::auth::server::run_blocking(move || {
        let hash = crate::accounts::hash_password(&password)?;
        crate::accounts::replace_password(&mut crate::auth::server::connection()?, id, &hash)
    })
    .await;
    Ok(result.err().map(str::to_owned))
}

#[cfg(feature = "server")]
fn require_admin() -> Result<(), ServerFnError> {
    if crate::auth::request_viewer().is_some_and(|viewer| viewer.is_admin()) {
        return Ok(());
    }
    Err(ServerFnError::new("Administrator access required."))
}

#[component]
pub fn Users() -> Element {
    let users = use_server_future(list_users)?;
    let profiles = use_resource(plex_profiles);
    let mut selected = use_signal(|| None::<i64>);
    let mut adding = use_signal(|| false);
    let mut added = use_signal(|| false);
    let mut focus_after_add = use_signal(|| None::<&'static str>);
    let pending = use_signal(|| false);
    let directory = use_context_provider(|| UserDirectory(users));
    use_context_provider(|| pending);
    use_effect(move || {
        if let Some(id) = focus_after_add() {
            focus_after_add.set(None);
            let _ = document::eval(&format!("document.getElementById({id:?})?.focus()"));
        }
    });
    let result = users.read();
    rsx! {
        main { id: "main", class: "dashboard interior-page users-page", tabindex: "-1", "data-navigation-page": "/users",
            document::Title { "Lavemill · Users" }
            Heading { level: HeadingLevel::Page, "Users" }
            match result.as_ref() {
                Some(Ok(accounts)) => rsx! {
                    div { class: "user-list",
                        div { class: "users-toolbar",
                            div { class: "user-selector",
                                label { r#for: "users-account", "User" }
                                crate::ui::SelectField {
                                    id: "users-account",
                                    label: "User",
                                    placeholder: "Choose a user",
                                    value: selected().map(|id| id.to_string()).unwrap_or_default(),
                                    options: accounts.iter().map(|user| (
                                        user.id.to_string(),
                                        format!("{} {} ({})", user.first_name, user.last_name, user.username),
                                    )).collect(),
                                    disabled: pending() || adding(),
                                    on_change: move |value: String| {
                                        if !*pending.peek() && !*adding.peek() {
                                            selected.set(value.parse().ok());
                                            added.set(false);
                                        }
                                    },
                                }
                            }
                            Button {
                                id: "users-add-action", style: ButtonStyle::Primary,
                                aria_expanded: adding(), aria_controls: "users-workspace", disabled: pending() || adding(),
                                onclick: move |_| {
                                    if !*pending.peek() {
                                        added.set(false);
                                        adding.set(true);
                                    }
                                },
                                "Add user"
                            }
                        }
                        if added() { Notice { kind: NoticeKind::Success, "User added." } }
                        div { id: "users-workspace",
                            if adding() {
                                Panel { class: "user-add-card add-task-panel",
                                    Heading { "Add user" }
                                    UserDetails { on_created: move |user: User| {
                                        let id = user.id;
                                        directory.insert(user);
                                        selected.set(Some(id));
                                        adding.set(false);
                                        added.set(true);
                                        focus_after_add.set(Some("users-account"));
                                    } }
                                    Button { style: ButtonStyle::Secondary, class: "users-cancel-add", disabled: pending(),
                                        onclick: move |_| {
                                            if !*pending.peek() {
                                                adding.set(false);
                                                focus_after_add.set(Some("users-add-action"));
                                            }
                                        },
                                        "Cancel"
                                    }
                                }
                            } else if let Some(user) = accounts.iter().find(|user| Some(user.id) == selected()) {
                                Panel { key: "{user.id}", class: "user-account-card add-task-panel", aria_labelledby: "user-account-title",
                                    header { class: "users-card-heading",
                                        Heading { id: "user-account-title", "{user.first_name} {user.last_name}" }
                                        if user.is_admin { p { "Your admin account" } }
                                    }
                                    div { class: "user-account-sections",
                                        section {
                                            Heading { level: HeadingLevel::Subsection, "Account details" }
                                            UserDetails { user: user.clone(), on_created: |_| {} }
                                            HostStatsPreference { id: user.id, visible: user.show_host_stats }
                                        }
                                        section { class: "user-profiles",
                                            Heading { level: HeadingLevel::Subsection, "Linked profiles" }
                                            PlexProfileForm { id: user.id, initial: user.plex_profile_id, profiles }
                                            SteamProfileForm { id: user.id, initial: user.steam_id.clone() }
                                        }
                                        section { class: "user-password-reset",
                                            Heading { level: HeadingLevel::Subsection, "Reset password" }
                                            PasswordReset { id: user.id, is_admin: user.is_admin }
                                        }
                                    }
                                }
                            }
                        }
                    }
                },
                Some(Err(_)) => rsx! { Notice { kind: NoticeKind::Error, "Could not load users. Check your session and reload." } },
                None => rsx! { p { "Loading users…" } },
            }
        }
    }
}

#[derive(Clone, Copy)]
struct UserDirectory(Resource<Result<Vec<User>, ServerFnError>>);

impl UserDirectory {
    fn insert(mut self, user: User) {
        if let Some(Ok(accounts)) = self.0.write().as_mut() {
            accounts.push(user);
            sort_users(accounts);
        }
    }

    fn update(mut self, id: i64, update: impl FnOnce(&mut User)) {
        let mut result = self.0.write();
        if let Some(Ok(accounts)) = result.as_mut() {
            if let Some(user) = accounts.iter_mut().find(|user| user.id == id) {
                update(user);
                sort_users(accounts);
            }
        }
    }
}

fn sort_users(accounts: &mut [User]) {
    accounts.sort_by(|a, b| {
        b.is_admin
            .cmp(&a.is_admin)
            .then_with(|| a.username.cmp(&b.username))
    });
}

#[component]
fn UserDetails(#[props(default)] user: Option<User>, on_created: EventHandler<User>) -> Element {
    let id = user.as_ref().map(|user| user.id);
    let form_id = id.map_or_else(|| "new-user".to_owned(), |id| format!("user-{id}"));
    let mut username = use_signal(|| {
        user.as_ref()
            .map_or_else(String::new, |user| user.username.clone())
    });
    let mut first = use_signal(|| {
        user.as_ref()
            .map_or_else(String::new, |user| user.first_name.clone())
    });
    let mut last = use_signal(|| {
        user.as_ref()
            .map_or_else(String::new, |user| user.last_name.clone())
    });
    let mut password = use_signal(String::new);
    let submission = use_form_submission();
    let directory = use_context::<UserDirectory>();

    rsx! {
        form { method: "post", onmounted: move |_| submission.mounted(), onsubmit: move |event| {
            event.prevent_default();
            async move {
                if !submission.begin() { return; }
                let (submitted_username, submitted_first, submitted_last) = (username(), first(), last());
                let Some(id) = id else {
                    let result = create_user(submitted_username, submitted_first, submitted_last, password()).await;
                    submission.finish();
                    match result {
                        Ok(CreateUser::Created(user)) => {
                            password.set(String::new());
                            on_created.call(user);
                        }
                        Ok(CreateUser::Invalid(message)) => submission.report(Ok(Some(message)), "User added."),
                        Err(error) => submission.report(Err(error), "User added."),
                    }
                    return;
                };
                let result = edit_user(id, submitted_username.clone(), submitted_first.clone(), submitted_last.clone()).await;
                submission.finish();
                if matches!(result, Ok(None)) {
                    let saved_username = submitted_username.trim().to_ascii_lowercase();
                    let saved_first = submitted_first.trim().to_owned();
                    let saved_last = submitted_last.trim().to_owned();
                    directory.update(id, |user| {
                        user.username = saved_username.clone();
                        user.first_name = saved_first.clone();
                        user.last_name = saved_last.clone();
                    });
                    username.set(saved_username);
                    first.set(saved_first);
                    last.set(saved_last);
                }
                submission.report(result, "Details saved.");
            }
        },
            TextField { id: "{form_id}-username", label: "Username", name: "username", autocomplete: "off", value: "{username}", required: true, maxlength: "40", autocapitalize: "none", spellcheck: false, readonly: (submission.pending)(),
                onmounted: move |event: MountedEvent| async move { if id.is_none() { let _ = event.set_focus(true).await; } },
                oninput: move |event: FormEvent| username.set(event.value()) }
            TextField { id: "{form_id}-first", label: "First name", name: "first_name", autocomplete: "off", value: "{first}", required: true, maxlength: "80", readonly: (submission.pending)(),
                oninput: move |event: FormEvent| first.set(event.value()) }
            TextField { id: "{form_id}-last", label: "Last name", name: "last_name", autocomplete: "off", value: "{last}", required: true, maxlength: "80", readonly: (submission.pending)(),
                oninput: move |event: FormEvent| last.set(event.value()) }
            if id.is_none() {
                PasswordField { id: "new-user-password".to_owned(), label: "Password", password, readonly: (submission.pending)() }
            }
            Button { style: ButtonStyle::Primary, submit: true, disabled: submission.disabled(),
                if id.is_some() { "Save details" } else { "Add user" }
            }
            FormNotice { notice: (submission.notice)() }
        }
    }
}

#[component]
fn HostStatsPreference(id: i64, visible: bool) -> Element {
    let submission = use_form_submission();
    let directory = use_context::<UserDirectory>();
    let mut revision = use_signal(|| 0);

    rsx! {
        div { onmounted: move |_| submission.mounted(),
            Checkbox {
                checked: visible,
                disabled: submission.disabled(),
                revision: revision(),
                style: CheckboxStyle::Labelled,
                on_change: move |checked: bool| async move {
                    if !submission.begin() { return; }
                    let result = save_host_stats_visibility(id, checked).await;
                    if matches!(result, Ok(None)) {
                        directory.update(id, |user| user.show_host_stats = checked);
                    } else {
                        revision += 1;
                    }
                    submission.finish();
                    submission.report(result, "Homepage preference saved.");
                },
                "Show Mint and NAS stats on Home"
            }
            FormNotice { notice: (submission.notice)() }
        }
    }
}

#[component]
fn PasswordReset(id: i64, is_admin: bool) -> Element {
    let mut password = use_signal(String::new);
    let submission = use_form_submission();
    let navigator = crate::card_navigation::use_navigation();
    rsx! {
        form { class: "reset-form", method: "post", onmounted: move |_| submission.mounted(),
            onsubmit: move |event| {
                event.prevent_default();
                async move {
                    if !submission.begin() { return; }
                    let result = reset_password(id, password()).await;
                    submission.finish();
                    if matches!(result, Ok(None)) {
                        password.set(String::new());
                        if is_admin {
                            navigator.reset(crate::AppView::Login {}, None).await;
                            return;
                        }
                    }
                    submission.report(result, "Password reset. All sessions for this user were signed out.");
                }
            },
            PasswordField { id: format!("reset-password-{id}"), label: "New password", password, readonly: (submission.pending)() }
            Button { style: ButtonStyle::Quiet, submit: true, disabled: submission.disabled(), "Reset password" }
            FormNotice { notice: (submission.notice)() }
        }
    }
}

#[component]
fn PasswordField(
    id: String,
    label: &'static str,
    mut password: Signal<String>,
    readonly: bool,
) -> Element {
    rsx! {
        TextField { id, label, name: "password", kind: InputKind::Password, autocomplete: "new-password",
            value: "{password}", required: true, readonly,
            oninput: move |event: FormEvent| password.set(event.value()) }
    }
}

#[derive(Clone, Copy)]
struct FormSubmission {
    ready: Signal<bool>,
    pending: Signal<bool>,
    notice: Signal<Option<(bool, String)>>,
}

fn use_form_submission() -> FormSubmission {
    FormSubmission {
        ready: use_signal(|| false),
        pending: use_context::<Signal<bool>>(),
        notice: use_signal(|| None),
    }
}

impl FormSubmission {
    fn mounted(mut self) {
        self.ready.set(true);
    }

    fn disabled(self) -> bool {
        !(self.ready)() || (self.pending)()
    }

    fn begin(mut self) -> bool {
        if self.disabled() {
            return false;
        }
        self.pending.set(true);
        self.notice.set(None);
        true
    }

    fn finish(mut self) {
        self.pending.set(false);
    }

    fn report(mut self, result: Result<Option<String>, ServerFnError>, success: &str) {
        self.notice.set(Some(form_notice(result, success)));
    }
}

fn form_notice(result: Result<Option<String>, ServerFnError>, success: &str) -> (bool, String) {
    match result {
        Ok(None) => (true, success.to_owned()),
        Ok(Some(message)) => (false, message),
        Err(_) => (
            false,
            "Could not save. Check your session and try again.".to_owned(),
        ),
    }
}

#[component]
fn FormNotice(notice: Option<(bool, String)>) -> Element {
    match notice {
        Some((true, message)) => rsx! { Notice { kind: NoticeKind::Success, "{message}" } },
        Some((false, message)) => rsx! { Notice { kind: NoticeKind::Error, "{message}" } },
        None => rsx! {},
    }
}
