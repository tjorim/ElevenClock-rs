use super::*;

const HERE: &str = r#""C:\Apps\New\elevenclock-rs.exe" --template "%1""#;
const OTHER: &str = r#""C:\Apps\Old\elevenclock-rs.exe" --template "%1""#;

fn entry(command: Option<&str>) -> Registered {
    Registered {
        command: command.map(str::to_owned),
        description: Some(DESCRIPTION.into()),
        url_protocol: Some(String::new()),
    }
}

#[test]
fn on_off_and_taken_need_no_look_at_the_drive() {
    let never = |_: &str| -> bool { panic!("the drive is not read") };
    assert_eq!(links(&Registered::default(), HERE, never), Links::Off);
    assert_eq!(links(&entry(None), HERE, never), Links::Off);
    assert_eq!(links(&entry(Some(HERE)), HERE, never), Links::On);
    let mut partial = entry(Some(HERE));
    partial.description = None;
    assert_eq!(links(&partial, HERE, never), Links::On);
    partial.url_protocol = None;
    assert_eq!(links(&partial, HERE, never), Links::Off);
    for foreign in [
        Registered {
            description: Some("Another program".into()),
            ..Registered::default()
        },
        Registered {
            url_protocol: Some("foreign".into()),
            ..entry(Some(HERE))
        },
    ] {
        assert_eq!(links(&foreign, HERE, never), Links::Taken);
    }
}

#[test]
fn only_this_apps_exact_form_for_a_gone_program_is_abandoned() {
    assert_eq!(
        links(&entry(Some(OTHER)), HERE, |program| {
            assert_eq!(program, r"C:\Apps\Old\elevenclock-rs.exe");
            true
        }),
        Links::Abandoned
    );
    // It exists, or cannot be checked.
    assert_eq!(links(&entry(Some(OTHER)), HERE, |_| false), Links::Taken);

    let mut no_description = entry(Some(OTHER));
    no_description.description = None;
    let mut no_protocol = entry(Some(OTHER));
    no_protocol.url_protocol = None;
    let mut foreign_description = entry(Some(OTHER));
    foreign_description.description = Some("Another program".into());
    for registered in [no_description, no_protocol, foreign_description] {
        assert_eq!(links(&registered, HERE, |_| true), Links::Taken);
    }
    for command in [
        r#"C:\Apps\Old\elevenclock-rs.exe --template "%1""#,
        r#""C:\Apps\Old\elevenclock-rs.exe" "%1""#,
        r#""C:\Apps\Old\elevenclock-rs.exe" --template "%1" --more"#,
        r#""C:\Apps\Old\elevenclock-rs.cmd" --template "%1""#,
        r#""elevenclock-rs.exe" --template "%1""#,
        r#""\\server\share\elevenclock-rs.exe" --template "%1""#,
        r#""\\?\C:\Apps\elevenclock-rs.exe" --template "%1""#,
        r#""%LOCALAPPDATA%\elevenclock-rs.exe" --template "%1""#,
    ] {
        assert_eq!(
            links(&entry(Some(command)), HERE, |_| true),
            Links::Taken,
            "{command}"
        );
    }
}

#[test]
fn a_program_is_gone_only_when_a_fixed_drive_says_not_found() {
    const PROGRAM: &str = r"C:\Apps\Old\elevenclock-rs.exe";
    let run = |fixed: bool, answers: &[(&str, Found)]| {
        let mut seen = Vec::new();
        let gone = certainly_gone(
            PROGRAM,
            |root| {
                assert_eq!(root, r"C:\");
                fixed
            },
            |path| {
                seen.push(path.to_owned());
                answers
                    .iter()
                    .find(|(name, _)| *name == path)
                    .map_or(Found::Plain, |(_, found)| *found)
            },
        );
        (gone, seen)
    };
    assert_eq!(
        run(true, &[(PROGRAM, Found::Missing)]),
        (
            true,
            vec![
                r"C:\Apps".to_owned(),
                r"C:\Apps\Old".to_owned(),
                PROGRAM.to_owned()
            ]
        )
    );
    assert!(run(true, &[(r"C:\Apps", Found::Missing)]).0);
    // It exists.
    assert!(!run(true, &[]).0);
    // Network, removable and missing drives are not looked into.
    assert_eq!(run(false, &[(PROGRAM, Found::Missing)]), (false, vec![]));
    // Access denied, or a link that may lead anywhere: nothing behind it is read.
    for found in [Found::Unknown, Found::Link] {
        let (gone, seen) = run(true, &[(r"C:\Apps", found), (PROGRAM, Found::Missing)]);
        assert!(!gone);
        assert_eq!(seen, [r"C:\Apps"]);
    }
}

#[test]
fn paths_windows_would_rewrite_are_not_judged() {
    for program in [
        r"C:\Apps\..\elevenclock-rs.exe",
        r"C:\Apps\.\elevenclock-rs.exe",
        r"C:\Apps\\elevenclock-rs.exe",
        r"C:\Apps \elevenclock-rs.exe",
        r"C:\Apps.\elevenclock-rs.exe",
        r"C:\Apps/elevenclock-rs.exe",
        r"C:\Apps:stream\elevenclock-rs.exe",
    ] {
        assert!(
            !certainly_gone(program, |_| true, |_| Found::Missing),
            "{program}"
        );
    }
}

#[test]
fn the_website_editor_offers_links_once_and_only_where_it_can() {
    for links in [Links::Off, Links::Abandoned] {
        assert!(should_offer(links, false, false));
        assert!(!should_offer(links, true, false), "managed");
        assert!(!should_offer(links, false, true), "declined");
    }
    for links in [Links::On, Links::Taken] {
        assert!(!should_offer(links, false, false));
    }
}
