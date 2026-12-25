//! Themes: the built-ins, `[themes]` and switching live with `set_theme`

mod common;

use std::collections::BTreeMap;

use common::{app, press, render, text};
use dooit::app::App;
use dooit::config;
use dooit::notify::Level;
use dooit::store::{Store, TodoParent};
use dooit::theme::{BUILTIN_THEMES, TEXTUAL_FOREGROUND, Theme};
use ratatui::buffer::Buffer;
use ratatui::style::{Color, Modifier};

/// Two workspaces, one with todos in each status and urgency
fn sample() -> Store {
    let mut store = Store::open_in_memory().unwrap();
    let work = store.add_workspace(None, "Work").unwrap();
    store.add_workspace(None, "Home").unwrap();
    let ws = TodoParent::Workspace(work);
    let edit = |store: &mut Store, description: &str, urgency: i64, pending: bool| {
        let id = store.add_todo(ws, description).unwrap();
        let mut todo = store.todo(id).unwrap().clone();
        todo.urgency = urgency;
        todo.pending = pending;
        todo.due = Some(common::now() - chrono::Duration::days(urgency));
        store.save_todo(todo).unwrap();
    };
    edit(&mut store, "Overdue", 4, true);
    edit(&mut store, "Done", 2, false);
    edit(&mut store, "Later", 3, true);
    store
}

/// Starts dooit the way `launch` does, with this as `config.toml`
fn started(toml: &str) -> App {
    let (config, mut problems) = config::load_str(toml, None);
    assert!(problems.is_empty(), "{:?}", problems.messages);
    let mut app = app(sample());
    config::apply(&mut app, &config, &mut problems);
    app
}

/// Workspace highlighted, todo pane focused with a todo highlighted
fn scene(app: &mut App) -> Buffer {
    press(app, &["j", "tab", "j"]);
    render(app, 60, 8)
}

fn hex(color: Color) -> String {
    match color {
        Color::Rgb(r, g, b) => format!("#{r:02X}{g:02X}{b:02X}"),
        other => format!("{other:?}"),
    }
}

/// The screen's colours, compactly: the text, each distinct style with a
/// letter, then the screen drawn with those letters
fn colour_dump(buffer: &Buffer) -> String {
    let mut styles: BTreeMap<(String, String, bool), char> = BTreeMap::new();
    let mut order = Vec::new();
    let area = buffer.area;
    let mut grid = String::new();
    for y in 0..area.height {
        for x in 0..area.width {
            let cell = &buffer[(x, y)];
            let key = (
                hex(cell.fg),
                hex(cell.bg),
                cell.modifier.contains(Modifier::BOLD),
            );
            let next = (b'a' + styles.len() as u8) as char;
            let letter = *styles.entry(key.clone()).or_insert_with(|| {
                order.push((next, key));
                next
            });
            grid.push(letter);
        }
        grid.push('\n');
    }
    let legend: Vec<String> = order
        .iter()
        .map(|(letter, (fg, bg, bold))| {
            let bold = if *bold { " bold" } else { "" };
            format!("{letter} {fg} on {bg}{bold}")
        })
        .collect();
    format!("{}\n\n{}\n\n{grid}", text(buffer), legend.join("\n"))
}

#[test]
fn every_built_in_theme_renders() {
    let nord_text = text(&scene(&mut started("")));
    for name in BUILTIN_THEMES {
        let mut app = started(&format!("theme = \"{name}\"\n"));
        assert_eq!(app.theme, Theme::builtin(name).unwrap());
        let buffer = scene(&mut app);
        // only the colours change
        assert_eq!(text(&buffer), nord_text, "{name}");

        let theme = &app.theme;
        let top = text(&buffer).lines().next().unwrap().to_string();
        let todos_title = top[..top.find(" Todos ").unwrap()].chars().count();
        let title = &buffer[(todos_title as u16, 0)];
        assert_eq!((title.fg, title.bg), (theme.background1, theme.primary));
        assert_eq!(buffer[(0, 7)].bg, theme.primary, "mode segment");
        assert_eq!(buffer[(59, 7)].bg, theme.secondary, "user segment");
        assert_eq!(buffer[(30, 7)].bg, theme.background2, "bar");
        assert_eq!(buffer[(0, 0)].fg, theme.background3, "unfocused border");

        insta::assert_snapshot!(name, colour_dump(&buffer));
    }
}

#[test]
fn a_user_theme_is_drawn() {
    let mut app = started(
        "theme = \"mine\"\n[themes.mine]\nextends = \"dooit-gruvbox\"\nprimary = \"#FE8019\"\n",
    );
    let buffer = scene(&mut app);
    assert_eq!(buffer[(0, 7)].bg, Color::Rgb(0xFE, 0x80, 0x19));
    let gruvbox = Theme::builtin("dooit-gruvbox").unwrap();
    assert_eq!(buffer[(59, 7)].bg, gruvbox.secondary);
}

#[test]
fn set_theme_switches_live() {
    let mut app = started(
        "[keys]\n\"<ctrl+g>\" = { action = \"set_theme\", args = [\"dooit-gruvbox\"] }\n\
         \"<ctrl+t>\" = { action = \"set_theme\", args = [\"mine\"] }\n\
         [themes.mine]\nextends = \"dooit-dracula\"\n",
    );
    let before = scene(&mut app);
    press(&mut app, &["ctrl+g"]);
    let after = render(&mut app, 60, 8);
    assert_eq!(app.theme.name, "dooit-gruvbox");

    // the same as starting with that theme
    let mut fresh = started("theme = \"dooit-gruvbox\"\n");
    assert_eq!(after, scene(&mut fresh));
    assert_ne!(before, after);

    press(&mut app, &["ctrl+t"]);
    assert_eq!(app.theme.name, "mine");
    assert_eq!(
        app.theme.primary,
        Theme::builtin("dooit-dracula").unwrap().primary
    );
}

#[test]
fn set_theme_with_an_unknown_name_warns_and_keeps_the_theme() {
    let mut app = started("theme = \"dooit-nymph\"\n");
    app.run_action("set_theme", &["dooit-gruvbx".into()])
        .unwrap();
    assert_eq!(app.theme.name, "dooit-nymph");
    let Some(dooit::app::BarOverlay::Notification(notification)) = &app.overlay else {
        panic!("no notification");
    };
    assert_eq!(notification.level, Level::Warning);
    let buffer = render(&mut app, 80, 6);
    let bar = text(&buffer).lines().last().unwrap().to_string();
    assert_eq!(
        bar.trim_end(),
        " No such theme: dooit-gruvbx, did you mean dooit-gruvbox?"
    );
    assert_eq!(buffer[(1, 5)].bg, app.theme.yellow);
}

#[test]
fn a_key_for_an_unknown_theme_is_reported_at_startup() {
    let (config, mut problems) = config::load_str(
        "[keys]\n\"<ctrl+g>\" = { action = \"set_theme\", args = [\"dooit-gruvbx\"] }\n",
        None,
    );
    let mut app = app(sample());
    config::apply(&mut app, &config, &mut problems);
    assert_eq!(
        problems.messages,
        [
            "keys.<ctrl+g> (line 2): name of 'set_theme': unknown value 'dooit-gruvbx', \
          did you mean 'dooit-gruvbox'?"
        ]
    );
}

/// Everything drawn under `theme`, on several screens
fn screens(theme: &str) -> Vec<Buffer> {
    let odd = "[themes.odd]\n\
        background1 = \"#010203\"\nbackground2 = \"#040506\"\nbackground3 = \"#070809\"\n\
        foreground1 = \"#F1F2F3\"\nforeground2 = \"#F4F5F6\"\nforeground3 = \"#F7F8F9\"\n\
        red = \"#A10000\"\norange = \"#A20000\"\nyellow = \"#A30000\"\ngreen = \"#00A400\"\n\
        blue = \"#0000A5\"\npurple = \"#A600A6\"\nmagenta = \"#A700A7\"\ncyan = \"#00A8A8\"\n\
        primary = \"#00A9A9\"\nsecondary = \"#0000AA\"\n";
    let started = || started(&format!("theme = \"{theme}\"\n{odd}"));
    let mut shots = Vec::new();

    // the dashboard, then the panes with the todos focused
    let mut app = started();
    shots.push(render(&mut app, 60, 8));
    shots.push(scene(&mut app));
    // search dims rows; the sort and confirm bars
    press(&mut app, &["/", "O"]);
    shots.push(render(&mut app, 60, 8));
    press(&mut app, &["escape", "escape", "ctrl+s"]);
    shots.push(render(&mut app, 60, 8));
    press(&mut app, &["escape", "x", "x"]);
    shots.push(render(&mut app, 60, 8));
    press(&mut app, &["n", "i"]);
    shots.push(render(&mut app, 60, 8));
    // help, and the problems notice over it
    let mut app = started();
    press(&mut app, &["?"]);
    shots.push(render(&mut app, 60, 30));
    app.notice = Some(dooit::notify::Notice {
        title: "Problems in config.toml".into(),
        messages: vec!["theme: something".into()],
    });
    shots.push(render(&mut app, 60, 30));
    shots
}

#[test]
fn every_colour_comes_from_the_theme() {
    // drawn in two themes that share no colour, a cell may only keep its
    // colour if it's Textual's own constant (or none)
    let nord = screens("dooit-nord");
    let odd = screens("odd");
    for (shot, (a, b)) in nord.iter().zip(&odd).enumerate() {
        assert_eq!(text(a), text(b), "screen {shot}");
        for (index, (x, y)) in a.content.iter().zip(&b.content).enumerate() {
            for (first, second) in [(x.fg, y.fg), (x.bg, y.bg)] {
                let allowed = matches!(first, Color::Reset) || first == TEXTUAL_FOREGROUND;
                assert!(
                    first != second || allowed,
                    "screen {shot}, cell {index} ({:?}): {first:?} in both themes",
                    x.symbol()
                );
            }
        }
    }
}
