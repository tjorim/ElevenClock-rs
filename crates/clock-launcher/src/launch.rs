//! What the launcher does when it is started.
//!
//! The flow is plain code over a [`Host`], the few things only the operating system
//! can answer: is the app running, does the installer's entry exist, start a program,
//! show a message. Files are real files, so the whole flow runs against a temporary
//! folder on any host, with a scripted `Host`, and on Windows against the real one.
//!
//! In order: refuse a mixed install; if the app is running, start it and stage a
//! reachable central copy for the next start; otherwise find, probe and validate the
//! central copy; copy it when its hash differs; refresh the local launcher and remember
//! the source; start the local app. Anything that goes wrong on the way to a fresh copy
//! falls back to the local copy that is already there, applying a staged update when
//! the share cannot be reached.
use crate::{
    args::Launch,
    fsops::{self, install, install_running},
    inventory_support::Code,
    pe, sha256,
    source::{
        self, APP_EXE, LAUNCHER_EXE, LAUNCHER_OLD, LINKS_FILE, Listed, ListedDigest, Probe,
        STATE_FILE, SUMS, check_sums, listed_digest,
    },
};
use clock_windows::{startup::RunKey, template_protocol::Registration};
use std::{
    any::Any,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

/// How long an unreachable central copy may hold the launch up.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(3);
/// How long a known update may take to read once the share has answered. Longer than
/// [`PROBE_TIMEOUT`], so a slow link copies instead of falling back as unreachable.
pub const COPY_TIMEOUT: Duration = Duration::from_secs(30);

pub const INSTALLED_COPY: &str = "ElevenClock-rs is already installed for this account; \
    uninstall it first. The managed copy and the installed copy cannot share a folder.";
const NO_SOURCE: &str = "ElevenClock-rs could not be started: the central copy cannot be \
    reached and this PC has no local copy yet. Connect to the company network or VPN and \
    start ElevenClock-rs again.";
const BAD_SOURCE: &str = "ElevenClock-rs could not be started: the central copy is not a \
    valid ElevenClock-rs program. Ask your administrator.";
const NOT_COPIED: &str = "ElevenClock-rs could not be started: copying it to this PC failed. \
    Try again, or ask your administrator.";
const NOT_STARTED: &str = "ElevenClock-rs could not be started.";
const NOT_RECORDED: &str = "ElevenClock-rs was started, but this PC could not remember where \
    the central copy is. It will not update at sign-in until you start ElevenClock-rs from the \
    central folder again.";

/// The process exit code: every outcome has one and a log line.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Exit {
    Done,
    Internal,
    Usage,
    /// The installer's copy owns the folder.
    Refused,
    /// No usable central copy and no local copy.
    NoCopy,
    StartFailed,
    UninstallIncomplete,
}
impl Exit {
    pub fn code(self) -> u8 {
        match self {
            Self::Done => 0,
            Self::Internal => 1,
            Self::Usage => 2,
            Self::Refused => 3,
            Self::NoCopy => 4,
            Self::StartFailed => 5,
            Self::UninstallIncomplete => 6,
        }
    }
}

/// App refresh result, independent of diagnostic wording and launcher self-update.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefreshOutcome {
    NotAttempted,
    Updated,
    Unchanged,
    SkippedRunning,
    SkippedCheckFailed,
    SourceUnreachable,
    SourceInvalid,
    CopyFailed,
}

/// Process creation does not establish that the clock is healthy or remains running.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LaunchOutcome {
    NotAttempted,
    ProcessCreated,
    StartFailed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Observation {
    pub exit: Exit,
    /// This run established that the local launcher matches its refresh source.
    /// Freshness evidence only: this is not helper-protocol version negotiation.
    pub local_launcher_current: bool,
    pub refresh: RefreshOutcome,
    pub launch: LaunchOutcome,
    /// A refresh failed and an existing local executable was used instead.
    pub fallback: bool,
    /// A verified staged update is waiting for the next start with the app not running.
    pub update_staged: bool,
}

/// Whether the app is running for this user and session.
pub enum Claim {
    /// Not running. The value keeps the per-user instance claimed, so the app cannot
    /// start while its file is being replaced; drop it before starting the app.
    Free(Box<dyn Any>),
    Running,
    /// The check itself failed; treated like running, because replacing a file that
    /// might be in use is the one thing that must not happen.
    Unknown,
}

pub trait Host {
    /// The installer's uninstall entry exists for this account.
    fn installer_entry_present(&mut self) -> bool;
    fn claim_instance(&mut self) -> Claim;
    /// Start the app, detached, and let it take the foreground.
    fn start_app(&mut self, exe: &Path, args: &[OsString]) -> io::Result<()>;
    fn show_error(&mut self, message: &str);
    /// One decision per line, no paths or user names.
    fn log(&mut self, line: &str);
    /// Fixed support codes, independent of human log messages.
    fn support_issue(&mut self, _code: Code) {}
    /// Called just before `target` is swapped for a verified copy. Tests fail it to
    /// simulate an interrupted copy.
    fn before_replace(&mut self, _target: &Path) -> io::Result<()> {
        Ok(())
    }
    /// The Run value and its Windows flag.
    fn run_key(&mut self) -> &mut dyn RunKey;
    /// Register `elevenclock:` links for `app` unless someone else holds them.
    fn register_template_handler(&mut self, app: &Path) -> io::Result<Registration>;
    fn remove_template_handler(&mut self, _app: &Path) -> io::Result<bool> {
        Ok(false)
    }
    fn restore_template_handler(&mut self, _app: &Path) -> io::Result<()> {
        Ok(())
    }
}

/// The facts about this run that do not depend on the arguments.
pub struct Context {
    /// `%LOCALAPPDATA%\Programs\ElevenClock-rs`.
    pub destination: PathBuf,
    /// This launcher's own file.
    pub own_exe: PathBuf,
    pub probe_timeout: Duration,
    /// Used only when a checksum list already shows that the local copy must change,
    /// or when there is no local copy yet and a list is present.
    pub copy_timeout: Duration,
}

/// The files the launcher manages in the destination folder, and no others.
pub struct Layout {
    destination: PathBuf,
}
impl Layout {
    pub fn new(destination: &Path) -> Self {
        Self {
            destination: destination.to_path_buf(),
        }
    }
    pub fn app(&self) -> PathBuf {
        self.destination.join(APP_EXE)
    }
    pub fn launcher(&self) -> PathBuf {
        self.destination.join(LAUNCHER_EXE)
    }
    pub fn launcher_old(&self) -> PathBuf {
        self.destination.join(LAUNCHER_OLD)
    }
    pub fn state(&self) -> PathBuf {
        self.destination.join(STATE_FILE)
    }
    pub fn links(&self) -> PathBuf {
        self.destination.join(LINKS_FILE)
    }
}

/// A short, path-free description of an I/O failure for the log.
pub fn describe(error: &io::Error) -> String {
    match error.raw_os_error() {
        Some(code) => format!("{:?}, os error {code}", error.kind()),
        None => format!("{:?}", error.kind()),
    }
}

/// Why there is no fresh copy.
enum Problem {
    Unreachable,
    Invalid,
    NotCopied,
}
impl Problem {
    fn outcome(&self) -> RefreshOutcome {
        match self {
            Self::Unreachable => RefreshOutcome::SourceUnreachable,
            Self::Invalid => RefreshOutcome::SourceInvalid,
            Self::NotCopied => RefreshOutcome::CopyFailed,
        }
    }

    fn message(&self) -> &'static str {
        match self {
            Self::Unreachable => NO_SOURCE,
            Self::Invalid => BAD_SOURCE,
            Self::NotCopied => NOT_COPIED,
        }
    }
}

pub fn launch(host: &mut dyn Host, ctx: &Context, request: &Launch) -> Exit {
    observe_launch(host, ctx, request).exit
}

/// Execute best-effort reporting only after launch decisions have completed.
/// Neither an adapter error nor panic can change the launcher's exit code.
/// The native adapter chooses a known-compatible local helper before spawning it.
pub fn report_after(
    observation: Observation,
    report: impl FnOnce(Observation) -> io::Result<()>,
) -> Exit {
    if observation.exit != Exit::Refused {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| report(observation)));
    }
    observation.exit
}

/// Returns structured decisions without collecting identity, writing inventory or
/// invoking a reporting callback. The shipping entry point uses only the exit code.
pub fn observe_launch(host: &mut dyn Host, ctx: &Context, request: &Launch) -> Observation {
    let mut observation = decide_launch(host, ctx, request);
    observation.update_staged = pending_staged_update(ctx);
    observation
}

fn decide_launch(host: &mut dyn Host, ctx: &Context, request: &Launch) -> Observation {
    let layout = Layout::new(&ctx.destination);
    if host.installer_entry_present() {
        host.log("refused: installed copy");
        // A sign-in start shows no message boxes, only the log.
        if !request.quiet {
            host.show_error(INSTALLED_COPY);
        }
        return Observation {
            exit: Exit::Refused,
            local_launcher_current: false,
            refresh: RefreshOutcome::NotAttempted,
            launch: LaunchOutcome::NotAttempted,
            fallback: false,
            update_staged: false,
        };
    }
    // A launcher parked by an earlier self-update (`install_running`) can only be
    // deleted once the process that held it has ended. Best effort: it stays while
    // the old launcher is still the one running.
    let _ = fs::remove_file(layout.launcher_old());
    // Staged copies of an earlier, interrupted run (a kill or power loss skips the
    // cleanup that normally removes them).
    fsops::sweep_stale_staged(&ctx.destination);
    // A running app is never replaced. The share is consulted after the start, to
    // stage an update for the next run.
    let claim = host.claim_instance();
    let local_copy = layout.app().is_file();
    if local_copy && !matches!(claim, Claim::Free(_)) {
        host.log(match claim {
            Claim::Running => "skipped: running",
            _ => "skipped: running check failed",
        });
        let refresh = if matches!(claim, Claim::Running) {
            RefreshOutcome::SkippedRunning
        } else {
            RefreshOutcome::SkippedCheckFailed
        };
        drop(claim);
        // The running app is already on screen: bring Settings forward first, and only
        // then look at the share, so a slow or absent share never delays the user.
        // Refresh is skipped, so launcher freshness cannot come from the share copy.
        // The started file and the local launcher are both readable here: matching
        // hashes let a share/staging start still report.
        let local_launcher_current = started_launcher_matches_local(ctx, &layout);
        let observation = started(
            host,
            request,
            &layout,
            refresh,
            false,
            local_launcher_current,
        );
        if refresh == RefreshOutcome::SkippedRunning {
            stage_update(host, ctx, request, &layout);
        }
        return observation;
    }
    let mut unread_launcher = None;
    let (refresh, fallback, local_launcher_current) = match refresh(host, ctx, request, &layout) {
        Ok(refreshed) => {
            unread_launcher = refreshed.unread_launcher;
            (refreshed.outcome, false, refreshed.launcher_current)
        }
        Err(problem) if local_copy => {
            // The share is not there, but an update fetched while the app was running
            // is. The claim is still held, so the app cannot start mid-replace.
            if matches!(problem, Problem::Unreachable) {
                apply_staged_update(host, ctx, &layout);
            }
            host.log("using the local copy");
            (problem.outcome(), true, false)
        }
        Err(problem) => {
            drop(claim);
            host.log("no copy to start");
            if !request.quiet {
                host.show_error(problem.message());
            }
            return Observation {
                exit: Exit::NoCopy,
                local_launcher_current: false,
                refresh: problem.outcome(),
                launch: LaunchOutcome::NotAttempted,
                fallback: false,
                update_staged: false,
            };
        }
    };
    drop(claim);
    let observation = started(
        host,
        request,
        &layout,
        refresh,
        fallback,
        local_launcher_current,
    );
    if let Some(central) = unread_launcher {
        check_unread_launcher(host, ctx, &layout, central);
    }
    observation
}

/// A stale list can keep the central launcher from ever being read. Its size shows most
/// such cases. Only a report, and after the start, so it never holds the app up.
fn check_unread_launcher(host: &mut dyn Host, ctx: &Context, layout: &Layout, central: PathBuf) {
    let size = |path: &Path| fs::metadata(path).ok().map(|metadata| metadata.len());
    let there = source::with_timeout(ctx.probe_timeout, move || size(&central)).flatten();
    if let (Some(there), Some(here)) = (there, size(&layout.launcher()))
        && there != here
    {
        report_unlisted_launcher(host);
    }
}

fn report_unlisted_launcher(host: &mut dyn Host) {
    host.support_issue(Code::LauncherRefreshFailed);
    host.log("launcher on the share does not match its checksum list");
}

fn started(
    host: &mut dyn Host,
    request: &Launch,
    layout: &Layout,
    refresh: RefreshOutcome,
    fallback: bool,
    local_launcher_current: bool,
) -> Observation {
    let exit = start(host, request, layout);
    // After the start, so it can never hold the app up.
    if exit == Exit::Done {
        register_links_once(host, layout);
    }
    Observation {
        exit,
        local_launcher_current,
        refresh,
        fallback,
        launch: if exit == Exit::Done {
            LaunchOutcome::ProcessCreated
        } else {
            LaunchOutcome::StartFailed
        },
        update_staged: false,
    }
}

/// Template links are on by default in the managed copy. The first start that gets
/// this far decides, and the marker file records it, so that links the user turns off
/// stay off. The marker is written first: a crash in between then leaves the links off
/// rather than letting a later run turn them back on. A failure removes it, so the
/// next start tries again.
fn register_links_once(host: &mut dyn Host, layout: &Layout) {
    let marker = layout.links();
    let written = match marker.try_exists() {
        Ok(true) => return,
        Ok(false) => fs::write(&marker, b"Template links have been set up once.\n"),
        Err(error) => Err(error),
    };
    if let Err(error) = written {
        host.log(&format!(
            "template links not registered: {}",
            describe(&error)
        ));
        return;
    }
    match host.register_template_handler(&layout.app()) {
        Ok(Registration::Added) => host.log("template links registered"),
        Ok(Registration::AlreadyOn) => host.log("template links already registered"),
        Ok(Registration::OtherOwner) => {
            host.log("template links belong to another copy or program: left alone");
        }
        Err(error) => {
            host.log(&format!(
                "template links not registered: {}",
                describe(&error)
            ));
            let _ = fs::remove_file(&marker);
        }
    }
}

/// The executing launcher and the local launcher are the same bytes. Used when the
/// app is already running, so this run never refreshed the local launcher from the
/// share, but a share/staging start can still prove the local helper is current.
fn started_launcher_matches_local(ctx: &Context, layout: &Layout) -> bool {
    fsops::hash_of(&ctx.own_exe)
        .zip(fsops::hash_of(&layout.launcher()))
        .is_some_and(|(started, local)| started == local)
}

/// True when a staged file's content matches the hash in its name and that hash is
/// not the local app. Inventory uses this to tell "pending next start" from a
/// running app that was not reached.
fn pending_staged_update(ctx: &Context) -> bool {
    let layout = Layout::new(&ctx.destination);
    let local = fsops::hash_of(&layout.app());
    fsops::staged_updates(&ctx.destination)
        .into_iter()
        .any(|(path, digest)| local != Some(digest) && fsops::hash_of(&path) == Some(digest))
}

fn start(host: &mut dyn Host, request: &Launch, layout: &Layout) -> Exit {
    match host.start_app(&layout.app(), &request.app_args) {
        Ok(()) => {
            host.log("started");
            Exit::Done
        }
        Err(error) => {
            host.log(&format!("start failed: {}", describe(&error)));
            if !request.quiet {
                host.show_error(NOT_STARTED);
            }
            Exit::StartFailed
        }
    }
}

/// The central copy of the app, or the fact that a checksum list already matches
/// the local copy so the executable was not read.
enum Central {
    Current {
        folder: PathBuf,
        launcher: ListedDigest,
    },
    Copy {
        folder: PathBuf,
        launcher: ListedDigest,
        bytes: Vec<u8>,
        digest: sha256::Digest,
    },
}
impl Central {
    fn folder(&self) -> &Path {
        match self {
            Self::Current { folder, .. } | Self::Copy { folder, .. } => folder,
        }
    }
    /// What the checksum list says about the launcher beside the app.
    fn launcher(&self) -> ListedDigest {
        match self {
            Self::Current { launcher, .. } | Self::Copy { launcher, .. } => *launcher,
        }
    }
}

/// Finds, reads and validates the central copy of the app. Logs what it decides.
/// When `SHA256SUMS.txt` lists a hash equal to the local app, the executable is not
/// read. When that listed hash is the one of a staged update, the staged file is used
/// instead of the share. Otherwise, when it differs, or there is no local copy and a list
/// is present, the read uses [`Context::copy_timeout`]. Without a usable list, today's
/// probe timeout still covers the executable read.
fn fetch_central(
    host: &mut dyn Host,
    ctx: &Context,
    request: &Launch,
    layout: &Layout,
) -> Result<Central, Problem> {
    let own_folder = ctx.own_exe.parent().unwrap_or(Path::new(""));
    let state = fsops::read_limited(&layout.state())
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok());
    let Some(folder) = source::resolve(
        request.source.as_deref(),
        own_folder,
        &ctx.destination,
        state.as_deref(),
    ) else {
        host.log("source unreachable: none known");
        return Err(Problem::Unreachable);
    };
    // The local folder is never a source: copying it onto itself would only ever
    // overwrite the record of where the real one is. The text comparison is the fast
    // path; the probe also catches junctions and short names.
    if source::same_folder(&folder, &ctx.destination) {
        host.log("source unreachable: it is the local folder");
        return Err(Problem::Unreachable);
    }
    let found = match source::probe(&folder, &ctx.destination, ctx.probe_timeout) {
        Probe::Found(found) => found,
        Probe::IsDestination => {
            host.log("source unreachable: it is the local folder");
            return Err(Problem::Unreachable);
        }
        Probe::Unreachable => {
            host.log("source unreachable");
            return Err(Problem::Unreachable);
        }
    };
    let sums = source::read_bounded(&folder.join(SUMS), ctx.probe_timeout)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok());
    let listed = sums
        .as_deref()
        .map(|list| listed_digest(list, found.name))
        .unwrap_or(ListedDigest::NotListed);
    let launcher = sums
        .as_deref()
        .map(|list| listed_digest(list, LAUNCHER_EXE))
        .unwrap_or(ListedDigest::NotListed);
    let local = fsops::hash_of(&layout.app());
    if let (ListedDigest::Hash(expected), Some(local)) = (listed, local)
        && expected == local
    {
        return Ok(Central::Current { folder, launcher });
    }
    let (staged, timeout) = match listed {
        ListedDigest::Hash(expected) => (staged_bytes(ctx, &expected), ctx.copy_timeout),
        _ => (None, ctx.probe_timeout),
    };
    let bytes = match staged.map_or_else(|| source::read_bounded(&found.path, timeout), Ok) {
        Ok(bytes) => bytes,
        Err(error) => {
            host.log(&format!("source unreachable: {}", describe(&error)));
            return Err(Problem::Unreachable);
        }
    };
    let digest = sha256::digest(&bytes);
    if let Err(rejection) = pe::validate(&bytes, APP_EXE) {
        host.log(&format!("source invalid: {}", rejection.describe()));
        return Err(Problem::Invalid);
    }
    if sums.is_some_and(|list| check_sums(&list, found.name, &digest) == Listed::Differs) {
        host.log("source invalid: does not match its checksum list");
        return Err(Problem::Invalid);
    }
    Ok(Central::Copy {
        folder,
        launcher,
        bytes,
        digest,
    })
}

/// The listed app, when an earlier run already staged it. `None` when it is not there or
/// its content does not have that hash, so the share is read.
fn staged_bytes(ctx: &Context, expected: &sha256::Digest) -> Option<Vec<u8>> {
    fsops::read_limited(&fsops::staged_update_path(&ctx.destination, expected))
        .ok()
        .filter(|bytes| sha256::digest(bytes) == *expected)
}

/// What [`refresh`] did.
struct Refreshed {
    outcome: RefreshOutcome,
    launcher_current: bool,
    /// The central launcher, when the checksum list made reading it unnecessary.
    unread_launcher: Option<PathBuf>,
}

/// Brings the local app up to the central copy, then the launcher and the record of
/// where the source is. Logs what it decides.
fn refresh(
    host: &mut dyn Host,
    ctx: &Context,
    request: &Launch,
    layout: &Layout,
) -> Result<Refreshed, Problem> {
    let central = fetch_central(host, ctx, request, layout)?;
    let folder = central.folder().to_path_buf();
    let listed_launcher = central.launcher();
    let outcome = match central {
        Central::Current { .. } => {
            host.log("unchanged");
            RefreshOutcome::Unchanged
        }
        Central::Copy { bytes, digest, .. } => {
            let app = layout.app();
            if fsops::hash_of(&app) == Some(digest) {
                host.log("unchanged");
                RefreshOutcome::Unchanged
            } else {
                match install(&app, &bytes, || host.before_replace(&app)) {
                    Ok(()) => {
                        host.log("updated");
                        RefreshOutcome::Updated
                    }
                    Err(error) => {
                        host.log(&format!("update failed: {}", describe(&error)));
                        return Err(Problem::NotCopied);
                    }
                }
            }
        }
    };
    // The local copy now matches the share, so anything staged earlier is obsolete.
    fsops::discard_staged_updates(&ctx.destination, None);
    let unread_launcher = matches!(listed_launcher, ListedDigest::Hash(expected)
        if fsops::hash_of(&layout.launcher()) == Some(expected))
    .then(|| folder.join(LAUNCHER_EXE));
    let launcher_current =
        unread_launcher.is_some() || refresh_launcher(host, ctx, layout, &folder, listed_launcher);
    if !remember_source(host, layout, &folder) && !request.quiet {
        host.show_error(NOT_RECORDED);
    }
    Ok(Refreshed {
        outcome,
        launcher_current,
        unread_launcher,
    })
}

/// While the app runs it cannot be replaced, but the share may be reachable right now
/// and may not be at the next sign-in. Keep a verified copy beside the app, to be
/// swapped in at the next start (see [`apply_staged_update`]). Never touches the
/// running app; every failure is only logged.
fn stage_update(host: &mut dyn Host, ctx: &Context, request: &Launch, layout: &Layout) {
    let Ok(central) = fetch_central(host, ctx, request, layout) else {
        return;
    };
    let folder = &ctx.destination;
    let Central::Copy { bytes, digest, .. } = central else {
        // The checksum list already matches what is installed.
        fsops::discard_staged_updates(folder, None);
        host.log("staging: the local copy is current");
        return;
    };
    if fsops::hash_of(&layout.app()) == Some(digest) {
        // Back to what is installed (a rollback on the share): nothing to apply.
        fsops::discard_staged_updates(folder, None);
        host.log("staging: the local copy is current");
        return;
    }
    let staged = fsops::staged_update_path(folder, &digest);
    if fsops::hash_of(&staged) == Some(digest) {
        fsops::discard_staged_updates(folder, Some(&digest));
        host.log("staging: already staged");
        return;
    }
    match install(&staged, &bytes, || host.before_replace(&staged)) {
        Ok(()) => {
            fsops::discard_staged_updates(folder, Some(&digest));
            host.log("update staged");
        }
        Err(error) => host.log(&format!("staging failed: {}", describe(&error))),
    }
}

/// With the app not running and the share out of reach, swap in an update staged by an
/// earlier run. The staged file is checked against the hash in its name and as an app
/// before it is used; a damaged one is removed. Call with the instance claimed.
fn apply_staged_update(host: &mut dyn Host, ctx: &Context, layout: &Layout) {
    let folder = &ctx.destination;
    let app = layout.app();
    let local = fsops::hash_of(&app);
    for (path, digest) in fsops::staged_updates(folder) {
        let bytes = fsops::read_limited(&path).ok();
        let usable = bytes.as_deref().is_some_and(|bytes| {
            sha256::digest(bytes) == digest && pe::validate(bytes, APP_EXE).is_ok()
        });
        let Some(bytes) = bytes.filter(|_| usable) else {
            host.log("staged update damaged: removed");
            let _ = fs::remove_file(&path);
            continue;
        };
        if local == Some(digest) {
            let _ = fs::remove_file(&path);
            continue;
        }
        match install(&app, &bytes, || host.before_replace(&app)) {
            Ok(()) => {
                host.log("staged update applied");
                fsops::discard_staged_updates(folder, None);
                return;
            }
            Err(error) => {
                host.log(&format!("staged update failed: {}", describe(&error)));
                return;
            }
        }
    }
}

/// Best effort: a launcher that cannot be refreshed never keeps the app from starting.
/// True only when this run established that the local file matches its source.
/// This does not establish support for any particular helper protocol.
fn refresh_launcher(
    host: &mut dyn Host,
    ctx: &Context,
    layout: &Layout,
    folder: &Path,
    listed: ListedDigest,
) -> bool {
    let timeout = ctx.probe_timeout;
    let central = folder.join(LAUNCHER_EXE);
    let started_from_share = !ctx
        .own_exe
        .parent()
        .is_some_and(|own| source::same_folder(own, &ctx.destination));
    let (from, read) = match source::read_bounded(&central, timeout) {
        Ok(bytes) => (central, Ok(bytes)),
        // Started from the share, which holds the launcher under another name.
        Err(_) if started_from_share => (
            ctx.own_exe.clone(),
            source::read_bounded(&ctx.own_exe, timeout),
        ),
        // The central folder has no launcher: nothing to refresh from.
        Err(error) if error.kind() == io::ErrorKind::NotFound => return false,
        Err(error) => (central, Err(error)),
    };
    let target = layout.launcher();
    if source::same_folder(&from, &target) {
        return read.is_ok();
    }
    let mut bytes = match read {
        Ok(bytes) => bytes,
        Err(error) => {
            host.support_issue(Code::LauncherRefreshFailed);
            host.log(&format!("launcher refresh skipped: {}", describe(&error)));
            return false;
        }
    };
    if let Err(rejection) = pe::validate(&bytes, LAUNCHER_EXE) {
        host.support_issue(Code::LauncherRefreshFailed);
        host.log(&format!(
            "launcher refresh skipped: {}",
            rejection.describe()
        ));
        return false;
    }
    let digest = sha256::digest(&bytes);
    // The list is about the central file. The fallback above, this running program under
    // another name or from another folder, is not in it.
    let unlisted = source::same_folder(&from, &folder.join(LAUNCHER_EXE))
        && listed != ListedDigest::NotListed
        && listed != ListedDigest::Hash(digest);
    if unlisted {
        report_unlisted_launcher(host);
    }
    if fsops::hash_of(&target) == Some(digest) {
        return true;
    }
    if unlisted {
        if target.exists() || !started_from_share {
            return false;
        }
        // Without a launcher beside it the app is not a managed copy: its sign-in start
        // would never look at the share again. So the first copy is this program, which
        // the user is running already.
        if !source::same_folder(&from, &ctx.own_exe) {
            match source::read_bounded(&ctx.own_exe, timeout) {
                Ok(own) if pe::validate(&own, LAUNCHER_EXE).is_ok() => bytes = own,
                _ => return false,
            }
        }
    }
    let result = install_running(&target, &layout.launcher_old(), &bytes, || {
        host.before_replace(&target)
    });
    match result {
        Ok(()) => {
            host.log("launcher updated");
            true
        }
        Err(error) => {
            host.support_issue(Code::LauncherRefreshFailed);
            host.log(&format!("launcher refresh failed: {}", describe(&error)));
            false
        }
    }
}

/// The local launcher needs to know where to look at the next login.
/// Whether the record is in place afterwards.
fn remember_source(host: &mut dyn Host, layout: &Layout, folder: &Path) -> bool {
    let Some(text) = source::state_text(folder) else {
        host.support_issue(Code::SourceNotRecorded);
        host.log("source not recorded: not storable as text");
        return false;
    };
    let state = layout.state();
    if fsops::read_limited(&state).is_ok_and(|current| current == text.as_bytes()) {
        return true;
    }
    match install(&state, text.as_bytes(), || host.before_replace(&state)) {
        Ok(()) => {
            host.log("source recorded");
            true
        }
        Err(error) => {
            host.support_issue(Code::SourceNotRecorded);
            host.log(&format!("source not recorded: {}", describe(&error)));
            false
        }
    }
}

#[cfg(test)]
mod tests;
