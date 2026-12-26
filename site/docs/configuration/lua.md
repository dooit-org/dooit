# config.lua

[`config.toml`](./toml.md) covers settings. For everything else, like reacting to events, running code on a timer, your own key actions, bar widgets, formatters and dashboards, write a `config.lua` next to it (`dooit config-loc` prints where). It's optional, and it loads after `config.toml`, so it wins when both set the same thing.

dooit runs it with [Lua 5.4](https://www.lua.org/manual/5.4/). Everything dooit offers is in the global `dooit` table.

```lua
-- config.lua
dooit.on("todo_status_changed", function(todo, old, new)
  if new == "completed" then
    dooit.notify("Done: " .. todo.description)
  end
end)
```

`dooit -c some.lua` uses `some.lua` instead of `config.lua`.

## How it runs

- The file runs once at startup, after `config.toml` is read and before the bar is built, so widgets and actions it defines can be used in `config.toml`.
- Your functions run on dooit's own thread, one at a time, between key presses and redraws. Changes they make are saved and shown at once, just like changes made with keys.
- **Errors never stop dooit.** An error while loading the file stops the file there (what it set up before the error stays) and shows in the startup box, as `Problems in config.lua`. An error in one of your functions later shows in the bar, with the file and line, and dooit carries on.
- **Time limit:** a call running longer than 5 seconds is stopped with an error, so a mistake like `while true do end` can't freeze dooit. Formatters and the dashboard run while the screen is drawn, so they get 1 second; one that runs over is no longer used.
- Handlers that keep setting each other off (a change firing an event whose handler makes another change, and so on) are stopped after 20 rounds, with an error.
- Every standard library is there except `debug`.

## Events

`dooit.on(event, fn)` calls `fn` each time the event happens. Every handler of an event runs, in the order they were added.

```lua
dooit.on("mode_changed", function(old, new)
  if new == "INSERT" then
    dooit.notify("Editing...")
  end
end)

dooit.on("todo_removed", function(todo)
  dooit.notify("Removed: " .. todo.description, "warning")
end)
```

| Event | Arguments | When |
|---|---|---|
| `startup` | | once the config is loaded, before the first key |
| `shutdown` | | when dooit quits |
| `mode_changed` | `old`, `new` | the mode changes: `"NORMAL"`, `"INSERT"`, `"SEARCH"`, `"SORT"`, `"CONFIRM"` |
| `workspace_selected` | `workspace` | another workspace is highlighted; `nil` when none is |
| `todo_selected` | `todo` | another todo is highlighted; `nil` when none is |
| `workspace_removed` | `workspace` | a workspace is removed, also when the workspace it's in is removed |
| `todo_removed` | `todo` | a todo is removed, also when the todo or workspace it's in is removed |
| `workspace_description_changed` | `workspace`, `old`, `new` | a workspace's description changes |
| `todo_description_changed` | `todo`, `old`, `new` | a todo's description changes |
| `todo_due_changed` | `todo`, `old`, `new` | a todo's due date changes |
| `todo_status_changed` | `todo`, `old`, `new` | a todo's status changes: `"pending"`, `"overdue"` or `"completed"` |
| `todo_effort_changed` | `todo`, `old`, `new` | a todo's effort changes |
| `todo_recurrence_changed` | `todo`, `old`, `new` | a todo's recurrence changes |
| `todo_urgency_changed` | `todo`, `old`, `new` | a todo's urgency changes |

- `workspace` and `todo` are [handles](#workspaces-and-todos). `old` and `new` read like the handle's field: `todo_due_changed` gets `"2026-12-25 10:30:00"` or `nil`, `todo_urgency_changed` gets numbers.
- The `_removed` events get a plain table of the item's last values instead of a handle, since a handle to a removed item reads `nil`: `id` and `description` for a workspace; `id`, `description`, `due`, `effort`, `urgency`, `recurrence`, `status`, `is_completed`, `is_pending`, `is_overdue` and `is_due_today` for a todo.
- Change events fire for every todo a change touches: completing a todo that completes its parent fires `todo_status_changed` for both.
- Changes made by another program (dooit reloads the database when it changes) don't fire change events.

## Timers

`dooit.every(seconds, fn)` calls `fn` every `seconds` seconds (at least 0.1). The first call is after `seconds`, not at once.

```lua
dooit.every(15 * 60, function()
  local overdue = #dooit.todos{status = "overdue"}
  if overdue > 0 then
    dooit.notify(overdue .. " todos are overdue", "warning")
  end
end)
```

If dooit falls behind (the computer was asleep), a missed timer runs once, not once for each missed turn. An error in a timer is shown once, and again only if it changes.

## Actions

`dooit.action(name, fn, help)` makes an action that keys in `config.toml` can run. `help` is what the help screen shows for it.

```lua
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
end, "Complete every todo in the workspace")

-- args from the key binding come in as text
dooit.action("add_quick", function(description, due)
  local workspace = dooit.current_workspace()
  if workspace then
    workspace:add_todo{description = description, due = due}
  end
end, "Add a todo")
```

```toml
# config.toml
[keys]
"<ctrl+a>" = "complete_all"
"<ctrl+t>" = { action = "add_quick", args = ["Stand-up", "31 dec 10am"] }
```

An action can't take the name of a built-in action, `run` or `none`. Defining a name again replaces it. The binding's `args` are passed to `fn` as texts.

## Shell commands

`dooit.run(command, callback)` runs a shell command in the background, like a [`run` key](./toml.md#shell-commands): with `sh -c` (`cmd /C` on Windows), the same `DOOIT_*` environment variables, and stopped after 10 seconds. dooit doesn't wait for it.

When it's done, `callback(ok, output)` runs: `ok` is `true` and `output` is what it printed (trimmed), or `ok` is `false` and `output` says what went wrong. Without a callback, only a failure is shown, in the bar.

```lua
dooit.action("pull_notes", function()
  dooit.run("git -C ~/notes pull --quiet", function(ok, output)
    if ok then
      dooit.notify("Notes are up to date")
    else
      dooit.notify(output, "error")
    end
  end)
end, "Pull my notes")

dooit.action("open_link", function()
  dooit.run('xdg-open "$DOOIT_DESCRIPTION"')
end, "Open the highlighted todo")
```

## Reading what's on screen

| Function | Returns |
|---|---|
| `dooit.current_workspace()` | the highlighted workspace, or `nil` |
| `dooit.current_todo()` | the highlighted todo, or `nil` |
| `dooit.workspaces()` | the top-level workspaces, in order |
| `dooit.todos{status = ..., workspace = ...}` | every todo at any depth, in tree order. `status` keeps only `"pending"` (overdue included), `"completed"` or `"overdue"` ones; `workspace` keeps only that workspace's own todos. Both are optional |
| `dooit.mode()` | the mode: `"NORMAL"`, `"INSERT"`, `"SEARCH"`, `"SORT"` or `"CONFIRM"` |
| `dooit.theme()` | the theme's 16 colors by name, as `"#RRGGBB"` (`dooit.theme().primary`), and its `name` |
| `dooit.notify(message, level)` | shows `message` in the bar; `level` is `"info"` (the default), `"warning"` or `"error"` |

```lua
dooit.action("count_today", function()
  local count = 0
  for _, todo in ipairs(dooit.todos{status = "pending"}) do
    if todo.is_due_today then
      count = count + 1
    end
  end
  dooit.notify(count .. " due today")
end, "How many todos are due today")
```

## Workspaces and todos

Workspaces and todos are **handles**: they hold only the item's id and look it up each time you read a field, so they're always up to date. A handle to an item that was removed reads `nil` for every field, and doesn't raise an error. It stays that way even when a new item later gets the same id. A misspelt field is an error that suggests the right one.

When another program changes the database, dooit reloads it. If that program removed an item and added another, the new item can get the old one's id, and dooit can't tell that apart from an edit. So a handle made before the reload reads `nil` once its item was changed or removed by the other program. Items the other program left alone keep their handles. To reach the item again, get a fresh handle (`dooit.current_todo()`, `ws.todos`, ...).

### Todo fields

| Field | Value |
|---|---|
| `id` | a number |
| `description` | text |
| `due` | `"2026-12-25 10:30:00"`, or `nil` |
| `effort` | a number |
| `urgency` | a number, 0 to 4 (0: none) |
| `recurrence` | like `"1w"`, `"3d"`, `"12h"`, `"30m"`, or `nil` |
| `status` | `"pending"`, `"overdue"` or `"completed"` |
| `is_completed` | `true` when completed |
| `is_pending` | `true` when not completed (overdue included) |
| `is_overdue` | `true` when pending and past its due date |
| `is_due_today` | `true` when its due date is today, whatever its status |
| `todos` | its sub-todos, a list of handles |
| `parent` | the todo it's inside, or `nil` |
| `workspace` | the workspace it's in |

### Workspace fields

| Field | Value |
|---|---|
| `id` | a number |
| `description` | text |
| `todos` | its top-level todos, a list of handles |
| `workspaces` | its sub-workspaces, a list of handles |
| `parent` | the workspace it's inside, or `nil` for a top-level one |

Handles compare equal when they point to the same item (`todo.workspace == dooit.current_workspace()`), and `tostring(todo)` gives `"todo 12"`. A handle to a removed item never equals one to a new item with the same id.

### Changing items

Items change only through these methods. They work like the keys: the change is saved, events fire, the screen updates, and the same rules apply (completing a todo completes its sub-todos, and so on). Adding an item fires the events that adding it with a key and typing in its fields would: `add_todo{description = "Pay rent", due = "1 jan"}` fires `todo_description_changed` (from `""`) and `todo_due_changed`.

| Method | Does |
|---|---|
| `todo:toggle_complete()` | completes the todo, or sets it back to pending |
| `todo:set{...}` | changes fields: `description`, `due`, `effort`, `urgency`, `recurrence` |
| `todo:add_todo(spec)` | adds a sub-todo, last, and returns it |
| `workspace:add_todo(spec)` | adds a todo, last, and returns it |
| `workspace:add_workspace(spec)` | adds a sub-workspace, last, and returns it |
| `workspace:set{description = ...}` | changes the description |
| `todo:remove()`, `workspace:remove()` | removes the item and everything inside it, without asking |

- `set` reads each value the way the editor reads typed text: `due = "31 dec 5pm"`, `recurrence = "1w"`, `effort = 3`, `urgency = 4`. `due = false` (or `""`) clears the due date, `recurrence = false` the recurrence. A bad value is an error, and then nothing is changed. The status changes only with `toggle_complete()`.
- `spec` for `add_todo` is a description (`"Buy milk"`) or a table of the same fields as `set` (`{description = "Pay rent", due = "1 jan", recurrence = "4w"}`). For `add_workspace` it's a description or `{description = ...}`.
- A method on a removed item does nothing and returns `nil`, like its fields: no error. (`add_todo` and `add_workspace` return `nil` instead of the new item.)
- Formatters and the dashboard can read handles but not change them.

```lua
dooit.action("plan_week", function()
  local workspace = dooit.current_workspace()
  if workspace == nil then
    dooit.notify("Highlight a workspace first", "warning")
    return
  end
  local week = workspace:add_workspace("This week")
  local review = week:add_todo{description = "Weekly review", recurrence = "1w"}
  review:add_todo("Clear the inbox")
  review:add_todo("Look at next week")
end, "Add a workspace for this week")

dooit.action("bump_overdue", function()
  for _, todo in ipairs(dooit.todos{status = "overdue"}) do
    todo:set{urgency = 4}
  end
end, "Make every overdue todo urgent")
```

## Styled text

Widgets, formatters and the dashboard return text. A plain Lua string is always shown exactly as written, never read as markup, so a description or a command's output can't turn into colors by accident. For color, make **styled text**:

| Function | Makes |
|---|---|
| `dooit.styled(text, style)` | `text` (a string, styled text, or a list of them) in one style |
| `dooit.markup(text)` | styled text from `config.toml`'s [markup](./toml.md#colors-and-markup): `dooit.markup("[green]done[/]")` |

`style` is a table of `color`, `bg` (theme color names or hex values), `bold`, `italic`, `underline`, `strike`, `dim` and `reverse` (`true` or `false`). Styles already inside `text` win over it, like nested markup tags.

Styled text joins with `..` (with strings and numbers too), `tostring(text)` gives the plain text and `#text` its width on screen. Wherever text is expected you can also give a list of pieces, which are joined:

```lua
local done = dooit.styled("done", {color = "green", bold = true})
local line = "3 " .. done .. " today"
local same = {"3 ", done, " today"}
local warning = dooit.markup("[bold red]late[/] by ") .. 2 .. " days"
```

Colors stay theme names until drawn, so switching themes recolors them.

## Bar widgets

`dooit.widget(name, fn, options)` makes a bar widget type. Use its name as a `[[bar]]` entry's `type`:

```lua
-- runs after every key press
dooit.widget("todo_count", function(options)
  local pending = #dooit.todos{status = "pending"}
  return (options.label or "") .. pending
end)

-- runs when a todo's status changes
local last = nil
dooit.on("todo_status_changed", function(todo, old, new)
  if new == "completed" then
    last = todo.description
  end
end)
dooit.widget("last_done", function()
  if last then
    return dooit.styled("✓ " .. last, {color = "green"})
  end
end, {on = {"todo_status_changed"}})

-- runs every minute
local started = os.time()
dooit.widget("session", function()
  return (os.time() - started) // 60 .. "m"
end, {every = 60})
```

```toml
# config.toml
[[bar]]
type = "todo_count"
label = "left: "
bg = "secondary"

[[bar]]
type = "spacer"

[[bar]]
type = "last_done"

[[bar]]
type = "session"
format = " up {} "
```

- `fn(options)` returns the widget's text (a string, styled text or a list of pieces), or `nil` for none; a widget without a `width` is then hidden. The text goes into the entry's `format`, and gets its `color`, `bg` and `bold`, like a built-in widget.
- `options` holds the entry's own settings: everything but `type`, `width`, `format`, `color`, `bg` and `bold`. One widget type can serve several entries with different settings.
- When `fn` runs: once at startup, then after each event in `on` (after that event's handlers), and every `every` seconds (at least 0.1). With neither `on` nor `every`, it runs after every key press.
- It never runs while the screen is drawn: the bar shows the text from its last run.
- A widget's name can't be a built-in type's. Defining a name again replaces it.
- If `fn` fails, the widget empties and the error shows in the bar (once, until it changes).

## Formatters

`dooit.formatter(column, fn)` formats a column. `column` is one of `"todo.status"`, `"todo.description"`, `"todo.due"`, `"todo.urgency"`, `"todo.effort"`, `"todo.recurrence"` and `"workspace.description"`.

`fn(value, item)` gets the column's value (as the handle's field reads it: `"pending"`, the description, `"2026-12-25 10:30:00"` or `nil`, a number, `"1w"` or `nil`) and the item's handle. What it returns replaces the cell entirely; `nil` uses the `config.toml` look for that cell.

```lua
dooit.formatter("todo.due", function(due, todo)
  if due ~= nil and todo.is_overdue then
    return dooit.styled("late!", {color = "red", bold = true})
  end
  return nil -- everything else looks as [todo.due] says
end)

-- words starting with ! in red
dooit.formatter("todo.description", function(description, todo)
  local pieces = {}
  for word, space in description:gmatch("(%S+)(%s*)") do
    if word:sub(1, 1) == "!" then
      pieces[#pieces + 1] = dooit.styled(word, {color = "red"})
    else
      pieces[#pieces + 1] = word
    end
    pieces[#pieces + 1] = space
  end
  return pieces
end)
```

- Formatters run every time the screen is drawn, so keep them quick. They can read handles but not change anything.
- `dooit.formatter(column, nil)` removes a formatter. Defining one again replaces it.
- If a formatter fails, that cell uses the `config.toml` look and the error shows in the bar once.

## Dashboard

`dooit.dashboard(fn)` gives the dashboard's lines. `fn(counts)` runs every time the dashboard is drawn, with the same counts as the `[dashboard]` placeholders: `due_today`, `overdue`, `pending`, `completed` and `total`.

It returns a list of lines (each a string, styled text or a list of pieces), or one text. A line with newlines in it keeps its shape, like a multi-line entry in `config.toml`; `[dashboard] align` still applies. `nil` (or an error) shows the `[dashboard]` lines instead; `dooit.dashboard(nil)` removes the function.

```lua
dooit.dashboard(function(counts)
  local lines = {
    dooit.styled(os.date("%A, %d %B"), {color = "primary", bold = true}),
    "",
  }
  if counts.overdue > 0 then
    lines[#lines + 1] = dooit.styled(counts.overdue .. " overdue", {color = "red"})
  end
  lines[#lines + 1] = counts.pending .. " pending, " .. counts.completed .. " done"
  return lines
end)
```

dooit-extras' config 2 dashboard, in Lua:

```lua
dooit.dashboard(function(counts)
  local cat = dooit.markup([=[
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
    [/]]=])
  return {
    dooit.styled(
      "Another day, another opportunity to organize my todos and then procrastinate",
      {color = "secondary", bold = true, italic = true}
    ),
    cat,
    "",
    "",
    dooit.styled("Tasks pending today: " .. counts.due_today, {color = "green"}),
    dooit.styled("Tasks still overdue: " .. counts.overdue, {color = "red"}),
  }
end)
```

## Reference

| Function | |
|---|---|
| `dooit.on(event, fn)` | [run `fn` on an event](#events) |
| `dooit.every(seconds, fn)` | [run `fn` on a timer](#timers) |
| `dooit.action(name, fn, help)` | [an action for `[keys]`](#actions) |
| `dooit.run(command, callback)` | [a shell command in the background](#shell-commands) |
| `dooit.notify(message, level)` | [a message in the bar](#reading-what-s-on-screen) |
| `dooit.current_workspace()`, `dooit.current_todo()`, `dooit.workspaces()`, `dooit.todos{...}` | [workspaces and todos](#reading-what-s-on-screen) |
| `dooit.mode()`, `dooit.theme()` | [the mode and the theme's colors](#reading-what-s-on-screen) |
| `dooit.styled(text, style)`, `dooit.markup(text)` | [styled text](#styled-text) |
| `dooit.widget(name, fn, options)` | [a bar widget type](#bar-widgets) |
| `dooit.formatter(column, fn)` | [a column formatter](#formatters) |
| `dooit.dashboard(fn)` | [the dashboard](#dashboard) |
