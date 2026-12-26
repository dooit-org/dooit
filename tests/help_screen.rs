mod common;

use common::{app, press, render, text};
use dooit::keys::{Binding, KeyMap};
use dooit::store::Store;
use dooit::theme::{Theme, blend};
use ratatui::buffer::Buffer;
use ratatui::style::Modifier;

fn one_workspace() -> Store {
    let mut store = Store::open_in_memory().unwrap();
    store.add_workspace(None, "Alpha").unwrap();
    store
}

/// Presses keys, drawing after each one like the event loop does
fn press_drawn(app: &mut dooit::app::App, keys: &[&str], width: u16, height: u16) {
    for key in keys {
        app.handle_key(key);
        render(app, width, height);
    }
}

fn find(buffer: &Buffer, needle: &str) -> (u16, u16) {
    for (y, line) in text(buffer).lines().enumerate() {
        if let Some(byte) = line.find(needle) {
            return (line[..byte].chars().count() as u16, y as u16);
        }
    }
    panic!("{needle:?} isn't on screen");
}

#[test]
fn the_help_screen_lists_every_key() {
    let mut app = app(one_workspace());
    press(&mut app, &["?"]);
    let buffer = render(&mut app, 100, 60);
    insta::assert_snapshot!(text(&buffer));
}

#[test]
fn a_wide_help_shows_two_columns_of_sections() {
    let mut app = app(one_workspace());
    press(&mut app, &["?"]);
    let buffer = render(&mut app, 140, 40);
    insta::assert_snapshot!(text(&buffer));
    // sections side by side, the headings on primary
    let (left, y) = find(&buffer, " Moving around ");
    let (right, _) = find(&buffer, " Copy and paste ");
    assert!(right > left + 40, "{left} {right}");
    assert_eq!(buffer[(left + 1, y)].bg, Theme::default().primary);
    let (x, y) = find(&buffer, "Toggle the completion");
    assert_eq!(buffer[(x, y)].fg, Theme::default().secondary);
}

#[test]
fn help_colours() {
    let theme = Theme::default();
    let mut app = app(one_workspace());
    press(&mut app, &["?"]);
    let buffer = render(&mut app, 100, 60);

    // the header's border
    let (x, y) = find(&buffer, "Welcome to Dooit!");
    assert_eq!(buffer[(x, y)].fg, theme.foreground3);
    assert_eq!(buffer[(x, y)].bg, theme.background1);
    assert_eq!(buffer[(x, y - 1)].fg, theme.background3);

    // the key table and its title
    let (x, y) = find(&buffer, " Key Bindings ");
    assert_eq!(buffer[(x, y)].bg, theme.primary);
    assert_eq!(buffer[(x + 1, y)].fg, theme.background1);
    assert_eq!(buffer[(x - 1, y)].bg, theme.background2);

    let (x, y) = find(&buffer, "<tab>    -> Switch");
    assert_eq!(buffer[(x, y)].fg, theme.primary);
    assert_eq!(buffer[(x, y)].bg, theme.background2);
    let arrow = &buffer[(x + 9, y)];
    assert_eq!(arrow.symbol(), "-");
    assert_eq!(arrow.fg, blend(theme.foreground1, theme.background2, 0.6));
    let description = &buffer[(x + 12, y)];
    assert_eq!(description.fg, theme.secondary);
    assert!(description.modifier.contains(Modifier::BOLD));

    // the outro
    let (x, y) = find(&buffer, "Thanks");
    assert_eq!(buffer[(x, y)].fg, theme.purple);
    let (x, y) = find(&buffer, " github -> ");
    let link = &buffer[(x + 1, y)];
    assert_eq!((link.fg, link.bg), (theme.primary, theme.background3));
    assert!(link.modifier.contains(Modifier::ITALIC));
    assert_eq!(buffer[(x - 1, y)].bg, theme.background1);
    let (x, y) = find(&buffer, " escape ");
    assert_eq!(buffer[(x, y)].bg, theme.primary);
    assert_eq!(buffer[(x + 1, y)].fg, theme.background1);
}

#[test]
fn a_short_terminal_scrolls_the_help_and_shows_how_far() {
    let mut app = app(one_workspace());
    press_drawn(&mut app, &["?", "j", "j", "down"], 100, 20);
    let buffer = render(&mut app, 100, 20);
    insta::assert_snapshot!(text(&buffer));

    // 3 of 38 lines down; the page keeps its full width
    let last = text(&buffer).lines().last().unwrap().to_string();
    assert!(last.ends_with(" 7%   "), "{last:?}");
    assert_eq!(find(&buffer, "Key Bindings").0, 44);
}

#[test]
fn scrolling_stops_at_the_ends() {
    let mut app = app(one_workspace());
    press_drawn(&mut app, &["?"], 100, 20);
    let max = app.help.unwrap().max_scroll;
    assert_eq!(max, 38);
    press_drawn(&mut app, &["k"], 100, 20);
    assert_eq!(app.help.unwrap().scroll, 0);
    for _ in 0..40 {
        press_drawn(&mut app, &["j"], 100, 20);
    }
    assert_eq!(app.help.unwrap().scroll, max);
    press_drawn(&mut app, &["up"], 100, 20);
    assert_eq!(app.help.unwrap().scroll, max - 1);
}

#[test]
fn a_narrow_help_wraps_descriptions_under_themselves() {
    let mut app = app(one_workspace());
    press(&mut app, &["?"]);
    let buffer = render(&mut app, 40, 200);
    let lines: Vec<String> = text(&buffer).lines().map(|l| l.trim().into()).collect();
    let at = lines
        .iter()
        .position(|l| l == "<tab>    -> Switch focus")
        .unwrap();
    assert_eq!(lines[at + 1], "between the");
    let (x, y) = find(&buffer, "between the");
    assert_eq!((x, y), (find(&buffer, "Switch focus").0, at as u16 + 1));
}

#[test]
fn escape_goes_back_to_the_trees() {
    let mut app = app(one_workspace());
    press(&mut app, &["?", "j", "escape"]);
    assert!(app.help.is_none());
    let buffer = render(&mut app, 100, 12);
    find(&buffer, "Workspaces");
    // the key went to the help screen, not the workspace tree
    assert_eq!(app.current_workspace(), None);
}

#[test]
fn the_help_shows_the_live_key_map() {
    let mut app = app(one_workspace());
    let mut keys = KeyMap::new();
    keys.bind("j", Binding::action("move_down"));
    keys.bind(
        "<ctrl+t>",
        Binding {
            help: Some("Cycle themes".into()),
            group: Some("Looks".into()),
            ..Binding::action("no_op")
        },
    );
    keys.bind("n", Binding::action("no_op"));
    keys.bind("?", Binding::action("show_help"));
    app.keys = keys;

    press(&mut app, &["?"]);
    let buffer = render(&mut app, 80, 30);
    insta::assert_snapshot!(text(&buffer));

    let theme = Theme::default();
    let (x, y) = find(&buffer, " Looks ");
    assert_eq!(buffer[(x, y)].bg, theme.primary);
    assert_eq!(buffer[(x + 1, y)].fg, theme.background3);
}
