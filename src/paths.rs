//! Where dooit keeps its files
//!
//! These match the Python version (`platformdirs` with app name "dooit"), so both
//! versions share the same database and config folder.

use std::path::PathBuf;

const APP: &str = "dooit";

/// Folder holding `dooit.db`
pub fn data_dir() -> PathBuf {
    app_dir(dirs::data_local_dir())
}

/// Folder holding `config.toml` and `config.lua`
pub fn config_dir() -> PathBuf {
    if cfg!(windows) {
        // platformdirs uses the local (not roaming) app data folder on Windows
        app_dir(dirs::data_local_dir())
    } else {
        app_dir(dirs::config_dir())
    }
}

pub fn database_file() -> PathBuf {
    data_dir().join("dooit.db")
}

fn app_dir(base: Option<PathBuf>) -> PathBuf {
    let base = base.unwrap_or_else(|| PathBuf::from("."));

    // platformdirs on Windows nests the app folder under an "author" folder,
    // which defaults to the app name
    if cfg!(windows) {
        base.join(APP).join(APP)
    } else {
        base.join(APP)
    }
}
