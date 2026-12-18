use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{atomic::AtomicU64, Arc, Mutex, RwLock},
};

use tokio::sync::{broadcast, mpsc, Notify};
use tracing::warn;

use crate::{
    events::ServerEvent,
    panels::{control::Control, Panel},
    plugins::engine::{InputEvent, INPUT_QUEUE_SIZE},
    rendering::ledger::RenderLedger,
    surfaces::holds::Holds,
    surfaces::{
        connection::ActiveConnection,
        ids::IdMint,
        keys::SurfaceKeyEvent,
        logs::SurfaceLogEntry,
        managed::{DiscoveredNetworkSurface, ManagedSurface},
    },
    variables::VariableStore,
};

pub struct SurfaceRegistry {
    pub(super) discovered: RwLock<HashMap<String, DiscoveredNetworkSurface>>,
    pub(super) managed: RwLock<HashMap<String, ManagedSurface>>,
    pub(super) panels: RwLock<Vec<Panel>>,
    pub(super) active_connections: RwLock<HashMap<String, ActiveConnection>>,
    pub(super) key_states: RwLock<HashMap<(String, u8), bool>>,
    /// Who holds each key and dial down; `key_states` and `dial_presses` follow what it says.
    pub(super) holds: Holds,
    pub(super) pressed_controls: RwLock<HashMap<(String, u8), Control>>,
    pub(super) dismissed_overlay_keys: RwLock<HashSet<(String, u8)>>,
    pub(super) display_consumed_keys: RwLock<HashSet<(String, u8)>>,
    pub(super) recent_key_events: RwLock<VecDeque<SurfaceKeyEvent>>,
    /// Lit ring segments per dial while a surface is connected, keyed by (surface, dial index).
    /// Absent means "wherever the active panel says the dial starts".
    pub(super) dial_positions: RwLock<HashMap<(String, u8), u8>>,
    pub(super) dial_presses: RwLock<HashMap<(String, u8), bool>>,
    pub(super) dock_children: RwLock<HashMap<String, Vec<String>>>,
    /// Wakes the USB driver to look at the plugged-in decks again.
    pub(super) usb_scan: Notify,
    /// The newest `SURFACE_LOG_CAPACITY` lines per surface, oldest first.
    pub(super) logs: RwLock<HashMap<String, VecDeque<SurfaceLogEntry>>>,
    pub(super) rendered: RenderLedger,
    /// Live plugin state the render path resolves against.
    pub(super) variables: Arc<VariableStore>,
    /// Gestures on their way to the action engine. Separate from `events` because that broadcast
    /// drops on lag, and a dropped action is not the same kind of loss as a dropped repaint.
    input: mpsc::Sender<InputEvent>,
    input_receiver: Mutex<Option<mpsc::Receiver<InputEvent>>>,
    events: broadcast::Sender<ServerEvent>,
    pub(super) surface_ids: IdMint,
    pub(super) panel_ids: IdMint,
    pub(super) next_log_sequence: AtomicU64,
}

impl SurfaceRegistry {
    pub fn from_configuration(mut devices: Vec<ManagedSurface>, mut panels: Vec<Panel>) -> Self {
        let mut seen_panels = HashSet::new();
        panels.retain(|panel| {
            let is_first = seen_panels.insert(panel.panel_id.0.clone());
            if !is_first {
                warn!(panel_id = %panel.panel_id.0, "a later panel repeats an id and is dropped");
            }
            is_first
        });
        let mut seen_identities = HashSet::new();
        devices.retain(|device| {
            device
                .identity()
                .is_none_or(|identity| seen_identities.insert(identity))
        });
        for device in &mut devices {
            device.active_panel_id = device.effective_panel(&panels);
            if let (None, Some(requested)) = (&device.active_panel_id, &device.requested_panel_id) {
                warn!(
                    surface_id = %device.surface_id.0,
                    requested = %requested.0,
                    "the saved panel is missing or does not fit, the device stays unassigned"
                );
            }
        }
        let surface_ids = IdMint::seeded(
            "surface-",
            devices.iter().map(|device| device.surface_id.0.as_str()),
        );
        let panel_ids = IdMint::seeded(
            "panel-",
            panels.iter().map(|panel| panel.panel_id.0.as_str()),
        );
        let (input, input_receiver) = mpsc::channel(INPUT_QUEUE_SIZE);
        Self {
            discovered: RwLock::default(),
            managed: RwLock::new(
                devices
                    .into_iter()
                    .map(|device| (device.surface_id.0.clone(), device))
                    .collect(),
            ),
            panels: RwLock::new(panels),
            active_connections: RwLock::default(),
            key_states: RwLock::default(),
            holds: Holds::default(),
            pressed_controls: RwLock::default(),
            dismissed_overlay_keys: RwLock::default(),
            display_consumed_keys: RwLock::default(),
            recent_key_events: RwLock::default(),
            dial_positions: RwLock::default(),
            dial_presses: RwLock::default(),
            dock_children: RwLock::default(),
            usb_scan: Notify::new(),
            logs: RwLock::default(),
            rendered: RenderLedger::default(),
            variables: Arc::default(),
            input,
            input_receiver: Mutex::new(Some(input_receiver)),
            events: broadcast::channel(256).0,
            surface_ids,
            panel_ids,
            next_log_sequence: AtomicU64::new(0),
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<ServerEvent> {
        self.events.subscribe()
    }

    pub fn variables(&self) -> Arc<VariableStore> {
        self.variables.clone()
    }

    /// Handed to the action engine at startup. Until something takes it the receiver stays here,
    /// so input queues rather than failing to send.
    pub fn take_input_receiver(&self) -> Option<mpsc::Receiver<InputEvent>> {
        self.input_receiver.lock().unwrap().take()
    }

    pub(super) fn emit(&self, event: ServerEvent) {
        let _ = self.events.send(event);
    }

    /// Lets the plugin engine put its own events on the same stream the web already watches.
    pub fn emit_event(&self, event: ServerEvent) {
        self.emit(event);
    }

    pub(super) fn dispatch_input(&self, event: InputEvent) {
        if let Err(mpsc::error::TrySendError::Full(_)) = self.input.try_send(event) {
            warn!(
                capacity = INPUT_QUEUE_SIZE,
                "input queue is full, dropped a gesture; bound actions did not run"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        drivers::streamdeck::model::STREAM_DECK_XL,
        identifiers::SurfaceId,
        panels::PanelLayout,
        surfaces::{
            fixtures::{default_panel, studio_device},
            managed::{Connection, NewSurface},
        },
    };

    #[test]
    fn no_device_is_invented_whether_none_or_only_a_disabled_one_is_configured() {
        let none = SurfaceRegistry::from_configuration(Vec::new(), vec![default_panel()]);
        assert!(none.managed_surfaces().is_empty());
        assert!(none.inventory().devices.is_empty());

        let mut disabled = studio_device();
        disabled.is_enabled = false;
        let only_disabled = SurfaceRegistry::from_configuration(vec![disabled], Vec::new());
        assert_eq!(
            only_disabled
                .managed_surfaces()
                .iter()
                .map(|device| device.surface_id.clone())
                .collect::<Vec<SurfaceId>>(),
            vec![SurfaceId("stream-deck-studio-1".to_string())]
        );
        assert!(only_disabled.panels().is_empty());
    }

    #[test]
    fn a_new_surface_gets_a_neutral_id_above_the_highest_old_one_and_old_ids_stay_valid() {
        let registry = SurfaceRegistry::from_configuration(vec![studio_device()], Vec::new());

        let created = registry
            .surface_for_model(NewSurface {
                name: "XL".to_string(),
                connection: Connection::Usb,
                serial_number: Some("XL-1".to_string()),
                model: (&STREAM_DECK_XL).into(),
                brightness: 100,
                parent_surface_id: None,
            })
            .expect("a surface");

        assert_eq!(created.surface_id.0, "surface-2");
        assert!(registry
            .managed(&SurfaceId("stream-deck-studio-1".to_string()))
            .is_some());
    }

    #[test]
    fn a_later_panel_repeating_an_id_is_dropped_so_lookup_and_delete_see_one_panel() {
        let first = default_panel();
        let mut second = default_panel();
        second.layout = PanelLayout {
            columns: 8,
            rows: 4,
        };
        let registry = SurfaceRegistry::from_configuration(Vec::new(), vec![first, second]);

        assert_eq!(registry.panels().len(), 1);
        assert_eq!(
            registry.panel("panel-1").map(|panel| panel.layout.columns),
            Some(16)
        );

        registry.remove_panel("panel-1");

        assert!(registry.panels().is_empty());
    }
}
