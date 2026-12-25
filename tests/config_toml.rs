//! `config.toml` at startup: the problems notice and the command line

mod common;

use std::process::Command;

use common::{app, press, render, text};
use dooit::app::App;
use dooit::config;
use dooit::store::Store;
use dooit::theme::Theme;
use ratatui::buffer::Buffer;
use ratatui::style::Modifier;

fn two_workspaces() -> Store {
    let mut store = Store::open_in_memory().unwrap();
    store.add_workspace(None, "Alpha").unwrap();
    store.add_workspace(None, "Beta").unwrap();
    store
}

/// Starts dooit the way `launch` does, with this as `config.toml`
fn started(toml: &str) -> App {
    let (config, mut problems) = config::load_str(toml, None);
    let mut app = app(two_workspaces());
    config::apply(&mut app, &config, &mut problems);
    app.notice = problems.notice();
    app
}

const MISTAKES: &str = r#"theme = "dooit-gruvbx"
[general]
confirm_delete = "yes"
[layout]
todos = ["status", "descripton"]
[keys]
"D" = "remove_nod"
"E" = { action = "edit", args = ["dew"] }
"#;

fn find(buffer: &Buffer, needle: &str) -> (u16, u16) {
    for (y, line) in text(buffer).lines().enumerate() {
        if let Some(byte) = line.find(needle) {
            return (line[..byte].chars().count() as u16, y as u16);
        }
    }
    panic!("{needle:?} isn't on screen");
}

#[test]
fn problems_show_in_one_notice_at_startup() {
    let mut app = started(MISTAKES);
    let buffer = render(&mut app, 100, 20);
    insta::assert_snapshot!(text(&buffer));
}

#[test]
fn the_notice_wraps_on_a_narrow_screen() {
    let mut app = started(MISTAKES);
    let buffer = render(&mut app, 50, 24);
    insta::assert_snapshot!(text(&buffer));
}

#[test]
fn the_notice_colours() {
    let theme = Theme::default();
    let mut app = started(MISTAKES);
    let buffer = render(&mut app, 100, 20);

    let (x, y) = find(&buffer, " Problems in config.toml ");
    let title = &buffer[(x + 1, y)];
    assert_eq!(title.fg, theme.background1);
    assert_eq!(title.bg, theme.yellow);
    assert!(title.modifier.contains(Modifier::BOLD));
    // the border
    assert_eq!(buffer[(x - 1, y)].fg, theme.yellow);
    assert_eq!(buffer[(x - 1, y)].symbol(), "━");

    let (x, y) = find(&buffer, "• theme");
    assert_eq!(buffer[(x, y)].fg, theme.foreground3);
    assert_eq!(buffer[(x, y)].bg, theme.background2);

    let (x, y) = find(&buffer, "Press any key");
    assert_eq!(buffer[(x, y)].fg, theme.foreground1);
}

#[test]
fn any_key_dismisses_the_notice_and_does_nothing_else() {
    let mut app = started(MISTAKES);
    assert!(app.notice.is_some());
    press(&mut app, &["j"]);
    assert!(app.notice.is_none());
    assert_eq!(app.workspace_tree.cursor, None);

    press(&mut app, &["j"]);
    assert!(app.workspace_tree.cursor.is_some());
    let buffer = render(&mut app, 100, 20);
    assert!(!text(&buffer).contains("Problems"));
}

#[test]
fn ctrl_c_still_quits_under_the_notice() {
    let mut app = started(MISTAKES);
    press(&mut app, &["ctrl+c"]);
    assert!(app.should_quit);
}

#[test]
fn a_clean_config_shows_no_notice() {
    let app = started("[general]\nconfirm_delete = false\n");
    assert!(app.notice.is_none());
    assert!(!app.settings.confirm_delete);
}

#[test]
fn rejected_keys_keep_working_with_their_defaults() {
    let mut app = started("[keys]\n\"j\" = \"move_dwn\"\n");
    press(&mut app, &["escape", "j"]);
    assert!(app.workspace_tree.cursor.is_some());
}

#[test]
fn a_bound_notify_action_shows_its_message() {
    let mut app =
        started("[keys]\n\"N\" = { action = \"notify\", args = [\"Hello\", \"warning\"] }\n");
    press(&mut app, &["N"]);
    let buffer = render(&mut app, 60, 10);
    let (x, y) = find(&buffer, "Hello");
    assert_eq!(buffer[(x, y)].bg, Theme::default().yellow);
}

// ---------------- command line ----------------

fn dooit(home: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_dooit"));
    // keep dooit away from the real config and data folders
    command
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_DATA_HOME", home.join("data"));
    command
}

#[test]
fn a_missing_dash_c_file_stops_dooit() {
    let home = tempfile::tempdir().unwrap();
    let missing = home.path().join("nope.toml");
    let output = dooit(home.path()).arg("-c").arg(&missing).output().unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        stderr.trim(),
        format!("Config file {} not found.", missing.display())
    );
}

#[cfg(target_os = "linux")]
#[test]
fn config_init_writes_once_and_config_loc_shows_it() {
    let home = tempfile::tempdir().unwrap();
    let target = home.path().join("config/dooit/config.toml");

    let output = dooit(home.path())
        .args(["config", "init"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.trim(), format!("Created {}", target.display()));
    assert_eq!(
        std::fs::read_to_string(&target).unwrap(),
        config::TEMPLATE_TOML
    );

    std::fs::write(&target, "mine").unwrap();
    let output = dooit(home.path())
        .args(["config", "init"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("already exists"));
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "mine");

    let output = dooit(home.path()).arg("config-loc").output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains(&target.display().to_string()), "{stdout}");
}

#[test]
fn a_short_screen_cuts_the_list_with_an_ellipsis() {
    let toml: String = (0..30).map(|i| format!("nope{i} = 1\n")).collect();
    let mut app = started(&toml);
    let buffer = render(&mut app, 60, 10);
    let screen = text(&buffer);
    assert!(screen.contains("• nope0 (line 1)"), "{screen}");
    assert!(screen.contains("…"), "{screen}");
    assert!(screen.contains("Press any key"), "{screen}");
    // and tiny screens don't break
    for (w, h) in [(1, 1), (5, 3), (12, 4)] {
        render(&mut app, w, h);
    }
}

fn config_py_notice(app: &mut App, marker: &std::path::Path) {
    app.notice = Some(dooit::notify::Notice {
        title: "Problems in config.py".into(),
        messages: vec!["config.py isn't read by dooit v4".into()],
        never_again: Some(marker.to_path_buf()),
    });
}

#[test]
fn y_on_the_config_py_notice_hides_it_for_good() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("dooit").join("config_py_warned");
    let mut app = app(two_workspaces());
    config_py_notice(&mut app, &marker);
    let screen = text(&render(&mut app, 100, 20));
    assert!(
        screen.contains("Press y to never show the config.py message again"),
        "{screen}"
    );
    assert!(
        screen.contains("Press any other key to continue"),
        "{screen}"
    );

    // any other key only closes it
    press(&mut app, &["j"]);
    assert!(app.notice.is_none() && !marker.exists());
    assert_eq!(app.current_workspace(), None, "the key does nothing else");

    config_py_notice(&mut app, &marker);
    press(&mut app, &["y"]);
    assert!(app.notice.is_none() && marker.exists());
}
