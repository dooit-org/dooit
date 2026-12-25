//! Command line

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use crate::app::App;
use crate::config;
use crate::lua::{self, LuaSource};
use crate::paths;
use crate::runtime;
use crate::store::Store;

#[derive(Parser, Debug)]
#[command(
    name = "dooit",
    about = "A very customizable todo manager for the terminal"
)]
#[command(disable_version_flag = true)]
pub struct Cli {
    /// Use this config file instead of the one in the config folder
    #[arg(short, long, value_name = "PATH")]
    pub config: Option<PathBuf>,

    /// Use this database file instead of the default one
    #[arg(long, value_name = "PATH")]
    pub db: Option<PathBuf>,

    /// Print the version
    #[arg(short = 'v', long)]
    pub version: bool,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Print where dooit looks for its config files
    ConfigLoc,
    /// Manage the config file
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
}

#[derive(Subcommand, Debug)]
pub enum ConfigCommand {
    /// Write a commented config.toml to start from (never overwrites one)
    Init,
}

pub fn main() -> ExitCode {
    let cli = Cli::parse();

    if cli.version {
        println!("dooit - {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }

    match cli.command {
        Some(Command::ConfigLoc) => {
            let dir = paths::config_dir();
            println!("{}", dir.join("config.toml").display());
            println!("{}", dir.join("config.lua").display());
            ExitCode::SUCCESS
        }
        Some(Command::Config {
            command: ConfigCommand::Init,
        }) => match config::init(&paths::config_dir()) {
            Ok(path) => {
                println!("Created {}", path.display());
                ExitCode::SUCCESS
            }
            Err(message) => {
                eprintln!("Error: {message}");
                ExitCode::FAILURE
            }
        },
        None => launch(cli),
    }
}

fn launch(cli: Cli) -> ExitCode {
    let cli_config = cli.config.map(expand_home);
    if let Some(path) = &cli_config
        && !path.is_file()
    {
        eprintln!("Config file {} not found.", path.display());
        return ExitCode::FAILURE;
    }

    if let Some(message) = v2_data_message(&paths::data_dir()) {
        eprintln!("{message}");
        return ExitCode::FAILURE;
    }

    let db = cli.db.map(expand_home).unwrap_or_else(paths::database_file);
    let store = match Store::open(&db) {
        Ok(store) => store,
        Err(err) => {
            eprintln!("Couldn't open the database {}: {err}", db.display());
            return ExitCode::FAILURE;
        }
    };

    let config_dir = paths::config_dir();
    let files = config::files(&config_dir, cli_config.as_deref());
    let (config, mut problems) = config::load(&files.toml);
    let (source, mut lua_problems) = match LuaSource::read(&files.lua) {
        Ok(source) => (source, Vec::new()),
        Err(message) => (None, vec![message]),
    };
    let mut app = App::new(store);
    lua_problems.extend(config::apply_with_lua(
        &mut app,
        &config,
        &mut problems,
        source.as_ref(),
    ));
    let python: Vec<String> = lua::config_py_problem(&config_dir, &files.lua)
        .into_iter()
        .collect();
    let lua_name = files.lua.file_name().map_or_else(
        || "config.lua".to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    // shown over the panes until a key is pressed
    app.notice = lua::startup_notice(&[
        (
            problems.file_name.as_str(),
            problems.notice().map_or_else(Vec::new, |n| n.messages),
        ),
        (lua_name.as_str(), lua_problems),
        ("config.py", python),
    ]);
    app.start();
    match runtime::run(&mut app) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

/// What to say when dooit v2's `todo.yaml` is still in the data folder
/// (decision H)
///
/// Like Python, dooit doesn't start then: v2 data has to go through dooit
/// v3's `dooit migrate` first, which also moves `todo.yaml` out of the way.
pub fn v2_data_message(data_dir: &Path) -> Option<String> {
    let old = data_dir.join("todo.yaml");
    old.exists().then(|| {
        format!(
            "[-] Found todos from dooit v2 in {}.\n    \
             Migrate them with dooit v3 first: install dooit 3.x and run `dooit migrate`, \
             then start this version again.",
            old.display()
        )
    })
}

/// Expands a leading `~` like the Python version does
pub fn expand_home(path: PathBuf) -> PathBuf {
    match path.strip_prefix("~") {
        Ok(rest) => dirs::home_dir().map(|h| h.join(rest)).unwrap_or(path),
        Err(_) => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v2_data_stops_dooit_with_a_way_forward() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(v2_data_message(dir.path()), None);

        std::fs::write(dir.path().join("todo.yaml"), "").unwrap();
        let message = v2_data_message(dir.path()).unwrap();
        assert!(message.contains("todo.yaml"), "{message}");
        assert!(message.contains("dooit migrate"), "{message}");
        assert!(message.contains("v3"), "{message}");
    }
}
