//! Command line

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use crate::app::App;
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
        None => launch(cli),
    }
}

fn launch(cli: Cli) -> ExitCode {
    let db = cli.db.map(expand_home).unwrap_or_else(paths::database_file);
    let store = match Store::open(&db) {
        Ok(store) => store,
        Err(err) => {
            eprintln!("Couldn't open the database {}: {err}", db.display());
            return ExitCode::FAILURE;
        }
    };

    let mut app = App::new(store);
    match runtime::run(&mut app) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

/// Expands a leading `~` like the Python version does
pub fn expand_home(path: PathBuf) -> PathBuf {
    match path.strip_prefix("~") {
        Ok(rest) => dirs::home_dir().map(|h| h.join(rest)).unwrap_or(path),
        Err(_) => path,
    }
}
