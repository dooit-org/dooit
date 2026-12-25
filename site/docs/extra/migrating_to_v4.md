# Migrating to v4

dooit v4 is a rewrite of dooit in Rust. It looks and works the same, starts faster, and is configured differently: `config.py` is gone. Settings go in [`config.toml`](../configuration/toml.md), and anything a settings file can't do goes in an optional [`config.lua`](../configuration/lua.md). Everything dooit-extras offered is built in, so you don't need it any more.

## What stays the same

- **Your todos.** v4 uses the same database, in the same place, so your workspaces and todos are there when you start it. You can even switch between v3 and v4 on the same data.
- **The config folder.** `config.toml` and `config.lua` go where `config.py` was (`dooit config-loc` prints the paths).
- **Keys and looks.** The default keys, colors and layout are the same.

Coming from dooit v2? Run dooit v3 once first to move your data (`dooit migrate`), then come back here. v4 won't start while v2's `todo.yaml` is still in the data folder.

## Moving your config

1. Run `dooit config init` for a commented `config.toml` with every setting.
2. Go through your `config.py` and move each part over, using the sections below.
3. Once you're done, rename or remove `config.py`. While it's there and there's no `config.lua`, dooit reminds you at startup that it doesn't read it.

As you go, dooit tells you about any mistake when it starts (with the line and a suggestion) and keeps running on the defaults for that setting.

## Keys

```python
@subscribe(Startup)
def setup(api: DooitAPI, _):
    api.keys.set("<ctrl+n>", api.move_down, "Down", "Move")
    api.keys.set(["=", "+"], api.increase_urgency)
    api.keys.set("_", api.no_op)
    api.keys.set("<ctrl+e>", partial(api.edit, "effort"))
```

```toml
[keys]
"<ctrl+n>" = { action = "move_down", help = "Down", group = "Move" }
"=" = "increase_urgency"
"+" = "increase_urgency"
"_" = "none"
"<ctrl+e>" = { action = "edit", args = ["effort"] }
```

- Each key is one line; a list of keys becomes one line per key.
- `api.no_op` (to remove a binding) becomes `"none"`.
- The action names are the API's method names. The full list, with arguments, is on the [config.toml page](../configuration/toml.md#actions).
- A key that ran your own Python function becomes a [Lua action](../configuration/lua.md#actions), bound the same way:

```python
def complete_all(api: DooitAPI):
    ...

@subscribe(Startup)
def setup(api: DooitAPI, _):
    api.keys.set("<ctrl+a>", lambda: complete_all(api), "Complete all")
```

```lua
-- config.lua
dooit.action("complete_all", function()
  local workspace = dooit.current_workspace()
  if workspace == nil then
    return
  end
  for _, todo in ipairs(workspace.todos) do
    if todo.is_pending then
      todo:toggle_complete()
    end
  end
end, "Complete all")
```

```toml
[keys]
"<ctrl+a>" = "complete_all"
```

- A key that ran a shell command (with `subprocess`) can use `run` instead, with the highlighted item in environment variables:

```toml
[keys]
"o" = { run = 'notify-send "$DOOIT_DESCRIPTION"', help = "Notify" }
```

## Layout

```python
@subscribe(Startup)
def layout_setup(api: DooitAPI, _):
    api.layouts.workspace_layout = [WorkspaceWidget.description]
    api.layouts.todo_layout = [
        TodoWidget.status,
        TodoWidget.description,
        TodoWidget.recurrence,
        TodoWidget.due,
    ]
```

```toml
[layout]
workspaces = ["description"]
todos = ["status", "description", "recurrence", "due"]
```

## Vars

| `api.vars` | v4 |
|---|---|
| `always_expand_workspaces = True` | `[general] expand_workspaces = true` |
| `always_expand_todos = True` | `[general] expand_todos = true` |
| `show_confirm = False` | `[general] confirm_delete = false` |
| `mode` | `dooit.mode()` in Lua |
| `theme` | theme color names in `config.toml` (`color = "primary"`), or `dooit.theme()` in Lua |
| `current_workspace` / `current_todo` | `dooit.current_workspace()` / `dooit.current_todo()` in Lua |
| `workspaces_tree` / `todos_tree` | `dooit.workspaces()` / `dooit.todos{...}` in Lua |

## Themes

```python
from dooit_extras.themes import Gruvbox

@subscribe(Startup)
def setup(api: DooitAPI, _):
    api.css.set_theme(Gruvbox)
```

```toml
theme = "dooit-gruvbox"
```

dooit-extras' themes are built in: `dooit-nord`, `dooit-gruvbox`, `dooit-catppuccin`, `dooit-dracula`, `dooit-material`, `dooit-nymph` and `dooit-everforest`.

A theme class of your own becomes a `[themes]` table. List only the colors that differ from the theme it `extends`:

```python
class MyNord(DooitThemeBase):
    _name = "my-nord"
    # ... every color of dooit-nord, with:
    primary: str = "#88C0D0"
    secondary: str = DooitThemeBase.purple
```

```toml
theme = "my-nord"

[themes.my-nord]
extends = "dooit-nord"
primary = "#88C0D0"
secondary = "purple"
```

Where your config used `theme.primary` and friends for colors, write the color's name (`"primary"`). Theme colors follow the theme, so they also change with `set_theme`.

## CSS

v4 has no CSS. What CSS was mostly used for are settings now:

- borders: `[appearance] border` and `focused_border`
- dimming the unfocused list: `[appearance] unfocused_opacity`
- colors: themes, and the `color`/`bg`/`bold` settings of each column and widget

## Formatters

dooit-extras' formatters are settings:

| dooit-extras | config.toml |
|---|---|
| `status_icons(completed, pending, overdue)` | `[todo.status]`: `completed = { text = "x", color = "green", bold = false }`, and so on |
| `urgency_icons(icons, colors)` | `[todo.urgency] icons = [...]` and `colors = [...]` |
| `due_casual_format()` | `[todo.due] casual = true` |
| `due_danger_today()` | `[todo.due] today = { text = "Today", color = "red", bold = true }` |
| `due_icon(completed, pending, overdue)` | `[todo.due.icons]`: `pending = { text = "..." }`, and so on |
| `effort_icon(icon, color, show_on_zero)` | `[todo.effort] icon`, `color`, `style_icon_only = true`, `show_zero` |
| `recurrence_icon(icon, color)` | `[todo.recurrence] icon`, `color`, `style_icon_only = true` |
| `description_highlight_tags(color, fmt)` | `[todo.description] highlight_tags = "primary"`, `tag_format = "#{}"` |
| `description_highlight_link(color)` | `[todo.description] highlight_links = "primary"` |
| `description_strike_completed(dim)` | `[todo.description] strike_completed = true`, `dim_completed = true` |
| `todo_description_progress(fmt)` | `[todo.description] format_with_children`, with `{done}`, `{total}`, `{remaining}`, `{percent}` |
| `description_children_count(fmt)` on workspaces | `[workspace.description] children = "workspaces"` and `format_with_children = "{description} ({workspaces})"` |

For example:

```python
@subscribe(Startup)
def setup_formatters(api: DooitAPI, _):
    fmt = api.formatter
    theme = api.vars.theme
    fmt.todos.status.add(status_icons(completed="v", pending="o", overdue="!"))
    fmt.todos.due.add(due_casual_format())
    fmt.todos.due.add(due_danger_today())
    fmt.todos.effort.add(effort_icon(icon="+ "))
    progress = Text(" {completed_count}/{total_count}", style=theme.green).markup
    fmt.todos.description.add(todo_description_progress(fmt=progress))
    fmt.todos.description.add(description_highlight_tags(fmt="#{}"))
    fmt.todos.description.add(description_strike_completed())
```

```toml
[todo.status]
completed = { text = "v", color = "green", bold = false }
pending = { text = "o", color = "yellow", bold = false }
overdue = { text = "!", color = "red", bold = false }

[todo.due]
casual = true
today = { text = "Today", color = "red", bold = true }

[todo.effort]
icon = "+ "
color = "orange"
style_icon_only = true

[todo.description]
format_with_children = "{description}[green] {done}/{total}[/]"
highlight_tags = "primary"
tag_format = "#{}"
strike_completed = true
dim_completed = true
```

`todo_description_progress`' placeholders are renamed: `{completed_count}` is `{done}`, `{total_count}` is `{total}`, `{remaining_count}` is `{remaining}` and `{completed_percent}` is `{percent}`. Templates color their parts with markup (`[green]...[/]`) instead of Rich `Text`.

A formatter function of your own becomes a [Lua formatter](../configuration/lua.md#formatters). It replaces the whole cell (returning `nil` uses the `config.toml` look); there's no chain of formatters, so put everything for one column in one function:

```python
def my_due(due: datetime, model: Todo) -> str:
    if due.year != datetime.today().year:
        return due.strftime("%b %d, %Y")
    return due.strftime("%b %d")

@subscribe(Startup)
def setup(api: DooitAPI, _):
    api.formatter.todos.due.add(my_due)
```

```lua
dooit.formatter("todo.due", function(due, todo)
  if due == nil then
    return nil
  end
  local year, month, day = due:match("(%d+)-(%d+)-(%d+)")
  local time = os.time{year = tonumber(year), month = tonumber(month), day = tonumber(day)}
  if tonumber(year) ~= tonumber(os.date("%Y")) then
    return os.date("%b %d, %Y", time)
  end
  return os.date("%b %d", time)
end)
```

## Bar

```python
from dooit_extras.bar_widgets import Mode, Spacer, Clock, Date

@subscribe(Startup)
def setup(api: DooitAPI, _):
    theme = api.vars.theme
    api.bar.set([
        Mode(api),
        Spacer(api, width=0),
        Clock(api, fmt=" 󰥔 {} ", bg=theme.yellow),
        Spacer(api, width=1),
        Date(api, fmt=" {} "),
    ])
```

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

Every dooit-extras widget is a widget type. In each, `fmt` is `format`, `fg` is `color` and `bg` is `bg`:

| dooit-extras | `type` | Settings |
|---|---|---|
| `Mode(format_normal, format_insert, fmt)` | `mode` | `modes = { normal = { label = "..." }, insert = { label = "..." } }`, `format` |
| `Spacer(width=0)` | `spacer` | no `width` (fills the free space), or `width = n` |
| `Clock(format, fmt)` | `clock` | `time_format`, `format` |
| `Date(format, fmt)` | `date` | `date_format`, `format` |
| `CurrentWorkspace(fmt)` | `workspace` | `format`, `no_workspace_text` |
| `TextBox(text, fmt)` | `text` | `text`, `format` |
| `Platform(icon)` | `platform` | `icon` |
| `Ticker(resume_key, stop_key, paused_text, default_text, fmt)` | `ticker` | the same names, `format` |
| `StatusIcons(completed_icon, pending_icon, overdue_icon, fmt)` | `status_icons` | the same names, `format` |
| `WorkspaceProgress(fmt)` | `workspace_progress` | `format` (default `" {}% "`) |
| `Powerline.right_rounded()` (and the others) | `powerline` | `glyph = "right_rounded"` |
| `Custom(function)` | a Lua widget | see below |

The default colors of some types differ from dooit-extras' (most extras widgets were on `primary`; v4's `clock`, `date` and `workspace` are on `secondary` and `text` has none). Set `color` and `bg` when you want a particular look. Where dooit-extras' `Mode` used `primary` in INSERT too, add `modes = { insert = { bg = "primary" } }`.

### Custom widgets

A `Custom` widget becomes a Lua widget with [`dooit.widget`](../configuration/lua.md#bar-widgets). `@timer(n)` becomes `every = n`, and `@subscribe(Event)` becomes `on = {"event_name"}`:

```python
@timer(1)
def pending_count(api: DooitAPI, _):
    return str(len([t for t in api.vars.current_workspace.todos if t.is_pending]))

@subscribe(Startup)
def setup(api: DooitAPI, _):
    api.bar.set([Custom(api, function=pending_count, fmt=" {} left ")])
```

```lua
dooit.widget("pending_count", function()
  local workspace = dooit.current_workspace()
  if workspace == nil then
    return nil
  end
  local count = #dooit.todos{status = "pending", workspace = workspace}
  return tostring(count)
end, {every = 1})
```

```toml
[[bar]]
type = "pending_count"
format = " {} left "
bg = "primary"
```

A widget that only shows a command's output doesn't need Lua at all: use the [`command`](../configuration/toml.md#command) type.

## Dashboard

```python
@subscribe(Startup)
def dashboard_setup(api: DooitAPI, _):
    theme = api.vars.theme
    api.dashboard.set([
        Text("Welcome to Dooit!", style=Style(color=theme.primary, bold=True)),
        "",
        Text(datetime.now().strftime("%A, %d %b"), style=theme.secondary),
    ])
```

```toml
[dashboard]
lines = [
    "[bold primary]Welcome to Dooit![/]",
    "",
    "[secondary]{date}[/]",
]
```

- Rich `Text` styles become [markup](../configuration/toml.md#colors-and-markup).
- ASCII art goes in a multi-line string (`'''...'''`), which keeps its shape.
- Values worked out in Python become placeholders, filled in every time the dashboard shows: `{date}` (with `[dashboard] date_format`), `{due_today}`, `{overdue}`, `{pending}`, `{completed}` and `{total}`.
- For anything else, write a [`dooit.dashboard`](../configuration/lua.md#dashboard) function.

## Events and timers

`@subscribe` becomes `dooit.on`, and `@timer` becomes `dooit.every`:

```python
@subscribe(TodoStatusChanged)
def done(api: DooitAPI, event: TodoStatusChanged):
    if event.todo.is_completed:
        api.notify(f"Done: {event.todo.description}")

@timer(60)
def check(api: DooitAPI, _):
    ...
```

```lua
dooit.on("todo_status_changed", function(todo, old, new)
  if todo.is_completed then
    dooit.notify("Done: " .. todo.description)
  end
end)

dooit.every(60, function()
  -- ...
end)
```

| Python event | Lua event |
|---|---|
| `Startup` | `startup` |
| `ShutDown` | `shutdown` |
| `ModeChanged` | `mode_changed` (`old`, `new`) |
| `WorkspaceSelected` | `workspace_selected` |
| `TodoSelected` | `todo_selected` |
| `WorkspaceRemoved` | `workspace_removed` |
| `TodoRemoved` | `todo_removed` |
| `WorkspaceDescriptionChanged` | `workspace_description_changed` |
| `TodoDescriptionChanged` | `todo_description_changed` |
| `TodoDueChanged` | `todo_due_changed` |
| `TodoStatusChanged` | `todo_status_changed` |
| `TodoEffortChanged` | `todo_effort_changed` |
| `TodoRecurrenceChanged` | `todo_recurrence_changed` |
| `TodoUrgencyChanged` | `todo_urgency_changed` |

The handler gets the event's values as arguments (`todo, old, new`) instead of an event object. `StartSearch`, `StartSort` and `ShowConfirm` are covered by `mode_changed` (the mode becomes `"SEARCH"`, `"SORT"` or `"CONFIRM"`). The catch-all `DooitEvent`, `TodoEvent` and `WorkspaceEvent`, and `SwitchTab` and `SpawnHelp`, have no equivalent: listen to the specific events instead.

Most `Startup` handlers in a `config.py` only set things up (keys, bar, formatters, dashboard). Those are settings in `config.toml` now and need no handler.

## Todos and workspaces

The Python models become [handles](../configuration/lua.md#workspaces-and-todos), which read fields the same way and change items through methods:

| Python | Lua |
|---|---|
| `todo.description`, `todo.urgency`, `todo.effort` | the same |
| `todo.due` (a `datetime`) | `todo.due` (`"2026-12-25 10:30:00"`, or `nil`) |
| `todo.recurrence` (a `timedelta`) | `todo.recurrence` (`"1w"`, or `nil`) |
| `todo.status`, `todo.is_completed`, `todo.is_pending`, `todo.is_overdue` | the same |
| `todo.is_due_today()` | `todo.is_due_today` |
| `todo.todos`, `todo.parent_todo`, `todo.parent_workspace` | `todo.todos`, `todo.parent`, `todo.workspace` |
| `workspace.workspaces`, `workspace.todos`, `workspace.parent_workspace` | `workspace.workspaces`, `workspace.todos`, `workspace.parent` |
| `todo.toggle_complete()` | `todo:toggle_complete()` |
| `todo.description = "x"; todo.save()` | `todo:set{description = "x"}` |
| `todo.add_todo()` / `workspace.add_todo()` | `todo:add_todo("x")` / `workspace:add_todo{description = "x"}` |
| `workspace.add_workspace()` | `workspace:add_workspace("x")` |
| `todo.drop()` / `workspace.drop()` | `todo:remove()` / `workspace:remove()` |
| `api.notify(message, level)` | `dooit.notify(message, level)` |

## dooit-extras scripts

| dooit-extras | config.toml |
|---|---|
| `dim_unfocused(api, "60%")` | `[appearance] unfocused_opacity = 60` |
| `custom_tree_borders(api, focus_border, dim_border)` | `[appearance] focused_border = "..."`, `border = "..."` |
| `api.keys.set("<ctrl+b>", toggle_workspaces(api))` | `[keys] "<ctrl+b>" = "toggle_workspaces"` |

```toml
[appearance]
unfocused_opacity = 60
focused_border = "rounded"
border = "rounded"

[keys]
"<ctrl+b>" = "toggle_workspaces"
```

Textual's border names map to these: `round` is `rounded`, `heavy` is `thick` (or `heavy`), `double` and `dashed` stay, `inner` is `quadrant_inside`, `outer` and `thick` are `quadrant_outside`, `blank` stays, `hidden` and `none` are `none`. `ascii`, `solid`, `hkey`, `vkey`, `tall` and `wide` are closest to `plain`, and `panel` to `thick`.

## dooit-extras' example configs

dooit-extras' three example configs, in `config.toml`. Icons are Nerd Font glyphs, written as `\u` escapes so they survive copying.

### Config 1

![Config 1](https://raw.githubusercontent.com/dooit-org/dooit/main/imgs/config1.png)

```toml
# Workspaces: how many sub-workspaces, nothing when none
[workspace.description]
children = "workspaces"
format_with_children = "{description}[primary] ({workspaces}) [/]"

[todo.status]
completed = { text = "\uf14a ", color = "green", bold = false }
pending = { text = "\U000f078b ", color = "yellow", bold = false }
overdue = { text = "\U000f0157 ", color = "red", bold = false }

[todo.urgency]
icons = ["  \U000f03a4", "  \U000f03a7", "  \U000f03aa", "  \U000f03ad"]

[todo.due]
casual = true

[todo.due.icons]
completed = { text = "\uf274 " }
pending = { text = "\uf272 " }
overdue = { text = "\uf273 " }

[todo.description]
format_with_children = "{description}[green] \uf05d {done}/{total}[/]"
highlight_tags = "primary"
tag_format = "\uf02b {}"

[[bar]]
type = "mode"
modes = { insert = { bg = "primary" } }

[[bar]]
type = "spacer"

[[bar]]
type = "status_icons"
bg = "background2"

[[bar]]
type = "text"
text = " \uf2dc "
format = "{}"
color = "background1"
bg = "primary"

# the weather, from wttr.in, every 10 minutes
[[bar]]
type = "command"
run = "curl -s 'wttr.in/?format=%t'"
every = 600
color = "foreground3"
bg = "background3"

[[bar]]
type = "text"
text = " \U000f0954 "
format = "{}"
color = "background1"
bg = "primary"

[[bar]]
type = "clock"
time_format = "%I:%M %p"
color = "foreground3"
bg = "background3"

[dashboard]
lines = [
    "[bold italic primary]I alone shall stand against the darkness of my overdue tasks[/]",
    "",
'''
[primary]
                     .
                    / V\
                  / `  /
                 <<   |
                 /    |
               /      |
             /        |
           /    \  \ /
          (      ) | |
  ________|   _/_  | |
<__________\______)\__)
    [/]''',
    "",
    "[bold italic secondary] \U000f0e18 {date} [/]",
]
```

### Config 2

![Config 2](https://raw.githubusercontent.com/dooit-org/dooit/main/imgs/config2.png)

```toml
# dooit-catppuccin with three colors changed
theme = "catppuccin-extras"

[themes.catppuccin-extras]
extends = "dooit-catppuccin"
purple = "#b4befe"
magenta = "#f5c2e7"
cyan = "#89dceb"
primary = "purple"
secondary = "blue"

[layout]
todos = ["status", "effort", "description", "due"]

[workspace.description]
children = "workspaces"
format_with_children = "{description}[primary] ({workspaces}) [/]"

[todo.status]
completed = { text = "\uf058 ", color = "green", bold = false }
pending = { text = "\uf059 ", color = "yellow", bold = false }
overdue = { text = "\uf06a ", color = "red", bold = false }

[todo.urgency]
icons = ["  \U000f0bec", "  \U000f0bef", "  \U000f0bf2", "  \U000f0bf5"]

[todo.due]
casual = true

[todo.due.icons]
completed = { text = "\U000f1ad0 " }
pending = { text = "\U000f1ada " }
overdue = { text = "\U000f1ae6 " }

[todo.effort]
icon = "\U000f1807 "
color = "orange"
style_icon_only = true

[todo.description]
format_with_children = "{description}[green] \uf058 {done}/{total}[/]"
highlight_tags = "primary"
tag_format = "\uf02b {}"
strike_completed = true
dim_completed = true

[[bar]]
type = "text"
text = " \U000f011b "
format = "{}"
color = "background1"
bg = "magenta"

[[bar]]
type = "spacer"
width = 1

[[bar]]
type = "mode"
format = "{}"
modes = { normal = { label = " \U000f0df8 NORMAL " }, insert = { label = " \U000f06ff INSERT ", bg = "primary" } }

[[bar]]
type = "spacer"

[[bar]]
type = "workspace_progress"
format = " \U000f07af {}% "
bg = "secondary"

[[bar]]
type = "spacer"
width = 1

[[bar]]
type = "date"
format = " \U000f00f0 {} "
bg = "primary"

[dashboard]
lines = [
    "[bold italic secondary]Another day, another opportunity to organize my todos and then procrastinate[/]",
'''
[primary]
   ,-.       _,---._ __  / \
 /  )    .-'       `./ /   \
(  (   ,'            `/    /|
 \  `-"             \'\   / |
  `.              ,  \ \ /  |
   /`.          ,'-`----Y   |
  (            ;        |   '
  |  ,-.    ,-'         |  /
  |  | (   |      [red]TODOS[/red] | /
  )  |  \  `.___________|/
  `--'   `--'
    [/]''',
    "",
    "",
    "[green]\U000f0820 Tasks pending today: {due_today}[/]",
    "[red]\U000f0047 Tasks still overdue: {overdue}[/]",
]
```

The same dashboard written in Lua is on the [config.lua page](../configuration/lua.md#dashboard).

### Config 3

![Config 3](https://raw.githubusercontent.com/dooit-org/dooit/main/imgs/config3.png)

```toml
theme = "dooit-everforest"

[layout]
todos = ["status", "description", "due"]

[workspace.description]
children = "workspaces"
format_with_children = "{description}[primary] ({workspaces}) [/]"

[todo.status]
completed = { text = "\U000f14fb ", color = "green", bold = false }
pending = { text = "\U000f14fc ", color = "yellow", bold = false }
overdue = { text = "\U000f14fc ", color = "red", bold = false }

[todo.due]
casual = true

[todo.due.icons]
completed = { text = "\U000f0405 " }
pending = { text = "\U000f1897 " }
overdue = { text = "\U000f141a " }

[todo.description]
format_with_children = "{description}[green] \ued7a {done}/{total}[/]"
highlight_tags = "primary"
tag_format = "\U000f032a {}"
strike_completed = true
dim_completed = true

[[bar]]
type = "mode"
format = " \U000f032a {}"
bold = true
modes = { normal = { label = "NOR" }, insert = { label = "INS", bg = "primary" } }

[[bar]]
type = "powerline"
glyph = "right_rounded"
color = "primary"

[[bar]]
type = "spacer"

[[bar]]
type = "powerline"
glyph = "left_rounded"
color = "primary"

# a stopwatch: s starts it, S pauses (and resets when paused)
[[bar]]
type = "ticker"
format = " \U000f13ab {} "

[[bar]]
type = "powerline"
glyph = "left_rounded"
color = "yellow"
bg = "primary"

[[bar]]
type = "clock"
time_format = "%H:%M"
format = " \U000f0954 {} "
bg = "yellow"

[dashboard]
lines = [
    "[bold italic secondary]Welcome again to your daily life, piled with unfinished tasks![/]",
'''
[primary]
                                                    ____
                                         v        _(    )
        _ ^ _                          v         (___(__)
       '_\V/ `
       ' oX`
          X
          X           [reverse] Help, I can't finish! [/reverse]
          X          -                                      .
          X        \O/                                      |\
          X.a##a.   M                                       |_\
       .aa########a.>>                                 _____|_____
    .a################aa.                              \ [secondary] DOOIT [/secondary] /
~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
[/]''',
    "",
    "",
    "[secondary]Will you finish your tasks today?[/]",
]

[appearance]
unfocused_opacity = 60
```

## If you tried the Python config.toml

The Python version's unreleased `config.toml` support was the starting point for v4's. A few settings changed:

| Before | v4 |
|---|---|
| `[todo.due] format = "%b %d"` | `[todo.due] date_format = "%b %d"` (`format` is always a template now) |
| a clock's or date's `format = "%H:%M"` | `time_format = "%H:%M"` / `date_format = "..."`; `format` is the text around it, like `" {} "` |
| `[appearance] css` | gone (no CSS) |
| Rich color names like `bright_red` | theme color names or hex values |
| the `date` mode in a mode widget's `modes` | gone (no DATE mode) |
| `config.py` with `@widget` and `@action` | `config.lua` with `dooit.widget` and `dooit.action` |

Labels, texts, icons and `format` templates take color markup now, and a workspace uses `format_with_children` when it has todos or sub-workspaces (`[workspace.description] children = "todos"` brings back counting only todos).
