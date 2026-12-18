use std::collections::HashMap;

use tracing::error;

use crate::{
    bindings::action::Action,
    events::ServerEvent,
    identifiers::{ControlId, PanelId},
    panels::{
        control::Control,
        rendered_state::RenderedState,
        {Panel, PanelLayout},
    },
    surfaces::{
        defaults::{color, studio_capabilities, white},
        ids::IdMint,
        layout::{SurfaceCapabilities, SurfaceLayout, SurfacePosition},
        logs::SurfaceLogLevel,
        managed::ManagedSurface,
        registry::SurfaceRegistry,
    },
};

impl SurfaceRegistry {
    pub fn panels(&self) -> Vec<Panel> {
        self.panels.read().unwrap().values().cloned().collect()
    }

    pub fn panel(&self, panel_id: &str) -> Option<Panel> {
        self.panels.read().unwrap().get(panel_id).cloned()
    }

    pub fn create_panel_id(&self) -> Result<PanelId, String> {
        let panels = self.panels.read().unwrap();
        self.panel_ids
            .mint(|id| panels.contains_key(id))
            .map(PanelId)
    }

    pub fn panel_id_mint(&self) -> &IdMint {
        &self.panel_ids
    }

    pub fn ensure_default_panel_for_layout(&self, layout: &SurfaceLayout) -> Option<PanelId> {
        let SurfaceLayout::Grid { columns, rows } = layout else {
            return None;
        };
        let (columns, rows) = (*columns, *rows);
        if let Some(existing) = self
            .panels()
            .into_iter()
            .find(|panel| panel.layout.columns == columns && panel.layout.rows == rows)
        {
            return Some(existing.panel_id);
        }
        let controls = (0..rows)
            .flat_map(|row| {
                (0..columns).map(move |column| {
                    let index = row * columns + column;
                    Control {
                        control_id: ControlId(format!("auto-{row}-{column}")),
                        name: format!("Key {index}"),
                        position: SurfacePosition { column, row },
                        default_state: RenderedState::labelled(
                            format!("{index}"),
                            white(),
                            color(0, 0, 0),
                            false,
                        ),
                        pressed_state: None,
                        action_bindings: Vec::new(),
                    }
                })
            })
            .collect();
        let panel = Panel {
            panel_id: self
                .create_panel_id()
                .inspect_err(|error| error!(%error, "no id for an automatic panel"))
                .ok()?,
            name: format!("Auto {columns}x{rows}"),
            layout: PanelLayout { columns, rows },
            font_family: None,
            capabilities: studio_capabilities(),
            controls,
            dials: Vec::new(),
        };
        self.upsert_panel(panel).ok().map(|panel| panel.panel_id)
    }

    pub fn upsert_panel(&self, panel: Panel) -> Result<Panel, String> {
        validate_panel(&panel)?;
        if self.managed.read().unwrap().values().any(|device| {
            device.active_panel_id.as_ref() == Some(&panel.panel_id)
                && !is_compatible(device, &panel)
        }) {
            return Err("panel is incompatible with a device it is assigned to".to_string());
        }
        self.panels
            .write()
            .unwrap()
            .insert(panel.panel_id.0.clone(), panel.clone());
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
        self.emit(ServerEvent::Changed);
        Ok(panel)
    }

    pub fn remove_panel(&self, panel_id: &str) -> Option<Panel> {
        let removed = self.panels.write().unwrap().remove(panel_id)?;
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
        identifiers::SurfaceId,
        panels::rendered_state::RgbaColor,
        surfaces::{
            command::SurfaceCommand,
            defaults::{default_device, default_panel},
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
        let registry = SurfaceRegistry::from_configuration(Vec::new(), vec![panel.clone()]);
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
        let asked = default_device(&[], Some(PanelId("panel-1".to_string())));
        let mut unasked = default_device(std::slice::from_ref(&asked), None);
        unasked.connection = crate::surfaces::managed::Connection::Network {
            host: "10.0.0.2".to_string(),
            port: 5343,
        };
        let mut spare = default_panel();
        spare.panel_id = PanelId("panel-2".to_string());
        let registry =
            SurfaceRegistry::from_configuration(vec![asked, unasked], vec![default_panel(), spare]);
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
        while let Ok(command) = commands.try_recv() {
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
            let device = default_device(&[], saved.map(|id| PanelId(id.to_string())));
            SurfaceRegistry::from_configuration(vec![device], panels)
                .managed(&SurfaceId("stream-deck-studio-1".to_string()))
                .expect("configured device should exist")
                .active_panel_id
                .map(|id| id.0)
        };
        let mut other_layout = default_panel();
        other_layout.panel_id = PanelId("panel-2".to_string());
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
        let panel = |id: &str| {
            let mut panel = default_panel();
            panel.panel_id = PanelId(id.to_string());
            panel
        };
        let registry = SurfaceRegistry::from_configuration(
            Vec::new(),
            vec![
                panel("panel-1"),
                panel("panel-3"),
                panel("studio-panel-2"),
                panel("hello"),
            ],
        );
        registry.remove_panel("panel-3");
        registry
            .upsert_panel(panel("panel-5"))
            .expect("a panel with a chosen id is valid");

        let created: Vec<String> = (0..2)
            .map(|_| registry.create_panel_id().expect("an id").0)
            .collect();

        assert_eq!(created, ["panel-4", "panel-6"]);
    }

    #[test]
    fn auto_provisions_a_panel_for_an_unseen_child_layout() {
        let registry = SurfaceRegistry::from_configuration(Vec::new(), vec![default_panel()]);
        let layout = SurfaceLayout::Grid {
            columns: 5,
            rows: 3,
        };

        let panel_id = registry
            .ensure_default_panel_for_layout(&layout)
            .expect("a panel should be provisioned");
        let panel = registry.panel(&panel_id.0).expect("panel should exist");
        assert_eq!(panel.controls.len(), 15);
        assert_eq!((panel.layout.columns, panel.layout.rows), (5, 3));

        let reused = registry
            .ensure_default_panel_for_layout(&layout)
            .expect("existing panel should be reused");
        assert_eq!(reused, panel_id);
    }
}
