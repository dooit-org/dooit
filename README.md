![DOOIT](imgs/banner.png)

# Dooit ✔️
*A todo manager that you didn't ask for, but needed !*

[![Wiki](https://img.shields.io/badge/Wiki-Dooit-white?style=flat-square)](https://dooit-org.github.io/dooit/)
[![GitHub issues](https://img.shields.io/github/issues/dooit-org/dooit?color=red&style=flat-square)](https://github.com/dooit-org/dooit/issues)
[![GitHub stars](https://img.shields.io/github/stars/dooit-org/dooit?color=green&style=flat-square)](https://github.com/dooit-org/dooit/stargazers)
[![Support Server](https://img.shields.io/discord/989186205025464390.svg?label=Discord&logo=Discord&colorB=7289da&style=flat-square)](https://discord.gg/WA2ER9MBWa)

-----------------------------

> [!NOTE]
> This is dooit v4, a rewrite in Rust. It uses the same database as v3, so your todos carry over, but it reads `config.toml` and `config.lua` instead of `config.py`. See [Migrating to v4](https://dooit-org.github.io/dooit/extra/migrating_to_v4).

# Features 🌟

- An interactive & beautiful UI, with seven built-in themes and your own
- Fully customizable: your bar, your colors and how everything is displayed, in one `config.toml`
- Extensible: an optional `config.lua` reacts to events and adds your own widgets, formatters and actions
- Everything [dooit-extras](https://github.com/dooit-org/dooit-extras) did, built in
- Vim like keybindings
- Topicwise separated Todo Lists (With branching)
- A single fast binary for Linux, macOS and Windows

**Note: See [CHANGELOG.md](CHANGELOG.md) to get more details on changes and feature additions!**

# Installation 📦

With [Rust](https://www.rust-lang.org/tools/install) 1.85 or newer:

```sh
cargo install dooit
```

Or from source:

```sh
git clone https://github.com/dooit-org/dooit
cd dooit
cargo install --path .
```

More ways to install are in [the docs](https://dooit-org.github.io/dooit/getting_started/installation).

# Usage and configuration :gear:

After launching the app, you can press the `?` key to see the keybindings!

```sh
dooit config init   # writes a commented config.toml to start from
dooit config-loc    # shows where config.toml and config.lua live
```

- [config.toml](https://dooit-org.github.io/dooit/configuration/toml): every setting
- [config.lua](https://dooit-org.github.io/dooit/configuration/lua): events, timers, your own widgets, formatters and actions

A mistake in your config never stops dooit: the setting keeps its default and dooit tells you what's wrong.

# Screenshots 🖼️

Some screenshots of the app with different configurations <3 (dooit-extras' example configs; the [migration guide](https://dooit-org.github.io/dooit/extra/migrating_to_v4#dooit-extras-example-configs) has each one as a `config.toml`)

<details>
  <summary>An icy configuration based on NordTheme ❄️ </summary>
  
![Preview 1](./imgs/config1.png)

</details>

<details>
  <summary>A colorful configuration based on Catpuccin 🐱 </summary>
  
![Preview 2](./imgs/config2.png)

</details>

<details>  
  <summary>A calm configuration based on Everforest 🌲 </summary>
  
![Preview 3](./imgs/config3.png)

</details>


# Contribution 🤝
- Want to contribute? Feel free to open a PR! 😸
- Got some ideas for improvements? I'm all ears! 👂

----------------------------

#### Other TUI projects 🤓 :
If you liked dooit then you might wanna try out some of my other TUI projects as well
- [smassh](https://github.com/kraanzu/smassh) - A typing-test app for terminal
