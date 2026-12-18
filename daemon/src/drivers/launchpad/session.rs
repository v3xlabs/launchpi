use std::{
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

use launchy::MidiError;
use midir::{MidiInput, MidiInputPort, MidiOutput, MidiOutputPort};
use tokio::{
    sync::{mpsc, oneshot},
    time,
};
use tracing::{debug, info};

use crate::{
    identifiers::SurfaceId,
    surfaces::{
        command::SurfaceCommand, connection::SessionEnd, managed::SurfaceStatus, queue::Commands,
        registry::SurfaceRegistry,
    },
};

use super::{input::Heard, model::LaunchpadModel, output::Output};

pub const CLIENT_NAME: &str = "launchpi";

/// How often a session asks its Launchpad for its identity, the universal device inquiry both Minis answer.
/// The reply is the only sign that the connection still reaches the device: a replug can bring back the same ALSA client and port numbers within one port listing, and the old subscriptions then carry nothing.
const IDENTITY_INTERVAL: Duration = Duration::from_secs(2);

/// How long a Launchpad that has answered may stay silent before its session ends as unplugged.
/// It covers two missed replies, so one lost SysEx does not end a working session.
const SILENCE_LIMIT: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct Liveness {
    last_reply: Option<Instant>,
}

impl Liveness {
    pub fn heard(&mut self, at: Instant) {
        self.last_reply = Some(at);
    }

    pub fn went_silent_after_answering(&self, now: Instant) -> bool {
        self.last_reply
            .is_some_and(|at| now.saturating_duration_since(at) > SILENCE_LIMIT)
    }
}

pub struct Ports {
    pub input: MidiInputPort,
    pub output: MidiOutputPort,
}

pub async fn serve(
    surfaces: &SurfaceRegistry,
    model: LaunchpadModel,
    ports: &Ports,
    stop: &mut oneshot::Receiver<()>,
    on_new_surface: impl FnOnce(),
) -> Result<(), MidiError> {
    let attachment = match surfaces.attach_usb(model.serial_number(), model) {
        Ok(attachment) => attachment,
        Err(error) => {
            tracing::error!(model = model.name(), %error, "no surface was created for the Launchpad");
            return Ok(());
        }
    };
    if attachment.is_new {
        on_new_surface();
    }
    let surface = attachment.surface;
    if !surface.is_enabled {
        info!(
            surface_id = surface.surface_id.0,
            model = model.name(),
            "Launchpad is disabled in the configuration, leaving it alone"
        );
        return Ok(());
    }

    let surface_id = surface.surface_id;
    let (is_active, mut commands, _brightness) = surfaces.activate(&surface_id);
    if !surfaces.update_session_status(&surface_id, &is_active, SurfaceStatus::Connecting, None) {
        surfaces.release(&surface_id, &is_active);
        return Ok(());
    }
    let opened = MidiOutput::new(CLIENT_NAME)
        .map_err(MidiError::from)
        .and_then(|midi| Output::connect(model, midi, &ports.output));
    let outcome = match opened {
        Ok(mut output) => {
            let session = Session {
                surfaces,
                surface_id: &surface_id,
                model,
                is_active: &is_active,
            };
            let outcome = session
                .run(&mut output, &ports.input, &mut commands, stop)
                .await;
            if let Err(error) = output.release() {
                debug!(%error, "unable to hand the Launchpad back, it is likely unplugged");
            }
            outcome
        }
        Err(error) => Err(error),
    };

    let end = surfaces.end_session(
        &surface_id,
        &is_active,
        outcome.as_ref().err().map(ToString::to_string),
    );
    if end == SessionEnd::ReportedUnavailable {
        info!(
            surface_id = surface_id.0,
            model = model.name(),
            "Launchpad disconnected"
        );
    }
    outcome
}

struct Session<'a> {
    surfaces: &'a SurfaceRegistry,
    surface_id: &'a SurfaceId,
    model: LaunchpadModel,
    is_active: &'a AtomicBool,
}

impl Session<'_> {
    async fn run(
        &self,
        output: &mut Output,
        input: &MidiInputPort,
        commands: &mut Commands,
        stop: &mut oneshot::Receiver<()>,
    ) -> Result<(), MidiError> {
        let (heard_sender, mut heard) = mpsc::unbounded_channel();
        let _input = self
            .model
            .listen(MidiInput::new(CLIENT_NAME)?, input, heard_sender)?;
        output.clear()?;
        for rendering in self.surfaces.active_key_renderings(self.surface_id) {
            output.draw(&rendering)?;
        }
        if !self.surfaces.update_session_status(
            self.surface_id,
            self.is_active,
            SurfaceStatus::Connected,
            None,
        ) {
            return Ok(());
        }
        info!(
            surface_id = self.surface_id.0,
            model = self.model.name(),
            "Launchpad connected"
        );
        let mut liveness = Liveness::default();
        let mut ask = time::interval(IDENTITY_INTERVAL);
        loop {
            tokio::select! {
                biased;
                _ = &mut *stop => return Ok(()),
                _ = ask.tick() => {
                    if liveness.went_silent_after_answering(Instant::now()) {
                        info!(
                            surface_id = self.surface_id.0,
                            model = self.model.name(),
                            "Launchpad stopped answering, treating it as unplugged"
                        );
                        return Ok(());
                    }
                    output.request_identity()?;
                }
                command = commands.recv() => match command {
                    Some(SurfaceCommand::RenderKey(rendering)) => output.draw(&rendering)?,
                    Some(SurfaceCommand::RenderDialColor { .. }) => {}
                    None => return Ok(()),
                },
                Some(message) = heard.recv() => match message {
                    Heard::Key(change) => {
                        self.surfaces.record_key_state(
                            self.surface_id,
                            change.key.index(),
                            change.is_pressed,
                        );
                    }
                    Heard::Identity => liveness.heard(Instant::now()),
                },
            }
        }
    }
}
