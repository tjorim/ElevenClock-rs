# Privacy and machine policies

For users and administrators: what ElevenClock-rs sends over the network, how to turn that
off, and the settings that an administrator can set for every user of a PC.

## In short

The app makes no network requests, except to check for a newer version, and only when you
click **Check now** or turn on automatic checks. There is no telemetry, upload or crash
reporter. **Copy diagnostics** only copies text to your clipboard.

**GitHub Releases**, **Report a problem**, **User guide**, **What's new** and **Website editor** open a page
in your browser, as does a click on a notification about a new or installed update. The
privacy rules of that website apply. **Website editor** puts your format in the part of the
address after `#`, which your browser does not send to the website.

A copy that your organization provides is brought to your PC from your organization's file
share. If your organization turns that on, it also records who uses it. See
[Inventory and reports](inventory.md).

## Update checks

**When.** A click on **Check now** on the **Support** page of Settings makes one request.
**Check for updates automatically** on the **General** page is off at first. When it is on,
the app checks at most once a day, at the earliest a few minutes after it starts or you
unlock the PC, and shows one notification for each new version. A copy that your
organization provides never checks.

**What is sent, and to whom.** One HTTPS request to GitHub, at `api.github.com`. GitHub sees
your IP address, the app's version and the usual technical details of a web request. The app
sends no name or ID, no login, no cookies and nothing from your settings.

**How long GitHub keeps it.** GitHub decides that. Its
[privacy statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement#security-and-retention)
says that it keeps data for as long as the purpose needs, without a fixed period. We cannot
control or promise the deletion of GitHub's records.

**Behind a proxy.** The check connects directly and does not use the system proxy. If your
network reaches the internet only through a proxy, the app says **Couldn't check for
updates.** The **GitHub Releases** button still works in your browser.

The app never downloads or installs an update. It only tells you that one exists.

**To turn it off,** turn off **Check for updates automatically** and choose **Apply**. Then
nothing is sent unless you click **Check now**.

## Machine policy

For administrators. Two registry values under `HKLM\Software\Policies\ElevenClock-rs` apply
to every user of a PC:

| Value | Turns off | Since |
| --- | --- | --- |
| `DisableUpdateChecks` | All update checks, automatic and by hand | 0.5.0 |
| `DisableWhatsNewNotification` | The Windows notification about what an update changed | 0.6.0 |

Both are read the same way:

| Registry | Result |
| --- | --- |
| Key or value missing, or `REG_DWORD` `0` | Not turned off |
| `REG_DWORD` `1` | Turned off |
| Any other number, type or size | Turned off |
| The value cannot be read, for example access denied | Turned off |

So a mistake in a policy turns the feature off. It never allows network traffic.

Run this as an administrator or SYSTEM:

```bat
reg add "HKLM\Software\Policies\ElevenClock-rs" /v DisableUpdateChecks /t REG_DWORD /d 1 /f
reg add "HKLM\Software\Policies\ElevenClock-rs" /v DisableWhatsNewNotification /t REG_DWORD /d 1 /f
```

To remove a policy, use `reg delete` with the same key and `/v` name. The app only reads the
values, and setup neither creates nor removes them, so deploy them yourself. No restart is
needed. The diagnostics report says what a policy does, not what the registry holds.

**With `DisableUpdateChecks`:**

- **GitHub Releases**, **Check now** and the automatic switch are hidden, and Settings says
  "Update checks are turned off by your organization." An open window follows the change.
- No request and no update notification is made. A request that is under way is cancelled.
- The user's own choice is kept, and applies again when the policy is removed.
- A managed copy does not check anyway, and keeps saying that your organization manages it.

**With `DisableWhatsNewNotification`:** only that notification stays away. The banner in
Settings, the item in the clock's menu and the **What's new** button stay. The two policies
do not affect each other. See
[What users see after an update](installer-deployment.md#what-users-see-after-an-update).
