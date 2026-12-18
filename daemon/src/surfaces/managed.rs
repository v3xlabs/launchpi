use std::{
    fmt,
    sync::atomic::{AtomicBool, Ordering},
};

use serde::{Deserialize, Serialize};

use crate::{
    drivers::{
        streamdeck::model::{StreamDeckModel, STREAM_DECK_NETWORK_DOCK, STREAM_DECK_STUDIO},
        DeviceModel,
    },
    events::ServerEvent,
    identifiers::{PanelId, SurfaceId},
    panels::Panel,
    surfaces::{
        ids::{IdMint, IdMintError},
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

impl fmt::Display for Identity {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Network { host, port } => write!(formatter, "the endpoint {host}:{port}"),
            Self::Usb { serial_number } => write!(formatter, "the serial number {serial_number}"),
        }
    }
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
    pub fn has_known_model(&self) -> bool {
        DeviceModel::by_name(&self.model).is_some()
    }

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

    pub fn misfit_reason(&self, panel: &Panel) -> String {
        match self.layout {
            SurfaceLayout::Grid { columns, rows }
                if columns == panel.layout.columns && rows == panel.layout.rows =>
            {
                "the panel needs capabilities the device does not have".to_string()
            }
            SurfaceLayout::Grid { columns, rows } => format!(
                "the panel is {}x{} and the device is {columns}x{rows}",
                panel.layout.columns, panel.layout.rows
            ),
            SurfaceLayout::Freeform => "the device has no key grid".to_string(),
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
#[serde(deny_unknown_fields)]
pub struct AddNetworkSurface {
    pub name: String,
    pub host: String,
    pub port: Option<u16>,
    pub serial_number: Option<String>,
    #[serde(default)]
    pub kind: SurfaceKind,
}

pub enum Refusal {
    Duplicate { surface_id: SurfaceId, name: String },
    UnknownModel(String),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct UpdateSurface {
    pub is_enabled: bool,
}

pub struct UnknownSurface {
    pub name: String,
    pub model: String,
    pub connection: Connection,
    pub serial_number: Option<String>,
    pub brightness: u8,
    pub parent_surface_id: Option<SurfaceId>,
}

pub struct NewSurface {
    pub name: String,
    pub connection: Connection,
    pub serial_number: Option<String>,
    pub model: DeviceModel,
    pub brightness: u8,
    pub parent_surface_id: Option<SurfaceId>,
}

/// What a USB deck was matched to.
pub struct UsbAttachment {
    pub surface: ManagedSurface,
    /// True when no stored device had this serial, so the surface was created for it.
    pub is_new: bool,
}

impl SurfaceRegistry {
    pub fn surface_for_model(&self, new: NewSurface) -> Result<ManagedSurface, IdMintError> {
        let mut surface = ManagedSurface {
            surface_id: self.create_surface_id()?,
            name: new.name,
            connection: new.connection,
            serial_number: new.serial_number,
            model: new.model.name().to_string(),
            layout: new.model.layout(),
            capabilities: new.model.capabilities(),
            active_panel_id: None,
            requested_panel_id: None,
            brightness: new.brightness,
            is_display_off: false,
            open_subpanels: Vec::new(),
            is_enabled: true,
            parent_surface_id: new.parent_surface_id,
            status: SurfaceStatus::Connecting,
            last_error: None,
        };
        surface.active_panel_id = surface.effective_panel(&self.panels());
        Ok(surface)
    }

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
    pub fn admit(&self, surface: ManagedSurface) -> Result<ManagedSurface, Refusal> {
        if !surface.has_known_model() {
            return Err(Refusal::UnknownModel(surface.model));
        }
        let mut managed = self.managed.write().unwrap();
        if let Some(identity) = surface.identity() {
            if let Some(stored) = managed
                .values()
                .find(|stored| stored.identity().as_ref() == Some(&identity))
            {
                return Err(Refusal::Duplicate {
                    surface_id: stored.surface_id.clone(),
                    name: stored.name.clone(),
                });
            }
        }
        managed.insert(surface.surface_id.0.clone(), surface.clone());
        self.emit(ServerEvent::Changed);
        Ok(surface)
    }
    pub fn insert_managed(&self, surface: ManagedSurface) -> ManagedSurface {
        let mut managed = self.managed.write().unwrap();
        managed.insert(surface.surface_id.0.clone(), surface.clone());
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
        let surface = self.insert_managed(surface);
        self.log_new_problems();
        surface
    }
    pub fn surface_for_unknown_model(
        &self,
        unknown: UnknownSurface,
    ) -> Result<ManagedSurface, IdMintError> {
        Ok(ManagedSurface {
            surface_id: self.create_surface_id()?,
            name: unknown.name,
            connection: unknown.connection,
            serial_number: unknown.serial_number,
            model: unknown.model,
            layout: SurfaceLayout::Freeform,
            capabilities: SurfaceCapabilities::default(),
            active_panel_id: None,
            requested_panel_id: None,
            brightness: unknown.brightness,
            is_display_off: false,
            open_subpanels: Vec::new(),
            is_enabled: true,
            parent_surface_id: unknown.parent_surface_id,
            status: SurfaceStatus::Unavailable,
            last_error: Some(
                "this daemon does not know the model, so it is not driven".to_string(),
            ),
        })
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
    pub fn set_identity(&self, surface_id: &SurfaceId, model: impl Into<DeviceModel>) {
        let model = model.into();
        let changed = {
            let mut managed = self.managed.write().unwrap();
            match managed.get_mut(&surface_id.0) {
                Some(surface) => {
                    let capabilities = model.capabilities();
                    let changed = surface.model != model.name()
                        || surface.layout != model.layout()
                        || surface.capabilities != capabilities;
                    surface.model = model.name().to_string();
                    surface.layout = model.layout();
                    surface.capabilities = capabilities;
                    changed
                }
                None => false,
            }
        };
        if changed {
            self.settle_requested_panels();
            self.log_new_problems();
            self.emit(ServerEvent::Changed);
        }
    }
    pub fn managed(&self, surface_id: &SurfaceId) -> Option<ManagedSurface> {
        self.managed.read().unwrap().get(&surface_id.0).cloned()
    }
    pub fn managed_surfaces(&self) -> Vec<ManagedSurface> {
        self.managed.read().unwrap().values().cloned().collect()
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
    pub fn attach_usb(
        &self,
        serial_number: &str,
        model: impl Into<DeviceModel>,
    ) -> Result<UsbAttachment, IdMintError> {
        let model = model.into();
        if let Some(stored) = self.managed_by_usb_serial(serial_number) {
            return Ok(self.attached(&stored, model));
        }
        let candidate = self.surface_for_model(NewSurface {
            name: model.usb_name(serial_number),
            connection: Connection::Usb,
            serial_number: Some(serial_number.to_string()),
            model,
            brightness: default_brightness(),
            parent_surface_id: None,
        })?;
        match self.admit(candidate) {
            Ok(surface) => Ok(UsbAttachment {
                surface,
                is_new: true,
            }),
            Err(Refusal::Duplicate { .. }) => self.attach_usb(serial_number, model),
            Err(Refusal::UnknownModel(name)) => {
                unreachable!("a device model is a known model, yet `{name}` was refused")
            }
        }
    }
    fn attached(&self, stored: &ManagedSurface, model: DeviceModel) -> UsbAttachment {
        self.set_identity(&stored.surface_id, model);
        UsbAttachment {
            surface: self
                .managed(&stored.surface_id)
                .unwrap_or_else(|| stored.clone()),
            is_new: false,
        }
    }
    /// Asks the USB driver to look at the plugged-in decks again, for a deck that was just
    /// enabled while its hardware was already connected.
    pub fn request_usb_scan(&self) {
        self.usb_scan.notify_one();
    }
    pub async fn usb_scan_requested(&self) {
        self.usb_scan.notified().await;
    }
    fn create_surface_id(&self) -> Result<SurfaceId, IdMintError> {
        let managed = self.managed.read().unwrap();
        self.surface_ids
            .mint(|id| managed.contains_key(id))
            .map(SurfaceId)
    }
    pub fn surface_id_mint(&self) -> &IdMint {
        &self.surface_ids
    }
    pub fn remove_managed(&self, surface_id: &str) -> Option<ManagedSurface> {
        self.deactivate_children_of(&SurfaceId(surface_id.to_string()));
        self.deactivate(surface_id);
        let removed = self.managed.write().unwrap().remove(surface_id);
        if removed.is_some() {
            self.log_new_problems();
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
            self.emit(ServerEvent::Changed);
            surface.clone()
        };
        Some(surface)
    }
    pub fn update_session_status(
        &self,
        surface_id: &SurfaceId,
        is_active: &AtomicBool,
        status: SurfaceStatus,
        last_error: Option<String>,
    ) -> bool {
        let (is_published, changed) = {
            let mut managed = self.managed.write().unwrap();
            match managed.get_mut(&surface_id.0) {
                Some(surface) if surface.is_enabled && is_active.load(Ordering::Acquire) => {
                    let changed = surface.status != status || surface.last_error != last_error;
                    surface.status = status.clone();
                    surface.last_error = last_error.clone();
                    if changed {
                        self.emit(ServerEvent::DeviceStatus {
                            surface_id: surface_id.clone(),
                            status: status.clone(),
                            last_error: last_error.clone(),
                        });
                    }
                    (true, changed)
                }
                _ => (false, false),
            }
        };
        if changed {
            let label = status_label(&status);
            let (level, message) = match &last_error {
                Some(error) => (SurfaceLogLevel::Warning, format!("{label}: {error}")),
                None => (SurfaceLogLevel::Info, label.to_string()),
            };
            self.log(surface_id, level, message);
        }
        is_published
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
        identifiers::PanelId,
        panels::{rendered_state::RgbaColor, PanelLayout},
        surfaces::fixtures::{default_panel, studio_device},
    };

    /// An XL behind a dock: a network surface with a serial of its own.
    fn dock_xl(serial: &str) -> ManagedSurface {
        let mut child = studio_device();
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
        let usb = registry
            .attach_usb("A00NA33330CRSJ", &STREAM_DECK_XL)
            .expect("attached");
        assert!(usb.is_new);
        assert_eq!(usb.surface.connection, Connection::Usb);
        let other = registry
            .attach_usb("A00NA33330XXXX", &STREAM_DECK_XL)
            .expect("attached");
        assert!(other.is_new);
        assert_ne!(other.surface.surface_id, usb.surface.surface_id);
        assert_eq!(registry.managed_surfaces().len(), 3);

        // Attaching it again, as a replug does, finds the surface it already has.
        let again = registry
            .attach_usb("A00NA33330CRSJ", &STREAM_DECK_XL)
            .expect("attached");
        assert!(!again.is_new);
        assert_eq!(again.surface.surface_id, usb.surface.surface_id);
        assert_eq!(registry.managed_surfaces().len(), 3);
    }

    #[test]
    fn a_new_usb_deck_takes_a_panel_that_fits_its_grid_and_otherwise_stays_unassigned() {
        let registry = SurfaceRegistry::from_configuration(Vec::new(), vec![default_panel()]);

        let plus = registry
            .attach_usb("PLUS-1", &STREAM_DECK_PLUS)
            .expect("attached")
            .surface;

        assert_eq!(plus.name, "Stream Deck Plus PLUS-1");
        assert_eq!(plus.model, "Stream Deck Plus");
        assert_eq!(plus.layout, STREAM_DECK_PLUS.layout);
        assert_eq!(plus.serial_number.as_deref(), Some("PLUS-1"));
        assert_eq!(plus.active_panel_id, None, "no panel is made up for it");
        assert_eq!(registry.panels().len(), 1);
        let black = RgbaColor::opaque(0, 0, 0);
        assert!(registry
            .active_key_renderings(&plus.surface_id)
            .iter()
            .all(|key| key.palette_color().as_ref() == Some(&black)));

        let mut fitting = default_panel();
        fitting.panel_id = PanelId("plus-panel".to_string());
        fitting.layout = PanelLayout {
            columns: 4,
            rows: 2,
        };
        registry.upsert_panel(fitting).expect("the panel is valid");
        let second = registry
            .attach_usb("PLUS-2", &STREAM_DECK_PLUS)
            .expect("attached")
            .surface;
        assert_eq!(
            second.active_panel_id.map(|panel| panel.0).as_deref(),
            Some("plus-panel")
        );
    }

    #[test]
    fn enabling_a_usb_deck_waits_for_its_hardware_where_a_network_deck_would_dial() {
        let network = dock_xl("NETWORK-XL");
        let network_id = network.surface_id.clone();
        let registry = SurfaceRegistry::from_configuration(vec![network], vec![default_panel()]);
        let usb = registry
            .attach_usb("PLUS-1", &STREAM_DECK_PLUS)
            .expect("attached")
            .surface;

        let disabled = registry.set_enabled(&usb.surface_id.0, false).unwrap();
        assert_eq!(disabled.status, SurfaceStatus::Disabled);
        let enabled = registry.set_enabled(&usb.surface_id.0, true).unwrap();
        assert_eq!(enabled.status, SurfaceStatus::Unavailable);
        let dialled = registry.set_enabled(&network_id.0, true).unwrap();
        assert_eq!(dialled.status, SurfaceStatus::Connecting);
    }

    #[test]
    fn a_deck_some_device_already_holds_is_refused_and_the_caller_is_told_which() {
        let registry = SurfaceRegistry::from_configuration(
            vec![studio_device(), usb_deck("SERIAL-1", "Stream Deck XL")],
            Vec::new(),
        );
        let mut same_endpoint = studio_device();
        same_endpoint.surface_id = SurfaceId("another".to_string());
        let mut same_serial = usb_deck("SERIAL-1", "Stream Deck XL");
        same_serial.surface_id = SurfaceId("another-usb".to_string());

        let Err(Refusal::Duplicate { surface_id, .. }) = registry.admit(same_endpoint) else {
            panic!("a second device on one endpoint is not added");
        };
        assert_eq!(surface_id.0, "stream-deck-studio-1");
        let Err(Refusal::Duplicate { surface_id, .. }) = registry.admit(same_serial) else {
            panic!("a second USB deck with one serial is not added");
        };
        assert_eq!(surface_id.0, "usb-1");
        assert_eq!(registry.managed_surfaces().len(), 2);
    }

    #[test]
    fn a_model_this_daemon_does_not_know_is_refused_rather_than_turned_into_a_studio() {
        let registry = SurfaceRegistry::from_configuration(Vec::new(), Vec::new());
        let mut mystery = studio_device();
        mystery.model = "Mystery Deck 9000".to_string();

        assert!(matches!(
            registry.admit(mystery),
            Err(Refusal::UnknownModel(model)) if model == "Mystery Deck 9000"
        ));
        assert!(registry.managed_surfaces().is_empty());
    }

    #[test]
    fn a_request_to_add_a_device_that_names_a_model_is_rejected_instead_of_ignored() {
        let named = r#"{"name":"A","host":"10.0.0.1","model":"Bogus"}"#;
        let plain = r#"{"name":"A","host":"10.0.0.1"}"#;

        assert!(serde_json::from_str::<AddNetworkSurface>(named).is_err());
        assert_eq!(
            serde_json::from_str::<AddNetworkSurface>(plain)
                .expect("a request without a model is fine")
                .kind,
            SurfaceKind::Studio
        );
    }

    #[test]
    fn a_stored_usb_deck_takes_the_model_its_hardware_reports_whatever_its_entry_said() {
        let mut xl_panel = default_panel();
        xl_panel.panel_id = PanelId("xl".to_string());
        xl_panel.layout = crate::panels::PanelLayout {
            columns: 8,
            rows: 4,
        };
        let mut stored = usb_deck("SERIAL-1", "Stream Deck XXL");
        stored.layout = SurfaceLayout::Freeform;
        stored.capabilities = SurfaceCapabilities::default();
        stored.active_panel_id = Some(xl_panel.panel_id.clone());
        stored.requested_panel_id = stored.active_panel_id.clone();
        let registry = SurfaceRegistry::from_configuration(vec![stored], vec![xl_panel]);
        assert_eq!(
            registry.problems().len(),
            2,
            "the typo and the panel it hid"
        );

        let attached = registry
            .attach_usb("SERIAL-1", &STREAM_DECK_XL)
            .expect("the deck attaches");

        assert!(!attached.is_new);
        assert_eq!(attached.surface.model, "Stream Deck XL");
        assert_eq!(attached.surface.layout, STREAM_DECK_XL.layout);
        assert_eq!(
            attached.surface.active_panel_id.map(|panel| panel.0),
            Some("xl".to_string())
        );
        assert_eq!(registry.problems(), Vec::new());
    }

    fn usb_deck(serial: &str, model: &str) -> ManagedSurface {
        let mut deck = studio_device();
        deck.surface_id = SurfaceId("usb-1".to_string());
        deck.connection = Connection::Usb;
        deck.serial_number = Some(serial.to_string());
        deck.model = model.to_string();
        deck
    }
}
