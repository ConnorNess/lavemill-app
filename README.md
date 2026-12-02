# Lavemill

Household app built with Rust and Dioxus. Build and run in Docker.

## Local dev

```sh
docker compose up --build
docker compose logs -f app
docker compose down
```

Open <http://127.0.0.1:8080/>. Set `LAVEMILL_PORT` in `.env` to change the port. The development Compose file uses this loopback address for sign-in. The first build is slow. Source edits reload automatically. Use `docker compose up app` to skip the SQLite viewer.

## Cloudflare Tunnel deploy

Set `LAVEMILL_ORIGIN` in the host's `.env` to the public HTTPS origin. Point cloudflared at the app's published HTTP port, usually `http://127.0.0.1:8080` when cloudflared runs on the same host.

```sh
docker compose stop sqlite-web
docker compose -f compose.yaml -f compose.deploy.yaml up -d --build --wait app
```

Use both Compose files for every deploy, including after `.env` changes. The override builds in release mode and disables file watching, so the browser has no development reload client. Check `/healthz` through the public URL for HTTP 204.

## Admin

```sh
docker compose run --rm --no-deps app cargo run --locked --no-default-features --features server -- admin init USERNAME FIRST_NAME LAST_NAME
docker compose run --rm --no-deps app cargo run --locked --no-default-features --features server -- admin reset-password
```

Run `admin init` once per database. Quote names with spaces. Manage household accounts in **Users**. Password resets end existing sessions.

## Settings and integrations

Set values in the local `.env` or the server environment. See [.env.example](.env.example). Recreate the app after changing settings.

- `LAVEMILL_TIME_ZONE` sets the household time zone for To-dos. Default is `Europe/London`.
- Set `LAVEMILL_SEERR_URL`, `LAVEMILL_PLEX_URL`, `LAVEMILL_KOMGA_URL`, `LAVEMILL_FOUNDRY_URL`, or `LAVEMILL_BOOKSTACK_URL` to add Home shortcuts. Use full HTTP(S) URLs.
- Plex activity uses `LAVEMILL_TAUTULLI_URL` and `LAVEMILL_TAUTULLI_API_KEY`. Enable Tautulli's API and use a base URL reachable from the container. Header auth needs Tautulli 2.18 or later. Assign Plex Home profiles in **Users**.
- Steam activity uses `LAVEMILL_STEAM_API_KEY`. Add the member's SteamID64 in **Users** with their permission. Their Steam **Game details** must be public. Clear the ID to stop sharing.
- Linux Mint stats use `LAVEMILL_GLANCES_URL`. Set it to the private Glances base URL, for example `http://192.168.178.38:61208`. From the running app container, check that `/api/4/cpu`, `/api/4/mem`, and `/api/4/uptime` return JSON.
- Synology NAS stats use `LAVEMILL_SYNOLOGY_GLANCES_URL`. Set it in your local `.env` to the NAS Glances base URL, for example `http://nas-hostname:61208`. For Volume 1 usage, `/api/4/fs` must report the read-only `/mnt/volume1` mount.

## Calendar OAuth

Register the exact callback URL at `LAVEMILL_ORIGIN` with each provider. Open Lavemill at that origin when linking an account.

| Provider | Setup | Callback path |
| --- | --- | --- |
| Google | Enable Calendar API and create a Web OAuth client. Add test users if the app is in Testing mode. | `/calendar/google/callback` |
| Outlook | Register an Entra Web app for personal Microsoft accounts. Grant delegated `Calendars.Read`. | `/calendar/outlook/callback` |

Set `LAVEMILL_GOOGLE_CLIENT_ID`, `LAVEMILL_GOOGLE_CLIENT_SECRET`, and `LAVEMILL_GOOGLE_TOKEN_KEY`. For Outlook, use the corresponding `LAVEMILL_OUTLOOK_` variables and the Entra secret value.

Generate a separate token key for each provider. Keep the keys across deploys and backups. Changing a key requires members to reconnect.

```sh
python -c "import secrets; print(secrets.token_urlsafe(32))"
```

In **Calendar → Manage calendars**, connect the provider, pick a calendar, and enable **Share with household**. Home shows each event’s title and the sharing member’s first name. Calendar also shows description previews and lets household members open the full event details. Private events appear as Busy.

### Deploy the public OAuth pages

After updating the host checkout to a revision with the public pages, run this from the Lavemill directory on the Docker host:

```sh
docker compose -f compose.yaml -f compose.deploy.yaml up -d --build --force-recreate --wait app
```

Recreating the container picks up changes to the bind-mounted source with release-mode file watching disabled. Keep the existing `.env` and SQLite volume. From a signed-out browser, visit `/about`, `/privacy`, and `/terms` at the public HTTPS origin. The about page should link to the policy and terms. The root should show the app sign-in, and `/api/calendar/agenda` should return HTTP 401.

### Move Google Calendar to In production

1. Open **Google Auth Platform → Branding** in the existing project. Set the app name to **Lavemill** and select a monitored **User support email**. Fill in **Developer contact information**. Add the registrable domain as an **Authorized domain** (for example, `bedivere.dev` for `lavemill.bedivere.dev`). Verify domain ownership using a Search Console **Domain** property and its DNS record with a Google account that is a project Owner or Editor. [Google Branding](https://support.google.com/cloud/answer/15549049) · [Search Console](https://support.google.com/webmasters/answer/9008080)
2. Set **Application home page** to the public HTTPS origin plus `/about`, **Privacy policy** to `/privacy`, and **Terms of service** to `/terms`. Enter full HTTPS URLs. Save Branding. If Google presents a required branding check, complete it and select **Publish branding** when prompted. Keep the working OAuth client and its callback.
3. In **Audience**, keep **External**, select **Publish app**, and confirm **In production**. For a limited audience of fewer than 100 people, Google allows use without full OAuth scope verification, with an unverified-app warning and user cap where applicable. Publishing and OAuth scope verification are separate. [Google Audience](https://support.google.com/cloud/answer/15549945) · [Limited-audience exception](https://support.google.com/cloud/answer/13464323)
4. In Lavemill, open **Calendar → Manage calendars → Reconnect Google Calendar** and grant access again. Reconnecting clears the selected calendar and its sharing flag. Select the calendar again, turn on **Share with household**, and verify that events appear on Home or Calendar. Repeat for each household member who connected during Testing. Check again more than seven days after reconnecting to verify that the connection outlasts the Testing token lifetime. [Google refresh token lifetime](https://developers.google.com/identity/protocols/oauth2#expiration)

### Outlook consent links

For personal Microsoft accounts, Lavemill requests delegated `Calendars.Read` for full event descriptions and `offline_access` for refresh tokens. Existing `Calendars.ReadBasic` connections can still show basic event details. To enable descriptions, add `Calendars.Read` to the app registration, choose **Calendar → Manage calendars → Reconnect Outlook**, and then select the calendar and turn sharing back on. [Graph permissions](https://learn.microsoft.com/en-us/graph/permissions-reference#calendarsread)

This flow has no Google-style Testing-to-production switch or publisher verification requirement. Microsoft’s publisher verification affects consent policies for organizational tenants. [Publisher verification](https://learn.microsoft.com/en-us/entra/identity-platform/publisher-verification-overview)

In **Microsoft Entra → App registrations → Lavemill → Branding & properties**, set the **Privacy statement URL** and **Terms of service URL** to the same public `/privacy` and `/terms` HTTPS URLs. If using the Microsoft Graph-format app manifest, these are the `info.privacy` and `info.termsOfService` fields. Microsoft recommends both links for apps available to personal Microsoft accounts and documents a consent alert for missing links on multitenant apps. Verify with a personal Outlook account by connecting in **Calendar → Manage calendars** and sharing a calendar. [Microsoft consent links](https://learn.microsoft.com/en-us/entra/identity-platform/howto-add-terms-of-service-privacy-statement) · [Microsoft Graph app manifest](https://learn.microsoft.com/en-us/entra/identity-platform/reference-microsoft-graph-app-manifest#info-attribute)

## SQLite

Compose stores `/data/lavemill.sqlite3` in `household-data`. Outside Compose, `LAVEMILL_DATABASE_PATH` defaults to `data/lavemill.sqlite3`. `docker compose down -v` deletes the volume.

```sh
docker compose exec app sqlite3 /data/lavemill.sqlite3 .schema
```

The local viewer defaults to <http://127.0.0.1:8082/> (`LAVEMILL_DB_VIEWER_PORT`). It's read-only and unauthenticated. Use it with dev data only.

Add numbered SQL files under `src/migrations/` and register them in `MIGRATIONS` in `src/database.rs`. Leave applied migrations alone.

## Checks

```sh
docker compose run --rm --no-deps app cargo fmt --check
docker compose run --rm --no-deps app cargo test --locked --no-default-features --features server
docker compose run --rm --no-deps app cargo check --locked --no-default-features --features web --target wasm32-unknown-unknown
```

Run `docker compose run --rm --no-deps app cargo generate-lockfile` when updating the lockfile.
