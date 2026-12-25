# Installing dooit

dooit v4 is a single program with no dependencies. It runs on Linux, macOS and Windows.

## With Cargo

With [Rust](https://www.rust-lang.org/tools/install) 1.85 or newer:

```bash
cargo install dooit
```

## From source

```bash
git clone https://github.com/dooit-org/dooit
cd dooit
cargo install --path .
```

## Other packages

Packages for v4 (Arch Linux, Nix, conda and others) are coming. Until then, the existing packages install dooit v3, the Python version:

```bash
pip install dooit dooit-extras   # PyPI
yay -S dooit dooit-extras        # Arch Linux (AUR)
conda install dooit dooit-extras # conda
```

The Nix flake in this repository still builds v3 (3.3.3); Nix packaging for v4 is coming.

v3 and v4 use the same database, so you can switch between them. Their config files differ: v3 reads `config.py`, v4 reads `config.toml` and `config.lua` (see [Migrating to v4](../extra/migrating_to_v4.md)).

## A Nerd Font

The default look needs no special font. Some icons in the docs' examples (and dooit-extras' configs) are [Nerd Font](https://www.nerdfonts.com/) glyphs, as are the default icons of the `status_icons`, `platform` and `powerline` bar widgets.
