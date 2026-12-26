# dooit-extras

[dooit-extras](https://dooit-org.github.io/dooit-extras/) was a companion package for dooit v3 with themes, bar widgets, formatters and scripts for `config.py`.

**In dooit v4 it's built in**, so you don't need to install it:

- its themes are built-in themes (`theme = "dooit-everforest"`);
- its bar widgets are [bar widget types](../configuration/toml.md#bar) (`type = "ticker"`);
- its formatters are [column settings](../configuration/toml.md#todo-columns) (`[todo.due] casual = true`);
- its scripts are settings and actions (`[appearance] unfocused_opacity`, `toggle_workspaces`);
- its `Custom` widget is a [Lua widget](../configuration/lua.md#bar-widgets).

The [migration guide](./migrating_to_v4.md) shows each one next to its v4 version, and dooit-extras' three example configs written as `config.toml`.
