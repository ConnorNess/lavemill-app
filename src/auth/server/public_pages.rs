use dioxus::server::axum::response::Html;

pub(super) async fn about() -> Html<String> {
    page(
        "Lavemill",
        r#"
        <p>Lavemill is a private, self-hosted app for an invited household to manage shared to-dos,
        shopping lists, recipes, and calendars.</p>
        <p>Household members can connect Google Calendar or Outlook and choose a calendar to share.
        Lavemill reads basic event details to show upcoming events on Home and in Calendar.</p>
        <p><a href="/">Open the household app</a></p>
        "#,
    )
}

pub(super) async fn privacy() -> Html<String> {
    page(
        "Lavemill Privacy Policy",
        r#"
        <h2>Calendar access</h2>
        <p>Connecting Google Calendar or Outlook is optional and uses the provider’s consent screen.
        Lavemill reads calendar names and identifiers so you can choose a calendar. For the calendar
        you choose to share, it reads event titles, dates, times, available descriptions, and metadata used to handle
        cancellations, time zones, and privacy. Calendar access is read-only.</p>

        <h2>Use and sharing</h2>
        <p>When you turn on <strong>Share with household</strong>, signed-in household members can
        see event titles and the sharing member's first name on Home. Calendar also shows event
        times and available descriptions. Private or confidential events show as <strong>Busy</strong>.
        Lavemill uses calendar data for this feature and does
        not sell it or use it for advertising.</p>
        <p>Lavemill’s use of information received from Google APIs adheres to the
        <a href="https://developers.google.com/terms/api-services-user-data-policy">Google API Services User Data Policy</a>,
        including its Limited Use requirements.</p>

        <h2>Storage and removal</h2>
        <p>The household server stores an encrypted refresh token, the selected calendar identifier,
        and the sharing setting alongside your Lavemill account in its SQLite database.
        Lavemill fetches events when needed and does not save event details in that database.
        Lavemill also uses a session cookie to keep you signed in to the household app.</p>
        <p>In <strong>Calendar → Manage calendars</strong>, turn sharing off to stop showing events
        or choose <strong>Disconnect</strong> to delete the provider’s saved connection, token,
        calendar selection, and sharing setting from the live database. You can also remove
        Lavemill’s permission in your Google or Microsoft account. If the household operator made a
        database backup before you disconnected, the encrypted connection may remain in that backup
        until it is deleted.</p>

        <h2>Contact</h2>
        <p>For privacy questions or help removing your data, contact the household operator who
        gave you access to Lavemill.</p>
        "#,
    )
}

pub(super) async fn terms() -> Html<String> {
    page(
        "Lavemill Terms of Service",
        r#"
        <p>Lavemill is for invited household members. Keep your sign-in details private and share
        only calendars you have permission to share.</p>
        <p>You can turn off calendar sharing or disconnect a provider at any time in
        <strong>Calendar → Manage calendars</strong>. Contact the household operator who gave you
        access if you need help or want to stop using Lavemill.</p>
        "#,
    )
}

fn page(title: &str, content: &str) -> Html<String> {
    Html(format!(
        r#"<!doctype html>
<html lang="en">
<head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <title>{title}</title>
    <style>
        :root {{ color-scheme: light dark; }}
        body {{ max-width: 40rem; margin: 3rem auto; padding: 0 1.25rem;
                font: 1rem/1.6 system-ui, sans-serif; }}
        nav {{ display: flex; flex-wrap: wrap; gap: 0.5rem 1rem; }}
    </style>
</head>
<body>
    <main>
        <h1>{title}</h1>
        {content}
    </main>
    <footer>
        <nav aria-label="Lavemill information">
            <a href="/about">About Lavemill</a>
            <a href="/privacy">Privacy Policy</a>
            <a href="/terms">Terms of Service</a>
        </nav>
    </footer>
</body>
</html>"#
    ))
}
