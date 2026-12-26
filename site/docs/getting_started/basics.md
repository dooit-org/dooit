# Basics

A short tour of using dooit. Every key here is the default; you can change any of them in [`config.toml`](../configuration/toml.md#keys).

## The screen

Workspaces are on the left, the highlighted workspace's todos on the right, and the bar at the bottom. While no workspace is highlighted, the right side shows the dashboard. Workspaces and todos can be nested as deep as you like; faint guide lines show what's inside what. A workspace with todos shows how many are left, dimly: `Work (2)`. An empty pane says which key adds the first item (`No todos yet: press a to add one`).

Press `?` for the help screen, which lists every key in sections (moving around, editing, the tree, ...; two columns on a wide screen). `j`/`k` scroll it, `escape` closes it. `ctrl+q` quits, and so does `ctrl+c`, always.

## Modes

The bar shows the mode on its left, then how many of the highlighted workspace's todos are completed, pending and overdue; on the right, a `? help` hint, the time and your user name. The modes:

| Mode | When |
|---|---|
| NORMAL | moving around; keys run actions |
| INSERT | editing a value |
| SEARCH | typing a search |
| SORT | picking how to sort |
| CONFIRM | answering "Remove …? [y/N]" |

## Moving around

| Key | Does |
|---|---|
| `j` / `k` | move down / up |
| `gg` / `G` | go to the top / bottom |
| `tab` | switch between workspaces and todos |
| `z` | expand or collapse the highlighted item |
| `Z` | expand or collapse its parent |

Keys like `gg` and `xx` are sequences: press the keys in turn. `escape` clears a half-typed one.

## Adding, removing, moving

| Key | Does |
|---|---|
| `a` | add an item below the highlighted one |
| `A` | add an item inside the highlighted one |
| `xx` | remove the highlighted item and everything in it (asks first) |
| `K` / `J` | move the item up / down among its siblings |

Before removing, the bar names the item and counts everything inside it, at every depth: `Remove "Plan trip" and its 3 todos? [y/N]`. Only `y` removes it.

A new item starts in INSERT mode, ready for its description.

## Editing

| Key | Edits |
|---|---|
| `i` | the description |
| `d` | the due date |
| `r` | the recurrence |
| `e` | the effort |
| `c` | toggles completed |
| `=` or `+` / `-` or `_` | urgency up / down |

`enter` or `escape` saves the edit. While editing:

| Key | Does |
|---|---|
| `left` / `right` | move the cursor |
| `ctrl+left` / `ctrl+right` | move by word |
| `home` / `end` | go to the start / end |
| `backspace` / `delete` | delete a character |
| `ctrl+w` / `ctrl+delete` | delete a word back / forward |
| `ctrl+l` | clear |

A column has to be shown to be edited; see [`[layout]`](../configuration/toml.md#layout) to show effort and recurrence.

### Descriptions

Any text. A word starting with `@` is a tag, like `@work`; you can color tags with [`highlight_tags`](../configuration/toml.md#descriptions). Brackets are shown as typed.

### Status

A todo is **pending**, **completed** or **overdue** (pending, with its due date passed). `c` completes a todo or sets it back to pending. Completing works through the whole tree:

- completing a todo completes everything inside it;
- completing the last pending todo inside a todo completes that todo too;
- a pending todo inside makes every todo above it pending;
- setting a todo back to pending, when nothing inside it is pending, sets what's inside pending too.

### Due dates

Type a date the way you'd say it:

| You type | You get |
|---|---|
| `2025-01-31`, `31 jan`, `January 31st` | 31 January (this year when no year is given) |
| `jan 31 5pm`, `2025-01-31 14:30` | that day at that time |
| `10am`, `14:30`, `noon` | today at that time |
| `tomorrow`, `tomorrow at 5pm` | tomorrow, optionally at a time |
| `friday`, `next fri 9am` | the coming (or next week's) Friday |
| `in 3 days`, `3 days`, `+3d`, `2w`, `next month` | that far from today |
| `31/01/2025`, `01/31/2025` | 31 January 2025 (month first unless the first number can only be a day) |

What you leave out is taken from today (and 00:00 for the time). An empty value removes the due date, and text dooit can't read keeps the old date. The list shows dates the short way: `Today (18:00)`, `Dec 27`, or `Jan 02 '27` in another year; the time only when it isn't midnight. `d` still starts from the full date (`2026-12-25 18:00`). See [`[todo.due]`](../configuration/toml.md#due) to change this.

### Urgency

A level from 1 (lowest) to 4 (highest); 0 means none. `=`/`+` and `-`/`_` change it.

### Effort

A whole number. It means whatever you want: points, hours, a streak.

### Recurrence

How often a todo repeats: a number and a unit, like `1d` or `2w`.

| Unit | Means |
|---|---|
| `m` | minutes |
| `h` | hours |
| `d` | days |
| `w` | weeks |

Completing a recurring todo doesn't complete it: its due date moves on by the recurrence. Setting a recurrence on a todo with no due date sets the due date to now.

## Searching

`/` starts a search in the focused list. As you type, items that don't match are dimmed and the cursor skips them, the matching text is highlighted, and the bar counts the matches (`3 matches`); every item is expanded while a search is on. `enter` keeps the search, `escape` clears it (so does `escape` later, in NORMAL mode).

Searches use smart case: an all-lowercase search ignores case, one with a capital letter doesn't.

## Sorting

`ctrl+s` sorts the highlighted item and its siblings. Pick a way with `left`/`right`, then `enter` (or `escape` to cancel):

- todos: `reverse`, `description`, `due`, `effort`, `recurrence`, `urgency`, `pending` (pending first, by due date);
- workspaces: `reverse`, `description`.

## Copying and pasting

| Key | Does |
|---|---|
| `y` | copy the description to the system clipboard |
| `Y` | copy the highlighted item, with everything inside it |
| `p` / `P` | paste the copied item below / above the highlighted one |

A copied todo can be pasted in any workspace. `y` uses your terminal's clipboard support (OSC 52), which most terminals have.

## Using dooit from elsewhere

dooit notices when another program (another dooit, or a script) changes its database, and reloads within a second. That includes the file being replaced, as sync tools do.
