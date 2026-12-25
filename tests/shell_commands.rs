//! Shell commands from the config: `run` keys and `command` bar widgets,
//! with the highlighted item in `DOOIT_*` variables

mod common;

use std::time::Duration;

use chrono::TimeDelta;
use common::{app, now, press, render, text};
use dooit::app::{App, BarOverlay};
use dooit::config;
use dooit::notify::Level;
use dooit::store::{Store, TodoParent};

const WAIT: Duration = Duration::from_secs(5);

/// Home holding "Buy milk"
fn sample() -> Store {
    let mut store = Store::open_in_memory().unwrap();
    let home = store.add_workspace(None, "Home").unwrap();
    store
        .add_todo(TodoParent::Workspace(home), "Buy milk")
        .unwrap();
    store
}

fn started(toml: &str) -> App {
    let (config, mut problems) = config::load_str(toml, None);
    let mut app = app(sample());
    config::apply(&mut app, &config, &mut problems);
    assert!(problems.is_empty(), "{:?}", problems.messages);
    app
}

/// The notification on show, taken away so the next one can be told apart
fn take_notification(app: &mut App) -> Option<(Level, String)> {
    match app.overlay.take() {
        Some(BarOverlay::Notification(n)) => Some((n.level, n.message.to_string())),
        other => {
            app.overlay = other;
            None
        }
    }
}

fn bar_text(app: &mut App) -> String {
    let screen = text(&render(app, 40, 6));
    screen.lines().last().unwrap().trim_end().to_string()
}

#[test]
fn a_failing_key_command_says_so() {
    let mut app = started("[keys]\n\"o\" = { run = \"exit 3\" }\n");
    press(&mut app, &["o"]);
    app.wait_for_commands(WAIT);
    assert_eq!(
        take_notification(&mut app),
        Some((Level::Error, "`exit 3` failed with exit code 3".into()))
    );
    // pressed again, said again: every press is its own run
    press(&mut app, &["o"]);
    app.wait_for_commands(WAIT);
    assert!(take_notification(&mut app).is_some());
}

#[test]
fn a_successful_key_command_says_nothing() {
    let mut app = started("[keys]\n\"o\" = { run = \"echo fine\" }\n");
    press(&mut app, &["o"]);
    app.wait_for_commands(WAIT);
    assert_eq!(take_notification(&mut app), None);
}

#[test]
fn run_keys_show_in_help_with_their_help_or_command() {
    let app = started(
        "[keys]\n\"o\" = { run = \"echo a\", help = \"Say a\", group = \"Shell\" }\n\"O\" = { run = \"echo b\" }\n",
    );
    let groups = app.help_groups();
    let rows: Vec<(&str, &str, &str)> = groups
        .iter()
        .flat_map(|g| g.rows.iter().map(move |r| (g.name.as_str(), r)))
        .map(|(group, r)| (group, r.keys.as_str(), r.description.as_str()))
        .collect();
    assert!(rows.contains(&("Shell", "o", "Say a")), "{rows:?}");
    assert!(rows.contains(&("", "O", "echo b")), "{rows:?}");
}

#[test]
fn run_replaces_a_default_key() {
    let mut app = started("[keys]\n\"j\" = { run = \"echo hi\" }\n");
    press(&mut app, &["j"]);
    app.wait_for_commands(WAIT);
    // `j` no longer moves down
    assert_eq!(app.current_workspace(), None);
}

#[test]
fn a_command_widget_shows_its_first_line() {
    let mut app = started("[[bar]]\ntype = \"command\"\nrun = \"echo hi\"\n");
    // nothing until it has run
    assert_eq!(bar_text(&mut app), "");
    app.tick();
    app.wait_for_commands(WAIT);
    assert_eq!(bar_text(&mut app), " hi");
}

#[test]
fn a_failing_bar_command_is_reported_once() {
    let mut app = started("[[bar]]\ntype = \"command\"\nrun = \"exit 2\"\nevery = 1\n");
    app.tick();
    app.wait_for_commands(WAIT);
    assert_eq!(
        take_notification(&mut app),
        Some((Level::Error, "`exit 2` failed with exit code 2".into()))
    );
    for seconds in 1..=3 {
        app.fixed_now = Some(now() + TimeDelta::seconds(seconds));
        app.tick();
        app.wait_for_commands(WAIT);
        assert_eq!(take_notification(&mut app), None, "after {seconds}s");
    }
    assert_eq!(bar_text(&mut app), "");
}

#[cfg(unix)]
mod unix {
    use super::*;

    /// Runs a `run` key with the keys pressed first, and returns what the
    /// command wrote to its file
    fn key_output(command: &str, keys: &[&str]) -> String {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        let toml = format!(
            "[keys]\n\"o\" = {{ run = '''{command} > \"{}\"''' }}\n",
            out.display()
        );
        let mut app = started(&toml);
        press(&mut app, keys);
        press(&mut app, &["o"]);
        app.wait_for_commands(WAIT);
        assert_eq!(take_notification(&mut app), None);
        std::fs::read_to_string(out).unwrap()
    }

    #[test]
    fn a_key_command_sees_the_highlighted_todo() {
        let output = key_output(
            r#"printf '%s|%s|%s|%s' "$DOOIT_DESCRIPTION" "$DOOIT_WORKSPACE" "$DOOIT_STATUS" "${DOOIT_DUE-unset}""#,
            &["j", "tab", "j"],
        );
        assert_eq!(output, "Buy milk|Home|pending|");
    }

    #[test]
    fn a_key_command_sees_the_workspace_when_its_pane_has_focus() {
        let output = key_output(
            r#"printf '%s|%s|%s' "$DOOIT_DESCRIPTION" "$DOOIT_ID" "${DOOIT_STATUS-unset}""#,
            &["j", "tab", "j", "tab"],
        );
        assert_eq!(output, "Home|Workspace_2|unset");
    }

    #[test]
    fn descriptions_never_run_as_code() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("ran");
        let mut store = Store::open_in_memory().unwrap();
        store
            .add_workspace(None, &format!("$(touch {}) `touch {0}`", marker.display()))
            .unwrap();
        let (config, mut problems) = config::load_str(
            "[keys]\n\"o\" = { run = 'echo \"$DOOIT_DESCRIPTION\"' }\n",
            None,
        );
        let mut app = app(store);
        config::apply(&mut app, &config, &mut problems);
        press(&mut app, &["j", "o"]);
        app.wait_for_commands(WAIT);
        assert!(!marker.exists());
    }

    #[test]
    fn a_key_command_reports_its_first_stderr_line() {
        let mut app = started("[keys]\n\"o\" = { run = \"echo nope >&2; exit 1\" }\n");
        press(&mut app, &["o"]);
        app.wait_for_commands(WAIT);
        let (_, message) = take_notification(&mut app).unwrap();
        assert_eq!(
            message,
            "`echo nope >&2; exit 1` failed with exit code 1: nope"
        );
    }

    #[test]
    fn bar_output_isnt_read_as_markup() {
        let mut app = started("[[bar]]\ntype = \"command\"\nrun = \"echo '[bold]x[/bold]'\"\n");
        app.tick();
        app.wait_for_commands(WAIT);
        assert_eq!(bar_text(&mut app), " [bold]x[/bold]");
    }

    #[test]
    fn a_slow_bar_command_times_out_and_is_reported() {
        let mut app = started("[[bar]]\ntype = \"command\"\nrun = \"sleep 30\"\n");
        app.commands.runner.timeout = Duration::from_millis(200);
        app.tick();
        app.wait_for_commands(WAIT);
        let (_, message) = take_notification(&mut app).unwrap();
        assert_eq!(message, "`sleep 30` timed out after 0.2s");
    }

    /// Whether a process with this pid is still running (not a zombie)
    fn alive(pid: &str) -> bool {
        std::process::Command::new("kill")
            .args(["-0", pid])
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }

    #[test]
    fn commands_dont_outlive_dooit() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("pid");
        let toml = format!(
            "[keys]\n\"o\" = {{ run = 'sleep 30 & echo $! > \"{}\"; wait' }}\n",
            pid_file.display()
        );
        let mut app = started(&toml);
        press(&mut app, &["o"]);
        let deadline = std::time::Instant::now() + WAIT;
        let pid = loop {
            let pid = std::fs::read_to_string(&pid_file).unwrap_or_default();
            if pid.ends_with('\n') || std::time::Instant::now() > deadline {
                break pid.trim().to_string();
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(alive(&pid));
        // what the runtime does on quit
        app.stop_commands();
        app.wait_for_commands(WAIT);
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while alive(&pid) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!alive(&pid), "sleep {pid} outlived dooit");
    }

    #[test]
    fn background_children_dont_outlive_dooit() {
        // the shell exits at once, its output closed: only the background
        // child is left in its process group
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("pid");
        let toml = format!(
            "[keys]\n\"o\" = {{ run = 'sleep 999 >/dev/null 2>&1 & echo $! > \"{}\"' }}\n",
            pid_file.display()
        );
        let mut app = started(&toml);
        press(&mut app, &["o"]);
        app.wait_for_commands(WAIT);
        assert_eq!(app.commands.runner.in_flight(), 0);
        let pid = std::fs::read_to_string(&pid_file)
            .unwrap()
            .trim()
            .to_string();
        assert!(alive(&pid));
        // ticks in between don't forget it
        app.tick();
        app.tick();
        // what the runtime does on quit
        app.stop_commands();
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while alive(&pid) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let outlived = alive(&pid);
        if outlived {
            let _ = std::process::Command::new("kill")
                .args(["-9", &pid])
                .status();
        }
        assert!(!outlived, "sleep {pid} outlived dooit");
    }
}
