# Moving from dooit v2

dooit v4 can't read dooit v2's data (`todo.yaml`), and won't start while that file is in dooit's data folder.

To move from v2:

1. Install dooit v3 (`pip install dooit==3.3.4`) and run `dooit migrate` once. It moves your todos into the database that v3 and v4 share.
2. Install v4 (see [Installation](../getting_started/installation.md)).
3. Write your config as `config.toml` (`dooit config init` gives you a commented one). [Migrating to v4](./migrating_to_v4.md) shows how v3's settings look in v4; v2's settings map onto the same sections: colors are [themes](../configuration/toml.md#themes), the dashboard is [`[dashboard]`](../configuration/toml.md#dashboard), and the bar is [`[[bar]]`](../configuration/toml.md#bar).
