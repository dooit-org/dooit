# config.toml

`config.toml` holds dooit's settings: themes, keys, columns, the dashboard, the bar and more. Everything is optional: write only what you want to change.

```sh
dooit config init   # writes a commented config.toml to start from (never overwrites one)
dooit config-loc    # prints where config.toml and config.lua live
```

The starter file from `dooit config init` lists every setting, commented out. Uncomment (remove the leading `# `) what you want to change.

For things a settings file can't do, like reacting to events, running code on a timer, or writing your own bar widgets and formatters, add a [`config.lua`](./lua.md) next to it.

## Load order

1. Dooit's built-in defaults
2. `config.toml`
3. [`config.lua`](./lua.md), which wins when both set the same thing

Tables are merged setting by setting, so `[todo.due]` with only `casual = true` keeps every other due setting. Lists (like `[layout] todos` or `[dashboard] lines`) replace the default list. Listing any `[[bar]]` replaces the whole default bar.

`dooit -c some.toml` uses `some.toml` instead of `config.toml`, and `dooit -c some.lua` uses `some.lua` instead of `config.lua`. The other file still loads.

## Bad settings never stop dooit

A mistake in `config.toml` never stops dooit from starting. The bad setting is left out, so its default applies, and everything else still loads. When dooit starts, a box lists what's wrong, with line numbers. Press any key to close it.

For this file:

<!-- no-check: shows mistakes on purpose -->
```toml
theme = "dooit-gruvbx"

[todo.due]
format = "%d %b"
color = "cyna"

[keys]
"<ctrl+g>" = "move_dwn"

[[bar]]
type = "clok"
```

dooit starts with its defaults for those settings and shows:

```txt
Problems in config.toml
• theme (line 1): unknown value 'dooit-gruvbx', did you mean 'dooit-gruvbox'?
• todo.due.format (line 4): unknown field `format`, expected one of `date_format`, `time_format`, `casual`, `relative`, `today`, `icons`, `color`, `bg`, `bold`
• todo.due.color (line 5): expected a theme color name or a color like '#88C0D0', got 'cyna'
• keys.<ctrl+g> (line 8): unknown value 'move_dwn', did you mean 'move_down'?
• bar[1].type (line 11): unknown value 'clok', did you mean 'clock'?
```

A list with a bad item (`todos = ["status", "descripton"]`) keeps its default as a whole. A key binding with a mistake is skipped, so the key keeps its default. A bar widget of an unknown type, or without a setting it needs, is left out; if no widget is left, the default bar is used. A file that isn't valid TOML at all is reported with its line, and dooit runs on its defaults.

## Colors and markup

Wherever a color is expected, use a theme color name or a hex value:

- theme colors: `background1`, `background2`, `background3`, `foreground1`, `foreground2`, `foreground3`, `red`, `orange`, `yellow`, `green`, `blue`, `purple`, `magenta`, `cyan`, `primary`, `secondary`
- hex: `"#88C0D0"` or `"#8CD"`

Theme color names follow the theme, so switching themes (even while dooit runs, with `set_theme`) recolors everything.

**Styled entries** are small tables like `pending = { text = "o", color = "yellow", bold = true }`. They take `text`, `color`, `bg` and `bold`. Texts in styled entries are shown exactly as written.

**Markup**: templates (`format`, `format_with_children`, `tag_format`), dashboard lines and bar texts can color parts of themselves, like Rich markup:

| Markup | Does |
|---|---|
| `[green]done[/]` | `done` in green; `[/]` closes the last tag |
| `[bold primary]x[/]` | several styles at once |
| `[on red]x[/]` | a background color |
| `[#88C0D0]x[/]` | a hex color |
| `[red]a[/red]` | closes that tag by name |
| `bold` / `b`, `italic` / `i`, `underline` / `u`, `strike` / `s`, `dim` / `d`, `reverse` / `r` | text styles; `not bold` turns one off |
| `\[` | a literal `[` (in a `"..."` string, write `\\[`) |

Something in brackets that doesn't look like a tag, like `[1/2]` or `[Note]`, is shown as written. Text you type into dooit (descriptions, a command's output) is never read as markup. In templates and dashboard lines, <code v-pre>{{</code> and <code v-pre>}}</code> write literal braces.

## Themes

```toml
theme = "my-gruvbox"

[themes.my-gruvbox]
extends = "dooit-gruvbox"   # the theme to start from; dooit-nord if left out
primary = "#FE8019"         # only the colors you change
secondary = "orange"        # a color name means that color in this theme
```

| Setting | Default | |
|---|---|---|
| `theme` | `"dooit-nord"` | the theme to use: a built-in one or one of yours |
| `[themes.<name>]` | | your own theme: `extends` and any of the 16 theme colors |

Built-in themes: `dooit-nord` (the default), `dooit-gruvbox`, `dooit-catppuccin`, `dooit-dracula`, `dooit-material`, `dooit-nymph` and `dooit-everforest`.

A theme can extend another of your themes. A theme color can be a hex value or the name of another color of the same theme (`primary = "cyan"`). Your themes can't use a built-in theme's name.

## General

```toml
[general]
confirm_delete = true      # ask before removing an item
expand_workspaces = false  # always show every workspace expanded
expand_todos = false       # always show every todo expanded
```

## Layout

The columns of each list, in order. The description takes the width the other columns leave.

```toml
[layout]
workspaces = ["description"]
todos = ["status", "description", "due", "urgency"]
empty = "-"
```

Workspaces only have `description`. Todos have `status`, `description`, `due`, `urgency`, `effort` and `recurrence`. A column has to be in the layout for you to edit it. `empty` is what a cell with no value shows, dim (no due date, urgency 0, ...); `""` leaves it blank.

## Keys

List only the keys you want to change; the rest keep their defaults.

```toml
[keys]
"D" = "remove_node"                                   # a key and an action
"xx" = "none"                                         # remove a default binding
"<ctrl+n>" = { action = "move_down", help = "Down", group = "Move" }
"<ctrl+e>" = { action = "edit", args = ["effort"] }   # an action with arguments
"<ctrl+g>" = { action = "set_theme", args = ["dooit-gruvbox"] }
"o" = { run = 'notify-send "$DOOIT_DESCRIPTION"', help = "Notify" }
```

- **Key names:** single characters are written as typed (`"j"`, `"G"`, `"+"`, `" "` for space). Other keys go in `<>`: `<tab>`, `<shift+tab>`, `<enter>`, `<escape>`, `<backspace>`, `<delete>`, `<insert>`, `<up>`, `<down>`, `<left>`, `<right>`, `<home>`, `<end>`, `<pageup>`, `<pagedown>`, `<f1>` to `<f12>`, and modifiers like `<ctrl+s>`, `<alt+j>` or `<ctrl+alt+j>`.
- **Sequences:** `"gg"` or `"<ctrl+x>d"` run after the keys are pressed in turn. There's no timeout; `escape` clears a half-typed sequence.
- **Binding fields:** `action` (or `run`, below), `args` (a list of texts), `help` (the help screen's description; defaults to the action's own) and `group` (the help screen's heading for it; defaults to the action's section, like "Moving around" or "Tree", and "Your actions" for Lua actions and `run` keys).
- `"none"` removes a binding, including from the help screen.
- Keys work in NORMAL mode. While editing, the editor's own keys apply. `ctrl+c` always quits.
- Actions you define in [`config.lua`](./lua.md#actions) can be bound the same way, with any `args`.

### Default keys

| Key | Action | Key | Action |
|---|---|---|---|
| `<tab>` | `switch_focus` | `J` / `K` | `shift_down` / `shift_up` |
| `j` / `k` | `move_down` / `move_up` | `xx` | `remove_node` |
| `gg` / `G` | `go_to_top` / `go_to_bottom` | `y` | `copy_description_to_clipboard` |
| `i` | `edit_description` | `Y` | `copy_model` |
| `d` | `edit_due` | `p` / `P` | `paste_model_below` / `paste_model_above` |
| `r` | `edit_recurrence` | `c` | `toggle_complete` |
| `e` | `edit_effort` | `=` `+` / `-` `_` | `increase_urgency` / `decrease_urgency` |
| `a` | `add_sibling` | `/` | `start_search` |
| `A` | `add_child_node` | `<ctrl+s>` | `start_sort` |
| `z` | `toggle_expand` | `?` | `show_help` |
| `Z` | `toggle_expand_parent` | `<ctrl+q>` | `quit` |

### Actions

| Action | Arguments | Does |
|---|---|---|
| `switch_focus` | | move between the workspace list and the todo list |
| `toggle_workspaces` | | hide or show the workspace list; the todos take the full width (unbound by default) |
| `move_down` / `move_up` | | move the cursor |
| `go_to_top` / `go_to_bottom` | | move to the first or last item |
| `edit_description` | | edit the highlighted item's description |
| `edit_due` / `edit_effort` / `edit_recurrence` | | edit that column of the highlighted todo |
| `edit` | `column`: `status`, `description`, `due`, `urgency`, `effort` or `recurrence` | edit any column: `args = ["urgency"]` |
| `add_sibling` | | add an item below the highlighted one |
| `add_child_node` | | add an item inside the highlighted one |
| `remove_node` | | remove the highlighted item (asks first if `confirm_delete`) |
| `shift_up` / `shift_down` | | move the highlighted item among its siblings |
| `toggle_expand` | | expand or collapse the highlighted item |
| `toggle_expand_parent` | | expand or collapse the highlighted item's parent |
| `toggle_complete` | | complete a todo, or set it back to pending |
| `increase_urgency` / `decrease_urgency` | | change a todo's urgency (1 to 4) |
| `copy_description_to_clipboard` | | copy the description to the system clipboard |
| `copy_model` | | copy the highlighted item, with everything inside it |
| `paste_model_below` / `paste_model_above` | | paste the copied item next to the highlighted one |
| `start_search` | | filter the focused list |
| `start_sort` | | sort the highlighted item and its siblings |
| `show_help` | | show the help screen |
| `notify` | `message`, then optionally `level`: `info`, `warning` or `error` | show a message in the bar: `args = ["Hi", "warning"]` |
| `set_theme` | `name`: a theme name | switch themes while dooit runs |
| `ticker_resume` | | start the ticker widget's stopwatch, or carry on after a pause |
| `ticker_stop` | | pause the stopwatch, or reset it when paused |
| `quit` | | quit dooit |
| `no_op` | | do nothing |

Action names are checked when dooit starts: an unknown one is reported (with "did you mean …?") and the key keeps its default. Arguments are checked when the key runs: `{ action = "edit", args = ["efort"] }` shows "No such column: efort" in the bar.

## Shell commands

A key with `run` runs a shell command instead of an action:

```toml
[keys]
"o" = { run = 'notify-send "$DOOIT_DESCRIPTION"', help = "Notify" }
"<ctrl+o>" = { run = 'xdg-open "$DOOIT_DESCRIPTION"' }
```

Commands run with `sh -c` (`cmd /C` on Windows), in the background, so dooit never waits for them. A command still running after 10 seconds is stopped, and commands still running when dooit quits are stopped too, including anything a command started in the background (`sleep 60 &`). A command that fails (or is stopped) shows its first error line in the bar; one that succeeds shows nothing. Without `help`, the help screen shows the command.

The [`command` bar widget](#command) runs commands the same way.

What's highlighted is passed in environment variables:

| Variable | Holds |
|---|---|
| `DOOIT_WORKSPACE` | the highlighted workspace's description |
| `DOOIT_WORKSPACE_ID` | the highlighted workspace's id, like `Workspace_3` |
| `DOOIT_DESCRIPTION` | the highlighted todo's description while the todo list has focus, otherwise the workspace's |
| `DOOIT_ID` | the id of that same item, like `Todo_12` |
| `DOOIT_STATUS` | that todo's status: `pending`, `completed` or `overdue` |
| `DOOIT_DUE` | that todo's due date, like `2026-12-25 10:30:00`; empty when it has none |
| `DOOIT_URGENCY` | that todo's urgency |
| `DOOIT_EFFORT` | that todo's effort |

The todo variables are only set while the todo list has focus. Always quote them (`"$DOOIT_DESCRIPTION"`), so a description with spaces or symbols stays one argument and never runs as code.

::: warning Windows
`cmd.exe` pastes `%VARIABLE%` into the command text before running it, so a description could run as a command. Don't write `%DOOIT_...%` in the command; read the variables from a script instead (`run = "my-script.bat"`).
:::

## Todo columns

### Status

```toml
[todo.status]
pending = { text = "o", color = "yellow", bold = true }
completed = { text = "x", color = "green", bold = true }
overdue = { text = "!", color = "red", bold = true }
```

A todo is overdue when it's pending and its due date has passed. Each status is a styled entry; the values above are the defaults.

### Due

```toml
[todo.due]
date_format = "%Y-%m-%d"   # strftime
time_format = "(%H:%M)"    # added after the date when the due has a time
casual = true              # "Dec 25", plus " '27" when it isn't this year
relative = true            # "Tomorrow", "in 3 days", "5 days ago" within a week
today = { text = "Today", color = "red", bold = true }
color = "foreground2"
bg = "background2"
bold = false

[todo.due.icons]
pending = { text = "~ ", color = "yellow" }
completed = { text = "v ", color = "green" }
overdue = { text = "! ", color = "red" }
```

| Setting | Default | |
|---|---|---|
| `date_format` | `"%Y-%m-%d"` | how the date is written ([strftime](https://docs.rs/chrono/latest/chrono/format/strftime/index.html)) |
| `time_format` | `"(%H:%M)"` | how the time is written, after the date, when the due has one (hour or minute not zero); `""` hides it |
| `casual` | `true` | write the date as `Dec 25`, or `Dec 25 '27` in another year, instead of `date_format`; `false` uses `date_format` |
| `relative` | `true` | within a week of today, write the date as `Today`, `Tomorrow`, `Yesterday`, `in 3 days` or `5 days ago`; further away, `casual` or `date_format` applies |
| `today` | `{ text = "Today" }` | a styled entry for a due date that's today: `text` replaces the date, and its style goes over the date's |
| `color`, `bg`, `bold` | none | the date's style |
| `[todo.due.icons]` | empty | an icon before the date, by status: `pending`, `completed`, `overdue` (styled entries) |

### Urgency

```toml
[todo.urgency]
icons = ["!1", "!2", "!3", "!4"]
colors = ["green", "yellow", "orange", "red"]
hide_lowest = true
bold = true
bg = "background2"
```

`icons` and `colors` have one value per urgency level, 1 to 4 (4 is the most urgent). A todo with urgency 0 shows the `empty` text. `hide_lowest` (default `false`) shows urgency 1, every new todo's, the same way, so only raised urgencies stand out. `bold` and `bg` apply to every level.

### Effort

```toml
[todo.effort]
icon = "+"
color = "orange"
bg = "background2"
bold = false
style_icon_only = true
show_zero = false
```

| Setting | Default | |
|---|---|---|
| `icon` | `""` | text before the value |
| `color`, `bg`, `bold` | none | the style |
| `style_icon_only` | `false` | style only the icon and leave the value plain |
| `show_zero` | `true` | show an effort of 0; `false` leaves the cell empty |

### Recurrence

```toml
[todo.recurrence]
icon = "~"
color = "blue"
bg = "background2"
bold = false
style_icon_only = true
```

The same settings as effort, without `show_zero`. A recurrence shows as its largest whole unit: `30m`, `5h`, `3d`, `2w`.

## Descriptions

```toml
[todo.description]
format = "{description}"
format_with_children = "{description} [green]({done}/{total})[/]"
highlight_tags = "blue"
tag_format = "#{}"
highlight_links = "primary"
strike_completed = true
dim_completed = true

[workspace.description]
format = "{description}"
format_with_children = "{description}[primary] ({workspaces})[/]"
children = "workspaces"
highlight_tags = "blue"
tag_format = "#{}"
highlight_links = "primary"
```

| Setting | Default | |
|---|---|---|
| `format` | `"{description}"` | the template for items with nothing nested; only `{description}` |
| `format_with_children` | none | the template for items with something nested (see below), with counts |
| `highlight_tags` | none | color each `@tag` (a word starting with `@`) |
| `tag_format` | `"@{}"` | how a tag is shown; `{}` is the tag without its `@` |
| `highlight_links` | none | color web links (`http://`, `https://`), underlined and italic |
| `strike_completed` | `false` | strike through completed todos' descriptions |
| `dim_completed` | `false` | dim completed todos' descriptions |
| `children` | `"any"` (workspaces: `"todos"`) | workspaces only: what makes a workspace use `format_with_children`: `"any"` (todos or sub-workspaces), `"todos"` or `"workspaces"` |

`[workspace.description]` takes the same settings as `[todo.description]`, plus `children`. Its default `format_with_children` is `"{description} [dim]({remaining})[/]"` with `children = "todos"`: a workspace with todos shows how many are left, dimly (`Work (2)`). `strike_completed` and `dim_completed` have no effect there, since workspaces are never completed.

`format_with_children` is used for todos with sub-todos and for workspaces with something nested (as `children` says); other items use `format`. It can use these counts:

| Placeholder | Counts |
|---|---|
| `{done}` | completed todos directly inside |
| `{total}` | todos directly inside (a workspace's top-level todos) |
| `{remaining}` | todos directly inside that aren't completed |
| `{percent}` | completed todos as a percentage, rounded |
| `{workspaces}` | sub-workspaces (workspaces only) |

Templates take [markup](#colors-and-markup), so a literal tag-like `[x]` in a template is written `\\[x]` (or `'\[x]'`). The description itself is never read as markup.

## Dashboard

The dashboard shows in the right pane while no workspace is highlighted. The default:

![Default Dashboard](./imgs/default_dashboard.png)

Yours:

```toml
[dashboard]
align = "center"
date_format = "%A, %d %b"
lines = [
    "[bold italic secondary]Another day, another chance to get things done[/]",
    '''
[primary] /\_/\
( o.o )  [red]TODOS[/red]
 > ^ <[/]''',
    "",
    "[green]Due today: {due_today}[/]",
    "[red]Overdue: {overdue}[/]",
    "{date}",
]
```

| Setting | Default | |
|---|---|---|
| `lines` | `["Welcome to Dooit!", "", "If you're stuck, press '?' for help."]` | what to show, one block per entry |
| `align` | `"center"` | where each block goes: `"left"`, `"center"` or `"right"` |
| `date_format` | `"%A, %d %b"` | how `{date}` is written (strftime) |

- Each entry of `lines` is a block. A single-line entry wraps when the pane is too narrow. A multi-line entry (between `'''` marks) keeps its shape, for ASCII art: its lines share a left edge, and it's cut at the pane's edges instead of wrapping.
- Lines take [markup](#colors-and-markup). A tag can stay open across the lines of one entry, as in the cat above.
- These placeholders fill in with live counts every time the dashboard shows: `{due_today}` (pending todos due today), `{overdue}`, `{pending}` (overdue included), `{completed}`, `{total}` (todos at any depth), and `{date}`. Write <code v-pre>{{</code> for a literal `{`.
- The dashboard is centred vertically. One that's too tall starts at the top.
- A line with a mistake (bad markup, an unknown placeholder) is reported but still shown, as well as it can be. An entry that isn't text brings back the default lines.
- A [`dooit.dashboard`](./lua.md#dashboard) function in `config.lua` replaces these lines.

## Appearance

```toml
[appearance]
unfocused_opacity = 50
border = "rounded"
focused_border = "double"
```

| Setting | Default | |
|---|---|---|
| `unfocused_opacity` | `100` | 1 to 100: fades the list you're not in toward the background; 100 is off |
| `border` | `"thick"` | the border of the unfocused list and of the dashboard |
| `focused_border` | `"thick"` | the border of the focused list |

Borders: `plain`, `rounded`, `double`, `thick` (or `heavy`), `dashed`, `quadrant_inside`, `quadrant_outside`, `blank` (spaces instead of lines, title kept) and `none` (or `hidden`; no border and no title).

## Bar

The bar is a list of widgets, left to right. Listing any `[[bar]]` replaces the whole default bar, which is:

```toml
[[bar]]
type = "mode"

[[bar]]
type = "status_icons"
completed_icon = "x "
pending_icon = "o "
overdue_icon = "! "

[[bar]]
type = "spacer"

[[bar]]
type = "text"
text = "[dim]? help[/]"

[[bar]]
type = "clock"

[[bar]]
type = "spacer"
width = 1

[[bar]]
type = "user"
```

That's the mode, the highlighted workspace's completed, pending and overdue counts, a hint for the help screen, the time and your user name. When the widgets don't all fit, spacers shrink first; then the widget at the right edge is cut short and those after it are left out.

Every widget takes:

| Setting | Default | |
|---|---|---|
| `type` | | the widget type (below), or a type `config.lua` defines with [`dooit.widget`](./lua.md#bar-widgets) |
| `format` | `" {} "` | the text around the widget's value, which goes in `{}`; takes [markup](#colors-and-markup) |
| `color`, `bg`, `bold` | the type's own | the style, over the type's own colors |
| `width` | none | a fixed width, or `0` to fill the free space; without one a widget is as wide as its text, and left out when it has no text |

| Type | Shows | Own settings | Default style |
|---|---|---|---|
| [`mode`](#mode) | the mode: NORMAL, INSERT, ... | `modes` | `background1` on `primary` (INSERT: on `secondary`) |
| [`spacer`](#spacer) | empty space | | none |
| [`clock`](#clock-and-date) | the time | `time_format` (default `"%H:%M:%S"`) | `background1` on `secondary` |
| [`date`](#clock-and-date) | the date | `date_format` (default `"%b %d"`) | `background1` on `secondary` |
| `user` | your user name | | `background1` on `secondary` |
| [`workspace`](#workspace) | the highlighted workspace | `no_workspace_text` | `background1` on `secondary` |
| [`text`](#text) | a text of yours | `text` | none |
| [`platform`](#platform) | the operating system | `icon` | `background1` on `primary` |
| [`ticker`](#ticker) | a stopwatch | `resume_key`, `stop_key`, `default_text`, `paused_text` | `background1` on `primary` |
| [`status_icons`](#status-icons) | completed, pending and overdue counts | `completed_icon`, `pending_icon`, `overdue_icon` | `background1` on `background3` |
| [`workspace_progress`](#workspace-progress) | how much of the workspace is done | | `background1` on `primary` |
| [`powerline`](#powerline) | a powerline separator | `glyph` | `background1` on `background2` |
| [`command`](#command) | a shell command's output | `run`, `every` | none |

Widgets without a background show on the bar's own (`foreground3` on `background2`). The bar updates live: the clock ticks, counts follow your edits, the workspace follows the cursor.

![Sample Bar](./imgs/sample_bar.png)

```toml
[[bar]]
type = "mode"

[[bar]]
type = "spacer"

[[bar]]
type = "clock"
format = " 󰥔 {} "
bg = "yellow"

[[bar]]
type = "spacer"
width = 1

[[bar]]
type = "date"
format = " {} "
```

### Mode

```toml
[[bar]]
type = "mode"
modes = { normal = { label = "NOR" }, insert = { label = "INS", bg = "green" } }
```

`modes` sets each mode's own look: `normal`, `insert`, `search`, `sort` and `confirm`, each with `label` (shown instead of the mode's name; takes markup), `color`, `bg` and `bold`. With many modes, a sub-table reads better:

```toml
[[bar]]
type = "mode"
format = " {} "
bold = true

[bar.modes]
normal = { label = "NOR", bg = "primary" }
insert = { label = "INS", bg = "green" }
search = { label = "SEARCH" }
sort = { label = "SORT" }
confirm = { label = "SURE?", bg = "red" }
```

In INSERT the background is `secondary`, unless the widget sets `bg` or `modes.insert` does.

### Spacer

```toml
[[bar]]
type = "spacer"            # no width: fills the free space

[[bar]]
type = "spacer"
width = 2                  # two columns
bg = "background3"         # colors its whole width
```

A spacer without a `width` (or with `width = 0`) fills the space the other widgets leave. Several fills share it.

### Clock and date

```toml
[[bar]]
type = "clock"
time_format = "%I:%M %p"

[[bar]]
type = "date"
date_format = "%A, %d %b"
format = " 󰃰 {} "
```

`time_format` and `date_format` are strftime patterns; `format` is the text around them.

### Workspace

```toml
[[bar]]
type = "workspace"
format = " in {} "
no_workspace_text = "no workspace"
```

The highlighted workspace's description, as `parent/child` when it's nested. With no workspace highlighted it shows `no_workspace_text` (default empty, so the widget is hidden).

### Text

```toml
[[bar]]
type = "text"
text = "[bold]dooit[/]"
format = "{}"
color = "primary"
```

`text` takes markup.

### Platform

```toml
[[bar]]
type = "platform"
icon = true
```

The operating system's name (the Linux distribution's, on Linux), after its Nerd Font icon. `icon = false` shows just the name.

### Ticker

```toml
[[bar]]
type = "ticker"
format = " 󰔛 {} "
resume_key = "s"
stop_key = "S"
default_text = "No Timers"
paused_text = "Paused"
```

A stopwatch. `resume_key` starts it, or carries on after a pause; `stop_key` pauses it, and resets it when it's already paused. While running it shows the time, like `1h 2m 5s`. Every ticker widget shows the same stopwatch.

| Setting | Default | |
|---|---|---|
| `resume_key` | `"s"` | the key for `ticker_resume`; `""` binds none |
| `stop_key` | `"S"` | the key for `ticker_stop`; `""` binds none |
| `default_text` | `"No Timers"` | shown before it's started (takes markup) |
| `paused_text` | `"Paused"` | shown while paused (takes markup) |

A ticker key never replaces another binding: if it clashes with a key in use, dooit says so and leaves it unbound. Use `""` and bind `ticker_resume` and `ticker_stop` in `[keys]` to pick keys there.

### Status icons

```toml
[[bar]]
type = "status_icons"
completed_icon = "done "
pending_icon = "todo "
overdue_icon = "late "
bg = "background2"
```

How many of the highlighted workspace's top-level todos are completed (green), pending (yellow, overdue included) and overdue (red), each after its icon. The default icons are Nerd Font glyphs. Hidden with no workspace highlighted.

### Workspace progress

```toml
[[bar]]
type = "workspace_progress"
format = " {}% done "
```

The share of the highlighted workspace's top-level todos that are completed, as a whole percentage (rounded down). Its `format` defaults to `" {}% "`. Hidden with no workspace highlighted.

### Powerline

```toml
[[bar]]
type = "powerline"
glyph = "right_rounded"
color = "primary"
```

A powerline separator (a Nerd Font glyph). `glyph` is required: `lower_left_triangle`, `lower_right_triangle`, `upper_left_triangle`, `upper_right_triangle`, `right_arrow`, `left_arrow`, `right_rounded`, `left_rounded`, `left_ice`, `right_ice`, `left_flame` or `right_flame`. Its `format` defaults to `"{}"`. Set `color` to the widget it leads into and `bg` to the one it leads out of.

### Command

```toml
[[bar]]
type = "command"
run = "git -C ~/notes branch --show-current"
every = 10
```

The first line a shell command prints. `run` is required; `every` is how often to run it, in whole seconds (default 5). It runs in the background like [`run` keys](#shell-commands), with the same environment variables. When it fails, the widget empties and the bar shows the error (once, until the error changes). The output is shown as written, never as markup.

### Your own widgets

Any widget you can't build from these, write in Lua with [`dooit.widget`](./lua.md#bar-widgets) and use its name as the `type`. Its own settings are passed to your function:

<!-- no-check: needs the config.lua on the Lua page -->
```toml
[[bar]]
type = "todo_count"
label = "left: "
bg = "secondary"
```

## dooit-extras, built in

Everything dooit-extras added is part of dooit v4: its themes are built in, its bar widgets are the widget types above, and its formatters and scripts are settings. The [migration guide](../extra/migrating_to_v4.md) shows each one next to its TOML.
