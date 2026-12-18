pub mod changes;
pub mod devices;
pub mod entries;
pub mod nix;
pub mod panels;
pub mod plugins;
pub mod runtime;
pub mod secret;
pub mod store;
pub mod values;

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    #[default]
    Toml,
    Nix,
}

pub fn is_read_only() -> bool {
    env::var("LAUNCHPI_CONFIG_READ_ONLY")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(false)
}

pub fn device_discovery_enabled() -> bool {
    env::var("LAUNCHPI_DISCOVERY")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(true)
}

pub fn config_directory() -> Result<PathBuf> {
    if let Some(path) = env::var_os("LAUNCHPI_CONFIG_DIR") {
        return Ok(PathBuf::from(path));
    }
    if let Some(path) = env::var_os("XDG_CONFIG_HOME") {
        return Ok(PathBuf::from(path).join("launchpi"));
    }
    let home = env::var_os("HOME").context("HOME is not set")?;
    Ok(PathBuf::from(home).join(".config/launchpi"))
}

pub fn cache_directory() -> Result<PathBuf> {
    if let Some(path) = env::var_os("LAUNCHPI_CACHE_DIR") {
        return Ok(PathBuf::from(path));
    }
    if let Some(path) = env::var_os("XDG_CACHE_HOME") {
        return Ok(PathBuf::from(path).join("launchpi"));
    }
    let home = env::var_os("HOME").context("HOME is not set")?;
    Ok(PathBuf::from(home).join(".cache/launchpi"))
}

pub fn state_directory() -> Result<PathBuf> {
    if let Some(path) = env::var_os("LAUNCHPI_STATE_DIR") {
        return Ok(PathBuf::from(path));
    }
    if let Some(path) = env::var_os("XDG_STATE_HOME") {
        return Ok(PathBuf::from(path).join("launchpi"));
    }
    let home = env::var_os("HOME").context("HOME is not set")?;
    Ok(PathBuf::from(home).join(".local/state/launchpi"))
}

#[derive(Debug, thiserror::Error)]
pub enum DirectoryError {
    #[error("{}: {error}", path.display())]
    Create { path: PathBuf, error: io::Error },
    #[error("{}: {error}", path.display())]
    Sync { path: PathBuf, error: io::Error },
}

pub fn create_directory(path: &Path) -> std::result::Result<(), DirectoryError> {
    let path = std::path::absolute(path).map_err(|error| DirectoryError::Create {
        path: path.to_path_buf(),
        error,
    })?;
    let mut missing = Vec::new();
    let mut ancestor = Some(path.as_path());
    while let Some(directory) = ancestor.filter(|directory| !directory.exists()) {
        missing.push(directory);
        ancestor = directory.parent();
    }
    for directory in missing.into_iter().rev() {
        match fs::create_dir(directory) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(DirectoryError::Create {
                    path: directory.to_path_buf(),
                    error,
                })
            }
        }
        if let Some(parent) = directory.parent() {
            fs::File::open(parent)
                .and_then(|parent| parent.sync_all())
                .map_err(|error| DirectoryError::Sync {
                    path: parent.to_path_buf(),
                    error,
                })?;
        }
    }
    Ok(())
}

pub fn write_toml<T: Serialize>(path: &Path, document: &T) -> Result<()> {
    if is_read_only() {
        return Ok(());
    }
    let temporary_path = path.with_extension("toml.tmp");
    fs::write(&temporary_path, toml::to_string_pretty(document)?)?;
    fs::rename(temporary_path, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_relative_directory_two_levels_deep_is_created() {
        let root = PathBuf::from(format!("launchpi-relative-{}", std::process::id()));

        let created = create_directory(&root.join("state").join("ids"));

        let exists = root.join("state").join("ids").is_dir();
        fs::remove_dir_all(&root).expect("clean up");
        created.expect("a relative directory");
        assert!(exists);
    }
}
