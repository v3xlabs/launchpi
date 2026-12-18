use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use tokio::sync::watch;
use tracing::debug;

use crate::{
    events::ServerEvent,
    identifiers::SurfaceId,
    plugins::engine::InputEvent,
    surfaces::{
        command::SurfaceCommand,
        managed::SurfaceStatus,
        queue::{CommandQueue, Commands},
        registry::SurfaceRegistry,
    },
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionEnd {
    ReportedUnavailable,
    TakenByDisableOrNewerConnection,
}

pub(super) struct ActiveConnection {
    is_active: Arc<AtomicBool>,
    commands: Arc<CommandQueue>,
    pub(super) brightness_sender: watch::Sender<u8>,
}

impl SurfaceRegistry {
    pub fn activate(
        &self,
        surface_id: &SurfaceId,
    ) -> (Arc<AtomicBool>, Commands, watch::Receiver<u8>) {
        self.deactivate(&surface_id.0);
        let is_active = Arc::new(AtomicBool::new(true));
        let commands = Arc::new(CommandQueue::default());
        let (brightness_sender, brightness_receiver) =
            watch::channel(self.effective_brightness(surface_id).unwrap_or(100));
        self.active_connections.write().unwrap().insert(
            surface_id.0.clone(),
            ActiveConnection {
                is_active: is_active.clone(),
                commands: commands.clone(),
                brightness_sender,
            },
        );
        (is_active, commands.receiver(), brightness_receiver)
    }

    pub fn deactivate(&self, surface_id: &str) {
        self.clear_input_state(&SurfaceId(surface_id.to_string()));
        self.reset_dial_positions(surface_id);
        self.rendered.forget(surface_id);
        if let Some(connection) = self.active_connections.write().unwrap().remove(surface_id) {
            connection.is_active.store(false, Ordering::Release);
            connection.commands.close();
        }
    }

    pub fn end_session(
        &self,
        surface_id: &SurfaceId,
        is_active: &Arc<AtomicBool>,
        last_error: Option<String>,
    ) -> SessionEnd {
        let end = if self.update_session_status(
            surface_id,
            is_active,
            SurfaceStatus::Unavailable,
            last_error,
        ) {
            SessionEnd::ReportedUnavailable
        } else {
            SessionEnd::TakenByDisableOrNewerConnection
        };
        self.release(surface_id, is_active);
        end
    }

    /// Ends the connection that `is_active` belongs to, but only while it is still the surface's
    /// current one. A session that ends by itself may find a newer one already attached to the
    /// same surface, because a quick replug starts the new session before the old one noticed
    /// the unplug, and it must not tear that one down. Returns whether this call released it.
    pub fn release(&self, surface_id: &SurfaceId, is_active: &Arc<AtomicBool>) -> bool {
        {
            let mut connections = self.active_connections.write().unwrap();
            match connections.get(&surface_id.0) {
                Some(connection) if Arc::ptr_eq(&connection.is_active, is_active) => {
                    connection.commands.close();
                    connections.remove(&surface_id.0);
                }
                _ => return false,
            }
        }
        is_active.store(false, Ordering::Release);
        self.clear_input_state(surface_id);
        self.reset_dial_positions(&surface_id.0);
        self.rendered.forget(&surface_id.0);
        true
    }

    pub fn clear_input_state(&self, surface_id: &SurfaceId) {
        self.holds.clear_surface(&surface_id.0);
        let pressed_keys = {
            let mut key_states = self.key_states.write().unwrap();
            let pressed = key_states
                .iter()
                .filter(|((id, _), is_pressed)| id == &surface_id.0 && **is_pressed)
                .map(|((_, key_index), _)| *key_index)
                .collect::<Vec<_>>();
            key_states.retain(|(id, _), _| id != &surface_id.0);
            pressed
        };
        let pressed_dials = {
            let mut dial_presses = self.dial_presses.write().unwrap();
            let pressed = dial_presses
                .iter()
                .filter(|((id, _), is_pressed)| id == &surface_id.0 && **is_pressed)
                .map(|((_, dial_index), _)| *dial_index)
                .collect::<Vec<_>>();
            dial_presses.retain(|(id, _), _| id != &surface_id.0);
            pressed
        };
        self.pressed_controls
            .write()
            .unwrap()
            .retain(|(id, _), _| id != &surface_id.0);
        self.dismissed_overlay_keys
            .write()
            .unwrap()
            .retain(|(id, _)| id != &surface_id.0);
        self.display_consumed_keys
            .write()
            .unwrap()
            .retain(|(id, _)| id != &surface_id.0);
        for key_index in &pressed_keys {
            self.emit(ServerEvent::KeyState {
                surface_id: surface_id.clone(),
                key_index: *key_index,
                is_pressed: false,
            });
        }
        for dial_index in pressed_dials {
            self.emit(ServerEvent::DialPress {
                surface_id: surface_id.clone(),
                dial_index,
                is_pressed: false,
            });
        }
        if !pressed_keys.is_empty() {
            self.dispatch_input(InputEvent::CancelSurfaceInput {
                surface_id: surface_id.clone(),
            });
        }
    }

    pub(super) fn dispatch(&self, surface_id: &SurfaceId, command: SurfaceCommand, what: &str) {
        match self.active_connections.read().unwrap().get(&surface_id.0) {
            Some(connection) => connection.commands.push(command),
            None => debug!(
                surface_id = surface_id.0,
                what, "dropped a command: no active connection for the surface"
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surfaces::fixtures::{default_panel, registry_with_studio};

    #[test]
    fn clearing_connection_input_cancels_the_surface_hold_state() {
        let registry = registry_with_studio(vec![default_panel()]);
        let surface_id = registry.managed_surfaces()[0].surface_id.clone();
        let mut input = registry.take_input_receiver().unwrap();

        registry.record_key_state(&surface_id, 0, true);
        assert!(matches!(input.try_recv(), Ok(InputEvent::Key { .. })));

        registry.clear_input_state(&surface_id);

        assert!(matches!(
            input.try_recv(),
            Ok(InputEvent::CancelSurfaceInput { .. })
        ));
        assert!(registry.key_states.read().unwrap().is_empty());
        assert!(registry.pressed_controls.read().unwrap().is_empty());
    }

    #[test]
    fn a_disable_during_teardown_leaves_the_surface_disabled() {
        let registry = registry_with_studio(vec![default_panel()]);
        let surface_id = registry.managed_surfaces()[0].surface_id.clone();
        let status = || registry.managed(&surface_id).expect("device exists").status;

        let (is_active, _commands, _brightness) = registry.activate(&surface_id);
        assert!(registry.update_session_status(
            &surface_id,
            &is_active,
            SurfaceStatus::Connected,
            None
        ));
        registry.release(&surface_id, &is_active);
        registry.set_enabled(&surface_id.0, false);
        assert!(!registry.update_session_status(
            &surface_id,
            &is_active,
            SurfaceStatus::Unavailable,
            Some("read failed".to_string())
        ));
        assert_eq!(status(), SurfaceStatus::Disabled);

        registry.set_enabled(&surface_id.0, true);
        let (is_active, _commands, _brightness) = registry.activate(&surface_id);
        registry.set_enabled(&surface_id.0, false);
        assert_eq!(
            registry.end_session(&surface_id, &is_active, None),
            SessionEnd::TakenByDisableOrNewerConnection
        );
        assert_eq!(status(), SurfaceStatus::Disabled);
    }

    #[test]
    fn a_replaced_connection_cannot_release_the_one_that_replaced_it() {
        let registry = registry_with_studio(vec![default_panel()]);
        let surface_id = registry.managed_surfaces()[0].surface_id.clone();

        let (first, _first_commands, _first_brightness) = registry.activate(&surface_id);
        let (second, _second_commands, _second_brightness) = registry.activate(&surface_id);

        assert!(
            !first.load(Ordering::Acquire),
            "attaching a new connection ends the old one"
        );
        assert!(!registry.release(&surface_id, &first));
        assert!(second.load(Ordering::Acquire));

        assert!(registry.release(&surface_id, &second));
        assert!(!second.load(Ordering::Acquire));
        assert!(!registry.release(&surface_id, &second));
    }
}
