use std::{collections::HashMap, time::Duration};

use midir::{MidiIO, MidiInput, MidiOutput};
use tokio::{sync::oneshot, task::JoinHandle, time};
use tracing::warn;

use crate::state::AppState;

use super::{
    model::LaunchpadModel,
    session::{serve, Ports, CLIENT_NAME},
};

/// midir reports no hotplug events, so the MIDI ports are listed this often.
/// A Launchpad plugged in or out is noticed within this time, and each listing asks the sound server for every port.
const POLL_INTERVAL: Duration = Duration::from_secs(2);

/// A Launchpad that keeps failing is retried and logged every 5 s instead of at every listing.
const RETRY_DELAY: Duration = Duration::from_secs(5);

pub fn start(state: AppState) {
    tokio::spawn(watch(state));
}

/// A port pair by the names the backend lists it under.
/// A JACK port is its name, and an ALSA name ends in the client and port numbers of that port.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Endpoints {
    pub input: String,
    pub output: String,
}

pub struct Spawned {
    pub stop: oneshot::Sender<()>,
    pub task: JoinHandle<()>,
}

struct Running {
    endpoints: Endpoints,
    spawned: Spawned,
}

#[derive(Default)]
pub struct Sessions(HashMap<LaunchpadModel, Running>);

impl Sessions {
    pub async fn reconcile<P>(
        &mut self,
        found: HashMap<LaunchpadModel, (Endpoints, P)>,
        mut start: impl FnMut(LaunchpadModel, P) -> Option<Spawned>,
    ) {
        let ended = self
            .0
            .iter()
            .filter(|(model, running)| {
                running.spawned.task.is_finished()
                    || found
                        .get(model)
                        .is_none_or(|(endpoints, _)| *endpoints != running.endpoints)
            })
            .map(|(model, _)| *model)
            .collect::<Vec<_>>();
        for model in ended {
            if let Some(running) = self.0.remove(&model) {
                let _ = running.spawned.stop.send(());
                if let Err(error) = running.spawned.task.await {
                    warn!(%error, model = model.name(), "Launchpad session ended abnormally");
                }
            }
        }
        for (model, (endpoints, ports)) in found {
            if self.0.contains_key(&model) {
                continue;
            }
            if let Some(spawned) = start(model, ports) {
                self.0.insert(model, Running { endpoints, spawned });
            }
        }
    }
}

impl Ports {
    fn list_fresh() -> Result<HashMap<LaunchpadModel, (Endpoints, Self)>, midir::InitError> {
        let input = MidiInput::new(CLIENT_NAME)?;
        let output = MidiOutput::new(CLIENT_NAME)?;
        let inputs = named_ports(&input);
        let outputs = named_ports(&output);
        Ok(LaunchpadModel::ALL
            .into_iter()
            .filter_map(|model| {
                let keyword = model.port_keyword();
                let (input_name, input_port) =
                    inputs.iter().find(|(name, _)| name.contains(keyword))?;
                let (output_name, output_port) =
                    outputs.iter().find(|(name, _)| name.contains(keyword))?;
                let endpoints = Endpoints {
                    input: input_name.clone(),
                    output: output_name.clone(),
                };
                let ports = Self {
                    input: input_port.clone(),
                    output: output_port.clone(),
                };
                Some((model, (endpoints, ports)))
            })
            .collect())
    }
}

fn named_ports<T: MidiIO>(midi: &T) -> Vec<(String, T::Port)> {
    midi.ports()
        .into_iter()
        .filter_map(|port| Some((midi.port_name(&port).ok()?, port)))
        .collect()
}

async fn watch(state: AppState) {
    let mut sessions = Sessions::default();
    let mut has_warned = false;
    let mut interval = time::interval(POLL_INTERVAL);
    loop {
        interval.tick().await;
        let found = match tokio::task::spawn_blocking(Ports::list_fresh).await {
            Ok(Ok(found)) => {
                has_warned = false;
                found
            }
            Ok(Err(error)) => {
                if !has_warned {
                    warn!(%error, "MIDI is unavailable, Launchpads are not detected until it is");
                    has_warned = true;
                }
                HashMap::new()
            }
            Err(error) => {
                warn!(%error, "listing the MIDI ports failed");
                continue;
            }
        };
        sessions
            .reconcile(found, |model, ports| {
                let is_disabled = state
                    .surfaces
                    .managed_by_usb_serial(model.serial_number())
                    .is_some_and(|surface| !surface.is_enabled);
                (!is_disabled).then(|| Spawned::spawn(&state, model, ports))
            })
            .await;
    }
}

impl Spawned {
    fn spawn(state: &AppState, model: LaunchpadModel, ports: Ports) -> Self {
        let (stop, mut stopped) = oneshot::channel();
        let state = state.clone();
        let task = tokio::spawn(async move {
            let outcome = serve(&state.surfaces, model, &ports, &mut stopped, || {
                if let Err(error) = state.persist_configuration() {
                    warn!(%error, "unable to save the newly detected Launchpad");
                }
            })
            .await;
            if let Err(error) = outcome {
                warn!(
                    %error,
                    model = model.name(),
                    retry_in_seconds = RETRY_DELAY.as_secs(),
                    "Launchpad session failed"
                );
                tokio::select! {
                    () = time::sleep(RETRY_DELAY) => {}
                    _ = stopped => {}
                }
            }
        });
        Self { stop, task }
    }
}
