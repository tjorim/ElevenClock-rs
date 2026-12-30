//! The launcher's behaviour end to end, on real files in a temporary folder and a
//! scripted [`Host`]. On Windows the same scenarios run with the real
//! `MoveFileExW`-based replace.
use super::*;
use crate::{
    args::Launch,
    pe::fixture::{app, launcher},
    sha256, source,
    uninstall::uninstall,
};
use clock_windows::startup::{RunEntry, StartupError, command_line};
use std::fs;

const OLD: &str = "build-1";
const NEW: &str = "build-2";

#[derive(Default)]
struct FakeKey {
    command: Option<String>,
    removed: bool,
}
impl RunKey for FakeKey {
    fn read(&mut self) -> Result<RunEntry, StartupError> {
        Ok(RunEntry {
            command: self.command.clone(),
            approved: true,
        })
    }
    fn write(&mut self, command: &str) -> Result<(), StartupError> {
        self.command = Some(command.to_owned());
        Ok(())
    }
    fn remove(&mut self) -> Result<(), StartupError> {
        self.command = None;
        self.removed = true;
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Instance {
    Free,
    Running,
    Unknown,
}

struct FakeHost {
    installer: bool,
    instance: Instance,
    start_fails: bool,
    /// File names whose replace is interrupted.
    interrupted: Vec<&'static str>,
    started: Vec<(PathBuf, Vec<OsString>)>,
    errors: Vec<String>,
    logs: Vec<String>,
    key: FakeKey,
    support_codes: Vec<Code>,
    template_removal_fails: bool,
    template_removal_saw_app: bool,
    template_owned: bool,
    template_restored: bool,
    template_restore_fails: bool,
    template_foreign: bool,
    template_register_fails: bool,
    template_registrations: usize,
}
impl FakeHost {
    fn new() -> Self {
        Self {
            installer: false,
            instance: Instance::Free,
            start_fails: false,
            interrupted: Vec::new(),
            started: Vec::new(),
            errors: Vec::new(),
            logs: Vec::new(),
            key: FakeKey::default(),
            support_codes: Vec::new(),
            template_removal_fails: false,
            template_removal_saw_app: false,
            template_owned: false,
            template_restored: false,
            template_restore_fails: false,
            template_foreign: false,
            template_register_fails: false,
            template_registrations: 0,
        }
    }
    fn logged(&self, line: &str) -> bool {
        self.logs.iter().any(|logged| logged == line)
    }
    fn logged_starting(&self, prefix: &str) -> bool {
        self.logs.iter().any(|logged| logged.starts_with(prefix))
    }
}
impl Host for FakeHost {
    fn installer_entry_present(&mut self) -> bool {
        self.installer
    }
    fn register_template_handler(&mut self, app: &Path) -> io::Result<Registration> {
        // Only for a copy that is in place and has just been started.
        assert!(app.is_file() && !self.started.is_empty());
        self.template_registrations += 1;
        if self.template_register_fails {
            Err(io::Error::other("registry unavailable"))
        } else if self.template_foreign {
            Ok(Registration::OtherOwner)
        } else if std::mem::replace(&mut self.template_owned, true) {
            Ok(Registration::AlreadyOn)
        } else {
            Ok(Registration::Added)
        }
    }
    fn remove_template_handler(&mut self, app: &Path) -> io::Result<bool> {
        self.template_removal_saw_app = app.is_file();
        if self.template_removal_fails {
            Err(io::Error::other("registry unavailable"))
        } else {
            Ok(std::mem::take(&mut self.template_owned))
        }
    }
    fn restore_template_handler(&mut self, app: &Path) -> io::Result<()> {
        assert!(app.exists());
        if self.template_restore_fails {
            return Err(io::Error::other("foreign registration"));
        }
        self.template_restored = true;
        self.template_owned = true;
        Ok(())
    }
    fn claim_instance(&mut self) -> Claim {
        match self.instance {
            Instance::Free => Claim::Free(Box::new(())),
            Instance::Running => Claim::Running,
            Instance::Unknown => Claim::Unknown,
        }
    }
    fn start_app(&mut self, exe: &Path, args: &[OsString]) -> io::Result<()> {
        if self.start_fails {
            return Err(io::Error::other("no"));
        }
        self.started.push((exe.to_path_buf(), args.to_vec()));
        Ok(())
    }
    fn show_error(&mut self, message: &str) {
        self.errors.push(message.to_owned());
    }
    fn log(&mut self, line: &str) {
        self.logs.push(line.to_owned());
    }
    fn before_replace(&mut self, target: &Path) -> io::Result<()> {
        let name = target
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        if self.interrupted.contains(&name) {
            Err(io::Error::other("power cut"))
        } else {
            Ok(())
        }
    }
    fn support_issue(&mut self, code: Code) {
        self.support_codes.push(code);
    }
    fn run_key(&mut self) -> &mut dyn RunKey {
        &mut self.key
    }
}

struct World {
    _dir: tempfile::TempDir,
    share: PathBuf,
    destination: PathBuf,
}
impl World {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let share = dir.path().join("share");
        fs::create_dir(&share).unwrap();
        let destination = dir
            .path()
            .join("local")
            .join("Programs")
            .join("ElevenClock-rs");
        Self {
            _dir: dir,
            share,
            destination,
        }
    }
    /// A world with the managed app on the share.
    fn with_app(build: &str) -> Self {
        let world = Self::new();
        world.publish(build);
        world
    }
    fn publish(&self, build: &str) {
        fs::write(self.share.join(source::APP_EXE), app(build)).unwrap();
    }
    fn publish_sums(&self, build: &str) {
        let digest = sha256::to_hex(&sha256::digest(&app(build)));
        fs::write(
            self.share.join(source::SUMS),
            format!("{digest}  elevenclock-rs.exe\n"),
        )
        .unwrap();
    }
    /// The list as shipped, with a line for the launcher too.
    fn publish_both_sums(&self, app_build: &str, launcher_build: &str) {
        self.publish_sums(app_build);
        let path = self.share.join(source::SUMS);
        let digest = sha256::to_hex(&sha256::digest(&launcher(launcher_build)));
        let list = fs::read_to_string(&path).unwrap();
        fs::write(path, format!("{list}{digest}  {}\n", source::LAUNCHER_EXE)).unwrap();
    }
    fn local_launcher(&self) -> Option<Vec<u8>> {
        fs::read(self.layout().launcher()).ok()
    }
    fn publish_launcher(&self, build: &str) {
        fs::write(self.share.join(source::LAUNCHER_EXE), launcher(build)).unwrap();
    }
    fn layout(&self) -> Layout {
        Layout::new(&self.destination)
    }
    /// Started from the share, the way users open it.
    fn launched_from_share(&self) -> Context {
        self.publish_launcher("share");
        self.context(self.share.join(source::LAUNCHER_EXE))
    }
    /// Started as the local copy, the way a login start runs it.
    fn launched_locally(&self) -> Context {
        self.context(self.layout().launcher())
    }
    fn context(&self, own_exe: PathBuf) -> Context {
        Context {
            destination: self.destination.clone(),
            own_exe,
            probe_timeout: Duration::from_secs(10),
            copy_timeout: Duration::from_secs(30),
        }
    }
    fn local_app(&self) -> Option<Vec<u8>> {
        fs::read(self.layout().app()).ok()
    }
    /// Everything in the destination folder, to show nothing stray is left behind.
    fn files(&self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(&self.destination) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
    fn remove_share(&self) {
        fs::remove_dir_all(&self.share).unwrap();
    }
}

fn interactive() -> Launch {
    Launch::default()
}
fn login() -> Launch {
    Launch {
        quiet: true,
        app_args: vec![OsString::from("--startup")],
        ..Launch::default()
    }
}

#[test]
fn a_first_launch_deploys_the_app_the_launcher_and_the_state_file_then_starts() {
    let world = World::with_app(NEW);
    let ctx = world.launched_from_share();
    let mut host = FakeHost::new();

    assert_eq!(launch(&mut host, &ctx, &interactive()), Exit::Done);

    assert_eq!(world.local_app().unwrap(), app(NEW));
    assert_eq!(
        fs::read(world.layout().launcher()).unwrap(),
        launcher("share")
    );
    let recorded = fs::read_to_string(world.layout().state()).unwrap();
    assert_eq!(source::parse_state(&recorded), Some(world.share.clone()));
    assert_eq!(
        world.files(),
        [
            "elevenclock-rs-launcher.exe",
            "elevenclock-rs.exe",
            "source.txt",
            "template-links.txt",
        ]
    );
    assert_eq!(host.started, [(world.layout().app(), Vec::new())]);
    assert!(host.errors.is_empty());
    assert!(
        host.logged("updated") && host.logged("started"),
        "{:?}",
        host.logs
    );
}

#[test]
fn an_update_and_a_rollback_both_follow_the_central_copy() {
    let world = World::with_app(OLD);
    let ctx = world.launched_from_share();
    launch(&mut FakeHost::new(), &ctx, &interactive());
    assert_eq!(world.local_app().unwrap(), app(OLD));

    world.publish(NEW);
    let mut host = FakeHost::new();
    assert_eq!(launch(&mut host, &ctx, &interactive()), Exit::Done);
    assert_eq!(world.local_app().unwrap(), app(NEW));
    assert!(host.logged("updated"));

    // The comparison is by hash, not by "newer": an older build is rolled back to.
    world.publish(OLD);
    let mut host = FakeHost::new();
    assert_eq!(launch(&mut host, &ctx, &interactive()), Exit::Done);
    assert_eq!(world.local_app().unwrap(), app(OLD));
    assert!(host.logged("updated"));
    assert_eq!(
        world.files(),
        [
            "elevenclock-rs-launcher.exe",
            "elevenclock-rs.exe",
            "source.txt",
            "template-links.txt",
        ]
    );
}

#[test]
fn an_identical_copy_is_left_alone() {
    let world = World::with_app(NEW);
    let ctx = world.launched_from_share();
    launch(&mut FakeHost::new(), &ctx, &interactive());

    // A replace would fail here, so a pass proves nothing was written.
    let mut host = FakeHost::new();
    host.interrupted = vec![
        "elevenclock-rs.exe",
        "source.txt",
        "elevenclock-rs-launcher.exe",
    ];
    assert_eq!(launch(&mut host, &ctx, &interactive()), Exit::Done);
    assert!(host.logged("unchanged"), "{:?}", host.logs);
    assert!(!host.logged("updated") && !host.logged_starting("update failed"));
    assert_eq!(host.started.len(), 1);
}

#[test]
fn a_running_app_is_never_replaced_only_started_to_bring_settings_forward() {
    for running in [Instance::Running, Instance::Unknown] {
        let world = World::with_app(OLD);
        let ctx = world.launched_from_share();
        launch(&mut FakeHost::new(), &ctx, &interactive());
        world.publish(NEW);

        let mut host = FakeHost::new();
        host.instance = running;
        assert_eq!(launch(&mut host, &ctx, &interactive()), Exit::Done);

        assert_eq!(world.local_app().unwrap(), app(OLD));
        assert_eq!(host.started, [(world.layout().app(), Vec::new())]);
        assert!(host.logged_starting("skipped: running"), "{:?}", host.logs);
        assert!(host.errors.is_empty());
    }
}

#[test]
fn a_running_app_that_is_not_the_local_copy_does_not_block_the_first_deploy() {
    let world = World::with_app(NEW);
    let ctx = world.launched_from_share();
    let mut host = FakeHost::new();
    host.instance = Instance::Running;
    assert_eq!(launch(&mut host, &ctx, &interactive()), Exit::Done);
    assert_eq!(world.local_app().unwrap(), app(NEW));
}

#[test]
fn an_unreachable_source_starts_the_local_copy_without_a_message() {
    let world = World::with_app(OLD);
    let ctx = world.launched_from_share();
    launch(&mut FakeHost::new(), &ctx, &interactive());
    world.remove_share();

    // Both ways of being asked: a manual launch from the local copy, and a login start.
    for request in [interactive(), login()] {
        let mut host = FakeHost::new();
        assert_eq!(
            launch(&mut host, &world.launched_locally(), &request),
            Exit::Done
        );
        assert_eq!(host.started.len(), 1);
        assert_eq!(host.started[0].1, request.app_args);
        assert!(host.errors.is_empty());
        assert!(host.logged("source unreachable"), "{:?}", host.logs);
        assert_eq!(world.local_app().unwrap(), app(OLD));
    }
}

#[test]
fn an_unreachable_source_without_a_local_copy_is_one_clear_message() {
    let world = World::with_app(NEW);
    let ctx = world.launched_from_share();
    world.remove_share();

    let mut host = FakeHost::new();
    assert_eq!(launch(&mut host, &ctx, &interactive()), Exit::NoCopy);
    assert_eq!(host.errors, [NO_SOURCE]);
    assert!(host.started.is_empty());
    assert!(world.files().is_empty());

    // A login start only logs.
    let mut host = FakeHost::new();
    assert_eq!(launch(&mut host, &ctx, &login()), Exit::NoCopy);
    assert!(host.errors.is_empty() && host.started.is_empty());
    assert!(host.logged("no copy to start"));
}

#[test]
fn a_local_launcher_with_nothing_recorded_cannot_find_a_source() {
    let world = World::new();
    fs::create_dir_all(&world.destination).unwrap();
    let mut host = FakeHost::new();
    assert_eq!(
        launch(&mut host, &world.launched_locally(), &interactive()),
        Exit::NoCopy
    );
    assert!(host.logged("source unreachable: none known"));
}

#[test]
fn an_installed_copy_stops_everything() {
    let world = World::with_app(NEW);
    let ctx = world.launched_from_share();
    for request in [interactive(), login()] {
        let mut host = FakeHost::new();
        host.installer = true;
        assert_eq!(launch(&mut host, &ctx, &request), Exit::Refused);
        // A sign-in start shows no message boxes, only the log.
        if request.quiet {
            assert!(host.errors.is_empty());
        } else {
            assert_eq!(host.errors, [INSTALLED_COPY]);
        }
        assert!(host.started.is_empty());
        assert!(host.logged("refused: installed copy"));
        // Nothing was deployed: the folder does not even exist.
        assert!(!world.destination.exists());
    }
}

#[test]
fn a_record_that_cannot_be_written_is_reported_only_when_messages_are_allowed() {
    for (request, shown) in [(interactive(), true), (login(), false)] {
        let world = World::with_app(NEW);
        let ctx = world.launched_from_share();
        let mut host = FakeHost::new();
        host.interrupted = vec!["source.txt"];
        assert_eq!(launch(&mut host, &ctx, &request), Exit::Done);
        assert!(host.logged_starting("source not recorded"));
        assert_eq!(host.errors.len(), usize::from(shown), "{:?}", host.errors);
        // The app starts either way.
        assert_eq!(host.started.len(), 1);
    }
}

#[test]
fn an_interrupted_copy_leaves_the_old_exe_working() {
    let world = World::with_app(OLD);
    let ctx = world.launched_from_share();
    launch(&mut FakeHost::new(), &ctx, &interactive());
    world.publish(NEW);

    let mut host = FakeHost::new();
    host.interrupted = vec!["elevenclock-rs.exe"];
    assert_eq!(launch(&mut host, &ctx, &interactive()), Exit::Done);
    assert_eq!(world.local_app().unwrap(), app(OLD));
    assert_eq!(host.started.len(), 1);
    assert!(host.errors.is_empty());
    assert!(host.logged_starting("update failed"), "{:?}", host.logs);
    // The temporary file is gone.
    assert_eq!(
        world.files(),
        [
            "elevenclock-rs-launcher.exe",
            "elevenclock-rs.exe",
            "source.txt",
            "template-links.txt",
        ]
    );

    // The next launch, no longer interrupted, completes the update.
    assert_eq!(
        launch(&mut FakeHost::new(), &ctx, &interactive()),
        Exit::Done
    );
    assert_eq!(world.local_app().unwrap(), app(NEW));
}

#[test]
fn an_interrupted_first_copy_leaves_nothing_and_says_so() {
    let world = World::with_app(NEW);
    let ctx = world.launched_from_share();
    let mut host = FakeHost::new();
    host.interrupted = vec!["elevenclock-rs.exe"];
    assert_eq!(launch(&mut host, &ctx, &interactive()), Exit::NoCopy);
    assert_eq!(host.errors, [NOT_COPIED]);
    assert!(world.files().is_empty());
}

#[test]
fn a_data_copy_is_deployed_as_the_exe() {
    let world = World::new();
    fs::write(world.share.join(source::APP_DATA), app(NEW)).unwrap();
    let ctx = world.launched_from_share();
    let mut host = FakeHost::new();
    assert_eq!(launch(&mut host, &ctx, &interactive()), Exit::Done);
    assert_eq!(world.local_app().unwrap(), app(NEW));
    assert!(!world.destination.join("elevenclock-rs.data").exists());

    // With both present the exe is the one that counts.
    world.publish(OLD);
    launch(&mut FakeHost::new(), &ctx, &interactive());
    assert_eq!(world.local_app().unwrap(), app(OLD));
}

#[test]
fn a_central_copy_that_is_not_the_app_is_refused_and_the_local_copy_survives() {
    let wrong_machine = crate::pe::fixture::program(
        0x14c,
        crate::pe::fixture::PE32_PLUS,
        Some(&[
            ("ProductName", "ElevenClock-rs"),
            ("OriginalFilename", "elevenclock-rs.exe"),
        ]),
        b"",
    );
    let other_product = crate::pe::fixture::program(
        crate::pe::fixture::AMD64,
        crate::pe::fixture::PE32_PLUS,
        Some(&[
            ("ProductName", "Other"),
            ("OriginalFilename", "elevenclock-rs.exe"),
        ]),
        b"",
    );
    let the_launcher = launcher("not the app");
    let candidates = [
        b"MZ garbage".to_vec(),
        Vec::new(),
        wrong_machine,
        other_product,
        the_launcher,
    ];
    for bad in candidates {
        let world = World::with_app(OLD);
        let ctx = world.launched_from_share();
        launch(&mut FakeHost::new(), &ctx, &interactive());
        fs::write(world.share.join(source::APP_EXE), &bad).unwrap();

        let mut host = FakeHost::new();
        assert_eq!(launch(&mut host, &ctx, &interactive()), Exit::Done);
        assert_eq!(world.local_app().unwrap(), app(OLD));
        assert!(host.logged_starting("source invalid"), "{:?}", host.logs);
        assert!(host.errors.is_empty());

        // With no local copy there is nothing to fall back to.
        let fresh = World::new();
        fs::write(fresh.share.join(source::APP_EXE), &bad).unwrap();
        let mut host = FakeHost::new();
        assert_eq!(
            launch(&mut host, &fresh.launched_from_share(), &interactive()),
            Exit::NoCopy
        );
        assert_eq!(host.errors, [BAD_SOURCE]);
    }
}

#[test]
fn a_checksum_list_next_to_the_central_copy_is_honoured() {
    let world = World::with_app(OLD);
    let ctx = world.launched_from_share();
    let good = sha256::to_hex(&sha256::digest(&app(OLD)));
    fs::write(
        world.share.join(source::SUMS),
        format!("{good}  payload/elevenclock-rs.exe\n"),
    )
    .unwrap();
    assert_eq!(
        launch(&mut FakeHost::new(), &ctx, &interactive()),
        Exit::Done
    );
    assert_eq!(world.local_app().unwrap(), app(OLD));

    // The list still names the local copy, so the executable is not read even if the
    // file on the share changed. A stale list keeps the local copy, as before.
    world.publish(NEW);
    let mut host = FakeHost::new();
    assert_eq!(launch(&mut host, &ctx, &interactive()), Exit::Done);
    assert_eq!(world.local_app().unwrap(), app(OLD));
    assert!(host.logged("unchanged"), "{:?}", host.logs);
    assert!(!host.logged_starting("source invalid"));

    // The list names a different hash than the local copy, so the file is read and
    // refused when it does not match.
    world.publish_sums(NEW);
    let mut host = FakeHost::new();
    fs::write(world.share.join(source::APP_EXE), app(OLD)).unwrap();
    assert_eq!(launch(&mut host, &ctx, &interactive()), Exit::Done);
    assert_eq!(world.local_app().unwrap(), app(OLD));
    assert!(host.logged("source invalid: does not match its checksum list"));

    // A list that says nothing about the app does not block it.
    world.publish(NEW);
    fs::write(
        world.share.join(source::SUMS),
        format!("{good}  something-else.zip\n"),
    )
    .unwrap();
    launch(&mut FakeHost::new(), &ctx, &interactive());
    assert_eq!(world.local_app().unwrap(), app(NEW));
}

#[test]
fn the_source_argument_beats_the_launchers_own_folder() {
    let world = World::with_app("from the share");
    let elsewhere = world.share.with_file_name("pushed");
    fs::create_dir(&elsewhere).unwrap();
    fs::write(elsewhere.join(source::APP_EXE), app("pushed")).unwrap();
    // IT pushed the launcher to the machine, not to the share.
    let own = elsewhere.join(source::LAUNCHER_EXE);
    fs::write(&own, launcher("pushed")).unwrap();
    let ctx = world.context(own);

    let request = Launch {
        source: Some(world.share.clone()),
        ..Launch::default()
    };
    assert_eq!(launch(&mut FakeHost::new(), &ctx, &request), Exit::Done);
    assert_eq!(world.local_app().unwrap(), app("from the share"));
    // The record lets the local launcher find the same source at login.
    let recorded = fs::read_to_string(world.layout().state()).unwrap();
    assert_eq!(source::parse_state(&recorded), Some(world.share.clone()));
}

#[test]
fn the_local_folder_is_never_taken_as_the_source() {
    let world = World::with_app(OLD);
    launch(
        &mut FakeHost::new(),
        &world.launched_from_share(),
        &interactive(),
    );
    let recorded = fs::read_to_string(world.layout().state()).unwrap();

    let request = Launch {
        source: Some(world.destination.clone()),
        ..Launch::default()
    };
    let mut host = FakeHost::new();
    assert_eq!(
        launch(&mut host, &world.launched_locally(), &request),
        Exit::Done
    );
    assert!(host.logged("source unreachable: it is the local folder"));
    assert_eq!(
        fs::read_to_string(world.layout().state()).unwrap(),
        recorded
    );
}

#[test]
fn the_local_launcher_updates_from_the_recorded_source_and_refreshes_itself() {
    let world = World::with_app(OLD);
    launch(
        &mut FakeHost::new(),
        &world.launched_from_share(),
        &interactive(),
    );
    world.publish(NEW);
    world.publish_launcher("newer launcher");

    let mut host = FakeHost::new();
    assert_eq!(
        launch(&mut host, &world.launched_locally(), &login()),
        Exit::Done
    );

    assert_eq!(world.local_app().unwrap(), app(NEW));
    assert_eq!(
        fs::read(world.layout().launcher()).unwrap(),
        launcher("newer launcher")
    );
    assert_eq!(host.started[0].1, [OsString::from("--startup")]);
    assert!(host.logged("launcher updated"));
}

#[test]
fn a_launcher_that_cannot_be_refreshed_never_blocks_the_app() {
    let world = World::with_app(OLD);
    launch(
        &mut FakeHost::new(),
        &world.launched_from_share(),
        &interactive(),
    );
    world.publish(NEW);
    world.publish_launcher("newer launcher");

    let mut host = FakeHost::new();
    host.interrupted = vec!["elevenclock-rs-launcher.exe", "source.txt"];
    assert_eq!(
        launch(&mut host, &world.launched_locally(), &login()),
        Exit::Done
    );
    assert_eq!(world.local_app().unwrap(), app(NEW));
    assert!(
        host.logged_starting("launcher refresh failed"),
        "{:?}",
        host.logs
    );
    assert_eq!(
        fs::read(world.layout().launcher()).unwrap(),
        launcher("share")
    );

    // A central launcher that is not a valid launcher is skipped.
    fs::write(world.share.join(source::LAUNCHER_EXE), b"not a program").unwrap();
    let mut host = FakeHost::new();
    assert_eq!(
        launch(&mut host, &world.launched_locally(), &login()),
        Exit::Done
    );
    assert!(host.logged_starting("launcher refresh skipped"));
}

#[test]
fn arguments_reach_the_app_unchanged() {
    let world = World::with_app(NEW);
    let ctx = world.launched_from_share();
    let request = Launch {
        quiet: true,
        app_args: ["--startup", "extra one"].map(OsString::from).to_vec(),
        ..Launch::default()
    };
    let mut host = FakeHost::new();
    launch(&mut host, &ctx, &request);
    assert_eq!(host.started[0].1, request.app_args);
}

#[test]
fn a_start_that_fails_is_reported_unless_it_is_a_login_start() {
    let world = World::with_app(NEW);
    let ctx = world.launched_from_share();
    let mut host = FakeHost::new();
    host.start_fails = true;
    assert_eq!(launch(&mut host, &ctx, &interactive()), Exit::StartFailed);
    assert_eq!(host.errors, [NOT_STARTED]);

    let mut host = FakeHost::new();
    host.start_fails = true;
    assert_eq!(launch(&mut host, &ctx, &login()), Exit::StartFailed);
    assert!(host.errors.is_empty() && host.logged_starting("start failed"));
}

/// Every combination of the facts that decide what a launch does, against a plain
/// statement of the rules.
#[test]
fn the_decision_table() {
    let flags = [false, true];
    for installed in flags {
        for running in flags {
            for local in flags {
                for reachable in flags {
                    for same in flags {
                        let world = World::with_app(NEW);
                        let ctx = world.launched_from_share();
                        if local {
                            let build = if same { NEW } else { OLD };
                            fs::create_dir_all(&world.destination).unwrap();
                            fs::write(world.layout().app(), app(build)).unwrap();
                        }
                        let before = world.local_app();
                        if !reachable {
                            world.remove_share();
                        }
                        let mut host = FakeHost::new();
                        host.installer = installed;
                        host.instance = if running {
                            Instance::Running
                        } else {
                            Instance::Free
                        };
                        let label = format!(
                            "installed={installed} running={running} local={local} \
                             reachable={reachable} same={same}"
                        );

                        let exit = launch(&mut host, &ctx, &interactive());

                        if installed {
                            assert_eq!(exit, Exit::Refused, "{label}");
                            assert!(host.started.is_empty(), "{label}");
                            assert_eq!(world.local_app(), before, "{label}");
                        } else if local && running {
                            assert_eq!(exit, Exit::Done, "{label}");
                            assert_eq!(world.local_app(), before, "{label}");
                            assert_eq!(host.started.len(), 1, "{label}");
                        } else if !reachable {
                            if local {
                                assert_eq!(exit, Exit::Done, "{label}");
                                assert_eq!(world.local_app(), before, "{label}");
                                assert_eq!(host.started.len(), 1, "{label}");
                            } else {
                                assert_eq!(exit, Exit::NoCopy, "{label}");
                                assert!(host.started.is_empty(), "{label}");
                                assert_eq!(host.errors.len(), 1, "{label}");
                            }
                        } else {
                            assert_eq!(exit, Exit::Done, "{label}");
                            assert_eq!(world.local_app().unwrap(), app(NEW), "{label}");
                            assert_eq!(host.started.len(), 1, "{label}");
                        }
                    }
                }
            }
        }
    }
}

fn deployed() -> World {
    let world = World::with_app(NEW);
    launch(
        &mut FakeHost::new(),
        &world.launched_from_share(),
        &interactive(),
    );
    world
}

#[test]
fn the_first_setup_turns_template_links_on_once() {
    let world = World::with_app(OLD);
    let ctx = world.launched_from_share();
    let mut host = FakeHost::new();
    assert_eq!(launch(&mut host, &ctx, &interactive()), Exit::Done);
    assert!(host.template_owned && world.layout().links().is_file());
    assert!(host.logged("template links registered"));

    // A second start and an update write nothing.
    assert_eq!(launch(&mut host, &ctx, &login()), Exit::Done);
    world.publish(NEW);
    assert_eq!(launch(&mut host, &ctx, &interactive()), Exit::Done);
    assert_eq!(world.local_app(), Some(app(NEW)));
    assert_eq!(host.template_registrations, 1);
}

#[test]
fn template_links_the_user_turned_off_stay_off() {
    let world = World::with_app(OLD);
    let ctx = world.launched_from_share();
    let mut host = FakeHost::new();
    assert_eq!(launch(&mut host, &ctx, &interactive()), Exit::Done);
    host.template_owned = false;
    world.publish(NEW);
    host.instance = Instance::Running;
    assert_eq!(launch(&mut host, &ctx, &interactive()), Exit::Done);
    host.instance = Instance::Free;
    assert_eq!(launch(&mut host, &ctx, &login()), Exit::Done);
    assert!(!host.template_owned);
    assert_eq!(host.template_registrations, 1);
}

#[test]
fn an_existing_copy_gets_template_links_at_its_next_start_even_while_running() {
    let world = deployed();
    // As a launcher from before this left it.
    fs::remove_file(world.layout().links()).unwrap();
    let ctx = world.launched_locally();
    let mut host = FakeHost::new();
    host.instance = Instance::Running;
    assert_eq!(launch(&mut host, &ctx, &login()), Exit::Done);
    assert!(host.template_owned && host.errors.is_empty());
    assert!(world.layout().links().is_file());
}

#[test]
fn template_links_that_are_already_on_or_someone_elses_are_decided_for_good() {
    for foreign in [false, true] {
        let world = World::with_app(OLD);
        let ctx = world.launched_from_share();
        let mut host = FakeHost::new();
        host.template_foreign = foreign;
        host.template_owned = !foreign;
        assert_eq!(launch(&mut host, &ctx, &interactive()), Exit::Done);
        assert!(world.layout().links().is_file());
        // The other owner goes away, or the user turns ours off.
        host.template_foreign = false;
        host.template_owned = false;
        assert_eq!(launch(&mut host, &ctx, &interactive()), Exit::Done);
        assert_eq!(host.template_registrations, 1);
        assert!(!host.template_owned);
    }
}

#[test]
fn a_failed_link_registration_is_logged_and_tried_again() {
    let world = World::with_app(OLD);
    let ctx = world.launched_from_share();
    let mut host = FakeHost::new();
    host.template_register_fails = true;
    assert_eq!(launch(&mut host, &ctx, &login()), Exit::Done);
    assert_eq!(host.started.len(), 1);
    assert!(host.errors.is_empty());
    assert!(host.logged_starting("template links not registered:"));
    assert!(!world.layout().links().exists());

    host.template_register_fails = false;
    assert_eq!(launch(&mut host, &ctx, &login()), Exit::Done);
    assert!(host.template_owned && world.layout().links().is_file());
}

#[test]
fn template_links_wait_for_a_start() {
    let world = World::with_app(OLD);
    let ctx = world.launched_from_share();
    let mut host = FakeHost::new();
    host.start_fails = true;
    assert_eq!(launch(&mut host, &ctx, &interactive()), Exit::StartFailed);
    assert_eq!(host.template_registrations, 0);
}

#[test]
fn uninstall_forgets_the_link_decision_only_with_the_app() {
    let world = World::with_app(OLD);
    let ctx = world.launched_from_share();
    let mut host = FakeHost::new();
    assert_eq!(launch(&mut host, &ctx, &interactive()), Exit::Done);

    // Refused or stopped early: the record stays.
    host.instance = Instance::Running;
    assert_eq!(uninstall(&mut host, &ctx), Exit::UninstallIncomplete);
    host.instance = Instance::Free;
    host.template_removal_fails = true;
    assert_eq!(uninstall(&mut host, &ctx), Exit::UninstallIncomplete);
    assert!(world.layout().links().is_file());

    host.template_removal_fails = false;
    assert_eq!(uninstall(&mut host, &ctx), Exit::Done);
    assert!(!world.layout().links().exists() && !host.template_owned);

    // A new deployment is a first setup again.
    assert_eq!(launch(&mut host, &ctx, &interactive()), Exit::Done);
    assert!(host.template_owned);
}

#[test]
fn uninstall_removes_the_known_files_and_nothing_else() {
    let world = deployed();
    fs::write(world.layout().launcher_old(), b"parked").unwrap();
    // Neighbours that are not ours stay, whatever their names.
    fs::write(world.destination.join("notes.txt"), b"mine").unwrap();
    fs::write(world.destination.join("elevenclock-rs.exe.tmp-1"), b"x").unwrap();
    fs::create_dir(world.destination.join("elevenclock-rs.dir")).unwrap();

    let mut host = FakeHost::new();
    let ctx = world.launched_from_share();
    assert_eq!(uninstall(&mut host, &ctx), Exit::Done);
    assert!(host.template_removal_saw_app);

    assert_eq!(
        world.files(),
        [
            "elevenclock-rs.dir",
            "elevenclock-rs.exe.tmp-1",
            "notes.txt"
        ]
    );
    assert!(host.started.is_empty() && host.errors.is_empty());
    // Running it again is fine.
    assert_eq!(uninstall(&mut host, &ctx), Exit::Done);
}

#[test]
fn uninstall_preserves_the_installation_when_template_cleanup_fails() {
    let world = deployed();
    let before = world.files();
    let mut host = FakeHost::new();
    host.template_removal_fails = true;
    assert_eq!(
        uninstall(&mut host, &world.launched_from_share()),
        Exit::UninstallIncomplete
    );
    assert!(host.template_removal_saw_app);
    assert_eq!(world.files(), before);
    assert!(world.local_app().is_some());
    assert!(!host.key.removed);
    assert!(host.logged_starting("template link registration not removed:"));
}

#[test]
fn uninstall_removes_the_run_value_only_when_it_is_ours() {
    let world = deployed();
    let ctx = world.launched_from_share();
    let app_command = command_line(&world.layout().app()).unwrap();
    let launcher_command = command_line(&world.layout().launcher()).unwrap();
    let foreign = [
        r#""C:\Other\elevenclock-rs.exe" --startup"#.to_owned(),
        format!("{app_command} extra"),
        app_command.replace('"', ""),
        "not a command".to_owned(),
        String::new(),
    ];
    for command in foreign {
        let mut host = FakeHost::new();
        host.key.command = Some(command.clone());
        assert_eq!(uninstall(&mut host, &ctx), Exit::Done);
        assert!(!host.key.removed, "{command}");
        assert_eq!(host.key.command, Some(command));
        assert!(host.logged("startup entry left alone"));
    }
    // This folder's app or launcher, in any letter case, is removed with its flag.
    for command in [
        app_command.clone(),
        launcher_command,
        app_command.to_uppercase(),
    ] {
        let mut host = FakeHost::new();
        host.key.command = Some(format!("  {command}  "));
        assert_eq!(uninstall(&mut host, &ctx), Exit::Done);
        assert!(host.key.removed && host.key.command.is_none(), "{command}");
    }
    // No value at all.
    let mut host = FakeHost::new();
    assert_eq!(uninstall(&mut host, &ctx), Exit::Done);
    assert!(!host.key.removed);
}

#[test]
fn uninstall_does_not_touch_a_running_app_or_the_installers_files() {
    let world = deployed();
    let ctx = world.launched_from_share();
    let mut host = FakeHost::new();
    host.instance = Instance::Running;
    host.key.command = Some(command_line(&world.layout().app()).unwrap());
    assert_eq!(uninstall(&mut host, &ctx), Exit::UninstallIncomplete);
    assert!(world.local_app().is_some() && !host.key.removed);

    let mut host = FakeHost::new();
    host.installer = true;
    assert_eq!(uninstall(&mut host, &ctx), Exit::Refused);
    assert!(world.local_app().is_some());
}

#[test]
fn uninstall_reports_a_file_it_could_not_remove() {
    let world = deployed();
    // A folder cannot be removed as a file.
    fs::remove_file(world.layout().state()).unwrap();
    fs::create_dir(world.layout().state()).unwrap();
    let mut host = FakeHost::new();
    host.key.command = Some(command_line(&world.layout().app()).unwrap());
    assert_eq!(
        uninstall(&mut host, &world.launched_from_share()),
        Exit::UninstallIncomplete
    );
    // The rest was still done.
    assert!(world.local_app().is_none() && host.key.removed);
}

#[test]
fn an_uninstall_that_keeps_the_app_keeps_the_link_record() {
    for conflict in [false, true] {
        let world = deployed();
        // A folder cannot be removed as a file, so the "app" stays.
        fs::remove_file(world.layout().app()).unwrap();
        fs::create_dir(world.layout().app()).unwrap();
        let mut host = FakeHost::new();
        host.template_owned = true;
        host.template_restore_fails = conflict;
        assert_eq!(
            uninstall(&mut host, &world.launched_from_share()),
            Exit::UninstallIncomplete
        );
        assert_eq!(host.template_restored, !conflict);
        assert_eq!(world.layout().links().exists(), !conflict);
    }
}

#[cfg(windows)]
#[test]
fn incomplete_uninstall_restores_only_the_handler_it_removed_when_the_app_remains() {
    use std::os::windows::fs::OpenOptionsExt;
    for (owned, conflict) in [(true, false), (false, false), (true, true)] {
        let world = deployed();
        let app = world.layout().app();
        let _held = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&app)
            .unwrap();
        let mut host = FakeHost::new();
        host.template_owned = owned;
        host.template_restore_fails = conflict;
        assert_eq!(
            uninstall(&mut host, &world.launched_from_share()),
            Exit::UninstallIncomplete
        );
        assert!(app.is_file());
        assert_eq!(host.template_restored, owned && !conflict);
        // Links that could not be put back are set up again at the next start.
        assert_eq!(world.layout().links().exists(), !(owned && conflict));
        if owned && conflict {
            assert!(host.logged_starting("template link registration not restored:"));
        }
    }
}

#[test]
fn structured_outcomes_cover_refresh_launch_and_fallback_independently() {
    use RefreshOutcome::*;
    for (scenario, expected, fallback, exit, started) in [
        (
            "updated",
            Updated,
            false,
            Exit::Done,
            LaunchOutcome::ProcessCreated,
        ),
        (
            "unchanged",
            Unchanged,
            false,
            Exit::Done,
            LaunchOutcome::ProcessCreated,
        ),
        (
            "running",
            SkippedRunning,
            false,
            Exit::Done,
            LaunchOutcome::ProcessCreated,
        ),
        (
            "check_failed",
            SkippedCheckFailed,
            false,
            Exit::Done,
            LaunchOutcome::ProcessCreated,
        ),
        (
            "offline",
            SourceUnreachable,
            true,
            Exit::Done,
            LaunchOutcome::ProcessCreated,
        ),
        (
            "invalid",
            SourceInvalid,
            true,
            Exit::Done,
            LaunchOutcome::ProcessCreated,
        ),
        (
            "copy_failed",
            CopyFailed,
            true,
            Exit::Done,
            LaunchOutcome::ProcessCreated,
        ),
        (
            "start_failed",
            Updated,
            false,
            Exit::StartFailed,
            LaunchOutcome::StartFailed,
        ),
        (
            "no_copy",
            SourceUnreachable,
            false,
            Exit::NoCopy,
            LaunchOutcome::NotAttempted,
        ),
        (
            "refused",
            NotAttempted,
            false,
            Exit::Refused,
            LaunchOutcome::NotAttempted,
        ),
    ] {
        let world = World::with_app(NEW);
        let ctx = world.launched_from_share();
        let mut host = FakeHost::new();
        if !matches!(scenario, "updated" | "start_failed" | "no_copy" | "refused") {
            fs::create_dir_all(&world.destination).unwrap();
            fs::write(
                world.layout().app(),
                app(if scenario == "unchanged" { NEW } else { OLD }),
            )
            .unwrap();
        }
        match scenario {
            "running" => host.instance = Instance::Running,
            "check_failed" => host.instance = Instance::Unknown,
            "offline" | "no_copy" => world.remove_share(),
            "invalid" => fs::write(world.share.join(source::APP_EXE), b"invalid").unwrap(),
            "copy_failed" => host.interrupted.push(source::APP_EXE),
            "start_failed" => host.start_fails = true,
            "refused" => host.installer = true,
            _ => {}
        }
        assert_eq!(
            observe_launch(&mut host, &ctx, &interactive()),
            Observation {
                local_launcher_current: matches!(
                    scenario,
                    "updated" | "unchanged" | "start_failed"
                ),
                exit,
                refresh: expected,
                launch: started,
                fallback,
                update_staged: scenario == "running",
            },
            "{scenario}"
        );
    }
}

#[test]
fn reporting_failure_or_panic_preserves_launch_exit_and_refusal_collects_nothing() {
    for exit in [Exit::Done, Exit::NoCopy, Exit::StartFailed] {
        let observation = Observation {
            local_launcher_current: true,
            exit,
            refresh: RefreshOutcome::SourceUnreachable,
            launch: LaunchOutcome::NotAttempted,
            fallback: false,
            update_staged: false,
        };
        assert_eq!(
            report_after(observation, |_| Err(io::Error::other("report failed"))),
            exit
        );
        assert_eq!(
            report_after(observation, |_| panic!("report panicked")),
            exit
        );
    }
    let observation = Observation {
        local_launcher_current: true,
        exit: Exit::Refused,
        refresh: RefreshOutcome::NotAttempted,
        launch: LaunchOutcome::NotAttempted,
        fallback: false,
        update_staged: false,
    };
    let mut collected = false;
    assert_eq!(
        report_after(observation, |_| {
            collected = true;
            Ok(())
        }),
        Exit::Refused
    );
    assert!(!collected);
}

#[test]
fn ancillary_launcher_failures_have_structured_codes_without_affecting_start() {
    let world = World::with_app(NEW);
    let ctx = world.launched_from_share();
    let mut host = FakeHost::new();
    host.interrupted = vec![source::LAUNCHER_EXE, source::STATE_FILE];
    assert_eq!(launch(&mut host, &ctx, &login()), Exit::Done);
    assert!(host.support_codes.contains(&Code::LauncherRefreshFailed));
    assert!(host.support_codes.contains(&Code::SourceNotRecorded));
    assert_eq!(host.started.len(), 1);
}

#[test]
fn reporting_adapter_can_select_the_executing_local_launcher_without_refresh() {
    let observation = Observation {
        exit: Exit::Done,
        local_launcher_current: false,
        refresh: RefreshOutcome::SkippedRunning,
        launch: LaunchOutcome::ProcessCreated,
        fallback: false,
        update_staged: false,
    };
    let mut reported = false;
    assert_eq!(
        report_after(observation, |_| {
            reported = true;
            Ok(())
        }),
        Exit::Done
    );
    assert!(reported);
}

#[test]
fn helper_gate_tracks_launcher_refresh_results_without_changing_app_start() {
    let world = World::with_app(NEW);
    let ctx = world.launched_from_share();
    let mut host = FakeHost::new();
    assert!(observe_launch(&mut host, &ctx, &login()).local_launcher_current);
    // Matching hash is also positive evidence, with no replacement required.
    host.interrupted = vec![source::LAUNCHER_EXE];
    assert!(observe_launch(&mut host, &ctx, &login()).local_launcher_current);
    // Changed central launcher, interrupted replacement: old local file survives
    // but must not be invoked with a marker that it might pass on to the app.
    world.publish_launcher("different");
    let failed = observe_launch(&mut host, &ctx, &login());
    assert_eq!(failed.exit, Exit::Done);
    assert!(!failed.local_launcher_current);
    fs::write(world.share.join(source::LAUNCHER_EXE), b"invalid").unwrap();
    assert!(!observe_launch(&mut host, &ctx, &login()).local_launcher_current);
    // Missing central launcher on a local start cannot establish freshness either.
    fs::remove_file(world.share.join(source::LAUNCHER_EXE)).unwrap();
    assert!(!observe_launch(&mut host, &world.launched_locally(), &login()).local_launcher_current);
}

#[test]
fn refresh_source_that_is_the_local_launcher_needs_no_replacement() {
    let world = World::with_app(NEW);
    let ctx = world.launched_from_share();
    let mut host = FakeHost::new();
    launch(&mut host, &ctx, &login());
    assert!(refresh_launcher(
        &mut host,
        &world.launched_locally(),
        &world.layout(),
        &world.destination,
        ListedDigest::NotListed,
    ));
}

#[test]
fn a_launcher_parked_by_an_earlier_update_is_deleted_on_the_next_run() {
    let world = deployed();
    fs::write(world.layout().launcher_old(), b"parked").unwrap();
    let mut host = FakeHost::new();
    launch(&mut host, &world.launched_locally(), &interactive());
    assert!(!world.layout().launcher_old().exists());
    assert_eq!(host.started.len(), 1);
}

fn staged(world: &World, name: &str, age_secs: u64) {
    let path = world.destination.join(name);
    fs::write(&path, b"partial").unwrap();
    let file = fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(age_secs))
        .unwrap();
}

#[test]
fn a_run_removes_abandoned_staged_copies_and_only_those() {
    let world = deployed();
    let day = 24 * 60 * 60;
    staged(&world, "elevenclock-rs.exe.tmp-100-1f-0", 2 * day);
    staged(&world, "elevenclock-rs-launcher.exe.tmp-100-1f-1", 2 * day);
    // Another launcher may be staging right now, and these are not our names.
    staged(&world, "elevenclock-rs.exe.tmp-200-2a-0", 60);
    staged(&world, "elevenclock-rs.exe.tmp-1", 2 * day);
    staged(&world, "notes.exe.tmp-100-1f-0", 2 * day);

    launch(
        &mut FakeHost::new(),
        &world.launched_locally(),
        &interactive(),
    );
    let files = world.files();
    assert!(!files.contains(&"elevenclock-rs.exe.tmp-100-1f-0".to_owned()));
    assert!(!files.contains(&"elevenclock-rs-launcher.exe.tmp-100-1f-1".to_owned()));
    for kept in [
        "elevenclock-rs.exe.tmp-200-2a-0",
        "elevenclock-rs.exe.tmp-1",
        "notes.exe.tmp-100-1f-0",
    ] {
        assert!(files.contains(&kept.to_owned()), "{kept}");
    }
}

#[test]
fn uninstall_leaves_no_staged_copy_behind() {
    let world = deployed();
    staged(&world, "elevenclock-rs.exe.tmp-300-3c-2", 5);
    staged(&world, "elevenclock-rs-launcher.exe.tmp-300-3c-3", 5);
    staged(&world, "elevenclock-rs.exe.tmp-1", 5);
    let mut host = FakeHost::new();
    assert_eq!(
        uninstall(&mut host, &world.launched_from_share()),
        Exit::Done
    );
    assert_eq!(world.files(), ["elevenclock-rs.exe.tmp-1"]);
}

// ---- Staging an update while the app runs ----------------------------------

fn staged_files(world: &World) -> Vec<String> {
    world
        .files()
        .into_iter()
        .filter(|name| name.starts_with("elevenclock-rs.exe.staged-"))
        .collect()
}
fn staged_name(build: &str) -> String {
    format!(
        "elevenclock-rs.exe.staged-{}",
        crate::sha256::to_hex(&crate::sha256::digest(&app(build)))
    )
}
/// Deploys `OLD`, publishes `NEW`, and runs once with the app running.
fn staged_world() -> (World, Context) {
    let world = World::with_app(OLD);
    let ctx = world.launched_from_share();
    launch(&mut FakeHost::new(), &ctx, &interactive());
    world.publish(NEW);
    let mut host = FakeHost::new();
    host.instance = Instance::Running;
    assert_eq!(launch(&mut host, &ctx, &interactive()), Exit::Done);
    (world, ctx)
}

#[test]
fn a_running_app_stages_the_central_copy_without_touching_the_local_one() {
    let (world, _) = staged_world();
    assert_eq!(world.local_app().unwrap(), app(OLD));
    assert_eq!(staged_files(&world), [staged_name(NEW)]);
    assert_eq!(
        fs::read(world.destination.join(staged_name(NEW))).unwrap(),
        app(NEW)
    );
}

#[test]
fn an_offline_start_applies_the_staged_update() {
    let (world, _) = staged_world();
    world.remove_share();
    let mut host = FakeHost::new();
    let observation = observe_launch(&mut host, &world.launched_locally(), &login());
    assert_eq!(observation.exit, Exit::Done);
    assert_eq!(observation.refresh, RefreshOutcome::SourceUnreachable);
    assert!(observation.fallback);
    assert_eq!(world.local_app().unwrap(), app(NEW));
    assert!(staged_files(&world).is_empty());
    assert!(
        host.logs.iter().any(|l| l == "staged update applied"),
        "{:?}",
        host.logs
    );
    assert_eq!(host.started.len(), 1);
}

#[test]
fn a_reachable_start_updates_normally_and_drops_the_stage() {
    let (world, ctx) = staged_world();
    let mut host = FakeHost::new();
    launch(&mut host, &ctx, &interactive());
    assert_eq!(world.local_app().unwrap(), app(NEW));
    assert!(staged_files(&world).is_empty());
}

/// [`staged_world`] with a checksum list for the staged build, and garbage in place of the
/// central executable: reading it would be refused as invalid.
fn staged_and_listed_world() -> (World, Context) {
    let (world, ctx) = staged_world();
    world.publish_sums(NEW);
    fs::write(world.share.join(source::APP_EXE), b"not the app").unwrap();
    (world, ctx)
}

#[test]
fn a_reachable_start_uses_the_staged_copy_that_the_checksum_list_names() {
    let (world, ctx) = staged_and_listed_world();
    let mut host = FakeHost::new();
    let observation = observe_launch(&mut host, &ctx, &interactive());
    assert_eq!(observation.refresh, RefreshOutcome::Updated);
    assert!(!observation.fallback);
    assert_eq!(world.local_app().unwrap(), app(NEW));
    assert!(staged_files(&world).is_empty());
    assert_eq!(host.started.len(), 1);
}

#[test]
fn a_listed_update_is_staged_once_while_the_app_runs() {
    let (world, ctx) = staged_and_listed_world();
    let mut host = FakeHost::new();
    host.instance = Instance::Running;
    launch(&mut host, &ctx, &interactive());
    assert!(host.logged("staging: already staged"), "{:?}", host.logs);
    assert_eq!(staged_files(&world), [staged_name(NEW)]);
    assert_eq!(world.local_app().unwrap(), app(OLD));
}

#[test]
fn a_staged_copy_that_is_damaged_or_not_listed_is_read_from_the_share() {
    // Damaged since it was staged.
    let (world, ctx) = staged_world();
    world.publish_sums(NEW);
    fs::write(world.destination.join(staged_name(NEW)), b"truncated").unwrap();
    launch(&mut FakeHost::new(), &ctx, &interactive());
    assert_eq!(world.local_app().unwrap(), app(NEW));
    assert!(staged_files(&world).is_empty());

    // The share has moved on.
    let (world, ctx) = staged_world();
    world.publish("build-3");
    world.publish_sums("build-3");
    launch(&mut FakeHost::new(), &ctx, &interactive());
    assert_eq!(world.local_app().unwrap(), app("build-3"));
    assert!(staged_files(&world).is_empty());
}

#[test]
fn a_newer_central_copy_replaces_the_stage_and_a_rollback_discards_it() {
    let (world, ctx) = staged_world();
    let mut running = FakeHost::new();
    running.instance = Instance::Running;

    world.publish("build-3");
    launch(&mut running, &ctx, &interactive());
    assert_eq!(staged_files(&world), [staged_name("build-3")]);

    // The same copy again changes nothing.
    let mut again = FakeHost::new();
    again.instance = Instance::Running;
    launch(&mut again, &ctx, &interactive());
    assert!(again.logs.iter().any(|l| l == "staging: already staged"));
    assert_eq!(staged_files(&world), [staged_name("build-3")]);

    // The share goes back to what is installed.
    world.publish(OLD);
    let mut back = FakeHost::new();
    back.instance = Instance::Running;
    launch(&mut back, &ctx, &interactive());
    assert!(staged_files(&world).is_empty());
    assert_eq!(world.local_app().unwrap(), app(OLD));
}

#[test]
fn a_damaged_or_foreign_staged_file_is_never_applied() {
    let (world, _) = staged_world();
    world.remove_share();
    // Damaged after staging: the name no longer matches the content.
    fs::write(world.destination.join(staged_name(NEW)), b"truncated").unwrap();
    // A file that is a valid app under the wrong name is not accepted either.
    fs::write(
        world
            .destination
            .join(format!("elevenclock-rs.exe.staged-{}", "0".repeat(64))),
        app("build-9"),
    )
    .unwrap();
    let mut host = FakeHost::new();
    launch(&mut host, &world.launched_locally(), &login());
    assert_eq!(world.local_app().unwrap(), app(OLD));
    assert!(staged_files(&world).is_empty());
    assert_eq!(host.started.len(), 1);
}

#[test]
fn a_missing_share_stages_nothing_and_does_not_delay_the_start() {
    let world = World::with_app(OLD);
    let ctx = world.launched_from_share();
    launch(&mut FakeHost::new(), &ctx, &interactive());
    world.remove_share();
    let mut host = FakeHost::new();
    host.instance = Instance::Running;
    assert_eq!(
        launch(&mut host, &world.launched_locally(), &interactive()),
        Exit::Done
    );
    assert_eq!(host.started.len(), 1);
    assert!(host.errors.is_empty());
    assert!(staged_files(&world).is_empty());
    assert_eq!(world.local_app().unwrap(), app(OLD));
}

#[test]
fn uninstall_removes_a_staged_update_too() {
    let (world, ctx) = staged_world();
    assert_eq!(staged_files(&world).len(), 1);
    let mut host = FakeHost::new();
    assert_eq!(uninstall(&mut host, &ctx), Exit::Done);
    assert!(world.files().is_empty(), "{:?}", world.files());
}

#[test]
fn a_matching_checksum_list_skips_reading_the_central_executable() {
    let world = World::with_app(OLD);
    world.publish_sums(OLD);
    let ctx = world.launched_from_share();
    launch(&mut FakeHost::new(), &ctx, &interactive());

    // If the executable were read, this garbage would be refused as invalid.
    fs::write(world.share.join(source::APP_EXE), b"not the app").unwrap();
    let mut host = FakeHost::new();
    let observation = observe_launch(&mut host, &ctx, &interactive());
    assert_eq!(observation.refresh, RefreshOutcome::Unchanged);
    assert!(!observation.update_staged);
    assert_eq!(world.local_app().unwrap(), app(OLD));
    assert!(host.logged("unchanged"), "{:?}", host.logs);
    assert!(!host.logged_starting("source invalid"));
}

#[test]
fn a_checksum_list_that_differs_from_the_local_copy_still_reads_and_updates() {
    let world = World::with_app(OLD);
    world.publish_sums(OLD);
    let ctx = world.launched_from_share();
    launch(&mut FakeHost::new(), &ctx, &interactive());

    world.publish(NEW);
    world.publish_sums(NEW);
    let mut host = FakeHost::new();
    assert_eq!(launch(&mut host, &ctx, &interactive()), Exit::Done);
    assert_eq!(world.local_app().unwrap(), app(NEW));
    assert!(host.logged("updated"));
}

#[test]
fn a_share_start_with_the_app_running_can_prove_the_local_launcher_is_current() {
    let world = World::with_app(OLD);
    let ctx = world.launched_from_share();
    launch(&mut FakeHost::new(), &ctx, &interactive());
    assert_eq!(
        fs::read(world.layout().launcher()).unwrap(),
        fs::read(&ctx.own_exe).unwrap()
    );

    let mut host = FakeHost::new();
    host.instance = Instance::Running;
    let matching = observe_launch(&mut host, &ctx, &interactive());
    assert_eq!(matching.refresh, RefreshOutcome::SkippedRunning);
    assert!(matching.local_launcher_current);

    fs::write(world.layout().launcher(), launcher("old-local")).unwrap();
    let mut host = FakeHost::new();
    host.instance = Instance::Running;
    let stale = observe_launch(&mut host, &ctx, &interactive());
    assert_eq!(stale.refresh, RefreshOutcome::SkippedRunning);
    assert!(!stale.local_launcher_current);

    fs::remove_file(world.layout().launcher()).unwrap();
    let mut host = FakeHost::new();
    host.instance = Instance::Running;
    let missing = observe_launch(&mut host, &ctx, &interactive());
    assert!(!missing.local_launcher_current);
}

#[test]
fn a_running_app_reports_a_staged_update_for_inventory() {
    let world = World::with_app(OLD);
    let ctx = world.launched_from_share();
    launch(&mut FakeHost::new(), &ctx, &interactive());
    world.publish(NEW);

    let mut host = FakeHost::new();
    host.instance = Instance::Running;
    let observation = observe_launch(&mut host, &ctx, &interactive());
    assert_eq!(observation.refresh, RefreshOutcome::SkippedRunning);
    assert!(observation.update_staged);
    assert_eq!(world.local_app().unwrap(), app(OLD));
}

const UNLISTED: &str = "launcher on the share does not match its checksum list";

/// A deployed copy whose share lists both files, as the managed ZIP ships it.
fn world_with_listed_launcher() -> World {
    let world = World::with_app(OLD);
    let ctx = world.launched_from_share();
    world.publish_both_sums(OLD, "share");
    launch(&mut FakeHost::new(), &ctx, &interactive());
    assert_eq!(world.local_launcher().unwrap(), launcher("share"));
    world
}

#[test]
fn a_matching_checksum_list_skips_reading_the_central_launcher() {
    let world = world_with_listed_launcher();
    // If the launcher were read, this garbage would be refused as invalid. It has the same
    // size, so nothing shows that the list is stale.
    let garbage = vec![b'x'; launcher("share").len()];
    fs::write(world.share.join(source::LAUNCHER_EXE), garbage).unwrap();
    let mut host = FakeHost::new();
    let observation = observe_launch(&mut host, &world.launched_locally(), &login());
    assert_eq!(observation.refresh, RefreshOutcome::Unchanged);
    assert!(observation.local_launcher_current);
    assert!(host.support_codes.is_empty(), "{:?}", host.logs);
    assert_eq!(world.local_launcher().unwrap(), launcher("share"));
}

#[test]
fn a_listed_launcher_is_updated_rolled_back_and_repaired() {
    let world = world_with_listed_launcher();
    // With a new app, without one, and back again.
    for (app_build, build) in [(NEW, "newer"), (NEW, "newest"), (OLD, "share")] {
        world.publish(app_build);
        world.publish_launcher(build);
        world.publish_both_sums(app_build, build);
        let mut host = FakeHost::new();
        let observation = observe_launch(&mut host, &world.launched_locally(), &login());
        assert!(observation.local_launcher_current);
        assert!(host.logged("launcher updated"), "{:?}", host.logs);
        assert_eq!(world.local_launcher().unwrap(), launcher(build));
    }
    // A damaged or missing local launcher does not match the list, so it is replaced.
    fs::write(world.layout().launcher(), b"damaged").unwrap();
    launch(&mut FakeHost::new(), &world.launched_locally(), &login());
    assert_eq!(world.local_launcher().unwrap(), launcher("share"));
    fs::remove_file(world.layout().launcher()).unwrap();
    launch(&mut FakeHost::new(), &world.launched_locally(), &login());
    assert_eq!(world.local_launcher().unwrap(), launcher("share"));
}

#[test]
fn a_launcher_that_does_not_match_its_checksum_list_is_not_installed() {
    let world = world_with_listed_launcher();
    world.publish(NEW);
    world.publish_launcher("newer");
    let refused = |list: &dyn Fn()| {
        list();
        let mut host = FakeHost::new();
        let observation = observe_launch(&mut host, &world.launched_locally(), &login());
        assert_eq!(observation.launch, LaunchOutcome::ProcessCreated);
        assert!(!observation.local_launcher_current);
        assert!(host.logged(UNLISTED), "{:?}", host.logs);
        assert_eq!(host.support_codes, [Code::LauncherRefreshFailed]);
        assert_eq!(world.local_launcher().unwrap(), launcher("share"));
        // The app has its own line.
        assert_eq!(world.local_app().unwrap(), app(NEW));
    };
    refused(&|| world.publish_both_sums(NEW, "another"));
    refused(&|| {
        world.publish_sums(NEW);
        let path = world.share.join(source::SUMS);
        let list = fs::read_to_string(&path).unwrap() + "zz  elevenclock-rs-launcher.exe\n";
        fs::write(path, list).unwrap();
    });
    // A corrected list is enough for the update.
    world.publish_both_sums(NEW, "newer");
    launch(&mut FakeHost::new(), &world.launched_locally(), &login());
    assert_eq!(world.local_launcher().unwrap(), launcher("newer"));
}

#[test]
fn a_list_without_a_usable_line_for_the_launcher_leaves_it_as_before() {
    let digest = |bytes: &[u8]| sha256::to_hex(&sha256::digest(bytes));
    let app_line = format!("{}  elevenclock-rs.exe\n", digest(&app(OLD)));
    let both = format!(
        "{app_line}{}  elevenclock-rs-launcher.exe\n",
        digest(&launcher("another"))
    );
    let utf16: Vec<u8> = both.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let lists: [Option<&[u8]>; 6] = [
        None,
        Some(b""),
        Some(app_line.as_bytes()),
        // Cut off while the list was being copied to the share.
        Some(&both.as_bytes()[..app_line.len() + 20]),
        Some(&both.as_bytes()[..both.len() - 6]),
        Some(&utf16),
    ];
    for list in lists {
        let world = world_with_listed_launcher();
        world.publish_launcher("newer");
        let sums = world.share.join(source::SUMS);
        match list {
            Some(list) => fs::write(sums, list).unwrap(),
            None => fs::remove_file(sums).unwrap(),
        }
        let mut host = FakeHost::new();
        let observation = observe_launch(&mut host, &world.launched_locally(), &login());
        assert!(observation.local_launcher_current);
        assert!(host.logged("launcher updated"), "{:?}", host.logs);
        assert_eq!(world.local_launcher().unwrap(), launcher("newer"));
    }
}

#[test]
fn a_launcher_started_from_elsewhere_still_deploys_itself_beside_a_list() {
    // IT pushed the launcher, and the share holds a list for it but not the launcher.
    let world = World::with_app(NEW);
    world.publish_both_sums(NEW, "newer");
    let elsewhere = world.share.with_file_name("pushed");
    fs::create_dir(&elsewhere).unwrap();
    let own = elsewhere.join(source::LAUNCHER_EXE);
    fs::write(&own, launcher("pushed")).unwrap();
    let request = Launch {
        source: Some(world.share.clone()),
        ..Launch::default()
    };
    let mut host = FakeHost::new();
    assert_eq!(launch(&mut host, &world.context(own), &request), Exit::Done);
    assert_eq!(world.local_launcher().unwrap(), launcher("pushed"));
}

#[test]
fn a_replaced_launcher_with_a_stale_list_is_reported_after_the_start() {
    let world = world_with_listed_launcher();
    // A signed copy, for example: the file grew and its line stayed.
    let mut signed = launcher("share");
    signed.extend(b"signature");
    fs::write(world.share.join(source::LAUNCHER_EXE), &signed).unwrap();
    let mut host = FakeHost::new();
    let observation = observe_launch(&mut host, &world.launched_locally(), &login());
    assert_eq!(observation.refresh, RefreshOutcome::Unchanged);
    assert_eq!(world.local_launcher().unwrap(), launcher("share"));
    assert_eq!(host.support_codes, [Code::LauncherRefreshFailed]);
    let at = |line: &str| host.logs.iter().position(|logged| logged == line);
    assert!(at("started").unwrap() < at(UNLISTED).unwrap());

    // Without its line the replaced launcher is installed.
    world.publish_sums(OLD);
    launch(&mut FakeHost::new(), &world.launched_locally(), &login());
    assert_eq!(world.local_launcher().unwrap(), signed);

    // No launcher on the share is not a stale list.
    let world = world_with_listed_launcher();
    fs::remove_file(world.share.join(source::LAUNCHER_EXE)).unwrap();
    let mut host = FakeHost::new();
    launch(&mut host, &world.launched_locally(), &login());
    assert!(!host.logged(UNLISTED) && host.support_codes.is_empty());
}

#[test]
fn a_first_copy_despite_a_wrong_list_gets_the_running_launcher() {
    // Started from the share.
    let world = World::with_app(NEW);
    let ctx = world.launched_from_share();
    world.publish_both_sums(NEW, "another");
    for _ in 0..2 {
        // The second start finds it in place, and still says that the list is wrong.
        let mut host = FakeHost::new();
        assert!(observe_launch(&mut host, &ctx, &login()).local_launcher_current);
        assert!(host.logged(UNLISTED), "{:?}", host.logs);
        assert_eq!(world.local_launcher().unwrap(), launcher("share"));
    }

    // Pushed to the PC: the central file that the list contradicts is not used.
    let world = World::with_app(NEW);
    world.publish_launcher("share");
    world.publish_both_sums(NEW, "another");
    let elsewhere = world.share.with_file_name("pushed");
    fs::create_dir(&elsewhere).unwrap();
    let own = elsewhere.join(source::LAUNCHER_EXE);
    fs::write(&own, launcher("pushed")).unwrap();
    let request = Launch {
        source: Some(world.share.clone()),
        ..Launch::default()
    };
    let mut host = FakeHost::new();
    launch(&mut host, &world.context(own), &request);
    assert!(host.logged(UNLISTED), "{:?}", host.logs);
    assert_eq!(world.local_launcher().unwrap(), launcher("pushed"));
}
