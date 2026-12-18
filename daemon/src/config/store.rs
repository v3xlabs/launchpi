use std::{path::PathBuf, sync::Mutex};

use anyhow::Result;

use crate::{
    config::{config_directory, entries::Loaded, runtime::RuntimeStatusStore, state_directory},
    panels::Panel,
    surfaces::{
        managed::{ManagedSurface, SurfaceStatus},
        problems::WriteBlocks,
    },
};

pub struct Persistence {
    devices_path: PathBuf,
    panels_path: PathBuf,
    runtime: RuntimeStatusStore,
    write_lock: Mutex<()>,
}

impl Persistence {
    pub async fn open() -> Result<(Self, Loaded<ManagedSurface>, Loaded<Panel>)> {
        Self::open_in(config_directory()?, state_directory()?).await
    }

    pub async fn open_in(
        config_directory: PathBuf,
        state_directory: PathBuf,
    ) -> Result<(Self, Loaded<ManagedSurface>, Loaded<Panel>)> {
        crate::config::create_directory(&config_directory)?;
        crate::config::create_directory(&state_directory)?;

        let devices_path = config_directory.join("devices.toml");
        let panels_path = config_directory.join("panels.toml");
        let mut devices = crate::config::devices::load(&devices_path)?;
        let panels = crate::config::panels::load(&panels_path)?;
        let runtime = RuntimeStatusStore::open(&state_directory.join("runtime.sqlite3")).await?;
        runtime
            .apply(devices.entries.iter_mut().map(|entry| &mut entry.value))
            .await?;

        Ok((
            Self {
                devices_path,
                panels_path,
                runtime,
                write_lock: Mutex::new(()),
            },
            devices,
            panels,
        ))
    }

    pub fn save_configuration(
        &self,
        devices: Vec<ManagedSurface>,
        panels: Vec<Panel>,
        blocks: &WriteBlocks,
    ) -> Result<()> {
        blocks.check()?;
        let _write_lock = self.write_lock.lock().unwrap();
        crate::config::devices::save(&self.devices_path, devices)?;
        crate::config::panels::save(&self.panels_path, panels)?;
        Ok(())
    }

    pub fn render_panel(&self, panel: Panel) -> Result<String> {
        crate::config::panels::render(vec![panel])
    }

    pub fn render_device(&self, device: ManagedSurface) -> Result<String> {
        crate::config::devices::render(vec![device])
    }

    /// Every configuration file as one document, separated by the path each section belongs in.
    /// The sections are the same schema the daemon loads, so they can be split back apart verbatim.
    pub fn render_configuration(
        &self,
        devices: Vec<ManagedSurface>,
        panels: Vec<Panel>,
    ) -> Result<String> {
        let devices = crate::config::devices::render(devices)?;
        let panels = crate::config::panels::render(panels)?;
        Ok(format!(
            "# devices.toml\n{devices}\n# panels.toml\n{panels}"
        ))
    }

    pub async fn record_status(
        &self,
        surface_id: String,
        status: SurfaceStatus,
        last_error: Option<String>,
    ) -> Result<()> {
        self.runtime.record(surface_id, status, last_error).await
    }
}

#[cfg(test)]
impl Persistence {
    pub async fn scratch(directory: &std::path::Path) -> Self {
        std::fs::create_dir_all(directory).expect("a scratch directory");
        Self {
            devices_path: directory.join("devices.toml"),
            panels_path: directory.join("panels.toml"),
            runtime: RuntimeStatusStore::open(&directory.join("runtime.sqlite3"))
                .await
                .expect("a runtime store"),
            write_lock: Mutex::new(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::{
        config::{devices, panels},
        surfaces::{
            fixtures::default_panel,
            problems::{ConfigProblemKind, WriteRefused},
            registry::SurfaceRegistry,
        },
    };

    #[tokio::test]
    async fn a_panel_with_a_repeated_id_stays_in_the_file_through_a_save_and_is_reported() {
        let directory = std::env::temp_dir().join(format!("launchpi-store-{}", std::process::id()));
        fs::create_dir_all(&directory).expect("a scratch directory");
        let (devices_path, panels_path) = (
            directory.join("devices.toml"),
            directory.join("panels.toml"),
        );
        let mut later = default_panel();
        later.name = "Later".to_string();
        let original = panels::render(vec![default_panel(), later]).expect("panels render");
        fs::write(&panels_path, &original).expect("a panels file");
        let persistence = Persistence {
            devices_path: devices_path.clone(),
            panels_path: panels_path.clone(),
            runtime: RuntimeStatusStore::open(&directory.join("runtime.sqlite3"))
                .await
                .expect("a runtime store"),
            write_lock: Mutex::new(()),
        };
        let registry = SurfaceRegistry::from_loaded(
            devices::load(&devices_path).expect("devices load"),
            panels::load(&panels_path).expect("panels load"),
            false,
        );

        let result = persistence.save_configuration(
            registry.managed_surfaces(),
            registry.panels(),
            registry.write_blocks(),
        );

        let after = fs::read_to_string(&panels_path).expect("the panels file");
        fs::remove_dir_all(&directory).expect("clean up the scratch directory");
        assert_eq!(after, original, "the later row is still in the file");
        let refusal = result.expect_err("a blocked write is reported");
        assert!(refusal.downcast_ref::<WriteRefused>().is_some());
        assert!(refusal.to_string().contains("panels.toml is not written"));
        let problems = registry.problems();
        assert_eq!(problems[0].kind, ConfigProblemKind::DuplicatePanelId);
        assert_eq!(problems[1].kind, ConfigProblemKind::SavesRefused);
    }
}
