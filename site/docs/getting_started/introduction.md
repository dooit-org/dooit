# Welcome to dooit's documentation

dooit is a todo manager for the terminal: workspaces on the left, their todos on the right, Vim-like keys, and a look you can make your own.

These docs are for **dooit v4**, a rewrite of dooit in Rust. It looks and works like dooit v3, starts faster, and uses the same database, so your todos carry over.

## What's in v4

- **Workspaces and todos**, nested as deep as you like, with due dates, recurrence, urgency, effort and `@tags`.
- **A settings file, [`config.toml`](../configuration/toml.md):** themes, keys, columns, the dashboard, the bar and more. Run `dooit config init` for a commented one to start from.
- **Lua for the rest, [`config.lua`](../configuration/lua.md):** react to events, run code on a timer, write your own bar widgets, column formatters, dashboards and key actions. It's optional.
- **dooit-extras, built in:** its themes, bar widgets, formatters and scripts are part of dooit now, as settings.
- **Shell commands** from keys and in the bar, with the highlighted todo passed in environment variables.
- **Mistakes never stop dooit:** a bad setting keeps its default, and dooit tells you what's wrong and where.

Coming from v3 and its `config.py`? See [Migrating to v4](../extra/migrating_to_v4.md).

## Files

| File | |
|---|---|
| `config.toml` | settings; `dooit config init` writes a commented one |
| `config.lua` | optional Lua code, next to `config.toml` |
| `dooit.db` | your workspaces and todos (SQLite), in your data folder |

:::tip :bulb: TIP
Run `dooit config-loc` to see where the config files go.
:::

## Command line

```sh
dooit                   # start dooit
dooit config init       # write a commented config.toml (never overwrites one)
dooit config-loc        # print where config.toml and config.lua go
dooit -c ~/other.toml   # use another config.toml (or another config.lua: -c ~/other.lua)
dooit --db ~/work.db    # use another database
dooit -v                # print the version
```
