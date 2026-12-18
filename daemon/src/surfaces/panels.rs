use std::collections::HashMap;

use crate::{
    bindings::action::Action,
    events::ServerEvent,
    identifiers::PanelId,
    panels::{Panel, PanelLayout},
    surfaces::{
        ids::{IdMint, IdMintError},
        layout::{SurfaceCapabilities, SurfaceLayout},
        logs::SurfaceLogLevel,
        managed::ManagedSurface,
        registry::SurfaceRegistry,
    },
};

impl SurfaceRegistry {
    pub fn panels(&self) -> Vec<Panel> {
        self.panels.read().unwrap().clone()
    }

    pub fn panel(&self, panel_id: &str) -> Option<Panel> {
        self.panels
            .read()
            .unwrap()
            .iter()
            .find(|panel| panel.panel_id.0 == panel_id)
            .cloned()
    }

    pub fn create_panel_id(&self) -> Result<PanelId, IdMintError> {
        let panels = self.panels.read().unwrap();
        self.panel_ids
            .mint(|id| panels.iter().any(|panel| panel.panel_id.0 == id))
            .map(PanelId)
    }

    pub fn panel_id_mint(&self) -> &IdMint {
        &self.panel_ids
    }

    pub fn upsert_panel(&self, panel: Panel) -> Result<Panel, String> {
        validate_panel(&panel)?;
        if self.managed.read().unwrap().values().any(|device| {
            device.active_panel_id.as_ref() == Some(&panel.panel_id)
                && !is_compatible(device, &panel)
        }) {
            return Err("panel is incompatible with a device it is assigned to".to_string());
        }
        {
            let mut panels = self.panels.write().unwrap();
            match panels
                .iter_mut()
                .find(|existing| existing.panel_id == panel.panel_id)
            {
                Some(existing) => *existing = panel.clone(),
                None => panels.push(panel.clone()),
            }
        }
        let assigned_surface_ids: Vec<_> = self
            .managed
            .read()
            .unwrap()
            .values()
            .filter(|device| device.active_panel_id.as_ref() == Some(&panel.panel_id))
            .map(|device| device.surface_id.0.clone())
            .collect();

        for surface_id in assigned_surface_ids {
            self.render_active_panel(&surface_id);
        }
        self.settle_requested_panels();
        self.log_new_problems();
        self.emit(ServerEvent::Changed);
        Ok(panel)
    }

    pub(super) fn settle_requested_panels(&self) {
        let panels = self.panels();
        let settled: Vec<_> = {
            let mut devices = self.managed.write().unwrap();
            devices
                .values_mut()
                .filter_map(|device| {
                    let settled = match &device.active_panel_id {
                        Some(active) => panels
                            .iter()
                            .find(|panel| panel.panel_id == *active)
                            .filter(|panel| is_compatible(device, panel))
                            .map(|panel| panel.panel_id.clone()),
                        None if device.requested_panel_id.is_some() => {
                            device.effective_panel(&panels)
                        }
                        None => None,
                    };
                    (settled != device.active_panel_id).then(|| {
                        device.active_panel_id = settled;
                        device.open_subpanels.clear();
                        device.surface_id.0.clone()
                    })
                })
                .collect()
        };
        for surface_id in settled {
            self.reset_dial_positions(&surface_id);
            self.render_active_panel(&surface_id);
        }
    }

    pub fn remove_panel(&self, panel_id: &str) -> Option<Panel> {
        let removed = {
            let mut panels = self.panels.write().unwrap();
            let position = panels
                .iter()
                .position(|panel| panel.panel_id.0 == panel_id)?;
            panels.remove(position)
        };
        let remaining = self.panels();
        let affected: Vec<_> = {
            let mut devices = self.managed.write().unwrap();
            devices
                .values_mut()
                .filter_map(|device| {
                    let closed_overlay = device
                        .open_subpanels
                        .last()
                        .is_some_and(|layer| layer.panel_id == removed.panel_id);
                    device
                        .open_subpanels
                        .retain(|layer| layer.panel_id != removed.panel_id);
                    if device.active_panel_id.as_ref() != Some(&removed.panel_id) {
                        return closed_overlay.then(|| device.surface_id.0.clone());
                    }
                    device.active_panel_id = device.effective_panel(&remaining);
                    device.open_subpanels.clear();
                    Some(device.surface_id.0.clone())
                })
                .collect()
        };
        for surface_id in affected {
            self.reset_dial_positions(&surface_id);
            self.render_active_panel(&surface_id);
        }
        self.log_new_problems();
        self.emit(ServerEvent::Changed);
        Some(removed)
    }

    pub fn assign_active_panel(
        &self,
        surface_id: &str,
        panel_id: &str,
    ) -> Result<ManagedSurface, String> {
        let panels = self.panels();
        let panel = panels
            .iter()
            .find(|panel| panel.panel_id.0 == panel_id)
            .ok_or_else(|| "panel was not found".to_string())?;
        let device = {
            let mut devices = self.managed.write().unwrap();
            let device = devices
                .get_mut(surface_id)
                .ok_or_else(|| "managed device was not found".to_string())?;
            if !is_compatible(device, panel) {
                return Err("panel layout or capabilities are incompatible with device".to_string());
            }
            device.requested_panel_id = Some(panel.panel_id.clone());
            device.active_panel_id = device.effective_panel(&panels);
            device.open_subpanels.clear();
            device.clone()
        };
        self.reset_dial_positions(surface_id);
        self.render_active_panel(surface_id);
        self.log(
            &device.surface_id,
            SurfaceLogLevel::Info,
            format!("active panel set to {}", panel.name),
        );
        self.log_new_problems();
        self.emit(ServerEvent::Changed);
        Ok(device)
    }
}

pub(super) fn is_compatible(device: &ManagedSurface, panel: &Panel) -> bool {
    matches!((&device.layout, &panel.layout), (SurfaceLayout::Grid { columns: dc, rows: dr }, PanelLayout { columns: pc, rows: pr }) if dc == pc && dr == pr)
        && supports(&device.capabilities, &panel.capabilities)
}

impl ManagedSurface {
    pub(super) fn effective_panel(&self, panels: &[Panel]) -> Option<PanelId> {
        let mut fitting = panels.iter().filter(|panel| is_compatible(self, panel));
        match &self.requested_panel_id {
            None => fitting.next(),
            Some(requested) => fitting.find(|panel| panel.panel_id == *requested),
        }
        .map(|panel| panel.panel_id.clone())
    }
}

fn supports(device: &SurfaceCapabilities, panel: &SurfaceCapabilities) -> bool {
    (!panel.supports_color || device.supports_color)
        && (!panel.supports_images || device.supports_images)
        && (!panel.supports_text || device.supports_text)
        && (!panel.supports_brightness || device.supports_brightness)
        && (!panel.supports_haptics || device.supports_haptics)
}

pub(crate) fn validate_panel(panel: &Panel) -> Result<(), String> {
    if panel.name.trim().is_empty() || panel.layout.columns == 0 || panel.layout.rows == 0 {
        return Err("panel name and layout dimensions are required".to_string());
    }
    let mut dial_indices = HashMap::new();
    for dial in &panel.dials {
        if dial_indices.insert(dial.index, ()).is_some() {
            return Err("panel dials cannot share an index".to_string());
        }
    }
    let mut positions = HashMap::new();
    for control in &panel.controls {
        if control.position.column >= panel.layout.columns
            || control.position.row >= panel.layout.rows
        {
            return Err("control position is outside panel layout".to_string());
        }
        if positions
            .insert((control.position.column, control.position.row), ())
            .is_some()
        {
            return Err("panel controls cannot share a position".to_string());
        }
        for action in control
            .action_bindings
            .iter()
            .flat_map(|binding| &binding.actions)
        {
            match action {
                Action::SetSurfaceDisplay {
                    surface_ids,
                    include_triggering_surface,
                    ..
                }
                | Action::SetSurfaceBrightness {
                    surface_ids,
                    include_triggering_surface,
                    ..
                } if surface_ids.is_empty() && !include_triggering_surface => {
                    return Err("surface actions require at least one target".to_string());
                }
                Action::SetSurfaceBrightness { brightness, .. }
                    if *brightness > crate::surfaces::display::MAX_BRIGHTNESS =>
                {
                    return Err("surface brightness must be between 0 and 100".to_string());
                }
                _ => {}
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        bindings::action::{ActionBinding, ActionTrigger},
        drivers::streamdeck::model::STREAM_DECK_XL,
        identifiers::SurfaceId,
        panels::rendered_state::RgbaColor,
        surfaces::{
            command::SurfaceCommand,
            fixtures::{default_panel, registry_with_studio, studio_device},
            managed::{Connection, NewSurface},
        },
    };

    fn panel_with_action(action: Action) -> Panel {
        let mut panel = default_panel();
        panel.controls[0].action_bindings = vec![ActionBinding {
            gesture: ActionTrigger::Press,
            actions: vec![action],
        }];
        panel
    }

    fn panel_named(id: &str) -> Panel {
        let mut panel = default_panel();
        panel.panel_id = PanelId(id.to_string());
        panel
    }

    #[test]
    fn rejects_a_surface_action_without_a_target() {
        let panel = panel_with_action(Action::SetSurfaceDisplay {
            surface_ids: Vec::new(),
            include_triggering_surface: false,
            is_display_off: true,
        });

        assert_eq!(
            validate_panel(&panel),
            Err("surface actions require at least one target".to_string())
        );
    }

    #[test]
    fn rejects_a_surface_brightness_above_one_hundred() {
        let panel = panel_with_action(Action::SetSurfaceBrightness {
            surface_ids: Vec::new(),
            include_triggering_surface: true,
            brightness: 101,
        });

        assert_eq!(
            validate_panel(&panel),
            Err("surface brightness must be between 0 and 100".to_string())
        );
    }

    #[test]
    fn rejects_assigning_a_panel_with_an_incompatible_layout() {
        let panel = default_panel();
        let registry = registry_with_studio(vec![panel.clone()]);
        let mut incompatible = panel;
        incompatible.panel_id.0 = "incompatible".to_string();
        incompatible.layout.columns = 3;
        registry
            .upsert_panel(incompatible)
            .expect("panel should be valid");

        assert!(registry
            .assign_active_panel("stream-deck-studio-1", "incompatible")
            .is_err());
    }

    #[test]
    fn deleting_a_panel_darkens_a_device_that_asked_for_it_and_moves_one_that_did_not() {
        let mut asked = studio_device();
        asked.requested_panel_id = Some(PanelId("panel-1".to_string()));
        let mut unasked = studio_device();
        unasked.surface_id = SurfaceId("stream-deck-studio-2".to_string());
        unasked.connection = crate::surfaces::managed::Connection::Network {
            host: "10.0.0.2".to_string(),
            port: 5343,
        };
        let registry = SurfaceRegistry::from_configuration(
            vec![asked, unasked],
            vec![default_panel(), panel_named("panel-2")],
        );
        let asked_id = SurfaceId("stream-deck-studio-1".to_string());
        let (_is_active, mut commands, _brightness) = registry.activate(&asked_id);

        registry
            .remove_panel("panel-1")
            .expect("the assigned panel is removable");

        let asked = registry.managed(&asked_id).expect("device exists");
        assert_eq!(asked.active_panel_id, None);
        let unasked = registry
            .managed(&SurfaceId("stream-deck-studio-2".to_string()))
            .expect("device exists");
        assert_eq!(
            unasked.active_panel_id.map(|id| id.0).as_deref(),
            Some("panel-2")
        );
        assert_eq!(unasked.requested_panel_id, None);
        let black = RgbaColor::opaque(0, 0, 0);
        let (mut keys, mut rings) = (Vec::new(), Vec::new());
        while let Some(command) = commands.try_recv() {
            match command {
                SurfaceCommand::RenderKey(rendering) => keys.push(rendering),
                SurfaceCommand::RenderDialColor {
                    color,
                    lit_segments,
                    ..
                } => rings.push((color, lit_segments)),
            }
        }
        assert_eq!(keys.len(), 32);
        assert!(keys
            .iter()
            .all(|key| key.palette_color().as_ref() == Some(&black)));
        assert_eq!(rings, vec![(black.clone(), 0), (black, 0)]);
    }

    #[test]
    fn a_failed_reference_leaves_the_device_unassigned_and_an_omitted_one_takes_the_first_fit() {
        let active_panel = |saved: Option<&str>, panels: Vec<Panel>| {
            let mut device = studio_device();
            device.requested_panel_id = saved.map(|id| PanelId(id.to_string()));
            SurfaceRegistry::from_configuration(vec![device], panels)
                .managed(&SurfaceId("stream-deck-studio-1".to_string()))
                .expect("configured device should exist")
                .active_panel_id
                .map(|id| id.0)
        };
        let mut other_layout = panel_named("panel-2");
        other_layout.layout = PanelLayout {
            columns: 8,
            rows: 4,
        };

        assert_eq!(
            active_panel(Some("studio-panel-1"), vec![default_panel()]),
            None
        );
        assert_eq!(
            active_panel(Some("panel-2"), vec![other_layout, default_panel()]),
            None
        );
        assert_eq!(
            active_panel(None, vec![default_panel()]).as_deref(),
            Some("panel-1")
        );
    }

    #[test]
    fn a_new_panel_id_follows_the_highest_existing_number_and_skips_taken_ids() {
        let registry = registry_with_studio(vec![
            panel_named("panel-1"),
            panel_named("panel-3"),
            panel_named("studio-panel-2"),
            panel_named("hello"),
        ]);
        registry.remove_panel("panel-3");
        registry
            .upsert_panel(panel_named("panel-5"))
            .expect("a panel with a chosen id is valid");

        let created: Vec<String> = (0..2)
            .map(|_| registry.create_panel_id().expect("an id").0)
            .collect();

        assert_eq!(created, ["panel-4", "panel-6"]);
    }

    #[test]
    fn an_admitted_device_takes_the_first_panel_in_configured_order_that_it_can_show() {
        let panel = |id: &str, columns: u16, rows: u16, has_haptics: bool| {
            let mut panel = panel_named(id);
            panel.layout = PanelLayout { columns, rows };
            panel.capabilities.supports_haptics = has_haptics;
            panel
        };
        let admit = |registry: &SurfaceRegistry| {
            registry
                .surface_for_model(NewSurface {
                    name: "XL".to_string(),
                    connection: Connection::Usb,
                    serial_number: Some("XL-1".to_string()),
                    model: (&STREAM_DECK_XL).into(),
                    brightness: 100,
                    parent_surface_id: None,
                })
                .expect("a surface")
                .active_panel_id
                .map(|id| id.0)
        };

        let registry = registry_with_studio(vec![
            default_panel(),
            panel("haptic", 8, 4, true),
            panel("main", 8, 4, false),
            panel("media", 8, 4, false),
        ]);
        assert_eq!(admit(&registry).as_deref(), Some("main"));

        let registry = registry_with_studio(vec![default_panel(), panel("haptic", 8, 4, true)]);
        assert_eq!(admit(&registry), None);
    }
}
