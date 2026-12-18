use std::{fs, path::Path};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::{
    config::{entries::Loaded, write_toml},
    drivers::DeviceModel,
    identifiers::{PanelId, SurfaceId},
    surfaces::{
        layout::{SurfaceCapabilities, SurfaceLayout},
        managed::{Connection, ConnectionKind, Identity, ManagedSurface, SurfaceStatus},
        problems::ConfigProblemKind,
    },
};

const NETWORK_DEVICES_VERSION: u8 = 2;
const USB_DEVICES_VERSION: u8 = 3;

#[derive(Deserialize)]
struct DevicesDocument {
    version: u8,
    devices: Vec<ConfiguredDevice>,
}

#[derive(Deserialize)]
struct ConfiguredDevice {
    surface_id: SurfaceId,
    name: String,
    #[serde(default)]
    connection_kind: ConnectionKind,
    host: Option<String>,
    port: Option<u16>,
    serial_number: Option<String>,
    model: String,
    #[serde(default)]
    layout: Option<SurfaceLayout>,
    #[serde(default)]
    capabilities: Option<SurfaceCapabilities>,
    active_panel_id: Option<PanelId>,
    #[serde(default = "crate::surfaces::managed::default_brightness")]
    brightness: u8,
    is_enabled: bool,
}

#[derive(Eq, Hash, PartialEq)]
enum DeviceKey {
    Id(SurfaceId),
    Identity(Identity),
}

impl ConfiguredDevice {
    fn keys(&self) -> Vec<DeviceKey> {
        let identity = match self.connection_kind {
            ConnectionKind::Network => self
                .host
                .clone()
                .zip(self.port)
                .map(|(host, port)| Identity::Network { host, port }),
            ConnectionKind::Usb => self
                .serial_number
                .clone()
                .filter(|serial_number| !serial_number.is_empty())
                .map(|serial_number| Identity::Usb { serial_number }),
        };
        std::iter::once(DeviceKey::Id(self.surface_id.clone()))
            .chain(identity.map(DeviceKey::Identity))
            .collect()
    }
}
impl TryFrom<ConfiguredDevice> for ManagedSurface {
    type Error = anyhow::Error;

    fn try_from(device: ConfiguredDevice) -> Result<Self> {
        let connection = match (device.connection_kind, device.host, device.port) {
            (ConnectionKind::Network, Some(host), Some(port)) => Connection::Network { host, port },
            (ConnectionKind::Network, _, _) => anyhow::bail!(
                "network device {} needs both a host and a port",
                device.surface_id.0
            ),
            (ConnectionKind::Usb, None, None) => Connection::Usb,
            (ConnectionKind::Usb, _, _) => anyhow::bail!(
                "USB device {} must not have a host or a port, it is found by its serial number",
                device.surface_id.0
            ),
        };
        if connection == Connection::Usb
            && device
                .serial_number
                .as_deref()
                .is_none_or(|serial_number| serial_number.is_empty())
        {
            anyhow::bail!(
                "USB device {} needs a serial_number, which is how it is told apart",
                device.surface_id.0
            );
        }
        // Nothing dials a USB deck: it is there once its hardware is found, so until then it is
        // not, whatever it was doing when the daemon last ran.
        let status = match (&connection, device.is_enabled) {
            (Connection::Network { .. }, _) => SurfaceStatus::Connecting,
            (Connection::Usb, true) => SurfaceStatus::Unavailable,
            (Connection::Usb, false) => SurfaceStatus::Disabled,
        };
        let model = DeviceModel::by_name(&device.model);
        Ok(Self {
            surface_id: device.surface_id,
            name: device.name,
            connection,
            serial_number: device.serial_number,
            layout: device
                .layout
                .or_else(|| model.map(DeviceModel::layout))
                .unwrap_or(SurfaceLayout::Freeform),
            capabilities: device
                .capabilities
                .or_else(|| model.map(DeviceModel::capabilities))
                .unwrap_or_default(),
            model: device.model,
            requested_panel_id: device.active_panel_id.clone(),
            active_panel_id: device.active_panel_id,
            brightness: device.brightness,
            is_display_off: false,
            open_subpanels: Vec::new(),
            is_enabled: device.is_enabled,
            parent_surface_id: None,
            status,
            last_error: None,
        })
    }
}

#[derive(Serialize)]
struct PersistedDevicesDocument {
    version: u8,
    devices: Vec<PersistedDevice>,
}

#[derive(Serialize)]
pub struct PersistedDevice {
    pub surface_id: SurfaceId,
    pub name: String,
    connection_kind: Option<ConnectionKind>,
    host: Option<String>,
    port: Option<u16>,
    serial_number: Option<String>,
    model: String,
    layout: SurfaceLayout,
    capabilities: SurfaceCapabilities,
    active_panel_id: Option<PanelId>,
    brightness: u8,
    is_enabled: bool,
}

impl From<ManagedSurface> for PersistedDevice {
    fn from(device: ManagedSurface) -> Self {
        let (connection_kind, host, port) = match device.connection {
            Connection::Network { host, port } => (None, Some(host), Some(port)),
            Connection::Usb => (Some(ConnectionKind::Usb), None, None),
        };
        Self {
            surface_id: device.surface_id,
            name: device.name,
            connection_kind,
            host,
            port,
            serial_number: device.serial_number,
            model: device.model,
            layout: device.layout,
            capabilities: device.capabilities,
            active_panel_id: device.requested_panel_id,
            brightness: device.brightness,
            is_enabled: device.is_enabled,
        }
    }
}

impl PersistedDevice {
    /// The shape of one `services.launchpi.settings.devices` entry. A known model derives its
    /// layout and capabilities on load, so the entry leaves them out.
    pub fn nix_settings(&self) -> Result<toml::Table> {
        let mut table = toml::Table::try_from(self)?;
        if let Some(is_enabled) = table.remove("is_enabled") {
            table.insert("enable".to_string(), is_enabled);
        }
        if DeviceModel::by_name(&self.model).is_some() {
            table.remove("layout");
            table.remove("capabilities");
        }
        Ok(table)
    }
}

#[derive(Deserialize)]
struct LegacySurfacesDocument {
    surfaces: Vec<ConfiguredDevice>,
}

pub fn load(path: &Path) -> Result<Loaded<ManagedSurface>> {
    if !path.exists() {
        return load_legacy_surfaces(&path.with_file_name("surfaces.toml"));
    }
    let contents =
        fs::read_to_string(path).with_context(|| format!("unable to read {}", path.display()))?;
    parse(&contents, path).with_context(|| format!("unable to parse {}", path.display()))
}

/// Reads a `devices.toml` document of any version this build understands.
pub fn parse(contents: &str, file: &Path) -> Result<Loaded<ManagedSurface>> {
    let config: DevicesDocument = toml::from_str(contents)?;
    if !matches!(config.version, 1..=USB_DEVICES_VERSION) {
        anyhow::bail!(
            "unsupported device configuration version {}",
            config.version
        );
    }
    Ok(read(config.devices, file))
}

fn read(rows: Vec<ConfiguredDevice>, file: &Path) -> Loaded<ManagedSurface> {
    Loaded::keep_first(
        rows,
        file,
        ConfiguredDevice::keys,
        |device| (device.surface_id.0.clone(), device.name.clone()),
        |key| match key {
            DeviceKey::Id(surface_id) => (
                ConfigProblemKind::DuplicateSurfaceId,
                format!("the id {}", surface_id.0),
            ),
            DeviceKey::Identity(identity) => {
                (ConfigProblemKind::DuplicateEndpoint, identity.to_string())
            }
        },
    )
    .keep_valid(
        ConfigProblemKind::InvalidDevice,
        |device| (device.surface_id.0.clone(), device.name.clone()),
        |device| {
            if device.brightness > 100 {
                anyhow::bail!(
                    "brightness is {}, expected 0 through 100",
                    device.brightness
                );
            }
            ManagedSurface::try_from(device)
        },
    )
}

fn load_legacy_surfaces(path: &Path) -> Result<Loaded<ManagedSurface>> {
    if !path.exists() {
        return Ok(Loaded::from_values(Vec::new(), path));
    }

    let contents =
        fs::read_to_string(path).with_context(|| format!("unable to read {}", path.display()))?;
    let config: LegacySurfacesDocument =
        toml::from_str(&contents).with_context(|| format!("unable to parse {}", path.display()))?;

    Ok(read(config.surfaces, path))
}

pub fn save(path: &Path, devices: Vec<ManagedSurface>) -> Result<()> {
    write_toml(path, &document(devices))
}

pub fn render(devices: Vec<ManagedSurface>) -> Result<String> {
    Ok(toml::to_string_pretty(&document(devices))?)
}

fn document(devices: Vec<ManagedSurface>) -> PersistedDevicesDocument {
    let version = if devices
        .iter()
        .any(|device| device.connection == Connection::Usb)
    {
        USB_DEVICES_VERSION
    } else {
        NETWORK_DEVICES_VERSION
    };
    PersistedDevicesDocument {
        version,
        devices: devices.into_iter().map(PersistedDevice::from).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::entries::Cause;

    fn parse(contents: &str) -> Result<Vec<ManagedSurface>> {
        super::parse(contents, Path::new("devices.toml")).map(Loaded::into_values)
    }

    #[test]
    fn saving_keeps_a_reference_that_fails_and_leaves_an_omitted_one_omitted() {
        use crate::surfaces::{fixtures::default_panel, registry::SurfaceRegistry};
        let devices = parse(
            r#"
version = 2

[[devices]]
surface_id = "failing"
name = "Failing"
host = "10.0.0.1"
port = 5343
model = "Stream Deck Studio"
active_panel_id = "missing"
brightness = 70
is_enabled = true

[[devices]]
surface_id = "omitted"
name = "Omitted"
host = "10.0.0.2"
port = 5343
model = "Stream Deck Studio"
brightness = 70
is_enabled = true
"#,
        )
        .expect("a version 2 document loads");
        let registry = SurfaceRegistry::from_configuration(devices, vec![default_panel()]);

        let saved = render(registry.managed_surfaces()).expect("devices should serialise");

        assert!(saved.contains("active_panel_id = \"missing\""), "{saved}");
        assert!(!saved.contains("panel-1"), "{saved}");
    }

    const NETWORK_VERSION_TWO: &str = r#"
version = 2

[[devices]]
surface_id = "studio"
name = "Studio"
host = "10.0.0.195"
port = 5343
model = "Stream Deck Studio"
active_panel_id = "studio-panel-1"
brightness = 70
is_enabled = true
"#;

    const USB_VERSION_THREE: &str = r#"
version = 3

[[devices]]
surface_id = "stream-deck-studio-2"
name = "Stream Deck XL A00NA33330CRSJ"
connection_kind = "usb"
serial_number = "A00NA33330CRSJ"
model = "Stream Deck XL"
active_panel_id = "studio-panel-2"
brightness = 40
is_enabled = false
"#;

    #[test]
    fn a_network_only_save_stays_readable_by_the_previous_daemon() {
        let devices = parse(NETWORK_VERSION_TWO).expect("a version 2 document still loads");
        assert_eq!(
            devices[0].connection,
            Connection::Network {
                host: "10.0.0.195".to_string(),
                port: 5343,
            }
        );
        assert_eq!(devices[0].brightness, 70);

        let saved = render(devices.clone()).expect("the devices render");
        assert!(saved.starts_with("version = 2\n"), "{saved}");
        assert!(!saved.contains("connection_kind"), "{saved}");
        assert_eq!(parse(&saved).expect("the saved document loads"), devices);
    }

    #[test]
    fn a_usb_device_keeps_its_serial_and_panel_and_stores_no_address() {
        let devices = parse(USB_VERSION_THREE).expect("a USB device loads");
        let deck = &devices[0];
        assert_eq!(deck.connection, Connection::Usb);
        assert_eq!(deck.serial_number.as_deref(), Some("A00NA33330CRSJ"));
        assert_eq!(
            deck.active_panel_id.as_ref().map(|id| id.0.as_str()),
            Some("studio-panel-2")
        );
        assert_eq!(deck.status, SurfaceStatus::Disabled);

        let saved = render(devices.clone()).expect("the devices render");
        assert!(saved.starts_with("version = 3\n"), "{saved}");
        assert!(saved.contains("connection_kind = \"usb\""), "{saved}");
        assert!(!saved.contains("host ="), "{saved}");
        assert!(!saved.contains("port ="), "{saved}");
        assert_eq!(parse(&saved).expect("the saved document loads"), devices);

        let nix = PersistedDevice::from(devices[0].clone())
            .nix_settings()
            .expect("a device exports to nix");
        assert_eq!(
            nix.get("connection_kind").and_then(toml::Value::as_str),
            Some("usb")
        );
        assert!(!nix.contains_key("host") && !nix.contains_key("port"));
        assert_eq!(
            nix.get("enable").and_then(toml::Value::as_bool),
            Some(false)
        );
    }

    #[test]
    fn a_launchpad_named_by_its_model_alone_takes_its_own_grid_and_capabilities() {
        let devices = parse("version = 3\n[[devices]]\nsurface_id = \"pad\"\nname = \"Pad\"\nmodel = \"Launchpad Mini Mk3\"\nconnection_kind = \"usb\"\nserial_number = \"Launchpad Mini Mk3\"\nis_enabled = true\n")
            .expect("a Launchpad loads");

        assert_eq!(
            devices[0].layout,
            SurfaceLayout::Grid {
                columns: 9,
                rows: 9
            }
        );
        assert!(devices[0].capabilities.supports_color);
        assert!(!devices[0].capabilities.supports_text);
        let nix = PersistedDevice::from(devices[0].clone())
            .nix_settings()
            .expect("a device exports to nix");
        assert!(!nix.contains_key("layout") && !nix.contains_key("capabilities"));
    }

    #[test]
    fn a_device_that_contradicts_its_connection_kind_is_refused_by_name() {
        let refused = |device: &str| {
            let loaded = super::parse(
                &format!("version = 3\n[[devices]]\nsurface_id = \"deck\"\nname = \"Deck\"\nmodel = \"Stream Deck XL\"\nis_enabled = true\n{device}"),
                Path::new("devices.toml"),
            )
            .expect("the file loads");
            match &loaded.skipped[0].cause {
                Cause::Invalid(reason) => reason.clone(),
                cause => panic!("expected an invalid row, got {cause:?}"),
            }
        };

        assert!(
            refused("connection_kind = \"usb\"\nhost = \"10.0.0.2\"\nserial_number = \"A\"\n")
                .contains("USB device deck must not have a host or a port")
        );
        assert!(refused("connection_kind = \"usb\"\n").contains("needs a serial_number"));
        assert!(refused("host = \"10.0.0.2\"\n").contains("needs both a host and a port"));
    }

    #[test]
    fn a_document_from_a_future_version_is_refused() {
        let error = parse("version = 4\ndevices = []\n").expect_err("version 4 is not known");
        assert!(error.to_string().contains("version 4"));
    }
}
