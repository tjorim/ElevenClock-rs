# Update checks

For developers. Why the app checks at all is in
[ADR 0003](../decisions.md#adr-0003-update-checks). What is sent, to whom and how users and
administrators turn it off is on the [privacy page](../privacy.md). What Settings shows is
in [Settings](settings.md#version-and-update-checks). The code is in
`clock-windows::update_check`.

## Who may check

`UpdateAccess` answers for everything that shows an update control, schedules, starts,
sends or reports a check: managed mode first, then the [machine
policy](../privacy.md#machine-policy), else available. In managed mode or under the policy
no control, wakeup, worker, request or notification is reachable, whatever the preferences
say, and the saved choice is kept. The launcher and the discovery helper never contact
GitHub.

Neither answer is cached. It is read when the app handles an event, when Settings opens, on
the worker right before the request is sent, and before a result is used. A request in
flight is cancelled and its late result discarded.

## The request

- One `GET` of `https://api.github.com/repos/tjorim/ElevenClock-rs/releases/latest` through
  WinHTTP, with `User-Agent: ElevenClock-rs/<version>`. No identifier, credentials,
  cookies, query parameters or preference data.
- Cookies, automatic authentication and redirects are off and TLS certificate validation
  stays on. There is no other endpoint and no HTTP fallback.
- No proxy (`WINHTTP_ACCESS_TYPE_NO_PROXY`): behind a proxy every check fails, and the user
  cannot tell that from being offline. The browser button does use the proxy.
- The response is untrusted. Only `tag_name`, `html_url`, `prerelease` and `draft` are
  decoded, with strict types; the rest is ignored and not kept. The body is capped at
  64 KiB, also without a `Content-Length`, so [release notes must stay
  short](../releasing.md#publishing-a-release).
- A release page is passed to the browser only if it is an HTTPS URL under
  `github.com/tjorim/ElevenClock-rs/releases/tag/`, without credentials, query or fragment.
- Versions are compared as numbers, without build metadata. Drafts and prereleases are
  never offered. Anything malformed is a failure, never an update.
- A result only offers the release page. Nothing is downloaded, installed or replaced, and
  no browser opens by itself. There is no response cache, downloaded file, service or hook.

## Worker

One worker at a time, shared by manual and automatic checks: they never overlap and never
queue. It owns all WinHTTP handles, and only a plain result crosses back: no handles,
response bodies or raw errors. No request, DNS lookup or blocking wait runs in a window
callback or on the sign-in path.

The operations are asynchronous and cancellable, with one 10 s deadline over name
resolution, connection, headers and body: per-operation timeouts alone allow a response
that trickles forever. Cancelling does not wait for the network, and Exit never joins the
worker.

## Scheduling and saved state

- The first automatic check waits at least three minutes after startup, resume or unlock.
  Checks are at most 24 hours apart, and a manual one counts.
- The time of the attempt is saved **before** the request, so restarting or failing cannot
  repeat startup traffic. If it cannot be saved, automatic checks wait a day.
- A clock set back defers the next check; it cannot make a loop. Lock, pause and Explorer
  restarts neither add checks nor revive cancelled ones.
- Failures are quiet for automatic checks, with no retry and no connectivity probe.
- Unauthenticated requests share [60 an hour per IP
  address](https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api).
  A `403` or `429` defers manual and automatic checks until the later of `Retry-After` and
  the limit's reset, or for 24 hours without either. This survives a restart. The app never
  authenticates to raise the limit.
- The preferences keep the opt-in, the last attempt, the last version notified and the
  backoff. A new version is notified once: the marker is saved first, and if that fails
  there is no notification. Writes go through the same session as Apply, so a check cannot
  overwrite a newer choice ([compatibility](preferences.md#compatibility-and-retained-fixtures)).

## Diagnostics

The report holds managed yes/no, the mode and the last kind of result. Never URLs, IP
addresses, headers, response bodies or raw network errors, in the report or the log.

Tests use scripted responses and a local server, never GitHub.
