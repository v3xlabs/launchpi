use std::sync::{atomic::AtomicBool, Arc};

use crate::{
    assets::AssetStore,
    config::{
        changes::{ConfigurationChanges, Entry, Snapshot},
        devices::PersistedDevice,
        plugins::PluginDirectory,
        store::Persistence,
        ExportFormat,
    },
    identifiers::SurfaceId,
    plugins::engine::PluginEngine,
    surfaces::{
        managed::{ManagedSurface, SurfaceStatus},
        problems::ConfigProblem,
        registry::SurfaceRegistry,
    },
};
use tracing::warn;

#[derive(Clone)]
pub struct AppState {
    pub surfaces: Arc<SurfaceRegistry>,
    pub plugins: Arc<PluginEngine>,
    pub assets: Arc<AssetStore>,
    persistence: Arc<Persistence>,
    /// The configuration as it stood once loading finished, which is what a declarative setup
    /// already describes. Everything since is what the user would have to carry over by hand.
    baseline: Arc<Snapshot>,
}

impl AppState {
    pub async fn load() -> anyhow::Result<Self> {
        let (persistence, devices, panels) = Persistence::open().await?;
        let persistence = Arc::new(persistence);
        let surfaces = Arc::new(SurfaceRegistry::from_loaded(
            devices,
            panels,
            crate::config::is_read_only(),
        ));
        let ids = crate::config::state_directory()?.join("ids");
        surfaces.panel_id_mint().keep_in(ids.join("panel"))?;
        surfaces.surface_id_mint().keep_in(ids.join("surface"))?;
        let config_directory = crate::config::config_directory()?;
        let directory = PluginDirectory::open(&config_directory)?;
        // The engine repaints when bytes land, so the store needs a way to say so.
        let (assets_ready, assets_ready_receiver) = tokio::sync::mpsc::channel::<String>(8);
        let assets = Arc::new(AssetStore::open(
            crate::config::cache_directory()?.join("assets"),
            reqwest::Client::new(),
            assets_ready,
        )?);
        let assets_for_engine = assets.clone();
        let input = surfaces
            .take_input_receiver()
            .expect("the input receiver has not been taken yet");
        let plugins = PluginEngine::start(
            surfaces.clone(),
            surfaces.variables(),
            directory,
            persistence.clone(),
            config_directory.join("values.toml"),
            assets_for_engine,
            assets_ready_receiver,
            input,
        )
        .await;
        let baseline = Arc::new(Snapshot::new(&Self::entries(&surfaces, &plugins))?);
        Ok(Self {
            surfaces,
            plugins,
            assets,
            persistence,
            baseline,
        })
    }

    /// Child devices are discovered behind a dock on every connect, so they are never persisted.
    fn root_devices(surfaces: &SurfaceRegistry) -> Vec<ManagedSurface> {
        surfaces
            .managed_surfaces()
            .into_iter()
            .filter(|device| device.parent_surface_id.is_none())
            .collect()
    }

    fn entries(surfaces: &SurfaceRegistry, plugins: &PluginEngine) -> Vec<Entry> {
        let devices = Self::root_devices(surfaces)
            .into_iter()
            .map(|device| Entry::Device(PersistedDevice::from(device)));
        let panels = surfaces.panels().into_iter().map(Entry::Panel);
        let instances = plugins
            .instance_documents()
            .into_iter()
            .map(|(identity, document)| Entry::Plugin(identity, document));
        let values = plugins.user_values().into_iter().map(Entry::Value);
        devices
            .chain(panels)
            .chain(instances)
            .chain(values)
            .collect()
    }

    fn configuration_entries(&self) -> Vec<Entry> {
        Self::entries(&self.surfaces, &self.plugins)
    }

    pub fn configuration_changes(&self) -> anyhow::Result<ConfigurationChanges> {
        ConfigurationChanges::new(&self.baseline, &self.configuration_entries())
    }

    pub fn configuration_change_count(&self) -> anyhow::Result<usize> {
        Ok(Snapshot::new(&self.configuration_entries())?
            .changes_since(&self.baseline)
            .len())
    }

    pub fn problems(&self) -> Vec<ConfigProblem> {
        let mut problems = self.surfaces.problems();
        problems.extend(self.plugins.reference_problems());
        problems
    }

    pub fn persist_configuration(&self) -> anyhow::Result<()> {
        self.persistence
            .save_configuration(
                Self::root_devices(&self.surfaces),
                self.surfaces.panels(),
                self.surfaces.write_blocks(),
            )
            .inspect_err(|error| warn!(%error, "configuration was not fully written"))
    }

    pub fn export_panel_configuration(
        &self,
        panel_id: &str,
        format: ExportFormat,
    ) -> anyhow::Result<Option<String>> {
        let Some(panel) = self.surfaces.panel(panel_id) else {
            return Ok(None);
        };
        match format {
            ExportFormat::Toml => self.persistence.render_panel(panel),
            ExportFormat::Nix => Entry::Panel(panel).nix(),
        }
        .map(Some)
    }

    pub fn export_device_configuration(
        &self,
        surface_id: &str,
        format: ExportFormat,
    ) -> anyhow::Result<Option<String>> {
        let Some(device) = self.surfaces.managed(&SurfaceId(surface_id.to_string())) else {
            return Ok(None);
        };
        match format {
            ExportFormat::Toml => self.persistence.render_device(device),
            ExportFormat::Nix => Entry::Device(PersistedDevice::from(device)).nix(),
        }
        .map(Some)
    }

    pub fn export_configuration(&self) -> anyhow::Result<String> {
        let configuration = self
            .persistence
            .render_configuration(Self::root_devices(&self.surfaces), self.surfaces.panels())?;
        let values = self
            .plugins
            .export_user_values()
            .map_err(anyhow::Error::msg)?;
        Ok(format!("{configuration}\n# values.toml\n{values}"))
    }

    pub fn update_session_status(
        &self,
        surface_id: &SurfaceId,
        is_active: &AtomicBool,
        status: SurfaceStatus,
        last_error: Option<String>,
    ) -> bool {
        let is_published = self.surfaces.update_session_status(
            surface_id,
            is_active,
            status.clone(),
            last_error.clone(),
        );
        if is_published {
            let persistence = self.persistence.clone();
            let surface_id = surface_id.0.clone();
            tokio::spawn(async move {
                let _ = persistence
                    .record_status(surface_id, status, last_error)
                    .await;
            });
        }
        is_published
    }
}

#[cfg(test)]
impl AppState {
    pub async fn scratch(surfaces: Arc<SurfaceRegistry>, home: &std::path::Path) -> Self {
        let persistence = Arc::new(Persistence::scratch(home).await);
        let (assets_ready, assets_ready_receiver) = tokio::sync::mpsc::channel::<String>(8);
        let assets = Arc::new(
            AssetStore::open(home.join("assets"), reqwest::Client::new(), assets_ready)
                .expect("a scratch asset store"),
        );
        let plugins = PluginEngine::start(
            surfaces.clone(),
            surfaces.variables(),
            PluginDirectory::open(home).expect("a plugin directory"),
            persistence.clone(),
            home.join("values.toml"),
            assets.clone(),
            assets_ready_receiver,
            surfaces.take_input_receiver().expect("the input receiver"),
        )
        .await;
        let baseline = Arc::new(
            Snapshot::new(&Self::entries(&surfaces, &plugins)).expect("a configuration snapshot"),
        );
        Self {
            surfaces,
            plugins,
            assets,
            persistence,
            baseline,
        }
    }
}
