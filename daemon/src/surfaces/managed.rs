use std::sync::atomic::Ordering;

use serde::{Deserialize, Serialize};

use crate::{
    drivers::streamdeck::model::{StreamDeckModel, STREAM_DECK_NETWORK_DOCK, STREAM_DECK_STUDIO},
    events::ServerEvent,
    identifiers::{PanelId, SurfaceId},
    surfaces::{
        defaults::stream_deck_capabilities,
        layout::{SurfaceCapabilities, SurfaceLayout},
        logs::SurfaceLogLevel,
        registry::SurfaceRegistry,
    },
};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct OpenSubpanel {
    pub panel_id: PanelId,
    pub column: i16,
    pub row: i16,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceStatus {
    #[default]
    Connecting,
    Connected,
    Unavailable,
    Disabled,
}

/// The two ways a deck reaches the daemon, as the stored and API documents name them.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionKind {
    #[default]
    Network,
    Usb,
}

/// How the daemon reaches a deck. A network deck is a TCP endpoint. A USB deck has no address:
/// `/dev/hidrawN` is only where the kernel put it this time, so the deck is told apart by its
/// serial number and nothing is invented for a host or a port.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "connection_kind", rename_all = "snake_case")]
pub enum Connection {
    Network { host: String, port: u16 },
    Usb,
}

impl Connection {
    pub fn kind(&self) -> ConnectionKind {
        match self {
            Self::Network { .. } => ConnectionKind::Network,
            Self::Usb => ConnectionKind::Usb,
        }
    }
}

/// What makes two entries the same physical deck: where a network deck answers, or the serial of
/// a USB deck. The model name never does, so two XLs stay two devices.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Identity {
    Network { host: String, port: u16 },
    Usb { serial_number: String },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct DiscoveredNetworkSurface {
    pub discovery_id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub serial_number: Option<String>,
    pub model: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ManagedSurface {
    pub surface_id: SurfaceId,
    pub name: String,
    #[serde(flatten)]
    pub connection: Connection,
    /// The serial of this deck itself. Behind a dock it is the child's own, never the dock's.
    pub serial_number: Option<String>,
    pub model: String,
    pub layout: SurfaceLayout,
    pub capabilities: SurfaceCapabilities,
    pub active_panel_id: Option<PanelId>,
    pub requested_panel_id: Option<PanelId>,
    pub brightness: u8,
    pub is_display_off: bool,
    pub open_subpanels: Vec<OpenSubpanel>,
    pub is_enabled: bool,
    pub parent_surface_id: Option<SurfaceId>,
    pub status: SurfaceStatus,
    pub last_error: Option<String>,
}

impl ManagedSurface {
    /// `None` for a USB deck recorded without a serial, which has nothing to be told apart by.
    pub fn identity(&self) -> Option<Identity> {
        match &self.connection {
            Connection::Network { host, port } => Some(Identity::Network {
                host: host.clone(),
                port: *port,
            }),
            Connection::Usb => self
                .serial_number
                .clone()
                .map(|serial_number| Identity::Usb { serial_number }),
        }
    }
}

pub const fn default_brightness() -> u8 {
    100
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceKind {
    #[default]
    Studio,
    NetworkDock,
}

impl SurfaceKind {
    pub fn model(self) -> &'static StreamDeckModel {
        match self {
            Self::Studio => &STREAM_DECK_STUDIO,
            Self::NetworkDock => &STREAM_DECK_NETWORK_DOCK,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct AddNetworkSurface {
    pub name: String,
    pub host: String,
    pub port: Option<u16>,
    pub serial_number: Option<String>,
    #[serde(default)]
    pub kind: SurfaceKind,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct UpdateSurface {
    pub is_enabled: bool,
}

/// What a USB deck was matched to.
pub struct UsbAttachment {
    pub surface: ManagedSurface,
    /// True when no stored device had this serial, so the surface was created for it.
    pub is_new: bool,
}

impl SurfaceRegistry {
    /// mDNS re-announces a service periodically, and an announcement that says exactly what the
    /// last one said is not news. Emitting `Changed` for it made the web refetch on the discovery
    /// cadence for no reason.
    pub fn upsert_discovered(&self, surface: DiscoveredNetworkSurface) {
        let changed = self
            .discovered
            .write()
            .unwrap()
            .insert(surface.discovery_id.clone(), surface.clone())
            .is_none_or(|previous| previous != surface);
        if changed {
            self.emit(ServerEvent::Changed);
        }
    }
    pub fn remove_discovered(&self, discovery_id: &str) {
        if self
            .discovered
            .write()
            .unwrap()
            .remove(discovery_id)
            .is_some()
        {
            self.emit(ServerEvent::Changed);
        }
    }
    pub fn discovered(&self, discovery_id: &str) -> Option<DiscoveredNetworkSurface> {
        self.discovered.read().unwrap().get(discovery_id).cloned()
    }
    pub fn add_managed(&self, surface: ManagedSurface) -> ManagedSurface {
        self.managed
            .write()
            .unwrap()
            .insert(surface.surface_id.0.clone(), surface.clone());
        self.emit(ServerEvent::Changed);
        surface
    }
    pub fn add_managed_child(
        &self,
        parent_id: &SurfaceId,
        surface: ManagedSurface,
    ) -> ManagedSurface {
        self.dock_children
            .write()
            .unwrap()
            .entry(parent_id.0.clone())
            .or_default()
            .push(surface.surface_id.0.clone());
        self.add_managed(surface)
    }
    pub fn deactivate_children_of(&self, parent_id: &SurfaceId) {
        let children = self
            .dock_children
            .write()
            .unwrap()
            .remove(&parent_id.0)
            .unwrap_or_default();
        let had_children = !children.is_empty();
        for child in children {
            self.deactivate(&child);
            self.managed.write().unwrap().remove(&child);
        }
        if had_children {
            self.emit(ServerEvent::Changed);
        }
    }
    pub fn set_identity(&self, surface_id: &SurfaceId, model: &StreamDeckModel) {
        let changed = {
            let mut managed = self.managed.write().unwrap();
            match managed.get_mut(&surface_id.0) {
                Some(surface) => {
                    let capabilities = stream_deck_capabilities(model);
                    let changed = surface.model != model.name
                        || surface.layout != model.layout
                        || surface.capabilities != capabilities;
                    surface.model = model.name.to_string();
                    surface.layout = model.layout;
                    surface.capabilities = capabilities;
                    changed
                }
                None => false,
            }
        };
        if changed {
            self.emit(ServerEvent::Changed);
        }
    }
    pub fn managed(&self, surface_id: &SurfaceId) -> Option<ManagedSurface> {
        self.managed.read().unwrap().get(&surface_id.0).cloned()
    }
    pub fn managed_surfaces(&self) -> Vec<ManagedSurface> {
        self.managed.read().unwrap().values().cloned().collect()
    }
    pub fn has_managed_endpoint(&self, host: &str, port: u16) -> bool {
        self.managed_by_endpoint(host, port).is_some()
    }
    pub fn managed_by_endpoint(&self, host: &str, port: u16) -> Option<ManagedSurface> {
        self.managed
            .read()
            .unwrap()
            .values()
            .find(|surface| {
                matches!(
                    &surface.connection,
                    Connection::Network { host: surface_host, port: surface_port }
                        if surface_host == host && *surface_port == port
                )
            })
            .cloned()
    }
    pub fn managed_by_usb_serial(&self, serial_number: &str) -> Option<ManagedSurface> {
        self.managed
            .read()
            .unwrap()
            .values()
            .find(|surface| is_usb_deck(surface, serial_number))
            .cloned()
    }
    /// Matches a USB deck to the stored device with its serial, or creates one for it. The serial
    /// is the identity, so unplugging and plugging back in, even into another port where the
    /// kernel hands out another `/dev/hidrawN`, lands on the same surface and the same panel.
    pub fn attach_usb(&self, serial_number: &str, model: &StreamDeckModel) -> UsbAttachment {
        if let Some(surface) = self.managed_by_usb_serial(serial_number) {
            return UsbAttachment {
                surface,
                is_new: false,
            };
        }
        // Provisioning a panel takes the managed lock itself, so it happens before this takes it
        // for writing. Two attaches for one serial then find each other under the lock below.
        let candidate = ManagedSurface {
            surface_id: self.create_surface_id(),
            name: format!("{} {serial_number}", model.name),
            connection: Connection::Usb,
            serial_number: Some(serial_number.to_string()),
            model: model.name.to_string(),
            layout: model.layout,
            capabilities: stream_deck_capabilities(model),
            active_panel_id: self.ensure_default_panel_for_layout(&model.layout),
            requested_panel_id: None,
            brightness: default_brightness(),
            is_display_off: false,
            open_subpanels: Vec::new(),
            is_enabled: true,
            parent_surface_id: None,
            status: SurfaceStatus::Connecting,
            last_error: None,
        };
        let attachment = {
            let mut managed = self.managed.write().unwrap();
            match managed
                .values()
                .find(|surface| is_usb_deck(surface, serial_number))
            {
                Some(existing) => UsbAttachment {
                    surface: existing.clone(),
                    is_new: false,
                },
                None => {
                    managed.insert(candidate.surface_id.0.clone(), candidate.clone());
                    UsbAttachment {
                        surface: candidate,
                        is_new: true,
                    }
                }
            }
        };
        if attachment.is_new {
            self.emit(ServerEvent::Changed);
        }
        attachment
    }
    /// Asks the USB driver to look at the plugged-in decks again, for a deck that was just
    /// enabled while its hardware was already connected.
    pub fn request_usb_scan(&self) {
        self.usb_scan.notify_one();
    }
    pub async fn usb_scan_requested(&self) {
        self.usb_scan.notified().await;
    }
    pub fn create_surface_id(&self) -> SurfaceId {
        SurfaceId(format!(
            "stream-deck-studio-{}",
            self.next_surface_number.fetch_add(1, Ordering::Relaxed) + 1
        ))
    }
    pub fn remove_managed(&self, surface_id: &str) -> Option<ManagedSurface> {
        self.deactivate_children_of(&SurfaceId(surface_id.to_string()));
        self.deactivate(surface_id);
        let removed = self.managed.write().unwrap().remove(surface_id);
        if removed.is_some() {
            self.emit(ServerEvent::Changed);
        }
        removed
    }
    pub fn set_enabled(&self, surface_id: &str, is_enabled: bool) -> Option<ManagedSurface> {
        if !is_enabled {
            self.deactivate_children_of(&SurfaceId(surface_id.to_string()));
            self.deactivate(surface_id);
        }
        let surface = {
            let mut managed = self.managed.write().unwrap();
            let surface = managed.get_mut(surface_id)?;
            surface.is_enabled = is_enabled;
            surface.status = match (is_enabled, &surface.connection) {
                (false, _) => SurfaceStatus::Disabled,
                // A USB deck is not dialled. It connects when the USB driver finds its hardware,
                // and until then it is not there.
                (true, Connection::Usb) => SurfaceStatus::Unavailable,
                (true, Connection::Network { .. }) => SurfaceStatus::Connecting,
            };
            surface.last_error = None;
            surface.clone()
        };
        self.emit(ServerEvent::Changed);
        Some(surface)
    }
    pub fn update_status(
        &self,
        surface_id: &SurfaceId,
        status: SurfaceStatus,
        last_error: Option<String>,
    ) {
        let changed = {
            let mut managed = self.managed.write().unwrap();
            match managed.get_mut(&surface_id.0) {
                Some(surface) => {
                    let changed = surface.status != status || surface.last_error != last_error;
                    surface.status = status.clone();
                    surface.last_error = last_error.clone();
                    changed
                }
                None => false,
            }
        };
        if changed {
            let label = status_label(&status);
            let (level, message) = match &last_error {
                Some(error) => (SurfaceLogLevel::Warning, format!("{label}: {error}")),
                None => (SurfaceLogLevel::Info, label.to_string()),
            };
            self.log(surface_id, level, message);
            self.emit(ServerEvent::DeviceStatus {
                surface_id: surface_id.clone(),
                status,
                last_error,
            });
        }
    }
}

fn is_usb_deck(surface: &ManagedSurface, serial_number: &str) -> bool {
    surface.connection == Connection::Usb && surface.serial_number.as_deref() == Some(serial_number)
}

pub(super) fn status_label(status: &SurfaceStatus) -> &'static str {
    match status {
        SurfaceStatus::Connecting => "connecting",
        SurfaceStatus::Connected => "connected",
        SurfaceStatus::Unavailable => "unavailable",
        SurfaceStatus::Disabled => "disabled",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        drivers::streamdeck::model::{STREAM_DECK_PLUS, STREAM_DECK_XL},
        surfaces::defaults::{default_device, default_panel},
    };

    /// An XL behind a dock: a network surface with a serial of its own.
    fn dock_xl(serial: &str) -> ManagedSurface {
        let mut child = default_device(&[], None);
        child.surface_id = SurfaceId("dock-child-1".to_string());
        child.connection = Connection::Network {
            host: "10.0.0.2".to_string(),
            port: 20004,
        };
        child.serial_number = Some(serial.to_string());
        child.model = "Stream Deck XL".to_string();
        child.layout = STREAM_DECK_XL.layout;
        child
    }

    #[test]
    fn a_usb_deck_is_told_apart_by_its_serial_and_by_how_it_is_connected_never_by_its_model() {
        let registry = SurfaceRegistry::from_configuration(
            vec![dock_xl("A00NA33330CRSJ")],
            vec![default_panel()],
        );

        // The same serial behind a dock is a network deck, not this one, and another XL with
        // another serial is a third device.
        let usb = registry.attach_usb("A00NA33330CRSJ", &STREAM_DECK_XL);
        assert!(usb.is_new);
        assert_eq!(usb.surface.connection, Connection::Usb);
        let other = registry.attach_usb("A00NA33330XXXX", &STREAM_DECK_XL);
        assert!(other.is_new);
        assert_ne!(other.surface.surface_id, usb.surface.surface_id);
        assert_eq!(registry.managed_surfaces().len(), 3);

        // Attaching it again, as a replug does, finds the surface it already has.
        let again = registry.attach_usb("A00NA33330CRSJ", &STREAM_DECK_XL);
        assert!(!again.is_new);
        assert_eq!(again.surface.surface_id, usb.surface.surface_id);
        assert_eq!(registry.managed_surfaces().len(), 3);
    }

    #[test]
    fn a_new_usb_deck_is_named_by_model_and_serial_and_gets_a_panel_that_fits_its_grid() {
        let registry = SurfaceRegistry::from_configuration(Vec::new(), vec![default_panel()]);

        let plus = registry.attach_usb("PLUS-1", &STREAM_DECK_PLUS).surface;

        assert_eq!(plus.name, "Stream Deck Plus PLUS-1");
        assert_eq!(plus.model, "Stream Deck Plus");
        assert_eq!(plus.layout, STREAM_DECK_PLUS.layout);
        assert_eq!(plus.serial_number.as_deref(), Some("PLUS-1"));
        let panel = registry
            .panel(&plus.active_panel_id.expect("a panel was provisioned").0)
            .expect("the panel exists");
        assert_eq!((panel.layout.columns, panel.layout.rows), (4, 2));
    }

    #[test]
    fn enabling_a_usb_deck_waits_for_its_hardware_where_a_network_deck_would_dial() {
        let network = dock_xl("NETWORK-XL");
        let network_id = network.surface_id.clone();
        let registry = SurfaceRegistry::from_configuration(vec![network], vec![default_panel()]);
        let usb = registry.attach_usb("PLUS-1", &STREAM_DECK_PLUS).surface;

        let disabled = registry.set_enabled(&usb.surface_id.0, false).unwrap();
        assert_eq!(disabled.status, SurfaceStatus::Disabled);
        let enabled = registry.set_enabled(&usb.surface_id.0, true).unwrap();
        assert_eq!(enabled.status, SurfaceStatus::Unavailable);
        let dialled = registry.set_enabled(&network_id.0, true).unwrap();
        assert_eq!(dialled.status, SurfaceStatus::Connecting);
    }
}
